//! Quests in the window (`src/quests/runtime.ts`, `boot.ts`, `commands.ts`): one engine wired to the real app. The store, the commands that ran,
//! the clock and the file that keeps a person's progress. The card, the ring, the badge card and the panel draw from what is kept here.

use super::catalogue::quest_by_id;
use super::effects::{self, Eff};
use super::engine::{QuestEngine, Request, Seen};
use super::place::{Place, Spot};
use super::predicates::{has_ink_at, has_pixel_layer, has_vector_layer, is_bouncing_ball, Doc};
use super::saved::read_saved;
use super::types::{Badge, Event, Probe, Progress, QuestDef, Show, StepDef};
use crate::app::files::quill::Quill;
use crate::app::mascot::choices::praise_text;
use crate::app::mascot::scripts::{StepOpts, step_script};
use crate::app::mascot::timing::Beat;
use crate::app::shell::commands::Handler;
use crate::app::shell::Shell;
use crate::app::tool_options::ToolState;
use egui::Context;
use fl_doc::doc::layers;
use fl_doc::store::Store;
use fl_format::load::Blobs;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

/// Quests whose step cheers are the pixel ones (Chunky! Crisp!): Pixel pal, Shade and shine and the three ways of building a sprite.
const PIXEL_QUESTS: [&str; 5] = ["pixel-pal", "shade-and-shine", "one-tiny-picture", "board-by-board", "cast-on-a-sheet"];

/// How far an arrow key moves the card (Shift: four times as far).
pub const MOVE_STEP: f64 = 24.0;

/// Where the card goes when an arrow key nudges it, kept inside the window with a little room (`nudge` in `QuestBar.tsx`).
pub fn nudged(left: f64, top: f64, w: f64, h: f64, dx: i32, dy: i32, step: f64, view: (f64, f64)) -> (f64, f64) {
    let l = (left + dx as f64 * step).clamp(4.0, (view.0 - w - 4.0).max(4.0));
    let t = (top + dy as f64 * step).clamp(4.0, (view.1 - h - 4.0).max(4.0));
    (l.round(), t.round())
}

/// How long a bare cheer stays, and the badge card.
const CHEER_MS: f64 = 1800.0;
const PARTY_MS: f64 = 9000.0;

/// What the person (or a command) asked of the quests, done at the start of the next frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Play(String),
    Resume,
    Stop,
    ResetAll,
    Back,
    Skip,
    Next,
    ShowMe,
    ClearPraise,
    DismissParty,
    Tuck(bool),
    ToggleTuck,
    Peek(bool),
    CardHome,
    Pin(Spot),
    /// An arrow key on the card's header: which way (-1, 0 or 1 each), and whether Shift made it a bigger step.
    Nudge(i32, i32, bool),
    Help(String),
}

/// What the quests need the window to do.
pub enum HostReq {
    /// Put a new page on screen (asking about unsaved work first), then start the quest.
    MakeDoc { doc: Value, blobs: Blobs, label: String },
    /// Load an example from the New drawing sheet's list.
    LoadTemplate(String),
    /// Click this tool once at a place on the page, as a pen would.
    Click { tool: &'static str, x: f64, y: f64 },
    /// Open the export window with this format card picked.
    ExportFormat(String),
    /// The tile workspace: open a tile, pick the tile to paint with, or paint a row of it.
    Tile(TileReq),
}

/// What a tile step asks of the tile workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileReq {
    Open,
    Pick,
    Stamp,
}

/// What the person has done with the quest card: dragged it somewhere, or tucked it away for a moment.
#[derive(Clone, Debug, Default)]
pub struct CardState {
    /// The quest these belong to. A different quest starts afresh.
    pub quest: Option<String>,
    /// Where it was dragged to, or None to let it find its own place.
    pub pinned: Option<Spot>,
    /// Put out of the way as a small bar.
    pub tucked: bool,
    /// Asked to open although there is no room: shown over whatever hides least.
    pub peek: bool,
}

pub struct Praise {
    pub key: usize,
    pub text: String,
    pub did: Option<String>,
    pub until: Option<f64>,
}

pub struct Party {
    pub key: usize,
    pub quest: &'static QuestDef,
    pub badge: Option<Badge>,
    pub started: f64,
}

