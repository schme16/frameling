//! Streaming in the native app (`src/streamboard`, `audience`, `guess`, `votes`, `promptjar`, `dares`, `quillreacts`, `penmods`,
//! `streamdoor`, `streamoverlay`, `twitch`, and the Streaming page of Preferences). The rules are `fl-stream`, held to goldens from
//! today's TypeScript; this is what holds them while Frameling runs and what draws them.
//!
//! - `core.rs`, `actions.rs`: what the audience may do (the gate's allowlist) and what each thing does.
//! - `server.rs`: the actions door and the stream overlay, a small web server on 127.0.0.1.
//! - `twitch.rs`: signing in and listening to Twitch, on a worker thread.
//! - `ui.rs`, `board_ui.rs`, `prefs.rs`: the vote, the guessing game, the prompt jar, the dares' words, the audience pill and card, Stream
//!   control in a window of its own, and the Streaming page of Preferences.
//! - `view.rs`, `pen.rs`: how the view dares and the pen modifiers reach the canvas and the pen.
//!
//! What is left out on purpose (`q-stream-not-worth`): nothing from the audience may recolour, fill, delete, clear or flip what is
//! already drawn (the two dares that move it a little, "Jelly wobble" and "Budge the drawing", are back: they lose nothing and one Undo
//! takes each back); no chat drawing on the document, no relay of ours, no direct Kick, no PubSub, nothing that starts a poll or a prediction, no Quill talking in chat, no leaderboards, and no
//! Bits or points effect that hurts the work.

pub mod actions;
pub mod board_ui;
pub mod commands;
pub mod core;
pub mod obs;
pub mod pen;
pub mod prefs;
pub mod saved;
pub mod server;
pub mod twitch;
pub mod ui;
pub mod view;
pub mod walk;
#[cfg(test)]
mod tests;

use self::core::{Core, GiftKind, Todo};
use self::saved::Saved;
use self::twitch::{Cmd, Endpoints, Msg, RewardsAnswer, TwitchLink};
use crate::app::ask::{Kind as ToastKind, ToastOpts};
use crate::app::canvas::CanvasView;
use crate::app::files::quill::Quill;
use crate::app::timeline::edit::Hub;
use fl_doc::choices::{AskOpts, Choices};
use fl_doc::store::{Store, UpdateOpts};
use fl_stream::door::{self, Ask};
use fl_stream::gate::{Gate, Verdict, limits_for};
use fl_stream::twitch::{Event, Rule};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::{Rc, Weak};

thread_local! {
    static CURRENT: RefCell<Option<Weak<Stream>>> = const { RefCell::new(None) };
}

/// The streaming parts, for the screens that can't be handed them (the Streaming page of Preferences is drawn by the Preferences window).
pub fn current() -> Option<Rc<Stream>> {
    CURRENT.with(|c| c.borrow().as_ref().and_then(Weak::upgrade))
}

/// The theme's colours as the overlay wears them, set by whoever draws.
#[derive(Clone, Debug)]
pub struct OverlayTheme {
    pub dark: bool,
    pub text: String,
    pub raised: String,
    pub accent: String,
    pub line: String,
}

pub struct St {
    pub gate: Gate,
    pub core: Core,
    pub saved: Saved,
    pub server: server::Server,
    pub twitch: TwitchLink,
    /// Going live with OBS: the connection, and what it wants done about Stream-safe (`obs.rs`).
    pub obs: obs::Ctl,
    pub rewards: Option<RewardsAnswer>,
    pub quill: Quill,
    pub view: view::Mem,
    pub ui: ui::UiSt,
    pub theme: Option<OverlayTheme>,
    last_kills: u64,
    last_on: bool,
    last_push: f64,
    last_gate_version: u64,
    /// Whether the prompt jar was being kept when last looked at, so a change saves or wipes the copy.
    last_keep: bool,
}

pub struct Stream {
    pub ctx: egui::Context,
    pub store: Rc<RefCell<Store>>,
    pub hub: Rc<Hub>,
    pub choices: Choices,
    pub st: RefCell<St>,
    me: RefCell<Weak<Stream>>,
    /// The timer the Timers panel wants on the overlay (plain facts, set each frame; the gate cleans them like the rest).
    pub timer: Rc<RefCell<Option<Value>>>,
}

/// Epoch milliseconds, the clock the gate and the overlay share.
pub fn now() -> f64 {
    server::now_ms()
}

fn config_folder() -> std::path::PathBuf {
    crate::app::shell::prefs::config_dir().unwrap_or_else(|| std::env::temp_dir().join("frameling"))
}

