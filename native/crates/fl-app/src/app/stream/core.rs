//! What the streaming parts hold while Frameling runs, and what each audience action does: the one vote, the one round, the jar,
//! the lasting dares, Quill's turns. It is the gate's `Host`: the gate decides when and whether, this does the thing. Everything that
//! needs the document, the canvas or the toasts is left as a `Todo` for the frame to do (it has them; this has not).

use fl_doc::choices::Choices;
use fl_stream::dares;
use fl_stream::gate::Run;
use fl_stream::guess::{self, Round};
use fl_stream::jar::Jar;
use fl_stream::penmods;
use fl_stream::quill::{self, Pile, Reaction, Recent};
use fl_stream::votes::{self, AgainWay, NoIdWay, Vote, Ways};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Resource {
    View,
    Banner,
    Countdown,
    Colour,
    Pen,
}

/// What putting a lasting dare back means.
#[derive(Clone, Debug, PartialEq)]
pub enum Undo {
    None,
    View,
    Colour { pick: String, was: String },
    Pen,
}

#[derive(Clone, Debug)]
pub struct Claim {
    pub id: String,
    pub label: String,
    pub resource: Resource,
    pub started: f64,
    pub ends: f64,
    pub ctl: Option<u64>,
    pub undo: Undo,
}

/// What the canvas is asked to do to the view (the dares that change how the screen looks).
#[derive(Clone, Debug, PartialEq)]
pub enum ViewOp {
    /// Remember how the page is turned and zoomed, to give it back.
    Save,
    Flip,
    Turn(f64),
    Zoom,
    Shake(f64),
    /// Drain the colour from the drawing area (true), or give it back (false).
    Grey(bool),
    /// Put the turn, the zoom and the shake back as they were.
    Restore,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GiftKind {
    Googly,
    Shape,
    Splat,
}

pub enum Todo {
    Toast(String),
    Command(String),
    Gift(GiftKind),
    /// Jelly wobble and Budge the drawing: they move what is on the current layer a little, as one undo step.
    Wobble,
    Budge,
    Colour(String),
    /// A prompt is in the jar or out of it: the kept copy follows.
    JarChanged,
}

/// What Quill says on screen, in his toast and on the overlay.
#[derive(Clone, Debug)]
pub struct Moment {
    pub id: i64,
    pub anim: String,
    pub words: String,
    pub sign: bool,
    pub until: f64,
}

/// A question to the streamer about somebody else's words. The words are covered until read (unless only the capture window is seen).
#[derive(Clone, Debug)]
pub struct Question {
    pub text: String,
    pub covered: Option<String>,
    pub yes: String,
    pub no: String,
    pub then: Then,
    pub until: f64,
    pub read: bool,
}

#[derive(Clone, Debug)]
pub enum Then {
    Sign(String),
    Banner { text: String },
    Countdown { text: String, seconds: Option<u32> },
    Name(quill::Turn),
    /// Words to read and nothing to decide.
    Read,
}

#[derive(Clone, Debug, Default)]
pub struct DareScreen {
    pub banner: Option<String>,
    pub countdown: Option<(String, bool)>,
    pub countdown_over_until: f64,
}

pub struct Core {
    pub choices: Choices,
    pub now: f64,
    pub vote: Option<Vote>,
    pub round: Option<Round>,
    pub peek_until: f64,
    pub said_hot: bool,
    pub jar: Jar,
    pub jar_shown: Option<u64>,
    pub last_add_at: Option<f64>,
    pub claims: HashMap<Resource, Claim>,
    pub dare: DareScreen,
    pub todo: Vec<Todo>,
    /// What the canvas is asked to do to the view, in order.
    pub view_ops: Vec<ViewOp>,
    /// Lasting runs the gate should hear have settled: (ctl, ok).
    pub settled: Vec<(u64, bool)>,
    pub pile: Pile,
    pub recent: Recent,
    pub declined: quill::Names,
    pub welcome_gap_until: f64,
    pub welcome_waiting_name: bool,
    pub moment: Option<Moment>,
    pub moment_id: i64,
    pub question: Option<Question>,
    pub test_until: f64,
    pub features_off: HashSet<String>,
    pub dares_off: HashSet<String>,
    pub penmods_off: HashSet<String>,
    pub reduce_motion: bool,
    /// Doors the gate opened or closed since the frame last looked: (id, open).
    pub door_events: Vec<(String, bool)>,
    seed: u64,
    spin_from: Option<f64>,
}

pub const TEST_MS: f64 = 7000.0;
pub const GAP_MS: f64 = 500.0;

impl Core {
    pub fn new(choices: Choices) -> Core {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1;
        Core {
            choices,
            now: 0.0,
            vote: None,
            round: None,
            peek_until: 0.0,
            said_hot: false,
            jar: Jar::new(),
            jar_shown: None,
            last_add_at: None,
            claims: HashMap::new(),
            dare: DareScreen::default(),
            todo: vec![],
            view_ops: vec![],
            settled: vec![],
            pile: Pile::default(),
            recent: Recent::new(),
            declined: quill::Names::new(quill::DECLINED_CAP),
            welcome_gap_until: 0.0,
            welcome_waiting_name: false,
            moment: None,
            moment_id: 0,
            question: None,
            test_until: 0.0,
            features_off: HashSet::new(),
            dares_off: HashSet::new(),
            penmods_off: HashSet::new(),
            reduce_motion: false,
            door_events: vec![],
            seed,
            spin_from: None,
        }
    }

