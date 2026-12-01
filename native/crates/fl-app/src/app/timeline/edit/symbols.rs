//! Symbols and in-betweens from the menus, the palette and the keys (`src/symbols/commands.ts` and `ops.ts`): make a symbol from the
//! picked shapes, one drawing or the whole animation, draw inside one and back out, swap it, tidy the unused ones, and set or remove the
//! easing of in-betweens. The edits themselves are `fl_doc::tl::symbol_ops`; this says them in words and keeps the screen with them.

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::doc::{find_layer, layers};
use fl_doc::ease::PRESETS;
use fl_doc::jv::{has, list, s, s_or_empty};
use fl_doc::store::Store;
use fl_doc::tl::symbol_ops::{frames_with_art, selected_instances};
use serde_json::Value;

use super::Hub;
use crate::app::ask::{Action, Kind, ToastOpts};
use crate::app::draw::clip::ToolCmd;
use crate::app::edit::cmds::EditCmd;
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::timeline::TimelinePanel;

type Sto = Rc<RefCell<Store>>;
type Pan = Rc<RefCell<TimelinePanel>>;
type Cmds = Rc<RefCell<Vec<ToolCmd>>>;

fn on(c: &Sto, f: impl Fn(&Store) -> bool + 'static) -> impl Fn() -> bool + 'static {
    let c = c.clone();
    move || c.try_borrow().map(|s| f(&s)).unwrap_or(true)
}

fn active(store: &Store) -> Option<&Value> {
    find_layer(store.doc(), store.ui().active_layer_id.as_deref()).or_else(|| layers(store.doc()).last())
}

fn inside(store: &Store) -> bool {
    !list(store.doc(), "editing").is_empty()
}

/// The keys picked on the timeline that belong to this layer (`pickedKeys`).
pub fn picked_keys(panel: &Pan, layer_id: &str) -> Vec<String> {
    let Ok(p) = panel.try_borrow() else { return Vec::new() };
    p.tl.keys
        .iter()
        .filter_map(|r| match fl_doc::tl::refs::parse_ref(r) {
            Some(fl_doc::tl::refs::ParsedRef::Cel { layer_id: l, cel_id }) if l == layer_id => Some(cel_id),
            _ => None,
        })
        .collect()
}

/// `animationHere`: there is a drawing on the active layer (not inside a symbol) to turn into a symbol.
fn animation_here(store: &Store, panel: &Pan) -> bool {
    let Some(l) = find_layer(store.doc(), store.ui().active_layer_id.as_deref()) else { return false };
    let id = s_or_empty(l, "id").to_string();
    !inside(store) && frames_with_art(store, &id, Some(&picked_keys(panel, &id))) > 0
}

fn success(hub: &Hub, text: &str) {
    hub.asks.toast(text, ToastOpts { kind: Some(Kind::Success), duration_ms: Some(8000), ..Default::default() });
}

/// `makeSymbolFromFrames`: the layer's whole animation, or the keys picked, as one looping symbol.
pub fn make_from_frames(store: &mut Store, hub: &Rc<Hub>, layer_id: Option<&str>, picked: Option<&[String]>) {
    let kinds = crate::app::draw::kinds::kinds();
    let was = store.ui().active_layer_id.clone();
    let layer = layer_id.map(str::to_string).or(was.clone());
    match hub.run(store, |ops| ops.make_symbol_from_frames(&kinds, layer.as_deref(), picked, None)) {
        Ok(m) => {
            let name = store.doc()["symbols"][m.symbol_id.as_str()]["name"].as_str().unwrap_or("symbol").to_string();
            let wher = if Some(&m.layer_id) == layer.as_ref() { "This layer now holds the symbol" } else { "It sits on a new layer just above" };
            success(hub, &format!("Made \"{name}\" from {} drawings. It plays them in order and loops. {wher}, so you can move, turn, fade and tween it. Double-click it to change a drawing.", m.frames));
        }
        Err(why) if why.is_empty() => {}
        Err(why) => hub.warn(&why),
    }
}

/// `makeSymbolFromDrawing`: just the drawing at the playhead (the picked shapes of it, if any).
pub fn make_from_drawing(store: &mut Store, hub: &Rc<Hub>, cmds: &Cmds) {
    let Some(layer) = active(store).cloned() else { return hub.warn(crate::app::draw::edit::EditResult::NoLayer.hint().unwrap_or("Add a layer first, then draw on it.")) };
    match s(&layer, "kind") {
        Some("pixel") => {
            let lid = s_or_empty(&layer, "id").to_string();
            match hub.run(store, |ops| ops.make_symbol_from_pixels(Some(&lid), None)) {
                Ok(m) => {
                    let name = store.doc()["symbols"][m.symbol_id.as_str()]["name"].as_str().unwrap_or("symbol").to_string();
                    let wher = if m.layer_id == lid { "This layer now holds the symbol" } else { "It sits on a new layer just above" };
                    success(hub, &format!("Made \"{name}\" from your pixel art. {wher}, so you can move, turn, fade and tween it. Double-click it to keep drawing in pixels."));
                }
                Err(why) if why.is_empty() => {}
                Err(why) => hub.warn(&why),
            }
        }
        Some("vector") => {
            if let Some(h) = crate::app::draw::edit::active_layer(store.doc(), store.ui().active_layer_id.as_deref()).1.and_then(|p| p.hint()) {
                return hub.warn(h);
            }
            cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::MakeSymbol));
        }
        _ => hub.warn("Symbols are made from drawing layers. Pick a vector or pixel layer first."),
    }
}

