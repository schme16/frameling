//! Is a point on a shape (`hitShape`, `src/canvas/geometry.ts`), for the eraser that takes whole lines. Brush strokes, fills and
//! paths are told; the other kinds of shape (symbols, text, emitters) are not hit yet, so the eraser leaves them be.

use fl_format::types::{Shape, SubPath};
use fl_geom::hit::flatten_sub_path;
use fl_geom::outline::{stroke_outline, stroke_point_list};

type Ring = Vec<[f64; 2]>;

fn ring_of(sp: &SubPath) -> Ring {
    flatten_sub_path(sp).chunks_exact(2).map(|c| [c[0], c[1]]).collect()
}

fn dist_to_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 != 0.0 { (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (px - (ax + t * dx)).hypot(py - (ay + t * dy))
}

/// Distance from a point to a polyline (or to the closed loop of it).
pub fn dist_to_polyline(pts: &[[f64; 2]], x: f64, y: f64, closed: bool) -> f64 {
    let n = pts.len();
    match n {
        0 => return f64::INFINITY,
        1 => return (x - pts[0][0]).hypot(y - pts[0][1]),
        _ => {}
    }
    let last = if closed { n } else { n - 1 };
    (0..last).map(|i| {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        dist_to_segment(x, y, a[0], a[1], b[0], b[1])
    }).fold(f64::INFINITY, f64::min)
}

/// Even-odd containment across any number of rings (so holes work).
pub fn point_in_rings(rings: &[&[[f64; 2]]], x: f64, y: f64) -> bool {
    let mut inside = false;
    for ring in rings {
        let n = ring.len();
        let mut j = n.wrapping_sub(1);
        for i in 0..n {
            let (a, b) = (ring[i], ring[j]);
            if (a[1] > y) != (b[1] > y) && x < ((b[0] - a[0]) * (y - a[1])) / (b[1] - a[1]) + a[0] {
                inside = !inside;
            }
            j = i;
        }
    }
    inside
}

fn bounds(pts: &[[f64; 2]]) -> Option<(f64, f64, f64, f64)> {
    let first = pts.first()?;
    Some(pts.iter().fold((first[0], first[1], first[0], first[1]), |b, p| (b.0.min(p[0]), b.1.min(p[1]), b.2.max(p[0]), b.3.max(p[1]))))
}

/// Is the point on the shape? `tol` is how far off still counts, in document pixels. Unfilled outlines only hit on their line.
pub fn hit_shape(s: &Shape, x: f64, y: f64, tol: f64) -> bool {
    match s {
        Shape::Stroke(st) => {
            let o = stroke_outline(st);
            let pts: Ring = stroke_point_list(&st.points).iter().map(|p| [p.x, p.y]).collect();
            let b = bounds(&o).or_else(|| bounds(&pts).map(|b| (b.0 - st.brush.size / 2.0, b.1 - st.brush.size / 2.0, b.2 + st.brush.size / 2.0, b.3 + st.brush.size / 2.0)));
            let Some(b) = b else { return false };
            if !(x >= b.0 - tol && x <= b.2 + tol && y >= b.1 - tol && y <= b.3 + tol) {
                return false;
            }
            if o.len() > 2 && point_in_rings(&[&o], x, y) {
                return true;
            }
            if !o.is_empty() {
                return dist_to_polyline(&o, x, y, true) <= tol;
            }
            dist_to_polyline(&pts, x, y, false) <= tol + st.brush.size / 2.0
        }
        Shape::Fill(f) => hit_rings(&f.paths, true, 0.0, x, y, tol),
        Shape::Path(p) => hit_rings(&p.paths, p.fill.is_some(), p.stroke.as_ref().map_or(0.0, |s| s.width / 2.0), x, y, tol),
        _ => false,
    }
}

fn hit_rings(paths: &[SubPath], filled: bool, half: f64, x: f64, y: f64, tol: f64) -> bool {
    let rings: Vec<(Ring, bool)> = paths.iter().map(|p| (ring_of(p), p.closed)).collect();
    let all: Ring = rings.iter().flat_map(|r| r.0.iter().copied()).collect();
    let Some(b) = bounds(&all) else { return false };
    let g = half + tol;
    if !(x >= b.0 - g && x <= b.2 + g && y >= b.1 - g && y <= b.3 + g) {
        return false;
    }
    if filled {
        let refs: Vec<&[[f64; 2]]> = rings.iter().map(|r| r.0.as_slice()).collect();
        if point_in_rings(&refs, x, y) {
            return true;
        }
    }
    rings.iter().any(|(pts, closed)| dist_to_polyline(pts, x, y, *closed) <= g)
}
