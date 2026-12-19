//! Tools follow the layer (`src/ui/drawAnywhere.ts`): a tool that does both kinds writes the kind of layer you are on. One that can only
//! write the other kind (Shade on a vector layer) puts its stroke on the other half of the layer's pair, made if it is missing. The layer
//! and the stroke are one Undo. Everything here works on the store and says what happened as words for the screen to show; the toasts are
//! the app's.
//!
//! Today's app had a Pixels | Vectors switch on the tool rail as well, which set what the next stroke was apart from the layer. It is gone:
//! the layer already says it, and going to the other kind is a command (`go_to_side`).

use serde_json::Value;

use super::ops::Ops;
use super::pairs_edit::why_no_half;
use crate::doc::find_layer;
use crate::jv::{f, s, s_or_empty, truthy};
use crate::settle::pairs::pair_of;
use crate::store::UiPatch;

/// The two kinds of layer you draw on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Pixel,
    Vector,
}

impl Side {
    pub fn word(self) -> &'static str {
        match self {
            Side::Pixel => "pixel",
            Side::Vector => "vector",
        }
    }
    pub fn other(self) -> Side {
        match self {
            Side::Pixel => Side::Vector,
            Side::Vector => Side::Pixel,
        }
    }
    pub fn of_kind(kind: Option<&str>) -> Option<Side> {
        match kind {
            Some("pixel") => Some(Side::Pixel),
            Some("vector") => Some(Side::Vector),
            _ => None,
        }
    }
}

/// The tools that put new marks down. The selection, eraser, eyedropper and gradient tools work on what is there and never make a layer.
pub const STROKE_TOOLS: [&str; 16] = ["brush", "pencil", "pen", "line", "rect", "ellipse", "polygon", "star", "shade", "dither", "spray", "soft-brush", "airbrush", "highlighter", "charcoal", "pixel-brush"];

fn is_draw_kind(k: Option<&str>) -> bool {
    matches!(k, Some("vector") | Some("pixel"))
}

/// The layer in use: the picked one, else the top one.
pub fn active_of<'a>(doc: &'a Value, active_id: Option<&str>) -> Option<&'a Value> {
    find_layer(doc, active_id).or_else(|| crate::doc::layers(doc).last())
}

/// `wantedKind`: the kind of layer a stroke wants, or None when it is happy on the layer you are on.
pub fn wanted_kind(tool_id: &str, tool_layers: &[String], active: Option<&Value>) -> Option<Side> {
    let active = active.filter(|a| is_draw_kind(s(a, "kind")))?;
    if !STROKE_TOOLS.contains(&tool_id) {
        return None;
    }
    let own = Side::of_kind(s(active, "kind"))?;
    let kinds: Vec<Side> = tool_layers.iter().filter_map(|k| Side::of_kind(Some(k))).collect();
    // A tool that cannot draw on this kind of layer writes the kind it can. Every other tool follows the layer.
    (!kinds.contains(&own)).then(|| kinds.first().copied()).flatten()
}

/// What a press does before the tool gets it: nothing, go to the other half, or make it.
#[derive(Clone, Debug, PartialEq)]
pub enum StrokePlan {
    Stay,
    Go(String),
    Make { from: String, kind: Side },
}

/// `planStroke`.
pub fn plan_stroke(layers: &[Value], active: Option<&Value>, tool_id: &str, tool_layers: &[String]) -> StrokePlan {
    let (Some(want), Some(active)) = (wanted_kind(tool_id, tool_layers, active), active) else { return StrokePlan::Stay };
    if let Some(half) = pair_of(layers, active) {
        if Side::of_kind(s(half, "kind")) == Some(want) {
            return StrokePlan::Go(s_or_empty(half, "id").to_string());
        }
    }
    StrokePlan::Make { from: s_or_empty(active, "id").to_string(), kind: want }
}

/// `missingHalfKind`: the kind of the other half the layer you are on could have, or None when it has one already or cannot.
pub fn missing_half_kind(layers: &[Value], active: Option<&Value>) -> Option<Side> {
    let a = active?;
    if why_no_half(Some(a)).is_some() || pair_of(layers, a).is_some() {
        return None;
    }
    Some(if s(a, "kind") == Some("vector") { Side::Pixel } else { Side::Vector })
}

