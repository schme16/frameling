//! The commands for the other half of a layer and the Pixels | Vectors switch (`layers.addHalf`, `layers.draw.*`, `layers.go.*`), and the
//! in-betweens (`tween.make`, `tween.morph`, and what the offer on the timeline does when it is accepted). The rules are
//! `fl_doc::tl::anywhere` and `fl_doc::tl::symbols_make`, held to today's; this is the saying, the asking and the store.

use std::rc::Rc;

use fl_doc::doc::{cel_at, find_layer};
use fl_doc::jv::{has, list, s, s_or_empty};
use fl_doc::store::Store;
use fl_doc::tl::anywhere::{self, Pressed, Say, Side};
use fl_doc::tl::symbols_make::{pixel_key_at, TweenKind, TweenMade};

use super::Hub;
use crate::app::ask::{Kind, ToastOpts};
use crate::app::draw::anywhere as state;

/// Words from the rules, as a toast (a good-news line is green).
pub fn tell(hub: &Hub, say: &Say) {
    let kind = if say.success { Some(Kind::Success) } else { None };
    let ms = if say.ms > 0 { Some(say.ms as u64) } else { Some(8000) };
    hub.asks.toast(&say.text, ToastOpts { kind, duration_ms: ms, ..Default::default() });
}

/// A side of the switch, from the word.
pub fn side_of(word: &str) -> Side {
    if word == "pixel" { Side::Pixel } else { Side::Vector }
}

/// Asks (once, then remembers) whether to make a layer when there is none of that kind, and makes it.
fn ask_to_make(store: &mut Store, hub: &Rc<Hub>, side: Side) {
    hub.ask("toggle.makeLayer", Some(true), false, move |store, hub, v| {
        if v == "make" {
            let say = hub.run(store, |ops| anywhere::make_layer_for(ops, side, state::new_pixel_size()));
            tell(hub, &say);
        } else {
            hub.say(&format!("There is no {} layer yet. Add one with New {} layer in the Layers menu, then press {}.", side.word(), side.word(), side.label()));
        }
    });
    hub.run_pending(store);
}

fn after_press(store: &mut Store, hub: &Rc<Hub>, p: Pressed) {
    match p {
        Pressed::Nothing => {}
        Pressed::Said(say) => tell(hub, &say),
        Pressed::AskToMake(side) => ask_to_make(store, hub, side),
    }
}

/// `pressSide`: presses a side of the switch.
pub fn press_side(store: &mut Store, hub: &Rc<Hub>, side: Side, because: Option<&str>) {
    let p = state::with_intent(|intent| {
        let mut ops = hub.ops(store);
        anywhere::press_side(&mut ops, intent, side, because)
    });
    after_press(store, hub, p);
}

/// `goToSide`: goes to the top layer of that kind, or offers to make one.
pub fn go_to_side(store: &mut Store, hub: &Rc<Hub>, side: Side) {
    let p = anywhere::go_to_side(&mut hub.ops(store), side, None);
    after_press(store, hub, p);
}

/// `addHalfNow`: the other half of the layer you are on, without drawing.
pub fn add_half(store: &mut Store, hub: &Rc<Hub>) {
    let say = state::with_intent(|intent| {
        let mut ops = hub.ops(store);
        anywhere::add_half_now(&mut ops, intent, state::new_pixel_size())
    });
    if let Some(say) = say {
        tell(hub, &say);
    }
}

/// `layers.addHalf` is on when the layer has a kind it could add.
pub fn can_add_half(store: &Store) -> bool {
    let doc = store.doc();
    anywhere::missing_half_kind(fl_doc::doc::layers(doc), anywhere::active_of(doc, store.ui().active_layer_id.as_deref())).is_some()
}

/// `layers.draw.swap`: the other side of the switch from the one it is on.
pub fn swap_side(store: &mut Store, hub: &Rc<Hub>) {
    let now = state::draw_kind_now(store);
    let other = if Side::of_kind(now.as_deref()) == Some(Side::Pixel) { Side::Vector } else { Side::Pixel };
    press_side(store, hub, other, None);
}

// ---------------------------------------------------------------- in-betweens

/// What the screen says when in-betweens were made (`makeTween`'s toast).
pub fn tween_words(m: &TweenMade) -> String {
    let at = fl_geom::js::num_to_string(m.end_frame + 1.0);
    if m.camera {
        return format!("Added camera in-betweens. Now move the camera frame here on frame {at}, then press play.");
    }
    if m.kind == TweenKind::Shape {
        return format!("Added a morph. Now change the drawing here on frame {at} (reshape it, recolour it or draw something new), then press play.");
    }
    format!("{} in-betweens. Now move or turn it here on frame {at}, then press play.", if m.wrapped { "Made it a symbol and added" } else { "Added" })
}

