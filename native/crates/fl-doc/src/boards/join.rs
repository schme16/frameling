//! Several artboards one after another as one document, for playing or exporting them as a single film
//! (`joinShots` in `src/artboards/model.ts`). The picture is the first shot's size by default (or the largest, or a custom size);
//! a shot of another size is fitted into it, with bars or cropped to fill, by a camera key set for each of its frames. Each shot
//! becomes a clip named after it, its markers and sounds move along with it, and the stage colour of a shot that has its own goes
//! in as a filled layer underneath.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use super::fit::{fit_placement, same_size, FitMode, PictureSize, Placement};
use super::*;
use crate::camera::{camera_inverse, camera_view_on};

/// How a join is done.
#[derive(Clone, Debug)]
pub struct JoinOptions {
    /// How a shot of another size fits the picture.
    pub fit: FitMode,
    /// The picture's size (default: what `picture` says).
    pub size: Option<(f64, f64)>,
    pub picture: (PictureSize, Option<(f64, f64)>),
    /// What the bars' colour choice says (`background`, `black` or `white`).
    pub bar_choice: String,
    /// The colour of the bars, when the caller says (`Some(None)` is none).
    pub bar_color: Option<Option<String>>,
}

impl Default for JoinOptions {
    fn default() -> Self {
        JoinOptions { fit: FitMode::Bars, size: None, picture: (PictureSize::First, None), bar_choice: "background".into(), bar_color: None }
    }
}

/// The joined document and where each shot starts.
pub struct Joined {
    pub doc: Value,
    pub starts: Vec<f64>,
}

