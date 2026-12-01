//! The camera, as pure functions on the plain document (`src/core/camera.ts`).
//!
//! A camera layer's keys are camera views. The first visible camera layer on the stage frames every export and the
//! playback view: `camera_matrix` turns stage space into what the camera sees (the output frame is the stage size).
//! Layers with a `depth` move less (further away) or more (closer) for parallax.

use serde_json::Value;

use crate::doc::uid;
use crate::ease::tween_ease;
use crate::jv::{self, f, f_or, list, num, obj, s, s_or_empty, with};
use crate::symbols::{invert, point_on_table, Mat};
use crate::motion_path::table_of;
use crate::tween_cut::{cut_problem, cut_tween};
use fl_geom::js::{max, min};
use fl_geom::jsmath::{cos, pow, sin};

const RAD: f64 = std::f64::consts::PI / 180.0;

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// `plainView`: the whole stage, as if there were no camera.
pub fn plain_view(doc: &Value) -> Value {
    obj(vec![("x", num(f(doc, "width") / 2.0)), ("y", num(f(doc, "height") / 2.0)), ("zoom", num(1.0)), ("rotation", num(0.0))])
}

/// The least a camera can zoom.
pub const MIN_ZOOM: f64 = 0.05;
/// The most a camera can zoom.
pub const MAX_ZOOM: f64 = 40.0;

/// `clampZoom`.
pub fn clamp_zoom(z: f64) -> f64 {
    max(MIN_ZOOM, min(MAX_ZOOM, if z.is_finite() && z > 0.0 { z } else { 1.0 }))
}

/// `newCameraDrawing`.
pub fn new_camera_drawing(view: &Value) -> Value {
    obj(vec![("id", Value::String(uid("k"))), ("kind", "camera".into()), ("view", view.clone())])
}

/// `newCameraLayer`: a camera layer and its first drawing.
pub fn new_camera_layer(doc: &Value, name: &str) -> (Value, Value) {
    let drawing = new_camera_drawing(&plain_view(doc));
    // The layer's id is made before its first key's, as the TypeScript's object literal does.
    let layer_id = uid("l");
    let cel = obj(vec![("id", Value::String(uid("c"))), ("start", num(0.0)), ("length", num(max(1.0, f(doc, "length")))), ("drawingId", drawing["id"].clone())]);
    let layer = obj(vec![
        ("id", Value::String(layer_id)),
        ("name", Value::String(name.to_string())),
        ("kind", "camera".into()),
        ("visible", Value::Bool(true)),
        ("locked", Value::Bool(false)),
        ("opacity", num(1.0)),
        ("onion", Value::Bool(false)),
        ("cels", Value::Array(vec![cel])),
    ]);
    (layer, drawing)
}

/// The layers of the stage: while a symbol is open, `doc.layers` are the symbol's; the stage's are in the first editing frame.
fn stage_layers(doc: &Value) -> &[Value] {
    match list(doc, "editing").first() {
        Some(fr) => list(fr, "layers"),
        None => list(doc, "layers"),
    }
}

/// `activeCamera`: the camera layer in charge: the topmost visible one on the stage (never one inside a symbol).
pub fn active_camera(doc: &Value) -> Option<&Value> {
    stage_layers(doc).iter().rev().find(|l| s(l, "kind") == Some("camera") && jv::has(l, "visible"))
}

/// `cameraLayerOf`: any camera layer on the stage, visible or not.
pub fn camera_layer_of(doc: &Value) -> Option<&Value> {
    stage_layers(doc).iter().find(|l| s(l, "kind") == Some("camera"))
}

/// `mixViews`: `t` (already eased) of the way from view `a` to view `b`. Zoom moves evenly in ratio, so zooming feels steady.
pub fn mix_views(a: &Value, b: &Value, t: f64, spin: f64) -> Value {
    let za = clamp_zoom(f(a, "zoom"));
    let zb = clamp_zoom(f(b, "zoom"));
    let mut out = obj(vec![
        ("x", num(lerp(f(a, "x"), f(b, "x"), t))),
        ("y", num(lerp(f(a, "y"), f(b, "y"), t))),
        ("zoom", num(za * pow(zb / za, t))),
        ("rotation", num(lerp(f(a, "rotation"), f(b, "rotation"), t) + spin * 360.0 * t)),
    ]);
    if let Some(fit) = a.get("fit").filter(|x| jv::truthy(Some(x))) {
        out = with(&out, "fit", fit.clone());
    }
    out
}