    pub fn rand(&mut self) -> f64 {
        // xorshift64*: plenty for picking a line or a spot.
        self.seed ^= self.seed >> 12;
        self.seed ^= self.seed << 25;
        self.seed ^= self.seed >> 27;
        (self.seed.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn choice(&self, id: &str) -> Option<String> {
        self.choices.current_choice(id)
    }

    pub fn feature_on(&self, id: &str) -> bool {
        !self.features_off.contains(id)
    }

    pub fn ways(&self) -> Ways {
        Ways { again: if self.choice("votes.again").as_deref() == Some("latest") { AgainWay::Latest } else { AgainWay::First }, no_id: if self.choice("votes.noId").as_deref() == Some("count") { NoIdWay::Count } else { NoIdWay::Refuse } }
    }

    pub fn names_allowed_guess(&self) -> bool {
        self.choice("guess.winnerName").as_deref() == Some("show")
    }

    pub fn names_mode(&self) -> &'static str {
        match self.choice("quillreacts.names").as_deref() {
            Some("ask") => "ask",
            Some("never") => "never",
            _ => "say",
        }
    }

    /// Whether secrets and unread words are covered right now: unless only the capture window is seen (`audience/spoilers.ts`).
    pub fn covering(&self) -> bool {
        self.choice("audience.view").as_deref() != Some("capture")
    }

    // ---------------------------------------------------------------- Quill

    fn set_moment(&mut self, anim: &str, words: String, sign: bool, ms: u64) {
        self.moment_id += 1;
        self.moment = Some(Moment { id: self.moment_id, anim: anim.into(), words, sign, until: self.now + ms as f64 });
    }

    /// Quill reacts. Returns the words he said.
    pub fn react(&mut self, which: Reaction) -> String {
        let r = self.rand();
        let words = quill::pick(&which.lines(), r).cloned().unwrap_or_default();
        self.set_moment(which.overlay_anim(), words.clone(), false, which.ms());
        words
    }

    /// Quill says something at a moment of his own (a game round, say).
    pub fn quill_says(&mut self, id: &str, anim: &str, vars: &[(&str, &str)]) {
        let r = self.rand();
        if let Some(words) = quill::pick(&quill::lines(id, vars), r).cloned() {
            self.moment_id += 1;
            // Not on the overlay: it is his own words for the streamer.
            self.moment = Some(Moment { id: self.moment_id, anim: anim.into(), words, sign: false, until: self.now + 4200.0 });
        }
    }

    pub fn show_sign(&mut self, text: &str) {
        self.set_moment("holding", text.to_string(), true, quill::SIGN_UP_MS);
    }

    /// Stop: whatever Quill is showing the audience comes down now, and nobody waiting is welcomed.
    pub fn stop_welcomes(&mut self) {
        self.pile = Pile::default();
        self.moment = None;
        if matches!(&self.question, Some(Question { then: Then::Name(_) | Then::Sign(_), .. })) {
            self.question = None;
        }
        self.welcome_waiting_name = false;
    }

    /// Asks the streamer a question with somebody else's words in it. A new question drops the old one.
    pub fn ask(&mut self, text: String, covered: Option<&str>, yes: &str, no: &str, then: Then, wait_ms: u64) {
        self.moment = None;
        self.question = Some(Question { text, covered: covered.map(String::from), yes: yes.into(), no: no.into(), then, until: self.now + wait_ms as f64, read: false });
    }

    /// The streamer pressed one of the two buttons (or the time ran out: `yes` is None).
    pub fn answer(&mut self, yes: Option<bool>) {
        let Some(q) = self.question.take() else { return };
        match (q.then, yes) {
            (Then::Sign(t), Some(true)) => self.show_sign(&t),
            (Then::Banner { text }, Some(true)) => self.hold_banner(&text),
            (Then::Countdown { text, seconds }, Some(true)) => self.hold_countdown(&text, seconds),
            (Then::Name(t), a) => {
                let named = a == Some(true);
                if a == Some(false) {
                    if let Some(n) = &t.name {
                        quill::add_name(&mut self.declined, n);
                    }
                }
                self.play_turn(&t, named);
            }
            _ => {}
        }
    }

    fn play_turn(&mut self, t: &quill::Turn, named: bool) {
        let r = self.rand();
        let words = quill::welcome_words(t, named, r);
        let look = quill::look_for(t.kind);
        self.set_moment(look.moment, words, false, look.ms);
        self.welcome_gap_until = self.now + look.ms as f64 + GAP_MS;
        self.welcome_waiting_name = false;
    }

    /// Quill's next turn, when he is free: a crowd is a number, never a pile of him.
    fn welcome_tick(&mut self) {
        if self.welcome_waiting_name || self.now < self.welcome_gap_until || self.question.is_some() {
            return;
        }
        let Some(t) = quill::take_turn(&mut self.pile) else { return };
        match self.names_mode() {
            "ask" if t.name.is_some() => {
                let text = quill::ask_words(&t);
                self.welcome_waiting_name = true;
                self.ask(text, Some(UNREAD_NAME), "Say it", "Leave the name out", Then::Name(t), quill::SIGN_ASK_MS);
            }
            mode => {
                let named = t.name.is_some() && mode == "say";
                self.play_turn(&t, named);
            }
        }
    }

    // ---------------------------------------------------------------- the vote

    pub fn start_vote(&mut self, raw: &Value) -> Result<(), String> {
        if let Some(v) = &self.vote {
            return Err(if v.is_open() { "A vote is already going. End it first.".into() } else { "Close the last result first.".into() });
        }
        let setup = votes::clean_setup(raw)?;
        self.vote = Some(Vote::new(setup, self.now, None));
        Ok(())
    }

    pub fn end_vote(&mut self) {
        if let Some(v) = self.vote.as_mut().filter(|v| v.is_open()) {
            v.end(self.now);
        }
    }

    pub fn close_vote(&mut self) {
        if let Some(v) = self.vote.as_mut() {
            v.end(self.now);
        }
        self.vote = None;
    }

    pub fn vote_open(&self) -> bool {
        self.vote.as_ref().is_some_and(|v| v.is_open())
    }

    // ---------------------------------------------------------------- the round

    pub fn start_round(&mut self, raw: &Value) -> Result<(), String> {
        if let Some(r) = &self.round {
            return Err(if r.is_open() { "A round is already going. Reveal it first.".into() } else { "Close the last result first.".into() });
        }
        let setup = guess::clean_setup(raw)?;
        self.round = Some(Round::new(setup, self.now, None));
        self.said_hot = false;
        self.peek_until = 0.0;
        Ok(())
    }

    /// Ends the round and shows the word. Quill joins in: a cheer for a winner, a shrug for nobody.
    pub fn end_round(&mut self, why: guess::Reason) {
        let Some(r) = self.round.as_mut().filter(|r| r.is_open()) else { return };
        r.end(why, self.now);
        self.peek_until = 0.0;
        let v = r.view();
        if let Some(w) = v.winner {
            match w.name {
                Some(n) => self.quill_says("stream.guess.winNamed", "cheer", &[("name", &n)]),
                None => self.quill_says("stream.guess.win", "cheer", &[]),
            }
        } else {
            self.quill_says("stream.guess.nobody", "oops", &[]);
        }
    }

    pub fn close_round(&mut self) {
        if let Some(r) = self.round.as_mut() {
            r.forget(self.now);
        }
        self.round = None;
        self.peek_until = 0.0;
    }

    pub fn round_open(&self) -> bool {
        self.round.as_ref().is_some_and(|r| r.is_open())
    }

    pub fn give_hint(&mut self) -> bool {
        let r = self.rand();
        let ok = self.round.as_mut().filter(|r| r.is_open()).is_some_and(|rd| rd.hint(r));
        ok
    }

    /// Why the word cannot be peeked at right now, in plain words, or None when it can.
    pub fn peek_why(&self) -> Option<&'static str> {
        if !self.round_open() {
            return Some("No round is going right now.");
        }
        if self.covering() {
            return Some("Your viewers might see this window, so the word stays hidden. You can change that in Preferences > Streaming.");
        }
        if self.choice("guess.peek").as_deref() != Some("allow") {
            return Some("You chose to keep the word hidden while a round runs (Preferences > Streaming).");
        }
        None
    }