impl Stream {
    pub fn new(ctx: &egui::Context, store: Rc<RefCell<Store>>, hub: Rc<Hub>, choices: Choices) -> Rc<Stream> {
        let saved = Saved::load();
        let mut core = Core::new(choices.clone());
        core.features_off = saved.features_off.iter().cloned().collect();
        core.dares_off = saved.dares_off.iter().cloned().collect();
        core.penmods_off = saved.penmods_off.iter().cloned().collect();
        let mut gate = Gate::new();
        for d in actions::all_defs() {
            let _ = gate.register_action(d);
        }
        let _ = gate.register_door("door.local", "Local actions", &mut core);
        gate.set_limits(limits_for(choices.current_choice("audience.strictness").as_deref()));
        gate.set_drawing_allowed(saved.drawing, now(), &mut core);
        let dir = config_folder();
        let mascot = Some((include_bytes!("../../../assets/mascot/mascot.png").to_vec(), include_bytes!("../../../assets/mascot/mascot.json").to_vec()));
        let words = server::private_words();
        let server = server::Server::new(dir.clone(), mascot, words);
        server.set_wake(ctx);
        let twitch = TwitchLink::start(Endpoints::real(), Some(dir.join("twitch-app.json")), Some(ctx.clone()));
        let mut quill = Quill::new();
        quill.ensure(ctx);
        if choices.current_choice("promptjar.keep").as_deref() == Some("keep") {
            core.jar.load(&saved::load_jar());
        } else {
            saved::forget_jar();
        }
        let obs = obs::Ctl::new(Some(ctx.clone()));
        let st = St { gate, core, saved, server, twitch, obs, rewards: None, quill, view: view::Mem::default(), ui: ui::UiSt::default(), theme: None, last_kills: 0, last_on: false, last_push: 0.0, last_gate_version: 0, last_keep: false };
        let s = Rc::new(Stream { ctx: ctx.clone(), store, hub, choices, st: RefCell::new(st), me: RefCell::new(Weak::new()), timer: Rc::new(RefCell::new(None)) });
        *s.me.borrow_mut() = Rc::downgrade(&s);
        CURRENT.with(|c| *c.borrow_mut() = Some(Rc::downgrade(&s)));
        s.sync_enabled();
        if let Ok(what) = std::env::var("FRAMELING_STREAM_DEMO") {
            s.demo(&what);
        }
        // The switch comes back on only when the person said that is what they want. By default every start is quiet.
        let was_on = s.st.borrow().saved.audience_on;
        if was_on && s.choices.current_choice("audience.startup").as_deref() == Some("keep") {
            s.with(|st, _| {
                let n = now();
                st.gate.set_on(true, &mut st.core);
                let _ = n;
            });
        }
        s
    }

    /// Going live with OBS, once a frame: follows the switch, the address and Stream-safe in the preferences, says what OBS did, and asks
    /// the "turn it off again?" question when it stopped. True when it changed a preference, so the shell saves them.
    pub fn obs_frame(&self, prefs: &mut crate::app::shell::prefs::Prefs) -> bool {
        let mut changed = false;
        let (wants, wake) = {
            let mut st = self.st.borrow_mut();
            if let Some(v) = st.obs.want_link.take() {
                if prefs.obs_link != v {
                    prefs.obs_link = v;
                    changed = true;
                }
            }
            st.obs.link_pref = prefs.obs_link;
            let inp = obs::Inputs { link_on: prefs.obs_link, address: prefs.obs_address.clone(), safe: prefs.stream_safe };
            let now = std::time::Instant::now();
            let w = st.obs.frame(&inp, now);
            (w, st.obs.next_wake().map(|t| t.saturating_duration_since(now)))
        };
        if let Some(on) = wants.set_safe {
            if prefs.stream_safe != on {
                prefs.stream_safe = on;
                changed = true;
            }
        }
        for line in wants.say {
            self.toast(line);
        }
        if wants.offer_off {
            let mail = self.st.borrow().obs.mailbox();
            let _ = self.choices.with_choice("stream.golive.stop", move |v| mail.borrow_mut().push(v == "off"), &AskOpts::default());
        }
        if let Some(d) = wake {
            self.ctx.request_repaint_after(d + std::time::Duration::from_millis(5));
        }
        changed
    }

    /// OBS says it is streaming or recording right now (the Reviewers' names stay covered while it is).
    pub fn obs_on_air(&self) -> bool {
        self.st.borrow().obs.on_air()
    }

    pub fn weak(&self) -> Weak<Stream> {
        self.me.borrow().clone()
    }

    /// Runs `f` on the state, mutably, with the clock.
    pub fn with<R>(&self, f: impl FnOnce(&mut St, f64) -> R) -> R {
        let mut st = self.st.borrow_mut();
        f(&mut st, now())
    }

