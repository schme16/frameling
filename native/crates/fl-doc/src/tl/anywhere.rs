//! Draw anywhere (`src/ui/drawAnywhere.ts` and the switch half of `src/ui/drawingMode.ts`): the tool decides what it writes. At the
//! start of a stroke, if the layer you are on is the other kind from what the stroke writes (you pressed Pixels while on a vector layer,
//! or the tool only draws pixels), the stroke goes to the other half of the layer's pair, made if it is missing. The layer and the stroke
//! are one Undo. Everything here works on the store and says what happened as words for the screen to show; the screen's own part (the
//! toasts, the rail) is the app's.
//!
//! What you are about to write, the "draw intent", belongs to the layer it was set on: pressing the other side of the Pixels | Vectors
//! switch does not move you, it says what the next stroke is. Picking another layer puts the switch back to that layer's own kind.

use serde_json::Value;

use super::ops::Ops;
use super::pairs_edit::why_no_half;
use crate::doc::find_layer;
use crate::jv::{f, s, s_or_empty, truthy};
use crate::settle::pairs::pair_of;
use crate::store::UiPatch;

/// Which side of the Pixels | Vectors switch.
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
    /// What is on the switch.
    pub fn label(self) -> &'static str {
        match self {
            Side::Pixel => "Pixels",
            Side::Vector => "Vectors",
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

/// The side you pressed on a layer and have not drawn on yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawIntent(Option<(Side, String)>);

impl DrawIntent {
    /// `setDrawIntent`: says what the next stroke on this layer is, whatever the layer is. None clears it.
    pub fn set(&mut self, side: Option<Side>, layer_id: Option<&str>) {
        self.0 = side.zip(layer_id).map(|(s, l)| (s, l.to_string()));
    }
    pub fn clear(&mut self) {
        self.0 = None;
    }
    /// `drawIntentFor`: the side pressed on this layer, or None.
    pub fn for_layer(&self, layer_id: Option<&str>) -> Option<Side> {
        self.0.as_ref().filter(|(_, l)| Some(l.as_str()) == layer_id).map(|(s, _)| *s)
    }
    /// `drawKind`: the kind the next stroke will be: the side you pressed on this layer, or else the layer's own kind. Picking another
    /// layer drops the intent.
    pub fn kind(&mut self, layers: &[Value], active_id: Option<&str>) -> Option<String> {
        let l = active_id.filter(|i| !i.is_empty()).and_then(|i| layers.iter().find(|l| s(l, "id") == Some(i))).or_else(|| layers.last())?;
        let id = s_or_empty(l, "id");
        if self.0.as_ref().is_some_and(|(_, lid)| lid != id) {
            self.0 = None;
        }
        Some(match &self.0 {
            Some((side, _)) => side.word().to_string(),
            None => s_or_empty(l, "kind").to_string(),
        })
    }
}

fn is_draw_kind(k: Option<&str>) -> bool {
    matches!(k, Some("vector") | Some("pixel"))
}

/// The layer in use: the picked one, else the top one.
pub fn active_of<'a>(doc: &'a Value, active_id: Option<&str>) -> Option<&'a Value> {
    find_layer(doc, active_id).or_else(|| crate::doc::layers(doc).last())
}

/// `wantedKind`: the kind of layer a stroke wants, or None when it is happy on the layer you are on.
pub fn wanted_kind(tool_id: &str, tool_layers: &[String], active: Option<&Value>, side: Option<Side>) -> Option<Side> {
    let active = active.filter(|a| is_draw_kind(s(a, "kind")))?;
    if !STROKE_TOOLS.contains(&tool_id) {
        return None;
    }
    let kinds: Vec<Side> = tool_layers.iter().filter_map(|k| Side::of_kind(Some(k))).collect();
    if kinds.is_empty() {
        return None;
    }
    let own = Side::of_kind(s(active, "kind"))?;
    // A tool that cannot draw on this kind of layer writes the kind it can.
    if !kinds.contains(&own) {
        return if kinds.len() == 1 { Some(kinds[0]) } else { None };
    }
    // A tool that does both writes what the switch says.
    match side {
        Some(sd) if kinds.len() == 2 && sd != own => Some(sd),
        _ => None,
    }
}

/// What a press does before the tool gets it: nothing, go to the other half, or make it.
#[derive(Clone, Debug, PartialEq)]
pub enum StrokePlan {
    Stay,
    Go(String),
    Make { from: String, kind: Side },
}

