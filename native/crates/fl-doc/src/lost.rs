//! "Where did my drawing go?" (`src/canvas/lost.ts`): when a frame looks empty but something is drawn on it, works out why it can't be
//! seen (a hidden layer or folder, see-through, masked away, or off the page) so a hint can offer to bring it back. A frame with
//! nothing drawn on it at all isn't lost: the empty frame ghost covers that. Pure: it reads the document only (the pixels of a pixel
//! drawing are asked for through a function, since they live outside the document).

use std::collections::HashSet;

use serde_json::Value;

use crate::doc::cel_at;
use crate::folders::folder_chain;
use crate::jv;
use crate::pose::{pose_at, Kinds};
use crate::shape_geom::{shape_bounds, union_rects};
use crate::shape_kinds::ShapeBox;
use crate::symbols::next_key;

/// Below this, something is as good as invisible.
pub const FAINT: f64 = 0.02;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LostKind {
    HiddenLayer,
    HiddenFolder,
    ClearLayer,
    ClearFolder,
    Masked,
    ClearShapes,
    OffPage,
}

/// How likely each is, most first (the order the causes are listed in).
const ORDER: [LostKind; 7] = [LostKind::HiddenLayer, LostKind::HiddenFolder, LostKind::ClearLayer, LostKind::ClearFolder, LostKind::Masked, LostKind::ClearShapes, LostKind::OffPage];

#[derive(Debug, Clone, PartialEq)]
pub struct LostCause {
    pub kind: LostKind,
    pub layer_id: String,
    pub layer_name: String,
    /// The folder that hides it (hidden or see-through folder).
    pub folder_id: Option<String>,
    /// The mask layer cutting it away.
    pub mask_id: Option<String>,
    /// The see-through shapes.
    pub shape_ids: Vec<String>,
    /// Where the drawing is, in stage pixels.
    pub bounds: Option<ShapeBox>,
}

fn overlaps(a: &ShapeBox, b: &ShapeBox) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

struct Content {
    /// Box of everything drawn (None: nothing).
    all: Option<ShapeBox>,
    /// Box of what's opaque enough to see.
    seen: Option<ShapeBox>,
    /// Shapes drawn but see-through.
    clear: Vec<String>,
}

/// What the document needs to answer: how to measure a shape, and where the painted pixels of a pixel drawing are.
pub struct Env<'a> {
    pub kinds: &'a Kinds,
    /// The box of a pixel drawing's painted pixels in art pixels on the grid, shifted by the drawing's own position; None when it's empty.
    pub pixel_box: &'a dyn Fn(&Value) -> Option<ShapeBox>,
}

fn bounds_of(doc: &Value, env: &Env, s: &Value) -> ShapeBox {
    // `shape_bounds` hands instances to `instance_bounds` itself.
    shape_bounds(doc, &env.kinds.shapes, s)
}

/// True when the instance's symbol draws something (an empty symbol isn't a lost drawing).
fn meaningful(doc: &Value, env: &Env, s: &Value) -> bool {
    let b = bounds_of(doc, env, s);
    b.w > 0.0 || b.h > 0.0
}

fn opacity_of(s: &Value) -> f64 {
    s.get("opacity").and_then(Value::as_f64).unwrap_or(1.0)
}

fn content_of(doc: &Value, env: &Env, layer: &Value, d: Option<&Value>) -> Content {
    let none = Content { all: None, seen: None, clear: Vec::new() };
    let Some(d) = d else { return none };
    match jv::s(d, "kind") {
        Some("pixel") => {
            let ps = if jv::s(layer, "kind") == Some("pixel") { jv::f_or(layer, "pixelSize", 1.0) } else { 1.0 };
            let b = (env.pixel_box)(d).map(|r| ShapeBox { x: r.x * ps, y: r.y * ps, w: r.w * ps, h: r.h * ps });
            Content { all: b, seen: b, clear: Vec::new() }
        }
        Some("tilemap") => {
            let any = jv::list(d, "cells").iter().any(|c| c.as_f64().is_none_or(|n| n != 0.0));
            let b = any.then(|| ShapeBox { x: 0.0, y: 0.0, w: jv::f(doc, "width"), h: jv::f(doc, "height") });
            Content { all: b, seen: b, clear: Vec::new() }
        }
        Some("vector") => {
            let shapes: Vec<&Value> = jv::list(d, "shapes").iter().filter(|s| meaningful(doc, env, s)).collect();
            if shapes.is_empty() {
                return none;
            }
            let all: Vec<ShapeBox> = shapes.iter().map(|s| bounds_of(doc, env, s)).collect();
            let seen: Vec<ShapeBox> = shapes.iter().filter(|s| opacity_of(s) > FAINT).map(|s| bounds_of(doc, env, s)).collect();
            Content { all: union_rects(&all), seen: union_rects(&seen), clear: shapes.iter().filter(|s| opacity_of(s) <= FAINT).map(|s| jv::s_or_empty(s, "id").to_string()).collect() }
        }
        _ => none,
    }
}