    /// Starts a peek: the panel shows the word for a few seconds and then hides it again.
    pub fn peek(&mut self) -> bool {
        if self.peek_why().is_some() {
            return false;
        }
        self.peek_until = self.now + 3000.0;
        true
    }

    // ---------------------------------------------------------------- what stops

    /// Kill, or the switch going off: nothing is left counting, going or waiting, and the pen and the view are put back.
    pub fn stop_everything(&mut self) {
        if self.vote_open() {
            self.close_vote();
        }
        if self.round_open() {
            self.close_round();
        }
        self.stop_dares();
        self.stop_welcomes();
    }

    // ---------------------------------------------------------------- lasting dares

    fn claim(&mut self, resource: Resource, id: &str, label: &str, ms: f64, ctl: Option<u64>, undo: Undo) {
        self.release(resource);
        let c = Claim { id: id.into(), label: label.into(), resource, started: self.now, ends: self.now + ms, ctl, undo };
        self.claims.insert(resource, c);
    }

    /// Lets go of one resource right now, if something holds it.
    pub fn release(&mut self, resource: Resource) {
        let Some(c) = self.claims.remove(&resource) else { return };
        match c.undo {
            Undo::View => self.view_ops.push(ViewOp::Restore),
            Undo::Colour { pick, was } => self.todo.push(Todo::Colour(format!("{}\u{0}{}", pick, was))),
            Undo::Pen => {}
            Undo::None => {}
        }
        match resource {
            Resource::Banner => self.dare.banner = None,
            Resource::Countdown => {
                self.dare.countdown = None;
            }
            Resource::View => self.spin_from = None,
            _ => {}
        }
        if let Some(ctl) = c.ctl {
            self.settled.push((ctl, true));
        }
        if resource == Resource::Pen {
            crate::app::stream::pen::set(None);
        }
    }

