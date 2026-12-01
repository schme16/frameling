//! Locking the tool rail and the panels (`src/ui/dockLock.ts`): what a lock is, how a saved one is tidied, what a person is told when
//! something is refused, and when a move looks like a slip. The live state is in `state.rs`.

use serde_json::{Map, Value};

/// The two things that can be locked: the tool rail ("tools"), and the panels with their windows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LockKind {
    Tools,
    Panels,
}

impl LockKind {
    pub fn name(self) -> &'static str {
        match self {
            LockKind::Tools => "tools",
            LockKind::Panels => "panels",
        }
    }
    pub fn parse(s: &str) -> Option<LockKind> {
        match s {
            "tools" => Some(LockKind::Tools),
            "panels" => Some(LockKind::Panels),
            _ => None,
        }
    }
}

/// What is being refused, so the reason can say it in words.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Doing {
    Move,
    Size,
    Arrange,
    Edit,
    Reset,
}

impl Doing {
    pub fn parse(s: &str) -> Option<Doing> {
        match s {
            "move" => Some(Doing::Move),
            "size" => Some(Doing::Size),
            "arrange" => Some(Doing::Arrange),
            "edit" => Some(Doing::Edit),
            "reset" => Some(Doing::Reset),
            _ => None,
        }
    }
}

/// Per workspace. A kind that is missing is "not decided": unlocked, or whatever the workspace brings.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Locks {
    pub tools: Option<bool>,
    pub panels: Option<bool>,
}

impl Locks {
    pub fn get(&self, k: LockKind) -> Option<bool> {
        match k {
            LockKind::Tools => self.tools,
            LockKind::Panels => self.panels,
        }
    }
    fn set(&mut self, k: LockKind, v: Option<bool>) {
        match k {
            LockKind::Tools => self.tools = v,
            LockKind::Panels => self.panels = v,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.tools.is_none() && self.panels.is_none()
    }
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        for k in KINDS {
            if let Some(b) = self.get(k) {
                m.insert(k.name().into(), b.into());
            }
        }
        Value::Object(m)
    }
    /// Locks as saved, tidied (`cleanLocks`). `only_locked` keeps just what is locked (what a workspace file carries).
    pub fn clean(raw: Option<&Value>, only_locked: bool) -> Option<Locks> {
        let Some(Value::Object(r)) = raw else { return None };
        let mut out = Locks::default();
        for k in KINDS {
            if let Some(Value::Bool(b)) = r.get(k.name()) {
                if !only_locked || *b {
                    out.set(k, Some(*b));
                }
            }
        }
        if out.is_empty() { None } else { Some(out) }
    }
}

const KINDS: [LockKind; 2] = [LockKind::Tools, LockKind::Panels];

/// The saved per-workspace locks made safe.
pub fn sanitize_lock_map(raw: &Value) -> Vec<(String, Locks)> {
    let mut out = Vec::new();
    if let Value::Object(o) = raw {
        for (id, v) in o.iter().take(64) {
            if super::model::is_workspace_id(id) {
                if let Some(l) = Locks::clean(Some(v), false) {
                    out.push((id.clone(), l));
                }
            }
        }
    }
    out
}

/// What a workspace file or saved workspace carries: only what is locked, or nothing.
pub fn saved_locks(l: Option<&Locks>) -> Option<Locks> {
    let l = l?;
    Locks::clean(Some(&l.to_json()), true)
}

/// The locks in force: your own choice for the workspace on top of what the workspace brings.
pub fn merge_locks(brought: Option<&Locks>, own: Option<&Locks>) -> Locks {
    let mut out = brought.copied().unwrap_or_default();
    if let Some(o) = own {
        for k in KINDS {
            if let Some(v) = o.get(k) {
                out.set(k, Some(v));
            }
        }
    }
    out
}

pub fn is_locked_in(l: Option<&Locks>, kind: LockKind) -> bool {
    l.and_then(|l| l.get(kind)) == Some(true)
}

/// Your own choice after locking or unlocking one kind: only what differs from what the workspace brings, or None when nothing does.
pub fn with_lock(own: Option<&Locks>, brought: Option<&Locks>, kind: LockKind, on: bool) -> Option<Locks> {
    let mut next = own.copied().unwrap_or_default();
    next.set(kind, Some(on));
    for k in KINDS {
        if let Some(v) = next.get(k) {
            if v == is_locked_in(brought, k) {
                next.set(k, None);
            }
        }
    }
    if next.is_empty() { None } else { Some(next) }
}

fn what(kind: LockKind) -> &'static str {
    match kind {
        LockKind::Tools => "The tools are",
        LockKind::Panels => "The panels are",
    }
}

fn not(kind: LockKind, doing: Doing) -> &'static str {
    match (kind, doing) {
        (LockKind::Tools, Doing::Move) => "the tool rail can't be moved to another side",
        (LockKind::Tools, Doing::Size) => "the tool rail can't be made wider or narrower",
        (LockKind::Tools, Doing::Arrange) => "tools can't be moved, put away, renamed or grouped",
        (_, Doing::Edit) => "they can't be changed",
        (_, Doing::Reset) => "they can't be put back",
        (LockKind::Panels, Doing::Move) => "panels and windows can't be moved",
        (LockKind::Panels, Doing::Size) => "panels and windows can't be resized",
        (LockKind::Panels, Doing::Arrange) => "panels can't be closed, renamed or regrouped",
    }
}

fn way_out(kind: LockKind) -> &'static str {
    match kind {
        LockKind::Tools => "Unlock them from the rail's right-click menu.",
        LockKind::Panels => "Unlock them from a panel's right-click menu.",
    }
}

/// The plain reason for a refusal: it says what is locked, what that stops, and where to undo it.
pub fn locked_reason(kind: LockKind, doing: Doing) -> String {
    format!("{} locked, so {}. {}", what(kind), not(kind, doing), way_out(kind))
}

/// The short reason under a greyed menu entry.
pub fn locked_why(kind: LockKind) -> String {
    format!("Locked. Unlock the {} to do this.", kind.name())
}

/// A move that looks like a slip: it was quick, or it didn't go far.
pub fn looks_accidental(ms: f64, px: f64) -> bool {
    ms < 400.0 || px < 60.0
}
