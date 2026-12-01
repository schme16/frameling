//! Marks drawn over the picture (`src/notes/marks.ts`): what a mark is made of, which show on a frame, how an arrowhead and a scribble are
//! worked out, and what a click lands on. Nothing here draws or touches the store. Held to today's by `goldens/marks`
//! (`test/native/marks.gen.test.ts`); the changes to the file are `tl/marks_ops.rs`, held by `goldens/timeline-edit` (`script-marks-*`).
//! A mark is a JSON object: `{ id, kind, pts, color?, w?, text?, pin?, frame?, layer?, board?, by?, at? }`.

use fl_geom::js::{num_to_string, round};
use serde_json::{json, Value};

use crate::jv::{list, num, s, s_or_empty};
use crate::notes::{on_open_board, shown_at};

/// Limits so a damaged or hand-made file can't hold a scribble the size of a book.
pub const MAX_MARKS: usize = 2000;
pub const MAX_POINTS: usize = 2000;
pub const MAX_MARK_TEXT: usize = 500;
pub const MIN_W: f64 = 1.0;
pub const MAX_W: f64 = 16.0;
pub const DEFAULT_W: f64 = 3.0;

/// The pens on offer. The first is the default. Marks keep whatever colour they were drawn in.
pub const MARK_COLORS: [(&str, &str); 8] = [
    ("#ff3b5c", "Red"),
    ("#ff9f1c", "Orange"),
    ("#ffd60a", "Yellow"),
    ("#2ec27e", "Green"),
    ("#3b82f6", "Blue"),
    ("#a855f7", "Purple"),
    ("#1d1b26", "Black"),
    ("#ffffff", "White"),
];
pub const DEFAULT_COLOR: &str = MARK_COLORS[0].0;

/// The four kinds a mark can be, and what the undo step is called for each.
pub const KINDS: [&str; 4] = ["arrow", "circle", "scribble", "text"];

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "arrow" => "Arrow",
        "circle" => "Circle",
        "scribble" => "Sketch",
        _ => "Words",
    }
}

fn round1(n: f64) -> f64 {
    round(n * 10.0) / 10.0
}

/// `HEX`: #rgb, #rrggbb or #rrggbbaa.
pub fn is_hex(c: &str) -> bool {
    let Some(h) = c.strip_prefix('#') else { return false };
    matches!(h.len(), 3 | 6 | 8) && h.chars().all(|c| c.is_ascii_hexdigit())
}

// ---------------------------------------------------------------- where a mark shows

/// `visibleMarks`: the marks to show on a frame of the open artboard: page marks always, frame marks on their frame, layer marks while their
/// layer has a drawing there. None while a symbol is open.
pub fn visible_marks(doc: &Value, frame: f64) -> Vec<Value> {
    if list(doc, "marks").is_empty() || !list(doc, "editing").is_empty() {
        return Vec::new();
    }
    list(doc, "marks").iter().filter(|m| shown_at(m, doc, frame)).cloned().collect()
}

/// `countMarks`: how many marks the open artboard has, on every frame, and how many show on this one.
pub fn count_marks(doc: &Value, frame: f64) -> (usize, usize) {
    if !list(doc, "editing").is_empty() {
        return (0, 0);
    }
    let all: Vec<&Value> = list(doc, "marks").iter().filter(|m| on_open_board(m, doc)).collect();
    (all.len(), all.iter().filter(|m| shown_at(m, doc, frame)).count())
}

// ---------------------------------------------------------------- making one

/// What a new mark is made from (`NewMarkSpec`).
#[derive(Clone, Debug, Default)]
pub struct NewMark<'a> {
    pub id: &'a str,
    pub kind: &'a str,
    pub pts: &'a [f64],
    pub color: Option<&'a str>,
    pub w: Option<f64>,
    pub text: Option<&'a str>,
    pub pin: &'a str,
    pub frame: f64,
    pub layer: Option<&'a str>,
    pub board: Option<&'a str>,
}