    pub fn release_all(&mut self) {
        let all: Vec<Resource> = self.claims.keys().copied().collect();
        for r in all {
            self.release(r);
        }
        self.dare.banner = None;
        self.dare.countdown = None;
        self.dare.countdown_over_until = 0.0;
    }

    pub fn stop_dares(&mut self) {
        self.release_all();
    }

    pub fn dare_going(&self) -> bool {
        !self.claims.is_empty() || self.dare.banner.is_some() || self.dare.countdown.is_some()
    }

    fn hold_banner(&mut self, text: &str) {
        let ms = dares::dare_ms(1.0, self.choice("dares.length").as_deref());
        self.dare.banner = Some(text.to_string());
        self.claim(Resource::Banner, "dare.challenge", "Challenge", ms, None, Undo::None);
    }

    fn hold_countdown(&mut self, text: &str, seconds: Option<u32>) {
        let ms = seconds.map_or(dares::dare_ms(1.0, self.choice("dares.length").as_deref()), |s| s as f64 * 1000.0);
        self.dare.countdown = Some((text.to_string(), false));
        self.claim(Resource::Countdown, "dare.countdown", "Countdown", ms, None, Undo::None);
    }

    /// A pen modifier goes on for as long as it lasts.
    pub fn run_penmod(&mut self, m: &penmods::PenModDef, ctl: Option<u64>) {
        let ms = dares::dare_ms(m.factor, self.choice("dares.length").as_deref());
        self.claim(Resource::Pen, m.id, m.label, ms, ctl, Undo::Pen);
        crate::app::stream::pen::set(Some(m.effect));
        self.todo.push(Todo::Toast(format!("{}: {} The chip at the top right ends it.", m.label, m.feel)));
    }

