//! A symbol with looks of its own (effects, blend modes, clipping, masks) drawn in its own space, then laid on the stage with the copy's
//! matrix (`lookPicture` in `src/core/render.ts`). Effects work in the symbol's own units, so a copy that is stretched one way or leaned over
//! gets a stretched or leaned blur and shadow, and a pixelate or film grain grid turns with a copy that is turned.
//!
//! A copy that is only turned and grown evenly needs none of this (a blur is round whichever way it is turned): the effects are worked
//! out in view pixels with the copy's turn put into the offsets and angles (`fx::Frame::lin`), straight onto the scene. Only the copies that
//! are stretched unevenly or leaned, or turned with a grid effect inside, take the picture route here: the symbol is drawn to a picture of
//! its own on the CPU, kept by what it is made of, and laid with a smooth edge, so the card still has one picture to lay.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use fl_doc::jv::{f_or, list, s};
use fl_doc::shape_geom::shape_bounds;
use fl_doc::shape_kinds::ShapeKinds;
use kurbo::{Affine, Point};
use serde_json::Value;

use crate::build::Builder;
use crate::composite::lin_of;
use crate::cpu::{render_cpu, CpuOptions};
use crate::pixels::Bitmap;

/// The largest side of a symbol picture, in pixels.
const LOOK_MAX: f64 = 4096.0;

/// Pictures made lately, by what they were made from: a copy gliding or turning across the stage reuses one per symbol frame and scale.
const KEPT_BYTES: usize = 96_000_000;

thread_local! {
    static KEEP: RefCell<Vec<(u64, Option<Arc<Bitmap>>)>> = const { RefCell::new(Vec::new()) };
}

/// How far from evenly grown and square a copy's matrix can be, as a share, before it counts as stretched or leaning.
const SLACK: f64 = 0.01;

/// Does a copy under this matrix need its symbol drawn in its own space? Yes when the matrix stretches one way more than the other, or
/// leans (the effects would have to be stretched and leaned too), or turns the copy while a grid effect is inside.
pub fn needs_symbol_space(look: &Value, view: &Affine) -> bool {
    let [a, b, c, d] = lin_of(view);
    let (n1, n2) = (a.hypot(b), c.hypot(d));
    if !(n1 > 1e-9 && n2 > 1e-9) {
        return false;
    }
    let big = n1.max(n2);
    // A hair of difference is the view's own rounding (it snaps each axis to a whole pixel size), not a stretch the person made.
    let sheared = (a * c + b * d).abs() > SLACK * n1 * n2;
    let uneven = (n1 - n2).abs() > SLACK * big;
    if sheared || uneven {
        return true;
    }
    let turned = b.abs() > 1e-9 * big || c.abs() > 1e-9 * big;
    turned && has_grid(look)
}

/// Is a pixelate or film grain switched on anywhere in the symbol's layers or the folders round them?
fn has_grid(look: &Value) -> bool {
    let on = |holder: &Value| list(holder, "effects").iter().any(|e| e.get("on") != Some(&Value::Bool(false)) && matches!(s(e, "kind"), Some("pixelate" | "grain")));
    list(look, "layers").iter().any(on) || look.get("folders").and_then(Value::as_object).is_some_and(|m| m.values().any(on))
}

/// How far past the drawing an effect can paint, in symbol pixels (`effectReach`).
fn reach_of(kind: &str, v: &serde_json::Map<String, Value>) -> f64 {
    let n = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0).abs();
    match kind {
        "blur" => n("radius") * 3.0,
        "glow" => n("size") * 1.5,
        "shadow" => n("x").max(n("y")) + n("softness") * 3.0,
        "outline" => n("width") + 1.0,
        "pixelate" => n("size"),
        "wave" => n("amount") * 1.0f64.hypot(n("ripple") / 100.0) + 1.0,
        "fringe" => n("distance") + 1.0,
        "motionblur" => n("length") + 1.0,
        _ => 0.0,
    }
}