/// `makeMark`: a new mark with only what differs from the defaults written down. A layer mark with no layer is a page mark.
pub fn make_mark(m: &NewMark) -> Value {
    let mut out = json!({"id": m.id, "kind": m.kind, "pts": m.pts.iter().map(|&p| num(round1(p))).collect::<Vec<_>>()});
    if let Some(c) = m.color.filter(|c| is_hex(c) && c.to_lowercase() != DEFAULT_COLOR) {
        out["color"] = c.into();
    }
    let w = m.w.map_or(DEFAULT_W, |w| fl_geom::js::max(MIN_W, fl_geom::js::min(MAX_W, round(w))));
    if w != DEFAULT_W {
        out["w"] = num(w);
    }
    if m.kind == "text" {
        out["text"] = m.text.unwrap_or("").chars().take(MAX_MARK_TEXT).collect::<String>().into();
    }
    if m.pin == "frame" {
        out["pin"] = "frame".into();
        out["frame"] = num(fl_geom::js::max(0.0, round(m.frame)));
    } else if let (true, Some(l)) = (m.pin == "layer", m.layer.filter(|l| !l.is_empty())) {
        out["pin"] = "layer".into();
        out["layer"] = l.into();
    }
    if let Some(b) = m.board.filter(|b| !b.is_empty()) {
        out["board"] = b.into();
    }
    out
}

/// `worthKeeping`: whether a finished drag is worth keeping: a tap that never went anywhere should not leave a speck.
pub fn worth_keeping(kind: &str, pts: &[f64], min_len: f64) -> bool {
    if kind == "text" {
        return pts.len() >= 2;
    }
    let b = bounds_of(pts);
    if kind == "scribble" {
        return pts.len() >= 4 && b.w.max(b.h) >= min_len;
    }
    fl_geom::js::hypot(b.w, b.h) >= min_len
}

