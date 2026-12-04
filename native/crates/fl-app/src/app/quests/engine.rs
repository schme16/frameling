//! The quest engine (`src/quests/engine.ts`): plays one quest at a time, ticking steps off as the document changes or a command runs. It knows
//! nothing about windows. The app tells it what it sees (`Seen`) and carries out what it asks for (a step's own set-up, "Show me how").

use super::catalogue::quest_by_id;
use super::checks::{Ctx, Entry, Snap, done as check_done};
use super::predicates::Doc;
use super::saved::{Saved, progress_from, saved_json};
use super::types::{Event, Paused, Probe, Progress, QuestDef, Show, StepDef};
use fl_doc::store::UiState;
use serde_json::Value;
use std::collections::HashSet;

pub const DEFAULT_HINT_AFTER: f64 = 20.0;

/// What the app looks like right now, handed to the engine with every call that needs to look.
pub struct Seen<'a> {
    pub doc: &'a Value,
    pub blobs: &'a fl_format::load::Blobs,
    /// The file's own document (a tile open for drawing is a small one inside it).
    pub root: &'a Value,
    pub ui: &'a UiState,
    /// Changes whenever anything does (the store's version), so the engine can tell a new state from the same one.
    pub version: u64,
    /// Changes only when the document does.
    pub doc_version: u64,
    /// The label of the newest undo step.
    pub undo_label: Option<&'a str>,
    /// True after an undo, when the newest label is old news.
    pub can_redo: bool,
    /// True when the newest change was only a look at another artboard, so it left no edit behind.
    pub last_change_was_view: bool,
    pub probe: &'a Probe,
    /// Milliseconds on any steady clock.
    pub now_ms: f64,
}

/// What the engine asks the app to do for it.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// A step's own set-up (turn onion skin on, pick the brush), to run before the engine takes its "how things stood" snapshot, then `entered`.
    Enter { quest: String, step: String },
}

struct Run {
    quest: &'static QuestDef,
    index: usize,
    entry: Entry,
    last_activity: f64,
    ran: HashSet<String>,
    edits: Vec<String>,
    frames: Vec<f64>,
    probe_key: (Option<String>, bool, Option<String>),
    /// Whether this step may finish. A step you went back to starts unarmed: if what it asks for is already true, it waits until that stops
    /// being true, so you can really do it again.
    armed: bool,
    /// Its set-up has been asked for and not yet carried out.
    awaiting_enter: bool,
}

fn key_of(p: &Probe) -> (Option<String>, bool, Option<String>) {
    let (a, b, c) = p.watched();
    (a.map(str::to_string), b, c.map(str::to_string))
}

#[derive(Default)]
pub struct QuestEngine {
    progress: Progress,
    run: Option<Run>,
    last_version: u64,
    last_doc_version: u64,
    events: Vec<Event>,
    requests: Vec<Request>,
    saved: Option<String>,
    dirty: bool,
}

impl QuestEngine {
    pub fn new(saved: Option<Saved>) -> QuestEngine {
        QuestEngine { progress: progress_from(saved), ..QuestEngine::default() }
    }

    // ---------------------------------------------------------------- reading

    pub fn progress(&self) -> &Progress {
        &self.progress
    }

    /// The quest, step and step number being played.
    pub fn current(&self) -> Option<(&'static QuestDef, &'static StepDef, usize)> {
        self.run.as_ref().map(|r| (r.quest, &r.quest.steps[r.index], r.index))
    }

