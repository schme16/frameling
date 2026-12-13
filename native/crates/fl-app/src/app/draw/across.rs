//! A pixel stroke that runs off the artboard it began on carries on onto each board it crosses, each part landing on that board's own
//! pixel layer. The board the press opened keeps its own stroke as always (`pixel/`, `dab/`); this adds one more stroke for every other
//! board the pointer's path touches, fed the same pointer moves shifted into that board's own space, so the grid of each board cuts the
//! line where its page ends. When the pen lifts, every part is written in one go and the lot is one undo step.
//!
//! The pure bits (which boards a stretch of path touches, which board layer is the target) are plain functions with tests. The state
//! the pen carries from press to lift is `Across`.

use super::dab;
use super::dab::session::Placed;
use super::pixel::stroke::PixelStroke;
use super::{Cx, Draw, Tool};
use fl_doc::path;
use fl_doc::store::UpdateOpts;
use std::sync::Arc;
use fl_doc::boards::{boxes, content_of};
use fl_doc::doc::cel_at;
use fl_doc::jv::{self, f_or, list, s};
use fl_pen::stream::ToolPointer;
use serde_json::Value;
use std::collections::HashSet;

/// One board's box, in the space of the board the stroke began on (its top left is the corner of the page you are looking at).
#[derive(Clone, Debug, PartialEq)]
pub struct Rect {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

type Pt = (f64, f64);

/// The bit of the segment `a` to `b` that is inside the box grown by `margin` on every side, as the two points where it enters and
/// leaves (a single point when the segment is one point). None when it never gets there.
pub fn clip_segment(a: Pt, b: Pt, r: &Rect, margin: f64) -> Option<(Pt, Pt)> {
    let (x0, y0, x1, y1) = (r.x - margin, r.y - margin, r.x + r.w + margin, r.y + r.h + margin);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [(-dx, a.0 - x0), (dx, x1 - a.0), (-dy, a.1 - y0), (dy, y1 - a.1)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > t1 {
                    return None;
                }
                t0 = t0.max(t);
            } else {
                if t < t0 {
                    return None;
                }
                t1 = t1.min(t);
            }
        }
    }
    Some(((a.0 + dx * t0, a.1 + dy * t0), (a.0 + dx * t1, a.1 + dy * t1)))
}

/// Does the segment touch the box (grown by `margin`)?
pub fn segment_touches(a: Pt, b: Pt, r: &Rect, margin: f64) -> bool {
    clip_segment(a, b, r, margin).is_some()
}

/// The boards (their places in `rects`) a segment touches. A fast move that jumps over a whole board in one step still touches it.
pub fn boards_touched(a: Pt, b: Pt, rects: &[Rect], margin: f64) -> Vec<usize> {
    (0..rects.len()).filter(|&i| segment_touches(a, b, &rects[i], margin)).collect()
}

/// For every board, which segments of the path touch it (a path of one point counts as one segment of no length). What the part-making
/// does a step at a time, whole, to hold it to the same answer.
#[cfg(test)]
pub fn crossings(path: &[Pt], rects: &[Rect], margin: f64) -> Vec<Vec<usize>> {
    let mut out = vec![Vec::new(); rects.len()];
    if path.len() == 1 {
        for i in boards_touched(path[0], path[0], rects, margin) {
            out[i].push(0);
        }
    }
    for (k, w) in path.windows(2).enumerate() {
        for i in boards_touched(w[0], w[1], rects, margin) {
            out[i].push(k);
        }
    }
    out
}

/// A key a stroke has to make on a board that has nothing at the frame yet: the cel to put on the layer (the drawing it names is made
/// with it).
#[derive(Clone, Debug)]
pub struct NewKey {
    pub board: String,
    pub layer: String,
    pub shared: bool,
    pub cel: Value,
}

/// Where a part of the stroke lands on another board: the layer and the drawing it has at this frame, and how big its page is.
#[derive(Clone, Debug)]
pub struct Target {
    pub layer: Value,
    pub drawing_id: String,
    /// The grid of the layer on that board, in art pixels.
    pub grid: (usize, usize),
    /// Set when the layer has no drawing at this frame: the key the stroke makes there.
    pub fresh: Option<NewKey>,
}

