//! The only changes a plugin can make to a drawing: a short, checked list (`src/plugins/ops.ts`). A batch of them is applied in one store
//! update, so the whole batch is one step in Undo. Anything wrong in a batch stops all of it (nothing half done).

use std::sync::atomic::{AtomicU64, Ordering};

use fl_doc::draft::Draft;
use fl_doc::shape_kinds::ShapeKinds;
use fl_doc::{doc::uid, path};
use fl_format::blobs::Blobs;
use fl_geom::matrix::{scale_about, Matrix};
use fl_pixel::transform::{flip_h, flip_v, Around};
use fl_pixel::mask::Box4;
use serde_json::{json, Value};

use crate::js::{fin, is_colour8, round, slice, string_of};

pub const OP_NAMES: [&str; 12] = ["flipDrawing", "transformDrawing", "setPixels", "setLayer", "setDocument", "setShapeStyle", "removeShape", "addMarker", "removeMarker", "addClip", "removeClip", "addSwatch"];
pub const MAX_OPS: usize = 5000;
const DIRECTIONS: [&str; 4] = ["forward", "reverse", "pingpong", "pingpong-reverse"];
const MAX_REPEAT: f64 = 999.0;

/// What a batch of changes needs besides the drawing: the bytes of pixel drawings, and the kinds of shape (for moving them).
pub struct OpsCx<'a> {
    pub blobs: &'a mut Blobs,
    pub kinds: &'a ShapeKinds,
}

type R = Result<(), String>;

static KEYS: AtomicU64 = AtomicU64::new(1);

fn str_of(v: Option<&Value>, what: &str, max: usize) -> Result<String, String> {
    match v {
        Some(Value::String(s)) => Ok(slice(s, max)),
        _ => Err(format!("{what} must be text.")),
    }
}

fn say(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(x) => slice(&string_of(x), 40),
    }
}

fn drawing_path(doc: &Value, id: Option<&Value>) -> Result<(String, Value), String> {
    if let Some(Value::String(s)) = id {
        if let Some(d) = doc.get("drawings").and_then(|d| d.get(s)) {
            return Ok((s.clone(), d.clone()));
        }
    }
    Err(format!("There's no drawing \"{}\".", say(id)))
}

fn layer_index(doc: &Value, id: Option<&Value>) -> Result<usize, String> {
    let idx = doc.get("layers").and_then(Value::as_array).and_then(|ls| ls.iter().position(|l| id.is_some_and(|i| l.get("id") == Some(i))));
    idx.ok_or_else(|| format!("There's no layer \"{}\".", say(id)))
}

fn shape_index(shapes: &[Value], id: Option<&Value>) -> Result<usize, String> {
    shapes.iter().position(|s| id.is_some_and(|i| s.get("id") == Some(i))).ok_or_else(|| format!("There's no shape \"{}\" in that drawing.", say(id)))
}

fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

fn pixel_layer_of<'a>(doc: &'a Value, drawing_id: &str) -> Option<&'a Value> {
    doc.get("layers")?.as_array()?.iter().find(|l| l["kind"] == "pixel" && l["cels"].as_array().is_some_and(|cs| cs.iter().any(|c| c["drawingId"] == drawing_id)))
}

/// Writes a block into a drawing: new bytes under a new key (the key an older step points at keeps what it held).
pub fn set_placed(d: &mut Draft, cx: &mut OpsCx, drawing_id: &str, base_key: &str, b: &fl_doc::tl::pixels::Block) {
    let key = format!("{base_key}~{}", KEYS.fetch_add(1, Ordering::Relaxed));
    cx.blobs.insert(key.clone(), b.pixels.clone());
    let p = path!["drawings", drawing_id];
    if let Some(Value::Object(o)) = d.at(&p) {
        o.insert("width".into(), json!(b.width));
        o.insert("height".into(), json!(b.height));
        o.insert("pixels".into(), json!({ "$blob": key }));
        if b.x != 0 {
            o.insert("x".into(), json!(b.x));
        } else {
            o.shift_remove("x");
        }
        if b.y != 0 {
            o.insert("y".into(), json!(b.y));
        } else {
            o.shift_remove("y");
        }
    }
}