fn map_of(v: &Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

fn shift_cels(l: &Value, by: f64, len: f64, tag: &dyn Fn(&str) -> String) -> Vec<Value> {
    let mut cels: Vec<Value> = list(l, "cels")
        .iter()
        .filter(|c| f(c, "start") < len)
        .map(|c| {
            let mut n = c.clone();
            set_key(&mut n, "id", Value::String(tag(s_or_empty(c, "id"))));
            set_key(&mut n, "start", num(f(c, "start") + by));
            set_key(&mut n, "length", num(f(c, "length").min(len - f(c, "start"))));
            del_key(&mut n, "autoHold");
            n
        })
        .collect();
    if let Some(last) = cels.last_mut() {
        if f(last, "start") + f(last, "length") >= by + len {
            del_key(last, "tween");
        }
    }
    cels
}

#[allow(clippy::too_many_arguments)]
fn bars_layer(out: &mut Map<String, Value>, v: &Value, cam: Option<&Value>, place: &Placement, color: &str, pic: (f64, f64), at: f64, len: f64, tag: &dyn Fn(&str) -> String, name: &str) -> Value {
    let reach = 2.0 * pic.0.max(pic.1);
    let mut cels: Vec<Value> = Vec::new();
    let mut prev = String::new();
    let mut made = 0usize;
    for fr in 0..(len as usize) {
        let own = cam.and_then(|c| camera_view_on(v, c, fr as f64));
        let view = match own {
            Some(o) => crate::jv::with(&o, "zoom", num(f(&o, "zoom") * place.k)),
            None => json!({"x": num(f(v, "width") / 2.0), "y": num(f(v, "height") / 2.0), "zoom": num(place.k), "rotation": 0}),
        };
        let key = format!("{},{},{},{}", f(&view, "x"), f(&view, "y"), f(&view, "zoom"), f(&view, "rotation"));
        if key == prev {
            let i = cels.len() - 1;
            let l = f(&cels[i], "length");
            set_key(&mut cels[i], "length", num(l + 1.0));
            continue;
        }
        prev = key;
        // The picture's edges are fixed on screen; the stage-space shape that lands there is found by undoing the camera.
        let inv = camera_inverse(&json!({"width": num(pic.0), "height": num(pic.1)}), &view, 1.0);
        let at2 = |x: f64, y: f64| json!({"x": num(inv[0] * x + inv[2] * y + inv[4]), "y": num(inv[1] * x + inv[3] * y + inv[5])});
        let paths: Vec<Value> = place
            .bars
            .iter()
            .map(|b| {
                let x0 = if b.x <= 0.0 { -reach } else { b.x };
                let y0 = if b.y <= 0.0 { -reach } else { b.y };
                let x1 = if b.x + b.w >= pic.0 { pic.0 + reach } else { b.x + b.w };
                let y1 = if b.y + b.h >= pic.1 { pic.1 + reach } else { b.y + b.h };
                json!({"closed": true, "points": [at2(x0, y0), at2(x1, y0), at2(x1, y1), at2(x0, y1)]})
            })
            .collect();
        let id = tag(&format!("bars{made}"));
        if let Some(Value::Object(ds)) = out.get_mut("drawings") {
            ds.insert(id.clone(), json!({"id": id, "kind": "vector", "shapes": [{"id": id, "type": "path", "paths": paths, "fill": color, "stroke": null, "opacity": 1}]}));
        }
        cels.push(json!({"id": tag(&format!("barc{made}")), "start": num(at + fr as f64), "length": 1, "drawingId": id}));
        made += 1;
    }
    json!({"id": tag("bars"), "name": format!("{name} bars"), "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": cels})
}

/// `joinShots`: the artboards `ids` one after another as one document, or the problem in plain words.
pub fn join_shots(doc: &Value, ids: &[String], opts: &JoinOptions) -> Result<Joined, String> {
    let root = root_doc(doc);
    let root: &Value = &root;
    let shots: Vec<Value> = ids.iter().filter_map(|id| find_artboard(root, id)).collect();
    if shots.is_empty() {
        return Err("Pick at least one artboard.".into());
    }
    let views: Vec<Value> = shots.iter().map(|a| artboard_doc(root, s_or_empty(a, "id"))).collect();
    let sizes: Vec<(f64, f64)> = views.iter().map(|v| (f(v, "width"), f(v, "height"))).collect();
    let pic = opts.size.unwrap_or_else(|| fit::picture_size_for(&sizes, opts.picture.0, opts.picture.1));
    let (w, h) = (1f64.max(round(pic.0)), 1f64.max(round(pic.1)));
    let mode = opts.fit;
    let bgs: HashSet<String> = views.iter().map(|v| v.get("background").map(|b| b.to_string()).unwrap_or_else(|| "undefined".into())).collect();
    let one_bg = bgs.len() == 1;
    let mut out = map_of(&views[0]);
    out.insert("width".into(), num(w));
    out.insert("height".into(), num(h));
    out.insert("name".into(), Value::String(file_safe(s_or_empty(root, "name"), "Untitled")));
    out.insert("layers".into(), json!([]));
    out.insert("clips".into(), json!([]));
    out.insert("markers".into(), json!([]));
    out.insert("drawings".into(), root.get("drawings").cloned().unwrap_or_else(|| json!({})));
    if let Some(fo) = root.get("folders").filter(|x| x.is_object()) {
        out.insert("folders".into(), fo.clone());
    }
    for k in ["flow", "audio", "guides", "inOut", "perspective"] {
        out.shift_remove(k);
    }
    if !one_bg {
        out.insert("background".into(), Value::Null);
    }
    let mut starts: Vec<f64> = Vec::new();
    let mut at = 0.0f64;
    let fitted: Vec<bool> = views.iter().map(|v| !same_size(f(v, "width"), f(v, "height"), w, h)).collect();
    let mut camera: Option<Value> = if fitted.iter().any(|b| *b) || views.iter().any(|v| list(v, "layers").iter().any(|l| s(l, "kind") == Some("camera") && has(l, "visible"))) {
        Some(json!({"id": uid("l"), "name": "Camera", "kind": "camera", "visible": true, "locked": false, "opacity": 1, "cels": []}))
    } else {
        None
    };
    let mut layers: Vec<Value> = Vec::new();
    let mut clips: Vec<Value> = Vec::new();
    let mut markers: Vec<Value> = Vec::new();
    let mut audio: Vec<Value> = Vec::new();
    for (k, v) in views.iter().enumerate() {
        let shot = &shots[k];
        starts.push(at);
        let len = f(v, "length");
        let sid = s_or_empty(shot, "id").to_string();
        let tag = |x: &str| format!("{sid}:{x}");
        let place = fitted[k].then(|| fit_placement(f(v, "width"), f(v, "height"), w, h, mode));
        // Says the zoom includes the fit, so layers at another depth zoom the shot's own zoom and the fit comes after.
        let fit_v = place.as_ref().map(|p| json!({"k": num(p.k), "w": num(f(v, "width")), "h": num(f(v, "height"))}));
        if !one_bg && s(v, "background").is_some_and(|b| !b.is_empty()) {
            let d_id = tag("bg");
            let (vw, vh) = (f(v, "width"), f(v, "height"));
            if let Some(Value::Object(ds)) = out.get_mut("drawings") {
                ds.insert(d_id.clone(), json!({"id": d_id, "kind": "vector", "shapes": [{"id": d_id, "type": "path", "paths": [{"closed": true, "points": [{"x": 0, "y": 0}, {"x": num(vw), "y": 0}, {"x": num(vw), "y": num(vh)}, {"x": 0, "y": num(vh)}]}], "fill": v["background"], "stroke": null, "opacity": 1}]}));
            }
            layers.push(json!({"id": tag("bg"), "name": format!("{} background", s_or_empty(shot, "name")), "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": tag("bgc"), "start": num(at), "length": num(len), "drawingId": d_id}]}));
        }
        let cam = list(v, "layers").iter().find(|l| s(l, "kind") == Some("camera") && has(l, "visible")).cloned();
        for l in list(v, "layers") {
            if s(l, "kind") == Some("camera") {
                continue;
            }
            let mut nl = l.clone();
            set_key(&mut nl, "id", Value::String(tag(s_or_empty(l, "id"))));
            set_key(&mut nl, "cels", Value::Array(shift_cels(l, at, len, &tag)));
            if let Some(b) = nl.get("bind").filter(|b| b.is_object()).cloned() {
                set_key(&mut nl, "bind", crate::jv::with(&b, "rig", Value::String(tag(s_or_empty(&b, "rig")))));
            }
            if let Some(fo) = s(&nl, "folder").filter(|x| !x.is_empty()).map(str::to_string) {
                if out.get("folders").is_some_and(|fs| fs.get(&fo).is_some_and(|x| !x.is_null())) {
                    // Each folder around it is copied under a new name too.
                    fn copy(out: &mut Map<String, Value>, old: &str, tag: &dyn Fn(&str) -> String) -> String {
                        let f = tag(old);
                        if !out.get("folders").is_some_and(|fs| fs.get(&f).is_some_and(|x| !x.is_null())) {
                            let src = out["folders"].get(old).cloned().unwrap_or(Value::Null);
                            let mut c = src.clone();
                            set_key(&mut c, "id", Value::String(f.clone()));
                            if let Some(p) = s(&src, "parent").filter(|p| !p.is_empty() && out["folders"].get(*p).is_some_and(|x| !x.is_null())).map(str::to_string) {
                                let np = copy(out, &p, tag);
                                set_key(&mut c, "parent", Value::String(np));
                            }
                            if let Some(Value::Object(fs)) = out.get_mut("folders") {
                                fs.insert(f.clone(), c);
                            }
                        }
                        f
                    }
                    let nf = copy(&mut out, &fo, &tag);
                    set_key(&mut nl, "folder", Value::String(nf));
                }
            }
            layers.push(nl);
        }
        if let Some(camera) = camera.as_mut() {
            let mut cam_cels: Vec<Value> = Vec::new();
            if let Some(cam) = &cam {
                let mut cels = shift_cels(cam, at, len, &tag);
                if let Some(place) = &place {
                    // The shot's own camera, zoomed by the fit (zoom is a ratio, so it scales every key and in-between alike).
                    for c in cels.iter_mut() {
                        let did = s_or_empty(c, "drawingId").to_string();
                        let Some(src) = v.get("drawings").and_then(|d| d.get(&did)).filter(|d| s(d, "kind") == Some("camera")) else { continue };
                        let nd = format!("{did}:fit{k}");
                        let view = crate::jv::with(&crate::jv::with(&src["view"], "zoom", num(f(&src["view"], "zoom") * place.k)), "fit", fit_v.clone().unwrap());
                        if let Some(Value::Object(ds)) = out.get_mut("drawings") {
                            ds.insert(nd.clone(), json!({"id": nd, "kind": "camera", "view": view}));
                        }
                        set_key(c, "drawingId", Value::String(nd));
                    }
                    // Frames where the shot's camera has no key show its plain view, which still needs the fit.
                    let plain = |from: f64, to: f64, n: usize, out: &mut Map<String, Value>| -> Value {
                        let d_id = tag(&format!("cam-gap{n}"));
                        if let Some(Value::Object(ds)) = out.get_mut("drawings") {
                            ds.insert(d_id.clone(), json!({"id": d_id, "kind": "camera", "view": {"x": num(f(v, "width") / 2.0), "y": num(f(v, "height") / 2.0), "zoom": num(place.k), "rotation": 0, "fit": fit_v.clone().unwrap()}}));
                        }
                        json!({"id": tag(&format!("camc-gap{n}")), "start": num(from), "length": num(to - from), "drawingId": d_id})
                    };
                    let mut filled: Vec<Value> = Vec::new();
                    let mut cursor = at;
                    let mut sorted = cels.clone();
                    sorted.sort_by(|a, b| f(a, "start").partial_cmp(&f(b, "start")).unwrap_or(std::cmp::Ordering::Equal));
                    for c in sorted {
                        if f(&c, "start") > cursor {
                            let n = filled.len();
                            filled.push(plain(cursor, f(&c, "start"), n, &mut out));
                        }
                        cursor = cursor.max(f(&c, "start") + f(&c, "length"));
                        filled.push(c);
                    }
                    if cursor < at + len {
                        let n = filled.len();
                        filled.push(plain(cursor, at + len, n, &mut out));
                    }
                    cels = filled;
                }
                cam_cels = cels;
            } else {
                let d_id = tag("cam");
                let view = match (&place, &fit_v) {
                    (Some(p), Some(fv)) => json!({"x": num(f(v, "width") / 2.0), "y": num(f(v, "height") / 2.0), "zoom": num(p.k), "rotation": 0, "fit": fv}),
                    _ => json!({"x": num(w / 2.0), "y": num(h / 2.0), "zoom": 1, "rotation": 0}),
                };
                if let Some(Value::Object(ds)) = out.get_mut("drawings") {
                    ds.insert(d_id.clone(), json!({"id": d_id, "kind": "camera", "view": view}));
                }
                cam_cels.push(json!({"id": tag("camc"), "start": num(at), "length": num(len), "drawingId": d_id}));
            }
            if let Value::Array(cs) = &mut camera["cels"] {
                cs.extend(cam_cels);
            }
        }
        let bar_color = match &opts.bar_color {
            Some(c) => c.clone(),
            None => fit::bar_color_for(&opts.bar_choice, s(&views[0], "background")),
        };
        if let (Some(p), Some(color)) = (&place, bar_color) {
            if !p.bars.is_empty() {
                let l = bars_layer(&mut out, v, cam.as_ref(), p, &color, (w, h), at, len, &tag, s_or_empty(shot, "name"));
                layers.push(l);
            }
        }
        clips.push(json!({"id": tag("clip"), "name": s_or_empty(shot, "name"), "start": num(at), "end": num(at + len - 1.0), "loop": false}));
        for m in list(v, "markers") {
            if f(m, "frame") < len {
                let mut n = m.clone();
                set_key(&mut n, "id", Value::String(tag(s_or_empty(m, "id"))));
                set_key(&mut n, "frame", num(f(m, "frame") + at));
                markers.push(n);
            }
        }
        for a in list(v, "audio") {
            let mut n = a.clone();
            set_key(&mut n, "id", Value::String(tag(s_or_empty(a, "id"))));
            set_key(&mut n, "start", num(f(a, "start") + at));
            audio.push(n);
        }
        at += len;
    }
    if let Some(c) = camera {
        layers.push(c);
    }
    out.insert("layers".into(), Value::Array(layers));
    out.insert("clips".into(), Value::Array(clips));
    out.insert("markers".into(), Value::Array(markers));
    if !audio.is_empty() {
        out.insert("audio".into(), Value::Array(audio));
    }
    out.insert("length".into(), num(1f64.max(at)));
    let mut out = Value::Object(out);
    prune_drawings(&mut out);
    let _ = HashMap::<u8, u8>::new();
    Ok(Joined { doc: out, starts })
}
