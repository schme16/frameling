//! The reviewer's arrow, circle and sketch (`src/notes/marks.ts`, `MarkShape.tsx`, `src/popout/ReviewLayer.tsx`): what a drag makes, the
//! plain maths of it, and how one is drawn over the picture. A mark goes to the sharer as the same closed message a note does
//! (`fl_share::review::wire`), and lands in their drawing's marks when they keep it. Nothing here touches the network.

use egui::{Color32, Pos2, Stroke, pos2};
use serde_json::{Value, json};

pub const MAX_POINTS: usize = 2000;
pub const DEFAULT_W: f64 = 3.0;
/// The pens on offer. The first is the default; marks keep whatever colour they were drawn in.
pub const COLOURS: [(&str, &str); 8] = [
    ("#ff3b5c", "Red"),
    ("#ff9f1c", "Orange"),
    ("#ffd60a", "Yellow"),
    ("#2ec27e", "Green"),
    ("#3b82f6", "Blue"),
    ("#a855f7", "Purple"),
    ("#1d1b26", "Black"),
    ("#ffffff", "White"),
];
pub const DEFAULT_COLOUR: &str = "#ff3b5c";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Arrow,
    Circle,
    Sketch,
}

impl Kind {
    /// The name on the wire.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Arrow => "arrow",
            Kind::Circle => "circle",
            Kind::Sketch => "scribble",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Kind::Arrow => "Arrow",
            Kind::Circle => "Circle",
            Kind::Sketch => "Sketch",
        }
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// The points of a drag as a mark keeps them: an arrow and a circle are their two ends, a sketch is the whole path, cut back to a
/// sensible number of points.
pub fn drag_points(kind: Kind, path: &[(f64, f64)], tol: f64) -> Vec<f64> {
    let (Some(first), Some(last)) = (path.first(), path.last()) else { return Vec::new() };
    match kind {
        Kind::Sketch => cap_points(&simplify(&path.iter().flat_map(|p| [p.0, p.1]).collect::<Vec<_>>(), tol), MAX_POINTS),
        _ => vec![first.0, first.1, last.0, last.1],
    }
}

/// Whether a finished drag is worth keeping: a tap that never went anywhere should not leave a speck.
pub fn worth_keeping(kind: Kind, pts: &[f64], min_len: f64) -> bool {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in pts.chunks_exact(2) {
        x0 = x0.min(p[0]);
        x1 = x1.max(p[0]);
        y0 = y0.min(p[1]);
        y1 = y1.max(p[1]);
    }
    if !x0.is_finite() {
        return false;
    }
    let (w, h) = (x1 - x0, y1 - y0);
    match kind {
        Kind::Sketch => pts.len() >= 4 && w.max(h) >= min_len,
        _ => w.hypot(h) >= min_len,
    }
}

/// A new mark with only what differs from the defaults written down (`makeMark`). `frame` pins it to one frame of an animation; a
/// drawing of one frame has the mark on the page.
pub fn make_mark(id: &str, kind: Kind, pts: &[f64], colour: &str, animated: bool, frame: i64) -> Value {
    let mut m = json!({"id": id, "kind": kind.name(), "pts": pts.iter().map(|p| round1(*p)).collect::<Vec<_>>()});
    if colour.to_lowercase() != DEFAULT_COLOUR {
        m["color"] = json!(colour);
    }
    if animated {
        m["pin"] = json!("frame");
        m["frame"] = json!(frame.max(0));
    }
    m
}

/// Ramer-Douglas-Peucker: the same stroke with fewer points, none further than `tol` from the original.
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
        let (mut far, mut best) = (None, tol);
        for i in a + 1..b {
            let d = dist_to_segment(pts[i * 2], pts[i * 2 + 1], pts[a * 2], pts[a * 2 + 1], pts[b * 2], pts[b * 2 + 1]);
            if d > best {
                best = d;
                far = Some(i);
            }
        }
        if let Some(i) = far {
            keep[i] = true;
            stack.push((a, i));
            stack.push((i, b));
        }
    }
    (0..n).filter(|i| keep[*i]).flat_map(|i| [pts[i * 2], pts[i * 2 + 1]]).collect()
}

/// Cuts a long stroke back to at most `max` points by dropping evenly spaced ones (the last point stays).
pub fn cap_points(pts: &[f64], max: usize) -> Vec<f64> {
    let n = pts.len() / 2;
    if n <= max || max < 2 {
        return pts.to_vec();
    }
    (0..max).flat_map(|i| {
        let at = (((i * (n - 1)) as f64 / (max - 1) as f64).round() as usize).min(n - 1);
        [pts[at * 2], pts[at * 2 + 1]]
    }).collect()
}

