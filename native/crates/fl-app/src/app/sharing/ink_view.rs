//! The sharer's stroke in progress, as the reviewer's window shows it (`src/popout/replica.ts`, `painter.ts`). What arrives is read
//! here and kept: the shapes of a line or a move to draw over the picture, how the drawing under it is to look meanwhile (a rub-out or
//! a move lifts shapes out of it), and the tiles of a pixel stroke. The window draws them; when the stroke lands (a patch, or its end)
//! everything is put back as it was and the picture is the drawing's own again.

use crate::app::draw::dab::session::TILE;
use egui::TextureHandle;
use fl_share::ink::{Rect, unpack_rects};
use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long a stroke that has ended is kept on show for the patch that lands it. A stroke that was taken back never gets one. A pixel
/// stroke lands as a whole drawing, which takes longer to pack and send.
const LINGER: Duration = Duration::from_millis(700);
const LINGER_PIXELS: Duration = Duration::from_millis(3000);

/// What was changed in the drawing under the stroke, to be put back: the shapes, or the size a pixel drawing was shrunk to nothing from.
enum Saved {
    Shapes { drawing: String, shapes: Value },
    Size { drawing: String, width: Value, height: Value },
}

/// One tile of a pixel stroke: its own picture (premultiplied), and the rows the screen's copy is behind by.
pub struct Tile {
    pub px: Vec<u8>,
    pub tex: Option<TextureHandle>,
    pub dirty: Option<[usize; 4]>,
}

pub struct Pix {
    pub g: u64,
    pub ps: f64,
    pub w: usize,
    pub h: usize,
    across: usize,
    pub tiles: HashMap<usize, Tile>,
}

#[derive(Default)]
pub struct InkView {
    g: u64,
    /// The frame the sharer is drawing on.
    pub frame: f64,
    saved: Vec<Saved>,
    /// Shapes to draw over the picture, and the ones a plain move carries (slid by `shift`).
    shapes: Option<Vec<Value>>,
    over: Option<Vec<Value>>,
    pub shift: (f64, f64),
    pub pix: Option<Pix>,
    /// Moves with anything that changes what is drawn over the picture.
    pub version: u64,
    /// Whether the drawing under was changed since last asked (`take_doc_changed`): the picture is made again.
    doc_changed: bool,
    ended: Option<Instant>,
}

impl InkView {
    pub fn is_empty(&self) -> bool {
        self.shapes.is_none() && self.over.is_none() && self.pix.is_none() && self.saved.is_empty()
    }

    /// The shapes to draw over the picture, if any (a plain move's are the ones it was picked with).
    pub fn overlay(&self) -> Option<&[Value]> {
        self.shapes.as_deref().or(self.over.as_deref())
    }

    pub fn take_doc_changed(&mut self) -> bool {
        std::mem::take(&mut self.doc_changed)
    }

    /// A message about the stroke (`t: "ink"`).
    pub fn on_ink(&mut self, doc: &mut Value, m: &Value) {
        let g = m.get("g").and_then(Value::as_u64).unwrap_or(0);
        if m.get("end") == Some(&Value::Bool(true)) {
            // The patch that lands the stroke comes right behind; it is what puts the picture back.
            if g == self.g && !self.is_empty() {
                self.ended = Some(Instant::now());
            }
            return;
        }
        if g != self.g {
            // A different stroke: what was on show is over.
            self.clear(doc);
            self.g = g;
        }
        self.ended = None;
        if let Some(f) = m.get("f").and_then(Value::as_f64) {
            self.frame = f;
        }
        if let Some(swap) = m.get("swap") {
            self.swap(doc, swap);
        }
        if let Some(o) = m.get("over").and_then(Value::as_array) {
            self.over = Some(o.clone());
        }
        if let Some(s) = m.get("shapes").and_then(Value::as_array) {
            self.shapes = Some(s.clone());
        }
        if let Some(s) = m.get("shift").and_then(Value::as_array) {
            self.shift = (s.first().and_then(Value::as_f64).unwrap_or(0.0), s.get(1).and_then(Value::as_f64).unwrap_or(0.0));
        }
        self.version += 1;
    }