/// A key that moves (in-betweens into it or out of it): see-through and off-page are on purpose there.
fn moving(layer: &Value, frame: f64) -> bool {
    let Some(i) = cel_at(layer, frame) else { return false };
    let cels = jv::list(layer, "cels");
    let cel = &cels[i];
    if cel.get("tween").is_some_and(|t| !t.is_null()) && next_key(layer, i).is_some() {
        return true;
    }
    cels.iter().find(|c| jv::f(c, "start") + jv::f(c, "length") == jv::f(cel, "start")).is_some_and(|p| p.get("tween").is_some_and(|t| !t.is_null()))
}

fn visible(v: &Value) -> bool {
    v.get("visible").map_or(true, |x| jv::truthy(Some(x)))
}

/// Why the frame looks empty. None when something can be seen on it (nothing is lost), an empty list when nothing is drawn on it at
/// all, otherwise one cause per layer that has a drawing nobody can see, most likely first.
pub fn find_lost(doc: &Value, env: &Env, frame: f64) -> Option<Vec<LostCause>> {
    let page = ShapeBox { x: 0.0, y: 0.0, w: jv::f(doc, "width"), h: jv::f(doc, "height") };
    let mut causes: Vec<LostCause> = Vec::new();
    let mut shown = false;
    let layers = jv::list(doc, "layers");
    for (i, layer) in layers.iter().enumerate() {
        if jv::s(layer, "kind") == Some("camera") || jv::truthy(layer.get("mask")) {
            continue;
        }
        let d = pose_at(env.kinds, doc, layer, frame, 0);
        let c = content_of(doc, env, layer, d.as_deref());
        let Some(all) = c.all else { continue };
        let base = |kind: LostKind, bounds: ShapeBox| LostCause { kind, layer_id: jv::s_or_empty(layer, "id").to_string(), layer_name: jv::s_or_empty(layer, "name").to_string(), folder_id: None, mask_id: None, shape_ids: Vec::new(), bounds: Some(bounds) };
        let around = folder_chain(doc.get("folders"), jv::s(layer, "folder"));
        // The outermost folder that hides it, or fades it right out, is the one to point at.
        let hidden_in = around.iter().find(|f| !visible(f));
        let clear_in = around.iter().find(|f| jv::f_or(f, "opacity", 1.0) <= FAINT);
        if !visible(layer) {
            causes.push(base(LostKind::HiddenLayer, all));
            continue;
        }
        if let Some(f) = hidden_in {
            causes.push(LostCause { folder_id: Some(jv::s_or_empty(f, "id").to_string()), ..base(LostKind::HiddenFolder, all) });
            continue;
        }
        if jv::f_or(layer, "opacity", 1.0) <= FAINT {
            causes.push(base(LostKind::ClearLayer, all));
            continue;
        }
        if let Some(f) = clear_in {
            causes.push(LostCause { folder_id: Some(jv::s_or_empty(f, "id").to_string()), ..base(LostKind::ClearFolder, all) });
            continue;
        }
        // A 'show' mask above it, on the stage or in a folder around it, with nothing drawn where this is, cuts it all away.
        let around_ids: HashSet<&str> = around.iter().map(|f| jv::s_or_empty(f, "id")).collect();
        let mask = layers[i + 1..].iter().find(|m| jv::truthy(m.get("mask")) && visible(m) && jv::s(m, "folder").filter(|s| !s.is_empty()).is_none_or(|f| around_ids.contains(f)));
        if let Some(m) = mask.filter(|m| jv::s(m, "mask") == Some("show")) {
            let md = pose_at(env.kinds, doc, m, frame, 0);
            let mc = content_of(doc, env, m, md.as_deref());
            let area = c.seen.unwrap_or(all);
            if !mc.all.is_some_and(|a| overlaps(&a, &area)) {
                causes.push(LostCause { mask_id: Some(jv::s_or_empty(m, "id").to_string()), ..base(LostKind::Masked, all) });
                continue;
            }
        }
        // A see-through or off-page drawing on a key that moves is on purpose (fading in, flying in): not lost.
        let Some(seen) = c.seen else {
            if moving(layer, frame) {
                shown = true;
            } else {
                causes.push(LostCause { shape_ids: c.clear, ..base(LostKind::ClearShapes, all) });
            }
            continue;
        };
        if !overlaps(&seen, &page) {
            if moving(layer, frame) {
                shown = true;
            } else {
                causes.push(base(LostKind::OffPage, seen));
            }
            continue;
        }
        shown = true;
    }
    if shown {
        return None;
    }
    causes.sort_by_key(|c| ORDER.iter().position(|k| *k == c.kind));
    Some(causes)
}

