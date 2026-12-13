//! Asking the first time (`ChoiceDialog.tsx` and `toast.ts`). A choice with no answer asks with a sheet; a choice that can act at
//! once does the usual thing and says so in a toast with a Change button. `Queue` is what the sheet and the toasts are drawn from;
//! `install` hands the choices store the three ways it asks (`setChoiceAsker`, `setGentleTeller`, `setWearyNotice`), so
//! `with_choice` asks the way today's does. The pictures are in `sheet.rs` and `toast.rs`; the shell draws them as overlays.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use fl_doc::choices::{Answer, ChoiceDef, Choices, Reply};

use crate::app::mascot::timing::Beat;

use crate::app::shell::prefs::{config_dir, write_atomic};

pub mod sheet;
pub mod toast;

#[cfg(test)]
mod tests;

/// What a toast is about: the mark on its left edge and its icon. (The warning and error kinds are for the features that refuse something.)
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Info,
    Success,
    Warn,
    Error,
}

/// A button on a toast: pressing it dismisses the toast and runs this.
#[derive(Clone)]
pub struct Action {
    pub label: String,
    pub run: Rc<dyn Fn()>,
}

impl Action {
    pub fn new(label: &str, run: impl Fn() + 'static) -> Action {
        Action { label: label.into(), run: Rc::new(run) }
    }
}

#[derive(Clone)]
pub struct Toast {
    pub id: u64,
    pub msg: String,
    pub kind: Kind,
    pub action: Option<Action>,
    /// A second button beside `action`, for a question or a way on ("Open Behaviour").
    pub decline: Option<Action>,
    /// How long it stays. Zero keeps it until it is dismissed.
    pub duration: Duration,
    /// When the clock started (paused while the pointer is on it).
    pub born: Instant,
    /// Quill on the toast, playing this (warnings and errors have him say oops). None leaves him out.
    pub quill: Option<Vec<Beat>>,
    /// His goodbye: he shows even though Show Quill is now off, plays once, then goes.
    pub farewell: bool,
}

#[derive(Default)]
pub struct ToastOpts {
    pub kind: Option<Kind>,
    pub action: Option<Action>,
    pub decline: Option<Action>,
    /// In milliseconds. Default 4000, or 7000 with an action; 0 keeps it.
    pub duration_ms: Option<u64>,
    /// What Quill does on it: nothing given means the usual (oops on a warning or an error, nobody on the rest); `Some(None)` leaves him out.
    pub quill: Option<Option<Vec<Beat>>>,
    /// His goodbye: see `Toast::farewell`.
    pub farewell: bool,
}

/// Something the shell has to do for a sheet or a toast: they can't open Preferences or the help themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    OpenPrefs(String),
    Help { topic: String, anchor: Option<String> },
}

/// The sheet waiting for an answer.
pub struct Sheet {
    pub def: ChoiceDef,
    reply: Option<Reply>,
    /// The answer the radio group is on.
    pub value: String,
    pub remember: bool,
    /// The first sheet a person ever meets carries the button that answers them all.
    pub first: bool,
    counted: bool,
}

/// How a feature tells the queue about the document's history, so a toast's Change can take the usual thing back: a number that
/// changes whenever the history does, and a way to undo the last step. Without them a Change only changes what is remembered.
#[derive(Clone)]
pub struct History {
    pub marker: Rc<dyn Fn() -> u64>,
    pub undo: Rc<dyn Fn()>,
}

struct Inner {
    sheets: VecDeque<Sheet>,
    toasts: Vec<Toast>,
    next_id: u64,
    /// The sheets a person has met so far.
    met: u32,
    persist: bool,
    requests: Vec<Request>,
    history: Option<History>,
}

/// A handle on what is waiting to be shown. Cloning shares it.
#[derive(Clone)]
pub struct Queue {
    inner: Rc<RefCell<Inner>>,
}

const MAX_VISIBLE: usize = 4;

pub fn met_path() -> Option<std::path::PathBuf> {
    config_dir().map(|d| d.join("sheets-met.txt"))
}

fn read_met() -> u32 {
    met_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}

pub fn questions(n: usize) -> String {
    if n == 1 { "1 question".into() } else { format!("{n} questions") }
}

/// The words on the button that answers them all (`usualAnswersLabel`).
pub fn usual_label(n: usize) -> String {
    format!("Answer all {} the usual way and stop asking", questions(n))
}

impl Queue {
    /// `persist`: how many sheets have been met is kept in the settings folder (tests keep it in memory).
    pub fn new(persist: bool) -> Queue {
        let met = if persist { read_met() } else { 0 };
        Queue { inner: Rc::new(RefCell::new(Inner { sheets: VecDeque::new(), toasts: Vec::new(), next_id: 1, met, persist, requests: Vec::new(), history: None })) }
    }