    /// What the drawing under the stroke looks like meanwhile: the drawing's shapes as they are with the stroke's part lifted out.
    fn swap(&mut self, doc: &mut Value, swap: &Value) {
        let Some(id) = swap.get("d").and_then(Value::as_str) else { return };
        let Some(d) = doc.get_mut("drawings").and_then(|d| d.get_mut(id)) else { return };
        let shapes = if let Some(s) = swap.get("shapes").and_then(Value::as_array) {
            Value::Array(s.clone())
        } else if let Some(hide) = swap.get("hide").and_then(Value::as_array) {
            // Whatever the drawing had at first (the shapes put back when the stroke ends), without these.
            let from = match self.saved.iter().find_map(|s| match s {
                Saved::Shapes { drawing, shapes } if drawing == id => Some(shapes.clone()),
                _ => None,
            }) {
                Some(s) => s,
                None => d.get("shapes").cloned().unwrap_or(Value::Array(Vec::new())),
            };
            let hide: Vec<&str> = hide.iter().filter_map(Value::as_str).collect();
            Value::Array(from.as_array().into_iter().flatten().filter(|s| !s.get("id").and_then(Value::as_str).is_some_and(|i| hide.contains(&i))).cloned().collect())
        } else {
            return;
        };
        if !self.saved.iter().any(|s| matches!(s, Saved::Shapes { drawing, .. } if drawing == id)) {
            self.saved.push(Saved::Shapes { drawing: id.to_string(), shapes: d.get("shapes").cloned().unwrap_or(Value::Array(Vec::new())) });
        }
        d["shapes"] = shapes;
        self.doc_changed = true;
    }

    /// Blocks of a pixel stroke. The drawing it replaces (the pencil and the eraser show the whole drawing in their tiles) is left off the
    /// page, and its own pixels are what the tiles start from.
    pub fn on_pixels(&mut self, doc: &mut Value, blobs: &fl_format::blobs::Blobs, bytes: &[u8]) {
        let Some((head, rects)) = unpack_rects(bytes) else { return };
        if head.g != self.g || self.pix.as_ref().is_none_or(|p| p.g != head.g) {
            if head.g != self.g {
                self.clear(doc);
                self.g = head.g;
            }
            let (w, h) = (head.w as usize, head.h as usize);
            let mut pix = Pix { g: head.g, ps: head.ps, w, h, across: w.div_ceil(TILE), tiles: HashMap::new() };
            if let Some(id) = &head.hide {
                base_tiles(&mut pix, doc, blobs, id);
                if let Some(d) = doc.get_mut("drawings").and_then(|d| d.get_mut(id.as_str())) {
                    self.saved.push(Saved::Size { drawing: id.clone(), width: d.get("width").cloned().unwrap_or(Value::Null), height: d.get("height").cloned().unwrap_or(Value::Null) });
                    d["width"] = 0.into();
                    d["height"] = 0.into();
                    self.doc_changed = true;
                }
            }
            self.pix = Some(pix);
        }
        self.ended = None;
        self.frame = head.f;
        let pix = self.pix.as_mut().unwrap();
        for r in rects {
            put_rect(pix, &r);
        }
        self.version += 1;
    }

    /// Everything is put back: the drawing as it was, and nothing over it.
    pub fn clear(&mut self, doc: &mut Value) {
        for s in self.saved.drain(..).rev() {
            match s {
                Saved::Shapes { drawing, shapes } => {
                    if let Some(d) = doc.get_mut("drawings").and_then(|d| d.get_mut(drawing.as_str())) {
                        d["shapes"] = shapes;
                    }
                }
                Saved::Size { drawing, width, height } => {
                    if let Some(d) = doc.get_mut("drawings").and_then(|d| d.get_mut(drawing.as_str())) {
                        d["width"] = width;
                        d["height"] = height;
                    }
                }
            }
            self.doc_changed = true;
        }
        self.shapes = None;
        self.over = None;
        self.shift = (0.0, 0.0);
        self.pix = None;
        self.ended = None;
        self.version += 1;
    }