/// `makeSymbolFromSelection`: the picked shapes or the drawing; a layer with several drawings can become one looping symbol, and asks once which.
pub fn make_from_selection(store: &mut Store, hub: &Rc<Hub>, panel: &Pan, cmds: &Cmds) {
    let Some(layer) = active(store).cloned() else { return hub.warn("Add a layer first, then draw on it.") };
    if !matches!(s(&layer, "kind"), Some("pixel") | Some("vector")) {
        return hub.warn("Symbols are made from drawing layers. Pick a vector or pixel layer first.");
    }
    let lid = s_or_empty(&layer, "id").to_string();
    let picked = picked_keys(panel, &lid);
    let several = frames_with_art(store, &lid, Some(&picked)) > 1;
    if several && picked.len() > 1 {
        return make_from_frames(store, hub, Some(&lid), Some(&picked));
    }
    // A selection on the canvas means "just these shapes", so it is never asked about.
    let chosen = s(&layer, "kind") == Some("vector") && !store.ui().selection.is_empty();
    if several && !chosen && !has(&layer, "locked") && !(s(&layer, "kind") == Some("vector") && has(&layer, "rig")) {
        let cmds = cmds.clone();
        hub.ask("symbols.frames", Some(true), false, move |store, hub, v| {
            if v == "all" {
                make_from_frames(store, hub, Some(&lid), None);
            } else {
                make_from_drawing(store, hub, &cmds);
            }
        });
        return hub.run_pending(store);
    }
    make_from_drawing(store, hub, cmds)
}

/// What the screen says after a symbol is opened (the off-stage warning).
fn say_opened(hub: &Hub, r: Result<Option<String>, String>) {
    match r {
        Ok(Some(note)) => hub.warn(&note),
        Ok(None) => {}
        Err(why) => hub.warn(&why),
    }
}

