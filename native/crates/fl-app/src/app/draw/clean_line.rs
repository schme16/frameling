//! The pencil's "Clean line" (centre-line) mode (`src/tools/cleanLine.ts`): the hand's path becomes a few smooth curves with an even width,
//! a stroked path rather than a filled outline, so Edit points can bend it later point by point.

use fl_doc::doc::uid;
use fl_doc::jv::{num, obj};
use fl_format::types::{PathPoint, SubPath};
use fl_geom::bezier::{fit_curve, path_point, rdp, sub_path, vec2, V};
use serde_json::{json, Value};
use std::collections::HashSet;

/// A turn sharper than this (degrees) between simplified pieces is kept as a corner.
const CORNER_DEG: f64 = 65.0;

fn unit(a: V, b: V) -> V {
    let l = (b.x - a.x).hypot(b.y - a.y);
    if l > 1e-9 { V { x: (b.x - a.x) / l, y: (b.y - a.y) / l } } else { V { x: 1.0, y: 0.0 } }
}

/// Evens out the hand's wobble a little: each point moves towards its neighbours. Ends stay put.
fn soften(pts: &[V]) -> Vec<V> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    pts.iter().enumerate().map(|(i, p)| if i == 0 || i == pts.len() - 1 { *p } else { V { x: (pts[i - 1].x + 2.0 * p.x + pts[i + 1].x) / 4.0, y: (pts[i - 1].y + 2.0 * p.y + pts[i + 1].y) / 4.0 } }).collect()
}

/// The hand's points as a smooth open path: softened, then fitted with as few curves as stay within `tol` document pixels, with sharp turns
/// kept as corners (`fitCleanLine`).
pub fn fit_clean_line(input: &[V], tol: f64) -> Option<SubPath> {
    let mut pts: Vec<V> = Vec::new();
    for (i, p) in input.iter().enumerate() {
        if i == 0 || (p.x - input[i - 1].x).hypot(p.y - input[i - 1].y) > 1e-6 {
            pts.push(*p);
        }
    }
    if pts.len() < 2 {
        return None;
    }
    let soft = soften(&soften(&pts));
    // Corners: where the simplified line turns sharply.
    let simple = rdp(&soft, tol * 2.0);
    let key = |p: &V| (p.x.to_bits(), p.y.to_bits());
    let mut corner_at: HashSet<(u64, u64)> = HashSet::new();
    for i in 1..simple.len().saturating_sub(1) {
        let (a, b) = (unit(simple[i - 1], simple[i]), unit(simple[i], simple[i + 1]));
        let turn = (a.x * b.x + a.y * b.y).clamp(-1.0, 1.0).acos().to_degrees();
        if turn > CORNER_DEG {
            corner_at.insert(key(&simple[i]));
        }
    }
    let mut pieces: Vec<Vec<V>> = vec![Vec::new()];
    for p in &soft {
        pieces.last_mut().expect("a piece").push(*p);
        if corner_at.contains(&key(p)) {
            pieces.push(vec![*p]);
        }
    }
    let mut points: Vec<PathPoint> = vec![path_point(soft[0].x, soft[0].y)];
    for piece in &pieces {
        if piece.len() < 2 {
            continue;
        }
        if piece.len() == 2 {
            points.push(path_point(piece[1].x, piece[1].y));
            continue;
        }
        let n = piece.len();
        let t1 = unit(piece[0], piece[2.min(n - 1)]);
        let t2 = unit(piece[n - 1], piece[n.saturating_sub(3)]);
        for c in fit_curve(piece, tol, t1, t2) {
            points.push(PathPoint { x: c[3].x, y: c[3].y, c1: Some(vec2(c[1].x, c[1].y)), c2: Some(vec2(c[2].x, c[2].y)), rest: Default::default() });
        }
    }
    (points.len() >= 2).then(|| sub_path(points, false))
}

/// How a clean line's ends are capped: round, or square for the pencil's square tip.
pub fn cap_word(square: bool) -> &'static str {
    if square { "square" } else { "round" }
}

/// How a clean line's corners are joined: round, or sharp for the pencil's square tip.
pub fn join_word(square: bool) -> &'static str {
    if square { "miter" } else { "round" }
}