/// The top layer of a kind (the one nearest the front).
pub fn top_layer_of<'a>(layers: &'a [Value], kind: &str) -> Option<&'a Value> {
    layers.iter().rev().find(|l| s(l, "kind") == Some(kind))
}

/// `sizeForNewPixelLayer`: the square size for a new pixel layer: the top pixel layer's, else a tile layer's (tiles sit on a pixel grid
/// too, so the art lines up), else the preference.
pub fn size_for_new_pixel_layer(layers: &[Value], preferred: f64) -> (f64, SizeFrom) {
    if let Some(t) = top_layer_of(layers, "pixel") {
        return (f(t, "pixelSize"), SizeFrom::Layer);
    }
    if let Some(t) = top_layer_of(layers, "tilemap") {
        return (f(t, "pixelSize"), SizeFrom::Tiles);
    }
    (1f64.max(fl_geom::js::round(preferred)), SizeFrom::Prefs)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeFrom {
    Layer,
    Tiles,
    Prefs,
}

/// What the screen says about a thing it did.
#[derive(Clone, Debug, PartialEq)]
pub struct Say {
    pub text: String,
    /// A good-news line (a green toast), not a plain note.
    pub success: bool,
    pub ms: u32,
}

impl Say {
    fn plain(text: impl Into<String>) -> Say {
        Say { text: text.into(), success: false, ms: 0 }
    }
    fn good(text: impl Into<String>, ms: u32) -> Say {
        Say { text: text.into(), success: true, ms }
    }
}

/// What beginning a stroke came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Began {
    /// The tool goes ahead on the layer you are on.
    Stay,
    /// The tool goes ahead, on the other half you were taken to.
    Went(String),
    /// A layer was made for the stroke (with the stroke's own Undo step joined to it), and you are on it.
    Made { layer_id: String, name: String, from: String, kind: Side, size: f64 },
    /// The stroke can't go ahead, with the reason in plain words (nothing was changed).
    Refused(String),
}

pub const LOCKED: &str = "This layer is locked. Unlock it in the timeline to draw on it.";

/// `beginStroke`: called at the start of a press, before the tool sees it. Moves you to the layer the stroke should go to, making it first
/// when it is not there. `make_layer` is the remembered answer to "make a layer when there is none" (`make` or `tell`).
pub fn begin_stroke(ops: &mut Ops, tool_id: &str, tool_layers: &[String], make_layer: &str, new_pixel_size: f64) -> Began {
    let look = |ops: &Ops| {
        let (doc, ui) = (ops.store.doc(), ops.store.ui());
        let active = active_of(doc, ui.active_layer_id.as_deref());
        let plan = plan_stroke(crate::doc::layers(doc), active, tool_id, tool_layers);
        (active.cloned(), plan)
    };
    let (mut active, mut plan) = look(ops);
    if plan == StrokePlan::Stay || active.is_none() {
        return Began::Stay;
    }
    // A layer made for an earlier press that drew nothing is taken back before this one starts.
    if ops.store.end_join() {
        (active, plan) = look(ops);
    }
    let Some(active) = active else { return Began::Stay };
    match plan {
        StrokePlan::Stay => Began::Stay,
        StrokePlan::Go(id) => {
            // A hidden or locked half is the tool's own hint to give, once you are on it.
            ops.store.set_ui(UiPatch { active_layer_id: Some(Some(id.clone())), ..Default::default() });
            Began::Went(id)
        }
        StrokePlan::Make { kind, .. } => {
            // Making the other half writes blank keys onto this layer's pair, which a locked layer does not allow.
            if truthy(active.get("locked")) {
                return Began::Refused(LOCKED.into());
            }
            if let Some(why) = why_no_half(Some(&active)) {
                return Began::Refused(why.into());
            }
            // Someone who said "do not make layers for me" is not given one by a stroke either.
            if make_layer == "tell" {
                return Began::Refused(format!("There is no {} layer next to \"{}\" yet. Add one with New {} layer in the Layers menu, then draw on it.", kind.word(), s_or_empty(&active, "name"), kind.word()));
            }
            let (size, _) = size_for_new_pixel_layer(crate::doc::layers(ops.store.doc()), new_pixel_size);
            let from = s_or_empty(&active, "id").to_string();
            let made = ops.make_half(&format!("Add a {} layer for this stroke", kind.word()), &from, kind.word(), size);
            let Some(made) = made else { return Began::Refused("That layer could not be given another half.".into()) };
            // The stroke that comes next joins this step, so Undo takes back the layer with it.
            ops.store.join_next(Some(UiPatch { active_layer_id: Some(Some(from.clone())), ..Default::default() }), Some(UiPatch { active_layer_id: Some(Some(made.clone())), ..Default::default() }));
            ops.store.set_ui(UiPatch { active_layer_id: Some(Some(made.clone())), ..Default::default() });
            let name = find_layer(ops.store.doc(), Some(&made)).map(|l| s_or_empty(l, "name").to_string()).unwrap_or_default();
            Began::Made { layer_id: made, name, from: s_or_empty(&active, "name").to_string(), kind, size }
        }
    }
}