/// A generous reach: every effect in the symbol added up (a layer's and the folders round it), plus one.
fn look_reach(look: &Value) -> f64 {
    let sum = |holder: &Value| -> f64 {
        list(holder, "effects")
            .iter()
            .filter(|e| e.get("on") != Some(&Value::Bool(false)))
            .map(|e| {
                let kind = s(e, "kind").unwrap_or("");
                let mut v = fl_doc::effects::default_values(kind);
                if let Some(o) = e.get("values").and_then(Value::as_object) {
                    for (k, x) in o {
                        v.insert(k.clone(), x.clone());
                    }
                }
                reach_of(kind, &v)
            })
            .sum()
    };
    let layers: f64 = list(look, "layers").iter().map(sum).sum();
    let folders: f64 = look.get("folders").and_then(Value::as_object).map_or(0.0, |m| m.values().map(sum).sum());
    layers + folders + 1.0
}

/// The box the symbol's drawings fill, in symbol pixels (x0, y0, x1, y1); None when it cannot be worked out (a tile map, say).
fn content_box(doc: &Value, look: &Value) -> Option<(f64, f64, f64, f64)> {
    let kinds = ShapeKinds::new();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut grow = |a: f64, b: f64, c: f64, d: f64| {
        x0 = x0.min(a);
        y0 = y0.min(b);
        x1 = x1.max(c);
        y1 = y1.max(d);
    };
    for pl in look.get("drawings").and_then(Value::as_object)?.values() {
        if pl.get("mesh").is_some_and(|m| !m.is_null()) {
            return None;
        }
        let d = pl.get("drawing")?;
        match s(d, "kind") {
            Some("vector") => {
                for sh in list(d, "shapes") {
                    let b = shape_bounds(doc, &kinds, sh);
                    grow(b.x, b.y, b.x + b.w, b.y + b.h);
                }
            }
            Some("pixel") => {
                let ps = f_or(pl, "pixelSize", 1.0);
                let (x, y) = (f_or(d, "x", 0.0), f_or(d, "y", 0.0));
                grow(x, y, x + f_or(d, "width", 0.0) * ps, y + f_or(d, "height", 0.0) * ps);
            }
            _ => return None,
        }
    }
    (x1 >= x0 && y1 >= y0).then_some((x0, y0, x1, y1))
}

fn key_of(look: &Value, k: f64, x: f64, y: f64, w: u32, h: u32) -> u64 {
    let mut hs = DefaultHasher::new();
    look.to_string().hash(&mut hs);
    (k.to_bits(), x.to_bits(), y.to_bits(), w, h).hash(&mut hs);
    hs.finish()
}