/// `cameraViewOn`: what a camera layer looks at on `frame` (its keys and in-betweens), or None on a frame with no key.
pub fn camera_view_on(doc: &Value, layer: &Value, frame: f64) -> Option<Value> {
    let ci = crate::doc::cel_at(layer, frame)?;
    let cels = list(layer, "cels");
    let cel = &cels[ci];
    let d = doc.get("drawings")?.get(s_or_empty(cel, "drawingId")).filter(|d| s(d, "kind") == Some("camera"))?;
    let tw = cel.get("tween").filter(|t| jv::truthy(Some(t)));
    let Some(tw) = tw else { return Some(d["view"].clone()) };
    let next = cels.get(ci + 1);
    let nd = next.filter(|n| f(n, "start") == f(cel, "start") + f(cel, "length")).and_then(|n| doc["drawings"].get(s_or_empty(n, "drawingId")));
    let Some(nd) = nd.filter(|n| s(n, "kind") == Some("camera")) else { return Some(d["view"].clone()) };
    let t = tween_ease(tw, (frame - f(cel, "start")) / f(cel, "length"));
    let mut v = mix_views(&d["view"], &nd["view"], t, f_or(tw, "spin", 0.0) + f_or(tw, "facing", 0.0));
    if let Some(path) = tw.get("path").filter(|p| list(p, "points").len() > 1) {
        // Same as a symbol's motion path: follow the line, bent so it still starts and ends on the two keys.
        let tab = table_of(path);
        let p0 = point_on_table(path, &tab, 0.0);
        let p1 = point_on_table(path, &tab, 1.0);
        let pt = point_on_table(path, &tab, t);
        v = with(&v, "x", num(pt.x + lerp(f(&d["view"], "x") - p0.x, f(&nd["view"], "x") - p1.x, t)));
        v = with(&v, "y", num(pt.y + lerp(f(&d["view"], "y") - p0.y, f(&nd["view"], "y") - p1.y, t)));
    }
    Some(v)
}

/// `cameraViewAt`: what the camera sees on `frame`, or None when there's no camera (or it's hidden, or has no key there).
pub fn camera_view_at(doc: &Value, frame: f64) -> Option<Value> {
    camera_view_on(doc, active_camera(doc)?, frame)
}

/// `parallaxFactor`: how much a layer at `depth` follows the camera: 1 on the stage, 0.5 twice as far, 2 half as far.
pub fn parallax_factor(depth: Option<f64>) -> f64 {
    let d = max(-0.9, match depth {
        Some(x) if x.is_finite() => x,
        _ => 0.0,
    });
    1.0 / (1.0 + d)
}

/// `cameraMatrix`: stage space to camera space (the output frame, stage sized) for a layer `factor` along (see
/// `parallax_factor`). Pan and zoom scale with the factor; turning is the same at every depth.
pub fn camera_matrix(doc: &Value, view: &Value, factor: f64) -> Mat {
    let cx = f(doc, "width") / 2.0;
    let cy = f(doc, "height") / 2.0;
    let z = depth_scale(view, factor);
    let a = depth_anchor(doc, view, factor);
    let r = -f(view, "rotation") * RAD;
    let c = cos(r) * z;
    let sn = sin(r) * z;
    // translate(cx, cy) * scale(z) * rotate(r) * translate(-px, -py)
    [c, sn, -sn, c, cx - (c * a.0 - sn * a.1), cy - (sn * a.0 + c * a.1)]
}

/// `depthScale`: how much a layer `factor` along zooms (the whole view's zoom, as a scale). A view made by fitting a shot
/// into a picture (view.fit) zooms the shot's own zoom by the factor and applies the fit after, so a far layer is the same
/// size as the plain fit makes it.
pub fn depth_scale(view: &Value, factor: f64) -> f64 {
    let zoom = clamp_zoom(f(view, "zoom"));
    let k = view.get("fit").and_then(|x| x.get("k")).and_then(Value::as_f64);
    match k {
        Some(k) if k != 0.0 && !k.is_nan() && k > 0.0 => k * pow(zoom / k, factor),
        _ => pow(zoom, factor),
    }
}

/// `depthAnchor`: the stage point a layer `factor` along keeps in the middle of the picture (pan scales with the factor).
pub fn depth_anchor(doc: &Value, view: &Value, factor: f64) -> (f64, f64) {
    // A fitted view pans within the shot's own frame, whose middle is what the fit puts in the middle of the picture.
    let fit = view.get("fit").filter(|x| jv::truthy(Some(x)));
    let cx = fit.map_or(f(doc, "width"), |x| f(x, "w")) / 2.0;
    let cy = fit.map_or(f(doc, "height"), |x| f(x, "h")) / 2.0;
    (cx + (f(view, "x") - cx) * factor, cy + (f(view, "y") - cy) * factor)
}

