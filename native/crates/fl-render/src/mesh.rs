//! Bent (mesh) drawings: a layer that follows several bones at once is drawn through a triangle mesh, each triangle showing its
//! piece of the art at rest laid onto where the triangle is now (`drawMeshed` in `src/core/render.ts`).
//!
//! Today's code draws the art at rest into a picture and cuts a piece of the picture out for each triangle. This draws the art
//! itself, through each triangle's map, cut to that triangle: the same picture, with the edges cut sharply at any zoom rather than
//! resampled from a picture, and nothing to keep between frames. A triangle only draws the shapes that can reach it, so a
//! sleeve cut into two hundred triangles does not draw its whole drawing two hundred times.
//!
//! As there, each triangle is grown a little (0.6 of a pixel) so neighbours overlap and no hairline shows between them.

use std::sync::{Arc, LazyLock, Mutex};

use fl_doc::jv::{list, s};
use fl_doc::rig::triangle_transform;
use fl_doc::shape_geom::{inflate_rect, shape_bounds};
use fl_doc::shape_kinds::{ShapeBox, ShapeKinds};
use kurbo::{Affine, BezPath, Point};
use serde_json::Value;
use vello::peniko::BlendMode;

use crate::build::Builder;
use crate::cache::Hasher;
use crate::cpu::{render_cpu, CpuOptions};
use crate::pixels::Bitmap;
use crate::scene::Op;

/// A bent drawing with at least this many shapes is drawn once, at rest, to a picture, and each triangle shows its piece of the
/// picture (as today's does), rather than drawing the shapes again for every triangle on every frame. Fewer are cheaper drawn as they
/// are, and stay sharp at any zoom.
pub const HEAVY: usize = 64;

static HEAVY_FROM: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(HEAVY);

