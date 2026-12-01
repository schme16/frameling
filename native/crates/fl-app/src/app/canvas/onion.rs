//! Which frames the onion skin shows around the current one (`src/canvas/onion.ts`), the clips it stays inside
//! (`src/core/clipScope.ts`), and what the empty frame ghost and the light table show (`ghost.ts`, `lightTable.ts`). All pure,
//! on the plain document, so the canvas and the tests agree.

use fl_doc::pose::pose_at;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashSet;

/// A run of frames, first and last inclusive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub start: f64,
    pub end: f64,
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// A clip's frames, first to last whichever way round its ends were stored.
pub fn clip_span(c: &Value) -> Span {
    let (a, b) = (num(c, "start"), num(c, "end"));
    Span { start: a.min(b), end: a.max(b) }
}

/// The clip a frame is in. When clips overlap, `prefer` (the one picked on the timeline) wins if it holds the frame, else the
/// shortest, which is the most specific, else the one that starts first.
pub fn clip_at_frame<'a>(doc: &'a Value, frame: f64, prefer: Option<&str>) -> Option<&'a Value> {
    let mut best: Option<&Value> = None;
    let mut best_len = f64::INFINITY;
    for c in list(doc, "clips") {
        let s = clip_span(c);
        if frame < s.start || frame > s.end {
            continue;
        }
        if prefer.is_some() && text(c, "id") == prefer {
            return Some(c);
        }
        let len = s.end - s.start;
        if len < best_len || (len == best_len && best.is_some_and(|b| s.start < clip_span(b).start)) {
            best = Some(c);
            best_len = len;
        }
    }
    best
}

/// What the onion skin reads of the settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnionLook {
    pub before: f64,
    pub after: f64,
    pub keys_only: bool,
    pub across_clips: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Before,
    After,
}

/// One onion frame: the frame, which side it's on, and how far away it is (1 = the nearest).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnionFrame {
    pub frame: f64,
    pub side: Side,
    pub dist: f64,
}

/// The frames the onion skin may walk over: the clip the current frame is in. A pose is drawn against its own clip's neighbours,
/// not a limb from the next animation. Nothing limits it (None) when the choice is to cross clips, when the frame is in no clip,
/// or when the file has none.
pub fn onion_span(doc: &Value, frame: f64, across: bool) -> Option<Span> {
    if across {
        return None;
    }
    clip_at_frame(doc, frame, None).map(clip_span)
}

/// Frames where a layer that takes part in the onion skin starts a new drawing (its keys), sorted.
pub fn onion_keys(doc: &Value, span: Option<Span>) -> Vec<f64> {
    let length = num(doc, "length");
    let mut keys: Vec<f64> = Vec::new();
    for layer in list(doc, "layers") {
        let kind = text(layer, "kind").unwrap_or("vector");
        if layer.get("visible") == Some(&Value::Bool(false)) || layer.get("onion") == Some(&Value::Bool(false)) || kind == "camera" || kind == "tilemap" {
            continue;
        }
        for c in list(layer, "cels") {
            let start = num(c, "start");
            if start < length && span.is_none_or(|s| start >= s.start && start <= s.end) && !keys.contains(&start) {
                keys.push(start);
            }
        }
    }
    keys.sort_by(|a, b| a.total_cmp(b));
    keys
}