/// The layer of `board` a stroke from `like` (the layer drawn on where the press was) lands on, and the drawing it has at `frame`: a pixel
/// layer that can be drawn on, the same one by id, else by name, else the first. Where the layer has nothing at that frame (a board just
/// made), the stroke makes a key there that holds to the next one or the end of the board. None when the board has nothing to draw on.
pub fn target_on(doc: &Value, board: &str, like: &Value, frame: f64) -> Option<Target> {
    let c = content_of(doc, board)?;
    let (w, h) = (f_or(&c, "width", 1.0), f_or(&c, "height", 1.0));
    let layers: Vec<&Value> = list(&c, "layers").iter().filter(|l| s(l, "kind") == Some("pixel") && !jv::has(l, "locked") && jv::has(l, "visible") && !jv::has(l, "rig")).collect();
    let (id, name) = (s(like, "id"), s(like, "name"));
    let layer = layers.iter().find(|l| id.is_some() && s(l, "id") == id).or_else(|| layers.iter().find(|l| name.is_some() && s(l, "name") == name)).or_else(|| layers.first())?;
    let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
    let grid = ((w / ps).ceil().max(1.0) as usize, (h / ps).ceil().max(1.0) as usize);
    let (drawing_id, fresh) = match cel_at(layer, frame) {
        Some(i) => {
            let id = s(&list(layer, "cels")[i], "drawingId")?.to_string();
            if s(fl_format::packed::drawing_plain(doc, &id)?, "kind") != Some("pixel") {
                return None;
            }
            (id, None)
        }
        None => {
            let length = f_or(&c, "length", 1.0);
            if frame >= length {
                return None;
            }
            let until = list(layer, "cels").iter().map(|k| f_or(k, "start", 0.0)).filter(|st| *st > frame).fold(length, f64::min);
            let id = fl_doc::doc::uid("p");
            let cel = serde_json::json!({"id": fl_doc::doc::uid("c"), "start": frame, "length": (until - frame).max(1.0), "drawingId": id});
            (id, Some(NewKey { board: board.to_string(), layer: s(layer, "id")?.to_string(), shared: jv::has(doc, "sharedLayers"), cel }))
        }
    };
    Some(Target { layer: (*layer).clone(), drawing_id, grid, fresh })
}

/// The boxes of every board but the open one, in the open board's own space, and where the open board sits on the pasteboard.
pub fn others(doc: &Value) -> Vec<Rect> {
    let open = fl_doc::boards::active_id(doc);
    let all = boxes(doc);
    let Some(me) = all.iter().find(|b| b.id == open) else { return Vec::new() };
    all.iter().filter(|b| b.id != open).map(|b| Rect { id: b.id.clone(), x: b.x - me.x, y: b.y - me.y, w: b.w, h: b.h }).collect()
}

/// What a part is painted with.
pub enum Body {
    Ink(Box<PixelStroke>),
    Dab(Box<dab::Gesture>),
}

/// The stroke on one other board.
pub struct Part {
    pub target: Target,
    /// How far this board's corner is from the corner of the board the press opened.
    pub offset: (f64, f64),
    pub body: Body,
}

/// Which tool the stroke is of, so a new part is made the same way.
#[derive(Clone, Copy, Default)]
pub enum Kind {
    #[default]
    None,
    Ink(Tool),
    Dab,
}

/// What a press carries about the boards its path may reach.
#[derive(Default)]
pub struct Across {
    pub on: bool,
    pub kind: Kind,
    pub rects: Vec<Rect>,
    /// The layer the press drew on, to find the same one on the other boards.
    pub like: Value,
    pub trail: Vec<ToolPointer>,
    pub margin: f64,
    pub parts: Vec<Part>,
    /// The boards that have been looked at already (a part made, or nothing there to draw on).
    pub tried: HashSet<usize>,
}

impl Across {
    /// The press is over: the parts so far, and the state back to nothing.
    pub fn finish(&mut self) -> Vec<Part> {
        let parts = std::mem::take(&mut self.parts);
        *self = Across::default();
        parts
    }