/// Registers the symbol and easing commands in the shell's table.
pub fn register(table: &mut CommandTable, store: &Sto, panel: &Pan, hub: &Rc<Hub>, cmds: &Cmds, show_panel: Rc<dyn Fn(&str)>) {
    let mut add = |id: &str, h: Handler| table.register(id, h);
    {
        let (st, hub, pn, cm) = (store.clone(), hub.clone(), panel.clone(), cmds.clone());
        add("symbols.make", Handler::new(move || if let Ok(mut s) = st.try_borrow_mut() { make_from_selection(&mut s, &hub, &pn, &cm) }));
    }
    {
        let (st, hub, pn) = (store.clone(), hub.clone(), panel.clone());
        let pn2 = panel.clone();
        add(
            "symbols.makeFrames",
            Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                let lid = active(&s).map(|l| s_or_empty(l, "id").to_string());
                let picked = lid.as_deref().map(|l| picked_keys(&pn, l)).unwrap_or_default();
                make_from_frames(&mut s, &hub, lid.as_deref(), Some(&picked));
            })
            .enabled(on(store, move |s| animation_here(s, &pn2))),
        );
    }
    {
        let (st, hub, cm, pn) = (store.clone(), hub.clone(), cmds.clone(), panel.clone());
        add("symbols.makeOne", Handler::new(move || if let Ok(mut s) = st.try_borrow_mut() { make_from_drawing(&mut s, &hub, &cm) }).enabled(on(store, move |s| animation_here(s, &pn))));
    }
    {
        let (st, hub) = (store.clone(), hub.clone());
        add(
            "symbols.edit",
            Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                let kinds = crate::app::draw::kinds::kinds();
                let r = hub.run(&mut s, |ops| ops.edit_instance(&kinds, None));
                say_opened(&hub, r);
            })
            .enabled(on(store, |s| selected_instances(s).len() == 1)),
        );
    }
    for (id, levels) in [("symbols.exit", 1.0), ("symbols.exitAll", f64::INFINITY)] {
        let (st, hub) = (store.clone(), hub.clone());
        add(id, Handler::new(move || if let Ok(mut s) = st.try_borrow_mut() { hub.run(&mut s, |ops| ops.leave_symbol(levels)) }).enabled(on(store, inside)));
    }
    {
        let show = show_panel.clone();
        add("symbols.swap", Handler::new(move || show("symbol-props")).enabled(on(store, |s| selected_instances(s).len() == 1)));
    }
    {
        let (st, hub) = (store.clone(), hub.clone());
        add(
            "symbols.deleteUnused",
            Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                let n = hub.run(&mut s, |ops| ops.delete_unused(None));
                if n == 0 {
                    hub.say("Every symbol is in use, so nothing was deleted.");
                } else {
                    let st2 = st.clone();
                    let undo = Action::new("Undo", move || {
                        if let Ok(mut s) = st2.try_borrow_mut() {
                            s.undo();
                        }
                    });
                    hub.asks.toast(&format!("Deleted {n} unused symbol{}.", if n == 1 { "" } else { "s" }), ToastOpts { action: Some(undo), ..Default::default() });
                }
            })
            .enabled(on(store, |s| s.doc()["symbols"].as_object().is_some_and(|m| !m.is_empty()))),
        );
    }
    // In-betweens: take them off, or pick how they speed up and slow down.
    {
        let (st, hub) = (store.clone(), hub.clone());
        add(
            "tween.remove",
            Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                if let Err(why) = hub.run(&mut s, |ops| ops.remove_tween(None, None)) {
                    hub.warn(&why);
                }
            })
            .enabled(on(store, super::anywhere::tween_here)),
        );
    }
    for p in PRESETS.iter() {
        let (st, hub, id) = (store.clone(), hub.clone(), p.id);
        add(&format!("tween.ease.{id}"), Handler::new(move || if let Ok(mut s) = st.try_borrow_mut() { set_ease(&mut s, &hub, serde_json::json!(id), None) }).enabled(on(store, super::anywhere::tween_here)));
    }
}

