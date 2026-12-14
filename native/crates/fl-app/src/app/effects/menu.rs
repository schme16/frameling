//! A layer's effects as menu rows: the right-click menus of the Layers panel and the timeline list each effect with a tick for the ones
//! that are on, and a click turns one on or off for that layer. The sums are plain functions; `toggle` does the edit.

use crate::app::timeline::edit::Hub;
use fl_doc::effects::{Info, EFFECTS};
use fl_doc::jv::{list, s_or_empty};
use fl_doc::store::Store;
use fl_doc::tl::blend::Target;
use serde_json::Value;
use std::rc::Rc;

/// Where one kind of effect stands on a layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Not on the layer.
    Absent,
    /// On the layer and showing.
    On,
    /// On the layer but turned off for now (its settings are kept).
    Paused,
}

/// What a click does for a kind in this state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Click {
    /// Put a new one on the layer.
    Add,
    /// Turn the effect with this id off (keeping its settings).
    Pause(String),
    /// Turn the effect with this id back on.
    Resume(String),
}

/// How a layer's effects stand for one kind: the first of that kind decides.
pub fn state_of(effects: &[Value], kind: &str) -> State {
    match effects.iter().find(|e| s_or_empty(e, "kind") == kind) {
        None => State::Absent,
        Some(e) if e.get("on") == Some(&Value::Bool(false)) => State::Paused,
        Some(_) => State::On,
    }
}

/// What clicking this kind's row does.
pub fn click_for(effects: &[Value], kind: &str) -> Click {
    match effects.iter().find(|e| s_or_empty(e, "kind") == kind) {
        None => Click::Add,
        Some(e) if e.get("on") == Some(&Value::Bool(false)) => Click::Resume(s_or_empty(e, "id").to_string()),
        Some(e) => Click::Pause(s_or_empty(e, "id").to_string()),
    }
}

/// Every effect with where it stands on a layer, in the order the menus list them.
pub fn rows(layer: &Value) -> Vec<(&'static Info, State)> {
    let fx = list(layer, "effects");
    EFFECTS.iter().map(|e| (e, state_of(fx, e.kind))).collect()
}

/// How many effects are showing on a layer.
pub fn on_count(layer: &Value) -> usize {
    list(layer, "effects").iter().filter(|e| e.get("on") != Some(&Value::Bool(false))).count()
}

/// A short line for a menu row: "Effects", or "Effects (2 on)".
pub fn heading(layer: &Value) -> String {
    match on_count(layer) {
        0 => "Effects".to_string(),
        n => format!("Effects ({n} on)"),
    }
}

/// Clicks one row: adds the effect, or turns it off or back on. One undo step.
pub fn toggle(store: &mut Store, hub: &Rc<Hub>, layer_id: &str, kind: &str) {
    let Some(layer) = fl_doc::doc::find_layer(store.doc(), Some(layer_id)) else { return };
    let click = click_for(list(layer, "effects"), kind);
    match click {
        Click::Add => drop(hub.run(store, |o| o.add_effect(Target::Layer(layer_id), kind))),
        Click::Pause(id) => drop(hub.run(store, |o| o.set_effect_on(Target::Layer(layer_id), &id, false))),
        Click::Resume(id) => drop(hub.run(store, |o| o.set_effect_on(Target::Layer(layer_id), &id, true))),
    }
}

/// The tip for a row: what the effect does, and what a click will do.
pub fn tip(info: &Info, state: State) -> String {
    let go = match state {
        State::Absent => "Click to put it on this layer.",
        State::On => "Click to turn it off (its settings are kept).",
        State::Paused => "It is off now. Click to turn it back on.",
    };
    format!("{} ({}): {} {go}", info.label, info.term, info.description)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn layer() -> Value {
        json!({"id": "L1", "effects": [{"id": "e1", "kind": "glow", "on": true}, {"id": "e2", "kind": "blur", "on": false}, {"id": "e3", "kind": "outline"}]})
    }

    #[test]
    fn states_follow_the_stack() {
        let l = layer();
        let fx = list(&l, "effects");
        assert_eq!(state_of(fx, "glow"), State::On);
        assert_eq!(state_of(fx, "blur"), State::Paused);
        assert_eq!(state_of(fx, "outline"), State::On);
        assert_eq!(state_of(fx, "shadow"), State::Absent);
    }

    #[test]
    fn a_click_adds_pauses_or_resumes() {
        let l = layer();
        let fx = list(&l, "effects");
        assert_eq!(click_for(fx, "shadow"), Click::Add);
        assert_eq!(click_for(fx, "glow"), Click::Pause("e1".into()));
        assert_eq!(click_for(fx, "blur"), Click::Resume("e2".into()));
    }

    #[test]
    fn rows_list_every_effect_once_in_menu_order() {
        let l = layer();
        let r = rows(&l);
        assert_eq!(r.len(), EFFECTS.len());
        assert_eq!(r[0].0.kind, EFFECTS[0].kind);
        assert_eq!(r.iter().filter(|x| x.1 == State::On).count(), 2);
    }

    #[test]
    fn the_heading_counts_the_ones_showing() {
        assert_eq!(heading(&layer()), "Effects (2 on)");
        assert_eq!(heading(&json!({"id": "L"})), "Effects");
    }

    #[test]
    fn a_layer_without_a_list_has_nothing_on() {
        assert_eq!(on_count(&json!({"id": "L"})), 0);
        assert!(rows(&json!({"id": "L"})).iter().all(|x| x.1 == State::Absent));
    }

    fn world() -> (Store, Rc<Hub>) {
        let doc = json!({"format": "frameling", "version": 5, "id": "t", "name": "t", "width": 100, "height": 100, "fps": 12, "length": 4, "background": "#ffffff",
            "layers": [{"id": "a", "name": "A", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": []}],
            "folders": {}, "drawings": {}, "clips": [], "markers": [], "swatches": []});
        let hub = Hub::new(fl_doc::choices::Choices::new(fl_doc::owners::Owners::new(), None), crate::app::ask::Queue::new(false));
        (Store::new(doc), hub)
    }

    fn fx(store: &Store) -> Vec<Value> {
        list(fl_doc::doc::find_layer(store.doc(), Some("a")).unwrap(), "effects").to_vec()
    }

    #[test]
    fn clicking_a_row_adds_then_pauses_then_resumes_each_one_undo_step() {
        let (mut st, hub) = world();
        toggle(&mut st, &hub, "a", "glow");
        assert_eq!(fx(&st).len(), 1);
        assert_eq!(state_of(&fx(&st), "glow"), State::On);
        toggle(&mut st, &hub, "a", "glow");
        assert_eq!(fx(&st).len(), 1, "turned off, not taken away");
        assert_eq!(state_of(&fx(&st), "glow"), State::Paused);
        toggle(&mut st, &hub, "a", "glow");
        assert_eq!(state_of(&fx(&st), "glow"), State::On);
        toggle(&mut st, &hub, "a", "shadow");
        assert_eq!(fx(&st).len(), 2);
        let (done, _) = st.history_list();
        assert_eq!(done.len(), 4);
        st.undo();
        assert_eq!(state_of(&fx(&st), "shadow"), State::Absent);
    }

    #[test]
    fn a_layer_that_is_gone_is_left_alone() {
        let (mut st, hub) = world();
        toggle(&mut st, &hub, "nope", "glow");
        assert!(fx(&st).is_empty());
    }
}