    pub fn toast(&self, msg: &str) {
        self.hub.asks.toast(msg, ToastOpts::default());
    }

    pub fn toast_warn(&self, msg: &str) {
        self.hub.asks.toast(msg, ToastOpts { kind: Some(ToastKind::Warn), ..Default::default() });
    }

    // ---------------------------------------------------------------- the switches

    pub fn feature_on(&self, id: &str) -> bool {
        self.st.borrow().core.feature_on(id)
    }

    pub fn streaming_on(&self) -> bool {
        let st = self.st.borrow();
        saved::STREAM_FEATURES.iter().any(|f| st.core.feature_on(f))
    }

    /// Which actions the gate may take: the ones whose feature is on and that the streamer did not switch off one by one.
    pub fn sync_enabled(&self) {
        let mut guard = self.st.borrow_mut();
        let st = &mut *guard;
        let n = now();
        let ids: Vec<String> = actions::all_defs().into_iter().map(|d| d.id).collect();
        for id in ids {
            let on = st.core.feature_on(actions::feature_of(&id)) && !st.core.dares_off.contains(&id) && !st.core.penmods_off.contains(&id);
            st.gate.set_action_enabled(&id, on, n);
        }
    }

    pub fn set_feature(&self, id: &str, on: bool) {
        {
            let mut st = self.st.borrow_mut();
            if on { st.core.features_off.remove(id) } else { st.core.features_off.insert(id.to_string()) };
            st.saved.features_off = st.core.features_off.iter().cloned().collect();
            st.saved.save();
        }
        self.sync_enabled();
        // Nothing is left that could use the audience switch when the last streaming tool goes: it goes off with them.
        if !self.streaming_on() {
            self.set_audience_on(false);
        }
        if !on && id == "stream-door" {
            self.close_door();
        }
        if !on && id == "stream-twitch" {
            self.twitch_stop();
        }
        self.ctx.request_repaint();
    }

    /// The whole family, tucked away or back (`setStreaming`).
    pub fn set_streaming(&self, on: bool) {
        let order: Vec<&str> = if on { saved::STREAM_FEATURES.to_vec() } else { saved::STREAM_FEATURES.iter().rev().copied().collect() };
        for f in order {
            if self.feature_on(f) != on {
                self.set_feature(f, on);
            }
        }
    }

    pub fn audience_on(&self) -> bool {
        self.st.borrow().gate.is_on()
    }

    /// Turns audience features on, asking the first time how careful to be and what viewers can see. Off needs no question.
    pub fn set_audience_on(&self, on: bool) {
        if !on {
            let mut st = self.st.borrow_mut();
            let st = &mut *st;
            st.gate.set_on(false, &mut st.core);
            return;
        }
        let me = self.weak();
        let outer = self.choices.with_choice(
            "audience.strictness",
            move |_| {
                let Some(s) = me.upgrade() else { return };
                let me2 = s.weak();
                let _ = s.choices.with_choice(
                    "audience.view",
                    move |_| {
                        if let Some(s) = me2.upgrade() {
                            let mut st = s.st.borrow_mut();
                            let st = &mut *st;
                            st.gate.set_on(true, &mut st.core);
                        }
                    },
                    &AskOpts::default(),
                );
            },
            &AskOpts::default(),
        );
        let _ = outer;
    }

    pub fn set_drawing_allowed(&self, allowed: bool) {
        let mut st = self.st.borrow_mut();
        let st = &mut *st;
        st.gate.set_drawing_allowed(allowed, now(), &mut st.core);
        st.saved.drawing = allowed;
        st.saved.save();
    }

    /// The big red button: queue cleared, effects stopped, doors closed, switch off. Says so, with a way back.
    pub fn stop_audience(&self) {
        {
            let mut st = self.st.borrow_mut();
            let st = &mut *st;
            st.gate.kill(&mut st.core);
        }
        let me = self.weak();
        self.hub.asks.toast("Stopped. Audience features are off.", ToastOpts { action: Some(crate::app::ask::Action::new("Turn back on", move || if let Some(s) = me.upgrade() { s.set_audience_on(true) })), duration_ms: Some(6000), ..Default::default() });
    }

    pub fn empty_queue(&self) -> usize {
        let n = { self.st.borrow_mut().gate.clear_queue(now()) };
        self.toast(&if n > 0 { format!("Emptied the queue ({n} waiting).") } else { "The queue was already empty.".to_string() });
        n
    }

    /// Submits what a door heard.
    pub fn submit(&self, id: &str, raw: &Value) -> Verdict {
        let mut st = self.st.borrow_mut();
        let st = &mut *st;
        st.gate.submit(id, raw, now(), &mut st.core)
    }