// ---------------------------------------------------------------- shapes

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Box {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub fn bounds_of(pts: &[f64]) -> Box {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut i = 0;
    while i + 1 < pts.len() {
        x0 = x0.min(pts[i]);
        x1 = x1.max(pts[i]);
        y0 = y0.min(pts[i + 1]);
        y1 = y1.max(pts[i + 1]);
        i += 2;
    }
    if x0.is_finite() {
        Box { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
    } else {
        Box::default()
    }
}

/// `arrowHead`: the two ends of an arrowhead's wings for an arrow from (x1, y1) to (x2, y2): `len` long, opening `spread` degrees either side
/// of the shaft. An arrow with no length has no head.
pub fn arrow_head(x1: f64, y1: f64, x2: f64, y2: f64, len: f64, spread: f64) -> Option<[f64; 4]> {
    let (dx, dy) = (x1 - x2, y1 - y2);
    let d = fl_geom::js::hypot(dx, dy);
    if d < 1e-6 {
        return None;
    }
    let base = dy.atan2(dx);
    let a = spread * std::f64::consts::PI / 180.0;
    let l = len.min(d * 0.6);
    Some([x2 + (base + a).cos() * l, y2 + (base + a).sin() * l, x2 + (base - a).cos() * l, y2 + (base - a).sin() * l])
}

/// The spread today draws every arrowhead with.
pub const HEAD_SPREAD: f64 = 26.0;

/// `headLength`: the arrowhead size for a line thickness, in the same units as the thickness.
pub fn head_length(w: f64) -> f64 {
    9.0 + w * 3.0
}

fn dist_to_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 { 0.0 } else { (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0) };
    fl_geom::js::hypot(px - (ax + t * dx), py - (ay + t * dy))
}

/// `simplify`: Ramer-Douglas-Peucker: the same stroke with fewer points, none further than `tol` from the original.
pub fn simplify(pts: &[f64], tol: f64) -> Vec<f64> {
    let n = pts.len() / 2;
    if n <= 2 {
        return pts.to_vec();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((a, b)) = stack.pop() {
        let mut far: Option<usize> = None;
        let mut best = tol;
        for i in a + 1..b {
            let d = dist_to_segment(pts[i * 2], pts[i * 2 + 1], pts[a * 2], pts[a * 2 + 1], pts[b * 2], pts[b * 2 + 1]);
            if d > best {
                best = d;
                far = Some(i);
            }
        }
        if let Some(far) = far {
            keep[far] = true;
            stack.push((a, far));
            stack.push((far, b));
        }
    }
    let mut out = Vec::new();
    for (i, k) in keep.iter().enumerate() {
        if *k {
            out.push(pts[i * 2]);
            out.push(pts[i * 2 + 1]);
        }
    }
    out
}

/// `capPoints`: cuts a long stroke back to at most `max` points by dropping evenly spaced ones (the last point stays).
pub fn cap_points(pts: &[f64], max: usize) -> Vec<f64> {
    let n = pts.len() / 2;
    if n <= max {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(max * 2);
    for i in 0..max {
        let at = ((n - 1) as f64).min(round((i * (n - 1)) as f64 / (max - 1) as f64)) as usize;
        out.push(pts[at * 2]);
        out.push(pts[at * 2 + 1]);
    }
    out
}

/// A piece of a scribble's smooth line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Move(f64, f64),
    Line(f64, f64),
    /// A curve with its handle first, then where it ends.
    Quad(f64, f64, f64, f64),
}

/// `smoothPath`, as pieces: a smooth line through the midpoints of the segments, so it reads as a pen stroke.
pub fn smooth_segments(pts: &[f64]) -> Vec<Seg> {
    let n = pts.len() / 2;
    if n == 0 {
        return Vec::new();
    }
    let r = round1;
    if n == 1 {
        return vec![Seg::Move(r(pts[0]), r(pts[1])), Seg::Line(r(pts[0]) + 0.01, r(pts[1]))];
    }
    if n == 2 {
        return vec![Seg::Move(r(pts[0]), r(pts[1])), Seg::Line(r(pts[2]), r(pts[3]))];
    }
    let mut out = vec![Seg::Move(r(pts[0]), r(pts[1]))];
    for i in 1..n - 1 {
        let mx = (pts[i * 2] + pts[i * 2 + 2]) / 2.0;
        let my = (pts[i * 2 + 1] + pts[i * 2 + 3]) / 2.0;
        out.push(Seg::Quad(r(pts[i * 2]), r(pts[i * 2 + 1]), r(mx), r(my)));
    }
    out.push(Seg::Line(r(pts[n * 2 - 2]), r(pts[n * 2 - 1])));
    out
}

/// `smoothPath`: the same line as SVG path text.
pub fn smooth_path(pts: &[f64]) -> String {
    let n = pts.len() / 2;
    let g = |v: f64| num_to_string(round1(v));
    if n == 1 {
        return format!("M{} {}l0.01 0", g(pts[0]), g(pts[1]));
    }
    smooth_segments(pts)
        .iter()
        .map(|s| match s {
            Seg::Move(x, y) => format!("M{} {}", num_to_string(*x), num_to_string(*y)),
            Seg::Line(x, y) => format!("L{} {}", num_to_string(*x), num_to_string(*y)),
            Seg::Quad(a, b, x, y) => format!("Q{} {} {} {}", num_to_string(*a), num_to_string(*b), num_to_string(*x), num_to_string(*y)),
        })
        .collect()
}

/// `textSize`: the type size of a text mark in stage pixels for its line thickness: thicker pens write bigger.
pub fn text_size(m: &Value) -> f64 {
    18.0 + m.get("w").and_then(Value::as_f64).unwrap_or(DEFAULT_W) * 4.0
}

/// `textBox`: the width and height of a text mark's box in stage pixels, from its words and size. A rough box is enough for hit tests.
pub fn text_box(m: &Value, font_size: f64) -> Box {
    let text = s_or_empty(m, "text");
    let lines: Vec<&str> = text.split('\n').collect();
    // JS counts UTF-16 units.
    let longest = lines.iter().map(|l| l.encode_utf16().count()).max().unwrap_or(0) as f64;
    let pts = pts_of(m);
    Box { x: pts.first().copied().unwrap_or(f64::NAN), y: pts.get(1).copied().unwrap_or(f64::NAN), w: longest.max(1.0) * font_size * 0.58, h: lines.len() as f64 * font_size * 1.25 }
}

/// A mark's numbers.
pub fn pts_of(m: &Value) -> Vec<f64> {
    list(m, "pts").iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect()
}

/// `hitMark`: whether a point (stage pixels) lands on a mark, within `tol` stage pixels of its line (a circle counts on its edge, a text mark
/// anywhere in its box). Used by the eraser.
pub fn hit_mark(m: &Value, x: f64, y: f64, tol: f64) -> bool {
    let p = pts_of(m);
    let kind = s_or_empty(m, "kind");
    if kind == "text" {
        let b = text_box(m, text_size(m));
        return x >= b.x - tol && x <= b.x + b.w + tol && y >= b.y - tol && y <= b.y + b.h + tol;
    }
    if kind == "circle" {
        if p.len() < 4 {
            return false;
        }
        let (cx, cy) = ((p[0] + p[2]) / 2.0, (p[1] + p[3]) / 2.0);
        let (rx, ry) = ((p[2] - p[0]).abs() / 2.0, (p[3] - p[1]).abs() / 2.0);
        if rx < 1e-6 || ry < 1e-6 {
            return fl_geom::js::hypot(x - cx, y - cy) <= tol + rx.max(ry);
        }
        let k = fl_geom::js::hypot((x - cx) / rx, (y - cy) / ry);
        return (k - 1.0).abs() * rx.min(ry) <= tol;
    }
    let mut i = 0;
    while i + 3 < p.len() {
        if dist_to_segment(x, y, p[i], p[i + 1], p[i + 2], p[i + 3]) <= tol {
            return true;
        }
        i += 2;
    }
    p.len() == 2 && fl_geom::js::hypot(x - p[0], y - p[1]) <= tol
}

/// `markAt`: the topmost mark under a point: the last drawn wins.
pub fn mark_at<'a>(marks: &'a [Value], x: f64, y: f64, tol: f64) -> Option<&'a Value> {
    marks.iter().rev().find(|m| hit_mark(m, x, y, tol))
}