    /// The pointer as one board sees it.
    pub fn shifted(e: &ToolPointer, offset: (f64, f64)) -> ToolPointer {
        ToolPointer { x: e.x - offset.0, y: e.y - offset.1, ..*e }
    }
}

/// What each part painted, as the block to write into the drawing it landed on, and the blob it grew from.
pub struct Written {
    pub drawing: String,
    pub placed: Placed,
    pub from: Option<String>,
    pub fresh: Option<NewKey>,
}

/// The parts of a stroke that changed something, finished.
pub fn written(parts: Vec<Part>) -> Vec<Written> {
    parts
        .into_iter()
        .filter_map(|p| {
            let done = match p.body {
                Body::Ink(stroke) => {
                    let (edit, _) = stroke.into_parts();
                    edit.changed().then(|| (edit.finish(), edit.from.clone()))
                }
                Body::Dab(g) => g.finish_part(),
            };
            done.map(|(placed, from)| Written { drawing: p.target.drawing_id, placed, from, fresh: p.target.fresh })
        })
        .collect()
}

impl Draw {
    /// A pixel stroke began on the open board: when there are other boards, its path is watched for the ones it reaches. `size` is the
    /// brush in art pixels, which is how far past a board's edge a dab can still land on it.
    pub(super) fn across_begin(&mut self, kind: Kind, size: f64, layer: &Value, e: &ToolPointer, cx: &mut Cx) {
        self.across = Across::default();
        let doc = cx.store.doc();
        if cx.store.nested_tag().is_some() || !list(doc, "editing").is_empty() || !fl_doc::boards::has_artboards(doc) {
            return;
        }
        let rects = others(doc);
        if rects.is_empty() {
            return;
        }
        let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
        self.across = Across { on: true, kind, rects, like: layer.clone(), margin: ps * (size.max(1.0) + 2.0), ..Default::default() };
        self.across_follow(e, cx);
    }

    /// The pointer moved (or lifted) with a pixel stroke in hand: every part so far takes it, and a board the path has just touched gets a
    /// part of its own, brought up to date from the start of the press.
    pub(super) fn across_follow(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if !self.across.on {
            return;
        }
        let kind = self.across.kind;
        let prev = self.across.trail.last().map(|p| (p.x, p.y)).unwrap_or((e.x, e.y));
        for p in &mut self.across.parts {
            let shifted = Across::shifted(e, p.offset);
            match &mut p.body {
                Body::Ink(stroke) => {
                    if let Kind::Ink(t) = kind {
                        super::pixel::ink_feed(t, stroke, &shifted, cx);
                    }
                }
                Body::Dab(g) => g.add(&shifted, cx),
            }
        }
        self.across.trail.push(*e);
        for i in boards_touched(prev, (e.x, e.y), &self.across.rects, self.across.margin) {
            if !self.across.tried.insert(i) {
                continue;
            }
            let rect = self.across.rects[i].clone();
            let Some(target) = target_on(cx.store.doc(), &rect.id, &self.across.like, cx.store.ui().frame) else { continue };
            let offset = (rect.x, rect.y);
            let trail = self.across.trail.clone();
            let body = match kind {
                Kind::Ink(t) => self.ink_part(t, &target, &trail, offset, cx),
                Kind::Dab => self.dab_part(&target, &trail, offset, cx),
                Kind::None => None,
            };
            if let Some(body) = body {
                self.across.parts.push(Part { target, offset, body });
            }
        }
        self.live_changed = true;
    }

