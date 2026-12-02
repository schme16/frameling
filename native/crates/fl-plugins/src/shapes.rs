//! A plugin's own kind of shape (`src/plugins/shapes.ts`, `shapeInfo.ts`, `shapeProps.ts`, and the part of `drawlist.ts` that turns a draw list
//! into ordinary shapes). Frameling keeps it as ordinary vector shapes, so every tool, renderer and exporter works on it and a file opens fine
//! without the plugin, tied together with one group id. What the plugin needs to draw it again goes in each shape's `ext` bag. Pure: it works on
//! the document a store update hands over.

use fl_doc::draft::Draft;
use fl_doc::path;
use fl_doc::shape_geom::{shapes_bounds, transform_shapes};
use fl_doc::shape_kinds::ShapeKinds;
use fl_geom::matrix::{multiply, Matrix};
use serde_json::{json, Map, Value};

const KAPPA: f64 = 0.5522847498307936;

/// Makes the ids new shapes get: `ids("sh")` for a shape, `ids("pi")` for a whole plugin shape.
pub type Ids<'a> = &'a mut dyn FnMut(&str) -> String;
/// The proper name of a font when it is available here, otherwise None (`knownFont`).
pub type KnownFont<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The `ext` key a plugin's shapes keep their data under.
pub fn ext_key_of(plugin_id: &str) -> String {
    format!("plugin.{plugin_id}")
}

/// What a plugin shape part says about itself, if it is one of this plugin's.
pub fn info_of<'a>(shape: &'a Value, plugin_id: &str) -> Option<&'a Map<String, Value>> {
    let o = shape.get("ext")?.get(ext_key_of(plugin_id))?.as_object()?;
    (o.get("kind").is_some_and(Value::is_string) && o.get("inst").is_some_and(Value::is_string)).then_some(o)
}

fn inst_of<'a>(info: &'a Map<String, Value>) -> &'a str {
    info.get("inst").and_then(Value::as_str).unwrap_or("")
}

fn part_of(info: &Map<String, Value>) -> f64 {
    info.get("part").and_then(Value::as_f64).unwrap_or(0.0)
}