/// `tellOnce`'s words: the first time a stroke makes a layer, say so, naming it.
pub fn told_once(name: &str, from: &str, kind: Side, size: f64) -> Say {
    let squares = if kind == Side::Pixel { format!(" Its squares are {} wide.", fl_geom::js::num_to_string(size)) } else { String::new() };
    Say::good(format!("Made \"{name}\" beside \"{from}\" for that stroke.{squares} The two show as one row in Layers, and Undo takes back the layer along with the stroke."), 7000)
}

/// `addHalfNow`: makes the other half of the layer you are on now, without drawing, and goes to it. What to say, if anything.
pub fn add_half_now(ops: &mut Ops, new_pixel_size: f64) -> Option<Say> {
    let (doc, ui) = (ops.store.doc(), ops.store.ui());
    let active = active_of(doc, ui.active_layer_id.as_deref()).cloned();
    if let Some(a) = &active {
        if pair_of(crate::doc::layers(doc), a).is_some() {
            return Some(Say::plain(format!("\"{}\" already has its other half.", s_or_empty(a, "name"))));
        }
    }
    if let Some(why) = why_no_half(active.as_ref()) {
        return Some(Say::plain(why));
    }
    let kind = missing_half_kind(crate::doc::layers(doc), active.as_ref())?;
    let active = active?;
    let (size, _) = size_for_new_pixel_layer(crate::doc::layers(doc), new_pixel_size);
    let made = ops.make_half(&format!("Add a {} layer beside this one", kind.word()), s_or_empty(&active, "id"), kind.word(), size)?;
    ops.store.set_ui(UiPatch { active_layer_id: Some(Some(made.clone())), ..Default::default() });
    let name = find_layer(ops.store.doc(), Some(&made)).map(|l| s_or_empty(l, "name").to_string()).unwrap_or_default();
    Some(Say::good(format!("Made \"{name}\" beside \"{}\". They show as one row in Layers.", s_or_empty(&active, "name")), 4000))
}

// ---------------------------------------------------------------- going to a kind of layer

/// What going to a kind of layer does: nothing (already there), go to a layer, or make one because there is none.
#[derive(Clone, Debug, PartialEq)]
pub enum PressPlan {
    Stay,
    Go { layer_id: String, name: String },
    Make,
}

/// `planPress`.
pub fn plan_press(layers: &[Value], active: Option<&Value>, side: Side) -> PressPlan {
    if Side::of_kind(active.and_then(|l| s(l, "kind"))) == Some(side) {
        return PressPlan::Stay;
    }
    // The layer's own other half first: that is the drawing you are in.
    let half = active.and_then(|a| pair_of(layers, a)).filter(|h| Side::of_kind(s(h, "kind")) == Some(side));
    match half.or_else(|| top_layer_of(layers, side.word())) {
        Some(l) => PressPlan::Go { layer_id: s_or_empty(l, "id").to_string(), name: s_or_empty(l, "name").to_string() },
        None => PressPlan::Make,
    }
}

/// What the screen has to do after a press, beyond what was done to the store.
#[derive(Clone, Debug, PartialEq)]
pub enum Pressed {
    /// Nothing to do.
    Nothing,
    /// Something was done, with words.
    Said(Say),
    /// No layer of that kind and nothing to go to: ask whether to make one (`toggle.makeLayer`), then call `make_layer_for`.
    AskToMake(Side),
}

