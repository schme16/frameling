//! Symbols and in-betweens from the menus, the palette and the keys (`src/symbols/commands.ts` and `ops.ts`): make a symbol from the
//! picked shapes, one drawing or the whole animation, draw inside one and back out, swap it, tidy the unused ones, and set or remove the
//! easing of in-betweens. What each does to the document is `fl_doc::tl::ops` and `symbol_ops`, held to today's (`goldens/timeline-edit`);
//! this is the deciding, the asking and the saying.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use fl_doc::doc::{cel_at, find_layer, layers};
use fl_doc::ease::PRESETS;
use fl_doc::jv::{has, list, s, s_or_empty};
use fl_doc::store::{Store, UiPatch};
use fl_doc::tl::ops::SymbolMade;
use fl_doc::tl::refs::{parse_ref, ParsedRef};
use fl_doc::tl::symbol_ops::selected_instances;
use serde_json::Value;

use super::Hub;
use crate::app::ask::{Action, Kind, ToastOpts};
use crate::app::draw::edit::{edit_active_drawing, EditCx, EditOpts};
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::timeline::TimelinePanel;

type Sto = Rc<RefCell<Store>>;
type Pan = Rc<RefCell<TimelinePanel>>;

fn on(c: &Sto, f: impl Fn(&Store) -> bool + 'static) -> impl Fn() -> bool + 'static {
    let c = c.clone();
    move || c.try_borrow().map(|s| f(&s)).unwrap_or(true)
}

/// The keys picked on the timeline that belong to this layer (`pickedKeys`).
pub fn picked_keys(keys: &BTreeSet<String>, layer_id: &str) -> Vec<String> {
    keys.iter().filter_map(|r| match parse_ref(r) {
        Some(ParsedRef::Cel { layer_id: l, cel_id }) if l == layer_id => Some(cel_id),
        _ => None,
    })
    .collect()
}

fn active(store: &Store) -> Option<&Value> {
    find_layer(store.doc(), store.ui().active_layer_id.as_deref()).or_else(|| layers(store.doc()).last())
}

fn success(hub: &Hub, words: &str) {
    hub.asks.toast(words, ToastOpts { kind: Some(Kind::Success), duration_ms: Some(8000), ..Default::default() });
}

fn where_words(m: &SymbolMade) -> &'static str {
    if m.same_layer { "This layer now holds the symbol" } else { "It sits on a new layer just above" }
}

/// `animationHere`: this layer has drawings to make a symbol of, and no symbol is open.
pub fn animation_here(store: &Store, picked: &[String]) -> bool {
    let Some(l) = active(store) else { return false };
    !inside(store) && symbols_frames(store, s_or_empty(l, "id"), picked) > 0
}

fn symbols_frames(store: &Store, layer_id: &str, picked: &[String]) -> usize {
    // The count reads pixel bytes, which the ops hand over; a throwaway Ops on a shared reference is not possible, so this asks the doc directly.
    let doc = store.doc();
    let Some(layer) = find_layer(doc, Some(layer_id)) else { return 0 };
    let blocks: fl_doc::tl::symbols_make::Blocks = fl_doc::tl::symbols_make::frames_pixel_drawings(doc, layer_id, Some(picked))
        .into_iter()
        .filter_map(|id| Some((id.clone(), fl_doc::tl::pixels::block_of(doc["drawings"].get(&id)?, &store.blobs))))
        .collect();
    fl_doc::tl::symbols_make::frames_with_art(doc, layer, Some(picked), &blocks)
}

/// `makeSymbolFromFrames`: the whole animation of the layer (or the stretch between the picked keys) as one looping symbol.
pub fn make_frames(store: &mut Store, hub: &Rc<Hub>, layer_id: Option<&str>, picked: &[String]) -> bool {
    let kinds = crate::app::draw::kinds::kinds();
    match hub.run(store, |ops| ops.make_symbol_from_frames(&kinds, layer_id, picked, None)) {
        Ok(m) => {
            success(hub, &format!("Made \"{}\" from {} drawings. It plays them in order and loops. {}, so you can move, turn, fade and tween it. Double-click it to change a drawing.", m.name, m.frames, where_words(&m)));
            true
        }
        Err(why) => {
            if !why.is_empty() {
                hub.warn(&why);
            }
            false
        }
    }
}

fn make_pixels(store: &mut Store, hub: &Rc<Hub>, layer_id: &str) -> bool {
    match hub.run(store, |ops| ops.make_symbol_from_pixels(Some(layer_id), None)) {
        Ok(m) => {
            success(hub, &format!("Made \"{}\" from your pixel art. {}, so you can move, turn, fade and tween it. Double-click it to keep drawing in pixels.", m.name, where_words(&m)));
            true
        }
        Err(why) => {
            if !why.is_empty() {
                hub.warn(&why);
            }
            false
        }
    }
}