fn num(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

type P = (f64, f64);

/// Every anchor point of the parts, in order (curve handles ride along with them and are not needed).
pub fn anchors_of(parts: &[Value]) -> Vec<P> {
    let mut out = Vec::new();
    for s in parts {
        if s.get("type").and_then(Value::as_str) != Some("path") {
            continue;
        }
        for sp in s.get("paths").and_then(Value::as_array).into_iter().flatten() {
            for p in sp.get("points").and_then(Value::as_array).into_iter().flatten() {
                out.push((num(p, "x"), num(p, "y")));
            }
        }
    }
    out
}

/// Remembers three anchors far apart from each other (two, or one, when the drawing has no more room than that).
pub fn pick_ref(anchors: &[P]) -> Value {
    let n = anchors.len();
    if n == 0 {
        return json!({ "n": n, "pts": [] });
    }
    let at = |i: usize| json!([i, anchors[i].0, anchors[i].1]);
    let (mut b, mut far) = (0usize, 0.0f64);
    for i in 1..n {
        let d = (anchors[i].0 - anchors[0].0).hypot(anchors[i].1 - anchors[0].1);
        if d > far {
            far = d;
            b = i;
        }
    }
    if far < 1e-6 {
        return json!({ "n": n, "pts": [at(0)] });
    }
    let (mut c, mut area) = (-1i64, 0.0f64);
    for i in 0..n {
        let cr = ((anchors[b].0 - anchors[0].0) * (anchors[i].1 - anchors[0].1) - (anchors[b].1 - anchors[0].1) * (anchors[i].0 - anchors[0].0)).abs();
        if cr > area {
            area = cr;
            c = i as i64;
        }
    }
    // Nearly in a line: two points still give position, size and turn.
    if area > far * far * 1e-4 && c >= 0 { json!({ "n": n, "pts": [at(0), at(b), at(c as usize)] }) } else { json!({ "n": n, "pts": [at(0), at(b)] }) }
}

/// A remembered reference that makes sense: a whole count and one to three `[index, x, y]` triples of finite numbers.
pub fn valid_ref(r: Option<&Value>) -> bool {
    let Some(r) = r.and_then(Value::as_object) else { return false };
    let n_ok = r.get("n").and_then(Value::as_f64).is_some_and(|n| n.fract() == 0.0);
    let Some(pts) = r.get("pts").and_then(Value::as_array) else { return false };
    n_ok && (1..=3).contains(&pts.len()) && pts.iter().all(|p| p.as_array().is_some_and(|a| a.len() == 3 && a.iter().all(|v| v.as_f64().is_some_and(f64::is_finite))))
}

/// Six finite numbers.
pub fn valid_matrix(m: Option<&Value>) -> Option<Matrix> {
    let a = m?.as_array()?;
    if a.len() != 6 {
        return None;
    }
    let mut out = [0.0; 6];
    for (i, v) in a.iter().enumerate() {
        out[i] = v.as_f64().filter(|x| x.is_finite())?;
    }
    Some(out)
}

/// The move, scale, turn or flip that took the anchors from where they were drawn to where they are now: found from the remembered points.
/// None when the parts were edited point by point (the count changed) or the numbers don't make sense.
pub fn refit(r: &Value, now: &[P]) -> Option<Matrix> {
    let n = r.get("n")?.as_f64()? as usize;
    let pts = r.get("pts")?.as_array()?;
    let idx = |p: &Value| p.get(0).and_then(Value::as_f64).unwrap_or(0.0);
    if now.len() != n || pts.iter().any(|p| idx(p) >= now.len() as f64) {
        return None;
    }
    let from: Vec<P> = pts.iter().map(|p| (p.get(1).and_then(Value::as_f64).unwrap_or(0.0), p.get(2).and_then(Value::as_f64).unwrap_or(0.0))).collect();
    let to: Vec<P> = pts.iter().map(|p| now[idx(p) as usize]).collect();
    if from.len() == 1 {
        return Some([1.0, 0.0, 0.0, 1.0, to[0].0 - from[0].0, to[0].1 - from[0].1]);
    }
    if from.len() == 2 {
        // Position, size and turn (no stretching): a complex multiplication.
        let (dx, dy) = (from[1].0 - from[0].0, from[1].1 - from[0].1);
        let k = dx * dx + dy * dy;
        let (ex, ey) = (to[1].0 - to[0].0, to[1].1 - to[0].1);
        let a = (ex * dx + ey * dy) / k;
        let b = (ey * dx - ex * dy) / k;
        return Some([a, b, -b, a, to[0].0 - (a * from[0].0 - b * from[0].1), to[0].1 - (b * from[0].0 + a * from[0].1)]);
    }
    // Three points: any move, scale, turn, stretch, slant or flip. Solve x' = a x + c y + e and y' = b x + d y + f.
    let (p0, p1, p2) = (from[0], from[1], from[2]);
    let det = p0.0 * (p1.1 - p2.1) - p0.1 * (p1.0 - p2.0) + (p1.0 * p2.1 - p2.0 * p1.1);
    if det.abs() < 1e-9 {
        return None;
    }
    let solve = |v0: f64, v1: f64, v2: f64| -> (f64, f64, f64) {
        (
            (v0 * (p1.1 - p2.1) + v1 * (p2.1 - p0.1) + v2 * (p0.1 - p1.1)) / det,
            (v0 * (p2.0 - p1.0) + v1 * (p0.0 - p2.0) + v2 * (p1.0 - p0.0)) / det,
            (v0 * (p1.0 * p2.1 - p2.0 * p1.1) + v1 * (p2.0 * p0.1 - p0.0 * p2.1) + v2 * (p0.0 * p1.1 - p1.0 * p0.1)) / det,
        )
    };
    let (a, c, e) = solve(to[0].0, to[1].0, to[2].0);
    let (b, d, f) = solve(to[0].1, to[1].1, to[2].1);
    Some([a, b, c, d, e, f])
}

// ---------------------------------------------------------------- a draw list as ordinary shapes

fn pt(x: f64, y: f64) -> Value {
    json!({ "x": x, "y": y })
}

fn pt_c(x: f64, y: f64, c1: (f64, f64), c2: (f64, f64)) -> Value {
    json!({ "x": x, "y": y, "c1": pt(c1.0, c1.1), "c2": pt(c2.0, c2.1) })
}

fn rect_path(x: f64, y: f64, w: f64, h: f64, radius: f64) -> Value {
    let (rx, ry, rw, rh) = (x.min(x + w), y.min(y + h), w.abs(), h.abs());
    let r = radius.min(rw / 2.0).min(rh / 2.0).max(0.0);
    if r < 0.01 {
        return json!({ "closed": true, "points": [pt(rx, ry), pt(rx + rw, ry), pt(rx + rw, ry + rh), pt(rx, ry + rh)] });
    }
    let k = KAPPA * r;
    json!({ "closed": true, "points": [
        pt_c(rx + r, ry, (rx, ry + r - k), (rx + r - k, ry)),
        pt(rx + rw - r, ry),
        pt_c(rx + rw, ry + r, (rx + rw - r + k, ry), (rx + rw, ry + r - k)),
        pt(rx + rw, ry + rh - r),
        pt_c(rx + rw - r, ry + rh, (rx + rw, ry + rh - r + k), (rx + rw - r + k, ry + rh)),
        pt(rx + r, ry + rh),
        pt_c(rx, ry + rh - r, (rx + r - k, ry + rh), (rx, ry + rh - r + k)),
        pt(rx, ry + r),
    ] })
}

fn ellipse_path(cx: f64, cy: f64, rx: f64, ry: f64) -> Value {
    let (kx, ky) = (KAPPA * rx, KAPPA * ry);
    json!({ "closed": true, "points": [
        pt_c(cx + rx, cy, (cx + kx, cy - ry), (cx + rx, cy - ky)),
        pt_c(cx, cy + ry, (cx + rx, cy + ky), (cx + kx, cy + ry)),
        pt_c(cx - rx, cy, (cx - kx, cy + ry), (cx - rx, cy + ky)),
        pt_c(cx, cy - ry, (cx - rx, cy - ky), (cx - kx, cy - ry)),
    ] })
}

fn commands_to_sub_paths(d: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let mut cur: Option<(bool, Vec<Value>)> = None;
    let mut at = (0.0, 0.0);
    let flush = |cur: &mut Option<(bool, Vec<Value>)>, out: &mut Vec<Value>| {
        if let Some((closed, points)) = cur.take() {
            if points.len() > 1 {
                out.push(json!({ "closed": closed, "points": points }));
            }
        }
    };
    for c in d {
        let a = c.as_array().cloned().unwrap_or_default();
        let n = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(0.0);
        match a.first().and_then(Value::as_str).unwrap_or("") {
            "M" => {
                flush(&mut cur, &mut out);
                at = (n(1), n(2));
                cur = Some((false, vec![pt(at.0, at.1)]));
            }
            _ if cur.is_none() => continue,
            "L" => {
                at = (n(1), n(2));
                cur.as_mut().unwrap().1.push(pt(at.0, at.1));
            }
            "C" => {
                cur.as_mut().unwrap().1.push(pt_c(n(5), n(6), (n(1), n(2)), (n(3), n(4))));
                at = (n(5), n(6));
            }
            "Q" => {
                // A quadratic as the equal cubic.
                let c1 = (at.0 + (2.0 / 3.0) * (n(1) - at.0), at.1 + (2.0 / 3.0) * (n(2) - at.1));
                let c2 = (n(3) + (2.0 / 3.0) * (n(1) - n(3)), n(4) + (2.0 / 3.0) * (n(2) - n(4)));
                cur.as_mut().unwrap().1.push(pt_c(n(3), n(4), c1, c2));
                at = (n(3), n(4));
            }
            _ => cur.as_mut().unwrap().0 = true,
        }
    }
    flush(&mut cur, &mut out);
    out
}

fn sub_paths_of(item: &Value) -> Vec<Value> {
    let f = |k: &str| num(item, k);
    match item.get("type").and_then(Value::as_str).unwrap_or("") {
        "line" => vec![json!({ "closed": false, "points": [pt(f("x1"), f("y1")), pt(f("x2"), f("y2"))] })],
        "rect" => vec![rect_path(f("x"), f("y"), f("w"), f("h"), f("r"))],
        "ellipse" => {
            if f("rx") > 0.0 && f("ry") > 0.0 { vec![ellipse_path(f("cx"), f("cy"), f("rx"), f("ry"))] } else { vec![] }
        }
        t @ ("polygon" | "polyline") => {
            let points: Vec<Value> = item.get("points").and_then(Value::as_array).into_iter().flatten().map(|p| pt(p.get(0).and_then(Value::as_f64).unwrap_or(0.0), p.get(1).and_then(Value::as_f64).unwrap_or(0.0))).collect();
            vec![json!({ "closed": t == "polygon", "points": points })]
        }
        "path" => commands_to_sub_paths(item.get("d").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])),
        _ => vec![],
    }
}