    /// Runs one dare. `ctl` names the run for the gate (None for the streamer's own try).
    pub fn run_dare(&mut self, id: &str, payload: &Value, ctl: Option<u64>) -> Run {
        let ms = |s: &Core, f: f64| dares::dare_ms(f, s.choice("dares.length").as_deref());
        match id {
            "dare.flip" => {
                let m = ms(self, 1.0);
                self.claim(Resource::View, id, "Flipped view", m, ctl, Undo::View);
                self.view_ops.push(ViewOp::Save);
                self.view_ops.push(ViewOp::Flip);
            }
            "dare.spin" => {
                let m = ms(self, 1.0);
                self.claim(Resource::View, id, "Spinning view", m, ctl, Undo::View);
                self.view_ops.push(ViewOp::Save);
                self.spin_from = Some(self.now);
            }
            "dare.shake" => {
                if self.reduce_motion {
                    self.todo.push(Todo::Toast("A dare waited: Reduce motion is on, so the screen stayed still.".into()));
                    return Run::Done;
                }
                let m = ms(self, 0.5);
                self.claim(Resource::View, id, "Shaking screen", m, ctl, Undo::View);
                self.view_ops.push(ViewOp::Save);
            }
            "dare.zoom" => {
                let m = ms(self, 0.66);
                self.claim(Resource::View, id, "Zoomed in", m, ctl, Undo::View);
                self.view_ops.push(ViewOp::Save);
                self.view_ops.push(ViewOp::Zoom);
            }
            "dare.grey" => {
                let m = ms(self, 1.0);
                self.claim(Resource::View, id, "Greyscale view", m, ctl, Undo::View);
                self.view_ops.push(ViewOp::Grey(true));
            }
            "dare.challenge" => match payload.get("text").and_then(Value::as_str) {
                Some(t) => {
                    let text = t.to_string();
                    self.ask(format!("Chat would like this on your screen: \u{201c}{text}\u{201d}"), Some(UNREAD_WORDS), "Put it up", "Not that one", Then::Banner { text }, 15_000);
                    return Run::Done;
                }
                None => {
                    let r = self.rand();
                    let t = dares::CHALLENGES[(r * dares::CHALLENGES.len() as f64) as usize % dares::CHALLENGES.len()];
                    self.hold_banner(t);
                    if let Some(c) = ctl {
                        self.claims.get_mut(&Resource::Banner).map(|b| b.ctl = Some(c));
                    }
                }
            },
            "dare.countdown" => {
                let seconds = payload.get("seconds").and_then(Value::as_u64).map(|s| s as u32);
                match payload.get("text").and_then(Value::as_str) {
                    Some(t) => {
                        let text = t.to_string();
                        self.ask(format!("Chat would like this on your screen: \u{201c}{text}\u{201d}"), Some(UNREAD_WORDS), "Put it up", "Not that one", Then::Countdown { text, seconds }, 15_000);
                        return Run::Done;
                    }
                    None => {
                        self.hold_countdown("Beat the clock", seconds);
                        if let Some(c) = ctl {
                            self.claims.get_mut(&Resource::Countdown).map(|b| b.ctl = Some(c));
                        }
                    }
                }
            }
            "dare.googly" => self.todo.push(Todo::Gift(GiftKind::Googly)),
            "dare.shape" => self.todo.push(Todo::Gift(GiftKind::Shape)),
            "dare.splat" => self.todo.push(Todo::Gift(GiftKind::Splat)),
            "dare.jelly" => self.todo.push(Todo::Wobble),
            "dare.budge" => self.todo.push(Todo::Budge),
            "dare.colour" => {
                let m = ms(self, 1.0);
                // The colour in hand is read when the frame does it.
                self.claim(Resource::Colour, id, "Colour roulette", m, ctl, Undo::Colour { pick: String::new(), was: String::new() });
                self.todo.push(Todo::Colour("roulette".into()));
            }
            _ => return Run::Failed,
        }
        if ctl.is_some() && self.claims.values().any(|c| c.ctl == ctl) { Run::Lasting } else { Run::Done }
    }