    /// A stroke that ended and was not followed by a patch (it was taken back) is let go after a moment. True when it was.
    pub fn expire(&mut self, doc: &mut Value) -> bool {
        if self.ended.is_some_and(|t| t.elapsed() > self.linger()) {
            self.clear(doc);
            return true;
        }
        false
    }

    fn linger(&self) -> Duration {
        if self.pix.is_some() { LINGER_PIXELS } else { LINGER }
    }

    /// Whether the window should look again soon (a stroke is waiting to be let go).
    pub fn waiting(&self) -> Option<Duration> {
        self.ended.map(|t| self.linger().saturating_sub(t.elapsed()) + Duration::from_millis(20))
    }
}

/// The tiles a replacing stroke starts from: the old drawing's pixels, premultiplied the way the sharer's are.
fn base_tiles(pix: &mut Pix, doc: &Value, blobs: &fl_format::blobs::Blobs, id: &str) {
    let Some(d) = doc.get("drawings").and_then(|d| d.get(id)) else { return };
    let n = |k: &str| d.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let (bx, by, bw, bh) = (n("x") as i64, n("y") as i64, n("width") as usize, n("height") as usize);
    let Some(src) = d.get("pixels").and_then(|p| p.get("$blob")).and_then(Value::as_str).and_then(|k| blobs.get_shared(k)) else { return };
    if bw == 0 || bh == 0 || src.len() != bw * bh * 4 {
        return;
    }
    let (tx0, ty0) = (bx.max(0) as usize / TILE, by.max(0) as usize / TILE);
    let tx1 = (((bx + bw as i64 - 1).max(0) as usize) / TILE).min(pix.across.saturating_sub(1));
    let ty1 = (((by + bh as i64 - 1).max(0) as usize) / TILE).min((pix.h.div_ceil(TILE)).saturating_sub(1));
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            let mut px = vec![0u8; TILE * TILE * 4];
            let (gx, gy) = ((tx * TILE) as i64, (ty * TILE) as i64);
            let (x0, x1) = (gx.max(bx), (gx + TILE as i64).min(bx + bw as i64));
            let (y0, y1) = (gy.max(by), (gy + TILE as i64).min(by + bh as i64));
            for y in y0..y1 {
                for x in x0..x1 {
                    let from = (((y - by) as usize) * bw + (x - bx) as usize) * 4;
                    let to = (((y - gy) as usize) * TILE + (x - gx) as usize) * 4;
                    let a = src[from + 3] as f64 / 255.0;
                    for c in 0..3 {
                        px[to + c] = fl_dab::js_round(src[from + c] as f64 * a) as u8;
                    }
                    px[to + 3] = src[from + 3];
                }
            }
            pix.tiles.insert(ty * pix.across + tx, Tile { px, tex: None, dirty: Some([0, 0, TILE - 1, TILE - 1]) });
        }
    }
}

/// Lays one block on its tile (a block never crosses tiles: the sharer sends them tile by tile).
fn put_rect(pix: &mut Pix, r: &Rect) {
    let (x, y, w, h) = (r.x as usize, r.y as usize, r.w as usize, r.h as usize);
    if x / TILE != (x + w - 1) / TILE || y / TILE != (y + h - 1) / TILE {
        return;
    }
    let ti = (y / TILE) * pix.across + x / TILE;
    let t = pix.tiles.entry(ti).or_insert_with(|| Tile { px: vec![0u8; TILE * TILE * 4], tex: None, dirty: None });
    let (lx, ly) = (x % TILE, y % TILE);
    for row in 0..h {
        let to = ((ly + row) * TILE + lx) * 4;
        t.px[to..to + w * 4].copy_from_slice(&r.rgba[row * w * 4..(row + 1) * w * 4]);
    }
    let d = [lx, ly, lx + w - 1, ly + h - 1];
    t.dirty = Some(match t.dirty {
        Some(o) => [o[0].min(d[0]), o[1].min(d[1]), o[2].max(d[2]), o[3].max(d[3])],
        None => d,
    });
}