    /// Everything that happened since last asked (for the cheers and the badge card).
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// Set-ups the app has to carry out, then call `entered`.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    pub fn needs_enter(&self) -> bool {
        self.run.as_ref().is_some_and(|r| r.awaiting_enter)
    }

    /// What was last written down, for the tests.
    #[cfg(test)]
    pub fn saved_json(&self) -> Option<&str> {
        self.saved.as_deref()
    }

    /// What to write to disk now, if the progress changed since it was last taken.
    pub fn take_save(&mut self) -> Option<String> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        self.saved.clone()
    }

    // ---------------------------------------------------------------- playing

    /// Begins a quest at a step (the first by default). Replaces any quest already running. False for a quest that isn't there.
    pub fn start(&mut self, id: &str, step: Option<usize>, seen: &Seen) -> bool {
        let Some(quest) = quest_by_id(id).filter(|q| !q.steps.is_empty()) else { return false };
        let index = step.unwrap_or(0).min(quest.steps.len() - 1);
        self.last_version = seen.version;
        self.last_doc_version = seen.doc_version;
        self.patch(|p| {
            p.active = Some(id.to_string());
            p.step = index;
            p.paused = None;
            p.hint = false;
            let kept: Vec<String> = if index == 0 { Vec::new() } else { p.done.get(id).cloned().unwrap_or_default().into_iter().take(index).collect() };
            p.done.insert(id.to_string(), kept);
        });
        self.events.push(Event::Start { quest: id.to_string() });
        self.begin(quest, index, seen);
        self.check(seen);
        true
    }

    /// Puts the quest down, remembering where it was so `resume` can pick it up.
    pub fn stop(&mut self) {
        let Some(r) = self.run.take() else { return };
        self.requests.clear();
        let (id, step) = (r.quest.id.to_string(), r.index);
        self.patch(|p| {
            p.active = None;
            p.paused = Some(Paused { id, step });
            p.hint = false;
        });
        self.events.push(Event::Stop { quest: r.quest.id.to_string() });
    }

    /// Goes back to a quest that was put down. False when there isn't one.
    pub fn resume(&mut self, seen: &Seen) -> bool {
        let Some(p) = self.progress.paused.clone() else { return false };
        self.start(&p.id, Some(p.step), seen)
    }

    /// Counts the current step as done without it being done. On the last step it just ends the quest, with no badge.
    pub fn skip(&mut self, seen: &Seen) {
        let Some(last) = self.run.as_ref().map(|r| r.index >= r.quest.steps.len() - 1) else { return };
        if last {
            self.stop();
            self.patch(|p| p.paused = None);
            return;
        }
        self.finish_step(true, seen);
        self.check(seen);
    }

    /// Goes back one step to try it again. The step you land on counts as not done, and its snapshot is taken fresh.
    pub fn back(&mut self, seen: &Seen) -> bool {
        let Some(r) = &self.run else { return false };
        if r.index == 0 {
            return false;
        }
        let (quest, index) = (r.quest, r.index - 1);
        let step_id = quest.steps[index].id.clone();
        self.patch(|p| {
            p.step = index;
            p.hint = false;
            if let Some(d) = p.done.get_mut(quest.id.as_str()) {
                d.retain(|x| *x != step_id);
            } else {
                p.done.insert(quest.id.clone(), Vec::new());
            }
        });
        self.begin(quest, index, seen);
        if let Some(r) = &mut self.run {
            r.armed = false;
        }
        self.check(seen);
        true
    }

    /// "Next" for a step with no check of its own.
    pub fn next(&mut self, seen: &Seen) {
        if self.run.as_ref().is_some_and(|r| !r.quest.steps[r.index].has_done) {
            self.finish_step(false, seen);
        }
        self.check(seen);
    }

    /// "Show me how": says what to do for the step, and counts as something being done. The app does it, then calls `check_now`.
    pub fn show_me(&mut self, seen: &Seen) -> Option<&'static Show> {
        let r = self.run.as_ref()?;
        let show = &r.quest.steps[r.index].show;
        if *show == Show::None {
            return None;
        }
        self.touch(seen.now_ms);
        Some(show)
    }

    /// Looks at the step again (after "Show me how" did its work).
    pub fn check_now(&mut self, seen: &Seen) {
        self.check(seen);
    }

    /// A command ran.
    pub fn note_command(&mut self, id: &str, seen: &Seen) {
        let Some(r) = &mut self.run else { return };
        r.ran.insert(id.to_string());
        self.touch(seen.now_ms);
        self.check(seen);
    }

    /// Called every second or so: notices things that aren't in the document (the export dialog), and the quiet hint.
    pub fn tick(&mut self, seen: &Seen) {
        let Some(r) = &mut self.run else { return };
        if r.awaiting_enter {
            return;
        }
        let key = key_of(seen.probe);
        let moved = key != r.probe_key;
        if moved {
            r.probe_key = key;
            self.touch(seen.now_ms);
        }
        self.check(seen);
        let Some(cur) = &self.run else { return };
        let step = &cur.quest.steps[cur.index];
        let wait = step.hint_after.unwrap_or(DEFAULT_HINT_AFTER) * 1000.0;
        let quiet = step.hint.is_some() && seen.now_ms - cur.last_activity >= wait;
        if quiet != self.progress.hint {
            self.patch(|p| p.hint = quiet);
        }
    }

    /// Forgets every badge and finished quest.
    pub fn reset_all(&mut self) {
        self.stop();
        self.patch(|p| *p = Progress::default());
    }

    /// The document or the app moved on: notices what a step is waiting for.
    pub fn on_state(&mut self, seen: &Seen) {
        let doc_changed = seen.doc_version != self.last_doc_version;
        let same = seen.version == self.last_version;
        let Some(r) = &mut self.run else {
            self.last_version = seen.version;
            self.last_doc_version = seen.doc_version;
            return;
        };
        if r.awaiting_enter || same {
            return;
        }
        self.last_version = seen.version;
        self.last_doc_version = seen.doc_version;
        if !r.frames.contains(&seen.ui.frame) {
            r.frames.push(seen.ui.frame);
        }
        // A new edit (not an undo or redo coming back round) leaves its label on top of the undo stack.
        if doc_changed && !seen.can_redo && !seen.last_change_was_view {
            r.edits.push(seen.undo_label.unwrap_or("").to_string());
        }
        self.touch(seen.now_ms);
        self.check(seen);
    }

    /// A step's own set-up has been carried out: take the snapshot of how things stand, and look at the step.
    pub fn entered(&mut self, seen: &Seen) {
        let Some(r) = &mut self.run else { return };
        if !r.awaiting_enter {
            return;
        }
        r.awaiting_enter = false;
        self.last_version = seen.version;
        self.last_doc_version = seen.doc_version;
        r.entry = Entry { doc: seen.doc.clone(), ui: seen.ui.clone(), probe: seen.probe.clone() };
        r.ran.clear();
        r.edits.clear();
        r.frames = vec![seen.ui.frame];
        r.probe_key = key_of(seen.probe);
        r.last_activity = seen.now_ms;
        self.check(seen);
    }

    // ---------------------------------------------------------------- inside

    fn begin(&mut self, quest: &'static QuestDef, index: usize, seen: &Seen) {
        let step = &quest.steps[index];
        self.last_version = seen.version;
        self.last_doc_version = seen.doc_version;
        self.run = Some(Run {
            quest,
            index,
            entry: Entry { doc: seen.doc.clone(), ui: seen.ui.clone(), probe: seen.probe.clone() },
            last_activity: seen.now_ms,
            ran: HashSet::new(),
            edits: Vec::new(),
            frames: vec![seen.ui.frame],
            probe_key: key_of(seen.probe),
            armed: true,
            awaiting_enter: step.has_enter,
        });
        if step.has_enter {
            self.requests.push(Request::Enter { quest: quest.id.clone(), step: step.id.clone() });
        }
        if self.progress.hint {
            self.patch(|p| p.hint = false);
        }
        self.patch(|p| p.step = index);
    }

    fn touch(&mut self, now: f64) {
        let Some(r) = &mut self.run else { return };
        r.last_activity = now;
        if self.progress.hint {
            self.patch(|p| p.hint = false);
        }
    }

    /// Looks at the current step, and carries on down the list while each one turns out to be done already.
    fn check(&mut self, seen: &Seen) {
        let mut guard = 0;
        loop {
            let Some(r) = &mut self.run else { break };
            if r.awaiting_enter || guard >= 50 {
                break;
            }
            guard += 1;
            let step = &r.quest.steps[r.index];
            let ctx = Ctx { now: Snap { doc: Doc { v: seen.doc, blobs: seen.blobs }, root: seen.root, ui: seen.ui }, entry: &r.entry, probe: seen.probe, ran: &r.ran, edits: &r.edits, frames: &r.frames };
            let ok = step.has_done && check_done(&r.quest.id, &step.id, &ctx).unwrap_or(false);
            if !ok {
                // What the step asks for is not true now, so doing it from here counts.
                r.armed = true;
                break;
            }
            if !r.armed {
                break;
            }
            self.finish_step(false, seen);
        }
    }

    fn finish_step(&mut self, skipped: bool, seen: &Seen) {
        let Some(r) = &self.run else { return };
        let (quest, index) = (r.quest, r.index);
        let step = &quest.steps[index];
        if !skipped {
            let sid = step.id.clone();
            self.patch(|p| {
                let d = p.done.entry(quest.id.clone()).or_default();
                if !d.contains(&sid) {
                    d.push(sid);
                }
            });
        }
        self.events.push(Event::Step { quest: quest.id.clone(), step: step.id.clone(), index, skipped });
        if index + 1 < quest.steps.len() {
            return self.begin(quest, index + 1, seen);
        }
        // That was the last one.
        self.run = None;
        self.requests.clear();
        let badge = quest.badge.as_ref().map(|b| b.id.clone());
        let qid = quest.id.clone();
        let bid = badge.clone();
        self.patch(|p| {
            p.active = None;
            p.paused = None;
            p.hint = false;
            if !p.completed.contains(&qid) {
                p.completed.push(qid.clone());
            }
            if let Some(b) = &bid {
                if !p.badges.contains(b) {
                    p.badges.push(b.clone());
                }
            }
        });
        self.events.push(Event::Finish { quest: quest.id.clone(), badge });
    }

    fn patch(&mut self, f: impl FnOnce(&mut Progress)) {
        f(&mut self.progress);
        self.saved = Some(saved_json(&self.progress));
        self.dirty = true;
    }
}