/// The frames to ghost, furthest first so the nearest ends up on top. Normally the next few frames each way. With `keys_only`,
/// held frames are skipped: each step is the next key (where a drawing starts), so a drawing held on twos or threes shows once
/// instead of repeating. Both stay inside the clip the frame is in unless `across_clips` is set.
pub fn onion_frames(doc: &Value, frame: f64, onion: &OnionLook) -> Vec<OnionFrame> {
    let length = num(doc, "length");
    let mut out: Vec<OnionFrame> = Vec::new();
    let span = onion_span(doc, frame, onion.across_clips);
    let lo = span.map_or(0.0, |s| s.start);
    let hi = span.map_or(length - 1.0, |s| s.end.min(length - 1.0));
    if onion.keys_only {
        let keys = onion_keys(doc, span);
        // The key the current frame belongs to: ghosts start from the one before it.
        let mut cur = -1.0;
        for &k in &keys {
            if k <= frame {
                cur = k;
            }
        }
        let before: Vec<f64> = keys.iter().copied().filter(|k| *k < cur).rev().collect();
        let after: Vec<f64> = keys.iter().copied().filter(|k| *k > frame).collect();
        let mut i = 0.0;
        while i < onion.before.min(before.len() as f64) {
            out.push(OnionFrame { frame: before[i as usize], side: Side::Before, dist: i + 1.0 });
            i += 1.0;
        }
        i = 0.0;
        while i < onion.after.min(after.len() as f64) {
            out.push(OnionFrame { frame: after[i as usize], side: Side::After, dist: i + 1.0 });
            i += 1.0;
        }
    } else {
        let mut k = 1.0;
        while k <= onion.before {
            if frame - k >= lo {
                out.push(OnionFrame { frame: frame - k, side: Side::Before, dist: k });
            }
            k += 1.0;
        }
        k = 1.0;
        while k <= onion.after {
            if frame + k <= hi {
                out.push(OnionFrame { frame: frame + k, side: Side::After, dist: k });
            }
            k += 1.0;
        }
    }
    out.sort_by(|a, b| b.dist.total_cmp(&a.dist));
    out
}

/// The ruler's shading for the ghosts: one run of frames each side (every ghost, in keys only), as the canvas shows them, so the
/// ruler never shades a frame that gives no ghost.
pub fn onion_shading(doc: &Value, frame: f64, onion: &OnionLook) -> Vec<(Side, f64, f64)> {
    let frames = onion_frames(doc, frame, onion);
    if onion.keys_only {
        return frames.iter().map(|o| (o.side, o.frame, o.frame)).collect();
    }
    let mut out = Vec::new();
    for side in [Side::Before, Side::After] {
        let of: Vec<f64> = frames.iter().filter(|o| o.side == side).map(|o| o.frame).collect();
        if !of.is_empty() {
            out.push((side, of.iter().copied().fold(f64::INFINITY, f64::min), of.iter().copied().fold(f64::NEG_INFINITY, f64::max)));
        }
    }
    out
}

/// Whether a clip's edge is hiding ghosts right now: there would be more of them if the onion skin crossed clips.
pub fn onion_trimmed(doc: &Value, frame: f64, onion: &OnionLook) -> bool {
    if onion.across_clips {
        return false;
    }
    onion_frames(doc, frame, &OnionLook { across_clips: true, ..*onion }).len() > onion_frames(doc, frame, onion).len()
}

// ---------------------------------------------------------------- what to draw for a ghost

/// One layer's drawing to show faintly: the layer, and the frame its drawing is sampled at.
#[derive(Clone, Debug, PartialEq)]
pub struct GhostItem {
    pub layer_id: String,
    pub frame: f64,
    pub pixel_size: f64,
    /// The drawing's own id, for telling items apart in tests and caches.
    pub drawing_id: String,
}

/// The same drawing object, as `===` says in the TypeScript: both borrowed from the document, and the very same one.
fn same_drawing(a: &Option<Cow<'_, Value>>, b: &Option<Cow<'_, Value>>) -> bool {
    matches!((a, b), (Some(Cow::Borrowed(x)), Some(Cow::Borrowed(y))) if std::ptr::eq(*x, *y))
}

/// The layers the onion skin ghosts at `frame`, for the ghost of `ghost_frame`: each visible layer that takes part, whose drawing
/// there is not the one already showing on `frame` (a held background isn't a ghost of anything). Tilemaps stay out.
pub fn onion_layers(doc: &Value, frame: f64, ghost_frame: f64) -> Vec<GhostItem> {
    let kinds = fl_particles::kind::kinds();
    let mut out = Vec::new();
    for layer in list(doc, "layers") {
        if layer.get("visible") == Some(&Value::Bool(false)) || layer.get("onion") == Some(&Value::Bool(false)) {
            continue;
        }
        let d = pose_at(&kinds, doc, layer, ghost_frame, 0);
        let Some(dd) = &d else { continue };
        if same_drawing(&d, &pose_at(&kinds, doc, layer, frame, 0)) {
            continue;
        }
        if text(dd, "kind") == Some("tilemap") {
            continue;
        }
        let ps = if text(layer, "kind") == Some("pixel") { num(layer, "pixelSize") } else { 1.0 };
        out.push(GhostItem { layer_id: text(layer, "id").unwrap_or("").to_string(), frame: ghost_frame, pixel_size: ps, drawing_id: text(dd, "id").unwrap_or("").to_string() });
    }
    out
}

