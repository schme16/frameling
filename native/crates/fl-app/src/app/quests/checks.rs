//! What counts as done, for every step of every quest: today's checks (`library.ts` and the `quest.ts` beside each feature), each a plain
//! function of the document, the app's state and what happened since the step began.

use super::predicates::*;
use super::types::Probe;
use fl_doc::boards::{artboards_of, content_of};
use fl_doc::doc::{cel_at, layers, num};
use fl_doc::store::UiState;
use fl_doc::tl::pixels::{block_of, place_on_grid};
use serde_json::Value;
use std::collections::HashSet;

/// The state of the app at one moment: what a step looks at, and what it compares against.
pub struct Snap<'a> {
    pub doc: Doc<'a>,
    /// The document the file holds (a tile open for drawing is a small document inside it).
    pub root: &'a Value,
    pub ui: &'a UiState,
}

/// How things stood when the step began, for "has it changed since" checks.
pub struct Entry {
    pub doc: Value,
    pub ui: UiState,
    pub probe: Probe,
}

/// Everything a step's check gets to look at.
pub struct Ctx<'a> {
    pub now: Snap<'a>,
    pub entry: &'a Entry,
    pub probe: &'a Probe,
    /// Command ids that ran since this step began.
    pub ran: &'a HashSet<String>,
    /// Undo labels of new edits since this step began ("Draw stroke", "Fill"...).
    pub edits: &'a [String],
    /// Frames the playhead has been on since this step began.
    pub frames: &'a [f64],
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(x)) => x.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(t)) => !t.is_empty(),
        Some(_) => true,
    }
}

/// JavaScript's `Number(v)`, which is what the glow checks use on a value that may be a number or a number written out.
fn js_number(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(*b),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(t)) => {
            let t = t.trim();
            if t.is_empty() { 0.0 } else { t.parse::<f64>().unwrap_or(f64::NAN) }
        }
        Some(_) => f64::NAN,
    }
}

fn layer_named<'a>(doc: &'a Value, name: &str) -> Option<&'a Value> {
    layers(doc).iter().find(|l| s(l, "name") == name)
}

// ---------------------------------------------------------------- tweens

/// The first key with in-betweens on any layer, and the key after it.
pub struct FirstTween<'a> {
    pub from: Option<Value>,
    pub to: Option<Value>,
    pub ease: Option<&'a str>,
}

pub fn first_tween(doc: &Value) -> Option<FirstTween<'_>> {
    for l in layers(doc) {
        let cels = list(l, "cels");
        let Some(i) = cels.iter().position(|c| truthy(c.get("tween"))) else { continue };
        let first = |c: Option<&Value>| -> Option<Value> {
            let id = c?.get("drawingId")?.as_str()?;
            fl_format::packed::drawing(doc, id)?.get("shapes")?.as_array()?.iter().find(|x| s(x, "type") == "instance").cloned()
        };
        return Some(FirstTween { from: first(cels.get(i)), to: first(cels.get(i + 1)), ease: cels[i].get("tween").and_then(|t| t.get("ease")).and_then(Value::as_str) });
    }
    None
}

/// Has the end key been moved, turned or resized away from the start?
pub fn tween_moves(doc: &Value) -> bool {
    let Some(t) = first_tween(doc) else { return false };
    let (Some(a), Some(b)) = (t.from.as_ref().and_then(|x| x.get("transform")), t.to.as_ref().and_then(|x| x.get("transform"))) else { return false };
    (num(a, "x") - num(b, "x")).hypot(num(a, "y") - num(b, "y")) > 4.0
        || (num(a, "rotation") - num(b, "rotation")).abs() > 3.0
        || (num(a, "scaleX") - num(b, "scaleX")).abs() > 0.05
        || (num(a, "scaleY") - num(b, "scaleY")).abs() > 0.05
}

// ---------------------------------------------------------------- tiles

fn tile_count(doc: &Value) -> usize {
    doc.get("tileset").map(|t| list(t, "tiles").len()).unwrap_or(0)
}