    /// Every frame: dares whose time is up are put back, the spin turns a little more, Quill's next turn starts, a question that
    /// nobody answered goes.
    pub fn tick(&mut self, now: f64) {
        self.now = now;
        let due: Vec<Resource> = self.claims.iter().filter(|(_, c)| c.ends <= now).map(|(r, _)| *r).collect();
        for r in due {
            let was_countdown = r == Resource::Countdown;
            let text = self.dare.countdown.as_ref().map(|c| c.0.clone());
            self.release(r);
            if was_countdown {
                // Time! for a moment, unless something newer has taken the place.
                if let Some(t) = text {
                    self.dare.countdown = Some((t, true));
                    self.dare.countdown_over_until = now + 2500.0;
                }
            }
        }
        if self.dare.countdown.as_ref().is_some_and(|c| c.1) && now >= self.dare.countdown_over_until {
            self.dare.countdown = None;
        }
        if let (Some(from), Some(c)) = (self.spin_from, self.claims.get(&Resource::View)) {
            if c.id == "dare.spin" {
                let done = ((now - from) / (c.ends - c.started)).clamp(0.0, 1.0);
                self.view_ops.push(ViewOp::Turn(360.0 * done));
            }
        }
        if self.claims.get(&Resource::View).is_some_and(|c| c.id == "dare.shake") {
            self.view_ops.push(ViewOp::Shake(now));
        }
        if self.moment.as_ref().is_some_and(|m| m.until <= now) {
            self.moment = None;
        }
        if let Some(q) = &self.question {
            if q.until <= now {
                self.answer(None);
            }
        }
        // The vote and the round end by themselves when their time is up.
        if let Some(v) = self.vote.as_ref().filter(|v| v.is_open()) {
            if v.view().ends_at.is_some_and(|e| e <= now) {
                self.end_vote();
            }
        }
        if let Some(r) = self.round.as_ref().filter(|r| r.is_open()) {
            if r.view().ends_at.is_some_and(|e| e <= now) {
                self.end_round(guess::Reason::Timeup);
            }
        }
        if self.peek_until > 0.0 && now >= self.peek_until {
            self.peek_until = 0.0;
        }
        self.welcome_tick();
    }
}

pub const UNREAD_WORDS: &str = "Chat sent some words for your screen. Read them first.";
pub const UNREAD_SIGN: &str = "Chat sent Quill a sign to hold up. Read it first.";
pub const UNREAD_MESSAGE: &str = "A message came in from your stream tool. Read it first.";
pub const UNREAD_NAME: &str = "Somebody new is here, and Quill would like to say their name. Read it first.";
