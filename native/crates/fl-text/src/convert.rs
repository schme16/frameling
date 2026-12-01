//! Text to shapes (`src/text/convert.ts`): the letters as a filled shape that can be reshaped, merged and exported anywhere. Today's
//! code draws the text big and traces it; here the letters' own outlines are used, with overlapping parts joined (a variable font's
//! letters are drawn from overlapping pieces that the shape's even-odd fill would otherwise punch holes in).

use fl_geom::boolean::{geom_to_sub_paths, SubPathOptions};
use fl_geom::clip::{difference, multi, union, MultiPolygon, Ring};
use kurbo::{flatten, BezPath, PathEl};
use serde_json::{json, Value};

use crate::draw::{pieces, text_matrix};

/// A path as rings of points, flattened closely.
fn rings(path: &BezPath) -> Vec<Ring> {
    let mut out: Vec<Ring> = Vec::new();
    let mut cur: Ring = Vec::new();
    flatten(path.elements().iter().copied(), 0.03, |el| match el {
        PathEl::MoveTo(p) => {
            if cur.len() > 2 {
                out.push(std::mem::take(&mut cur));
            }
            cur = vec![[p.x, p.y]];
        }
        PathEl::LineTo(p) => cur.push([p.x, p.y]),
        PathEl::ClosePath => {
            if cur.len() > 2 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
        }
        _ => {}
    });
    if cur.len() > 2 {
        out.push(cur);
    }
    for r in &mut out {
        let first = r[0];
        r.push(first);
    }
    out
}

/// Where two segments cross inside both (not at an end).
fn crossing(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Option<[f64; 2]> {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let (q, e) = ([c[0] - a[0], c[1] - a[1]], 1e-9);
    let t = (q[0] * s[1] - q[1] * s[0]) / den;
    let u = (q[0] * r[1] - q[1] * r[0]) / den;
    (t > e && t < 1.0 - e && u > e && u < 1.0 - e).then(|| [a[0] + t * r[0], a[1] + t * r[1]])
}

/// A contour that crosses itself, cut into simple loops at the crossings: each loop turns its own way, which the font's non-zero
/// fill counts but a polygon clip would not (Nunito Bold's A has a counter whose corners cross, and the crossing corners are filled).
fn split_loops(mut pts: Vec<[f64; 2]>, out: &mut Vec<Ring>, budget: &mut u32) {
    if pts.last() == pts.first() && pts.len() > 1 {
        pts.pop();
    }
    let n = pts.len();
    if *budget > 0 {
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            for j in i + 2..n {
                if i == 0 && j == n - 1 {
                    continue;
                }
                let Some(x) = crossing(a, b, pts[j], pts[(j + 1) % n]) else { continue };
                *budget -= 1;
                let mut inner = vec![x];
                inner.extend_from_slice(&pts[i + 1..=j]);
                let mut rest = pts[..=i].to_vec();
                rest.push(x);
                rest.extend_from_slice(&pts[j + 1..]);
                split_loops(inner, out, budget);
                split_loops(rest, out, budget);
                return;
            }
        }
    }
    if n > 2 {
        let first = pts[0];
        pts.push(first);
        out.push(pts);
    }
}

fn signed_area(r: &Ring) -> f64 {
    let mut a = 0.0;
    for w in r.windows(2) {
        a += w[0][0] * w[1][1] - w[1][0] * w[0][1];
    }
    a / 2.0
}

/// The letters of a text shape as outlines in the stage's space: curves back in, overlaps joined, holes kept.
pub fn text_outlines(shape: &Value) -> Vec<Value> {
    let m = kurbo::Affine::new(text_matrix(shape));
    let mut outer: Vec<MultiPolygon> = Vec::new();
    let mut holes: Vec<MultiPolygon> = Vec::new();
    for p in pieces(shape) {
        if p.alpha < 0.5 {
            continue;
        }
        let path = m * &p.path;
        let rs: Vec<Ring> = rings(&path).into_iter().flat_map(|r| { let mut o = Vec::new(); split_loops(r, &mut o, &mut 64); o }).collect();
        // The fill rule of a font's outlines is non-zero: the contours that turn the way most of the area does are the letters, the others holes.
        let total: f64 = rs.iter().map(signed_area).sum();
        for r in rs {
            let a = signed_area(&r);
            if a.abs() < 1e-6 {
                continue;
            }
            if (a > 0.0) == (total >= 0.0) {
                outer.push(multi(vec![r]));
            } else {
                holes.push(multi(vec![r]));
            }
        }
    }
    let Some(first) = outer.first().cloned() else { return Vec::new() };
    let Ok(mut shape_geom) = union(&first, &outer[1..]) else { return Vec::new() };
    if let Some(h0) = holes.first().cloned() {
        if let Ok(h) = union(&h0, &holes[1..]) {
            if let Ok(cut) = difference(&shape_geom, &[h]) {
                shape_geom = cut;
            }
        }
    }
    geom_to_sub_paths(&shape_geom, &SubPathOptions { min_area: Some(0.5), ..Default::default() }).iter().filter_map(|sp| serde_json::to_value(sp).ok()).collect()
}

/// A fill shape with the text's outlines, colour and opacity (None when there is nothing to trace).
pub fn text_to_fill(shape: &Value, id: &str) -> Option<Value> {
    let paths = text_outlines(shape);
    if paths.is_empty() {
        return None;
    }
    let mut out = json!({ "id": id, "type": "fill", "paths": paths, "color": shape.get("color").cloned().unwrap_or(json!("#000000")), "opacity": shape.get("opacity").cloned().unwrap_or(json!(1)) });
    if let Some(g) = shape.get("group").filter(|g| g.is_string()) {
        out["group"] = g.clone();
    }
    Some(out)
}
