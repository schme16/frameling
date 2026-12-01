//! Runs one script (`src/scripts/runner.ts`). A script is a plugin in disguise: the same engine, the same checked messages, the same watchdog.
//! What is different is the person waiting for it. Everything it does to the drawing is one step in Undo, and a run that fails, is stopped or
//! gets stuck puts the drawing back how it was.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::manifest::{parse_manifest, Permission};
use crate::runtime::*;
use crate::scripts::{plugin_id_of, wrap_script, Script};
use crate::watchdog::{Trip, WATCHDOG};
use serde_json::{json, Value};

/// The powers a script has. They are the plugin powers, so a script that becomes a plugin asks for just these.
pub const SCRIPT_POWERS: [Permission; 3] = [Permission::DocumentRead, Permission::DocumentEdit, Permission::App];

#[derive(Clone, Debug, PartialEq)]
pub struct PrintedLine {
    pub level: String,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Stopped,
    Stuck,
}

#[derive(Clone, Debug)]
pub struct RunOutcome {
    pub ok: bool,
    /// What went wrong, in plain words.
    pub message: Option<String>,
    /// The line of the script it went wrong on.
    pub line: Option<u32>,
    /// Why it ended early, when it did not end by itself.
    pub ended: Option<Ended>,
    /// How many changes were made (steps folded into the one Undo), when it worked.
    pub changes: usize,
    pub ms: u128,
    pub printed: Vec<PrintedLine>,
}

pub fn stuck_message(seconds: u64) -> String {
    format!("It ran for more than {seconds} seconds without finishing, so Frameling stopped it. If it is meant to take a while, call frameling.progress(done, total) now and then to say how far it has got.")
}

/// How the run's one Undo step is made: the store's group (start, end with a label, or abort and put everything back).
pub trait Groups {
    fn start(&mut self);
    /// Ends the group as one step. Gives how many changes it held.
    fn end(&mut self, label: &str) -> usize;
    /// Takes every change since `start` back. Gives how many there were.
    fn abort(&mut self) -> usize;
}

#[derive(Default)]
struct Heard {
    loaded: bool,
    load_problem: Option<(String, Option<u32>)>,
    problems: Vec<(String, Option<u32>)>,
    stuck: bool,
    printed: Vec<PrintedLine>,
}

struct ScriptHooks {
    inner: Box<dyn Hooks>,
    heard: Rc<RefCell<Heard>>,
    on_print: Rc<RefCell<Vec<PrintedLine>>>,
}

impl Hooks for ScriptHooks {
    fn get_doc(&mut self) -> crate::wire::Msg {
        self.inner.get_doc()
    }
    fn get_state(&mut self) -> UiSnapshot {
        self.inner.get_state()
    }
    fn edit(&mut self, label: &str, ops: &Value) -> Result<(), String> {
        self.inner.edit(label, ops)
    }
    fn notify(&mut self, message: &str, kind: &str) {
        self.inner.notify(message, kind)
    }
    // A script is one run, not something that stays: it adds no commands, exports or panels.
    fn add_command(&mut self, _: &CommandDef) {}
    fn add_exporter(&mut self, _: &ExporterDef) {}
    fn add_panel(&mut self, _: &PanelDef, _: &Value) {}
    fn update_panel(&mut self, _: &str, _: &Value) {}
    fn problem(&mut self, message: &str, loading: bool, line: Option<u32>) {
        let mut h = self.heard.borrow_mut();
        if loading {
            h.load_problem.get_or_insert((message.to_string(), line));
        } else {
            h.problems.push((message.to_string(), line));
        }
    }
    fn loaded(&mut self) {
        self.heard.borrow_mut().loaded = true;
    }
    fn watchdog(&mut self, _: Trip) {
        self.heard.borrow_mut().stuck = true;
    }
    fn app_commands(&mut self) -> Vec<Value> {
        self.inner.app_commands()
    }
    fn app_run(&mut self, id: &str) -> Result<(), String> {
        self.inner.app_run(id)
    }
    fn app_set(&mut self, what: &crate::app_rules::AppSet) -> Result<(), String> {
        self.inner.app_set(what)
    }
    fn printed(&mut self, level: &str, text: &str) {
        let line = PrintedLine { level: level.to_string(), text: text.to_string() };
        let mut h = self.heard.borrow_mut();
        if h.printed.len() < 500 {
            h.printed.push(line.clone());
        }
        self.on_print.borrow_mut().push(line);
    }
}

enum Phase {
    /// Waiting for the script's own code to be read.
    Loading { since: Instant },
    /// The command that is the script is running.
    Running { req: ReqId },
    /// It said it was done; calls it did not wait for may still be landing.
    Settling { tries: u32, last: Instant },
    Done,
}

pub struct ScriptRun {
    pub id: String,
    pub name: String,
    rt: PluginRuntime,
    heard: Rc<RefCell<Heard>>,
    fresh: Rc<RefCell<Vec<PrintedLine>>>,
    groups: Box<dyn Groups>,
    phase: Phase,
    t0: Instant,
    stop_requested: bool,
    result: Option<Result<(), (String, Option<u32>)>>,
}

