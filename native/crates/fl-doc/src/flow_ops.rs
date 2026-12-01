//! Clip flow actions on the store, each one undo step with today's label (`src/flow/ops.ts`).

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{Map, Value};

use crate::choices::{AskOpts, Choices, Gently};
use crate::draft::Draft;
use crate::flow::*;
use crate::jv::{has, list, s, s_or_empty};
use crate::store::{Store, UpdateOpts};

/// The first-time question: when an "Any clip" arrow and a clip's own arrow are both ready, which goes first.
pub const ANY_FIRST: &str = "flow.anyFirst";

/// The flow actions, on a store shared with the rest of the app.
#[derive(Clone)]
pub struct FlowOps {
    pub store: Rc<RefCell<Store>>,
    pub choices: Choices,
}

/// Runs a change on a small document of just the clips and the flow, then writes the flow back (only that key is put aside).
fn edit_flow<R>(d: &mut Draft, run: impl FnOnce(&mut Value) -> R) -> R {
    let mut mini = Value::Object(Map::new());
    if let Value::Object(m) = &mut mini {
        m.insert("clips".into(), d.doc().get("clips").cloned().unwrap_or(Value::Array(vec![])));
        if let Some(f) = d.doc().get("flow") {
            m.insert("flow".into(), f.clone());
        }
    }
    let r = run(&mut mini);
    d.put_key(&[], "flow", mini.get("flow").cloned());
    r
}

impl FlowOps {
    pub fn new(store: Rc<RefCell<Store>>, choices: Choices) -> FlowOps {
        FlowOps { store, choices }
    }

    fn update<R>(&self, label: &str, coalesce: Option<&str>, run: impl FnOnce(&mut Value) -> R) -> R {
        let mut out: Option<R> = None;
        self.store.borrow_mut().update(label, |d| out = Some(edit_flow(d, run)), UpdateOpts { coalesce: coalesce.map(str::to_string), ..Default::default() });
        out.expect("the recipe ran")
    }

    /// `connectClips`: an arrow from one clip (or "Any clip") to another. A clip that loops never ends on its own, so it waits for a
    /// trigger, named after where it goes. So does "Any clip". The first Any clip arrow next to arrows of the clips' own asks which goes first.
    pub fn connect_clips(&self, from: &str, to: &str) -> Option<String> {
        let (a, b, first_any, has_own) = {
            let st = self.store.borrow();
            let doc = st.doc();
            let a = (from != FLOW_ANY).then(|| list(doc, "clips").iter().find(|c| s_or_empty(c, "id") == from).cloned()).flatten();
            let b = list(doc, "clips").iter().find(|c| s_or_empty(c, "id") == to).cloned();
            let clean = clean_flow(doc);
            let ts = list(&clean, "transitions");
            (a, b, from == FLOW_ANY && !ts.iter().any(|t| s_or_empty(t, "from") == FLOW_ANY), ts.iter().any(|t| s_or_empty(t, "from") != FLOW_ANY))
        };
        let b = b?;
        if (from != FLOW_ANY && a.is_none()) || from == to {
            return None;
        }
        let when = if a.as_ref().is_none_or(|a| has(a, "loop")) { "trigger" } else { "end" };
        let trigger = (when == "trigger").then(|| {
            let w = s_or_empty(&b, "name").trim().split_whitespace().next().map(str::to_lowercase).unwrap_or_default();
            if w.is_empty() { "go".to_string() } else { w }
        });
        let label = format!("Go from {} to {}", a.as_ref().map(|a| s_or_empty(a, "name")).unwrap_or("any clip"), s_or_empty(&b, "name"));
        let id = self.update(&label, None, |doc| add_transition(doc, from, to, when, trigger.as_deref()));
        // Two arrows can be ready at once (hurt from anywhere, and the clip's own way on): the first Any clip arrow asks which goes first.
        if first_any && id.is_some() {
            let ops = self.clone();
            let _ = self.choices.with_choice(ANY_FIRST, move |v| ops.set_any_first_now(v == "any"), &AskOpts { matters: Some(has_own), gently: Some(Gently::Yes) });
        }
        id
    }

    pub fn edit_transition(&self, id: &str, patch: &Map<String, Value>, coalesce: Option<&str>) {
        self.update("Change how a clip moves on", coalesce, |d| {
            update_transition(d, id, patch);
        });
    }

    /// Changes a check on an arrow (coalesced while a number is being typed).
    pub fn edit_condition(&self, id: &str, index: usize, patch: &Map<String, Value>, coalesce: Option<&str>) {
        self.update("Change a check", coalesce, |d| {
            edit_condition(d, id, index, patch);
        });
    }

    pub fn add_condition(&self, id: &str) {
        self.update("Add a check to an arrow", None, |d| {
            add_condition(d, id);
        });
    }

    pub fn delete_condition(&self, id: &str, index: usize) {
        self.update("Remove a check", None, |d| {
            remove_condition(d, id, index);
        });
    }

    /// Adds an input and returns the name it got.
    pub fn add_input(&self, kind: &str) -> String {
        self.update(if kind == "toggle" { "Add an on/off input" } else { "Add a number input" }, None, |d| add_input(d, kind, None))
    }

    pub fn edit_input(&self, name: &str, patch: &InputPatch, coalesce: Option<&str>) {
        self.update("Change an input", coalesce, |d| {
            edit_input(d, name, patch);
        });
    }

    pub fn delete_input(&self, name: &str) {
        self.update("Remove an input", None, |d| remove_input(d, name));
    }

    pub fn set_any_first_now(&self, first: bool) {
        self.update("Choose which arrow goes first", None, |d| set_any_first(d, first));
    }

    pub fn delete_transition(&self, id: &str) {
        self.update("Remove a transition", None, |d| {
            remove_transition(d, id);
        });
    }

    pub fn make_start(&self, id: &str) {
        self.update("Choose the first clip", None, |d| set_start_clip(d, id));
    }

    pub fn place_box(&self, id: &str, x: f64, y: f64, coalesce: &str) {
        self.update("Move a clip box", Some(coalesce), |d| move_flow_box(d, id, x.max(0.0), y.max(0.0)));
    }
}

/// True when the document has a flow worth showing the panel's "Try it" for: it has clips.
pub fn has_clips(doc: &Value) -> bool {
    !list(doc, "clips").is_empty()
}

#[allow(dead_code)]
fn _unused(v: &Value) -> Option<&str> {
    s(v, "id")
}