/// What the window lets the quests reach.
pub struct Hooks {
    pub tool_state: Rc<RefCell<ToolState>>,
    pub dock: Rc<RefCell<crate::app::dock::state::DockModel>>,
}

pub struct QState {
    pub engine: QuestEngine,
    pub store: Rc<RefCell<Store>>,
    pub hooks: Hooks,
    pub cmds: Vec<Cmd>,
    pub host: Vec<HostReq>,
    pub card: CardState,
    pub praise: Option<Praise>,
    pub praise_n: usize,
    pub party: Option<Party>,
    pub probe: Probe,
    pub quill: Quill,
    pub clock: Instant,
    last_tick: f64,
    file: Option<PathBuf>,
    /// A page is being put on screen for this quest: it starts once the document has been replaced.
    awaiting: Option<(String, u64)>,
    pub show_quill: bool,
    /// What the Show Quill preference was last frame, so switching him off or on gets his goodbye or his welcome back.
    seen_show_quill: Option<bool>,
    pub reduce_motion: bool,
    // What the card remembers between frames.
    pub heights: HashMap<i64, f32>,
    pub placed: Option<Place>,
    pub drag: Option<Spot>,
    /// The step whose panels have been put in view, so it happens once as the step begins.
    pub revealed: Option<(String, String)>,
    pub script: Option<((String, String, usize, bool), Vec<Beat>)>,
    /// What the card pointed at and where the canvas was when last placed, for fading near them.
    pub seen_boxes: Vec<egui::Rect>,
    pub no_room: bool,
    /// The step the card was last shown for, so a new one brings a tucked card back.
    last_step: Option<(String, String, usize)>,
    /// How big the window was when the card was last placed, for keeping a nudged card on screen.
    pub view: (f64, f64),
    /// Things to do a little later (a demo that steps along), by when.
    delayed: Vec<(f64, Eff)>,
    /// A "Show me how" for a picture or a clip (`FRAMELING_QUEST_SHOWME`), when it is due.
    pub show_me_at: Option<f64>,
    /// How many frames have played with the Preview panel open since a step began counting.
    pub preview_frames: u32,
    preview_last: Option<f64>,
}

#[derive(Clone)]
pub struct Quests {
    pub st: Rc<RefCell<QState>>,
}

fn quests_file() -> Option<PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("quests.json"))
}

impl Quests {
    pub fn new(store: Rc<RefCell<Store>>, hooks: Hooks) -> Quests {
        let file = quests_file();
        Quests::with_file(store, hooks, file)
    }

    pub fn with_file(store: Rc<RefCell<Store>>, hooks: Hooks, file: Option<PathBuf>) -> Quests {
        let raw = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        let engine = QuestEngine::new(read_saved(raw.as_deref()));
        let st = QState {
            engine,
            store,
            hooks,
            cmds: Vec::new(),
            host: Vec::new(),
            card: CardState::default(),
            praise: None,
            praise_n: 0,
            party: None,
            probe: Probe::new(),
            quill: Quill::new(),
            clock: Instant::now(),
            last_tick: 0.0,
            file,
            awaiting: None,
            show_quill: true,
            seen_show_quill: None,
            reduce_motion: false,
            heights: HashMap::new(),
            placed: None,
            drag: None,
            revealed: None,
            script: None,
            seen_boxes: Vec::new(),
            no_room: false,
            last_step: None,
            view: (1280.0, 800.0),
            delayed: Vec::new(),
            show_me_at: None,
            preview_frames: 0,
            preview_last: None,
        };
        Quests { st: Rc::new(RefCell::new(st)) }
    }