    // ---------------------------------------------------------------- the door

    pub fn open_door(&self) {
        let (port, status) = {
            let mut st = self.st.borrow_mut();
            let port = st.saved.door_port;
            let s = st.server.open(port, false);
            (port, s)
        };
        if status.problem == "port-busy" {
            let me = self.weak();
            let r = self.choices.with_choice(
                "streamdoor.portBusy",
                move |answer| {
                    let Some(s) = me.upgrade() else { return };
                    if answer == "next" {
                        let mut st = s.st.borrow_mut();
                        st.server.open(port, true);
                    } else {
                        s.toast_warn(&format!("The actions door could not open: port {port} is taken. Pick another in Preferences > Streaming."));
                    }
                },
                &AskOpts::default(),
            );
            let _ = r;
        } else if status.problem == "failed" {
            self.toast_warn("The actions door could not open. Try again from Preferences > Streaming.");
        }
        self.sync_overlay_on();
    }

    pub fn close_door(&self) {
        self.st.borrow_mut().server.close();
    }

    fn sync_overlay_on(&self) {
        let st = self.st.borrow();
        let want = st.core.feature_on("stream-overlay") && st.server.status().running;
        st.server.set_overlay_on(want);
    }

    // ---------------------------------------------------------------- Twitch

    pub fn twitch_stop(&self) {
        self.st.borrow().twitch.send(Cmd::Stop);
    }

    pub fn twitch_wants_names(&self) -> bool {
        let st = self.st.borrow();
        st.saved.twitch_rules.iter().any(|r| r.on && fl_stream::twitch::is_welcome_action(&r.action)) && st.core.names_mode() != "never"
    }

    /// Listens for what was ticked while audience features are on and a sign-in stands; stops when either is not so.
    fn twitch_follow(&self) {
        let (want, kinds, names, signed) = {
            let st = self.st.borrow();
            let signed = st.twitch.status().state == fl_stream::twitch::SignState::SignedIn;
            (st.gate.is_on() && st.core.feature_on("stream-twitch") && signed, st.saved.twitch_kinds.clone(), self.twitch_wants_names(), signed)
        };
        let st = self.st.borrow();
        let listening = st.twitch.status().listening != fl_stream::twitch::Listening::Off;
        if want && !listening {
            st.twitch.send(Cmd::Listen { kinds, names });
        } else if !want && listening && signed {
            st.twitch.send(Cmd::Stop);
        }
    }

    /// A Twitch event: the links it sets off go to the gate, which says yes or no as it would to anybody.
    fn on_twitch_event(&self, e: &Event) {
        let rules: Vec<Rule> = self.st.borrow().saved.twitch_rules.clone();
        for r in fl_stream::twitch::match_rules(&rules, e) {
            let payload = fl_stream::twitch::payload_for(r, e);
            let v = self.submit(&r.action, &payload);
            // Your limits are the same for Twitch as for anybody: the streamer chose whether a turned-away event is only counted or said.
            if let Verdict::Refused { reason, .. } = v {
                if self.choices.current_choice("twitch.refusedNote").as_deref() == Some("toast") {
                    self.toast(&format!("Your limits turned a Twitch event away ({}).", reason.word()));
                }
            }
        }
    }

    // ---------------------------------------------------------------- every frame