/// `makeLayerFor`: makes a layer of a kind, above the one you are on, and says what it chose (the square size, for pixels).
pub fn make_layer_for(ops: &mut Ops, side: Side, new_pixel_size: f64) -> Say {
    if side == Side::Vector {
        let o = ops.add_vector_layer(None);
        let name = o.id.as_deref().and_then(|id| find_layer(ops.store.doc(), Some(id))).map(|l| s_or_empty(l, "name").to_string()).unwrap_or_default();
        return Say::good(format!("Made a vector layer{} and moved you to it.", if name.is_empty() { String::new() } else { format!(" called \"{name}\"") }), 3200);
    }
    let (size, from) = size_for_new_pixel_layer(crate::doc::layers(ops.store.doc()), new_pixel_size);
    let o = ops.add_pixel_layer(None, Some(size));
    let name = o.id.as_deref().and_then(|id| find_layer(ops.store.doc(), Some(id))).map(|l| s_or_empty(l, "name").to_string()).unwrap_or_default();
    let why = match from {
        SizeFrom::Layer => "the same as your other pixel layer",
        SizeFrom::Tiles => "the same as your tile layer",
        SizeFrom::Prefs => "from your Preferences",
    };
    Say::good(format!("Made a pixel layer{}. Its squares are {} wide, {why}.", if name.is_empty() { String::new() } else { format!(" called \"{name}\"") }, fl_geom::js::num_to_string(size)), 5000)
}

/// `goToSide`: goes to the layer's other half when it is that kind, else to the top layer of that kind, or, with none, asks to make one.
pub fn go_to_side(ops: &mut Ops, side: Side) -> Pressed {
    let plan = {
        let (doc, ui) = (ops.store.doc(), ops.store.ui());
        plan_press(crate::doc::layers(doc), active_of(doc, ui.active_layer_id.as_deref()), side)
    };
    match plan {
        PressPlan::Stay => Pressed::Nothing,
        PressPlan::Go { layer_id, name } => {
            ops.store.set_ui(UiPatch { active_layer_id: Some(Some(layer_id)), ..Default::default() });
            Pressed::Said(Say::good(format!("Now on the {} layer \"{name}\".", side.word()), 2200))
        }
        PressPlan::Make => Pressed::AskToMake(side),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn layers() -> Vec<Value> {
        vec![
            json!({"id": "A", "name": "Ink", "kind": "vector", "pair": "B"}),
            json!({"id": "B", "name": "Ink (pixels)", "kind": "pixel", "pair": "A"}),
            json!({"id": "C", "name": "Top", "kind": "pixel"}),
            json!({"id": "T", "name": "Level", "kind": "tilemap"}),
        ]
    }

    #[test]
    fn going_to_a_kind_prefers_the_layers_own_other_half() {
        let l = layers();
        assert!(pair_of(&l, &l[0]).is_some(), "Ink has a half");
        let go = |i: &str, n: &str| PressPlan::Go { layer_id: i.into(), name: n.into() };
        assert_eq!(plan_press(&l, Some(&l[0]), Side::Pixel), go("B", "Ink (pixels)"));
        assert_eq!(plan_press(&l, Some(&l[1]), Side::Vector), go("A", "Ink"), "and back");
        assert_eq!(plan_press(&l, Some(&l[3]), Side::Pixel), go("C", "Top"), "with no half, the top one");
        assert_eq!(plan_press(&l, Some(&l[2]), Side::Pixel), PressPlan::Stay);
        assert_eq!(plan_press(&l[2..], Some(&l[2]), Side::Vector), PressPlan::Make);
    }

    #[test]
    fn a_tool_for_both_kinds_writes_the_kind_of_the_layer() {
        let l = layers();
        let both = ["vector".to_string(), "pixel".to_string()];
        let pixel = ["pixel".to_string()];
        assert_eq!(wanted_kind("brush", &both, Some(&l[0])), None);
        assert_eq!(wanted_kind("brush", &both, Some(&l[1])), None);
        assert_eq!(wanted_kind("shade", &pixel, Some(&l[0])), Some(Side::Pixel));
        assert_eq!(wanted_kind("shade", &pixel, Some(&l[3])), None, "a tile layer has no other half");
        assert_eq!(wanted_kind("pixel-select-wand", &pixel, Some(&l[0])), None, "only tools that put marks down");
    }
}