/// `makeSymbolFromDrawing`: just the drawing at the playhead (the selected shapes, on a vector layer) as a symbol.
pub fn make_one(store: &mut Store, hub: &Rc<Hub>) -> bool {
    let (li, problem) = crate::app::draw::edit::active_layer(store.doc(), store.ui().active_layer_id.as_deref());
    if let Some(h) = problem.and_then(|p| p.hint()) {
        hub.warn(h);
        return false;
    }
    let Some(layer) = li.map(|i| list(store.doc(), "layers")[i].clone()) else { return false };
    match s(&layer, "kind") {
        Some("pixel") => return make_pixels(store, hub, s_or_empty(&layer, "id")),
        Some("vector") => {}
        _ => {
            hub.warn("Symbols are made from drawing layers. Pick a vector or pixel layer first.");
            return false;
        }
    }
    let frame = store.ui().frame;
    let drawing = cel_at(&layer, frame).and_then(|ci| fl_format::packed::drawing_cloned(store.doc(), s_or_empty(&list(&layer, "cels")[ci], "drawingId"))).filter(|d| s(d, "kind") == Some("vector"));
    let Some(drawing) = drawing.filter(|d| !list(d, "shapes").is_empty()) else {
        hub.warn("Draw something first, then make it into a symbol.");
        return false;
    };
    let sel = store.ui().selection.clone();
    let all = list(&drawing, "shapes");
    let mut shapes: Vec<Value> = all.iter().filter(|x| sel.iter().any(|i| Some(i.as_str()) == s(x, "id"))).cloned().collect();
    if shapes.is_empty() {
        shapes = all.to_vec();
    }
    let kinds = crate::app::draw::kinds::kinds();
    let origin = fl_doc::shape_geom::shapes_bounds(store.doc(), &kinds, &shapes).map_or((0.0, 0.0), |b| (b.x + b.w / 2.0, b.y + b.h / 2.0));
    let ids: Vec<String> = shapes.iter().filter_map(|x| s(x, "id").map(String::from)).collect();
    let made: Rc<std::cell::RefCell<Option<fl_doc::tl::symbols_make::MadeSymbol>>> = Rc::default();
    let out = made.clone();
    let mut tracing = None;
    let mut cx = EditCx { choices: &hub.choices, tracing: &mut tracing, answers: None };
    let res = edit_active_drawing(store, &mut cx, "Make a symbol", EditOpts { coalesce: None, adds: false, pixel: false, tilemap: false }, move |d, t| {
        // A held frame may have handed over a fresh copy, whose shapes have new ids: fall back to all of them.
        let pick: Vec<String> = {
            let held = fl_format::packed::drawing(d.doc(), &t.drawing_id);
            let have = list(held.as_deref().unwrap_or(&Value::Null), "shapes");
            if have.iter().any(|x| ids.iter().any(|i| Some(i.as_str()) == s(x, "id"))) { ids.clone() } else { have.iter().filter_map(|x| s(x, "id").map(String::from)).collect() }
        };
        *out.borrow_mut() = fl_doc::tl::symbols_make::make_symbol(d, &t.drawing_id, &pick, origin, None);
    });
    if let Some(h) = res.hint() {
        hub.warn(h);
        return false;
    }
    let Some(m) = made.borrow_mut().take() else { return false };
    store.set_ui(UiPatch { selection: Some(vec![m.instance_id.clone()]), tool: Some("select".into()), ..Default::default() });
    let name = store.doc()["symbols"].get(&m.symbol_id).and_then(|y| s(y, "name")).unwrap_or("symbol").to_string();
    success(hub, &format!("Made \"{name}\". Double-click it to draw inside, or find it in the Library."));
    true
}

/// `makeSymbolFromSelection`: the selection (or the whole drawing). A layer with several drawings can become one looping symbol of the whole
/// animation: with keys picked on the timeline it does that straight away, otherwise it asks once (and remembers) which one is wanted.
pub fn make_from_selection(store: &mut Store, hub: &Rc<Hub>, keys: &BTreeSet<String>) {
    let (li, problem) = crate::app::draw::edit::active_layer(store.doc(), store.ui().active_layer_id.as_deref());
    if let Some(h) = problem.and_then(|p| p.hint()) {
        return hub.warn(h);
    }
    let Some(layer) = li.map(|i| list(store.doc(), "layers")[i].clone()) else { return };
    if !matches!(s(&layer, "kind"), Some("pixel") | Some("vector")) {
        return hub.warn("Symbols are made from drawing layers. Pick a vector or pixel layer first.");
    }
    let lid = s_or_empty(&layer, "id").to_string();
    let picked = picked_keys(keys, &lid);
    let several = symbols_frames(store, &lid, &picked) > 1;
    if several && picked.len() > 1 {
        make_frames(store, hub, Some(&lid), &picked);
        return;
    }
    // A selection on the canvas means "just these shapes", so it is never asked about.
    let chosen = s(&layer, "kind") == Some("vector") && !store.ui().selection.is_empty();
    if several && !chosen && !has(&layer, "locked") && !(s(&layer, "kind") == Some("vector") && has(&layer, "rig")) {
        let (lid2, picked2) = (lid.clone(), picked.clone());
        hub.ask("symbols.frames", None, false, move |store, hub, v| {
            if v == "one" {
                make_one(store, hub);
            } else {
                make_frames(store, hub, Some(&lid2), &picked2);
            }
        });
        hub.run_pending(store);
        return;
    }
    make_one(store, hub);
}