impl Pix {
    /// Where tile `ti` is on the grid (its corner) and how much of it is on the grid.
    pub fn tile_box(&self, ti: usize) -> (usize, usize, usize, usize) {
        let (gx, gy) = ((ti % self.across) * TILE, (ti / self.across) * TILE);
        (gx, gy, TILE.min(self.w.saturating_sub(gx)), TILE.min(self.h.saturating_sub(gy)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_share::ink::{PixHead, pack_rects};
    use serde_json::json;

    fn doc() -> Value {
        json!({"drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [{"id": "a"}, {"id": "b"}, {"id": "c"}]}, "p1": {"id": "p1", "kind": "pixel", "x": 0, "y": 0, "width": 4, "height": 4}}})
    }

    fn shapes_of(doc: &Value) -> Vec<String> {
        doc["drawings"]["d1"]["shapes"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn a_line_in_progress_is_shown_and_then_let_go() {
        let (mut d, mut v) = (doc(), InkView::default());
        v.on_ink(&mut d, &json!({"t": "ink", "g": 1, "f": 3.0, "shapes": [{"n": 1}]}));
        assert_eq!(v.overlay().unwrap().len(), 1);
        assert_eq!(v.frame, 3.0);
        v.on_ink(&mut d, &json!({"t": "ink", "g": 1, "shapes": [{"n": 1}, {"n": 2}]}));
        assert_eq!(v.overlay().unwrap().len(), 2);
        v.clear(&mut d);
        assert!(v.overlay().is_none() && v.is_empty());
    }

    #[test]
    fn a_rub_out_changes_the_drawing_under_and_puts_it_back() {
        let (mut d, mut v) = (doc(), InkView::default());
        v.on_ink(&mut d, &json!({"t": "ink", "g": 1, "swap": {"d": "d1", "shapes": [{"id": "a"}]}}));
        assert_eq!(shapes_of(&d), ["a"]);
        assert!(v.take_doc_changed());
        v.on_ink(&mut d, &json!({"t": "ink", "g": 1, "swap": {"d": "d1", "shapes": []}}));
        assert!(shapes_of(&d).is_empty());
        v.clear(&mut d);
        assert_eq!(shapes_of(&d), ["a", "b", "c"], "the original shapes, not the first swap");
    }

    #[test]
    fn a_plain_move_lifts_its_shapes_out_and_slides_them() {
        let (mut d, mut v) = (doc(), InkView::default());
        v.on_ink(&mut d, &json!({"t": "ink", "g": 4, "swap": {"d": "d1", "hide": ["b"]}, "over": [{"id": "b"}], "shift": [0, 0]}));
        assert_eq!(shapes_of(&d), ["a", "c"]);
        assert_eq!(v.overlay().unwrap().len(), 1);
        v.on_ink(&mut d, &json!({"t": "ink", "g": 4, "shift": [10.5, -3]}));
        assert_eq!(v.shift, (10.5, -3.0));
        assert_eq!(shapes_of(&d), ["a", "c"], "lifted once, not again at every slide");
        v.clear(&mut d);
        assert_eq!(shapes_of(&d), ["a", "b", "c"]);
    }

    #[test]
    fn a_new_stroke_ends_the_old_one() {
        let (mut d, mut v) = (doc(), InkView::default());
        v.on_ink(&mut d, &json!({"t": "ink", "g": 1, "swap": {"d": "d1", "shapes": []}, "shapes": [{"n": 1}]}));
        v.on_ink(&mut d, &json!({"t": "ink", "g": 2, "shapes": [{"n": 9}]}));
        assert_eq!(shapes_of(&d), ["a", "b", "c"]);
        assert_eq!(v.overlay().unwrap()[0]["n"], 9);
    }

    #[test]
    fn the_end_waits_for_the_patch_and_is_let_go_if_none_comes() {
        let (mut d, mut v) = (doc(), InkView::default());
        v.on_ink(&mut d, &json!({"t": "ink", "g": 1, "shapes": [{"n": 1}]}));
        v.on_ink(&mut d, &json!({"t": "ink", "g": 1, "end": true}));
        assert!(v.overlay().is_some(), "kept for the patch");
        assert!(!v.expire(&mut d));
        v.ended = Some(Instant::now() - Duration::from_secs(2));
        assert!(v.expire(&mut d));
        assert!(v.overlay().is_none());
        // An end for a stroke that was never shown is nothing.
        v.on_ink(&mut d, &json!({"t": "ink", "g": 9, "end": true}));
        assert!(v.ended.is_none());
    }

    fn pixels(g: u64, hide: Option<&str>, rects: &[Rect]) -> Vec<u8> {
        pack_rects(&PixHead { g, f: 1.0, ps: 2.0, w: 600, h: 300, hide: hide.map(str::to_string) }, rects)
    }

    #[test]
    fn pixel_blocks_land_on_their_tiles() {
        let (mut d, mut v) = (doc(), InkView::default());
        let blobs = fl_format::blobs::Blobs::new();
        let r = |x, y| Rect { x, y, w: 3, h: 2, rgba: vec![7; 24] };
        v.on_pixels(&mut d, &blobs, &pixels(5, None, &[r(10, 20), r(300, 4)]));
        let p = v.pix.as_ref().unwrap();
        assert_eq!((p.ps, p.w, p.h), (2.0, 600, 300));
        let (t0, t1) = (&p.tiles[&0], &p.tiles[&1]);
        assert_eq!(t0.dirty, Some([10, 20, 12, 21]));
        assert_eq!(t0.px[(20 * TILE + 10) * 4], 7);
        assert_eq!(t0.px[(20 * TILE + 9) * 4], 0);
        assert_eq!(t1.dirty, Some([44, 4, 46, 5]));
        // The same stroke again adds to its tiles; a new one starts clean.
        v.on_pixels(&mut d, &blobs, &pixels(5, None, &[r(0, 0)]));
        assert_eq!(v.pix.as_ref().unwrap().tiles.len(), 2);
        assert_eq!(v.pix.as_ref().unwrap().tiles[&0].dirty, Some([0, 0, 12, 21]));
        v.on_pixels(&mut d, &blobs, &pixels(6, None, &[r(0, 0)]));
        assert_eq!(v.pix.as_ref().unwrap().tiles.len(), 1);
    }

    #[test]
    fn a_replacing_stroke_starts_from_the_old_pixels_and_hides_the_drawing() {
        let mut d = doc();
        let mut blobs = fl_format::blobs::Blobs::new();
        blobs.insert("k1".into(), vec![200u8; 4 * 4 * 4]);
        d["drawings"]["p1"]["pixels"] = json!({"$blob": "k1"});
        let mut v = InkView::default();
        v.on_pixels(&mut d, &blobs, &pixels(2, Some("p1"), &[Rect { x: 1, y: 1, w: 1, h: 1, rgba: vec![0; 4] }]));
        assert_eq!(d["drawings"]["p1"]["width"], 0, "the drawing is left off the page meanwhile");
        let t = &v.pix.as_ref().unwrap().tiles[&0];
        // The old pixels, premultiplied (200 at full alpha stays 200 at alpha 200: 200 * 200 / 255 = 157), and the block that was laid.
        assert_eq!(&t.px[0..4], &[157, 157, 157, 200]);
        assert_eq!(&t.px[(TILE + 1) * 4..(TILE + 1) * 4 + 4], &[0, 0, 0, 0]);
        v.clear(&mut d);
        assert_eq!(d["drawings"]["p1"]["width"], 4);
    }
}