/// The plain words for a cause, as the hint says it.
pub fn lost_message(c: &LostCause) -> String {
    let name = format!("\"{}\"", c.layer_name);
    match c.kind {
        LostKind::HiddenLayer => format!("Your drawing is here, on the hidden layer {name}."),
        LostKind::HiddenFolder => format!("Your drawing is here, but the folder holding {name} is hidden."),
        LostKind::ClearLayer => format!("Your drawing is here, but layer {name} is fully see-through (opacity 0)."),
        LostKind::ClearFolder => format!("Your drawing is here, but the folder holding {name} is fully see-through (opacity 0)."),
        LostKind::Masked => format!("Your drawing on {name} is here, but a mask above it is hiding all of it."),
        LostKind::ClearShapes => format!("Your drawing on {name} is here, but it is fully see-through (opacity 0)."),
        LostKind::OffPage => format!("Your drawing on {name} is here, but it is off the page."),
    }
}

/// The label of the one-click fix.
pub fn lost_fix_label(c: &LostCause) -> &'static str {
    match c.kind {
        LostKind::HiddenLayer | LostKind::HiddenFolder => "Show it",
        LostKind::ClearLayer | LostKind::ClearFolder | LostKind::ClearShapes => "Make it solid",
        LostKind::Masked => "Turn the mask off",
        LostKind::OffPage => "Bring it back",
    }
}

/// The nearest frame (either way) where something can be seen, or None.
pub fn nearest_shown(doc: &Value, env: &Env, frame: f64) -> Option<f64> {
    let length = jv::f(doc, "length") as i64;
    for k in 1..length {
        for f in [frame as i64 - k, frame as i64 + k] {
            if f >= 0 && f < length && find_lost(doc, env, f as f64).is_none() {
                return Some(f as f64);
            }
        }
    }
    None
}

// ---------------------------------------------------------------- the fix

use crate::edit_ops::js_round;
use crate::path;
use crate::store::{Store, UiPatch, UpdateOpts};
use crate::tl::ops::{Behave, Ops};

/// Puts the drawing back where it can be seen (`fixLost`). One undo step. True when the page should be centred afterwards (a drawing
/// that was off the page was brought onto it).
pub fn fix_lost(store: &mut Store, kinds: &Kinds, c: &LostCause, frame: f64) -> bool {
    let mut recentre = false;
    match c.kind {
        LostKind::HiddenLayer => {
            Ops::new(store, Behave::default()).set_layer_visible(&c.layer_id, true);
        }
        LostKind::ClearLayer => {
            Ops::new(store, Behave::default()).set_layer_opacity(&c.layer_id, 1.0);
        }
        LostKind::Masked => {
            if let Some(m) = &c.mask_id {
                Ops::new(store, Behave::default()).set_layer_visible(m, false);
            }
        }
        LostKind::HiddenFolder | LostKind::ClearFolder => {
            let hidden = c.kind == LostKind::HiddenFolder;
            let Some(fid) = c.folder_id.clone() else { return false };
            store.update(
                if hidden { "Show folder" } else { "Make folder solid" },
                |d| {
                    let key = if hidden { "visible" } else { "opacity" };
                    if d.doc().get("folders").and_then(|f| f.get(&fid)).is_some() {
                        d.set(&path!["folders", fid.as_str()], key, if hidden { Value::Bool(true) } else { jv::num(1.0) });
                    }
                },
                UpdateOpts::default(),
            );
        }
        LostKind::ClearShapes | LostKind::OffPage => {
            let off = c.kind == LostKind::OffPage;
            let (width, height) = (jv::f(store.doc(), "width"), jv::f(store.doc(), "height"));
            let kinds_ref = kinds;
            store.update(
                if off { "Bring drawing onto the page" } else { "Make drawing solid" },
                |d| {
                    let Some(layer) = jv::list(d.doc(), "layers").iter().find(|l| jv::s(l, "id") == Some(c.layer_id.as_str())) else { return };
                    let Some(i) = cel_at(layer, frame) else { return };
                    let did = jv::s_or_empty(&jv::list(layer, "cels")[i], "drawingId").to_string();
                    let Some(dr) = fl_format::packed::drawing(d.doc(), &did) else { return };
                    let dr = &*dr;
                    if jv::s(dr, "kind") != Some("vector") {
                        return;
                    }
                    if !off {
                        let ids: HashSet<&str> = c.shape_ids.iter().map(String::as_str).collect();
                        let hits: Vec<usize> = jv::list(dr, "shapes").iter().enumerate().filter(|(_, s)| ids.contains(jv::s_or_empty(s, "id")) && s.get("opacity").is_some()).map(|(i, _)| i).collect();
                        for k in hits {
                            d.set(&path!["drawings", did.as_str(), "shapes", k], "opacity", jv::num(1.0));
                        }
                        return;
                    }
                    let Some(b) = c.bounds else { return };
                    let m = fl_geom::matrix::translate(js_round(width / 2.0 - (b.x + b.w / 2.0)), js_round(height / 2.0 - (b.y + b.h / 2.0)));
                    let moved = crate::shape_geom::transform_shapes(d.doc(), &kinds_ref.shapes, jv::list(dr, "shapes"), &m);
                    d.set(&path!["drawings", did.as_str()], "shapes", Value::Array(moved));
                },
                UpdateOpts::default(),
            );
            recentre = off;
        }
    }
    store.set_ui(UiPatch { active_layer_id: Some(Some(c.layer_id.clone())), ..Default::default() });
    recentre
}