fn dist_to_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 { 0.0 } else { (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0) };
    (px - (ax + t * dx)).hypot(py - (ay + t * dy))
}

/// The two ends of an arrowhead's wings for an arrow from (x1, y1) to (x2, y2): `len` long, opening 26 degrees either side of the shaft.
/// An arrow with no length has no head.
pub fn arrow_head(x1: f64, y1: f64, x2: f64, y2: f64, len: f64) -> Option<[f64; 4]> {
    let (dx, dy) = (x1 - x2, y1 - y2);
    let d = dx.hypot(dy);
    if d < 1e-6 {
        return None;
    }
    let base = dy.atan2(dx);
    let a = 26.0f64.to_radians();
    let l = len.min(d * 0.6);
    Some([x2 + (base + a).cos() * l, y2 + (base + a).sin() * l, x2 + (base - a).cos() * l, y2 + (base - a).sin() * l])
}

/// The arrowhead size for a line thickness.
pub fn head_length(w: f64) -> f64 {
    9.0 + w * 3.0
}

/// A colour that shows up behind a mark's line: dark behind light pens, light behind dark ones.
pub fn halo_for(colour: Color32) -> Color32 {
    let lum = (0.2126 * colour.r() as f64 + 0.7152 * colour.g() as f64 + 0.0722 * colour.b() as f64) / 255.0;
    if lum > 0.62 { Color32::from_rgba_unmultiplied(20, 18, 30, 191) } else { Color32::from_rgba_unmultiplied(255, 255, 255, 204) }
}

/// A sketch as a smooth line: through the midpoints of its segments, so it reads as a pen stroke (`smoothPath`), as points to join.
pub fn smooth_line(pts: &[Pos2]) -> Vec<Pos2> {
    match pts.len() {
        0 | 1 | 2 => pts.to_vec(),
        n => {
            let mut out = vec![pts[0]];
            let mut from = pts[0];
            for i in 1..n - 1 {
                let c = pts[i];
                let to = pos2((pts[i].x + pts[i + 1].x) / 2.0, (pts[i].y + pts[i + 1].y) / 2.0);
                // A quadratic from `from` through control `c` to `to`, in a few steps.
                for s in 1..=6 {
                    let t = s as f32 / 6.0;
                    let u = 1.0 - t;
                    out.push(pos2(u * u * from.x + 2.0 * u * t * c.x + t * t * to.x, u * u * from.y + 2.0 * u * t * c.y + t * t * to.y));
                }
                from = to;
            }
            out.push(pts[n - 1]);
            out
        }
    }
}