impl Builder<'_> {
    /// Draws a symbol with a look in its own space and lays it with `view` (the matrix from its space to the picture). False when it
    /// cannot (the caller then draws it straight onto the scene).
    pub(crate) fn symbol_picture(&mut self, look: &Value, view: Affine, compose: impl FnOnce(&mut Builder<'_>, &Value, Affine)) -> bool {
        let det = view.determinant().abs();
        if !(det > 1e-12) {
            return false;
        }
        // The part of the symbol's space the picture shows: what is in view, and what the symbol fills (and its effects reach).
        let inv = view.inverse();
        let corners = [Point::new(0.0, 0.0), Point::new(self.w, 0.0), Point::new(self.w, self.h), Point::new(0.0, self.h)].map(|p| inv * p);
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in corners {
            (x0, y0, x1, y1) = (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y));
        }
        if let Some((cx0, cy0, cx1, cy1)) = content_box(self.doc, look) {
            let pad = look_reach(look);
            (x0, y0, x1, y1) = (x0.max(cx0 - pad), y0.max(cy0 - pad), x1.min(cx1 + pad), y1.min(cy1 + pad));
        }
        if !(x1 > x0 && y1 > y0 && x0.is_finite() && x1.is_finite() && y0.is_finite() && y1.is_finite()) {
            // Nothing of it is in view.
            return true;
        }
        // Scales snap up to quarter steps, so a copy growing in a tween rebuilds now and then, not every frame.
        let mut k = 2f64.powf((det.sqrt().log2() * 4.0).ceil() / 4.0);
        k = k.clamp(1.0 / 64.0, 16.0).min(LOOK_MAX / (x1 - x0)).min(LOOK_MAX / (y1 - y0));
        let (x, y) = ((x0 * k).floor() / k, (y0 * k).floor() / k);
        let (w, h) = ((((x1 - x) * k).ceil() as u32).max(1), (((y1 - y) * k).ceil() as u32).max(1));
        let id = key_of(look, k, x, y, w, h);
        let kept = KEEP.with(|c| c.borrow().iter().find(|e| e.0 == id).map(|e| e.1.clone()));
        let bitmap = match kept {
            Some(b) => b,
            None => {
                let frame = f_or(look, "frame", self.frame);
                let mut sub = self.sub_builder(w, h, frame);
                compose(&mut sub, look, Affine::new([k, 0.0, 0.0, k, -x * k, -y * k]));
                let made = render_cpu(&sub.scene, CpuOptions::default()).ok().map(|img| Arc::new(Bitmap::new(img.width, img.height, img.rgba)));
                KEEP.with(|c| {
                    let mut c = c.borrow_mut();
                    c.retain(|e| e.0 != id);
                    c.push((id, made.clone()));
                    // The oldest go when they add up to more than the cap.
                    let bytes = |e: &(u64, Option<Arc<Bitmap>>)| e.1.as_ref().map_or(0, |b| b.rgba.len());
                    while c.len() > 1 && c.iter().map(bytes).sum::<usize>() > KEPT_BYTES {
                        c.remove(0);
                    }
                });
                made
            }
        };
        let Some(bitmap) = bitmap else { return false };
        self.image_as((bitmap, view * Affine::new([1.0 / k, 0.0, 0.0, 1.0 / k, x, y])), true);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn look_with(kind: &str) -> Value {
        json!({"frame": 0, "layers": [{"id": "l", "effects": [{"id": "e", "kind": kind, "values": {}}]}], "drawings": {}})
    }

    #[test]
    fn a_stretched_or_leaning_copy_needs_the_symbol_drawn_in_its_own_space() {
        let look = look_with("blur");
        assert!(!needs_symbol_space(&look, &Affine::new([2.0, 0.0, 0.0, 2.0, 5.0, 5.0])), "grown evenly");
        assert!(!needs_symbol_space(&look, &Affine::rotate(0.5)), "only turned, nothing with a grid");
        assert!(!needs_symbol_space(&look, &Affine::new([5.0234375, 0.0, 0.0, 5.0208333, 1.0, 1.0])), "the view's own rounding is not a stretch");
        assert!(needs_symbol_space(&look, &Affine::new([2.0, 0.0, 0.0, 1.0, 0.0, 0.0])), "stretched one way");
        assert!(needs_symbol_space(&look, &Affine::new([1.0, 0.0, 0.5, 1.0, 0.0, 0.0])), "leaning");
    }

    #[test]
    fn a_turned_copy_with_a_grid_effect_needs_it_too() {
        let pix = look_with("pixelate");
        let grain = look_with("grain");
        assert!(needs_symbol_space(&pix, &Affine::rotate(0.4)));
        assert!(needs_symbol_space(&grain, &Affine::rotate(0.4)));
        assert!(!needs_symbol_space(&pix, &Affine::scale(3.0)), "not turned, the grid is already square to the view");
        let off = json!({"frame": 0, "layers": [{"id": "l", "effects": [{"id": "e", "kind": "pixelate", "on": false}]}], "drawings": {}});
        assert!(!needs_symbol_space(&off, &Affine::rotate(0.4)), "switched off");
    }

    #[test]
    fn effects_reach_past_the_drawing() {
        let look = json!({"layers": [{"effects": [{"kind": "blur", "values": {"radius": 4}}, {"kind": "shadow", "values": {"x": 5, "y": 2, "softness": 2}}]}]});
        // 12 for the blur, 5 + 6 for the shadow, and one.
        assert_eq!(look_reach(&look), 24.0);
    }
}
