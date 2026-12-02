//! Effects on just the picked shapes (`src/effects/shapeOps.ts` and `stackOf`/`hasShapeFx` of `shapeFx.ts`): the same effect goes on every
//! picked shape with the same id, so one set of sliders edits them all. Each change is one undo step on the drawing showing now, made the
//! way drawing is (a held frame, or a drawing shown in several places, goes by the remembered answers).

use fl_doc::choices::Choices;
use fl_doc::effects::{active_effects, info};
use fl_doc::jv::{list, s};
use fl_doc::path;
use fl_doc::store::Store;
use fl_doc::tl::effects_list as el;
use serde_json::Value;

use crate::app::draw::edit::{active_drawing, edit_active_drawing, EditCx, EditOpts};

/// The picked shapes of the drawing showing on the active layer now (none on a pixel layer).
pub fn picked(store: &Store) -> Vec<Value> {
    let ui = store.ui();
    let Some(d) = active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("vector")) else { return Vec::new() };
    let d = &*d;
    list(d, "shapes").iter().filter(|sh| s(sh, "id").is_some_and(|id| ui.selection.iter().any(|i| i == id))).cloned().collect()
}

/// Does the shape have an effect that is switched on and changes something? (A shape's effects are never animated.)
pub fn has_fx(shape: &Value) -> bool {
    !active_effects(list(shape, "effects"), 0.0, false).is_empty()
}

/// Does any picked shape hold an effect that does something?
pub fn picked_have_fx(store: &Store) -> bool {
    picked(store).iter().any(has_fx)
}

/// What the panel shows for the picked shapes: the first one's effects, and whether the shapes disagree about them.
pub fn stack_of(picked: &[Value]) -> (Vec<Value>, bool) {
    let Some(first) = picked.first() else { return (Vec::new(), false) };
    let key = |sh: &Value| list(sh, "effects").iter().map(|e| format!("{}:{}", s(e, "id").unwrap_or(""), s(e, "kind").unwrap_or(""))).collect::<Vec<_>>().join("|");
    let k0 = key(first);
    (list(first, "effects").to_vec(), picked.iter().any(|sh| key(sh) != k0))
}

/// One change to the effects of the picked shapes.
#[derive(Clone, Debug, PartialEq)]
pub enum ShapeEdit {
    Add(String),
    Remove(String),
    Move(String, i32),
    On(String, bool),
    Value(String, String, Value),
    Reset(String),
    Clear,
}

impl ShapeEdit {
    /// The undo step's name, as today's.
    pub fn label(&self) -> String {
        match self {
            ShapeEdit::Add(kind) => format!("Add {} to the shape", info(kind).map_or("effect".to_string(), |i| i.label.to_lowercase())),
            ShapeEdit::Remove(_) => "Remove effect".into(),
            ShapeEdit::Move(..) => "Reorder effects".into(),
            ShapeEdit::On(_, true) => "Turn effect on".into(),
            ShapeEdit::On(_, false) => "Turn effect off".into(),
            ShapeEdit::Value(..) => "Change effect".into(),
            ShapeEdit::Reset(_) => "Reset effect".into(),
            ShapeEdit::Clear => "Take the effects off the shapes".into(),
        }
    }

    /// A run of drags on one slider is one step.
    pub fn coalesce(&self) -> Option<String> {
        match self {
            ShapeEdit::Value(id, key, _) => Some(format!("fx:shapes:{id}:{key}")),
            _ => None,
        }
    }

    fn apply(&self, holders: &mut [&mut Value]) {
        match self {
            ShapeEdit::Add(kind) => drop(el::add_effect_in(holders, kind)),
            ShapeEdit::Remove(id) => drop(el::remove_effect_from(holders, id)),
            ShapeEdit::Move(id, dir) => drop(el::move_effect_in(holders, id, *dir)),
            ShapeEdit::On(id, on) => drop(el::set_effect_on_in(holders, id, *on)),
            ShapeEdit::Value(id, key, v) => drop(el::set_effect_value_in(holders, id, key, v, 0.0)),
            ShapeEdit::Reset(id) => drop(el::reset_effect_in(holders, id)),
            ShapeEdit::Clear => drop(el::clear_effects_of(holders)),
        }
    }
}

/// Makes the change on the picked shapes, as one undo step. Says why when it could not (a locked layer, say).
pub fn run(store: &mut Store, choices: &Choices, edit: &ShapeEdit) -> Result<(), &'static str> {
    let ids = store.ui().selection.clone();
    if ids.is_empty() {
        return Ok(());
    }
    let coalesce = edit.coalesce();
    let mut tracing = None;
    let mut cx = EditCx { choices, tracing: &mut tracing, answers: None };
    let r = edit_active_drawing(store, &mut cx, &edit.label(), EditOpts { coalesce: coalesce.as_deref(), ..Default::default() }, |d, t| {
        if let Some(Value::Array(shapes)) = d.at(&path!["drawings", &t.drawing_id, "shapes"]) {
            let mut holders: Vec<&mut Value> = shapes.iter_mut().filter(|sh| s(sh, "id").is_some_and(|id| ids.iter().any(|i| i == id))).collect();
            if !holders.is_empty() {
                edit.apply(&mut holders);
            }
        }
    });
    match r.hint() {
        None => Ok(()),
        Some(why) => Err(why),
    }
}