/// One mark, with a halo behind it, over the picture. `to_win` takes a point of the page to the window; `zoom` is window pixels per page pixel.
pub fn paint(painter: &egui::Painter, mark: &Value, to_win: &dyn Fn(f64, f64) -> Pos2, zoom: f32, ghost: bool) {
    let kind = mark.get("kind").and_then(Value::as_str).unwrap_or("");
    let pts: Vec<f64> = mark.get("pts").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    let colour = crate::app::sharing::ui::parse_hex(mark.get("color").and_then(Value::as_str).unwrap_or(DEFAULT_COLOUR));
    let w = mark.get("w").and_then(Value::as_f64).unwrap_or(DEFAULT_W) as f32 * zoom.max(0.25);
    let fade = |c: Color32| if ghost { c.gamma_multiply(0.6) } else { c };
    let (halo, colour) = (fade(halo_for(colour)), fade(colour));
    let draw = |shape: &dyn Fn(Stroke) -> Vec<egui::Shape>| {
        painter.extend(shape(Stroke::new(w + 3.0, halo)));
        painter.extend(shape(Stroke::new(w, colour)));
    };
    let at = |i: usize| to_win(pts[i * 2], pts[i * 2 + 1]);
    match kind {
        "circle" if pts.len() >= 4 => {
            let (a, b) = (at(0), at(1));
            let c = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            let r = egui::vec2(((b.x - a.x).abs() / 2.0).max(0.5), ((b.y - a.y).abs() / 2.0).max(0.5));
            draw(&|s| vec![egui::Shape::Ellipse(egui::epaint::EllipseShape::stroke(c, r, s))]);
        }
        "arrow" if pts.len() >= 4 => {
            let (a, b) = (at(0), at(1));
            let head = arrow_head(a.x as f64, a.y as f64, b.x as f64, b.y as f64, head_length(w as f64));
            draw(&|s| {
                let mut v = vec![egui::Shape::line_segment([a, b], s)];
                if let Some(h) = head {
                    v.push(egui::Shape::line(vec![pos2(h[0] as f32, h[1] as f32), b, pos2(h[2] as f32, h[3] as f32)], s));
                }
                v
            });
        }
        "scribble" if pts.len() >= 4 => {
            let line = smooth_line(&(0..pts.len() / 2).map(at).collect::<Vec<_>>());
            draw(&|s| vec![egui::Shape::line(line.clone(), s)]);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arrow_and_a_circle_keep_their_two_ends_and_a_sketch_its_path() {
        let path = [(1.0, 2.0), (5.0, 5.0), (10.0, 20.0)];
        assert_eq!(drag_points(Kind::Arrow, &path, 1.0), vec![1.0, 2.0, 10.0, 20.0]);
        assert_eq!(drag_points(Kind::Circle, &path, 1.0), vec![1.0, 2.0, 10.0, 20.0]);
        let line: Vec<(f64, f64)> = (0..100).map(|i| (i as f64, 0.0)).collect();
        assert_eq!(drag_points(Kind::Sketch, &line, 0.5), vec![0.0, 0.0, 99.0, 0.0], "a straight line needs two points");
        assert!(drag_points(Kind::Arrow, &[], 1.0).is_empty());
    }

    #[test]
    fn a_tap_leaves_no_speck() {
        assert!(!worth_keeping(Kind::Arrow, &[5.0, 5.0, 6.0, 5.0], 6.0));
        assert!(worth_keeping(Kind::Arrow, &[5.0, 5.0, 25.0, 5.0], 6.0));
        assert!(!worth_keeping(Kind::Sketch, &[5.0, 5.0], 6.0));
        assert!(worth_keeping(Kind::Sketch, &[5.0, 5.0, 5.0, 30.0], 6.0));
    }

    #[test]
    fn a_mark_writes_down_only_what_is_not_the_default() {
        let m = make_mark("m1", Kind::Arrow, &[1.04, 2.0, 3.0, 4.0], DEFAULT_COLOUR, false, 3);
        assert_eq!(m, json!({"id": "m1", "kind": "arrow", "pts": [1.0, 2.0, 3.0, 4.0]}));
        let m = make_mark("m2", Kind::Sketch, &[0.0, 0.0, 9.0, 9.0], "#3b82f6", true, 4);
        assert_eq!(m, json!({"id": "m2", "kind": "scribble", "pts": [0.0, 0.0, 9.0, 9.0], "color": "#3b82f6", "pin": "frame", "frame": 4}));
    }

    #[test]
    fn what_a_reviewer_draws_is_what_the_sharer_reads() {
        // Every kind, through the closed list the sharer reads, comes out the same.
        for (kind, pts) in [(Kind::Arrow, vec![1.0, 2.0, 30.0, 40.0]), (Kind::Circle, vec![5.0, 5.0, 50.0, 40.0]), (Kind::Sketch, vec![0.0, 0.0, 10.0, 12.0, 20.0, 5.0])] {
            let mark = make_mark("mabc", kind, &pts, "#2ec27e", true, 2);
            let wire = json!({"t": "mark", "mark": mark, "sig": "abc"});
            match fl_share::review::wire::read_from_reviewer(&wire, 0.0) {
                Some(fl_share::review::wire::FromReviewer::Item(fl_share::review::wire::ReviewItem::Mark(m))) => {
                    let nums = |v: &Value| v["pts"].as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect::<Vec<_>>();
                    assert_eq!(nums(&m.mark), nums(&mark));
                    for k in ["id", "kind", "color", "pin", "frame"] {
                        assert_eq!(m.mark[k], mark[k], "{kind:?} {k}");
                    }
                }
                other => panic!("{kind:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn the_arrow_head_opens_back_from_the_tip() {
        let [ax, ay, bx, by] = arrow_head(0.0, 0.0, 100.0, 0.0, 12.0).unwrap();
        assert!(ax < 100.0 && bx < 100.0 && ay * by < 0.0, "{ax} {ay} {bx} {by}");
        assert!(arrow_head(1.0, 1.0, 1.0, 1.0, 12.0).is_none());
    }

    #[test]
    fn a_light_pen_gets_a_dark_halo() {
        assert!(halo_for(Color32::WHITE).r() < 50, "dark behind a light pen");
        assert!(halo_for(Color32::BLACK).r() > 150, "light behind a dark pen");
    }
}