/// `cameraInverse`: camera space back to stage space.
pub fn camera_inverse(doc: &Value, view: &Value, factor: f64) -> Mat {
    invert(&camera_matrix(doc, view, factor))
}

/// `layerCameraMatrix`: the camera matrix for a layer on `frame`, or None when no camera applies.
pub fn layer_camera_matrix(doc: &Value, layer: &Value, view: Option<&Value>) -> Option<Mat> {
    let view = view?;
    let m = camera_matrix(doc, view, parallax_factor(layer.get("depth").and_then(Value::as_f64)));
    if is_identity(&m) { None } else { Some(m) }
}

/// `lookingThrough`, once the view settings have said whether the canvas is set to look through the camera (and playing has had its say):
/// there is a visible camera layer on the stage (never while a symbol is open).
pub fn looking_through(doc: &Value, through: bool) -> bool {
    through && list(doc, "editing").is_empty() && camera_layer_of(doc).is_some_and(|c| jv::has(c, "visible"))
}

/// `canvasCamera`'s matrix: stage space to camera space for the layers on the stage, or None when the canvas is not looking through
/// the camera (or the camera has no key on `frame`).
pub fn canvas_camera(doc: &Value, frame: f64, through: bool) -> Option<Mat> {
    if !looking_through(doc, through) {
        return None;
    }
    let view = camera_view_on(doc, camera_layer_of(doc)?, frame)?;
    Some(camera_matrix(doc, &view, 1.0))
}

/// `canvasLayerCamera`: the same for the picked layer, which moves at its own speed when it sits at another depth. The plain camera
/// for the camera layer or no pick.
pub fn canvas_layer_camera(doc: &Value, frame: f64, layer_id: Option<&str>, through: bool) -> Option<Mat> {
    let plain = canvas_camera(doc, frame, through)?;
    let Some(layer) = crate::doc::find_layer(doc, layer_id).filter(|l| s(l, "kind") != Some("camera")) else { return Some(plain) };
    let view = camera_view_on(doc, camera_layer_of(doc)?, frame)?;
    Some(layer_camera_matrix(doc, layer, Some(&view)).unwrap_or(crate::symbols::IDENTITY_MAT))
}

/// `overlayCamera`: the camera for what is aimed at, and drawn over, the picked layer: its own matrix, or the plain camera for the
/// stage tools (`rig::STAGE_TOOLS`), which work on the stage as a whole. The pen's points go through its inverse (`engine.toDocPoint`),
/// and the tools' marks and handles through the matrix itself. None with no camera.
pub fn tool_camera(doc: &Value, frame: f64, layer_id: Option<&str>, tool: &str, through: bool) -> Option<Mat> {
    if crate::rig::STAGE_TOOLS.contains(&tool) {
        canvas_camera(doc, frame, through)
    } else {
        canvas_layer_camera(doc, frame, layer_id, through)
    }
}