/// Paint that runs off one edge and carries on at the other: a pixel on the left edge touching one on the right edge (straight across or one
/// step up or down, counting round the wrap), or the same between top and bottom. A tile painted all over doesn't count (that's a fill).
pub fn paints_across_edge(w: usize, h: usize, px: &[u8]) -> bool {
    if w == 0 || h == 0 || px.len() < w * h * 4 {
        return false;
    }
    let on = |x: i64, y: i64| px[((y.rem_euclid(h as i64) as usize) * w + x.rem_euclid(w as i64) as usize) * 4 + 3] > 0;
    if px.chunks_exact(4).all(|p| p[3] > 0) {
        return false;
    }
    let (wi, hi) = (w as i64, h as i64);
    for y in 0..hi {
        if on(0, y) && (on(wi - 1, y - 1) || on(wi - 1, y) || on(wi - 1, y + 1)) {
            return true;
        }
    }
    for x in 0..wi {
        if on(x, 0) && (on(x - 1, hi - 1) || on(x, hi - 1) || on(x + 1, hi - 1)) {
            return true;
        }
    }
    false
}

fn open_tile_paints_across_edge(c: &Ctx) -> bool {
    if !c.probe.editing_tile {
        return false;
    }
    let doc = c.now.doc.v;
    let Some(layer) = layers(doc).iter().find(|l| s(l, "kind") == "pixel") else { return false };
    let Some(d) = drawing_at(doc, layer, c.now.ui.frame).filter(|d| s(d, "kind") == "pixel") else { return false };
    let d = &*d;
    let size = num(layer, "pixelSize").max(1.0);
    let (gw, gh) = ((num(doc, "width") / size).ceil() as usize, (num(doc, "height") / size).ceil() as usize);
    let px = place_on_grid(&block_of(d, c.now.doc.blobs), gw, gh);
    paints_across_edge(gw, gh, &px)
}

/// Tiles placed on the active tilemap layer at this frame.
fn stamped_tiles(c: &Ctx) -> usize {
    let doc = c.now.doc.v;
    let active = c.now.ui.active_layer_id.as_deref();
    let layer = layers(doc).iter().find(|l| Some(s(l, "id")) == active && s(l, "kind") == "tilemap").or_else(|| layers(doc).iter().find(|l| s(l, "kind") == "tilemap"));
    let Some(layer) = layer else { return 0 };
    let Some(d) = drawing_at(doc, layer, c.now.ui.frame).filter(|d| s(d, "kind") == "tilemap") else { return 0 };
    let d = &*d;
    list(d, "cells").iter().filter(|v| (v.as_u64().unwrap_or(0) as u32) & 0x0fff_ffff != 0).count()
}

// ---------------------------------------------------------------- rigs

fn rig_of(doc: &Value) -> Option<&Value> {
    layers(doc).iter().find(|l| s(l, "kind") == "vector" && truthy(l.get("rig")))
}

fn bone_count(doc: &Value) -> usize {
    rig_of(doc).and_then(|l| l.get("rig")).map(|r| list(r, "bones").len()).unwrap_or(0)
}

/// A pose key after the first frame that turns some bone.
pub fn posed_later(doc: &Value) -> bool {
    let Some(r) = rig_of(doc) else { return false };
    list(r, "cels").iter().any(|c| {
        if num(c, "start") == 0.0 {
            return false;
        }
        let pose = c.get("drawingId").and_then(Value::as_str).and_then(|id| fl_format::packed::drawing(doc, id)).and_then(|d| d.get("pose").cloned()).and_then(|p| if let Value::Object(o) = p { Some(o) } else { None });
        pose.as_ref().is_some_and(|p| p.values().any(|b| b.get("r").and_then(Value::as_f64).is_some_and(|r| r.abs() > 4.0) || num(b, "x").hypot(num(b, "y")) > 4.0))
    })
}

// ---------------------------------------------------------------- effects

const LIT: [&str; 4] = ["add", "screen", "lighten", "color-dodge"];

fn glow_of(l: &Value) -> Option<&Value> {
    list(l, "effects").iter().find(|e| s(e, "kind") == "glow")
}

/// The lantern's glow, or any glow when the lantern was renamed.
fn glow(doc: &Value) -> Option<&Value> {
    layer_named(doc, "Lantern").and_then(glow_of).or_else(|| layers(doc).iter().find_map(glow_of))
}