    /// Writes what the parts painted into the drawings they landed on, in one change.
    pub(super) fn across_write(&mut self, cx: &mut Cx, label: &str, items: Vec<Written>) {
        let mut writes = Vec::new();
        let mut keys = Vec::new();
        for Written { drawing, placed, from, fresh } in items {
            let key = format!("stroke:{}", fl_doc::doc::uid("s"));
            let (x, y, w, h) = (placed.x, placed.y, placed.width, placed.height);
            let bytes = Arc::new(placed.pixels);
            match (placed.changed, from.as_deref()) {
                (Some(rects), Some(from)) => cx.store.blobs.insert_derived(key.clone(), bytes, from, w as u32, h as u32, rects),
                _ => {
                    cx.store.blobs.insert(key.clone(), bytes);
                }
            }
            if let Some(k) = fresh {
                keys.push((drawing.clone(), k));
            }
            writes.push((drawing, key, x, y, w, h));
        }
        cx.store.update(
            label,
            |d| {
                // A board with nothing at this frame gets its key first: the drawing, then the cel that shows it.
                for (drawing, k) in &keys {
                    if let Some(Value::Object(ds)) = d.at(&path!["drawings"]) {
                        ds.insert(drawing.clone(), serde_json::json!({"id": drawing, "kind": "pixel", "width": 0, "height": 0}));
                    }
                    let Some(ai) = d.doc()["artboards"].as_array().and_then(|a| a.iter().position(|b| s(b, "id") == Some(k.board.as_str()))) else { continue };
                    let Some(Value::Object(content)) = d.at(&path!["artboards", ai, "content"]) else { continue };
                    let cels = if k.shared {
                        let all = content.entry("cels").or_insert_with(|| serde_json::json!({}));
                        if !all.is_object() {
                            *all = serde_json::json!({});
                        }
                        all.as_object_mut().expect("just made").entry(k.layer.clone()).or_insert_with(|| serde_json::json!([]))
                    } else {
                        let Some(layer) = content.get_mut("layers").and_then(Value::as_array_mut).and_then(|ls| ls.iter_mut().find(|l| s(l, "id") == Some(k.layer.as_str()))) else { continue };
                        layer.as_object_mut().expect("a layer").entry("cels").or_insert_with(|| serde_json::json!([]))
                    };
                    if let Value::Array(a) = cels {
                        a.push(k.cel.clone());
                        a.sort_by(|p, q| f_or(p, "start", 0.0).partial_cmp(&f_or(q, "start", 0.0)).unwrap_or(std::cmp::Ordering::Equal));
                    }
                }
                for (drawing, key, x, y, w, h) in &writes {
                    if let Some(Value::Object(o)) = d.at(&path!["drawings", drawing]) {
                        o.insert("width".into(), serde_json::json!(w));
                        o.insert("height".into(), serde_json::json!(h));
                        o.insert("pixels".into(), serde_json::json!({"$blob": key}));
                        for (k, v) in [("x", x), ("y", y)] {
                            if *v != 0 {
                                o.insert(k.into(), serde_json::json!(v));
                            } else {
                                o.shift_remove(k);
                            }
                        }
                    }
                }
            },
            UpdateOpts::default(),
        );
        self.live_changed = true;
    }