    /// The host calls this once it has a document, so a toast's Change can take the usual thing back.
    #[allow(dead_code)]
    pub fn set_history(&self, h: Option<History>) {
        self.inner.borrow_mut().history = h;
    }

    // ---- sheets

    /// A question arrives. One that comes while another is up waits its turn, rather than taking its place and leaving it unanswered.
    pub fn put_question(&self, def: &ChoiceDef, reply: Reply) {
        let value = def.highlight.clone().unwrap_or_else(|| def.default.clone());
        self.inner.borrow_mut().sheets.push_back(Sheet { def: def.clone(), reply: Some(reply), value, remember: def.remember_off != Some(true), first: false, counted: false });
    }

    pub fn has_sheet(&self) -> bool {
        !self.inner.borrow().sheets.is_empty()
    }

    /// What the sheet on show is, as a copy to draw from. Counts it as met the first time it is shown.
    pub fn front(&self) -> Option<(ChoiceDef, String, bool, bool)> {
        let mut i = self.inner.borrow_mut();
        let met = i.met;
        let persist = i.persist;
        let s = i.sheets.front_mut()?;
        // A one-off pick (every option is for this time only, like "which artboard?") has nothing to remember, so it isn't
        // counted as a question met, and never carries "answer them all the usual way".
        let pick_only = s.def.options.iter().all(|o| o.once == Some(true));
        if !s.counted && pick_only {
            s.counted = true;
            s.first = false;
        }
        if !s.counted {
            s.counted = true;
            s.first = met == 0;
            let n = met + 1;
            i.met = n;
            if persist {
                if let Some(p) = met_path() {
                    write_atomic(&p, n.to_string().as_bytes());
                }
            }
        }
        let s = i.sheets.front()?;
        Some((s.def.clone(), s.value.clone(), s.remember, s.first))
    }

    pub fn pick(&self, value: &str) {
        if let Some(s) = self.inner.borrow_mut().sheets.front_mut() {
            s.value = value.to_string();
        }
    }

    pub fn set_remember(&self, on: bool) {
        if let Some(s) = self.inner.borrow_mut().sheets.front_mut() {
            s.remember = on;
        }
    }

    /// The sheet on show is answered (`Some`) or closed without an answer (`None`). The next one waiting comes up.
    pub fn finish(&self, answer: Option<Answer>) {
        let reply = {
            let mut i = self.inner.borrow_mut();
            i.sheets.pop_front().and_then(|mut s| s.reply.take())
        };
        if let Some(r) = reply {
            r(answer);
        }
    }

    /// OK: what the sheet is on, remembered or not.
    pub fn ok(&self) {
        let a = self.inner.borrow().sheets.front().map(|s| Answer { value: s.value.clone(), remember: s.remember });
        if a.is_some() {
            self.finish(a);
        }
    }

    // ---- toasts

    pub fn toast(&self, msg: &str, o: ToastOpts) -> u64 {
        let mut i = self.inner.borrow_mut();
        let id = i.next_id;
        i.next_id += 1;
        let ms = o.duration_ms.unwrap_or(if o.action.is_some() { 7000 } else { 4000 });
        let kind = o.kind.unwrap_or(Kind::Info);
        // Quill only turns up on toasts that say no or that something went wrong, unless one asks for him.
        let quill = match o.quill {
            // After a little performance he settles into idle, unless it is his goodbye (he goes when it is done).
            Some(q) => q.map(|b| if o.farewell { b } else { crate::app::mascot::timing::to_beats(&b, Some("idle")) }),
            None if matches!(kind, Kind::Warn | Kind::Error) => Some(crate::app::mascot::timing::to_beats_named("oops", Some("idle"))),
            None => None,
        };
        i.toasts.push(Toast { id, msg: msg.into(), kind, action: o.action, decline: o.decline, duration: Duration::from_millis(ms), born: Instant::now(), quill, farewell: o.farewell });
        let extra = i.toasts.len().saturating_sub(MAX_VISIBLE);
        i.toasts.drain(..extra);
        id
    }

    pub fn dismiss(&self, id: u64) {
        self.inner.borrow_mut().toasts.retain(|t| t.id != id);
    }

    pub fn toasts(&self) -> Vec<Toast> {
        self.inner.borrow().toasts.clone()
    }

    /// Restarts a toast's clock (the pointer is on it).
    pub fn hold(&self, id: u64) {
        if let Some(t) = self.inner.borrow_mut().toasts.iter_mut().find(|t| t.id == id) {
            t.born = Instant::now();
        }
    }

    /// Takes off the toasts whose time is up. Returns when the next one is.
    pub fn sweep(&self) -> Option<Duration> {
        let mut i = self.inner.borrow_mut();
        i.toasts.retain(|t| t.duration.is_zero() || t.born.elapsed() < t.duration);
        i.toasts.iter().filter(|t| !t.duration.is_zero()).map(|t| t.duration.saturating_sub(t.born.elapsed())).min()
    }