/// Changes how many shapes make a bent drawing heavy (the examples set it to see the cost of drawing the shapes for every triangle).
pub fn set_heavy_from(n: usize) {
    HEAVY_FROM.store(n, std::sync::atomic::Ordering::Relaxed);
}
static DIRECT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Whether a bent layer is drawn straight from its drawing in the document (the default), or as `pose_at` hands it back, copied into a
/// posed group (how it was; the tests turn this off to see that both draw the same picture).
pub fn set_direct(on: bool) {
    DIRECT.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn direct() -> bool {
    DIRECT.load(std::sync::atomic::Ordering::Relaxed)
}

/// The most pictures of bent drawings kept, and the most bytes they take together.
const KEPT: usize = 6;
const KEPT_BYTES: usize = 128_000_000;
/// The biggest side of the picture, in pixels.
const MAX_SIDE: f64 = 4096.0;

/// A bent drawing's picture at rest: where its corner sits in the drawing's own space, and how many of its pixels make one unit.
#[derive(Clone)]
pub struct Rest {
    pub bitmap: Arc<Bitmap>,
    pub x: f64,
    pub y: f64,
    pub k: f64,
}

thread_local! {
    static STAMP: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Puts the document's stamp (`Store::stamp`) on the scenes this thread builds until the guard is dropped. The caller promises that the
/// document it hands the builder is exactly the one the stamp names, so a picture made under a stamp is known to be of the same
/// drawing the next time the stamp comes round, without going through the drawing to check. Without a stamp the drawing is compared.
pub fn doc_stamp(stamp: u64) -> StampGuard {
    StampGuard(STAMP.with(|s| s.replace(stamp)))
}

/// Takes the stamp off again (and gives back the one before it).
pub struct StampGuard(u64);

impl Drop for StampGuard {
    fn drop(&mut self) {
        STAMP.with(|s| s.set(self.0));
    }
}

/// A picture kept, with a small key to find it by and the drawing it was made from (the drawing itself, so what is asked for can be
/// checked against it: equal values are the same drawing however many copies there are, and this is far cheaper than hashing every point).
struct Kept {
    key: u128,
    /// The stamp of the document it was made under (0 for none).
    stamp: u64,
    drawing: Arc<Value>,
    rest: Rest,
}

static KEEP: LazyLock<Mutex<Vec<Kept>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// How many pictures of bent drawings have been made, for the tests.
pub static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Whether a shape is a plain stroke, fill or path (no repeat, no effects): the kinds that are the same on every frame.
fn is_plain(sh: &Value) -> bool {
    matches!(s(sh, "type"), Some("stroke" | "fill" | "path")) && !sh.get("repeat").is_some_and(|r| !r.is_null()) && !sh.get("effects").is_some_and(|x| !x.is_null())
}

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
        // A heavy drawing of plain shapes is laid from a picture of it at rest.
        let rest = if vector && shapes.len() >= HEAVY_FROM.load(std::sync::atomic::Ordering::Relaxed) && shapes.iter().all(|sh| is_plain(sh)) { self.rest_picture(d, &shapes, &src, scale) } else { None };
        let boxes = if rest.is_some() { Vec::new() } else { reach_boxes(self.doc, &shapes) };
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
            if let Some(r) = &rest {
                self.scene.ops.push(Op::PushLayer { clip: Some(clip), blend: BlendMode::default(), alpha: 1.0 });
                self.image_as((r.bitmap.clone(), m * Affine::new([1.0 / r.k, 0.0, 0.0, 1.0 / r.k, r.x, r.y])), true);
            } else if vector {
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

    /// The drawing at rest as a picture, made once and kept by what it is made of (None when it cannot be made). Scales snap to powers of
    /// two, so zooming does not draw it again at every step.
    fn rest_picture(&mut self, d: &Value, shapes: &[&Value], src: &[f64], scale: f64) -> Option<Rest> {
        let k = 2f64.powf(scale.max(0.01).log2().ceil().clamp(-2.0, 3.0));
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in src.chunks_exact(2) {
            (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
        }
        if !(x1 > x0 && y1 > y0 && x0.is_finite() && x1.is_finite() && y0.is_finite() && y1.is_finite()) {
            return None;
        }
        let pad = 2.0;
        let (w, h) = (((x1 - x0) * k).ceil().clamp(1.0, MAX_SIDE) + pad * 2.0, ((y1 - y0) * k).ceil().clamp(1.0, MAX_SIDE) + pad * 2.0);
        // The key is cheap: the drawing's name, the names of its shapes and the size of the picture, not every point of them.
        let mut hs = Hasher::default();
        hs.str(s(d, "id").unwrap_or(""));
        hs.u64(shapes.len() as u64);
        for sh in shapes {
            hs.str(s(sh, "id").unwrap_or(""));
        }
        for v in [k, x0, y0, x1, y1] {
            hs.f64(v);
        }
        let key = hs.key();
        let stamp = STAMP.with(|s| s.get());
        {
            // Under a stamp that has been seen, the drawing is the same by the caller's word. Otherwise it is compared with the one the
            // picture was made from (as slow as hashing it, 6 to 8 ms for 4,000 strokes, but right with no stamp to go by).
            let mut keep = KEEP.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(hit) = keep.iter_mut().find(|e| e.key == key && ((stamp != 0 && e.stamp == stamp) || *e.drawing == *d)) {
                // Checked just now, so the next frame under this stamp need not.
                if stamp != 0 {
                    hit.stamp = stamp;
                }
                return Some(hit.rest.clone());
            }
        }
        let mut sub = self.sub_builder(w as u32, h as u32, self.frame);
        sub.shapes_drawn(shapes, &Affine::new([k, 0.0, 0.0, k, pad - x0 * k, pad - y0 * k]));
        if sub.seams {
            let strokes = std::mem::take(&mut sub.strokes);
            crate::seams::fix(&mut sub.scene.ops, 0, &strokes);
        }
        let img = render_cpu(&sub.scene, CpuOptions::default()).ok()?;
        let made = Rest { bitmap: Arc::new(Bitmap::new(img.width, img.height, img.rgba)), x: x0 - pad / k, y: y0 - pad / k, k };
        MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut keep = KEEP.lock().unwrap_or_else(|e| e.into_inner());
        keep.push(Kept { key, stamp, drawing: Arc::new(d.clone()), rest: made.clone() });
        while keep.len() > KEPT || (keep.len() > 1 && keep.iter().map(|e| e.rest.bitmap.rgba.len()).sum::<usize>() > KEPT_BYTES) {
            keep.remove(0);
        }
        Some(made)
    }
}