/// A text shape (`newTextShape`): what a text item of a draw list becomes.
fn text_shape(id: String, at: (f64, f64), patch: Vec<(&str, Value)>) -> Value {
    let mut o = Map::new();
    o.insert("id".into(), json!(id));
    o.insert("type".into(), json!("text"));
    for (k, v) in [("text", json!("")), ("font", json!("Nunito")), ("size", json!(48)), ("weight", json!(700)), ("color", json!("#2b2d42")), ("align", json!("left")), ("lineHeight", json!(1.2)), ("letterSpacing", json!(0)), ("opacity", json!(1))] {
        o.insert(k.into(), v);
    }
    o.insert("transform".into(), json!({ "x": at.0, "y": at.1, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0 }));
    for (k, v) in patch {
        o.insert(k.into(), v);
    }
    Value::Object(o)
}

/// The draw list as ordinary shapes: a path for each item that has an outline or an inside, and a text shape for each text item (in the font
/// asked for when it is installed here, else Nunito). Handles are for tool previews and are left out.
pub fn draw_list_to_shapes(list: &[Value], known_font: KnownFont, new_id: &mut dyn FnMut() -> String) -> Vec<Value> {
    let mut shapes = Vec::new();
    for item in list {
        let s = |k: &str| item.get(k).and_then(Value::as_str);
        let n = |k: &str| item.get(k).and_then(Value::as_f64);
        if s("type") == Some("text") {
            let text = s("text").unwrap_or("");
            if text.trim().is_empty() {
                continue;
            }
            let font = s("font").and_then(known_font).unwrap_or_else(|| "Nunito".into());
            let mut patch: Vec<(&str, Value)> = vec![("text", json!(text)), ("font", json!(font)), ("size", json!(n("size").unwrap_or(16.0))), ("weight", json!(n("weight").unwrap_or(400.0)))];
            if item.get("italic").is_some_and(|v| crate::js::js_truthy(Some(v))) {
                patch.push(("italic", json!(true)));
            }
            patch.push(("color", json!(s("fill").or_else(|| s("stroke")).unwrap_or("#000000"))));
            patch.push(("align", json!(s("align").unwrap_or("left"))));
            patch.push(("opacity", json!(n("opacity").unwrap_or(1.0))));
            shapes.push(text_shape(new_id(), (num(item, "x"), num(item, "y")), patch));
            continue;
        }
        let paths = sub_paths_of(item);
        if paths.is_empty() {
            continue;
        }
        let open = matches!(s("type"), Some("line" | "polyline"));
        let fill = if open { None } else { s("fill") };
        let stroke = s("stroke").or(if fill.is_some() { None } else { Some("#000000") });
        shapes.push(json!({
            "id": new_id(),
            "type": "path",
            "paths": paths,
            "fill": fill,
            "stroke": stroke.map(|c| json!({ "color": c, "width": n("width").unwrap_or(1.0), "join": s("join").unwrap_or("round"), "cap": s("cap").unwrap_or("round") })),
            "opacity": n("opacity").unwrap_or(1.0),
        }));
    }
    shapes
}