/// The glow is noticeably bigger than it starts.
pub fn big_glow(doc: &Value) -> bool {
    let Some(e) = glow(doc) else { return false };
    js_number(e.get("values").and_then(|v| v.get("size"))) >= 20.0 || list(e, "keys").iter().any(|k| js_number(k.get("values").and_then(|v| v.get("size"))) >= 20.0)
}

/// The glow changes over time: two keys or more, with something different between them.
pub fn flickers(doc: &Value) -> bool {
    let Some(e) = glow(doc) else { return false };
    let keys = list(e, "keys");
    let text = |k: &Value| k.get("values").map(|v| v.to_string());
    keys.len() >= 2 && keys.iter().any(|k| text(k) != text(&keys[0]))
}

// ---------------------------------------------------------------- particles

fn emitters(doc: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for (_, d) in fl_format::packed::drawings(doc) {
        if s(&d, "kind") == "vector" {
            out.extend(list(&d, "shapes").iter().filter(|x| s(x, "type") == "particles").cloned());
        }
    }
    out
}

const MOTION: [&str; 12] = ["speed", "gravity", "wind", "spread", "direction", "rate", "burst", "life", "drag", "sizeStart", "sizeEnd", "spin"];

/// Some emitter flies differently from the preset it started from.
pub fn tweaked_motion(doc: &Value) -> bool {
    emitters(doc).iter().any(|e| match fl_particles::model::preset_by_id(e.get("preset").and_then(Value::as_str)) {
        None => true,
        Some(p) => {
            let v = Value::Object((p.values)());
            MOTION.iter().any(|k| (js_number(e.get(*k)) - js_number(v.get(*k))).abs() > 0.001)
        }
    })
}

/// Some emitter has colours of its own.
pub fn recoloured(doc: &Value) -> bool {
    emitters(doc).iter().any(|e| match fl_particles::model::preset_by_id(e.get("preset").and_then(Value::as_str)) {
        None => true,
        Some(p) => {
            let v = Value::Object((p.values)());
            let low = |x: &Value, k: &str| s(x, k).to_lowercase();
            low(e, "colorStart") != low(&v, "colorStart") || low(e, "colorEnd") != low(&v, "colorEnd")
        }
    })
}

fn seeds(doc: &Value) -> String {
    emitters(doc).iter().map(|e| format!("{}:{}", s(e, "id"), e.get("seed").map(js_text).unwrap_or_else(|| "undefined".into()))).collect::<Vec<_>>().join(",")
}

fn js_text(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        other => other.to_string(),
    }
}

// ---------------------------------------------------------------- text

/// Every text shape with something typed in it.
fn texts(doc: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for l in layers(doc) {
        for c in list(l, "cels") {
            let d = c.get("drawingId").and_then(Value::as_str).and_then(|id| fl_format::packed::drawing(doc, id));
            if let Some(d) = d.filter(|d| s(d, "kind") == "vector") {
                out.extend(list(&d, "shapes").iter().filter(|x| s(x, "type") == "text" && !s(x, "text").trim().is_empty()).cloned());
            }
        }
    }
    out
}

fn animators(t: &Value) -> &[Value] {
    list(t, "animators")
}

// ---------------------------------------------------------------- the camera

fn camera_of(doc: &Value) -> Option<&Value> {
    layers(doc).iter().find(|l| s(l, "kind") == "camera")
}

/// Two camera keys or more that look at different places.
pub fn camera_moves(doc: &Value) -> bool {
    let Some(cam) = camera_of(doc) else { return false };
    let views: HashSet<Option<String>> = list(cam, "cels").iter().map(|c| c.get("drawingId").and_then(Value::as_str).and_then(|id| fl_format::packed::drawing(doc, id)).and_then(|d| d.get("view").map(Value::to_string))).collect();
    views.len() >= 2
}

// ---------------------------------------------------------------- pixel ways

/// How many boards have any colour on them, on any frame.
pub fn inked_boards(doc: Doc) -> usize {
    artboards_of(doc.v)
        .iter()
        .filter(|a| {
            let Some(c) = content_of(doc.v, s(a, "id")) else { return false };
            list(&c, "layers").iter().any(|l| list(l, "cels").iter().any(|cel| painted_pixels(cel.get("drawingId").and_then(Value::as_str).and_then(|id| doc.v.get("drawings")?.get(id)), doc.blobs) > 0))
        })
        .count()
}