/// Applies one change to the drawing being changed. Fails in plain words when the change is wrong.
pub fn apply_op(d: &mut Draft, cx: &mut OpsCx, raw: &Value) -> R {
    let Some(o) = raw.as_object().filter(|o| o.get("op").is_some_and(Value::is_string)) else { return Err("Each change needs an \"op\".".into()) };
    let op = o["op"].as_str().unwrap_or("");
    match op {
        "flipDrawing" => {
            let (id, dr) = drawing_path(d.doc(), o.get("drawingId"))?;
            let axis = o.get("axis").and_then(Value::as_str);
            if axis != Some("horizontal") && axis != Some("vertical") {
                return Err("axis must be \"horizontal\" or \"vertical\".".into());
            }
            let horizontal = axis == Some("horizontal");
            match dr["kind"].as_str().unwrap_or("") {
                "vector" => {
                    let (w, h) = (f(d.doc(), "width"), f(d.doc(), "height"));
                    let m: Matrix = if horizontal { scale_about(-1.0, 1.0, w / 2.0, h / 2.0) } else { scale_about(1.0, -1.0, w / 2.0, h / 2.0) };
                    let shapes: Vec<Value> = dr["shapes"].as_array().cloned().unwrap_or_default();
                    let moved: Vec<Value> = fl_doc::shape_geom::transform_shapes(d.doc(), cx.kinds, &shapes, &m).iter().map(|s| fl_doc::shape_geom::carry_repeat(s, &m)).collect();
                    d.set(&path!["drawings", id.as_str()], "shapes", Value::Array(moved));
                }
                "pixel" => {
                    // Flipped across the whole art grid (the drawing only holds its painted part).
                    let (gw, gh) = match pixel_layer_of(d.doc(), &id) {
                        Some(l) => {
                            let (a, b) = fl_doc::tl::frame_clip::pixel_grid(d.doc(), l);
                            (a as usize, b as usize)
                        }
                        None => ((f(&dr, "width") + f(&dr, "x")) as usize, (f(&dr, "height") + f(&dr, "y")) as usize),
                    };
                    let block = fl_doc::tl::pixels::block_of(&dr, cx.blobs);
                    let grid = fl_doc::tl::pixels::place_on_grid(&block, gw, gh);
                    let around = Around::Box(Box4 { x0: 0, y0: 0, x1: gw as i64 - 1, y1: gh as i64 - 1 });
                    let flipped = if horizontal { flip_h(&grid, gw, gh, around) } else { flip_v(&grid, gw, gh, around) };
                    let t = fl_doc::tl::pixels::trim(&flipped, gw, gh, 0, 0);
                    let base = fl_doc::tl::pixels::pixels_key(&dr).map(str::to_string).unwrap_or_else(|| format!("drawing:{id}"));
                    set_placed(d, cx, &id, &base, &t);
                }
                _ => return Err("Tilemap drawings cannot be flipped by a plugin.".into()),
            }
            Ok(())
        }
        "transformDrawing" => {
            let (id, dr) = drawing_path(d.doc(), o.get("drawingId"))?;
            if dr["kind"] != "vector" {
                return Err("transformDrawing works on vector drawings only.".into());
            }
            let m: Option<Vec<f64>> = o.get("matrix").and_then(Value::as_array).filter(|a| a.len() == 6).and_then(|a| a.iter().map(|x| x.as_f64().filter(|n| n.is_finite())).collect());
            let Some(m) = m else { return Err("matrix must be six numbers [a, b, c, d, e, f].".into()) };
            let m: Matrix = [m[0], m[1], m[2], m[3], m[4], m[5]];
            let shapes: Vec<Value> = dr["shapes"].as_array().cloned().unwrap_or_default();
            let moved: Vec<Value> = fl_doc::shape_geom::transform_shapes(d.doc(), cx.kinds, &shapes, &m).iter().map(|s| fl_doc::shape_geom::carry_repeat(s, &m)).collect();
            d.set(&path!["drawings", id.as_str()], "shapes", Value::Array(moved));
            Ok(())
        }
        "setPixels" => {
            let (id, dr) = drawing_path(d.doc(), o.get("drawingId"))?;
            if dr["kind"] != "pixel" {
                return Err("setPixels works on pixel drawings only.".into());
            }
            // The block the drawing holds, unless the plugin says where a different one goes (x, y, width, height in art pixels).
            let sized = ["width", "height", "x", "y"].iter().any(|k| o.get(*k).is_some());
            let get = |k: &str, fallback: f64| -> Option<f64> {
                if sized {
                    match o.get(k) {
                        None | Some(Value::Null) => Some(if k == "x" || k == "y" { 0.0 } else { f64::NAN }),
                        Some(v) => v.as_f64(),
                    }
                } else {
                    Some(fallback)
                }
            };
            let (w, h, x, y) = (get("width", f(&dr, "width")), get("height", f(&dr, "height")), get("x", f(&dr, "x")), get("y", f(&dr, "y")));
            let whole = |v: Option<f64>| v.filter(|n| n.fract() == 0.0 && n.is_finite());
            let (Some(w), Some(h), Some(x), Some(y)) = (whole(w), whole(h), whole(x), whole(y)) else {
                return Err("x, y, width and height must be whole numbers from 0 to 16384.".into());
            };
            if w < 0.0 || h < 0.0 || w > 16384.0 || h > 16384.0 || x < 0.0 || y < 0.0 || x > 16384.0 || y > 16384.0 {
                return Err("x, y, width and height must be whole numbers from 0 to 16384.".into());
            }
            let len = (w * h * 4.0) as usize;
            let bytes: Option<Vec<u8>> = match o.get("pixels") {
                Some(Value::Array(a)) => Some(a.iter().map(|n| js_clamp_u8(n.as_f64().unwrap_or(0.0))).collect()),
                Some(v) => crate::wire::bytes_of(v),
                None => None,
            };
            let Some(bytes) = bytes.filter(|b| b.len() == len) else { return Err(format!("pixels must be {len} bytes (RGBA, {w} x {h}).")) };
            let (w, h, x, y) = (w as usize, h as usize, x as i64, y as i64);
            let base = fl_doc::tl::pixels::pixels_key(&dr).map(str::to_string).unwrap_or_else(|| format!("drawing:{id}"));
            if w == 0 || h == 0 {
                set_placed(d, cx, &id, &base, &fl_doc::tl::pixels::Block { x: 0, y: 0, width: 0, height: 0, pixels: bytes });
                return Ok(());
            }
            // What lies outside the art grid is cut (the drawing is on a pixel layer), as everything else that places pixels does.
            let grid = pixel_layer_of(d.doc(), &id).map(|l| fl_doc::tl::frame_clip::pixel_grid(d.doc(), l));
            let block = fl_doc::tl::pixels::Block { x, y, width: w, height: h, pixels: bytes };
            let placed = match grid {
                Some((gw, gh)) if (x + w as i64) as f64 > gw || (y + h as i64) as f64 > gh => {
                    let g = fl_doc::tl::pixels::place_on_grid(&block, gw as usize, gh as usize);
                    fl_doc::tl::pixels::trim(&g, gw as usize, gh as usize, 0, 0)
                }
                _ => fl_doc::tl::pixels::trim(&block.pixels, w, h, x, y),
            };
            set_placed(d, cx, &id, &base, &placed);
            Ok(())
        }
        "setLayer" => {
            let i = layer_index(d.doc(), o.get("layerId"))?;
            let p = path!["layers", i];
            if let Some(v) = o.get("name") {
                let s = str_of(Some(v), "name", 80)?;
                if !s.is_empty() {
                    d.set(&p, "name", json!(s));
                }
            }
            if let Some(v) = o.get("visible") {
                d.set(&p, "visible", json!(crate::js::js_truthy(Some(v))));
            }
            if let Some(v) = o.get("locked") {
                d.set(&p, "locked", json!(crate::js::js_truthy(Some(v))));
            }
            if let Some(v) = o.get("opacity") {
                let Some(x) = fin(Some(v)) else { return Err("opacity must be a number from 0 to 1.".into()) };
                d.set(&p, "opacity", crate::js::num(x.clamp(0.0, 1.0)));
            }
            Ok(())
        }
        "setDocument" => {
            if let Some(v) = o.get("name") {
                let s = str_of(Some(v), "name", 80)?;
                if !s.is_empty() {
                    d.set(&[], "name", json!(s));
                }
            }
            if let Some(v) = o.get("fps") {
                match fin(Some(v)) {
                    Some(x) if (1.0..=120.0).contains(&x) => {
                        d.set(&[], "fps", crate::js::num(x));
                    }
                    _ => return Err("fps must be a number from 1 to 120.".into()),
                }
            }
            if let Some(v) = o.get("background") {
                match v {
                    Value::Null => {
                        d.set(&[], "background", Value::Null);
                    }
                    Value::String(s) if is_colour8(s) => {
                        d.set(&[], "background", v.clone());
                    }
                    _ => return Err("background must be a colour like \"#ffcc00\", or null.".into()),
                }
            }
            Ok(())
        }
        "setShapeStyle" => {
            let (id, dr) = drawing_path(d.doc(), o.get("drawingId"))?;
            if dr["kind"] != "vector" {
                return Err("setShapeStyle works on vector drawings only.".into());
            }
            let shapes = dr["shapes"].as_array().cloned().unwrap_or_default();
            let si = shape_index(&shapes, o.get("shapeId"))?;
            let colour_ok = |k: &str| o.get(k).is_none_or(|v| v.as_str().is_some_and(is_colour8));
            if o.get("color").is_some() && !colour_ok("color") {
                return Err("color must be a colour like \"#ffcc00\".".into());
            }
            if let Some(v) = o.get("fill") {
                if !v.is_null() && !v.as_str().is_some_and(is_colour8) {
                    return Err("fill must be a colour like \"#ffcc00\", or null.".into());
                }
            }
            if o.get("opacity").is_some() && fin(o.get("opacity")).is_none() {
                return Err("opacity must be a number from 0 to 1.".into());
            }
            let s = &shapes[si];
            match s["type"].as_str().unwrap_or("") {
                "instance" => return Err("A symbol's copy has no colours of its own to change.".into()),
                "particles" => return Err("Particles have their own colours; change them in the Particles panel.".into()),
                _ => {}
            }
            let p = path!["drawings", id.as_str(), "shapes", si];
            if let Some(x) = fin(o.get("opacity")) {
                d.set(&p, "opacity", crate::js::num(x.clamp(0.0, 1.0)));
            }
            if s["type"] == "path" {
                if let Some(v) = o.get("fill") {
                    d.set(&p, "fill", v.clone());
                }
                if let Some(c) = o.get("color") {
                    if s.get("stroke").is_some_and(|st| crate::js::js_truthy(Some(st))) {
                        d.set(&path!["drawings", id.as_str(), "shapes", si, "stroke"], "color", c.clone());
                    }
                }
            } else if let Some(c) = o.get("color") {
                d.set(&p, "color", c.clone());
            } else if let Some(fill) = o.get("fill").filter(|v| crate::js::js_truthy(Some(v))) {
                d.set(&p, "color", fill.clone());
            }
            Ok(())
        }
        "removeShape" => {
            let (id, dr) = drawing_path(d.doc(), o.get("drawingId"))?;
            if dr["kind"] != "vector" {
                return Err("removeShape works on vector drawings only.".into());
            }
            let shapes = dr["shapes"].as_array().cloned().unwrap_or_default();
            let si = shape_index(&shapes, o.get("shapeId"))?;
            if let Some(Value::Array(a)) = d.at(&path!["drawings", id.as_str(), "shapes"]) {
                a.remove(si);
            }
            Ok(())
        }
        "addMarker" => {
            let len = f(d.doc(), "length");
            // Rounded first, so 9.6 in a 10 frame drawing is the (missing) frame 10, not a pass.
            let frame = fin(o.get("frame")).map(round);
            let Some(frame) = frame.filter(|fr| *fr >= 0.0 && *fr < len) else { return Err(format!("frame must be from 0 to {}.", crate::js::num_string(len - 1.0))) };
            let name = match o.get("name") {
                None | Some(Value::Null) => "Marker".to_string(),
                v => str_of(v, "name", 80)?,
            };
            let name = if name.is_empty() { "Marker".to_string() } else { name };
            d.append(&path!["markers"], json!({ "id": uid("m"), "name": name, "frame": frame }));
            Ok(())
        }
        "removeMarker" => {
            let i = d.doc().get("markers").and_then(Value::as_array).and_then(|ms| ms.iter().position(|m| o.get("markerId").is_some_and(|i| m.get("id") == Some(i))));
            let Some(i) = i else { return Err("There is no such marker.".into()) };
            if let Some(Value::Array(a)) = d.at(&path!["markers"]) {
                a.remove(i);
            }
            Ok(())
        }
        "addClip" => {
            let len = f(d.doc(), "length");
            let (start, end) = (fin(o.get("start")).map(round), fin(o.get("end")).map(round));
            let (Some(start), Some(end)) = (start, end) else { return Err(format!("start and end must be frames from 0 to {}, start first.", crate::js::num_string(len - 1.0))) };
            if start < 0.0 || end < start || end >= len {
                return Err(format!("start and end must be frames from 0 to {}, start first.", crate::js::num_string(len - 1.0)));
            }
            // How it plays: `direction` (forward when missing) and `repeat` (how many times, whole 1 to 999). Giving a repeat without
            // saying `loop` means it plays that many times instead of for ever; a looping clip ignores its repeat.
            let dir = o.get("direction");
            let dir_ok = dir.and_then(Value::as_str).filter(|s| DIRECTIONS.contains(s));
            if dir.is_some() && dir_ok.is_none() {
                return Err(format!("direction must be one of {}.", DIRECTIONS.iter().map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join(", ")));
            }
            let repeat_given = o.get("repeat").is_some();
            let repeat = if repeat_given { fin(o.get("repeat")).map(round).filter(|n| (1.0..=MAX_REPEAT).contains(n)) } else { None };
            if repeat_given && repeat.is_none() {
                return Err(format!("repeat must be a whole number from 1 to {}.", MAX_REPEAT as u32));
            }
            let loop_ = match o.get("loop") {
                None => repeat.is_none(),
                Some(v) => v != &Value::Bool(false),
            };
            let name = match o.get("name") {
                None | Some(Value::Null) => "Clip".to_string(),
                v => str_of(v, "name", 80)?,
            };
            let name = if name.is_empty() { "Clip".to_string() } else { name };
            let mut clip = serde_json::Map::new();
            clip.insert("id".into(), json!(uid("c")));
            clip.insert("name".into(), json!(name));
            clip.insert("start".into(), crate::js::num(start));
            clip.insert("end".into(), crate::js::num(end));
            clip.insert("loop".into(), json!(loop_));
            if let Some(dir) = dir_ok.filter(|d| *d != "forward") {
                clip.insert("direction".into(), json!(dir));
            }
            if let Some(r) = repeat.filter(|r| !loop_ && *r > 1.0) {
                clip.insert("repeat".into(), crate::js::num(r));
            }
            d.append(&path!["clips"], Value::Object(clip));
            Ok(())
        }
        "removeClip" => {
            let i = d.doc().get("clips").and_then(Value::as_array).and_then(|cs| cs.iter().position(|c| o.get("clipId").is_some_and(|i| c.get("id") == Some(i))));
            let Some(i) = i else { return Err("There is no such clip.".into()) };
            if let Some(Value::Array(a)) = d.at(&path!["clips"]) {
                a.remove(i);
            }
            Ok(())
        }
        "addSwatch" => {
            let Some(c) = o.get("color").and_then(Value::as_str).filter(|c| is_colour8(c)) else { return Err("color must be a colour like \"#ffcc00\".".into()) };
            let name = match o.get("name") {
                None | Some(Value::Null) => c.to_string(),
                v => str_of(v, "name", 80)?,
            };
            d.append(&path!["swatches"], json!({ "id": uid("s"), "name": name, "color": c }));
            Ok(())
        }
        other => Err(format!("Plugins can't do \"{}\". They can: {}.", slice(other, 40), OP_NAMES.join(", "))),
    }
}