    /// Once a frame, before anything is drawn.
    pub fn frame(&self, canvas: &mut CanvasView, reduce_motion: bool) {
        self.poll_firebot_setup();
        let n = now();
        let mut jobs: Vec<server::Job> = vec![];
        let mut events: Vec<Event> = vec![];
        let mut stopped = false;
        let mut door_events: Vec<(String, bool)> = vec![];
        {
            let mut guard = self.st.borrow_mut();
            let st = &mut *guard;
            st.core.reduce_motion = reduce_motion;
            st.gate.set_limits(limits_for(self.choices.current_choice("audience.strictness").as_deref()));
            while let Ok(j) = st.server.jobs.try_recv() {
                jobs.push(j);
            }
            while let Ok(m) = st.twitch.rx.try_recv() {
                match m {
                    Msg::Event(e) => events.push(e),
                    Msg::Rewards(r) => st.rewards = Some(r),
                    Msg::SignedOut { revoked } => {
                        if !revoked {
                            self.hub.asks.toast("Signed out here. Twitch could not be reached to cancel the sign-in, so it is still listed in your Twitch connections.", ToastOpts::default());
                        }
                    }
                }
            }
        }
        for j in jobs {
            let answer = self.answer_door(&j.ask);
            let _ = j.reply.send(Some(answer));
        }
        for e in &events {
            self.on_twitch_event(e);
        }
        {
            let mut guard = self.st.borrow_mut();
            let st = &mut *guard;
            st.core.tick(n);
            st.gate.pump(n, &mut st.core);
            for (ctl, ok) in std::mem::take(&mut st.core.settled) {
                st.gate.effect_settled(ctl, ok);
            }
            // Stop, or audience features going off, drops a vote that is going, a round (the word forgotten without a reveal), and every dare.
            let kills = st.gate.counts().kills;
            let on = st.gate.is_on();
            if (st.last_on && !on) || kills != st.last_kills {
                stopped = true;
            }
            st.last_on = on;
            st.last_kills = kills;
            if stopped {
                st.core.stop_everything();
                pen::set(None);
            }
            door_events = std::mem::take(&mut st.core.door_events);
            if st.gate.version != st.last_gate_version {
                st.last_gate_version = st.gate.version;
                if st.saved.audience_on != on {
                    st.saved.audience_on = on;
                    st.saved.save();
                }
            }
            for op in std::mem::take(&mut st.core.view_ops) {
                let mut store = self.store.borrow_mut();
                view::apply(canvas, &mut store, &mut st.view, &op);
            }
        }
        for (id, open) in door_events {
            if id == "door.local" {
                if open && self.feature_on("stream-door") { self.open_door() } else { self.close_door() }
            }
        }
        self.do_todos();
        self.watch_keep();
        self.seed_twitch_links();
        self.twitch_follow();
        self.push_overlay(n);
        // Something is going on: look again soon.
        let busy = {
            let st = self.st.borrow();
            st.gate.is_on() || st.core.dare_going() || st.core.vote.is_some() || st.core.round.is_some() || st.core.moment.is_some() || st.core.question.is_some() || st.server.status().running || st.core.pile.size() > 0
        };
        if busy {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn answer_door(&self, ask: &Ask) -> Value {
        let mut guard = self.st.borrow_mut();
        let st = &mut *guard;
        match ask {
            Ask::List => {
                let s = st.gate.snapshot(&st.core);
                json!({"on": s.on, "actions": s.actions.iter().filter(|a| a.available).map(|a| door::DoorAction { id: a.id.clone(), label: a.label.clone(), kind: a.kind.clone(), cooldown_ms: (a.cooldown * s.limits.cooldown_scale).round(), touches_drawing: a.touches_drawing, ready: a.ready }.to_json()).collect::<Vec<_>>()})
            }
            Ask::Run { id, payload } => {
                let v = st.gate.submit(id, payload, now(), &mut st.core);
                door::verdict_of(&v).to_json()
            }
        }
    }

    /// What needs the document, the canvas or a toast.
    fn do_todos(&self) {
        let todos: Vec<Todo> = std::mem::take(&mut self.st.borrow_mut().core.todo);
        for t in todos {
            match t {
                Todo::Toast(m) => self.toast(&m),
                Todo::Command(c) => self.hub.run_command(&c),
                Todo::JarChanged => self.remember_jar(),
                Todo::Colour(what) => self.colour_roulette(&what),
                Todo::Gift(kind) => self.gift(kind),
                Todo::Wobble => self.wobble(),
                Todo::Budge => self.budge(),
            }
        }
    }

    /// The jar is kept between runs only when the streamer chose so; choosing otherwise wipes the saved copy.
    fn watch_keep(&self) {
        let keep = self.choices.current_choice("promptjar.keep").as_deref() == Some("keep");
        let mut st = self.st.borrow_mut();
        if keep != st.last_keep {
            st.last_keep = keep;
            if keep { saved::save_jar(&st.core.jar.stored()) } else { saved::forget_jar() }
        }
    }

    /// The first time a sign-in stands, the starter links are put in (small, view-only reactions from Quill), unless the streamer asked for none.
    fn seed_twitch_links(&self) {
        let (signed, seeded) = {
            let st = self.st.borrow();
            (st.twitch.status().state == fl_stream::twitch::SignState::SignedIn, st.saved.twitch_seeded)
        };
        if !signed || seeded {
            return;
        }
        let want = self.choices.current_choice("twitch.starter").as_deref() != Some("empty");
        let mut st = self.st.borrow_mut();
        if want && st.saved.twitch_rules.is_empty() {
            let have = |id: &str| actions::all_defs().iter().any(|d| d.id == id);
            st.saved.twitch_rules = fl_stream::twitch::starter_rules(&have);
        }
        st.saved.twitch_seeded = true;
        st.saved.save();
    }

    fn remember_jar(&self) {
        let st = self.st.borrow();
        if self.choices.current_choice("promptjar.keep").as_deref() == Some("keep") {
            saved::save_jar(&st.core.jar.stored());
        }
    }

    fn colour_roulette(&self, what: &str) {
        let mut st = self.st.borrow_mut();
        let mut store = self.store.borrow_mut();
        let current = store.ui().color.clone();
        if what == "roulette" {
            let pool: Vec<&&str> = fl_stream::dares::GIFT_COLOURS.iter().filter(|c| **c != current).collect();
            let pick = pool[(st.core.rand() * pool.len() as f64) as usize % pool.len()].to_string();
            if let Some(c) = st.core.claims.get_mut(&core::Resource::Colour) {
                c.undo = core::Undo::Colour { pick: pick.clone(), was: current };
            }
            store.set_ui_with(|ui| ui.color = pick.clone());
            drop(store);
            drop(st);
            self.toast(&format!("Colour roulette: you are drawing in {pick} for a bit."));
        } else if let Some((pick, was)) = what.split_once('\u{0}') {
            // Put back only if the colour in hand is still the dare's: a colour the streamer chose since is theirs.
            if current == pick {
                let was = was.to_string();
                store.set_ui_with(|ui| ui.color = was);
            }
        }
    }

    /// A gift goes on a new layer of its own, as one undo step. Says so when it could not.
    fn gift(&self, kind: GiftKind) {
        let (name, hello) = match kind {
            GiftKind::Googly => ("Googly eyes", "Googly eyes! One Undo takes them off."),
            GiftKind::Shape => ("Dropped shape", "A shape dropped in. One Undo takes it back."),
            GiftKind::Splat => ("Paint splat", "Splat! One Undo wipes it off."),
        };
        let doc = self.store.borrow().doc().clone();
        if let Some(p) = fl_stream::dares::gift_problem(&doc) {
            return self.toast(p.words());
        }
        let (w, h) = (doc["width"].as_f64().unwrap_or(800.0), doc["height"].as_f64().unwrap_or(600.0));
        let mut rng = {
            let seed = (now() as u64 ^ 0x9e37_79b9) as u32;
            fl_stream::dares::seeded(seed)
        };
        let shapes = match kind {
            GiftKind::Googly => fl_stream::dares::googly_shapes(w, h, &mut rng),
            GiftKind::Shape => fl_stream::dares::drop_shape(w, h, &mut rng, None),
            GiftKind::Splat => fl_stream::dares::splat_shapes(w, h, &mut rng),
        };
        let (layer, drawing) = fl_stream::dares::gift_layer(&doc, name, shapes);
        let did = drawing["id"].as_str().unwrap_or_default().to_string();
        self.store.borrow_mut().update(
            &format!("Audience dare: {}", name.to_lowercase()),
            |d| {
                d.put_key(&fl_doc::path!["drawings"], &did, Some(drawing));
                d.append(&fl_doc::path!["layers"], layer);
            },
            UpdateOpts::default(),
        );
        self.toast(hello);
    }

    /// Jelly wobble: ripples the strokes and paths on the current layer a tiny bit, as one undo step. Says so when there is nothing to move.
    fn wobble(&self) {
        let (doc, layer, frame) = {
            let st = self.store.borrow();
            (st.doc().clone(), st.ui().active_layer_id.clone(), st.ui().frame)
        };
        let Some(drawing) = fl_stream::dares::wobble_target(&doc, layer.as_deref(), frame) else {
            return self.toast("A dare waited: nothing on this layer to wobble.");
        };
        let (w, h) = (doc["width"].as_f64().unwrap_or(800.0), doc["height"].as_f64().unwrap_or(600.0));
        let mut rng = fl_stream::dares::seeded((now() as u64 ^ 0x9e37_79b9) as u32);
        let setup = fl_stream::dares::wobble_setup(w, h, &mut rng);
        wobble_step(&mut self.store.borrow_mut(), &drawing, &setup);
        self.toast("Jelly wobble! One Undo makes it set again.");
    }

    /// Budge the drawing: slides the current key a little way in a random direction (an offset; the drawing is not redrawn), as one
    /// undo step. Says so when there is nothing to move.
    fn budge(&self) {
        let (doc, layer, frame) = {
            let st = self.store.borrow();
            (st.doc().clone(), st.ui().active_layer_id.clone(), st.ui().frame)
        };
        let Some(target) = fl_stream::dares::nudge_target(&doc, layer.as_deref(), frame) else {
            return self.toast("A dare waited: nothing on this layer to budge.");
        };
        let Some(li) = doc["layers"].as_array().and_then(|l| l.iter().position(|l| l["id"] == target.layer_id.as_str())) else { return };
        let (w, h) = (doc["width"].as_f64().unwrap_or(800.0), doc["height"].as_f64().unwrap_or(600.0));
        let mut rng = fl_stream::dares::seeded((now() as u64 ^ 0x9e37_79b9) as u32);
        let step = fl_stream::dares::nudge_step(w, h, &mut rng);
        budge_step(&mut self.store.borrow_mut(), li, &target.cel_id, step);
        self.toast("Budged! One Undo slides it back.");
    }

    /// For pictures only (`FRAMELING_STREAM_DEMO=board,overlay`): the same moment the Electron app's pictures show, made with the real
    /// parts: audience features on, a vote counting, a round going, prompts waiting, and the board or the overlay up.
    fn demo(&self, what: &str) {
        let has = |w: &str| what.split(',').any(|x| x == w);
        let _ = has("prefs");
        self.choices.set_choice("audience.strictness", Some("balanced"));
        self.choices.set_choice("audience.view", Some(if has("covered") { "screen" } else { "capture" }));
        self.choices.set_choice("streamboard.top", Some("normal"));
        self.choices.set_choice("streamboard.front", Some("front"));
        let mut guard = self.st.borrow_mut();
        let st = &mut *guard;
        st.gate.set_on(true, &mut st.core);
        let n = now();
        st.core.now = n;
        if has("board") || has("votes") || has("overlay") {
            let _ = st.core.start_vote(&json!({"question": "Which colour next?", "options": ["Red", "Blue", "Green"]}));
            for i in 100..123u32 {
                let opt = [1, 2, 2, 3, 2][(i % 5) as usize];
                let _ = st.gate.submit("vote.cast", &json!({"option": opt, "voter": format!("demo-{i}")}), n, &mut st.core);
            }
        }
        if has("board") {
            let _ = st.core.start_round(&json!({"word": "a cat in a hat", "ending": "first"}));
            for (g, p) in [("a dog in a hat", "q1"), ("a big fish", "q2"), ("a horse in a barn", "q3")] {
                let _ = st.gate.submit("guess.send", &json!({"guess": g, "player": p}), n, &mut st.core);
            }
            for t in ["a dragon learning to skate", "the moon wearing a hat", "a very tiny boat", "draw your favourite snack"] {
                st.core.jar.add(t);
            }
            // The one in the streamer's hand, as the Electron picture has it.
            st.core.jar.pull_slip(2);
            st.ui.board.open = true;
        }
        if has("overlay") {
            let _ = st.server.open(st.saved.door_port, true);
            st.server.set_overlay_on(true);
            // The same moment the Electron picture has: a dare holding a colour, a countdown, Quill with a snack, a prompt shown.
            let _ = st.core.run_dare("dare.colour", &Value::Null, None);
            let _ = st.core.run_dare("dare.countdown", &json!({"text": null, "seconds": 6}), None);
            st.core.react(fl_stream::quill::Reaction::Snack);
            st.core.jar.add("a hedgehog in a tiny hat");
            st.core.jar.pull_slip(1);
            st.core.jar_shown = st.core.jar.hand.as_ref().map(|h| h.id);
            let url = st.server.overlay_url();
            if let Ok(f) = std::env::var("FRAMELING_STREAM_DEMO_URL") {
                let _ = std::fs::write(f, url);
            }
        }
    }

    // ---------------------------------------------------------------- the overlay

    /// What the overlay may show right now, from where each piece is already held, as plain facts.
    pub fn build_overlay(&self) -> Value {
        let st = self.st.borrow();
        let c = &st.core;
        let n = c.now;
        let mut o = serde_json::Map::new();
        if let Some(t) = &st.theme {
            o.insert("theme".into(), json!({"dark": t.dark, "text": t.text, "raised": t.raised, "accent": t.accent, "line": t.line}));
        }
        if c.test_until > n {
            let u = c.test_until;
            o.insert("quill".into(), json!({"id": u, "anim": "wave", "words": "The overlay is working!", "sign": false, "until": u}));
            o.insert("banner".into(), json!({"text": "This is a test banner", "startedAt": u - core::TEST_MS, "endsAt": u}));
            o.insert("prompt".into(), json!({"id": u, "text": "A test prompt: draw a hedgehog"}));
            return Value::Object(o);
        }
        let quill_wanted = self.choices.current_choice("streamoverlay.quill").as_deref() != Some("hide");
        if let (Some(m), true) = (&c.moment, quill_wanted) {
            if m.until > n && m.anim != "oops" {
                o.insert("quill".into(), json!({"id": m.id, "anim": m.anim, "words": m.words, "sign": m.sign, "until": m.until}));
            }
        }
        if let (Some(t), Some(b)) = (&c.dare.banner, c.claims.get(&core::Resource::Banner)) {
            o.insert("banner".into(), json!({"text": t, "startedAt": b.started, "endsAt": b.ends}));
        }
        if let Some((t, over)) = &c.dare.countdown {
            if *over {
                o.insert("countdown".into(), json!({"text": t, "endsAt": c.dare.countdown_over_until - 2500.0, "over": true, "until": c.dare.countdown_over_until}));
            } else if let Some(cl) = c.claims.get(&core::Resource::Countdown) {
                o.insert("countdown".into(), json!({"text": t, "endsAt": cl.ends, "over": false, "until": cl.ends + 2500.0}));
            }
        }
        let chips: Vec<Value> = c.claims.values().filter(|cl| matches!(cl.resource, core::Resource::View | core::Resource::Colour)).map(|cl| json!({"label": cl.label, "endsAt": cl.ends})).collect();
        o.insert("chips".into(), Value::Array(chips));
        if let Some(h) = &c.jar.hand {
            let mode = self.choices.current_choice("streamoverlay.prompt").unwrap_or_default();
            if c.jar_shown == Some(h.id) || mode == "now" {
                o.insert("prompt".into(), json!({"id": h.id, "text": h.text}));
            }
        }
        if let Some(v) = &c.vote {
            let view = v.view();
            let winner = if let fl_stream::votes::Outcome::Winner(i) = view.outcome { i as i64 } else { -1 };
            o.insert("vote".into(), json!({"status": if view.open { "open" } else { "ended" }, "question": view.question, "options": view.options.iter().enumerate().map(|(i, l)| json!({"label": l, "votes": view.counts.get(i).copied().unwrap_or(0)})).collect::<Vec<_>>(), "endsAt": view.ends_at, "winner": winner}));
        }
        if let Some(t) = self.timer.borrow().clone() {
            o.insert("timer".into(), t);
        }
        Value::Object(o)
    }

    fn push_overlay(&self, n: f64) {
        let due = {
            let st = self.st.borrow();
            st.server.overlay_on() && n - st.last_push >= 120.0
        };
        if !due {
            self.sync_overlay_on();
            return;
        }
        let raw = self.build_overlay();
        let mut st = self.st.borrow_mut();
        st.last_push = n;
        st.server.push_overlay(&raw);
    }

    pub fn start_overlay_test(&self) {
        self.st.borrow_mut().core.test_until = now() + core::TEST_MS;
    }

    // ---------------------------------------------------------------- what the board and the pill read

    pub fn situation(&self) -> fl_stream::board::Situation {
        use fl_stream::board::{Phase, Situation};
        let st = self.st.borrow();
        let c = &st.core;
        let snap = st.gate.snapshot(&st.core);
        let ph = |open: bool, there: bool| if !there { Phase::None } else if open { Phase::Open } else { Phase::Result };
        let vv = c.vote.as_ref().map(|v| v.view());
        let rv = c.round.as_ref().map(|r| r.view());
        Situation {
            vote: ph(c.vote_open(), c.vote.is_some()),
            vote_total: vv.as_ref().map_or(0, |v| v.total),
            guess: ph(c.round_open(), c.round.is_some()),
            guess_players: rv.as_ref().map_or(0, |v| v.players as i64),
            hints_left: rv.as_ref().filter(|v| v.open).map_or(0, |v| v.hints_left as i64),
            jar_count: c.jar.slips.len(),
            jar_hand: c.jar.hand.is_some(),
            audience_on: snap.on,
            drawing_allowed: snap.drawing_allowed,
            waiting: snap.queue.len(),
            dares_going: c.dare_going(),
            pen_mod_on: c.claims.contains_key(&core::Resource::Pen),
            stream_safe: false,
            capture_open: false,
            asks: self.choices.remembered_choice("audience.strictness").is_none() || self.choices.remembered_choice("audience.view").is_none(),
        }
    }
}

/// The one undo step Jelly wobble makes: the strokes and paths of `drawing` rippled.
pub(crate) fn wobble_step(store: &mut Store, drawing: &str, setup: &fl_stream::dares::WobbleSetup) {
    store.update(
        "Audience dare: jelly wobble",
        |d| {
            if let Some(Value::Array(shapes)) = d.at(&fl_doc::path!["drawings", drawing, "shapes"]) {
                fl_stream::dares::wobble_shapes(shapes, setup);
            }
        },
        UpdateOpts::default(),
    );
}

/// The one undo step Budge the drawing makes: the key `cel` of layer number `li` moved by `step`.
pub(crate) fn budge_step(store: &mut Store, li: usize, cel: &str, step: (f64, f64)) {
    store.update(
        "Audience dare: budge",
        |d| {
            if let Some(layer) = d.at(&fl_doc::path!["layers", li]) {
                fl_stream::dares::apply_nudge(layer, cel, step);
            }
        },
        UpdateOpts::default(),
    );
}