/// A clean line as a shape with a new id (`cleanLineShape`).
pub fn clean_line_shape(input: &[V], color: &str, width: f64, square: bool) -> Option<Value> {
    // A lone click is a dot: a tiny line with round ends.
    let pts: Vec<V> = if input.len() == 1 { vec![input[0], V { x: input[0].x + 0.01, y: input[0].y }] } else { input.to_vec() };
    let sp = fit_clean_line(&pts, 0.5f64.max(width * 0.35))?;
    let path = super::stroke::norm(serde_json::to_value(&sp).ok()?);
    Some(obj(vec![
        ("id", json!(uid("sh"))),
        ("type", json!("path")),
        ("paths", Value::Array(vec![path])),
        ("fill", Value::Null),
        ("stroke", obj(vec![("color", json!(color)), ("width", num(width)), ("join", json!(join_word(square))), ("cap", json!(cap_word(square)))])),
        ("opacity", json!(1)),
    ]))
}

/// The preview: the straight polyline the hand made (cheap), fitted once on release.
pub fn preview_shape(points: &[V], color: &str, width: f64, square: bool) -> Option<Value> {
    if points.is_empty() {
        return None;
    }
    let mut pts: Vec<PathPoint> = points.iter().map(|p| path_point(p.x, p.y)).collect();
    if pts.len() == 1 {
        pts.push(path_point(points[0].x + 0.01, points[0].y));
    }
    let path = super::stroke::norm(serde_json::to_value(sub_path(pts, false)).ok()?);
    Some(obj(vec![
        ("id", json!("live")),
        ("type", json!("path")),
        ("paths", Value::Array(vec![path])),
        ("fill", Value::Null),
        ("stroke", obj(vec![("color", json!(color)), ("width", num(width)), ("join", json!(join_word(square))), ("cap", json!(cap_word(square)))])),
        ("opacity", json!(1)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pts(f: impl Fn(f64) -> (f64, f64), n: usize) -> Vec<V> {
        (0..=n).map(|i| f(i as f64 / n as f64)).map(|(x, y)| V { x, y }).collect()
    }

    #[test]
    fn a_wobbly_arc_becomes_a_few_smooth_curves() {
        let line = pts(|t| (t * 200.0, 40.0 * (t * std::f64::consts::PI).sin() + (t * 90.0).sin() * 0.6), 120);
        let sp = fit_clean_line(&line, 1.0).unwrap();
        let n = fl_geom::bezier::sp_points(&sp).len();
        assert!(!sp.closed && (2..=8).contains(&n), "{n} points");
        let last = fl_geom::bezier::sp_points(&sp).last().unwrap();
        assert!((last.x - 200.0).abs() < 1.0, "it ends where the hand did");
    }

    #[test]
    fn a_sharp_turn_stays_a_corner() {
        let mut line = pts(|t| (t * 100.0, 0.0), 40);
        line.extend(pts(|t| (100.0, t * 100.0), 40));
        let sp = fit_clean_line(&line, 1.0).unwrap();
        let p = fl_geom::bezier::sp_points(&sp);
        assert!(p.iter().any(|q| (q.x - 100.0).abs() < 8.0 && q.y.abs() < 8.0), "a point stays near the corner: {:?}", p.iter().map(|q| (q.x, q.y)).collect::<Vec<_>>());
    }

    #[test]
    fn a_click_is_a_dot_and_a_line_has_its_width_and_round_ends() {
        let dot = clean_line_shape(&[V { x: 10.0, y: 10.0 }], "#000000", 4.0, false).unwrap();
        assert_eq!((dot["type"].as_str(), dot["stroke"]["cap"].as_str(), dot["stroke"]["width"].as_f64()), (Some("path"), Some("round"), Some(4.0)));
        assert!(clean_line_shape(&[], "#000", 2.0, false).is_none());
    }

    #[test]
    fn a_square_tip_gives_a_clean_line_square_ends_and_sharp_corners() {
        let line = [V { x: 0.0, y: 0.0 }, V { x: 40.0, y: 0.0 }];
        let sq = clean_line_shape(&line, "#000000", 4.0, true).unwrap();
        assert_eq!((sq["stroke"]["cap"].as_str(), sq["stroke"]["join"].as_str()), (Some("square"), Some("miter")));
        let dot = preview_shape(&[V { x: 3.0, y: 3.0 }], "#000000", 4.0, true).unwrap();
        assert_eq!((dot["stroke"]["cap"].as_str(), dot["stroke"]["join"].as_str()), (Some("square"), Some("miter")));
    }
}