fn js_clamp_u8(x: f64) -> u8 {
    // Uint8ClampedArray.from: clamps, and rounds halves to even.
    if x.is_nan() {
        return 0;
    }
    let c = x.clamp(0.0, 255.0);
    let r = c.round_ties_even();
    r as u8
}

/// Applies a batch. Fails on the first bad change (the caller then leaves the drawing as it was).
pub fn apply_ops(d: &mut Draft, cx: &mut OpsCx, ops: &Value) -> R {
    let Value::Array(list) = ops else { return Err("Changes must be a list.".into()) };
    if list.len() > MAX_OPS {
        return Err(format!("That's too many changes at once (up to {MAX_OPS})."));
    }
    for op in list {
        apply_op(d, cx, op)?;
    }
    Ok(())
}

/// Checks a batch on a copy of the document, then puts what it did into the real draft, so a bad batch changes nothing (the store's recipe cannot
/// fail half way). Pixel bytes the batch made go straight into `blobs`; if the batch fails nothing points at them, which is harmless.
pub fn apply_checked(d: &mut Draft, cx: &mut OpsCx, ops: &Value) -> R {
    let mut scratch = d.doc().clone();
    let mut err: R = Ok(());
    fl_doc::draft::produce(&mut scratch, |sd| err = apply_ops(sd, cx, ops));
    err?;
    let before = d.doc().clone();
    graft(d, &mut Vec::new(), &before, &scratch);
    Ok(())
}

/// Makes the draft's document `new`, touching only the places that differ (so the undo step costs what the plugin changed).
fn graft(d: &mut Draft, path: &mut Vec<fl_format::patch::Seg>, old: &Value, new: &Value) {
    use fl_format::patch::Seg;
    if old == new {
        return;
    }
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                match a.get(k) {
                    Some(o) => {
                        path.push(Seg::Key(k.clone()));
                        graft(d, path, o, v);
                        path.pop();
                    }
                    None => {
                        d.put_key(path, k, Some(v.clone()));
                    }
                }
            }
            for k in a.keys() {
                if !b.contains_key(k) {
                    d.put_key(path, k, None);
                }
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (o, v)) in a.iter().zip(b).enumerate() {
                path.push(Seg::Index(i as i64));
                graft(d, path, o, v);
                path.pop();
            }
        }
        _ => {
            if let Some(slot) = d.at(path) {
                *slot = new.clone();
            }
        }
    }
}