/// A stand-in for a shape whose drawing is not there (a faint box with a cross), so it can still be seen and moved.
pub fn placeholder_shapes(x: f64, y: f64, w: f64, h: f64, new_id: &mut dyn FnMut() -> String) -> Vec<Value> {
    let stroke = json!({ "color": "#8a8f98", "width": 1, "join": "round", "cap": "round" });
    vec![
        json!({ "id": new_id(), "type": "path", "paths": [rect_path(x, y, w, h, 0.0)], "fill": null, "stroke": stroke, "opacity": 0.8 }),
        json!({ "id": new_id(), "type": "path", "paths": [
            { "closed": false, "points": [pt(x, y), pt(x + w, y + h)] },
            { "closed": false, "points": [pt(x + w, y), pt(x, y + h)] },
        ], "fill": null, "stroke": stroke, "opacity": 0.8 }),
    ]
}

// ---------------------------------------------------------------- adding and drawing again

/// What the parts are placed by.
enum Place {
    At(f64, f64),
    Centre(f64, f64),
    Matrix(Matrix),
}

pub struct Cx<'a> {
    pub kinds: &'a ShapeKinds,
    pub known_font: KnownFont<'a>,
    pub ids: Ids<'a>,
}

/// The parts of a drawn shape, with each one's data and the group tie, placed so the whole is centred on a point (or starts at `at`).
#[allow(clippy::too_many_arguments)]
fn build(doc: &Value, cx: &mut Cx, plugin_id: &str, kind: &str, props: &Map<String, Value>, inst: &str, list: &[Value], place: Place) -> Vec<Value> {
    let group = format!("pg-{inst}");
    let mut sh = || (cx.ids)("sh");
    let mut parts = draw_list_to_shapes(list, cx.known_font, &mut sh);
    let placeholder = parts.is_empty();
    if placeholder {
        parts = placeholder_shapes(0.0, 0.0, 48.0, 48.0, &mut sh);
    }
    let bbox = shapes_bounds(doc, cx.kinds, &parts);
    let m: Matrix = match place {
        Place::Matrix(m) => m,
        Place::At(x, y) => [1.0, 0.0, 0.0, 1.0, x, y],
        Place::Centre(x, y) => [1.0, 0.0, 0.0, 1.0, x - bbox.as_ref().map_or(0.0, |b| b.x + b.w / 2.0), y - bbox.as_ref().map_or(0.0, |b| b.y + b.h / 2.0)],
    };
    let parts = transform_shapes(doc, cx.kinds, &parts, &m);
    let rf = pick_ref(&anchors_of(&parts));
    parts
        .into_iter()
        .enumerate()
        .map(|(i, mut s)| {
            let mut info = Map::new();
            info.insert("kind".into(), json!(kind));
            info.insert("inst".into(), json!(inst));
            info.insert("part".into(), json!(i));
            if i == 0 {
                info.insert("props".into(), Value::Object(props.clone()));
                info.insert("m".into(), json!(m));
                info.insert("ref".into(), rf.clone());
            }
            if placeholder {
                info.insert("placeholder".into(), json!(true));
            }
            if let Some(o) = s.as_object_mut() {
                o.insert("group".into(), json!(group));
                let mut ext = o.get("ext").and_then(Value::as_object).cloned().unwrap_or_default();
                ext.insert(ext_key_of(plugin_id), Value::Object(info));
                o.insert("ext".into(), Value::Object(ext));
            }
            s
        })
        .collect()
}