fn ghostable(layer: &Value) -> bool {
    let kind = text(layer, "kind").unwrap_or("vector");
    (kind == "vector" || kind == "pixel") && !(kind == "vector" && layer.get("rig").is_some_and(|r| !r.is_null()))
}

/// How strongly the empty frame ghost shows.
pub const GHOST_ALPHA: f64 = 0.22;

/// What the empty frame ghost shows on `frame`: for each visible drawing layer with nothing on this frame (or a new drawing just
/// started over the last one, `traced`), the last drawing before it.
pub fn ghost_items(doc: &Value, frame: f64, traced: &HashSet<String>) -> Vec<GhostItem> {
    let kinds = fl_particles::kind::kinds();
    let mut out = Vec::new();
    for layer in list(doc, "layers") {
        if layer.get("visible") == Some(&Value::Bool(false)) || layer.get("onion") == Some(&Value::Bool(false)) || !ghostable(layer) {
            continue;
        }
        let cels = list(layer, "cels");
        let cel = fl_doc::doc::cel_at(layer, frame).map(|i| &cels[i]);
        let last_before = || cels.iter().filter(|c| num(c, "start") + num(c, "length") <= frame).next_back();
        let id = text(layer, "id").unwrap_or("");
        let prev = match cel {
            None => last_before(),
            Some(c) if traced.contains(id) => {
                // Started here: the one before. Still being started (a stroke going in over a hold): the held one.
                if num(c, "start") < frame { Some(c) } else { last_before() }
            }
            Some(_) => None,
        };
        let Some(prev) = prev else { continue };
        let at = num(prev, "start") + num(prev, "length") - 1.0;
        let d = pose_at(&kinds, doc, layer, at, 0);
        let Some(d) = d else { continue };
        let kind = text(&d, "kind");
        if kind == Some("tilemap") || kind == Some("camera") {
            continue;
        }
        let ps = if text(layer, "kind") == Some("pixel") { num(layer, "pixelSize") } else { 1.0 };
        out.push(GhostItem { layer_id: id.to_string(), frame: at, pixel_size: ps, drawing_id: text(&d, "id").unwrap_or("").to_string() });
    }
    out
}

pub use fl_doc::store::LightTable;

/// How strongly the light table shows unless it says otherwise.
pub const LIGHT_TABLE_OPACITY: f64 = 0.3;