/// `makeTween`: in-betweens from the key at `frame` of `layer` (or the playhead's) to the next, said in words. True when they were made.
pub fn make_tween(store: &mut Store, hub: &Rc<Hub>, layer_id: Option<&str>, frame: Option<f64>, kind: TweenKind) -> bool {
    let kinds = crate::app::draw::kinds::kinds();
    match hub.run(store, |ops| ops.make_tween(&kinds, layer_id, frame, kind)) {
        Ok(made) => {
            hub.asks.toast(&tween_words(&made), ToastOpts { kind: Some(Kind::Success), duration_ms: Some(8000), ..Default::default() });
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

/// `plainKeyHere`: the key at the playhead holds plain shapes (no symbols), where moving and morphing are both sensible.
pub fn plain_key_here(store: &Store, layer_id: Option<&str>, frame: Option<f64>) -> bool {
    let doc = store.doc();
    let Some(l) = find_layer(doc, layer_id.or(store.ui().active_layer_id.as_deref())).filter(|l| s(l, "kind") == Some("vector")) else { return false };
    let Some(ci) = cel_at(l, frame.unwrap_or(store.ui().frame)) else { return false };
    let d = fl_format::packed::drawing(doc, s_or_empty(&list(l, "cels")[ci], "drawingId"));
    d.as_deref().is_some_and(|d| s(d, "kind") == Some("vector") && !list(d, "shapes").is_empty() && !list(d, "shapes").iter().any(fl_doc::symbols::is_instance))
}

/// `makeTweenAsking`: make in-betweens the way the person likes for plain drawings: asks the first time whether to move it as one piece (it
/// becomes a symbol) or morph its shapes, then remembers. Drawings with symbols always move.
pub fn make_tween_asking(store: &mut Store, hub: &Rc<Hub>, layer_id: Option<&str>, frame: Option<f64>) {
    if !plain_key_here(store, layer_id, frame) {
        make_tween(store, hub, layer_id, frame, TweenKind::Classic);
        return;
    }
    let (layer, frame) = (layer_id.map(str::to_string), frame);
    hub.ask("tween.plainDrawing", Some(true), false, move |store, hub, v| {
        make_tween(store, hub, layer.as_deref(), frame, if v == "morph" { TweenKind::Shape } else { TweenKind::Classic });
    });
    hub.run_pending(store);
}

/// The active layer's cel at the playhead has in-betweens already (`tweenHere`).
pub fn tween_here(store: &Store) -> bool {
    let doc = store.doc();
    find_layer(doc, store.ui().active_layer_id.as_deref()).or_else(|| fl_doc::doc::layers(doc).last()).and_then(|l| cel_at(l, store.ui().frame).map(|i| has(&list(l, "cels")[i], "tween"))).unwrap_or(false)
}

/// `tween.make` is on when there is a drawing, a camera key or pixel art here to move, and no in-betweens yet.
pub fn can_make_tween(store: &Store) -> bool {
    let doc = store.doc();
    let Some(l) = find_layer(doc, store.ui().active_layer_id.as_deref()).or_else(|| fl_doc::doc::layers(doc).last()) else { return false };
    let Some(ci) = cel_at(l, store.ui().frame) else { return false };
    let d = fl_format::packed::drawing(doc, s_or_empty(&list(l, "cels")[ci], "drawingId"));
    let key = (s(l, "kind") == Some("vector") && d.as_deref().is_some_and(|d| s(d, "kind") == Some("vector"))) || s(l, "kind") == Some("camera") || pixel_key_at(doc, s_or_empty(l, "id"), store.ui().frame);
    key && !tween_here(store)
}

/// `tween.morph` is on when there is a drawing of shapes here that is not morphing already (in-betweens that move symbols can be turned into a morph).
pub fn can_morph(store: &Store) -> bool {
    let doc = store.doc();
    let Some(l) = find_layer(doc, store.ui().active_layer_id.as_deref()).or_else(|| fl_doc::doc::layers(doc).last()) else { return false };
    let Some(ci) = cel_at(l, store.ui().frame) else { return false };
    let cel = &list(l, "cels")[ci];
    let d = fl_format::packed::drawing(doc, s_or_empty(cel, "drawingId"));
    s(l, "kind") == Some("vector") && d.as_deref().is_some_and(|d| s(d, "kind") == Some("vector")) && cel.get("tween").and_then(|t| t.get("kind")).and_then(serde_json::Value::as_str) != Some("shape")
}

/// `tween.morph` where in-betweens already are: they turn into a morph (`setTweenKind`).
pub fn switch_to_morph(store: &mut Store, hub: &Rc<Hub>) {
    set_kind(store, hub, true);
}

/// `setTweenKind`: the in-betweens here become a morph of the shapes (`shape`), or move as whole pieces again. Says why when it can't.
pub fn set_kind(store: &mut Store, hub: &Rc<Hub>, shape: bool) {
    if let Err(why) = hub.run(store, |ops| ops.set_tween_kind(shape)) {
        hub.warn(&why);
    }
}
