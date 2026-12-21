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
    outlines_where(shape, &|_| true)
}

/// The same, one set for each colour the words are drawn in, in the order they first come: None is the text's own colour.
pub fn text_outlines_by_colour(shape: &Value) -> Vec<(Option<String>, Vec<Value>)> {
    let mut colours: Vec<Option<String>> = Vec::new();
    for p in pieces(shape) {
        if !colours.contains(&p.color) {
            colours.push(p.color);
        }
    }
    colours.into_iter().map(|c| { let o = outlines_where(shape, &|p| p.color == c); (c, o) }).filter(|(_, o)| !o.is_empty()).collect()
}

fn outlines_where(shape: &Value, keep: &dyn Fn(&crate::draw::Piece) -> bool) -> Vec<Value> {
    let m = kurbo::Affine::new(text_matrix(shape));
    let mut outer: Vec<MultiPolygon> = Vec::new();
    let mut holes: Vec<MultiPolygon> = Vec::new();
    for p in pieces(shape) {
        if p.alpha < 0.5 || !keep(&p) {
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

/// The text as shapes: its letters as a fill, and an outlined text's outline as a stroke-only line under them, the two grouped,
/// so it looks the same and the outline can still be changed. Ids are made by `new_id`.
pub fn text_to_shapes(shape: &Value, new_id: &mut dyn FnMut(&str) -> String) -> Vec<Value> {
    let by_colour = text_outlines_by_colour(shape);
    if by_colour.len() > 1 {
        return coloured_shapes(shape, by_colour, new_id);
    }
    let letters_id = new_id("sh");
    let Some(mut letters) = text_to_fill(shape, &letters_id) else { return Vec::new() };
    let Some((ow, oc)) = crate::draw::outline_of(shape) else { return vec![letters] };
    // The outline is in the text's own units; the traced letters have its transform in them, so it grows with the text.
    let [a, b, c, d, ..] = text_matrix(shape);
    let ow = ow * (a * d - b * c).abs().sqrt();
    let group = shape.get("group").and_then(Value::as_str).map(String::from).unwrap_or_else(|| new_id("g"));
    letters["group"] = json!(group);
    let edge = json!({
        "id": new_id("sh"), "type": "path", "group": group, "paths": letters["paths"].clone(), "fill": null,
        "stroke": {"color": oc, "width": ow * 2.0, "join": "round", "cap": "round"},
        "opacity": letters["opacity"].clone(),
    });
    vec![edge, letters]
}

/// Text whose words have colours of their own: a fill for each colour, grouped, over the outline when it has one.
fn coloured_shapes(shape: &Value, by_colour: Vec<(Option<String>, Vec<Value>)>, new_id: &mut dyn FnMut(&str) -> String) -> Vec<Value> {
    let group = shape.get("group").and_then(Value::as_str).map(String::from).unwrap_or_else(|| new_id("g"));
    let own = shape.get("color").cloned().unwrap_or(json!("#000000"));
    let opacity = shape.get("opacity").cloned().unwrap_or(json!(1));
    let mut out = Vec::new();
    if let Some((ow, oc)) = crate::draw::outline_of(shape) {
        let [a, b, c, d, ..] = text_matrix(shape);
        let ow = ow * (a * d - b * c).abs().sqrt();
        out.push(json!({
            "id": new_id("sh"), "type": "path", "group": group, "paths": text_outlines(shape), "fill": null,
            "stroke": {"color": oc, "width": ow * 2.0, "join": "round", "cap": "round"}, "opacity": opacity,
        }));
    }
    for (c, paths) in by_colour {
        let color = c.map_or_else(|| own.clone(), Value::String);
        out.push(json!({ "id": new_id("sh"), "type": "fill", "group": group, "paths": paths, "color": color, "opacity": opacity }));
    }
    out
}

#[cfg(test)]
mod outline_shapes_tests {
    use super::*;

    fn text(extra: Value) -> Value {
        let mut t = json!({"id": "t", "type": "text", "text": "Ho", "font": "Nunito", "size": 40, "weight": 700, "align": "left", "color": "#ff0000", "opacity": 1,
            "transform": {"x": 10, "y": 80, "rotation": 0, "scaleX": 2, "scaleY": 2, "skew": 0}});
        for (k, v) in extra.as_object().unwrap() {
            t[k] = v.clone();
        }
        t
    }

    #[test]
    fn an_outlined_text_becomes_its_outline_under_its_letters_grouped() {
        let mut n = 0;
        let mut id = |p: &str| {
            n += 1;
            format!("{p}{n}")
        };
        let plain = text_to_shapes(&text(json!({})), &mut id);
        if plain.is_empty() {
            panic!("Nunito should trace");
        }
        assert_eq!(plain.len(), 1, "no outline, just the letters");
        let made = text_to_shapes(&text(json!({"outlineWidth": 3, "outlineColor": "#00ff00"})), &mut id);
        assert_eq!(made.len(), 2);
        let (edge, letters) = (&made[0], &made[1]);
        assert_eq!((edge["type"].as_str(), letters["type"].as_str()), (Some("path"), Some("fill")));
        assert!(edge["fill"].is_null());
        assert_eq!(edge["stroke"]["color"].as_str(), Some("#00ff00"));
        assert!((edge["stroke"]["width"].as_f64().unwrap() - 12.0).abs() < 1e-9, "3 each side, doubled by the text's 2x size");
        assert_eq!(edge["group"], letters["group"]);
        assert!(edge["group"].is_string());
        assert_eq!(edge["paths"], letters["paths"]);
    }
}