/// `planStroke`.
pub fn plan_stroke(layers: &[Value], active: Option<&Value>, tool_id: &str, tool_layers: &[String], side: Option<Side>) -> StrokePlan {
    let (Some(want), Some(active)) = (wanted_kind(tool_id, tool_layers, active, side), active) else { return StrokePlan::Stay };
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
pub fn begin_stroke(ops: &mut Ops, intent: &mut DrawIntent, tool_id: &str, tool_layers: &[String], make_layer: &str, new_pixel_size: f64) -> Began {
    let look = |ops: &Ops, intent: &DrawIntent| {
        let (doc, ui) = (ops.store.doc(), ops.store.ui());
        let active = active_of(doc, ui.active_layer_id.as_deref());
        let plan = plan_stroke(crate::doc::layers(doc), active, tool_id, tool_layers, intent.for_layer(active.map(|a| s_or_empty(a, "id"))));
        (active.cloned(), plan)
    };
    let (mut active, mut plan) = look(ops, intent);
    if plan == StrokePlan::Stay || active.is_none() {
        return Began::Stay;
    }
    // A layer made for an earlier press that drew nothing is taken back before this one starts.
    if ops.store.end_join() {
        (active, plan) = look(ops, intent);
    }
    let Some(active) = active else { return Began::Stay };
    match plan {
        StrokePlan::Stay => Began::Stay,
        StrokePlan::Go(id) => {
            intent.clear();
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
            // Someone who said "do not make layers for me" at the switch is not given one by a stroke either.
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
            intent.clear();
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
pub fn add_half_now(ops: &mut Ops, intent: &mut DrawIntent, new_pixel_size: f64) -> Option<Say> {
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
    intent.clear();
    let name = find_layer(ops.store.doc(), Some(&made)).map(|l| s_or_empty(l, "name").to_string()).unwrap_or_default();
    Some(Say::good(format!("Made \"{name}\" beside \"{}\". They show as one row in Layers.", s_or_empty(&active, "name")), 4000))
}

// ---------------------------------------------------------------- the Pixels | Vectors switch

/// What pressing a side does: nothing (already there), go to a layer, or make one because there is none.
#[derive(Clone, Debug, PartialEq)]
pub enum PressPlan {
    Stay,
    Go { layer_id: String, name: String },
    Make,
}

/// `planPress`.
pub fn plan_press(layers: &[Value], kind: Option<&str>, side: Side) -> PressPlan {
    if Side::of_kind(kind) == Some(side) {
        return PressPlan::Stay;
    }
    match top_layer_of(layers, side.word()) {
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

/// `goToLayerKind`: goes to the top layer of a kind and picks it. With none, says so and how to make one.
pub fn go_to_layer_kind(ops: &mut Ops, kind: Side, because: Option<&str>) -> (bool, Say) {
    let top = top_layer_of(crate::doc::layers(ops.store.doc()), kind.word()).map(|l| (s_or_empty(l, "id").to_string(), s_or_empty(l, "name").to_string()));
    let Some((id, name)) = top else {
        return (false, Say::plain(format!("There is no {} layer yet. Add one with New {} layer in the Layers menu, then go to it.", kind.word(), kind.word())));
    };
    ops.store.set_ui(UiPatch { active_layer_id: Some(Some(id)), ..Default::default() });
    let text = match because {
        Some(b) => format!("{b} works on {} layers, so you are now on \"{name}\".", kind.word()),
        None => format!("Now on the {} layer \"{name}\".", kind.word()),
    };
    (true, Say::good(text, 2200))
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

/// `goToSide`: goes to the top layer of that kind, or, with none, asks to make one. The way for the layers that cannot have another half
/// (tile and camera layers, a bones layer), and for the "Go to a pixel layer" commands.
pub fn go_to_side(ops: &mut Ops, side: Side, because: Option<&str>) -> Pressed {
    let kind = {
        let (doc, ui) = (ops.store.doc(), ops.store.ui());
        active_of(doc, ui.active_layer_id.as_deref()).and_then(|l| s(l, "kind")).map(str::to_string)
    };
    match plan_press(crate::doc::layers(ops.store.doc()), kind.as_deref(), side) {
        PressPlan::Stay => Pressed::Nothing,
        PressPlan::Go { .. } => Pressed::Said(go_to_layer_kind(ops, side, because).1),
        PressPlan::Make => Pressed::AskToMake(side),
    }
}

/// `pressSide`: presses a side of the switch: goes to the other half of the layer, or says what the next stroke is (and the stroke makes
/// the other half when it lands), or goes to the top layer of that kind.
pub fn press_side(ops: &mut Ops, intent: &mut DrawIntent, side: Side, because: Option<&str>) -> Pressed {
    let (doc, ui) = (ops.store.doc(), ops.store.ui());
    let active = active_of(doc, ui.active_layer_id.as_deref()).cloned();
    if let Some(a) = &active {
        if let Some(own) = Side::of_kind(s(a, "kind")) {
            let kind_now = intent.kind(crate::doc::layers(doc), ui.active_layer_id.as_deref());
            if Side::of_kind(kind_now.as_deref()) == Some(side) {
                return Pressed::Nothing;
            }
            // Its other half, if it has one, is where you go. Otherwise nothing moves: the next stroke is what changes, and it makes the
            // other half when it lands.
            if let Some(half) = pair_of(crate::doc::layers(doc), a) {
                if Side::of_kind(s(half, "kind")) == Some(side) {
                    let id = s_or_empty(half, "id").to_string();
                    intent.clear();
                    ops.store.set_ui(UiPatch { active_layer_id: Some(Some(id)), ..Default::default() });
                    return Pressed::Nothing;
                }
            }
            if side == own {
                intent.clear();
                return Pressed::Nothing;
            }
            if why_no_half(Some(a)).is_none() {
                intent.set(Some(side), Some(s_or_empty(a, "id")));
                return match because {
                    Some(b) => Pressed::Said(Say::plain(format!(
                        "{b} draws {}, so your next stroke goes on a {} layer next to \"{}\".",
                        if side == Side::Pixel { "pixels" } else { "vectors" },
                        side.word(),
                        s_or_empty(a, "name")
                    ))),
                    None => Pressed::Nothing,
                };
            }
        }
    }
    go_to_side(ops, side, because)
}
