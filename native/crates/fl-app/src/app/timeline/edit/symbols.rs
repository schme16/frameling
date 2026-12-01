//! Symbols: Make a reusable symbol (from the selection, from the whole animation or from just this drawing), Draw inside the symbol, Back
//! out of it, Back to the scene, and Delete unused symbols (`src/symbols/ops.ts`, `commands.ts`). What a symbol made from the layer's
//! drawings does to the document is `fl_doc::tl::symbols_make`, held to today's (`goldens/timeline-edit`); this is the deciding, the
//! asking and the saying.

use std::collections::BTreeSet;
use std::rc::Rc;

use fl_doc::doc::{cel_at, find_layer, layers};
use fl_doc::jv::{f, has, list, s, s_or_empty};
use fl_doc::store::{Store, UiPatch};
use fl_doc::symbols as sy;
use fl_doc::tl::ops::SymbolMade;
use fl_doc::tl::refs::{parse_ref, ParsedRef};
use serde_json::{json, Value};

use super::Hub;
use crate::app::ask::{Action, Kind, ToastOpts};
use crate::app::draw::edit::{edit_active_drawing, EditCx, EditOpts};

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
    let drawing = cel_at(&layer, frame).and_then(|ci| store.doc()["drawings"].get(s_or_empty(&list(&layer, "cels")[ci], "drawingId")).cloned()).filter(|d| s(d, "kind") == Some("vector"));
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
    let res = edit_active_drawing(store, &mut cx, "Make a symbol", EditOpts { coalesce: None, adds: false, pixel: false }, move |d, t| {
        // A held frame may have handed over a fresh copy, whose shapes have new ids: fall back to all of them.
        let have = list(&d.doc()["drawings"][&t.drawing_id], "shapes");
        let pick: Vec<String> = if have.iter().any(|x| ids.iter().any(|i| Some(i.as_str()) == s(x, "id"))) { ids.clone() } else { have.iter().filter_map(|x| s(x, "id").map(String::from)).collect() };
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

/// `selectedInstance`: the one selected symbol on the drawing at the playhead.
fn selected_instance(store: &Store) -> Option<(Value, Value)> {
    let layer = active(store)?.clone();
    let cel = cel_at(&layer, store.ui().frame).map(|ci| list(&layer, "cels")[ci].clone())?;
    let d = store.doc()["drawings"].get(s_or_empty(&cel, "drawingId")).filter(|d| s(d, "kind") == Some("vector"))?;
    let sel = &store.ui().selection;
    let picked: Vec<&Value> = list(d, "shapes").iter().filter(|x| sy::is_instance(x) && sel.iter().any(|i| Some(i.as_str()) == s(x, "id"))).collect();
    (picked.len() == 1).then(|| (picked[0].clone(), cel))
}

/// `symbols.edit` is on when exactly one symbol is selected.
pub fn can_edit_instance(store: &Store) -> bool {
    selected_instance(store).is_some()
}

pub fn inside(store: &Store) -> bool {
    has(store.doc(), "editing")
}

/// `editInstance`: opens the selected symbol for drawing in place.
pub fn edit_instance(store: &mut Store, hub: &Rc<Hub>) {
    let Some((inst, cel)) = selected_instance(store) else { return hub.warn("Select a symbol on the canvas first (or double-click it).") };
    let doc = store.doc();
    let sid = s_or_empty(&inst, "symbolId").to_string();
    let Some(c) = sy::symbol_content(doc, &sid) else { return hub.warn("That symbol is missing, so there's nothing to edit.") };
    let (len, origin) = (c.length, sy::origin_of(c.def));
    let frame = store.ui().frame;
    let layer = active(store).cloned().unwrap_or(Value::Null);
    // Where it actually is on this frame, tweens included, so the surroundings line up.
    let now = fl_doc::pose::instance_at(doc, &layer, frame, s_or_empty(&inst, "id")).unwrap_or_else(|| inst.clone());
    let local = sy::symbol_frame(&inst, frame - f(&cel, "start"), len);
    let matrix = sy::transform_matrix(now.get("transform").unwrap_or(&Value::Null), origin);
    open(store, hub, &sid, json!({"instanceId": s_or_empty(&inst, "id"), "matrix": matrix}), local);
}

fn open(store: &mut Store, hub: &Rc<Hub>, symbol_id: &str, at: Value, local: f64) {
    let doc = store.doc();
    if list(doc, "editing").iter().any(|fr| s(fr, "symbolId") == Some(symbol_id)) {
        return hub.warn("You're already inside that symbol.");
    }
    if let Some(note) = fl_doc::variations::shared_edit_note(doc, "symbols") {
        return hub.warn(note);
    }
    let name = doc["symbols"].get(symbol_id).and_then(|y| s(y, "name")).unwrap_or("symbol").to_string();
    let (frame, active_layer) = (store.ui().frame, store.ui().active_layer_id.clone());
    let mut at = at;
    at["frame"] = json!(frame);
    at["activeLayerId"] = json!(active_layer);
    let mut ok = false;
    let sym = symbol_id.to_string();
    store.update(&format!("Edit \"{name}\""), |d| ok = sy::enter_symbol(d.root(), &sym, &at), Default::default());
    if !ok {
        return;
    }
    let now = store.doc();
    let last = layers(now).last().and_then(|l| s(l, "id")).map(String::from);
    let length = f(now, "length");
    store.set_ui(UiPatch { frame: Some(local.min(length - 1.0)), active_layer_id: Some(last), selection: Some(Vec::new()), playing: Some(false), ..Default::default() });
    let kinds = crate::app::draw::kinds::kinds();
    if let Some(b) = fl_doc::shape_geom::symbol_bounds(store.doc(), &kinds, symbol_id) {
        let (w, h) = (f(store.doc(), "width"), f(store.doc(), "height"));
        if b.x + b.w < 0.0 || b.y + b.h < 0.0 || b.x > w || b.y > h {
            hub.asks.toast("This symbol's drawing sits off the stage, so it's out of sight while you draw inside it.", ToastOpts { kind: Some(Kind::Warn), ..Default::default() });
        }
    }
}

/// `leaveSymbol`: back out one level (or `levels`, or every level with `usize::MAX`).
pub fn leave(store: &mut Store, levels: usize) {
    if !has(store.doc(), "editing") {
        return;
    }
    for _ in 0..levels {
        let cur = store.doc();
        let stack = list(cur, "editing");
        if stack.is_empty() {
            break;
        }
        let outer = if stack.len() > 1 { cur["symbols"].get(s_or_empty(&stack[stack.len() - 2], "symbolId")).and_then(|y| s(y, "name")).unwrap_or("symbol").to_string() } else { "scene".to_string() };
        let mut back: Option<Value> = None;
        store.update(&format!("Back to {outer}"), |d| back = sy::exit_symbol(d.root()), Default::default());
        if let Some(b) = back {
            let inst = s(&b, "instanceId").map(String::from);
            store.set_ui(UiPatch { frame: Some(f(&b, "frame")), active_layer_id: Some(s(&b, "activeLayerId").map(String::from)), selection: Some(inst.into_iter().collect()), playing: Some(false), ..Default::default() });
        }
    }
}

/// `symbols.deleteUnused`: removes symbols nothing uses, and says how many.
pub fn delete_unused(store: &mut Store, hub: &Rc<Hub>, store_rc: &Rc<std::cell::RefCell<Store>>) {
    let mut n = 0;
    store.update("Delete unused symbols", |d| n = sy::delete_unused_symbols(d.root(), None), Default::default());
    if n == 0 {
        hub.asks.toast("Every symbol is in use, so nothing was deleted.", ToastOpts::default());
        return;
    }
    let st = store_rc.clone();
    let words = format!("Deleted {n} unused symbol{}.", if n == 1 { "" } else { "s" });
    hub.asks.toast(&words, ToastOpts { action: Some(Action::new("Undo", move || {
        if let Ok(mut s) = st.try_borrow_mut() {
            s.undo();
        }
    })), ..Default::default() });
}

pub fn has_symbols(store: &Store) -> bool {
    store.doc().get("symbols").and_then(Value::as_object).is_some_and(|o| !o.is_empty())
}