/// `matrixScale`: how much a matrix scales lengths (the square root of its area factor).
pub fn matrix_scale(m: &Mat) -> f64 {
    (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
}

/// `sizeThroughCamera`: what to multiply a size by so it comes out that size in what you see: a camera zoomed in 2x shows
/// stage lengths twice as big, so a size of 10 is 5 on the stage. 1 when there's no camera (or it's a degenerate one).
pub fn size_through_camera(m: Option<&Mat>) -> f64 {
    let k = m.map_or(1.0, matrix_scale);
    if k > 1e-6 { 1.0 / k } else { 1.0 }
}

/// `isIdentity`.
pub fn is_identity(m: &Mat) -> bool {
    (m[0] - 1.0).abs() < 1e-9 && m[1].abs() < 1e-9 && m[2].abs() < 1e-9 && (m[3] - 1.0).abs() < 1e-9 && m[4].abs() < 1e-9 && m[5].abs() < 1e-9
}

/// `cameraFrameCorners`: the four corners of the camera's frame in stage space, clockwise from top left.
pub fn camera_frame_corners(doc: &Value, view: &Value) -> Vec<(f64, f64)> {
    let inv = camera_inverse(doc, view, 1.0);
    let (w, h) = (f(doc, "width"), f(doc, "height"));
    [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].iter().map(|&(x, y)| (inv[0] * x + inv[2] * y + inv[4], inv[1] * x + inv[3] * y + inv[5])).collect()
}

fn set(v: &mut Value, path: &[&str], value: Value) {
    let mut cur = v;
    for k in &path[..path.len() - 1] {
        cur = &mut cur[*k];
    }
    cur[path[path.len() - 1]] = value;
}

/// `setCameraKey`: sets the camera view on `frame` (on a draft); the layer is `doc.layers[layer]`. On a key's first frame
/// it changes that key; anywhere else it makes a new key there, keeping the in-betweens going (the earlier key's tween now
/// ends at the new one, and the new key tweens on to the next with the same easing). Returns the key's drawing id.
pub fn set_camera_key(doc: &mut Value, layer: usize, frame: f64, view: &Value) -> String {
    let v = with(view, "zoom", num(clamp_zoom(f(view, "zoom"))));
    let lay = doc["layers"][layer].clone();
    let cels = list(&lay, "cels");
    let ci = crate::doc::cel_at(&lay, frame);
    if let Some(ci) = ci {
        let cel = &cels[ci];
        if f(cel, "start") == frame {
            let did = s_or_empty(cel, "drawingId").to_string();
            let d = doc["drawings"].get(&did).cloned();
            // A drawing two cels share gets its own copy, so only this key changes.
            let shared = cels.iter().enumerate().any(|(i, c)| i != ci && s(c, "drawingId") == Some(did.as_str()));
            if d.as_ref().is_some_and(|d| s(d, "kind") == Some("camera")) && !shared {
                set(doc, &["drawings", &did, "view"], v);
                return did;
            }
            let nd = new_camera_drawing(&v);
            let nid = nd["id"].as_str().unwrap().to_string();
            doc["drawings"][nid.as_str()] = nd;
            doc["layers"][layer]["cels"][ci]["drawingId"] = Value::String(nid.clone());
            return nid;
        }
    }
    let nd = new_camera_drawing(&v);
    let nid = nd["id"].as_str().unwrap().to_string();
    doc["drawings"][nid.as_str()] = nd;
    if let Some(ci) = ci {
        let cel = &cels[ci];
        let end = f(cel, "start") + f(cel, "length");
        let next = cels.iter().find(|c| f(c, "start") == end);
        let next_view = next.and_then(|n| doc["drawings"].get(s_or_empty(n, "drawingId"))).cloned();
        let length = f(cel, "length");
        let new_len = frame - f(cel, "start");
        let mut c = obj(vec![("id", Value::String(uid("c"))), ("start", num(frame)), ("length", num(end - frame)), ("drawingId", Value::String(nid.clone()))]);
        let at = new_len / length;
        let tw = cel.get("tween").filter(|t| jv::truthy(Some(t))).cloned();
        let mut first_tween: Option<Value> = tw.clone();
        let mut drop_path = false;
        if let Some(tw) = &tw {
            if next_view.as_ref().is_some_and(|n| s(n, "kind") == Some("camera")) && cut_problem(Some(tw), at, length).is_none() {
                // Cut the glide at this frame: each half plays its part of the easing and takes its share of the spin and its
                // piece of the motion path, so the motion before and after stays as it was. The new key then takes the view.
                let halves = cut_tween(tw, at, false);
                // Whole turns of spin already done are taken off the key (they look the same), as the halves share them.
                let rot = f(&doc["drawings"][nid.as_str()]["view"], "rotation") - halves.turns * 360.0;
                doc["drawings"][nid.as_str()]["view"]["rotation"] = num(rot);
                first_tween = Some(halves.first);
                c = with(&c, "tween", halves.second);
            } else {
                // A glide that can't be cut here (easing runs back over the path): neither half can keep the path.
                c = with(&c, "tween", jv::without(tw, "path"));
                drop_path = true;
            }
        }
        let lc = &mut doc["layers"][layer]["cels"];
        lc[ci]["length"] = num(new_len);
        if let Some(t) = first_tween {
            lc[ci]["tween"] = if drop_path { jv::without(&t, "path") } else { t };
        }
        if let Value::Array(a) = lc {
            a.push(c);
        }
    } else {
        let after = cels.iter().find(|c| f(c, "start") > frame);
        let length = after.map_or(max(1.0, f(doc, "length") - frame), |a| f(a, "start") - frame);
        let c = obj(vec![("id", Value::String(uid("c"))), ("start", num(frame)), ("length", num(length)), ("drawingId", Value::String(nid.clone()))]);
        if let Value::Array(a) = &mut doc["layers"][layer]["cels"] {
            a.push(c);
        }
    }
    if let Value::Array(a) = &mut doc["layers"][layer]["cels"] {
        a.sort_by(|x, y| f(x, "start").partial_cmp(&f(y, "start")).unwrap_or(std::cmp::Ordering::Equal));
    }
    nid
}