fn inside(store: &Store) -> bool {
    has(store.doc(), "editing")
}

/// The keys picked on the timeline that belong to the active layer.
fn picked_here(store: &Store, panel: &Pan) -> Vec<String> {
    let keys = panel.try_borrow().map(|p| p.tl.keys.clone()).unwrap_or_default();
    active(store).map(|l| picked_keys(&keys, s_or_empty(l, "id"))).unwrap_or_default()
}

/// What the screen says after a symbol is opened (the off-stage warning).
fn say_opened(hub: &Hub, r: Result<Option<String>, String>) {
    match r {
        Ok(Some(note)) => hub.warn(&note),
        Ok(None) => {}
        Err(why) => hub.warn(&why),
    }
}

/// Registers the symbol and easing commands in the shell's table. `show_panel` opens a panel by id (Swap shows the Symbol and motion one).
pub fn register(table: &mut CommandTable, store: &Sto, panel: &Pan, hub: &Rc<Hub>, show_panel: Rc<dyn Fn(&str)>) {
    let mut add = |id: &str, h: Handler| table.register(id, h);
    {
        let (st, hub, pn) = (store.clone(), hub.clone(), panel.clone());
        add(
            "symbols.make",
            Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                let keys = pn.try_borrow().map(|p| p.tl.keys.clone()).unwrap_or_default();
                make_from_selection(&mut s, &hub, &keys);
            }),
        );
    }
    {
        let (st, hub, pn) = (store.clone(), hub.clone(), panel.clone());
        let pn2 = panel.clone();
        add(
            "symbols.makeFrames",
            Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                let picked = picked_here(&s, &pn);
                make_frames(&mut s, &hub, None, &picked);
            })
            .enabled(on(store, move |s| animation_here(s, &picked_here(s, &pn2)))),
        );
    }
    {
        let (st, hub, pn) = (store.clone(), hub.clone(), panel.clone());
        add(
            "symbols.makeOne",
            Handler::new(move || {
                if let Ok(mut s) = st.try_borrow_mut() {
                    make_one(&mut s, &hub);
                }
            })
            .enabled(on(store, move |s| animation_here(s, &picked_here(s, &pn)))),
        );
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
    // Shape hints: pick the tool (on a morph), and take them all away.
    {
        let st = store.clone();
        add(
            "tween.hints",
            Handler::new(move || {
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.set_ui(UiPatch { tool: Some("shape-hints".into()), ..Default::default() });
                }
            })
            .enabled(on(store, |s| fl_doc::tl::symbol_ops::hint_target(s).is_some())),
        );
        let (st, hub) = (store.clone(), hub.clone());
        add(
            "tween.hints.clear",
            Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                if let Err(why) = fl_doc::tl::symbol_ops::clear_shape_hints(&mut s) {
                    hub.warn(&why);
                }
            })
            .enabled(on(store, |s| fl_doc::tl::symbol_ops::hint_target(s).is_some_and(|t| !t.hints.is_empty()))),
        );
    }
    // The line the in-betweens travel along: draw it with the Path to follow tool, or use a line you drew and picked.
    {
        let st = store.clone();
        add(
            "tween.drawPath",
            Handler::new(move || {
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.set_ui(UiPatch { tool: Some("motion-path".into()), ..Default::default() });
                }
            })
            .enabled(on(store, |s| fl_doc::doc::find_layer(s.doc(), s.ui().active_layer_id.as_deref()).is_some() && fl_doc::tl::symbol_ops::current_vector_key(s).is_some())),
        );
        let (st, hub) = (store.clone(), hub.clone());
        add(
            "tween.pathFromSelection",
            Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                let (kinds, morph) = (crate::app::draw::kinds::kinds(), hub.choices.current_choice("tween.plainDrawing").as_deref() == Some("morph"));
                if let Err(why) = hub.run(&mut s, |ops| ops.path_from_selection(&kinds, morph)) {
                    hub.warn(&why);
                }
            })
            .enabled(on(store, |s| !s.ui().selection.is_empty())),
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
        let mut table = CommandTable::default();
        register(&mut table, &store, &panel, &hub, Rc::new(|_| {}));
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
    fn no_command_here_is_registered_twice_with_the_timeline_ones() {
        let r = rig();
        let mut table = CommandTable::default();
        super::super::commands::register(&mut table, &r.store, &r.panel, &r.hub);
        register(&mut table, &r.store, &r.panel, &r.hub, Rc::new(|_| {}));
        assert!(table.registered_twice().is_empty(), "registered more than once: {:?}", table.registered_twice());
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