/// What shows behind a mark's line so it reads on dark art and light art alike: dark behind light pens, light behind dark ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halo {
    /// `rgba(20,18,30,0.75)`
    Dark,
    /// `rgba(255,255,255,0.8)`
    Light,
}

impl Halo {
    pub fn css(self) -> &'static str {
        match self {
            Halo::Dark => "rgba(20,18,30,0.75)",
            Halo::Light => "rgba(255,255,255,0.8)",
        }
    }

    /// As red, green, blue and alpha bytes.
    pub fn rgba(self) -> [u8; 4] {
        match self {
            Halo::Dark => [20, 18, 30, 191],
            Halo::Light => [255, 255, 255, 204],
        }
    }
}

/// `haloFor`.
pub fn halo_for(color: &str) -> Halo {
    let h = color.replacen('#', "", 1);
    let full: String = if h.chars().count() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.chars().take(6).collect() };
    // parseInt: the run of hex digits at the front.
    let digits: String = full.chars().take_while(char::is_ascii_hexdigit).collect();
    let Ok(n) = u32::from_str_radix(&digits, 16) else { return Halo::Light };
    let lum = (0.2126 * ((n >> 16) & 255) as f64 + 0.7152 * ((n >> 8) & 255) as f64 + 0.0722 * (n & 255) as f64) / 255.0;
    if lum > 0.62 { Halo::Dark } else { Halo::Light }
}