/// `setEase`: the easing of the in-betweens here (the remembered answer to "move it or morph it" decides what a plain key becomes first).
pub fn set_ease(store: &mut Store, hub: &Rc<Hub>, ease: Value, coalesce: Option<&str>) {
    let kinds = crate::app::draw::kinds::kinds();
    let morph = hub.choices.current_choice("tween.plainDrawing").as_deref() == Some("morph");
    if let Err(why) = hub.run(store, |ops| ops.set_ease(&kinds, ease, morph, coalesce)) {
        hub.warn(&why);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ask::Queue;
    use fl_doc::choices::Choices;
    use fl_doc::owners::Owners;
    use serde_json::json;

    fn inst(id: &str, sym: &str) -> Value {
        json!({"id": id, "type": "instance", "symbolId": sym, "transform": {"x": 5, "y": 6, "rotation": 30, "scaleX": 2, "scaleY": 2, "skew": 0}, "opacity": 1, "play": "loop", "firstFrame": 0})
    }

    fn doc() -> Value {
        let stroke = |id: &str| json!({"id": id, "type": "stroke", "points": [{"x": 0, "y": 0, "p": 0.5}, {"x": 10, "y": 5, "p": 0.5}], "color": "#000000", "size": 4});
        json!({
            "format": "frameling", "version": 1, "id": "d", "name": "t", "width": 64, "height": 48, "fps": 12, "length": 8, "background": "#ffffff",
            "layers": [{"id": "L", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [
                {"id": "c1", "start": 0, "length": 4, "drawingId": "d1", "tween": {"ease": "linear", "slice": [0.2, 0.8]}},
                {"id": "c2", "start": 4, "length": 4, "drawingId": "d2"}]}],
            "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [inst("i1", "y1"), stroke("s1")]}, "d2": {"id": "d2", "kind": "vector", "shapes": [inst("i2", "y1")]}, "sd": {"id": "sd", "kind": "vector", "shapes": [stroke("t1")]}},
            "symbols": {"y1": {"id": "y1", "name": "One", "length": 1, "origin": {"x": 0, "y": 0}, "layers": [{"id": "SL", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "sc", "start": 0, "length": 1, "drawingId": "sd"}]}]},
                        "y2": {"id": "y2", "name": "Two", "length": 1, "origin": {"x": 0, "y": 0}, "layers": []}},
            "clips": [], "markers": [], "swatches": []
        })
    }

    struct Rig {
        store: Sto,
        hub: Rc<Hub>,
        table: CommandTable,
        panel: Pan,
    }

    fn rig() -> Rig {
        let store: Sto = Rc::new(RefCell::new(Store::new(doc())));
        store.borrow_mut().set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("L".into())), frame: Some(0.0), ..Default::default() });
        let hub = Hub::new(Choices::new(Owners::new(), None), Queue::new(false));
        let panel: Pan = Rc::new(RefCell::new(TimelinePanel::new()));
        let cmds: Cmds = Default::default();
        let mut table = CommandTable::default();
        register(&mut table, &store, &panel, &hub, &cmds, Rc::new(|_| {}));
        Rig { store, hub, table, panel }
    }

    fn run(r: &Rig, id: &str) {
        let Some(crate::app::shell::commands::Action::Handler(h)) = r.table.get(id) else { panic!("{id} has a handler") };
        (h.run)();
    }

    #[test]
    fn every_command_here_has_a_handler() {
        let r = rig();
        let mut ids: Vec<String> = ["symbols.make", "symbols.makeFrames", "symbols.makeOne", "symbols.edit", "symbols.exit", "symbols.exitAll", "symbols.swap", "symbols.deleteUnused", "tween.remove"].iter().map(|s| s.to_string()).collect();
        ids.extend(PRESETS.iter().map(|p| format!("tween.ease.{}", p.id)));
        for id in ids {
            assert!(r.table.has(&id), "{id}");
        }
    }

    #[test]
    fn an_easing_command_changes_the_span_and_says_its_step() {
        let r = rig();
        run(&r, "tween.ease.backOut");
        let st = r.store.borrow();
        let tw = &st.doc()["layers"][0]["cels"][0]["tween"];
        assert_eq!(tw["ease"], "backOut");
        assert!(tw.get("slice").is_none(), "a picked easing is for the whole span");
        assert_eq!(st.undo_label(), Some("Easing: Overshoot"));
    }

    #[test]
    fn remove_in_betweens_takes_the_tween_off_and_undo_puts_it_back() {
        let r = rig();
        run(&r, "tween.remove");
        assert!(r.store.borrow().doc()["layers"][0]["cels"][0].get("tween").is_none());
        r.store.borrow_mut().undo();
        assert!(r.store.borrow().doc()["layers"][0]["cels"][0].get("tween").is_some());
    }

    #[test]
    fn open_a_symbol_and_back_out_is_two_steps_with_todays_words() {
        let r = rig();
        r.store.borrow_mut().set_ui(fl_doc::store::UiPatch { selection: Some(vec!["i1".into()]), ..Default::default() });
        run(&r, "symbols.edit");
        assert_eq!(r.store.borrow().undo_label(), Some("Edit \"One\""));
        assert!(inside(&r.store.borrow()));
        run(&r, "symbols.exit");
        assert_eq!(r.store.borrow().undo_label(), Some("Back to scene"));
        assert!(!inside(&r.store.borrow()));
        assert_eq!(r.store.borrow().ui().selection, vec!["i1".to_string()], "the symbol is picked again on the way out");
    }

    #[test]
    fn delete_unused_keeps_what_is_in_use_and_says_how_many_went() {
        let r = rig();
        run(&r, "symbols.deleteUnused");
        let st = r.store.borrow();
        assert!(st.doc()["symbols"].get("y1").is_some() && st.doc()["symbols"].get("y2").is_none());
        assert_eq!(st.undo_label(), Some("Delete unused symbols"));
    }

    #[test]
    fn the_whole_animation_becomes_one_symbol_on_the_same_layer() {
        let r = rig();
        run(&r, "symbols.makeFrames");
        let st = r.store.borrow();
        assert_eq!(st.undo_label(), Some("Make a symbol from the animation"));
        assert_eq!(list(&st.doc()["layers"][0], "cels").len(), 1, "one held key of the new symbol takes the keys' place");
        assert_eq!(st.ui().selection.len(), 1);
        let _ = (&r.hub, &r.panel);
    }

    #[test]
    fn the_panel_reads_the_lone_symbol_and_the_in_betweens() {
        let r = rig();
        r.store.borrow_mut().set_ui(fl_doc::store::UiPatch { selection: Some(vec!["i1".into()]), ..Default::default() });
        let seen = crate::app::edit::symbol_panel::read_for_tests(&r.store.borrow());
        assert_eq!(seen, (Some("y1".to_string()), 2, Some("linear".to_string())));
    }
}