/// How many different colours are on the open frame (clear pixels don't count).
pub fn colours_at(doc: Doc, frame: f64) -> usize {
    let mut seen: HashSet<[u8; 3]> = HashSet::new();
    for l in layers(doc.v) {
        if s(l, "kind") != "pixel" {
            continue;
        }
        let Some(i) = cel_at(l, frame) else { continue };
        let d = list(l, "cels")[i].get("drawingId").and_then(Value::as_str).and_then(|id| fl_format::packed::drawing(doc.v, id));
        let Some(d) = d.filter(|d| s(d, "kind") == "pixel") else { continue };
        for p in pixels_of(&d, doc.blobs).chunks_exact(4) {
            if p[3] > 0 {
                seen.insert([p[0], p[1], p[2]]);
            }
        }
    }
    seen.len()
}

// ---------------------------------------------------------------- the checks

fn edited(c: &Ctx, label: &str) -> bool {
    c.edits.iter().any(|e| e == label)
}

/// Is this step done? None for a step that has no check (it is finished by its Next button). The Go live steps are checked by their own
/// snapshot (`golive_done`).
pub fn done(quest: &str, step: &str, c: &Ctx) -> Option<bool> {
    let doc = c.now.doc;
    let d = doc.v;
    let ui = c.now.ui;
    let frame = ui.frame;
    let ran = |id: &str| c.ran.contains(id);
    let export = |fmt: &str| c.probe.export_open && c.probe.export_format.as_deref() == Some(fmt);
    Some(match (quest, step) {
        ("first-animation", "draw") => has_ink_at(doc, 0.0),
        ("first-animation", "next-frame") => own_drawing_at(d, 1.0),
        ("first-animation", "change") => changed_from_previous(doc, 1.0),
        ("first-animation", "play") => ui.playing,

        ("bouncing-ball", "open") => is_bouncing_ball(d),
        ("bouncing-ball", "scrub") => c.frames.len() >= 4,
        ("bouncing-ball", "squash") => frame == squash_frame(d),
        ("bouncing-ball", "hold") => cel_signature(d) != cel_signature(&c.entry.doc),
        ("bouncing-ball", "play") => ui.playing,

        ("fill-it-in", "shape") => has_closed_shape_at(d, frame),
        ("fill-it-in", "bucket") => ui.tool == "fill",
        ("fill-it-in", "fill") => c.edits.iter().any(|l| l == "Fill" || l == "Recolour fill"),
        ("fill-it-in", "gap") => c.probe.fill_gap.is_some() && c.probe.fill_gap != c.entry.probe.fill_gap,

        ("pixel-pal", "draw") => painted_at(doc, frame) >= 6,
        ("pixel-pal", "fill") => edited(c, "Fill"),
        ("pixel-pal", "copy") => own_drawing_at(d, 1.0),
        ("pixel-pal", "change") => changed_from_previous(doc, 1.0),
        ("pixel-pal", "preview") => c.probe.preview_frames >= 24 || ran("pixel.previewSize") || ran("pixel.previewPlay"),

        ("shade-and-shine", "mirror") => ran("pixel.mirror") || c.probe.symmetry != "off",
        ("shade-and-shine", "outline") => painted_at(doc, frame) >= 10,
        ("shade-and-shine", "fill") => edited(c, "Fill"),
        ("shade-and-shine", "shade") | ("shade-and-shine", "shine") => edited(c, "Shade pixels"),
        ("shade-and-shine", "edge") => edited(c, "Add outline"),

        ("tiles", "make") => ran("tiles.new") || ran("tiles.newAndDraw") || tile_count(c.now.root) > tile_count(&c.entry.doc),
        ("tiles", "open") => c.probe.editing_tile && c.probe.tile_mode,
        ("tiles", "edge") => open_tile_paints_across_edge(c) && !c.edits.is_empty(),
        ("tiles", "done") => ran("tiles.done") || (!c.probe.editing_tile && tile_count(c.now.root) > 0),
        ("tiles", "layer") => layers(d).iter().any(|l| s(l, "kind") == "tilemap"),
        ("tiles", "stamp") => stamped_tiles(c) >= 3,

        ("first-tween", "draw") => has_ink_at(doc, 0.0),
        ("first-tween", "tween") => first_tween(d).is_some(),
        ("first-tween", "move") => tween_moves(d),
        ("first-tween", "ease") => first_tween(d).is_some_and(|t| t.ease != Some("easeInOut")),
        ("first-tween", "play") => ui.playing,

        ("share-it", "open") => c.probe.export_open,
        ("share-it", "gif") => export("gif"),

        ("bones-and-pose", "add") => rig_of(d).is_some(),
        ("bones-and-pose", "draw") => bone_count(d) >= 2,
        ("bones-and-pose", "attach") => layers(d).iter().filter(|l| truthy(l.get("bind"))).count() >= 2,
        ("bones-and-pose", "pose") => posed_later(d),
        ("bones-and-pose", "play") => ui.playing,

        ("make-it-glow", "glow") => glow(d).is_some(),
        ("make-it-glow", "size") => big_glow(d),
        ("make-it-glow", "blend") => layers(d).iter().any(|l| LIT.contains(&s(l, "blend"))),
        ("make-it-glow", "flicker") => flickers(d),
        ("make-it-glow", "play") => ui.playing,

        ("particle-party", "add") => !emitters(d).is_empty(),
        ("particle-party", "motion") => tweaked_motion(d),
        ("particle-party", "colour") => recoloured(d),
        ("particle-party", "shuffle") => seeds(d) != seeds(&c.entry.doc),
        ("particle-party", "play") => ui.playing,

        ("say-it-with-text", "type") => !texts(d).is_empty(),
        ("say-it-with-text", "animate") => texts(d).iter().any(|t| !animators(t).is_empty()),
        ("say-it-with-text", "wave") => texts(d).iter().any(|t| animators(t).len() >= 2 || animators(t).iter().any(|a| s(a, "kind") == "wave")),
        ("say-it-with-text", "play") => ui.playing,

        ("camera-move", "add") => camera_of(d).is_some(),
        ("camera-move", "move") => camera_moves(d),
        ("camera-move", "glide") => camera_of(d).is_some_and(|cam| list(cam, "cels").iter().any(|x| truthy(x.get("tween")))),
        ("camera-move", "depth") => layers(d).iter().any(|l| l.get("depth").and_then(Value::as_f64).unwrap_or(0.0) >= 1.0),
        ("camera-move", "look") => c.probe.looking_through,
        ("camera-move", "play") => ui.playing,

        ("one-tiny-picture", "draw") => painted_at(doc, frame) >= 8,
        ("one-tiny-picture", "swap") => Some(&ui.color) == c.entry.ui.fill_color.as_ref() && ui.fill_color.as_ref() == Some(&c.entry.ui.color),
        ("one-tiny-picture", "back") => colours_at(doc, frame) >= 2,
        ("one-tiny-picture", "export") => export("png"),

        ("board-by-board", "one") => inked_boards(doc) >= 1,
        ("board-by-board", "two") => inked_boards(doc) >= 2,
        ("board-by-board", "three") => inked_boards(doc) >= 3,
        ("board-by-board", "play") => ran("artboards.playAll"),
        ("board-by-board", "sheet") => export("sheet"),

        ("cast-on-a-sheet", "hero") => inked_boards(doc) >= 1,
        ("cast-on-a-sheet", "item") => inked_boards(doc) >= 2,
        ("cast-on-a-sheet", "sheet") => export("sheet"),

        ("turn-the-page", "turn") => c.probe.turned,
        ("turn-the-page", "straight") => !c.probe.turned,

        ("go-live", step) => golive_done(step, &c.probe.golive)?,
        _ => return None,
    })
}

/// The Go live checks as plain functions of a snapshot (`src/golive/logic.ts`).
pub fn golive_done(step: &str, s: &super::types::GoLiveSnapshot) -> Option<bool> {
    Some(match step {
        "audience" => s.audience_on,
        // Firebot users save the file, everybody else copies the address.
        "door" => s.setup_file_saved || s.door_address_copied,
        "obs" => s.obs_connected,
        "safe" => s.stream_safe_on,
        "twitch" => s.twitch_signed_in,
        "overlay" => s.overlay_address_copied,
        "test" => s.overlay_tested,
        _ => return None,
    })
}

#[cfg(test)]
pub const GO_LIVE_STEPS: [&str; 7] = ["audience", "door", "obs", "safe", "twitch", "overlay", "test"];