/// A colour as red, green, blue (and alpha) bytes, for painting; None when it is not a hex colour.
pub fn colour_bytes(c: &str) -> Option<[u8; 4]> {
    if !is_hex(c) {
        return None;
    }
    let h = &c[1..];
    let full: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
    let b = |i: usize| u8::from_str_radix(&full[i..i + 2], 16).unwrap_or(0);
    Some([b(0), b(2), b(4), if full.len() == 8 { b(6) } else { 255 }])
}

// ---------------------------------------------------------------- following the pen

/// Screen pixels a stroke must grow before it is worth keeping, and the reach of a click on a thin line (`MIN_STROKE_PX`, `REACH_PX`).
pub const MIN_STROKE_PX: f64 = 6.0;
pub const REACH_PX: f64 = 8.0;

/// `steppedEnd`: rounds an arrow's end to the nearest 15 degrees round its start (Shift).
fn stepped_end(x0: f64, y0: f64, x: f64, y: f64) -> (f64, f64) {
    let d = fl_geom::js::hypot(x - x0, y - y0);
    let step = std::f64::consts::PI / 12.0;
    let a = round((y - y0).atan2(x - x0) / step) * step;
    (x0 + a.cos() * d, y0 + a.sin() * d)
}

/// `moveStroke`: where the stroke in hand goes when the pen moves. Shift keeps an arrow to 15 degree steps and a circle round; a scribble just
/// follows. None leaves the stroke as it was.
pub fn moved_stroke(m: &Value, x: f64, y: f64, shift: bool, zoom: f64) -> Option<Value> {
    let pts = pts_of(m);
    let kind = s_or_empty(m, "kind");
    let mut out = m.clone();
    if kind == "scribble" {
        let n = pts.len();
        // Points closer than a screen pixel or two add nothing to a stroke.
        if fl_geom::js::hypot(x - pts[n - 2], y - pts[n - 1]) * zoom < 1.5 {
            return None;
        }
        let mut next = pts.clone();
        next.push(x);
        next.push(y);
        out["pts"] = Value::Array(next.into_iter().map(num).collect());
        return Some(out);
    }
    let (x0, y0) = (pts[0], pts[1]);
    let (mut ex, mut ey) = (x, y);
    if shift && kind == "arrow" {
        (ex, ey) = stepped_end(x0, y0, x, y);
    }
    if shift && kind == "circle" {
        let sz = (x - x0).abs().max((y - y0).abs());
        let sign = |v: f64| if v == 0.0 { 1.0 } else { v.signum() };
        ex = x0 + sign(x - x0) * sz;
        ey = y0 + sign(y - y0) * sz;
    }
    out["pts"] = Value::Array([x0, y0, ex, ey].into_iter().map(num).collect());
    Some(out)
}

/// `finishStroke`'s reading of the pen lifting: the stroke as it will be kept (a scribble thinned and capped), or None when it never went
/// anywhere and is dropped.
pub fn finished_stroke(m: &Value, zoom: f64) -> Option<Value> {
    let kind = s_or_empty(m, "kind");
    let z = fl_geom::js::max(zoom, 0.01);
    let pts = if kind == "scribble" { cap_points(&simplify(&pts_of(m), 0.6 / z), MAX_POINTS) } else { pts_of(m) };
    if !worth_keeping(kind, &pts, MIN_STROKE_PX / z) {
        return None;
    }
    let mut out = m.clone();
    out["pts"] = Value::Array(pts.into_iter().map(num).collect());
    Some(out)
}

/// A new stroke at a stage point (`beginStroke`, `beginText`), before it is in the file. `at` is where it was started: the frame, the active
/// layer and the open artboard.
pub fn begin_mark(id: &str, kind: &str, x: f64, y: f64, color: &str, w: f64, frame: f64, layer: Option<&str>, board: Option<&str>) -> Value {
    let pts: Vec<f64> = match kind {
        "scribble" | "text" => vec![x, y],
        _ => vec![x, y, x, y],
    };
    let mut m = json!({"id": id, "kind": kind, "pts": pts.into_iter().map(num).collect::<Vec<_>>()});
    if kind == "text" {
        m["text"] = "".into();
    }
    m["frame"] = num(frame);
    if let Some(l) = layer.filter(|l| !l.is_empty()) {
        m["layer"] = l.into();
    }
    if let Some(b) = board.filter(|b| !b.is_empty()) {
        m["board"] = b.into();
    }
    if color != DEFAULT_COLOR {
        m["color"] = color.into();
    }
    m["w"] = num(w);
    m
}