impl ScriptRun {
    /// Starts a script. Never fails: a script that could not start is an outcome too (see `poll`).
    pub fn start(script: &Script, hooks: Box<dyn Hooks>, mut groups: Box<dyn Groups>, wake: Arc<dyn Fn() + Send + Sync>) -> ScriptRun {
        let manifest = parse_manifest(&json!({ "id": plugin_id_of(&script.id), "name": script.name, "version": "1.0.0", "apiVersion": 2, "permissions": SCRIPT_POWERS.iter().map(|p| p.as_str()).collect::<Vec<_>>() }))
            .unwrap_or_else(|_| parse_manifest(&json!({ "id": "script-run", "name": "Script", "apiVersion": 2, "permissions": ["document.read", "document.edit", "app"] })).unwrap());
        let heard = Rc::new(RefCell::new(Heard::default()));
        let fresh = Rc::new(RefCell::new(Vec::new()));
        groups.start();
        let h = ScriptHooks { inner: hooks, heard: heard.clone(), on_print: fresh.clone() };
        let rt = PluginRuntime::start(manifest, SCRIPT_POWERS.to_vec(), &wrap_script(&script.name, &script.code), Box::new(h), RuntimeOptions { script: true }, true, wake);
        ScriptRun { id: script.id.clone(), name: script.name.clone(), rt, heard, fresh, groups, phase: Phase::Loading { since: Instant::now() }, t0: Instant::now(), stop_requested: false, result: None }
    }

    /// Lines the script printed since the last time this was asked.
    pub fn take_printed(&mut self) -> Vec<PrintedLine> {
        std::mem::take(&mut *self.fresh.borrow_mut())
    }

    /// Stops it now. The drawing goes back how it was.
    pub fn stop(&mut self) {
        self.stop_requested = true;
        self.rt.stop();
    }

    fn fail(&self, message: String, ended: Option<Ended>, line: Option<u32>) -> RunOutcome {
        RunOutcome { ok: false, message: Some(message), line, ended, changes: 0, ms: self.t0.elapsed().as_millis(), printed: self.heard.borrow().printed.clone() }
    }

    fn finish(&mut self, mut o: RunOutcome) -> RunOutcome {
        self.rt.stop();
        self.phase = Phase::Done;
        if o.ok {
            let n = self.groups.end(&format!("Script: {}", self.name));
            o.changes = n;
            return o;
        }
        let n = self.groups.abort();
        if n > 0 {
            if let Some(m) = &mut o.message {
                m.push_str(" Your drawing is back how it was.");
            }
        }
        o
    }

    /// Moves the run along (every frame). Gives the outcome once, when it is over.
    pub fn poll(&mut self) -> Option<RunOutcome> {
        if matches!(self.phase, Phase::Done) {
            return None;
        }
        let outcomes = self.rt.pump();
        let stuck_for = if self.heard.borrow().stuck { Some((WATCHDOG.script_stuck_ms / 1000.0).round().max(1.0) as u64) } else { None };
        if self.stop_requested && !matches!(self.phase, Phase::Loading { .. }) {
            let o = self.fail("Stopped.".into(), Some(Ended::Stopped), None);
            return Some(self.finish(o));
        }
        if let Some(s) = stuck_for {
            let o = self.fail(stuck_message(s), Some(Ended::Stuck), None);
            return Some(self.finish(o));
        }
        match self.phase {
            Phase::Loading { since } => {
                if self.stop_requested {
                    self.groups.abort();
                    self.rt.stop();
                    self.phase = Phase::Done;
                    return Some(self.fail("Stopped. Nothing was changed.".into(), Some(Ended::Stopped), None));
                }
                let (loaded, problem) = {
                    let h = self.heard.borrow();
                    (h.loaded, h.load_problem.clone())
                };
                if let Some((m, l)) = problem {
                    let o = self.fail(m, None, l);
                    return Some(self.finish(o));
                }
                if loaded {
                    let req = self.rt.run_command("run", false);
                    self.phase = Phase::Running { req };
                } else if since.elapsed() > Duration::from_secs(10) {
                    let o = self.fail("The script did not start.".into(), None, None);
                    return Some(self.finish(o));
                }
                None
            }
            Phase::Running { req } => {
                for (id, o) in outcomes {
                    if id == req {
                        if let Outcome::Command(r) = o {
                            self.result = Some(r.map_err(|e| (e.message, e.line)));
                        }
                    }
                }
                if self.result.is_some() {
                    if let Some(Err((m, l))) = self.result.clone() {
                        let o = self.fail(m, None, l);
                        return Some(self.finish(o));
                    }
                    self.phase = Phase::Settling { tries: 0, last: Instant::now() };
                }
                None
            }
            Phase::Settling { tries, last } => {
                // Calls it did not wait for (a forgotten `await`) must land inside this run, and may still turn out to fail.
                if last.elapsed() < Duration::from_millis(20) {
                    return None;
                }
                if self.rt.calling() > 0 && tries < 100 {
                    self.phase = Phase::Settling { tries: tries + 1, last: Instant::now() };
                    return None;
                }
                let first = self.heard.borrow().problems.first().cloned();
                if let Some((m, l)) = first {
                    let o = self.fail(m, None, l);
                    return Some(self.finish(o));
                }
                let o = RunOutcome { ok: true, message: None, line: None, ended: None, changes: 0, ms: self.t0.elapsed().as_millis(), printed: self.heard.borrow().printed.clone() };
                Some(self.finish(o))
            }
            Phase::Done => None,
        }
    }
}