    /// The parts that are painting now, with how far each board is from the open one, for the canvas to show them as they grow.
    pub fn across_live(&self) -> Vec<(dab::DabLive, (f64, f64))> {
        self.across
            .parts
            .iter()
            .map(|p| match &p.body {
                Body::Ink(stroke) => (stroke.edit.session.clone(), p.offset),
                Body::Dab(g) => (g.session.clone(), p.offset),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn r(id: &str, x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { id: id.into(), x, y, w, h }
    }

    /// Three boards side by side with a gap, as a sprite sheet lays them: the open one at 0, then 1 and 2 to the right.
    fn row() -> Vec<Rect> {
        vec![r("b", 600.0, 0.0, 512.0, 512.0), r("c", 1200.0, 0.0, 512.0, 512.0)]
    }

    #[test]
    fn a_segment_inside_a_board_touches_it() {
        assert!(segment_touches((650.0, 10.0), (700.0, 20.0), &row()[0], 0.0));
        assert!(segment_touches((650.0, 10.0), (650.0, 10.0), &row()[0], 0.0), "a point");
    }

    #[test]
    fn a_segment_beside_a_board_does_not() {
        assert!(!segment_touches((10.0, 10.0), (500.0, 40.0), &row()[0], 0.0));
        assert!(!segment_touches((650.0, 600.0), (700.0, 900.0), &row()[0], 0.0), "below it");
    }

    #[test]
    fn a_segment_that_jumps_over_a_board_still_touches_it() {
        // One long step from the open board to the far one, over the middle one (and no sample lands on it).
        let hit = boards_touched((100.0, 100.0), (1400.0, 120.0), &row(), 0.0);
        assert_eq!(hit, vec![0, 1]);
    }

    #[test]
    fn a_steep_segment_reaches_the_board_it_enters_from_above() {
        assert!(segment_touches((800.0, -300.0), (820.0, 30.0), &row()[0], 0.0));
        assert!(!segment_touches((800.0, -300.0), (820.0, -10.0), &row()[0], 0.0));
        // The brush's edge counts: a thick brush just outside still lays pixels on it.
        assert!(segment_touches((800.0, -300.0), (820.0, -10.0), &row()[0], 16.0));
    }

    #[test]
    fn the_clipped_piece_is_where_the_segment_crosses_the_box() {
        let (a, b) = clip_segment((0.0, 100.0), (1000.0, 100.0), &row()[0], 0.0).unwrap();
        assert_eq!((a.0, b.0), (600.0, 1000.0));
        let (a, b) = clip_segment((0.0, 100.0), (2000.0, 100.0), &row()[0], 0.0).unwrap();
        assert_eq!((a.0, b.0), (600.0, 1112.0));
    }

    /// The check done the slow way: walk along the segment in tiny steps and see whether any step is inside the box.
    fn walks_inside(a: Pt, b: Pt, r: &Rect) -> bool {
        (0..=2000).any(|i| {
            let t = i as f64 / 2000.0;
            let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h
        })
    }

    #[test]
    fn every_segment_of_the_held_stroke_is_accounted_for() {
        // Top left, along the top over both other boards, then down the right side of the last one (the reported stroke).
        let rects = row();
        let mut path = Vec::new();
        for i in 0..=40 {
            path.push((20.0 + 1600.0 * i as f64 / 40.0, 20.0));
        }
        for i in 1..=10 {
            path.push((1620.0, 20.0 + 400.0 * i as f64 / 10.0));
        }
        let c = crossings(&path, &rects, 0.0);
        for (k, w) in path.windows(2).enumerate() {
            for (i, rect) in rects.iter().enumerate() {
                assert_eq!(c[i].contains(&k), walks_inside(w[0], w[1], rect), "segment {k} on board {i}");
            }
        }
        assert!(!c[0].is_empty() && !c[1].is_empty(), "both other boards get a part");
        assert!(c[1].contains(&(path.len() - 2)), "the drop down the right side lands on the last board");
        assert!(!c[0].contains(&(path.len() - 2)), "and not on the middle one");
    }

    #[test]
    fn a_wild_path_is_accounted_for_too() {
        // A zig-zag with long steps in every direction, boards of different sizes.
        let rects = vec![r("b", 100.0, -50.0, 80.0, 300.0), r("c", 300.0, 40.0, 500.0, 20.0), r("d", -400.0, 500.0, 90.0, 90.0)];
        let mut path = Vec::new();
        let mut seed = 7u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) % 1400) as f64 - 500.0
        };
        for _ in 0..60 {
            path.push((next(), next()));
        }
        let c = crossings(&path, &rects, 0.0);
        for (k, w) in path.windows(2).enumerate() {
            for (i, rect) in rects.iter().enumerate() {
                // The walk can miss a graze that the exact test finds, never the other way round.
                if walks_inside(w[0], w[1], rect) {
                    assert!(c[i].contains(&k), "segment {k} on board {i} was missed");
                }
            }
        }
    }

    #[test]
    fn a_path_of_one_point_counts() {
        let c = crossings(&[(650.0, 10.0)], &row(), 0.0);
        assert_eq!(c, vec![vec![0], vec![]]);
    }