    pub fn request(&self, r: Request) {
        self.inner.borrow_mut().requests.push(r);
    }

    pub fn take_requests(&self) -> Vec<Request> {
        std::mem::take(&mut self.inner.borrow_mut().requests)
    }

    // ---- what the choices store asks with

    /// Hands the store its three ways of asking. Call it once, on the store the app keeps.
    pub fn install(&self, choices: &Choices) {
        let q = self.clone();
        choices.set_asker(Some(Rc::new(move |def, reply| q.put_question(def, reply))));
        let (q, c) = (self.clone(), choices.clone());
        choices.set_gentle_teller(Some(Rc::new(move |def, value, run, undo, not_remembered| q.tell(&c, def, value, run, undo, not_remembered))));
        let (q, c) = (self.clone(), choices.clone());
        choices.set_weary_notice(Some(Rc::new(move |def, value| {
            let label = def.options.iter().find(|o| o.value == value).map(|o| o.label.clone()).unwrap_or_else(|| value.to_string());
            let id = def.id.clone();
            let c = c.clone();
            q.toast(
                &format!("You closed \"{}\" twice, so it used \"{}\" without asking. It won't ask again until you restart.", def.title, label),
                ToastOpts { action: Some(Action::new("Ask me again", move || c.ask_me_again(&id))), ..Default::default() },
            );
        })));
    }

    fn marker(&self) -> Option<u64> {
        let h = self.inner.borrow().history.clone();
        h.map(|h| (h.marker)())
    }

    /// A choice that would have asked: the usual thing happens, a toast says so, and Change puts the question after the fact.
    fn tell(&self, choices: &Choices, def: &ChoiceDef, value: &str, run: Rc<dyn Fn(&str)>, undo: Option<Rc<dyn Fn()>>, not_remembered: bool) {
        let before = self.marker();
        run(value);
        let after = self.marker();
        // Nothing happened (a locked layer, say): nothing to tell, and nothing to remember.
        if undo.is_none() && before.is_some() && after == before {
            choices.set_choice(&def.id, None);
            return;
        }
        let did = def.options.iter().find(|o| o.value == value).and_then(|o| o.did.clone()).unwrap_or_else(|| def.title.clone());
        let msg = if not_remembered { format!("{did} You closed that question twice, so it won't ask again until you restart.") } else { did };
        let (q, c, def, value) = (self.clone(), choices.clone(), def.clone(), value.to_string());
        let change = Action::new("Change", move || {
            let (q2, c2, def2, value2, run2, undo2) = (q.clone(), c.clone(), def.clone(), value.clone(), run.clone(), undo.clone());
            c.ask_again(&def.id, Some(&value), None, move |r| {
                let Some(r) = r else { return };
                let once = def2.options.iter().find(|o| o.value == r.value).is_some_and(|o| o.once == Some(true));
                c2.set_choice(&def2.id, if r.remember && !once { Some(&r.value) } else { None });
                if r.value == value2 {
                    return;
                }
                // Take the usual thing back and do it the other way, if it is still the last thing that happened.
                if let Some(u) = undo2 {
                    u();
                } else if let Some(h) = q2.inner.borrow().history.clone() {
                    if Some((h.marker)()) == after {
                        (h.undo)();
                    } else {
                        return;
                    }
                } else {
                    return;
                }
                run2(&r.value);
            });
        });
        self.toast(&msg, ToastOpts { action: Some(change), ..Default::default() });
    }

    /// "Answer all the questions the usual way", with an Undo and a way to Preferences. Returns how many.
    pub fn answer_usual(&self, choices: &Choices) -> usize {
        let ids = choices.set_usual_answers();
        let n = ids.len();
        let (q, c) = (self.clone(), choices.clone());
        let undo = Action::new("Undo", move || {
            c.forget_answers(&ids);
            q.toast(&format!("Put back. Those {} will ask again.", questions(n)), ToastOpts::default());
        });
        let q = self.clone();
        let open = Action::new("Open Behaviour", move || q.request(Request::OpenPrefs("behaviour".into())));
        self.toast(&format!("Answered {} the usual way. Nothing will ask now.", questions(n)), ToastOpts { kind: Some(Kind::Success), action: Some(undo), decline: Some(open), duration_ms: Some(12000), ..Default::default() });
        n
    }
}

/// A choice's help is a topic id, with `#heading` to land on one part of it.
pub fn help_target(help: &str) -> (String, Option<String>) {
    match help.split_once('#') {
        Some((t, a)) => (t.to_string(), (!a.is_empty()).then(|| a.to_string())),
        None => (help.to_string(), None),
    }
}