/// What the light table shows on `frame`: the pinned drawings, minus any that are the drawing already showing there.
pub fn light_table_items(doc: &Value, lt: Option<&LightTable>, frame: f64) -> Vec<GhostItem> {
    let Some(lt) = lt else { return Vec::new() };
    if lt.frame < 0.0 || lt.frame >= num(doc, "length") {
        return Vec::new();
    }
    let kinds = fl_particles::kind::kinds();
    let mut out = Vec::new();
    for layer in list(doc, "layers") {
        let id = text(layer, "id").unwrap_or("");
        let skip = match &lt.layer_id {
            Some(want) => id != want,
            None => layer.get("visible") == Some(&Value::Bool(false)),
        };
        if skip || !ghostable(layer) {
            continue;
        }
        let d = pose_at(&kinds, doc, layer, lt.frame, 0);
        let Some(dd) = &d else { continue };
        let kind = text(dd, "kind");
        if kind == Some("tilemap") || kind == Some("camera") {
            continue;
        }
        // On the pinned frame itself (or while the same drawing is held) it would just double up.
        if same_drawing(&d, &pose_at(&kinds, doc, layer, frame, 0)) {
            continue;
        }
        let ps = if text(layer, "kind") == Some("pixel") { num(layer, "pixelSize") } else { 1.0 };
        out.push(GhostItem { layer_id: id.to_string(), frame: lt.frame, pixel_size: ps, drawing_id: text(dd, "id").unwrap_or("").to_string() });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::canvas::testutil::*;

    fn look(o: &Value) -> OnionLook {
        let b = |k: &str| o[k].as_bool().unwrap_or(false);
        OnionLook { before: n(&o["before"]), after: n(&o["after"]), keys_only: b("keysOnly"), across_clips: b("acrossClips") }
    }

    #[test]
    fn matches_the_onion_goldens() {
        let cases = golden("onion");
        let mut probes = 0;
        for (i, c) in cases.iter().enumerate() {
            let doc = &c["doc"];
            for (k, p) in c["probes"].as_array().unwrap().iter().enumerate() {
                let at = format!("doc {i} probe {k}");
                let frame = n(&p["frame"]);
                let o = look(&p["onion"]);
                let span = onion_span(doc, frame, o.across_clips);
                match (&p["span"], span) {
                    (Value::Null, None) => {}
                    (v, Some(s)) => assert_eq!((s.start, s.end), (n(&v["start"]), n(&v["end"])), "{at} span"),
                    (v, s) => panic!("{at} span: want {v}, got {s:?}"),
                }
                let keys: Vec<f64> = p["keys"].as_array().unwrap().iter().map(n).collect();
                assert_eq!(onion_keys(doc, span), keys, "{at} keys");
                let frames: Vec<(f64, &str, f64)> = onion_frames(doc, frame, &o).iter().map(|f| (f.frame, if f.side == Side::Before { "before" } else { "after" }, f.dist)).collect();
                let want: Vec<(f64, &str, f64)> = p["frames"].as_array().unwrap().iter().map(|f| (n(&f["frame"]), f["side"].as_str().unwrap(), n(&f["dist"]))).collect();
                assert_eq!(frames, want, "{at} frames");
                let shading: Vec<(&str, f64, f64)> = onion_shading(doc, frame, &o).iter().map(|s| (if s.0 == Side::Before { "before" } else { "after" }, s.1, s.2)).collect();
                let want: Vec<(&str, f64, f64)> = p["shading"].as_array().unwrap().iter().map(|s| (s["side"].as_str().unwrap(), n(&s["from"]), n(&s["to"]))).collect();
                assert_eq!(shading, want, "{at} shading");
                assert_eq!(onion_trimmed(doc, frame, &o), p["trimmed"].as_bool().unwrap(), "{at} trimmed");
                assert_eq!(clip_at_frame(doc, frame, None).and_then(|c| text(c, "id")), p["clipAt"].as_str(), "{at} clip");
                probes += 1;
            }
        }
        assert!(probes >= 800, "{probes}");
    }

    #[test]
    fn matches_the_ghost_goldens() {
        let mut probes = 0;
        for (i, c) in golden("ghost").iter().enumerate() {
            let doc = &c["doc"];
            for (k, p) in c["probes"].as_array().unwrap().iter().enumerate() {
                let at = format!("doc {i} probe {k}");
                let frame = n(&p["frame"]);
                let traced: HashSet<String> = p["traced"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
                let flat = |items: Vec<GhostItem>| items.into_iter().map(|g| (g.layer_id, g.drawing_id, g.pixel_size)).collect::<Vec<_>>();
                let want = |v: &Value| v.as_array().unwrap().iter().map(|g| (g["layerId"].as_str().unwrap().to_string(), g["drawingId"].as_str().unwrap().to_string(), n(&g["pixelSize"]))).collect::<Vec<_>>();
                assert_eq!(flat(ghost_items(doc, frame, &traced)), want(&p["ghost"]), "{at} ghost");
                let lt = (!p["lightTable"].is_null()).then(|| LightTable { frame: n(&p["lightTable"]["frame"]), layer_id: p["lightTable"]["layerId"].as_str().map(str::to_string), opacity: 0.3 });
                assert_eq!(flat(light_table_items(doc, lt.as_ref(), frame)), want(&p["lightItems"]), "{at} light table");
                let gf = n(&p["ghostFrame"]);
                assert_eq!(flat(onion_layers(doc, frame, gf)), want(&p["onionLayers"]), "{at} onion layers");
                probes += 1;
            }
        }
        assert!(probes >= 300, "{probes}");
    }
}