    /// The commands (palette, menus, keys): open the panel, carry on, tuck the card, let it find its own place, put the quest down.
    pub fn register(&self, shell: &mut Shell) {
        let dock = self.st.borrow().hooks.dock.clone();
        shell.commands.register("quests.open", Handler::new(move || dock.borrow_mut().show_panel("quests")));
        let (a, b) = (self.st.clone(), self.st.clone());
        shell.commands.register("quests.resume", Handler::new(move || a.borrow_mut().cmds.push(Cmd::Resume)).enabled(move || b.borrow().engine.progress().paused.is_some()));
        let (a, b) = (self.st.clone(), self.st.clone());
        shell.commands.register("quests.tuckCard", Handler::new(move || a.borrow_mut().cmds.push(Cmd::ToggleTuck)).enabled(move || b.borrow().engine.progress().active.is_some()).reason(|| Some("Start a quest first.".into())));
        let (a, b) = (self.st.clone(), self.st.clone());
        shell.commands.register("quests.cardHome", Handler::new(move || a.borrow_mut().cmds.push(Cmd::CardHome)).enabled(move || { let s = b.borrow(); s.engine.progress().active.is_some() && s.card.pinned.is_some() }));
        let (a, b) = (self.st.clone(), self.st.clone());
        shell.commands.register("quests.stop", Handler::new(move || a.borrow_mut().cmds.push(Cmd::Stop)).enabled(move || b.borrow().engine.progress().active.is_some()));
    }

    pub fn set_probe(&self, p: Probe) {
        self.st.borrow_mut().probe = p;
    }

    pub fn take_host(&self) -> Vec<HostReq> {
        std::mem::take(&mut self.st.borrow_mut().host)
    }
}

// ---------------------------------------------------------------- the frame

impl QState {
    pub fn now_ms(&self) -> f64 {
        self.clock.elapsed().as_secs_f64() * 1000.0
    }

    /// Looks at the app and hands what it sees to the engine.
    fn with_seen<R>(&mut self, f: impl FnOnce(&mut QuestEngine, &Seen) -> R) -> R {
        let store = self.store.clone();
        let s = store.borrow();
        let root = s.root_doc();
        let now = self.now_ms();
        // What the window reports, and what only the quests count (the frames the preview has played).
        let mut probe = self.probe.clone();
        probe.preview_frames = self.preview_frames;
        let seen = Seen {
            doc: s.doc(),
            blobs: &s.blobs,
            root: &root,
            ui: s.ui(),
            version: s.version,
            doc_version: s.doc_version,
            undo_label: s.undo_label(),
            can_redo: s.can_redo(),
            last_change_was_view: s.last_change_was_view(),
            probe: &probe,
            now_ms: now,
        };
        f(&mut self.engine, &seen)
    }

