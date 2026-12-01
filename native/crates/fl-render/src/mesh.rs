//! Bent (mesh) drawings: a layer that follows several bones at once is drawn through a triangle mesh, each triangle showing its
//! piece of the art at rest laid onto where the triangle is now (`drawMeshed` in `src/core/render.ts`).
//!
//! Today's code draws the art at rest into a picture and cuts a piece of the picture out for each triangle. This draws the art
//! itself, through each triangle's map, cut to that triangle: the same picture, with the edges cut sharply at any zoom rather than
//! resampled from a picture, and nothing to keep between frames. A triangle only draws the shapes that can reach it, so a
//! sleeve cut into two hundred triangles does not draw its whole drawing two hundred times.
//!
//! As there, each triangle is grown a little (0.6 of a pixel) so neighbours overlap and no hairline shows between them.

use fl_doc::jv::{list, s};
use fl_doc::rig::triangle_transform;
use fl_doc::shape_geom::{inflate_rect, shape_bounds};
use fl_doc::shape_kinds::{ShapeBox, ShapeKinds};
use kurbo::{Affine, BezPath, Point};
use serde_json::Value;
use vello::peniko::BlendMode;

use crate::build::Builder;
use crate::scene::Op;

fn nums(v: &Value, key: &str) -> Vec<f64> {
    list(v, key).iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()
}

/// How much further than its box a shape's ink is counted as reaching (anti-aliasing, a tip's spread).
const REACH: f64 = 2.0;

/// Whether two boxes touch.
pub fn meets(a: &ShapeBox, b: &ShapeBox) -> bool {
    a.x <= b.x + b.w && b.x <= a.x + a.w && a.y <= b.y + b.h && b.y <= a.y + a.h
}

/// The box each shape's ink can reach (None for shapes it is not worked out for: repeats, effects, other kinds), for cutting a
/// drawing down to the shapes that matter to one triangle.
pub fn reach_boxes(doc: &Value, shapes: &[&Value]) -> Vec<Option<ShapeBox>> {
    let kinds = ShapeKinds::new();
    shapes
        .iter()
        .map(|sh| {
            let plain = matches!(s(sh, "type"), Some("stroke" | "fill" | "path")) && !sh.get("repeat").is_some_and(|r| !r.is_null()) && !sh.get("effects").is_some_and(|x| !x.is_null());
            plain.then(|| inflate_rect(&shape_bounds(doc, &kinds, sh), REACH))
        })
        .collect()
}

/// The box of a triangle given as `[x0, y0, x1, y1, x2, y2]`.
pub fn triangle_box(t: &[f64; 6]) -> ShapeBox {
    let (x, y) = (t[0].min(t[2]).min(t[4]), t[1].min(t[3]).min(t[5]));
    ShapeBox { x, y, w: t[0].max(t[2]).max(t[4]) - x, h: t[1].max(t[3]).max(t[5]) - y }
}

/// The shapes whose boxes meet `reach`.
pub fn picked<'v>(shapes: &[&'v Value], boxes: &[Option<ShapeBox>], reach: &ShapeBox) -> Vec<&'v Value> {
    shapes.iter().zip(boxes).filter(|(_, bx)| bx.as_ref().is_none_or(|bx| meets(bx, reach))).map(|(sh, _)| *sh).collect()
}

impl Builder<'_> {
    /// Draws `d` (at rest) bent through `mesh` (`{ src, dst, triangles }`, rest points, posed points, three indices a triangle),
    /// with `inner` taking the posed space to the picture.
    pub(crate) fn mesh_drawing(&mut self, d: &Value, inner: &Affine, ps: f64, frame: f64, mesh: &Value) {
        let (src, dst, tri) = (nums(mesh, "src"), nums(mesh, "dst"), nums(mesh, "triangles"));
        let [a, b, c, e, ..] = inner.as_coeffs();
        let scale = match (a * e - b * c).abs().sqrt() {
            k if k.is_finite() && k > 0.0 => k,
            _ => 1.0,
        };
        let grow = 0.6 / scale;
        // Vector art is cut to the shapes that reach each triangle; anything else (a pixel drawing) is drawn whole.
        let vector = s(d, "kind") == Some("vector");
        let shapes = if vector { self.shapes_of(d) } else { Vec::new() };
        let boxes = reach_boxes(self.doc, &shapes);
        let (w, h) = (self.w, self.h);
        for k in tri.chunks_exact(3) {
            let at = |i: f64| (i * 2.0) as usize;
            let (ia, ib, ic) = (at(k[0]), at(k[1]), at(k[2]));
            if [ia, ib, ic].iter().any(|i| i + 1 >= src.len() || i + 1 >= dst.len()) {
                continue;
            }
            let s6 = [src[ia], src[ia + 1], src[ib], src[ib + 1], src[ic], src[ic + 1]];
            let t6 = [dst[ia], dst[ia + 1], dst[ib], dst[ib + 1], dst[ic], dst[ic + 1]];
            if s6.iter().chain(&t6).any(|x| !x.is_finite()) {
                continue;
            }
            let Some(am) = triangle_transform(&s6, &t6) else { continue };
            // The triangle where it is now, each corner pushed out from the middle by `grow`.
            let (cx, cy) = ((t6[0] + t6[2] + t6[4]) / 3.0, (t6[1] + t6[3] + t6[5]) / 3.0);
            let mut clip = BezPath::new();
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for i in 0..3 {
                let (dx, dy) = (t6[i * 2] - cx, t6[i * 2 + 1] - cy);
                let len = dx.hypot(dy);
                let len = if len == 0.0 { 1.0 } else { len };
                let p = *inner * Point::new(t6[i * 2] + dx / len * grow, t6[i * 2 + 1] + dy / len * grow);
                (x0, y0, x1, y1) = (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y));
                if i == 0 {
                    clip.move_to(p);
                } else {
                    clip.line_to(p);
                }
            }
            clip.close_path();
            if x1 < 0.0 || y1 < 0.0 || x0 > w || y0 > h {
                continue;
            }
            let m = *inner * Affine::new(am);
            if vector {
                let picked = picked(&shapes, &boxes, &triangle_box(&s6));
                if picked.is_empty() {
                    continue;
                }
                self.scene.ops.push(Op::PushLayer { clip: Some(clip), blend: BlendMode::default(), alpha: 1.0 });
                self.shapes_drawn(&picked, &m);
            } else {
                self.scene.ops.push(Op::PushLayer { clip: Some(clip), blend: BlendMode::default(), alpha: 1.0 });
                self.drawing(d, &m, ps, frame);
            }
            self.scene.ops.push(Op::PopLayer);
        }
    }
}