fn vector_check(doc: &Value, id: Option<&str>) -> Result<String, String> {
    let id = id.ok_or("Pick a layer with vector drawing on it first.")?;
    match fl_format::packed::drawing(doc, id) {
        Some(d) if d.get("kind").and_then(Value::as_str) == Some("vector") => Ok(id.to_string()),
        _ => Err("Pick a layer with vector drawing on it first.".into()),
    }
}

pub struct AddShape<'a> {
    pub drawing_id: Option<&'a str>,
    pub plugin_id: &'a str,
    pub kind: &'a str,
    pub props: &'a Map<String, Value>,
    pub list: &'a [Value],
    pub at: (f64, f64),
}

/// What adding or drawing again came to: the shape's instance id, the ids of its parts, and (for a redraw) the ids that were replaced.
#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    pub inst: String,
    pub ids: Vec<String>,
    pub replaced: Vec<String>,
}

/// Adds a new shape of a plugin's kind to a drawing, at a place.
pub fn add_plugin_shape(d: &mut Draft, cx: &mut Cx, a: &AddShape) -> Result<Made, String> {
    let did = vector_check(d.doc(), a.drawing_id)?;
    let inst = (cx.ids)("pi");
    let parts = build(d.doc(), cx, a.plugin_id, a.kind, a.props, &inst, a.list, Place::At(a.at.0, a.at.1));
    let ids: Vec<String> = parts.iter().filter_map(|s| s.get("id").and_then(Value::as_str).map(str::to_string)).collect();
    for p in parts {
        d.append(&path!["drawings", did.as_str(), "shapes"], p);
    }
    Ok(Made { inst, ids, replaced: vec![] })
}