    fn sheet_doc() -> Value {
        let layer = |id: &str, name: &str, kind: &str, cel: Option<&str>| {
            let cels = cel.map(|d| json!([{"id": "c", "start": 0, "length": 4, "drawingId": d}])).unwrap_or(json!([]));
            json!({"id": id, "name": name, "kind": kind, "visible": true, "locked": false, "opacity": 1, "pixelSize": 8, "cels": cels})
        };
        json!({
            "id": "doc", "width": 64, "height": 64, "length": 4,
            "layers": [layer("la", "Sprite", "pixel", Some("da"))],
            "activeArtboard": "a",
            "artboards": [
                {"id": "a", "name": "A", "x": 0, "y": 0},
                {"id": "b", "name": "B", "x": 100, "y": 0, "content": {"width": 64, "height": 32, "length": 4, "layers": [layer("lx", "Ink", "pixel", Some("db")), layer("lb", "Sprite", "pixel", Some("db"))], "clips": []}},
                {"id": "c", "name": "C", "x": 200, "y": 0, "content": {"width": 64, "height": 64, "length": 4, "layers": [layer("ly", "Sketch", "vector", Some("dc"))], "clips": []}},
            ],
            "drawings": {"da": {"id": "da", "kind": "pixel", "width": 0, "height": 0}, "db": {"id": "db", "kind": "pixel", "width": 0, "height": 0}, "dc": {"id": "dc", "kind": "vector", "shapes": []}},
        })
    }

    #[test]
    fn the_other_boards_are_boxes_in_the_open_boards_space() {
        let o = others(&sheet_doc());
        assert_eq!(o.len(), 2);
        assert_eq!((o[0].id.as_str(), o[0].x, o[0].w, o[0].h), ("b", 100.0, 64.0, 32.0));
        assert_eq!((o[1].id.as_str(), o[1].x), ("c", 200.0));
    }

    #[test]
    fn the_part_lands_on_the_boards_layer_of_the_same_name() {
        let doc = sheet_doc();
        let like = doc["layers"][0].clone();
        let t = target_on(&doc, "b", &like, 0.0).unwrap();
        assert_eq!(jv::s(&t.layer, "id"), Some("lb"), "the Sprite layer, not the first one");
        assert_eq!(t.drawing_id, "db");
        assert_eq!(t.grid, (8, 4), "its own page size over its squares");
    }

    #[test]
    fn a_board_with_nothing_to_draw_on_gets_no_part() {
        let doc = sheet_doc();
        let like = doc["layers"][0].clone();
        assert!(target_on(&doc, "c", &like, 0.0).is_none(), "a vector layer only");
        assert!(target_on(&doc, "b", &like, 9.0).is_none(), "past the end of the board");
        assert!(target_on(&doc, "nope", &like, 0.0).is_none());
    }

    #[test]
    fn a_board_with_nothing_at_the_frame_gets_a_key_that_holds_to_the_next_one() {
        let mut doc = sheet_doc();
        let like = doc["layers"][0].clone();
        doc["artboards"][1]["content"]["layers"][1]["cels"] = json!([{"id": "k", "start": 3, "length": 1, "drawingId": "db"}]);
        let t = target_on(&doc, "b", &like, 1.0).unwrap();
        let k = t.fresh.expect("a new key");
        assert_eq!((k.cel["start"].as_f64(), k.cel["length"].as_f64()), (Some(1.0), Some(2.0)), "up to the key at 3");
        assert_eq!(k.cel["drawingId"], json!(t.drawing_id));
        doc["artboards"][1]["content"]["layers"][1]["cels"] = json!([]);
        let k = target_on(&doc, "b", &like, 1.0).unwrap().fresh.unwrap();
        assert_eq!(k.cel["length"].as_f64(), Some(3.0), "to the end of the board");
    }

    #[test]
    fn a_locked_or_hidden_layer_is_not_drawn_on() {
        let mut doc = sheet_doc();
        let like = doc["layers"][0].clone();
        doc["artboards"][1]["content"]["layers"][1]["locked"] = json!(true);
        let t = target_on(&doc, "b", &like, 0.0).unwrap();
        assert_eq!(jv::s(&t.layer, "id"), Some("lx"), "the next one that can be drawn on");
        doc["artboards"][1]["content"]["layers"][0]["visible"] = json!(false);
        assert!(target_on(&doc, "b", &like, 0.0).is_none());
    }
}