/// Is this mark's own text empty once trimmed (`m.text?.trim()`)?
pub fn has_words(m: &Value) -> bool {
    !s_or_empty(m, "text").trim().is_empty()
}

/// The number of the mark's frame, when it has one.
pub fn frame_of(m: &Value) -> Option<f64> {
    m.get("frame").and_then(Value::as_f64)
}

/// A mark's layer, when it has one.
pub fn layer_of(m: &Value) -> Option<&str> {
    s(m, "layer").filter(|l| !l.is_empty())
}

// ---------------------------------------------------------------- the pen in hand (`marksState.ts` and the drawing half of `marksOps.ts`)

/// Where a mark started now belongs: the frame, layer and artboard the person is on (`placeNow`).
#[derive(Clone, Debug, Default)]
pub struct Place {
    pub frame: f64,
    pub layer: Option<String>,
    pub board: Option<String>,
}

impl Place {
    pub fn now(store: &crate::store::Store) -> Place {
        Place { frame: store.ui().frame, layer: store.ui().active_layer_id.clone(), board: crate::notes::board_of(store.doc()) }
    }
}

/// What the Marks tool does: draws one of the four kinds, or rubs a mark out.
pub const SHAPES: [&str; 5] = ["arrow", "circle", "scribble", "text", "erase"];

/// What the marks area remembers (whether marks show, the shape, colour and thickness of the pen) and what is happening right now: the
/// stroke being drawn, strokes waiting for an answer to "where do marks belong", and the words being typed. Nothing is added to the file
/// until a mark is finished.
#[derive(Clone, Debug)]
pub struct MarksPen {
    /// One switch for every mark on the canvas.
    pub show: bool,
    pub shape: String,
    pub color: String,
    /// Thickness in screen pixels.
    pub w: f64,
    /// The stroke being drawn now, kept out of the file until the pen lifts.
    pub draft: Option<Value>,
    /// Finished strokes waiting for the person to say where marks belong. They show, but are not in the file yet.
    pub pending: Vec<Value>,
    /// The text mark being typed. It joins the file when it has words and you press Enter or click away.
    pub typing: Option<Value>,
}

impl Default for MarksPen {
    fn default() -> Self {
        MarksPen { show: true, shape: "arrow".into(), color: DEFAULT_COLOR.into(), w: DEFAULT_W, draft: None, pending: Vec::new(), typing: None }
    }
}

impl MarksPen {
    /// The remembered part, as read from this computer's own file: anything odd falls back to the usual.
    pub fn from_json(v: &Value) -> MarksPen {
        let mut p = MarksPen::default();
        if let Some(b) = v.get("show").and_then(Value::as_bool) {
            p.show = b;
        }
        if let Some(sh) = s(v, "shape").filter(|x| SHAPES.contains(x)) {
            p.shape = sh.into();
        }
        if let Some(c) = s(v, "color").filter(|c| MARK_COLORS.iter().any(|m| m.0 == *c)) {
            p.color = c.into();
        }
        if let Some(w) = v.get("w").and_then(Value::as_f64).filter(|w| w.is_finite()) {
            p.w = fl_geom::js::max(MIN_W, fl_geom::js::min(MAX_W, round(w)));
        }
        p
    }

    pub fn to_json(&self) -> Value {
        json!({"show": self.show, "shape": self.shape, "color": self.color, "w": num(self.w)})
    }

    /// Marks never go unseen while you draw them: turning the pen on turns the marks on (`ensureShown`).
    pub fn ensure_shown(&mut self) {
        self.show = true;
    }