    /// Does what the quests were asked, notices what the person did, and carries out what the engine asks for. Called once a frame.
    pub fn frame(&mut self, ctx: &Context, shell: &mut Shell) {
        self.show_quill = shell.prefs.show_quill;
        self.reduce_motion = shell.prefs.reduce_motion;
        self.quill_switched(shell);
        // Commands that ran since last time are things a step may be waiting for.
        for id in shell.take_ran() {
            self.with_seen(|e, s| e.note_command(&id, s));
        }
        for c in std::mem::take(&mut self.cmds) {
            self.run_cmd(c, ctx, shell);
        }
        self.start_when_loaded();
        self.count_preview_frames();
        self.run_delayed(shell);
        if self.show_me_at.is_some_and(|at| self.now_ms() >= at) {
            self.show_me_at = None;
            self.cmds.push(Cmd::ShowMe);
        }
        // The document or the app moved on.
        self.with_seen(|e, s| e.on_state(s));
        self.settle(shell);
        // Every half second: what is not in the document (the export window), and the quiet hint.
        let now = self.now_ms();
        if self.engine.progress().active.is_some() {
            if now - self.last_tick >= 500.0 {
                self.last_tick = now;
                self.with_seen(|e, s| e.tick(s));
                self.settle(shell);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        self.handle_events(ctx, shell.prefs.sounds && !cfg!(test), shell.prefs.sound_volume);
        if let Some(save) = self.engine.take_save() {
            if let Some(f) = &self.file {
                crate::app::shell::prefs::write_atomic(f, save.as_bytes());
            }
        }
        // A bare cheer goes by itself, and so does the badge card.
        if self.praise.as_ref().and_then(|p| p.until).is_some_and(|u| now >= u) {
            self.praise = None;
        }
        if self.party.as_ref().is_some_and(|p| now - p.started >= PARTY_MS) {
            self.party = None;
        }
        let step_now = self.engine.current().map(|(q, s, i)| (q.id.clone(), s.id.clone(), i));
        if step_now != self.last_step {
            // A different quest starts with a fresh card; a new step brings a tucked card back.
            let quest = step_now.as_ref().map(|x| x.0.clone());
            if self.card.quest != quest {
                self.card = CardState { quest, ..CardState::default() };
            } else if self.card.tucked || self.card.peek {
                self.card.tucked = false;
                self.card.peek = false;
            }
            self.last_step = step_now;
        }
    }

    /// Frames that play while the Preview panel is on screen are the ones the pixel preview step counts as watched.
    fn count_preview_frames(&mut self) {
        let (playing, frame) = {
            let s = self.store.borrow();
            (s.ui().playing, s.ui().frame)
        };
        if !playing {
            self.preview_last = None;
            return;
        }
        let shown = self.hooks.dock.borrow().is_visible("preview");
        if shown && self.preview_last.is_some_and(|l| l != frame) {
            self.preview_frames += 1;
        }
        self.preview_last = Some(frame);
    }

    /// Does what a demo left for a little later.
    fn run_delayed(&mut self, shell: &mut Shell) {
        if self.delayed.is_empty() {
            return;
        }
        let now = self.now_ms();
        let due: Vec<Eff> = {
            let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.delayed).into_iter().partition(|(at, _)| *at <= now);
            self.delayed = rest;
            due.into_iter().map(|(_, e)| e).collect()
        };
        for e in due {
            self.apply(&e, shell);
        }
    }

    /// Switching Quill off in Preferences: he is sad for a moment on a toast, waves a brave goodbye, then goes. Switching him back on gets a cheer.
    fn quill_switched(&mut self, shell: &mut Shell) {
        use crate::app::ask::{Kind, ToastOpts};
        use crate::app::mascot::scripts::{SAD_HOLD_SHORT, goodbye_script, goodbye_short, welcome_back};
        let was = self.seen_show_quill.replace(self.show_quill);
        match (was, self.show_quill) {
            (Some(true), false) => {
                let o = ToastOpts { quill: Some(Some(goodbye_script(true))), farewell: true, duration_ms: Some((SAD_HOLD_SHORT + 4000.0) as u64), ..Default::default() };
                shell.asks.toast(&goodbye_short(), o);
            }
            (Some(false), true) => {
                let o = ToastOpts { kind: Some(Kind::Success), quill: Some(Some(vec![Beat::new("cheer"), Beat::new("cheer")])), ..Default::default() };
                shell.asks.toast(&welcome_back(), o);
            }
            _ => {}
        }
    }

    fn run_cmd(&mut self, c: Cmd, ctx: &Context, shell: &mut Shell) {
        match c {
            Cmd::Play(id) => self.play(&id),
            Cmd::Resume => self.resume(),
            Cmd::Stop => {
                self.engine.stop();
                self.praise = None;
            }
            Cmd::ResetAll => {
                self.engine.reset_all();
                self.praise = None;
            }
            Cmd::Back => {
                self.with_seen(|e, s| e.back(s));
                self.settle(shell);
            }
            Cmd::Skip => {
                self.with_seen(|e, s| e.skip(s));
                self.settle(shell);
            }
            Cmd::Next => {
                self.with_seen(|e, s| e.next(s));
                self.settle(shell);
            }
            Cmd::ShowMe => self.show_me(shell),
            Cmd::ClearPraise => self.praise = None,
            Cmd::DismissParty => self.party = None,
            Cmd::Tuck(on) => {
                self.card.tucked = on;
                self.card.peek = false;
            }
            Cmd::ToggleTuck => {
                self.card.tucked = !self.card.tucked;
                self.card.peek = false;
            }
            Cmd::Peek(on) => self.card.peek = on,
            Cmd::CardHome => self.card.pinned = None,
            Cmd::Pin(s) => self.card.pinned = Some(Spot { left: s.left.round(), top: s.top.round() }),
            Cmd::Nudge(dx, dy, big) => {
                if let Some(p) = self.placed {
                    let k = MOVE_STEP * if big { 4.0 } else { 1.0 };
                    let (left, top) = nudged(p.left, p.top, p.w, p.h, dx, dy, k, self.view);
                    self.card.pinned = Some(Spot { left, top });
                }
            }
            Cmd::Help(topic) => crate::app::help::ask(ctx, &topic, None),
        }
    }

    // ------------------------------------------------------------ starting and putting down

    /// Gets the document ready (asking before anything is thrown away), then starts the quest. A page that is ready already starts it at once.
    pub fn play(&mut self, id: &str) {
        let Some(q) = quest_by_id(id) else { return };
        self.party = None;
        let loads = self.store.borrow().loads;
        match self.page_for(q) {
            None => {
                self.begin(id);
            }
            Some((doc, blobs, label)) => {
                self.awaiting = Some((id.to_string(), loads));
                self.host.push(HostReq::MakeDoc { doc, blobs, label });
            }
        }
    }

    fn begin(&mut self, id: &str) -> bool {
        self.praise = None;
        let started = self.with_seen(|e, s| e.start(id, None, s));
        started
    }

    /// Once the new page is on screen the quest starts on it. If the person said no to the question about unsaved work, nothing happens.
    fn start_when_loaded(&mut self) {
        let Some((id, loads)) = self.awaiting.clone() else { return };
        if self.store.borrow().loads > loads {
            self.awaiting = None;
            self.begin(&id);
        }
    }

    /// Picks up the quest that was put down. When the open document no longer suits it, starts that quest again from the top.
    pub fn resume(&mut self) {
        let Some(p) = self.engine.progress().paused.clone() else { return };
        let Some(q) = quest_by_id(&p.id) else { return };
        self.party = None;
        let ready = {
            let s = self.store.borrow();
            ready(q, Doc { v: s.doc(), blobs: &s.blobs })
        };
        if ready {
            self.praise = None;
            self.with_seen(|e, s| e.resume(s));
        } else {
            self.play(&p.id);
        }
    }

    /// The page this quest wants, or None when the open one will do.
    fn page_for(&self, q: &QuestDef) -> Option<(Value, Blobs, String)> {
        let s = self.store.borrow();
        super::pages::page_for(q, s.doc(), &s.blobs)
    }

    // ------------------------------------------------------------ what the engine asks for

    /// Carries out the set-ups the engine asked for, and tells it when they are done, until it is not waiting any more.
    fn settle(&mut self, shell: &mut Shell) {
        let mut guard = 0;
        while self.engine.needs_enter() && guard < 60 {
            guard += 1;
            for r in self.engine.take_requests() {
                let Request::Enter { quest, step } = r;
                for e in effects::enter(&quest, &step) {
                    self.apply(&e, shell);
                }
            }
            self.with_seen(|e, s| e.entered(s));
        }
    }

    fn show_me(&mut self, shell: &mut Shell) {
        let Some((q, s, _)) = self.engine.current() else { return };
        let (qid, sid) = (q.id.as_str(), s.id.as_str());
        let show = self.with_seen(|e, s| e.show_me(s));
        match show {
            Some(Show::Command(id)) => shell.request(id),
            Some(Show::Custom) => {
                for e in effects::show(qid, sid) {
                    self.apply(&e, shell);
                }
            }
            _ => {}
        }
        self.with_seen(|e, s| e.check_now(s));
        self.settle(shell);
    }

    /// One small change to the app.
    fn apply(&mut self, e: &Eff, shell: &mut Shell) {
        let store = self.store.clone();
        match e {
            Eff::Tool(t) => store.borrow_mut().set_ui_with(|u| u.tool = t.to_string()),
            Eff::Frame(f) => store.borrow_mut().set_ui_with(|u| u.frame = *f),
            Eff::LastFrame => {
                let last = (store.borrow().doc().get("length").and_then(Value::as_f64).unwrap_or(1.0) - 1.0).max(0.0);
                store.borrow_mut().set_ui_with(|u| u.frame = last);
            }
            Eff::OnionOn => store.borrow_mut().set_ui_with(|u| u.onion.enabled = true),
            Eff::Panel(id) => self.hooks.dock.borrow_mut().show_panel(id),
            Eff::Colours(a, b) => store.borrow_mut().set_ui_with(|u| {
                u.color = a.to_string();
                u.fill_color = Some(b.to_string());
                u.stroke_on = true;
            }),
            Eff::WellA => store.borrow_mut().set_ui_with(|u| u.active_well = fl_doc::colour::WELL_A.into()),
            Eff::VisibleA => store.borrow_mut().set_ui_with(|u| {
                // White paint on white paper looks like nothing happened, so start with a colour that shows. The usual dark ink is swapped for the sunny yellow the step talks about.
                if !u.stroke_on || u.color.eq_ignore_ascii_case("#ffffff") || u.color.eq_ignore_ascii_case(fl_doc::colour::DEFAULT_STROKE) || u.color.eq_ignore_ascii_case(fl_doc::colour::START_A) {
                    u.color = fl_doc::colour::DEFAULT_FILL.into();
                    u.stroke_on = true;
                }
            }),
            Eff::PickLayer(name) => {
                let id = layers(store.borrow().doc()).iter().find(|l| l.get("name").and_then(Value::as_str) == Some(name)).and_then(|l| l.get("id")).and_then(Value::as_str).map(str::to_string);
                if let Some(id) = id {
                    store.borrow_mut().set_ui_with(|u| u.active_layer_id = Some(id));
                }
            }
            Eff::PickCamera => {
                let id = layers(store.borrow().doc()).iter().find(|l| l.get("kind").and_then(Value::as_str) == Some("camera")).and_then(|l| l.get("id")).and_then(Value::as_str).map(str::to_string);
                if let Some(id) = id {
                    store.borrow_mut().set_ui_with(|u| u.active_layer_id = Some(id));
                }
            }
            Eff::ShadeLighter(on) => self.hooks.tool_state.borrow_mut().pixel.shade_lighter = *on,
            Eff::NextGap => {
                use crate::app::draw::bucket::Gap;
                let mut ts = self.hooks.tool_state.borrow_mut();
                ts.fill.gap = match ts.fill.gap {
                    Gap::None => Gap::Small,
                    Gap::Small => Gap::Medium,
                    Gap::Medium => Gap::Large,
                    Gap::Large => Gap::None,
                };
                ts.version += 1;
            }
            Eff::Mirror(m) => {
                use fl_pixel::ink::Symmetry;
                let mut ts = self.hooks.tool_state.borrow_mut();
                ts.pixel.symmetry = match *m {
                    "v" => Symmetry::V,
                    "both" => Symmetry::Both,
                    "off" => Symmetry::Off,
                    _ => Symmetry::H,
                };
                ts.version += 1;
            }
            Eff::SquashFrame => {
                let f = super::predicates::squash_frame(store.borrow().doc());
                store.borrow_mut().set_ui_with(|u| u.frame = f);
            }
            Eff::DrawBall(dx) => self.draw_ball(*dx, shell),
            Eff::Nudge(dx) => self.nudge(*dx, shell),
            Eff::LoadBouncingBall => self.host.push(HostReq::LoadTemplate("bouncing-ball".into())),
            Eff::PixelRing => self.demo_pixel_ring(shell),
            Eff::PixelBlob => self.demo_pixel_blob(shell),
            Eff::PixelBack => self.demo_pixel_back(shell),
            Eff::PixelTweak => self.demo_pixel_tweak(shell),
            Eff::PixelShade => self.demo_pixel_shade(shell),
            Eff::TileWave => self.demo_tile_wave(shell),
            Eff::Bucket => {
                let (x, y) = self.bucket_spot();
                self.host.push(HostReq::Click { tool: "fill", x, y });
            }
            Eff::TileOpen => self.host.push(HostReq::Tile(TileReq::Open)),
            Eff::TilePick => self.host.push(HostReq::Tile(TileReq::Pick)),
            Eff::TileStamp => self.host.push(HostReq::Tile(TileReq::Stamp)),
            Eff::Command(id) => shell.request(id),
            Eff::OpenExport(f) => self.host.push(HostReq::ExportFormat(f.to_string())),
            Eff::OpenExamples => {
                if !is_bouncing_ball(store.borrow().doc()) {
                    shell.request("file.openExample");
                }
            }
            Eff::Scrub => {
                let (from, last) = {
                    let s = store.borrow();
                    (s.ui().frame, (s.doc().get("length").and_then(Value::as_f64).unwrap_or(1.0) - 1.0).max(0.0))
                };
                let now = self.now_ms();
                for i in 1..=5 {
                    self.delayed.push((now + 140.0 * i as f64, Eff::Frame((from + i as f64).min(last))));
                }
            }
            Eff::PreviewReset => {
                self.preview_frames = 0;
                self.preview_last = None;
            }
            Eff::PreviewWatch => self.preview_frames += 24,
            Eff::GlowSize => self.demo_glow_size(shell),
            Eff::LightAdd => self.demo_light_add(shell),
            Eff::GlowFlicker => self.demo_glow_flicker(shell),
        }
    }

    /// A loop of stroke points, ends meeting, with a very slight wobble so it looks drawn and not stamped (`drawDemoBall`).
    fn draw_ball(&mut self, dx: f64, shell: &mut Shell) {
        use crate::app::draw::edit::{EditCx, EditOpts, edit_active_drawing};
        let store = self.store.clone();
        let (w, h, brush, colour) = {
            let s = store.borrow();
            let d = s.doc();
            (fl_doc::doc::num(d, "width"), fl_doc::doc::num(d, "height"), serde_json::to_value(&s.ui().brush).unwrap_or(Value::Null), s.ui().color.clone())
        };
        let (r, cx, cy) = (w.min(h) * 0.12, w * 0.35 + dx, h * 0.5);
        let n = 36;
        let points: Vec<Value> = (0..=n)
            .map(|i| {
                let a = i as f64 / n as f64 * std::f64::consts::TAU;
                let wob = 1.0 + (a * 3.0).sin() * 0.015;
                serde_json::json!({"x": cx + a.cos() * r * wob, "y": cy + a.sin() * r * wob, "p": 0.5})
            })
            .collect();
        let shape = serde_json::json!({"id": fl_doc::doc::uid("s"), "type": "stroke", "points": points, "brush": brush, "color": colour, "opacity": 1});
        let mut tracing = None;
        let mut cx = EditCx { choices: &shell.prefs_win.choices, tracing: &mut tracing, answers: None };
        edit_active_drawing(&mut store.borrow_mut(), &mut cx, "Draw stroke", EditOpts { coalesce: None, adds: true, pixel: false, tilemap: false }, |d, t| {
            d.append(&fl_doc::path!["drawings", t.drawing_id.as_str(), "shapes"], shape);
        });
    }

    /// Slides everything on the current drawing along a little (`nudgeDrawing`).
    fn nudge(&mut self, dx: f64, shell: &mut Shell) {
        use crate::app::draw::edit::{EditCx, EditOpts, edit_active_drawing};
        fn shift(v: &mut Value, dx: f64) {
            let add = |p: &mut Value, k: &str| {
                if let Some(x) = p.get(k).and_then(Value::as_f64) {
                    p[k] = serde_json::json!(x + dx);
                }
            };
            match v.get("type").and_then(Value::as_str) {
                Some("instance") | Some("text") | Some("particles") => {
                    if let Some(t) = v.get_mut("transform") {
                        add(t, "x");
                    }
                }
                Some("stroke") => {
                    if let Some(pts) = v.get_mut("points").and_then(Value::as_array_mut) {
                        pts.iter_mut().for_each(|p| add(p, "x"));
                    }
                }
                _ => {
                    if let Some(paths) = v.get_mut("paths").and_then(Value::as_array_mut) {
                        for sub in paths {
                            if let Some(pts) = sub.get_mut("points").and_then(Value::as_array_mut) {
                                for p in pts {
                                    add(p, "x");
                                    for c in ["c1", "c2"] {
                                        if let Some(c) = p.get_mut(c).filter(|c| c.is_object()) {
                                            add(c, "x");
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        let store = self.store.clone();
        let mut tracing = None;
        let mut cx = EditCx { choices: &shell.prefs_win.choices, tracing: &mut tracing, answers: None };
        edit_active_drawing(&mut store.borrow_mut(), &mut cx, "Nudge drawing", EditOpts { coalesce: None, adds: false, pixel: false, tilemap: false }, |d, t| {
            if let Some(Value::Array(shapes)) = d.at(&fl_doc::path!["drawings", t.drawing_id.as_str(), "shapes"]) {
                shapes.iter_mut().for_each(|s| shift(s, dx));
            }
        });
    }

    // ------------------------------------------------------------ what happened

    fn handle_events(&mut self, ctx: &Context, sounds: bool, volume: f64) {
        use crate::app::edit::cue::{play, Cue};
        for e in self.engine.take_events() {
            match e {
                Event::Start { .. } | Event::Stop { .. } => self.praise = None,
                Event::Step { quest, step, skipped: false, .. } => {
                    let (pixel, did) = (PIXEL_QUESTS.contains(&quest.as_str()), quest_by_id(&quest).and_then(|q| q.steps.iter().find(|s| s.id == step)).and_then(|s| s.did.clone()));
                    self.praise_n += 1;
                    let now = self.now_ms();
                    // A card waits for Next; a bare cheer gets out of the way on its own.
                    self.praise = Some(Praise { key: self.praise_n, text: praise_text(pixel, self.praise_n), until: did.is_none().then_some(now + CHEER_MS), did });
                    if sounds {
                        play(Cue::Step, volume);
                    }
                    ctx.request_repaint();
                }
                Event::Step { .. } => {}
                Event::Finish { quest, badge } => {
                    self.praise = None;
                    self.praise_n += 1;
                    if let Some(q) = quest_by_id(&quest) {
                        let badge = badge.and_then(|b| q.badge.clone().filter(|x| x.id == b));
                        self.party = Some(Party { key: self.praise_n, quest: q, badge, started: self.now_ms() });
                    }
                    if sounds {
                        play(Cue::Celebrate, volume);
                    }
                    ctx.request_repaint();
                }
            }
        }
    }

    // ------------------------------------------------------------ what the card says

    /// The quest and step being played, with the numbers the card shows.
    pub fn playing(&self) -> Option<(&'static QuestDef, &'static StepDef, usize)> {
        self.engine.current()
    }

    pub fn progress(&self) -> &Progress {
        self.engine.progress()
    }

    /// Quill's script for this step: a cheer if the last one was just done, talk, point at the ring, then idle. Kept for as long as the step, the
    /// cheer and the hint stay as they are, so it does not start over whenever the ring comes and goes.
    pub fn script_for(&mut self, quest: &QuestDef, step: &StepDef, pointing: bool) -> Vec<Beat> {
        let key = (quest.id.clone(), step.id.clone(), self.praise.as_ref().map(|p| p.key).unwrap_or(0), self.engine.progress().hint && step.hint.is_some());
        if let Some((k, b)) = &self.script {
            if *k == key {
                return b.clone();
            }
        }
        let beats = step_script(&step.say, StepOpts { cheer: self.praise.is_some(), pointing, hint: key.3 });
        self.script = Some((key, beats.clone()));
        beats
    }
}

// ---------------------------------------------------------------- is the page right for the quest

/// Does the open document suit the quest it was put down in? (`ready` of each quest.)
pub fn ready(q: &QuestDef, doc: Doc) -> bool {
    let d = doc.v;
    let named = |n: &str| layers(d).iter().any(|l| l.get("name").and_then(Value::as_str) == Some(n));
    match q.id.as_str() {
        "first-animation" | "fill-it-in" | "first-tween" | "particle-party" | "say-it-with-text" => has_vector_layer(d),
        "bouncing-ball" => is_bouncing_ball(d),
        "pixel-pal" | "shade-and-shine" | "tiles" => has_pixel_layer(d),
        "bones-and-pose" => named("Forearm") && named("Upper arm"),
        "make-it-glow" => named("Lantern") && named("Light"),
        "camera-move" => ["Far hills", "Near hills", "Ground"].iter().all(|n| named(n)),
        "one-tiny-picture" | "board-by-board" | "cast-on-a-sheet" => is_pixel_doc(d),
        _ => true,
    }
}

/// Is the page all pixel art? (`isPixelDoc`: a pixel layer, and no vector layer but a picture to trace or a rig.)
pub fn is_pixel_doc(d: &Value) -> bool {
    let mut pixel = 0;
    for l in layers(d) {
        match l.get("kind").and_then(Value::as_str) {
            Some("pixel") => pixel += 1,
            Some("vector") if l.get("reference").is_none_or(|r| r.is_null() || r == &Value::Bool(false)) && l.get("rig").is_none_or(Value::is_null) => return false,
            _ => {}
        }
    }
    pixel > 0
}

/// Nothing drawn yet on a vector page at this frame.
pub fn blank_vector(doc: Doc, frame: f64) -> bool {
    has_vector_layer(doc.v) && !layers(doc.v).iter().any(|l| l.get("cels").and_then(Value::as_array).is_some_and(|c| !c.is_empty())) && !has_ink_at(doc, frame)
}