/// Where a shape of this plugin is: its drawing and the indexes of its parts.
pub fn find_inst(doc: &Value, plugin_id: &str, inst: &str, prefer: Option<&str>) -> Option<(String, Vec<usize>)> {
    let look = |id: &str, d: &Value| -> Option<(String, Vec<usize>)> {
        if d.get("kind").and_then(Value::as_str) != Some("vector") {
            return None;
        }
        let idx: Vec<usize> = d.get("shapes").and_then(Value::as_array)?.iter().enumerate().filter(|(_, s)| info_of(s, plugin_id).is_some_and(|i| inst_of(i) == inst)).map(|(i, _)| i).collect();
        (!idx.is_empty()).then(|| (d.get("id").and_then(Value::as_str).unwrap_or(id).to_string(), idx))
    };
    let drawings = doc.get("drawings")?.as_object()?;
    if let Some(first) = prefer.and_then(|p| drawings.get(p).map(|d| (p, d))) {
        if let Some(hit) = look(first.0, &fl_format::packed::resolve(first.1)) {
            return Some(hit);
        }
    }
    drawings.iter().find_map(|(k, d)| look(k, &fl_format::packed::resolve(d)))
}

pub struct Redraw<'a> {
    pub drawing_id: Option<&'a str>,
    pub plugin_id: &'a str,
    pub kind: &'a str,
    pub props: &'a Map<String, Value>,
    pub list: &'a [Value],
    pub inst: &'a str,
}

/// Draws one of its shapes again from new settings, in the same place in the stack. It keeps whatever the person did to the parts with the
/// ordinary tools (moved, scaled, turned, flipped): the new drawing gets the same move on top of the plugin's own coordinates. A shape without
/// that record (from an older Frameling) or one edited point by point is centred on where the old drawing was instead.
pub fn redraw_plugin_shape(d: &mut Draft, cx: &mut Cx, a: &Redraw) -> Result<Made, String> {
    let (did, indexes) = find_inst(d.doc(), a.plugin_id, a.inst, a.drawing_id).ok_or("That shape isn't in the drawing any more.")?;
    vector_check(d.doc(), Some(&did))?;
    let shapes: Vec<Value> = d.get(&path!["drawings", did.as_str(), "shapes"]).and_then(Value::as_array).cloned().unwrap_or_default();
    let old: Vec<Value> = indexes.iter().map(|i| shapes[*i].clone()).collect();
    let old_box = shapes_bounds(d.doc(), cx.kinds, &old);
    let mut in_order = old.clone();
    in_order.sort_by(|x, y| {
        let (px, py) = (info_of(x, a.plugin_id).map_or(0.0, part_of), info_of(y, a.plugin_id).map_or(0.0, part_of));
        px.partial_cmp(&py).unwrap_or(std::cmp::Ordering::Equal)
    });
    let head = in_order.first().and_then(|s| info_of(s, a.plugin_id)).cloned();
    let moved = head.as_ref().and_then(|h| {
        let m = valid_matrix(h.get("m"))?;
        if !valid_ref(h.get("ref")) {
            return None;
        }
        refit(h.get("ref")?, &anchors_of(&in_order)).map(|mv| multiply(&mv, &m))
    });
    let place = match moved {
        Some(m) => Place::Matrix(m),
        None => match old_box {
            Some(b) => Place::Centre(b.x + b.w / 2.0, b.y + b.h / 2.0),
            None => Place::Centre(0.0, 0.0),
        },
    };
    let parts = build(d.doc(), cx, a.plugin_id, a.kind, a.props, a.inst, a.list, place);
    let replaced: Vec<String> = old.iter().filter_map(|s| s.get("id").and_then(Value::as_str).map(str::to_string)).collect();
    let ids: Vec<String> = parts.iter().filter_map(|s| s.get("id").and_then(Value::as_str).map(str::to_string)).collect();
    let insert_at = indexes[0];
    if let Some(Value::Array(list)) = d.at(&path!["drawings", did.as_str(), "shapes"]) {
        for k in indexes.iter().rev() {
            list.remove(*k);
        }
        for (n, p) in parts.into_iter().enumerate() {
            list.insert(insert_at + n, p);
        }
    }
    Ok(Made { inst: a.inst.to_string(), ids, replaced })
}