    /// `beginStroke`.
    pub fn begin_stroke(&mut self, id: &str, kind: &str, x: f64, y: f64, at: &Place) {
        self.ensure_shown();
        self.draft = Some(begin_mark(id, kind, x, y, &self.color, self.w, at.frame, at.layer.as_deref(), at.board.as_deref()));
    }

    /// `moveStroke`.
    pub fn move_stroke(&mut self, x: f64, y: f64, shift: bool, zoom: f64) {
        let Some(m) = &self.draft else { return };
        if let Some(next) = moved_stroke(m, x, y, shift, zoom) {
            self.draft = Some(next);
        }
    }

    /// `finishStroke`: lifts the pen. A stroke that went somewhere comes back, to be asked about and kept; a tap is dropped.
    pub fn finish_stroke(&mut self, zoom: f64) -> Option<Value> {
        let m = self.draft.take()?;
        finished_stroke(&m, zoom)
    }

    /// `cancelStroke`.
    pub fn cancel_stroke(&mut self) {
        self.draft = None;
    }

    /// `beginText`.
    pub fn begin_text(&mut self, id: &str, x: f64, y: f64, at: &Place) {
        self.ensure_shown();
        self.typing = Some(begin_mark(id, "text", x, y, &self.color, self.w, at.frame, at.layer.as_deref(), at.board.as_deref()));
    }

    /// `typeText`.
    pub fn type_text(&mut self, text: &str) {
        if let Some(m) = &mut self.typing {
            m["text"] = text.chars().take(MAX_MARK_TEXT).collect::<String>().into();
        }
    }

    /// `finishText`: words with something in them come back, to be asked about and kept; an empty box just goes away.
    pub fn finish_text(&mut self) -> Option<Value> {
        let mut m = self.typing.take()?;
        if !has_words(&m) {
            return None;
        }
        let t = s_or_empty(&m, "text").trim().to_string();
        m["text"] = t.into();
        Some(m)
    }

    /// `cancelText`.
    pub fn cancel_text(&mut self) {
        self.typing = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_is_not_kept_but_a_drag_is() {
        assert!(!worth_keeping("arrow", &[10.0, 10.0, 10.0, 10.0], 6.0));
        assert!(worth_keeping("arrow", &[10.0, 10.0, 30.0, 10.0], 6.0));
        assert!(worth_keeping("text", &[1.0, 2.0], 6.0));
    }

    #[test]
    fn a_mark_writes_down_only_what_differs() {
        let m = make_mark(&NewMark { id: "m1", kind: "arrow", pts: &[1.04, 2.0, 3.0, 4.0], color: Some("#FF3B5C"), w: Some(3.0), pin: "frame", frame: 4.0, ..Default::default() });
        assert_eq!(m, json!({"id": "m1", "kind": "arrow", "pts": [1, 2, 3, 4], "pin": "frame", "frame": 4}));
    }

    #[test]
    fn the_halo_is_dark_behind_light_pens() {
        assert_eq!(halo_for("#ffffff"), Halo::Dark);
        assert_eq!(halo_for("#1d1b26"), Halo::Light);
        assert_eq!(halo_for("#f00"), Halo::Light);
    }

    #[test]
    fn the_eraser_hits_a_ring_on_its_edge_and_not_in_the_middle() {
        let m = json!({"id": "c", "kind": "circle", "pts": [0, 0, 100, 100]});
        assert!(hit_mark(&m, 50.0, 0.0, 4.0));
        assert!(!hit_mark(&m, 50.0, 50.0, 4.0));
    }

    #[test]
    fn a_scribble_is_thinned_and_a_long_one_capped() {
        let line: Vec<f64> = (0..100).flat_map(|i| [i as f64, 0.0]).collect();
        assert_eq!(simplify(&line, 0.5), vec![0.0, 0.0, 99.0, 0.0]);
        let long: Vec<f64> = (0..5000).flat_map(|i| [i as f64, (i % 7) as f64]).collect();
        assert_eq!(cap_points(&long, 2000).len(), 4000);
    }
}