/// Which plugins have shapes in this document, and which kinds, so opening it can say what is missing. In the order first met.
pub fn plugins_used_by(doc: &Value) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for d in fl_format::packed::drawings(doc).map(|(_, d)| d) {
        if d.get("kind").and_then(Value::as_str) != Some("vector") {
            continue;
        }
        for s in d.get("shapes").and_then(Value::as_array).into_iter().flatten() {
            for (k, v) in s.get("ext").and_then(Value::as_object).into_iter().flatten() {
                let Some(id) = k.strip_prefix("plugin.") else { continue };
                let Some(kind) = v.as_object().and_then(|o| o.get("kind")).and_then(Value::as_str) else { continue };
                match out.iter_mut().find(|(p, _)| p == id) {
                    Some((_, kinds)) => {
                        if !kinds.iter().any(|x| x == kind) {
                            kinds.push(kind.to_string());
                        }
                    }
                    None => out.push((id.to_string(), vec![kind.to_string()])),
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- which one is picked

/// The one plugin shape the selection is, for Properties.
#[derive(Debug, Clone, PartialEq)]
pub struct Picked {
    pub plugin_id: String,
    pub kind: String,
    pub inst: String,
    /// The settings it was drawn from (none for one a plugin placed without any).
    pub props: Map<String, Value>,
    pub drawing_id: String,
    /// The plugin drew nothing, so a stand-in box shows.
    pub placeholder: bool,
}

/// The one plugin shape that the selection is (all of its parts, or some of them). None for none, or for parts of several.
pub fn picked_plugin_shape(doc: &Value, selection: &[String], active_layer_id: Option<&str>, frame: f64) -> Option<Picked> {
    if selection.is_empty() {
        return None;
    }
    let layer = fl_doc::doc::find_layer(doc, active_layer_id)?;
    let cel = fl_doc::doc::cel_at(layer, frame)?;
    let did = layer.get("cels")?.get(cel)?.get("drawingId")?.as_str()?;
    let d = fl_format::packed::drawing(doc, did)?;
    if d.get("kind").and_then(Value::as_str) != Some("vector") {
        return None;
    }
    let shapes = d.get("shapes")?.as_array()?;
    let mut found: Option<(String, String, String)> = None;
    for sh in shapes {
        let Some(ext) = sh.get("ext").and_then(Value::as_object) else { continue };
        if !sh.get("id").and_then(Value::as_str).is_some_and(|id| selection.iter().any(|s| s == id)) {
            continue;
        }
        for key in ext.keys() {
            let Some(pid) = key.strip_prefix("plugin.") else { continue };
            let Some(info) = info_of(sh, pid) else { continue };
            let inst = inst_of(info).to_string();
            if let Some((fp, _, fi)) = &found {
                if fp != pid || *fi != inst {
                    return None;
                }
            }
            found = Some((pid.to_string(), info.get("kind").and_then(Value::as_str).unwrap_or("").to_string(), inst));
        }
    }
    let (plugin_id, kind, inst) = found?;
    // The settings live on the first part, which may not be in the selection.
    let mut props = Map::new();
    let mut placeholder = false;
    for sh in shapes {
        let Some(info) = info_of(sh, &plugin_id) else { continue };
        if inst_of(info) != inst {
            continue;
        }
        if part_of(info) == 0.0 {
            if let Some(p) = info.get("props").and_then(Value::as_object) {
                props = p.clone();
            }
        }
        if info.get("placeholder").is_some_and(|v| crate::js::js_truthy(Some(v))) {
            placeholder = true;
        }
    }
    Some(Picked { plugin_id, kind, inst, props, drawing_id: did.to_string(), placeholder })
}
