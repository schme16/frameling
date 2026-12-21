//! The scene builder: a document, a frame and a view in, draw ops out (`src/core/render.ts` and what it calls).
//!
//! Posing (instances, tweens, repeats, tips, trims) comes from fl-doc, outlines and line styles from fl-geom. This file only
//! decides what to draw and in what order, and composes every matrix in f64 so the ops hold view-sized numbers.

use fl_doc::camera::{camera_view_at, layer_camera_matrix};
use fl_doc::folders::layer_tree;
use fl_doc::gradient::rgba;
use fl_doc::jv::{self, f_or, list, s};
use fl_doc::pose::{pose_at, Kinds};
use fl_format::load::Blobs;
use fl_format::types::{FillShape, Gradient as FGradient, GradientKind, LineCap, LineJoin, PathShape, PathStroke, StrokeShape, SubPath};
use fl_geom::bezier::sp_points;
use fl_geom::bristle_live::BristlesNow;
use fl_geom::line_style::{dash_offset_px, dash_px, expand_stroke, has_line_style, ExpandOptions};
use fl_geom::outline::compute_outline;
use rayon::prelude::*;
use std::collections::HashSet;
use std::sync::Arc;
use kurbo::{Affine, BezPath, Cap, Dashes, Join, Point, Rect, Shape, Stroke, StrokeOpts};
use serde_json::Value;
use vello::peniko::color::{AlphaColor, Srgb};
use vello::peniko::{BlendMode, ColorStop, ColorStops, Compose, Extend, Fill, Gradient, InterpolationAlphaSpace, Mix};

use crate::cache::{self, Fresh, Hasher};
use crate::pixels;

thread_local! {
    /// The bitmaps of colour letters, made once each so a card can tell it has seen them (kept by the address of the pixels, which the
    /// text code holds on to as long as they are here).
    static EMOJI: std::cell::RefCell<std::collections::HashMap<usize, (Arc<Vec<u8>>, Arc<pixels::Bitmap>)>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

fn emoji_bitmap(c: &fl_text::draw::ColourPiece) -> Arc<pixels::Bitmap> {
    EMOJI.with(|e| {
        let mut e = e.borrow_mut();
        if e.len() > 500 {
            e.clear();
        }
        e.entry(Arc::as_ptr(&c.rgba) as usize).or_insert_with(|| (c.rgba.clone(), Arc::new(pixels::Bitmap::shared(c.width, c.height, c.rgba.clone(), None)))).1.clone()
    })
}
use crate::scene::{Op, Paint, RenderOptions, Scene, SharedPath, View};

/// A frame of a document as ops.
pub fn build_scene(doc: &Value, frame: f64, opts: &RenderOptions, view: &View) -> Scene {
    build_scene_blobs(doc, &Blobs::new(), frame, opts, view)
}

/// Shapes of one drawing to leave out of a scene, by id (the page without the shapes a move is carrying: the document itself is not
/// copied or changed, and the shapes that stay are looked up in the caches as ever, since the caches are keyed by the shape).
#[derive(Clone, Copy, Debug)]
pub struct Leave<'a> {
    /// The drawing's id.
    pub drawing: &'a str,
    /// The ids of the shapes to leave out.
    pub shapes: &'a HashSet<String>,
}

/// A frame of a document as ops, with the bytes its pixel drawings keep outside the document (`Loaded::blobs`).
pub fn build_scene_blobs(doc: &Value, blobs: &Blobs, frame: f64, opts: &RenderOptions, view: &View) -> Scene {
    build_scene_leaving(doc, blobs, frame, opts, view, None)
}

/// `build_scene_blobs` without some shapes of one drawing (`Leave`).
pub fn build_scene_leaving(doc: &Value, blobs: &Blobs, frame: f64, opts: &RenderOptions, view: &View, leave: Option<Leave>) -> Scene {
    cache::frame(|cache| {
        let mut b = Builder::new(doc, blobs, frame, opts, view, cache);
        b.leave = leave;
        b.frame(opts, Affine::new(view.transform));
        if opts.dither {
            crate::dither::dither_gradients(&mut b.scene, cache, &mut b.fresh);
        }
        (b.scene, b.fresh)
    })
}

/// Some of a frame's layers drawn plain, one after another and in the order given: the ghosts of the onion skin, the empty frame
/// ghost and the light table. The drawings are posed at `frame`, and moved by the camera as it is at `camera_frame` (the frame on
/// screen), at full strength: no layer opacity, blend, clipping, mask or effects (the canvas shows ghosts as plain shapes).
pub fn build_ghost_scene(doc: &Value, blobs: &Blobs, frame: f64, camera_frame: f64, layer_ids: &[&str], opts: &RenderOptions, view: &View) -> Scene {
    build_ghost_scene_leaving(doc, blobs, frame, camera_frame, layer_ids, opts, view, None)
}

/// `build_ghost_scene` without some shapes of one drawing (`Leave`).
#[allow(clippy::too_many_arguments)]
pub fn build_ghost_scene_leaving(doc: &Value, blobs: &Blobs, frame: f64, camera_frame: f64, layer_ids: &[&str], opts: &RenderOptions, view: &View, leave: Option<Leave>) -> Scene {
    cache::frame(|cache| {
        let mut b = Builder::new(doc, blobs, frame, opts, view, cache);
        b.leave = leave;
        let cam = if opts.camera { camera_view_at(doc, camera_frame) } else { None };
        for id in layer_ids {
            if let Some(l) = list(doc, "layers").iter().find(|l| s(l, "id") == Some(id)) {
                b.layer_content(l, Affine::new(view.transform), cam.as_ref());
            }
        }
        if opts.dither {
            crate::dither::dither_gradients(&mut b.scene, cache, &mut b.fresh);
        }
        (b.scene, b.fresh)
    })
}

/// A brush stroke worked out: its path in the view (None when nothing of it shows).
type Stroke1 = Option<SharedPath>;

/// What working out a brush stroke's path needs, apart from the stroke: the caches, the cut and the view. Separate from the
/// builder so it can go to many threads.
struct StrokeCtx<'a> {
    cache: &'a cache::Reader,
    flatten: Option<f64>,
    w: f64,
    h: f64,
    m: Affine,
}

impl StrokeCtx<'_> {
    /// One brush stroke's path in the view: from the caches when it is there, otherwise worked out (its outline in its own space,
    /// then moved, cut into straight pieces and left out if none of it is in view) and noted for the caches. Reads the shape
    /// itself, so it can run on many threads.
    fn path_of(&self, sh: &Value, fresh: &mut Fresh) -> Stroke1 {
        let (cache, m) = (self.cache, &self.m);
        // What the outline is worked out from: all of the shape but its name and its paint.
        let mut h = Hasher::default();
        h.value(sh, &["id", "color", "opacity", "effects"]);
        let local_key = h.key();
        h.u64(self.flatten.map_or(0, f64::to_bits));
        h.u64(self.w.to_bits());
        h.u64(self.h.to_bits());
        let mut hm = Hasher::default();
        for c in m.as_coeffs() {
            h.f64(c);
            hm.f64(c);
        }
        hm.u64(self.flatten.map_or(0, f64::to_bits));
        hm.u64(self.w.to_bits());
        hm.u64(self.h.to_bits());
        let mat_key = hm.key() as u64;
        let view_key = h.key();
        fresh.view(mat_key);
        if let Some(path) = cache.path(view_key) {
            return path;
        }
        let local = match cache.outline(local_key) {
            Some(p) => p,
            None => match <StrokeShape as serde::Deserialize>::deserialize(sh) {
                Ok(t) => {
                    let p = Arc::new(outline_path(&compute_outline(&t, false)));
                    fresh.outline(local_key, p.clone());
                    p
                }
                // Not a stroke it can read: nothing is drawn, and that is kept too.
                Err(_) => {
                    fresh.path(view_key, None);
                    return None;
                }
            },
        };
        let path = match self.flatten.and_then(|tol| flat_scale(m).map(|s| (tol, s))) {
            // Cut into straight pieces in the outline's own space, fine enough for the view's scale (and a little more, up to the
            // next step of `flat_scale`), and kept: a pan or a small zoom only moves the pieces, it does not cut the curves again.
            Some((tol, s)) => {
                let tol_local = tol / s;
                let flat_key = stroke_flat_key(local_key, tol_local);
                let flat = match cache.outline(flat_key) {
                    Some(f) => f,
                    None => {
                        let mut flat = BezPath::new();
                        kurbo::flatten(local.iter(), tol_local, |el| flat.push(el));
                        let f = Arc::new(flat);
                        fresh.outline(flat_key, f.clone());
                        f
                    }
                };
                moved_in_view(&flat, m, self.w, self.h)
            }
            None => to_view(&(*m * &*local), self.flatten, self.w, self.h),
        }
        .map(SharedPath::from);
        // A path is kept for this exact view only when the last frame had the same view: while the view moves (a pan, a zoom) nothing
        // would find it again, and keeping every stroke's path for every view fills the caches with paths for the trash.
        if cache.saw_view(mat_key) {
            fresh.path(view_key, path.clone());
        }
        path
    }
}

/// How fine a stroke's outline must be cut for a view, as the biggest scale the view's matrix puts on it (a squash or a stretch
/// counts at its longest), taken up to the next step of a quarter of an octave, so a zoom of a few per cent finds the cut it needs.
/// Whole scales (1, 2, 4, 0.5) are steps themselves, so the usual exports cut exactly as the view would. None when the matrix has no
/// usable scale.
fn flat_scale(m: &Affine) -> Option<f64> {
    let [a, b, c, d] = [m.as_coeffs()[0], m.as_coeffs()[1], m.as_coeffs()[2], m.as_coeffs()[3]];
    let (p, q) = (a * a + b * b + c * c + d * d, ((a * a + b * b - c * c - d * d).powi(2) + 4.0 * (a * c + b * d).powi(2)).sqrt());
    let s = ((p + q) / 2.0).sqrt();
    if !(s.is_finite() && s > 1e-9 && s < 1e9) {
        return None;
    }
    Some(((s.log2() * 4.0 - 1e-9).ceil() / 4.0).exp2())
}

/// A stroke's already-flat outline moved into the view; None when it is empty or none of it can show (as `to_view`).
fn moved_in_view(flat: &BezPath, m: &Affine, w: f64, h: f64) -> Option<BezPath> {
    use kurbo::PathEl;
    if flat.elements().is_empty() {
        return None;
    }
    // The box of the pieces, through the matrix, says early that nothing shows (a straight-pieced path's control box is its own box).
    let bb = flat.control_box();
    let corners = [*m * Point::new(bb.x0, bb.y0), *m * Point::new(bb.x1, bb.y0), *m * Point::new(bb.x0, bb.y1), *m * Point::new(bb.x1, bb.y1)];
    let (x0, x1) = corners.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.x), hi.max(p.x)));
    let (y0, y1) = corners.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
    if x1 < -2.0 || y1 < -2.0 || x0 > w + 2.0 || y0 > h + 2.0 {
        return None;
    }
    // Moved in one pass that also finds the box the moved path really has, which decides as `to_view` does.
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut grow = |p: Point| {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    };
    let moved: Vec<PathEl> = flat
        .elements()
        .iter()
        .map(|el| {
            let el = *m * *el;
            match el {
                PathEl::MoveTo(p) | PathEl::LineTo(p) => grow(p),
                PathEl::QuadTo(p, q) => {
                    grow(p);
                    grow(q);
                }
                PathEl::CurveTo(p, q, r) => {
                    grow(p);
                    grow(q);
                    grow(r);
                }
                PathEl::ClosePath => {}
            }
            el
        })
        .collect();
    if x1 < -2.0 || y1 < -2.0 || x0 > w + 2.0 || y0 > h + 2.0 {
        return None;
    }
    Some(BezPath::from_vec(moved))
}

/// A view-space path as it is drawn: cut into straight pieces (when the builder does that), or None when it is empty or none of
/// it can show.
fn to_view(path: &BezPath, flatten: Option<f64>, w: f64, h: f64) -> Option<BezPath> {
    if path.elements().is_empty() {
        return None;
    }
    let bb = path.control_box();
    if bb.x1 < -2.0 || bb.y1 < -2.0 || bb.x0 > w + 2.0 || bb.y0 > h + 2.0 {
        return None;
    }
    Some(match flatten {
        Some(tol) => {
            let mut flat = BezPath::new();
            kurbo::flatten(path.iter(), tol, |el| flat.push(el));
            flat
        }
        None => path.clone(),
    })
}

/// A drawing with at least this many shapes has its strokes worked out on several threads, in chunks of `CHUNK`.
const PARALLEL_FROM: usize = 64;
const CHUNK: usize = 16;

pub(crate) struct Builder<'a> {
    pub(crate) doc: &'a Value,
    /// Shapes of one drawing not to draw.
    leave: Option<Leave<'a>>,
    blobs: &'a Blobs,
    pub(crate) frame: f64,
    /// Inside a symbol with a look: the linear part of the matrix from its space to the view (see `fx::Frame::lin`).
    pub(crate) sym_lin: Option<[f64; 4]>,
    kinds: Kinds,
    pub(crate) scene: Scene,
    pub(crate) w: f64,
    pub(crate) h: f64,
    flatten: Option<f64>,
    pub(crate) seams: bool,
    cache: &'a cache::Reader,
    /// What this frame worked out that the caches did not have, added to them when the frame is done.
    pub(crate) fresh: Fresh,
    /// The ops (of the layer being drawn) that are brush strokes, which the seam fix leaves alone.
    pub(crate) strokes: Vec<usize>,
    /// When this frame began, for the time paper tooth may spend (`tooth.rs`).
    tooth_started: std::time::Instant,
    tooth_slice_ms: f64,
    tooth_hold: bool,
    tooth_gpu: bool,
}

impl<'a> Builder<'a> {
    /// A builder of its own for a picture of a different size (a symbol drawn in its own space, `symbol_space.rs`): the same document,
    /// pixels and caches, an empty scene.
    pub(crate) fn sub_builder(&self, width: u32, height: u32, frame: f64) -> Builder<'a> {
        Builder { doc: self.doc, leave: None, blobs: self.blobs, frame, sym_lin: None, kinds: kinds(), scene: Scene { width, height, ..Default::default() }, w: width as f64, h: height as f64, flatten: self.flatten, seams: self.seams, cache: self.cache, fresh: Fresh::default(), strokes: Vec::new(), tooth_started: self.tooth_started, tooth_slice_ms: self.tooth_slice_ms, tooth_hold: self.tooth_hold, tooth_gpu: false }
    }

    fn new(doc: &'a Value, blobs: &'a Blobs, frame: f64, opts: &RenderOptions, view: &View, cache: &'a cache::Reader) -> Builder<'a> {
        Builder { doc, leave: None, blobs, frame, sym_lin: None, kinds: kinds(), scene: Scene { width: view.width, height: view.height, ..Default::default() }, w: view.width as f64, h: view.height as f64, flatten: Some(opts.flatten).filter(|t| *t > 0.0), seams: opts.seams, cache, fresh: Fresh::default(), strokes: Vec::new(), tooth_started: std::time::Instant::now(), tooth_slice_ms: crate::tooth::slice_ms(), tooth_hold: crate::tooth::hold(), tooth_gpu: crate::tooth::gpu() }
    }
}

/// The shape kinds the picture knows how to pose: text (animated text carries its frame) and particles (the time, and a symbol's pictures).
fn kinds() -> Kinds {
    fl_particles::kind::kinds()
}

/// The colour of a CSS hex string, with `alpha` times its own alpha.
fn colour(c: &str, alpha: f64) -> AlphaColor<Srgb> {
    let [r, g, b, a] = rgba(c);
    AlphaColor::new([(r / 255.0) as f32, (g / 255.0) as f32, (b / 255.0) as f32, (a / 255.0 * alpha.clamp(0.0, 1.0)) as f32])
}

pub(crate) fn rect_path(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
    Rect::new(x0, y0, x1, y1).to_path(0.1)
}

/// How much a matrix scales lengths (the square root of its area factor).
fn scale_of(m: &Affine) -> f64 {
    let c = m.as_coeffs();
    (c[0] * c[3] - c[1] * c[2]).abs().sqrt()
}

impl Builder<'_> {
    pub(crate) fn flag(&mut self, what: &str) {
        self.scene.unsupported.insert(what.to_string());
    }

    // ------------------------------------------------------------ the frame

    fn frame(&mut self, opts: &RenderOptions, view: Affine) {
        if opts.background && jv::has(self.doc, "background") {
            let c = colour(s(self.doc, "background").unwrap_or("#000000"), 1.0);
            if c.components[3] > 0.0 {
                let p = rect_path(0.0, 0.0, f_or(self.doc, "width", 0.0), f_or(self.doc, "height", 0.0));
                self.fill(&p.transformed(&view), Fill::NonZero, Paint::Solid(c), &view);
            }
        }
        let cam = if opts.camera { camera_view_at(self.doc, self.frame) } else { None };
        let tree = layer_tree(self.doc);
        self.tree(&tree, opts, view, cam.as_ref());
    }

    /// One layer's drawing at full strength: through its camera, posed at the frame. Opacity, blend, clipping and masks are the
    /// plan's business (`composite.rs`).
    pub(crate) fn layer_content(&mut self, l: &Value, view: Affine, cam: Option<&Value>) {
        let kind = s(l, "kind").unwrap_or("vector");
        if kind == "camera" {
            return;
        }
        let m = match layer_camera_matrix(self.doc, l, cam) {
            Some(c) => view * Affine::new(c),
            None => view,
        };
        // A layer bent by a mesh is drawn straight from its drawing in the document (no copy of it for every frame).
        let bent = if crate::mesh::direct() { fl_doc::pose::bent_at(&self.kinds, self.doc, l, self.frame) } else { None };
        let posed = match bent {
            Some(_) => None,
            None => match pose_at(&self.kinds, self.doc, l, self.frame, 0) {
                Some(d) => Some(d),
                None => return,
            },
        };
        let ps = if kind == "vector" { 1.0 } else { f_or(l, "pixelSize", 1.0) };
        let start = self.scene.ops.len();
        self.strokes.clear();
        match (&bent, &posed) {
            (Some(b), _) => self.mesh_drawing(&b.drawing, &m, b.pixel_size, self.frame, &b.mesh),
            (None, Some(d)) => self.drawing(d, &m, ps, self.frame),
            (None, None) => {}
        }
        if self.seams {
            crate::seams::fix(&mut self.scene.ops, start, &self.strokes);
        }
    }

    // ------------------------------------------------------------ drawings and shapes

    /// One drawing: `ps` is its layer's pixel size, `frame` the frame tilemaps animate on (a symbol's own inside a symbol).
    pub(crate) fn drawing(&mut self, d: &Value, m: &Affine, ps: f64, frame: f64) {
        match s(d, "kind") {
            Some("vector") => {
                let shapes = self.shapes_of(d);
                // Shape effects work at the drawing's own frame (a symbol's inside a symbol).
                let saved = std::mem::replace(&mut self.frame, frame);
                self.shapes_drawn(&shapes, m);
                self.frame = saved;
            }
            Some("pixel") => {
                if let Some(p) = pixels::pixel_drawing_cached(d, self.blobs, ps, m, (self.w, self.h), Some((self.cache, &mut self.fresh))) {
                    self.image(p);
                }
                // Pixel text kept as words, over the drawing's own pixels (less a text being typed into, as a move leaves shapes out).
                if d.get("texts").is_some() {
                    let leave = self.leave.filter(|l| s(d, "id") == Some(l.drawing)).map(|l| l.shapes);
                    let placed = pixels::pixel_texts_cached(d, ps, m, (self.w, self.h), Some((self.cache, &mut self.fresh)), &|id| leave.is_some_and(|h| h.contains(id)));
                    for p in placed {
                        self.image(p);
                    }
                }
            }
            Some("tilemap") => {
                let placed = pixels::tilemap_cached(self.doc, self.blobs, d, frame, ps, m, (self.w, self.h), Some((self.cache, &mut self.fresh)));
                for p in placed {
                    self.image(p);
                }
            }
            _ => {}
        }
    }

    /// A vector drawing's shapes, less the ones a move is carrying (`Leave`).
    pub(crate) fn shapes_of<'v>(&self, d: &'v Value) -> Vec<&'v Value> {
        let all = list(d, "shapes");
        match self.leave {
            Some(l) if s(d, "id") == Some(l.drawing) => all.iter().filter(|v| !s(v, "id").is_some_and(|i| l.shapes.contains(i))).collect(),
            _ => all.iter().collect(),
        }
    }

    /// Some shapes of a vector drawing, back to front, under the matrix `m`.
    pub(crate) fn shapes_drawn(&mut self, shapes: &[&Value], m: &Affine) {
        // Chalk and charcoal lines with paper tooth are pictures kept by view (`tooth.rs`).
        let tooth = self.tooths_of(shapes, m);
        let strokes = self.strokes_of(shapes, m);
        let fills = self.fills_of(shapes, m);
        for (((sh, st), tt), fill) in shapes.iter().zip(strokes).zip(tooth).zip(fills) {
            let chain = self.shape_chain(sh, m, self.frame);
            self.fx_group(chain, |b| match (tt, st, fill) {
                (Some(placed), _, _) => b.tooth_op(placed),
                (None, Some(st), _) => b.stroke_op(sh, st),
                (None, None, Some(op)) => b.scene.ops.extend(op),
                (None, None, None) => b.shape(sh, m),
            });
        }
    }

    /// The effects of a layer or folder at this frame, as the chain its group is put through (None when none does anything). They are
    /// worked out against the view the level is drawn in: how big a document pixel is on it, where the stage's corner is, how big the stage is.
    pub(crate) fn chain_of(&self, look: &Value, view: &Affine) -> Option<Arc<crate::fx::Chain>> {
        let list = list(look, "effects");
        if list.is_empty() {
            return None;
        }
        self.chain_for(fl_doc::effects::active_effects(list, self.frame, true), view)
    }

    fn chain_for(&self, active: Vec<fl_doc::effects::Active>, m: &Affine) -> Option<Arc<crate::fx::Chain>> {
        if active.is_empty() {
            return None;
        }
        let c = m.as_coeffs();
        let scale = Some(scale_of(m)).filter(|s| *s > 0.0 && s.is_finite()).unwrap_or(1.0);
        let fr = crate::fx::Frame { scale, origin: (c[4], c[5]), stage: (f_or(self.doc, "width", 0.0), f_or(self.doc, "height", 0.0)), lin: self.sym_lin };
        crate::fx::Chain::new(&active, &fr).map(Arc::new)
    }

    /// A shape's own effects, never animated, at the matrix it is drawn with; the first Paper tooth of a line is left out (the line's
    /// picture already is it).
    fn shape_chain(&self, sh: &Value, m: &Affine, frame: f64) -> Option<Arc<crate::fx::Chain>> {
        let list = list(sh, "effects");
        if list.is_empty() {
            return None;
        }
        let tooth = crate::tooth::first_tooth(sh);
        // A line with nothing after its Paper tooth has no chain to work out.
        if matches!(tooth, Some((_, false))) {
            return None;
        }
        let mut active = fl_doc::effects::active_effects(list, frame, false);
        if tooth.is_some() && !active.is_empty() {
            active.remove(0);
        }
        self.chain_for(active, m)
    }

    fn shape(&mut self, sh: &Value, m: &Affine) {
        let ty = s(sh, "type").unwrap_or("");
        if ty == "instance" {
            if sh.get("posed").is_some() {
                self.instance(sh, m);
            }
            return;
        }
        match ty {
            "stroke" => {
                let mut fresh = Fresh::default();
                let st = StrokeCtx { cache: self.cache, flatten: self.flatten, w: self.w, h: self.h, m: *m }.path_of(sh, &mut fresh);
                self.fresh.append(fresh);
                self.stroke_op(sh, st);
            }
            "fill" => {
                if let Ok(t) = <FillShape as serde::Deserialize>::deserialize(sh) {
                    let path = sub_paths(&t.paths, true);
                    self.fill_style(&path, t.gradient.as_ref(), &t.color, t.opacity, m);
                }
            }
            "path" if self.kept_path(sh, m) => {}
            "path" => {
                if let Ok(t) = <PathShape as serde::Deserialize>::deserialize(sh) {
                    if has_line_style(t.stroke.as_ref()) {
                        for part in expand_stroke(&t, ExpandOptions::default()) {
                            self.plain_path(&part.shape, m);
                        }
                    } else {
                        self.plain_path(&t, m);
                    }
                }
            }
            "text" => self.text(sh, m),
            "particles" => self.particles(sh, m),
            other => self.flag(&format!("{other} shapes")),
        }
    }

    /// Text: the letters as filled outlines in the text's colour (`fl-text` works out where each goes). A line that is not turned has
    /// its baseline put on a whole pixel, as the canvas draws text, and pieces that are fully opaque are joined into one path.
    fn text(&mut self, sh: &Value, m: &Affine) {
        let color = s(sh, "color").unwrap_or("#000000");
        let full = *m * Affine::new(fl_text::draw::text_matrix(sh));
        let c = full.as_coeffs();
        let axis_aligned = c[1].abs() < 1e-9 && c[2].abs() < 1e-9;
        let pieces = fl_text::draw::pieces(sh);
        // An outline goes under the letters, twice its width wide so `outlineWidth` of it shows outside them.
        if let Some((ow, oc)) = fl_text::draw::outline_of(sh) {
            let style = Stroke::new(ow * 2.0).with_join(Join::Round).with_caps(Cap::Round);
            for p in &pieces {
                let ring = kurbo::stroke(p.path.elements().iter().copied(), &style, &Default::default(), 0.05);
                self.fill(&ring.transformed(&full), Fill::NonZero, Paint::Solid(colour(&oc, p.alpha)), m);
            }
        }
        let opaque = pieces.iter().all(|p| p.alpha >= 1.0);
        // Opaque pieces are joined into one path per colour (words with a colour of their own get theirs).
        let mut joined: Vec<(String, BezPath)> = Vec::new();
        for p in pieces {
            let mut at = full;
            if axis_aligned && p.upright {
                let oy = (full * Point::new(p.origin.0, p.origin.1)).y;
                at = Affine::translate((0.0, (oy + 0.5).floor() - oy)) * full;
            }
            let path = p.path.transformed(&at);
            let own = p.color.as_deref().unwrap_or(color);
            if opaque {
                match joined.iter_mut().find(|(c, _)| c == own) {
                    Some((_, j)) => j.extend(path.elements().iter().copied()),
                    None => joined.push((own.to_string(), path)),
                }
            } else {
                self.fill(&path, Fill::NonZero, Paint::Solid(colour(own, p.alpha)), m);
            }
        }
        for (c, j) in joined.iter().filter(|(_, j)| !j.elements().is_empty()) {
            self.fill(j, Fill::NonZero, Paint::Solid(colour(c, 1.0)), m);
        }
        // Colour letters (emoji) are pictures, laid over the outlines at the text's size.
        for c in fl_text::draw::colour_pieces(sh) {
            let faded = c.alpha < 1.0;
            if faded {
                self.push_group(c.alpha);
            }
            self.image_as((emoji_bitmap(&c), full * c.m), true);
            if faded {
                self.scene.ops.push(Op::PopLayer);
            }
        }
    }

    /// Particles: each one painted back to front, at its own see-through (`fl-particles` works out where each is and what it is made of).
    /// A soft puff is a round gradient from the colour to nothing; a symbol particle is the symbol's picture, moved and sized.
    fn particles(&mut self, sh: &Value, m: &Affine) {
        let tol = 0.02 / scale_of(m).max(1e-9);
        for piece in fl_particles::draw::pieces(sh, tol) {
            match piece {
                fl_particles::draw::Piece::Fill { path, colour: c, alpha } => self.fill(&path.transformed(m), Fill::NonZero, Paint::Solid(colour(&c, alpha)), m),
                fl_particles::draw::Piece::Soft { x, y, r, colour: c, alpha } => {
                    let stops: Vec<ColorStop> = fl_particles::draw::SOFT_STOPS.iter().map(|(at, a)| ColorStop::from((*at as f32, colour(&c, alpha * a)))).collect();
                    let gradient = Gradient { interpolation_alpha_space: InterpolationAlphaSpace::Unpremultiplied, ..Gradient::new_radial(Point::new(x, y), r as f32).with_stops(ColorStops::from(stops.as_slice())).with_extend(Extend::Pad) };
                    let disc = kurbo::Circle::new((x, y), r).to_path(0.02 / scale_of(m).max(1e-9));
                    self.fill(&disc.transformed(m), Fill::NonZero, Paint::Gradient { gradient, transform: Some(*m) }, m);
                }
                fl_particles::draw::Piece::Instance { m: pm, sprite } => {
                    if let Some(inst) = list(sh, "posedSprites").get(sprite) {
                        self.instance(inst, &(*m * Affine::new(pm)));
                    }
                }
            }
        }
    }

    /// The finished paths of a drawing's brush strokes (None for every shape that is not one), worked out on all the machine's
    /// threads when there are many, and kept for the next frame.
    fn strokes_of(&mut self, shapes: &[&Value], m: &Affine) -> Vec<Option<Stroke1>> {
        let is_stroke = |sh: &Value| s(sh, "type") == Some("stroke") && crate::tooth::first_tooth(sh).is_none();
        if !shapes.iter().any(|sh| is_stroke(sh)) {
            return vec![None; shapes.len()];
        }
        let this = StrokeCtx { cache: self.cache, flatten: self.flatten, w: self.w, h: self.h, m: *m };
        let work = |sh: &Value, fresh: &mut Fresh| is_stroke(sh).then(|| this.path_of(sh, fresh));
        if shapes.len() < PARALLEL_FROM {
            let mut fresh = Fresh::default();
            let out = shapes.iter().map(|sh| work(sh, &mut fresh)).collect();
            self.fresh.append(fresh);
            return out;
        }
        let parts: Vec<(Vec<Option<Stroke1>>, Fresh)> = shapes
            .par_chunks(CHUNK)
            .map(|chunk| {
                let mut fresh = Fresh::default();
                (chunk.iter().map(|sh| work(sh, &mut fresh)).collect::<Vec<_>>(), fresh)
            })
            .collect();
        let mut out = Vec::with_capacity(shapes.len());
        for (v, fresh) in parts {
            out.extend(v);
            self.fresh.append(fresh);
        }
        out
    }

    /// Plain fills of one colour worked out ahead, on several threads when there are many (a stamp line is thousands of them): the op
    /// each one draws, the same one `shape` would make. None for a shape that is not one of them, or when there are too few to share out.
    fn fills_of(&self, shapes: &[&Value], m: &Affine) -> Vec<Option<Option<Op>>> {
        if shapes.len() < PARALLEL_FROM || !shapes.iter().any(|sh| s(sh, "type") == Some("fill")) {
            return vec![None; shapes.len()];
        }
        let (flatten, w, h, m) = (self.flatten, self.w, self.h, *m);
        let one = |sh: &&Value| -> Option<Option<Op>> {
            if s(sh, "type") != Some("fill") || sh.get("gradient").is_some_and(|g| !g.is_null()) {
                return None;
            }
            let t = <FillShape as serde::Deserialize>::deserialize(*sh).ok()?;
            let paint = Paint::Solid(colour(&t.color, t.opacity));
            if matches!(&paint, Paint::Solid(c) if c.components[3] <= 0.0) {
                return Some(None);
            }
            let path = sub_paths(&t.paths, true).transformed(&m);
            Some(to_view(&path, flatten, w, h).map(|p| Op::Fill { path: p.into(), rule: Fill::EvenOdd, paint }))
        };
        shapes.par_iter().map(one).collect()
    }

    /// The pictures of the lines that have paper tooth (`tooth.rs`), worked out like the strokes' paths are, on several threads when
    /// there are many. None for a shape that is not one of them.
    fn tooths_of(&mut self, shapes: &[&Value], m: &Affine) -> Vec<Option<crate::tooth::Placed>> {
        if !shapes.iter().any(|sh| crate::tooth::first_tooth(sh).is_some()) {
            return vec![None; shapes.len()];
        }
        let ctx = crate::tooth::ToothCtx { cache: self.cache, w: self.w, h: self.h, m: *m, started: self.tooth_started, slice_ms: self.tooth_slice_ms, hold: self.tooth_hold, gpu: self.tooth_gpu };
        let work = |sh: &Value, fresh: &mut Fresh| crate::tooth::first_tooth(sh).map(|(v, _)| ctx.place(sh, v, fresh));
        if shapes.len() < 8 {
            let mut fresh = Fresh::default();
            let out = shapes.iter().map(|sh| work(sh, &mut fresh)).collect();
            self.fresh.append(fresh);
            return out;
        }
        let parts: Vec<(Vec<Option<crate::tooth::Placed>>, Fresh)> = shapes
            .par_chunks(4)
            .map(|chunk| {
                let mut fresh = Fresh::default();
                (chunk.iter().map(|sh| work(sh, &mut fresh)).collect::<Vec<_>>(), fresh)
            })
            .collect();
        let mut out = Vec::with_capacity(shapes.len());
        for (v, fresh) in parts {
            out.extend(v);
            self.fresh.append(fresh);
        }
        out
    }

    /// Lays a line's paper tooth picture, and says so when its other effects (which run on the picture) are left out.
    fn tooth_op(&mut self, placed: crate::tooth::Placed) {
        let at = self.scene.ops.len();
        match placed {
            None => return,
            Some(crate::tooth::Put::Picture(pic, transform, smooth)) => {
                let image = Arc::new(pixels::Bitmap { width: pic.width, height: pic.height, rgba: pic.rgba.clone(), image: pic.image.clone(), links: None, anchor: None });
                self.image_as((image, transform), smooth);
            }
            Some(crate::tooth::Put::Card(line, m)) => self.scene.ops.push(Op::Tooth { line, m }),
        }
        if self.scene.ops.len() > at {
            self.strokes.push(at);
        }
    }

    /// Adds a stroke worked out by [`StrokeCtx::path_of`].
    fn stroke_op(&mut self, sh: &Value, st: Stroke1) {
        let (Some(path), Some(color), Some(opacity)) = (st, s(sh, "color"), sh.get("opacity").and_then(Value::as_f64)) else { return };
        let c = colour(color, opacity);
        if c.components[3] <= 0.0 {
            return;
        }
        self.strokes.push(self.scene.ops.len());
        self.scene.ops.push(Op::Fill { path, rule: Fill::NonZero, paint: Paint::Solid(c) });
    }

    /// A geometric shape with a plain outline, drawn from what is kept of it: its path (made once from the points, kept by what they are)
    /// and its stroked outline (kept by that and the line's style and scale). The brush tips' bristles and the like are hundreds of these,
    /// and reading each one's points out of the document and stroking them again was most of a frame of a pan. False for a shape that is
    /// not a plain one (a dashed or headed line, a shape that does not read), which goes the long way.
    fn kept_path(&mut self, sh: &Value, m: &Affine) -> bool {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Look {
            fill: Option<String>,
            stroke: Option<PathStroke>,
            opacity: f64,
            #[serde(default)]
            fill_gradient: Option<FGradient>,
            #[serde(default)]
            stroke_gradient: Option<FGradient>,
        }
        let Ok(look) = <Look as serde::Deserialize>::deserialize(sh) else { return false };
        if has_line_style(look.stroke.as_ref()) {
            return false;
        }
        let Some(paths) = sh.get("paths") else { return false };
        let mut h = Hasher::default();
        h.value(paths, &[]);
        let local_key = h.key();
        let local: Arc<BezPath> = match self.cache.outline(local_key) {
            Some(p) => p,
            None => {
                let Ok(sp) = <Vec<SubPath> as serde::Deserialize>::deserialize(paths) else { return false };
                let p = Arc::new(sub_paths(&sp, false));
                self.fresh.outline(local_key, p.clone());
                p
            }
        };
        if let Some(c) = look.fill.as_ref().filter(|c| !c.is_empty()) {
            self.fill_style(&local, look.fill_gradient.as_ref(), c, look.opacity, m);
        }
        if let Some(st) = &look.stroke {
            // The line's style is all of its fields but the colour; the path's own key is the other half.
            let mut hs = Hasher::default();
            hs.u64(local_key as u64);
            hs.u64((local_key >> 64) as u64);
            hs.value(&sh["stroke"], &["color"]);
            self.line_kept(&local, st, look.stroke_gradient.as_ref(), look.opacity, m, Some(hs.key()));
        }
        true
    }

    fn plain_path(&mut self, s: &PathShape, m: &Affine) {
        let local = sub_paths(&s.paths, false);
        if let Some(c) = s.fill.as_ref().filter(|c| !c.is_empty()) {
            self.fill_style(&local, s.fill_gradient.as_ref(), c, s.opacity, m);
        }
        if let Some(st) = &s.stroke {
            self.line(&local, st, s.stroke_gradient.as_ref(), s.opacity, m);
        }
    }

    /// Fills a local-space path with a colour or a gradient (even-odd, as render.ts does).
    fn fill_style(&mut self, local: &BezPath, g: Option<&FGradient>, color: &str, opacity: f64, m: &Affine) {
        match g {
            Some(g) if g.kind == GradientKind::Diamond => self.diamond(local, g, opacity, m, Fill::EvenOdd),
            Some(g) => {
                let paint = gradient_paint(g, opacity, m);
                self.fill(&local.transformed(m), Fill::EvenOdd, paint, m);
            }
            None => self.fill(&local.transformed(m), Fill::EvenOdd, Paint::Solid(colour(color, opacity)), m),
        }
    }

    /// Strokes a local-space path: the outline of the line is worked out in local space (so a squashed matrix squashes the
    /// pen, as a canvas does) and then mapped to the view.
    fn line(&mut self, local: &BezPath, st: &PathStroke, g: Option<&FGradient>, opacity: f64, m: &Affine) {
        self.line_kept(local, st, g, opacity, m, None)
    }

    /// `line`, with the line's outline kept by `kept` (what the path and the line's style are made of) and the scale it was cut at,
    /// so a pan finds it and does not stroke the path again. Nothing else about it changes: the same outline is moved to the view.
    fn line_kept(&mut self, local: &BezPath, st: &PathStroke, g: Option<&FGradient>, opacity: f64, m: &Affine, kept: Option<cache::Key>) {
        if st.width.is_nan() || st.width <= 0.0 {
            return;
        }
        let mut style = Stroke::new(st.width)
            .with_join(match st.join {
                LineJoin::Round => Join::Round,
                LineJoin::Bevel => Join::Bevel,
                _ => Join::Miter,
            })
            .with_caps(match st.cap {
                LineCap::Round => Cap::Round,
                LineCap::Square => Cap::Square,
                _ => Cap::Butt,
            })
            .with_miter_limit(10.0);
        if let Some(d) = dash_px(Some(st)) {
            style = style.with_dashes(dash_offset_px(st), Dashes::from(d.as_slice()));
        }
        let tol = 0.02 / scale_of(m).max(1e-9);
        let outline: Arc<BezPath> = match kept {
            Some(k) => {
                let mut h = Hasher::default();
                h.u64(k as u64);
                h.u64((k >> 64) as u64);
                h.f64(tol);
                let key = h.key();
                match self.cache.outline(key) {
                    Some(o) => o,
                    None => {
                        let o = Arc::new(kurbo::stroke(local.iter(), &style, &StrokeOpts::default(), tol));
                        self.fresh.outline(key, o.clone());
                        o
                    }
                }
            }
            None => Arc::new(kurbo::stroke(local.iter(), &style, &StrokeOpts::default(), tol)),
        };
        match g {
            Some(g) if g.kind == GradientKind::Diamond => self.diamond(&outline, g, opacity, m, Fill::NonZero),
            Some(g) => {
                let paint = gradient_paint(g, opacity, m);
                self.fill(&outline.transformed(m), Fill::NonZero, paint, m);
            }
            None => self.fill(&outline.transformed(m), Fill::NonZero, Paint::Solid(colour(&st.color, opacity)), m),
        }
    }

    /// A diamond gradient as four straight ones, one in each quarter round the middle, each laid on through the shape.
    /// The quarters start a pixel back over their neighbours when the colours are solid, so no seam shows where they meet.
    fn diamond(&mut self, local: &BezPath, g: &FGradient, opacity: f64, m: &Affine, rule: Fill) {
        let (dx, dy) = (g.to.x - g.from.x, g.to.y - g.from.y);
        let len = dx.hypot(dy);
        let (ux, uy) = if len > 1e-9 { (dx / len, dy / len) } else { (1.0, 0.0) };
        let (vx, vy) = (-uy, ux);
        let reach = len.max(0.001);
        let stops = sorted_stops(g);
        let solid = stops.iter().all(|(_, c)| c.components[3] >= 1.0) && opacity >= 1.0;
        let overlap = if solid { 1.0 / scale_of(m).max(1e-9) } else { 0.0 };
        let size = 1e5;
        let shape = local.transformed(m);
        for (su, sv) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].into_iter() {
            let at = |a: f64, b: f64| Point::new(g.from.x + ux * a * su + vx * b * sv, g.from.y + uy * a * su + vy * b * sv);
            let half = reach / 2.0;
            let mut poly = BezPath::new();
            for (k, p) in [at(-overlap, -overlap), at(size, -overlap), at(size, size), at(-overlap, size)].into_iter().enumerate() {
                if k == 0 {
                    poly.move_to(*m * p);
                } else {
                    poly.line_to(*m * p);
                }
            }
            poly.close_path();
            let grad = Gradient::new_linear(*m * Point::new(g.from.x, g.from.y), *m * at(half, half)).with_stops(stop_list(&stops, opacity)).with_extend(Extend::Pad);
            let grad = Gradient { interpolation_alpha_space: InterpolationAlphaSpace::Unpremultiplied, ..grad };
            self.scene.ops.push(Op::PushLayer { clip: Some(poly), blend: BlendMode::default(), alpha: 1.0 });
            self.fill(&shape, rule, Paint::Gradient { gradient: grad, transform: None }, m);
            self.scene.ops.push(Op::PopLayer);
        }
    }

    // ------------------------------------------------------------ instances

    fn instance(&mut self, sh: &Value, m: &Affine) {
        let opacity = f_or(sh, "opacity", 1.0);
        let posed = &sh["posed"];
        let layers = list(posed, "layers");
        let look = posed.get("look").filter(|l| !l.is_null());
        if opacity <= 0.0 || (layers.is_empty() && look.is_none()) {
            return;
        }
        let mat = posed.get("matrix").and_then(Value::as_array).map(|a| a.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect::<Vec<_>>());
        let inner = match mat.as_deref() {
            Some([a, b, c, d, e, f]) => *m * Affine::new([*a, *b, *c, *d, *e, *f]),
            _ => *m,
        };
        let tint = sh.get("tint").filter(|t| jv::truthy(Some(t)) && f_or(t, "amount", 0.0) > 0.0);
        let group = opacity < 1.0 || tint.is_some();
        if group {
            self.push_group(opacity);
        }
        if let Some(look) = look {
            // A symbol whose layers have blend modes, effects, clipping, masks or folders: composed as one picture of its own.
            self.symbol_look(look, inner);
        } else {
            for l in layers {
                let lo = f_or(l, "opacity", 1.0);
                if lo <= 0.0 {
                    continue;
                }
                if lo < 1.0 {
                    self.push_group(lo);
                }
                if let Some(d) = l.get("drawing") {
                    let (ps, at) = (f_or(l, "pixelSize", 1.0), l.get("frame").and_then(Value::as_f64).unwrap_or(self.frame));
                    match l.get("mesh").filter(|x| !x.is_null()) {
                        Some(mesh) => self.mesh_drawing(d, &inner, ps, at, mesh),
                        None => self.drawing(d, &inner, ps, at),
                    }
                }
                if lo < 1.0 {
                    self.scene.ops.push(Op::PopLayer);
                }
            }
        }
        if let Some(t) = tint {
            let amount = f_or(t, "amount", 0.0).min(1.0);
            let c = colour(s(t, "color").unwrap_or("#000000"), 1.0);
            self.scene.ops.push(Op::PushLayer { clip: None, blend: BlendMode::new(Mix::Normal, Compose::SrcAtop), alpha: amount as f32 });
            self.scene.ops.push(Op::Fill { path: rect_path(0.0, 0.0, self.w, self.h).into(), rule: Fill::NonZero, paint: Paint::Solid(c) });
            self.scene.ops.push(Op::PopLayer);
        }
        if group {
            self.scene.ops.push(Op::PopLayer);
        }
    }

    // ------------------------------------------------------------ ops

    fn push_group(&mut self, alpha: f64) {
        self.scene.ops.push(Op::PushLayer { clip: None, blend: BlendMode::default(), alpha: alpha.clamp(0.0, 1.0) as f32 });
    }

    /// Adds a bitmap, unless none of it is in view.
    fn image(&mut self, placed: pixels::Placed) {
        self.image_as(placed, false);
    }

    /// Lays a bitmap; `smooth` blends between its pixels (a stretched overview) instead of showing each one hard.
    pub(crate) fn image_as(&mut self, (image, transform): pixels::Placed, smooth: bool) {
        let q = pixels::image_quad(&image, &transform);
        let (x0, x1) = (q.iter().map(|p| p.x).fold(f64::MAX, f64::min), q.iter().map(|p| p.x).fold(f64::MIN, f64::max));
        let (y0, y1) = (q.iter().map(|p| p.y).fold(f64::MAX, f64::min), q.iter().map(|p| p.y).fold(f64::MIN, f64::max));
        if x1 < 0.0 || y1 < 0.0 || x0 > self.w || y0 > self.h {
            return;
        }
        self.scene.ops.push(Op::Image { image, transform, smooth });
    }

    /// Adds a fill of a view-space path, unless nothing of it can show.
    fn fill(&mut self, path: &BezPath, rule: Fill, paint: Paint, _m: &Affine) {
        if matches!(&paint, Paint::Solid(c) if c.components[3] <= 0.0) {
            return;
        }
        if let Some(path) = to_view(path, self.flatten, self.w, self.h) {
            self.scene.ops.push(Op::Fill { path: path.into(), rule, paint });
        }
    }


}

trait Transformed {
    fn transformed(&self, m: &Affine) -> BezPath;
}

impl Transformed for BezPath {
    fn transformed(&self, m: &Affine) -> BezPath {
        *m * self
    }
}

// ---------------------------------------------------------------- paths

/// `subPathsToPath2D`: the outlines as one path (curves where the points have controls). A closed outline whose first point
/// has controls closes with that curve.
pub fn sub_paths(paths: &[SubPath], _fill_only: bool) -> BezPath {
    let mut b = BezPath::new();
    for sp in paths {
        let pts = sp_points(sp);
        if pts.is_empty() {
            continue;
        }
        b.move_to((pts[0].x, pts[0].y));
        let seg = |b: &mut BezPath, i: usize| {
            let q = &pts[i];
            match (&q.c1, &q.c2) {
                (Some(c1), Some(c2)) => b.curve_to((c1.x, c1.y), (c2.x, c2.y), (q.x, q.y)),
                _ => b.line_to((q.x, q.y)),
            }
        };
        for i in 1..pts.len() {
            seg(&mut b, i);
        }
        if sp.closed {
            if pts[0].c1.is_some() && pts[0].c2.is_some() {
                seg(&mut b, 0);
            }
            b.close_path();
        }
    }
    b
}

/// The op a lone plain brush stroke becomes, from its outline already worked out (a line still being drawn, whose outline grows
/// point by point without starting over): the same path, cut and moved into the view as `StrokeCtx::path_of` does, and the same fill.
/// None when nothing of it shows. `flatten` is `RenderOptions::flatten`.
pub fn plain_stroke_op(outline: &[[f64; 2]], color: &str, opacity: f64, view: &View, flatten: f64) -> Option<Op> {
    let c = colour(color, opacity);
    if c.components[3] <= 0.0 {
        return None;
    }
    let m = Affine::new(view.transform);
    let (w, h) = (view.width as f64, view.height as f64);
    let local = outline_path(outline);
    let path = match Some(flatten).filter(|t| *t > 0.0).and_then(|tol| flat_scale(&m).map(|s| (tol, s))) {
        Some((tol, s)) => {
            let mut flat = BezPath::new();
            kurbo::flatten(local.iter(), tol / s, |el| flat.push(el));
            moved_in_view(&flat, &m, w, h)
        }
        None => to_view(&(m * &local), None, w, h),
    }?;
    Some(Op::Fill { path: SharedPath::from(path), rule: Fill::NonZero, paint: Paint::Solid(c) })
}

/// The straight pieces of a growing line's settled sides, kept from frame to frame so that only the last stretch is cut again
/// (`plain_stroke_op_grown`). They are in the line's own space, cut for one fineness; another line, or another zoom, starts it over.
#[derive(Default)]
pub struct LiveFlat {
    epoch: u64,
    tol: u64,
    /// The pieces of the polygon's quads 0 to `left_done`, in order.
    left: Vec<kurbo::PathEl>,
    left_done: usize,
    /// The right side's quads in the order they were made, which is backwards along the polygon, a batch at a time: the quads of
    /// vertices 1 to `right_hi` of the right side. Each batch is in polygon order (its vertices going down); the batches go in
    /// reverse.
    right: Vec<Vec<kurbo::PathEl>>,
    right_hi: usize,
}

/// `plain_stroke_op` for a polygon that came from `fl_geom::outline::LiveOutline`, with `layout` saying which parts of it are settled:
/// the same op, but the settled parts are cut into straight pieces once and kept in `cache`. Falls back to `plain_stroke_op` when there is
/// nothing settled (or the view cannot cut by a fineness).
pub fn plain_stroke_op_grown(outline: &[[f64; 2]], layout: Option<&fl_geom::outline::Layout>, cache: &mut LiveFlat, color: &str, opacity: f64, view: &View, flatten: f64) -> Option<Op> {
    use kurbo::PathEl;
    let m = Affine::new(view.transform);
    let tol = Some(flatten).filter(|t| *t > 0.0).and_then(|tol| flat_scale(&m).map(|s| tol / s));
    let (Some(l), Some(tol_local)) = (layout, tol) else { return plain_stroke_op(outline, color, opacity, view, flatten) };
    let c = colour(color, opacity);
    if c.components[3] <= 0.0 {
        return None;
    }
    let Some(mut els) = grown_flat(outline, l, cache, tol_local) else { return plain_stroke_op(outline, color, opacity, view, flatten) };
    // Moved into the view in one pass that also finds the box the moved path really has, as `moved_in_view` does.
    let (w, h) = (view.width as f64, view.height as f64);
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut grow = |p: Point| {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    };
    for el in els.iter_mut() {
        *el = m * *el;
        match *el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => grow(p),
            PathEl::QuadTo(p, q) => {
                grow(p);
                grow(q);
            }
            PathEl::CurveTo(p, q, r) => {
                grow(p);
                grow(q);
                grow(r);
            }
            PathEl::ClosePath => {}
        }
    }
    if x1 < -2.0 || y1 < -2.0 || x0 > w + 2.0 || y0 > h + 2.0 {
        return None;
    }
    Some(Op::Fill { path: SharedPath::from(BezPath::from_vec(els)), rule: Fill::NonZero, paint: Paint::Solid(c) })
}

/// The polygon cut into straight pieces in its own space, as `kurbo::flatten` of `outline_path(outline)` gives it, with the settled
/// parts taken from (and added to) `cache`. None when there is too little settled for that to pay (cut the whole polygon instead).
fn grown_flat(outline: &[[f64; 2]], l: &fl_geom::outline::Layout, cache: &mut LiveFlat, tol_local: f64) -> Option<Vec<kurbo::PathEl>> {
    use kurbo::PathEl;
    let n = outline.len();
    let (ls, rs) = (l.left_settled, l.right_settled);
    // Where the right side's vertex j is in the polygon.
    let pos = |j: usize| l.right_at + (l.right_len - 1 - j);
    if n < 8 || ls < 3 || rs < 3 || l.right_at + l.right_len > n || ls > l.right_at || pos(rs - 2) < ls {
        return None;
    }
    if cache.epoch != l.epoch || cache.tol != tol_local.to_bits() {
        *cache = LiveFlat { epoch: l.epoch, tol: tol_local.to_bits(), ..Default::default() };
    }
    let v = |k: usize| Point::new(outline[k % n][0], outline[k % n][1]);
    let mid = |a: [f64; 2], b: [f64; 2]| Point::new((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
    // Quad i of the polygon's path, cut into pieces and pushed on `to`.
    let cut = |i: usize, to: &mut Vec<PathEl>| {
        let start = if i == 0 { v(0) } else { mid(outline[i - 1], outline[i]) };
        let (ctrl, end) = (v(i), mid(outline[i], outline[(i + 1) % n]));
        let two = [PathEl::MoveTo(start), PathEl::QuadTo(ctrl, end)];
        kurbo::flatten(two.iter().copied(), tol_local, |el| {
            if !matches!(el, PathEl::MoveTo(_)) {
                to.push(el);
            }
        });
    };
    // The settled left side: quads 0 to ls - 2 (each looks one vertex ahead).
    let mut left = std::mem::take(&mut cache.left);
    for i in cache.left_done..ls - 1 {
        cut(i, &mut left);
    }
    cache.left = left;
    cache.left_done = cache.left_done.max(ls - 1);
    // The settled right side: vertices 1 to rs - 2.
    if rs - 2 > cache.right_hi {
        let mut batch = Vec::new();
        for j in ((cache.right_hi + 1)..=(rs - 2)).rev() {
            cut(pos(j), &mut batch);
        }
        cache.right.push(batch);
        cache.right_hi = rs - 2;
    }
    let mut els: Vec<PathEl> = Vec::with_capacity(cache.left.len() + n * 3 + 8);
    els.push(PathEl::MoveTo(v(0)));
    els.extend_from_slice(&cache.left);
    for i in cache.left_done..pos(cache.right_hi) {
        cut(i, &mut els);
    }
    for batch in cache.right.iter().rev() {
        els.extend_from_slice(batch);
    }
    for i in (pos(1) + 1)..n {
        cut(i, &mut els);
    }
    els.push(PathEl::ClosePath);
    Some(els)
}

/// The stamps of a growing stamp line as straight pieces in the line's own space (`fl_geom::stamp_live::LiveStamps`), the settled ones
/// kept from frame to frame, and the fills made of them for one view (`stamp_ops`), so only the few stamps at the end are made again.
#[derive(Default)]
pub struct LiveStampFlat {
    epoch: Option<u64>,
    /// The settled stamps' pieces, in order, and where each stamp's pieces end.
    els: Vec<kurbo::PathEl>,
    ends: Vec<usize>,
    /// The stamps after them, the same way, made again each frame.
    tail: Vec<kurbo::PathEl>,
    tail_ends: Vec<usize>,
    /// Every stamp is one ring.
    single: bool,
    /// The fills of the settled stamps (as many as `ops_for` says of them) for the view and colour they were made for.
    ops: Vec<Op>,
    ops_for: Option<([f64; 6], u32, u32, [f32; 4])>,
    ops_done: usize,
}

impl LiveStampFlat {
    /// One stamp's rings as the path `sub_paths` makes of the same outlines (straight sides, each ring closed).
    fn push(els: &mut Vec<kurbo::PathEl>, ends: &mut Vec<usize>, rings: &fl_geom::tip_shapes::Rings) {
        for r in rings.iter().filter(|r| !r.is_empty()) {
            els.push(kurbo::PathEl::MoveTo(Point::new(r[0][0], r[0][1])));
            els.extend(r[1..].iter().map(|p| kurbo::PathEl::LineTo(Point::new(p[0], p[1]))));
            els.push(kurbo::PathEl::ClosePath);
        }
        ends.push(els.len());
    }

    /// Takes in the stamps as they are now: the settled ones not seen before are added, the rest of the line is made again.
    pub fn take(&mut self, now: &fl_geom::stamp_live::StampsNow) {
        if self.epoch != Some(now.epoch) || self.ends.len() > now.settled.len() {
            *self = LiveStampFlat { epoch: Some(now.epoch), ..Default::default() };
        }
        for f in &now.settled[self.ends.len()..] {
            Self::push(&mut self.els, &mut self.ends, f);
        }
        self.tail.clear();
        self.tail_ends.clear();
        for f in &now.tail {
            Self::push(&mut self.tail, &mut self.tail_ends, f);
        }
        self.single = now.single_ring;
    }

    /// How many stamps there are.
    pub fn len(&self) -> usize {
        self.ends.len() + self.tail_ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// One stamp's fill in the view `m` (`w` by `h`), as `Builder::fill` makes it; None where none of it shows.
fn stamp_fill(els: &[kurbo::PathEl], m: &Affine, w: f64, h: f64, rule: Fill, c: AlphaColor<Srgb>) -> Option<Op> {
    use kurbo::PathEl;
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut grow = |p: Point| {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    };
    let out: Vec<PathEl> = els
        .iter()
        .map(|el| {
            let el = *m * *el;
            match el {
                PathEl::MoveTo(p) | PathEl::LineTo(p) => grow(p),
                PathEl::QuadTo(p, q) => {
                    grow(p);
                    grow(q);
                }
                PathEl::CurveTo(p, q, r) => {
                    grow(p);
                    grow(q);
                    grow(r);
                }
                PathEl::ClosePath => {}
            }
            el
        })
        .collect();
    if out.is_empty() || x1 < -2.0 || y1 < -2.0 || x0 > w + 2.0 || y0 > h + 2.0 {
        return None;
    }
    Some(Op::Fill { path: SharedPath::from(BezPath::from_vec(out)), rule, paint: Paint::Solid(c) })
}

/// The ops a growing stamp line is laid down as: the very fills the finished line has (one for each stamp, as `Builder::shape` makes them),
/// the settled stamps' kept from frame to frame while the view stays. Stamps of one ring that are see-through come as the single fill of
/// them all that the finished line joins them into (the same region, laid as one path). Nothing of the line is laid where nothing of it shows.
pub fn stamp_ops(stamps: &mut LiveStampFlat, color: &str, opacity: f64, view: &View) -> Vec<Op> {
    let c = colour(color, opacity);
    if c.components[3] <= 0.0 || stamps.is_empty() {
        return Vec::new();
    }
    let m = Affine::new(view.transform);
    let (w, h) = (view.width as f64, view.height as f64);
    if stamps.single && opacity < 1.0 && stamps.len() > 1 {
        let mut all = Vec::with_capacity(stamps.els.len() + stamps.tail.len());
        all.extend_from_slice(&stamps.els);
        all.extend_from_slice(&stamps.tail);
        return stamp_fill(&all, &m, w, h, Fill::NonZero, c).into_iter().collect();
    }
    let key = (view.transform, view.width, view.height, c.components);
    if stamps.ops_for != Some(key) {
        stamps.ops.clear();
        stamps.ops_done = 0;
        stamps.ops_for = Some(key);
    }
    for i in stamps.ops_done..stamps.ends.len() {
        let from = if i == 0 { 0 } else { stamps.ends[i - 1] };
        stamps.ops.extend(stamp_fill(&stamps.els[from..stamps.ends[i]], &m, w, h, Fill::EvenOdd, c));
    }
    stamps.ops_done = stamps.ends.len();
    let mut ops = stamps.ops.clone();
    let mut from = 0;
    for end in &stamps.tail_ends {
        ops.extend(stamp_fill(&stamps.tail[from..*end], &m, w, h, Fill::EvenOdd, c));
        from = *end;
    }
    ops
}

/// The hairs of a growing bristle line (`fl_geom::bristle_live::LiveBristles`) as outlines in the view: the settled pieces stroked once and kept
/// from frame to frame (in blocks, each its own fill), the last stretch stroked again each frame (`bristle_ops`).
#[derive(Default)]
pub struct LiveBristleFlat {
    epoch: Option<u64>,
    /// Every settled piece given so far, and the ones after them as of the last frame.
    pieces: Vec<fl_geom::bristle_live::Piece>,
    tail: Vec<fl_geom::bristle_live::Piece>,
    /// The colour of each shade, and how wide a hair's stroke is (coarse, fine).
    colours: Vec<String>,
    widths: [f64; 2],
    /// What the kept outlines were made for: the view, the fade and how finely they were cut.
    made_for: Option<([f64; 6], u32, u32, u64, u64)>,
    /// How many of `pieces` are stroked.
    done: usize,
    /// For each bucket (`Piece::bucket`): the fills of its sealed blocks, and the outline not yet sealed (in the view, cut into straight pieces).
    sealed: Vec<Vec<Op>>,
    pending: Vec<Vec<kurbo::PathEl>>,
}

/// How many pieces of path a block of outline has before it is sealed into a fill of its own.
const BRISTLE_BLOCK: usize = 4096;

impl LiveBristleFlat {
    /// Takes in the bristles as they are now: the newly settled pieces are added, the tail is taken as it is.
    pub fn take(&mut self, now: BristlesNow) {
        if self.epoch != Some(now.epoch) {
            *self = LiveBristleFlat { epoch: Some(now.epoch), ..Default::default() };
        }
        self.pieces.extend(now.fresh);
        self.tail = now.tail;
        self.colours = now.colours;
        self.widths = now.widths;
    }

    /// How many hair pieces there are, settled or not.
    pub fn len(&self) -> usize {
        self.pieces.len() + self.tail.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// One piece of hair as outline in the view, cut into straight pieces and pushed on `to`: the round stroke of its polyline, as the finished line's
/// hairs are stroked (`Builder::line_kept`) and then moved and cut (`to_view`).
fn stroke_hair(pts: &[[f64; 2]], style: &Stroke, tol: f64, m: &Affine, flatten: f64, to: &mut Vec<kurbo::PathEl>) {
    let Some(first) = pts.first() else { return };
    let mut path = BezPath::new();
    path.move_to((first[0], first[1]));
    for p in &pts[1..] {
        path.line_to((p[0], p[1]));
    }
    let outline = kurbo::stroke(path.iter(), style, &StrokeOpts::default(), tol);
    kurbo::flatten((*m * &outline).iter(), flatten, |el| to.push(el));
}

/// The fill of outline pieces already in the view; None where none of it shows.
fn outline_fill(els: Vec<kurbo::PathEl>, w: f64, h: f64, paint: AlphaColor<Srgb>) -> Option<Op> {
    if els.is_empty() {
        return None;
    }
    let path = BezPath::from_vec(els);
    let bb = path.control_box();
    if bb.x1 < -2.0 || bb.y1 < -2.0 || bb.x0 > w + 2.0 || bb.y0 > h + 2.0 {
        return None;
    }
    Some(Op::Fill { path: SharedPath::from(path), rule: Fill::NonZero, paint: Paint::Solid(paint) })
}

/// The ops a growing bristle line is laid down as: for each colour and width the fill of all its hairs' round strokes, as the finished line has
/// them (one shape for each, in the same order), the settled hairs' kept from frame to frame while the view stays. Where the line is see-through
/// each is a layer of full strength fills that is laid on at that fade, so hairs that cross do not show darker, as in the one fill the finished
/// line has. `flatten` is `RenderOptions::flatten`.
pub fn bristle_ops(f: &mut LiveBristleFlat, opacity: f64, view: &View, flatten: f64) -> Vec<Op> {
    let m = Affine::new(view.transform);
    let (w, h) = (view.width as f64, view.height as f64);
    if f.is_empty() || f.colours.is_empty() || !(opacity > 0.0) {
        return Vec::new();
    }
    let tol = 0.02 / scale_of(&m).max(1e-9);
    let key = (view.transform, view.width, view.height, opacity.to_bits(), tol.to_bits());
    if f.made_for != Some(key) {
        f.made_for = Some(key);
        f.done = 0;
    }
    let buckets = f.colours.len() * 2;
    if f.done == 0 || f.sealed.len() != buckets {
        f.sealed = vec![Vec::new(); buckets];
        f.pending = vec![Vec::new(); buckets];
        f.done = 0;
    }
    let styles: Vec<Stroke> = f.widths.iter().map(|w| Stroke::new(*w).with_join(Join::Round).with_caps(Cap::Round).with_miter_limit(10.0)).collect();
    // A hair's colour: the colour itself laid on at the fade, or (see-through) at full strength inside a layer that has the fade.
    let paints: Vec<AlphaColor<Srgb>> = f.colours.iter().map(|c| colour(c, opacity)).collect();
    let layered = |c: &AlphaColor<Srgb>| c.components[3] < 1.0;
    let solid = |c: &AlphaColor<Srgb>| if layered(c) { AlphaColor::<Srgb>::new([c.components[0], c.components[1], c.components[2], 1.0]) } else { *c };
    for i in f.done..f.pieces.len() {
        let p = &f.pieces[i];
        let to = &mut f.pending[p.bucket];
        stroke_hair(&p.pts, &styles[p.bucket & 1], tol, &m, flatten, to);
        if to.len() >= BRISTLE_BLOCK {
            let els = std::mem::take(to);
            let paint = solid(&paints[p.bucket / 2]);
            f.sealed[p.bucket].extend(outline_fill(els, w, h, paint));
        }
    }
    f.done = f.pieces.len();
    let mut ops = Vec::new();
    for b in 0..buckets {
        let paint = paints[b / 2];
        if paint.components[3] <= 0.0 {
            continue;
        }
        let mut els = f.pending[b].clone();
        for p in f.tail.iter().filter(|p| p.bucket == b) {
            stroke_hair(&p.pts, &styles[b & 1], tol, &m, flatten, &mut els);
        }
        let last = outline_fill(els, w, h, solid(&paint));
        if f.sealed[b].is_empty() && last.is_none() {
            continue;
        }
        if layered(&paint) {
            ops.push(Op::PushLayer { clip: None, blend: BlendMode::default(), alpha: paint.components[3] });
        }
        ops.extend(f.sealed[b].iter().cloned());
        ops.extend(last);
        if layered(&paint) {
            ops.push(Op::PopLayer);
        }
    }
    ops
}

/// Hands a finished plain brush line's outline to the renderer's caches under the shape's own key, so the page drawn again with the
/// line in it finds the outline (and, for the fineness the live picture was cut at, the straight pieces) already made instead of
/// working them out from the points. `shape` is the stroke as the document will keep it, `outline` and `layout` what
/// `fl_geom::outline::LiveOutline` gave for its points, `flat` the pieces the live picture kept.
pub fn seed_plain_stroke(shape: &Value, outline: &[[f64; 2]], layout: Option<&fl_geom::outline::Layout>, flat: &mut LiveFlat) {
    let local_key = stroke_local_key(shape);
    let mut seeds = vec![(local_key, Arc::new(outline_path(outline)))];
    if let (Some(l), true) = (layout, flat.tol != 0) {
        let tol_local = f64::from_bits(flat.tol);
        if let Some(els) = grown_flat(outline, l, flat, tol_local) {
            seeds.push((stroke_flat_key(local_key, tol_local), Arc::new(BezPath::from_vec(els))));
        }
    }
    cache::seed_outlines(seeds);
}

/// The key a brush stroke's outline is kept under: all of the shape but its name and its paint.
pub fn stroke_local_key(sh: &Value) -> cache::Key {
    let mut h = Hasher::default();
    h.value(sh, &["id", "color", "opacity", "effects"]);
    h.key()
}

/// The key the stroke's outline cut into straight pieces at `tol_local` is kept under.
pub fn stroke_flat_key(local_key: cache::Key, tol_local: f64) -> cache::Key {
    let mut hf = Hasher::default();
    hf.u64(local_key as u64);
    hf.u64((local_key >> 64) as u64);
    hf.f64(tol_local);
    hf.key()
}

/// `outlinePath`: a smooth closed path through a brush stroke's outline points (quadratics through the midpoints, as
/// perfect-freehand recommends).
pub fn outline_path(points: &[[f64; 2]]) -> BezPath {
    let mut p = BezPath::new();
    let n = points.len();
    if n < 2 {
        return p;
    }
    p.move_to((points[0][0], points[0][1]));
    if n < 4 {
        for q in &points[1..] {
            p.line_to((q[0], q[1]));
        }
        p.close_path();
        return p;
    }
    for i in 0..n {
        let a = points[i];
        let b = points[(i + 1) % n];
        p.quad_to((a[0], a[1]), ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0));
    }
    p.close_path();
    p
}

// ---------------------------------------------------------------- gradients

/// Stops in order, each clamped to 0 to 1; at least one.
fn sorted_stops(g: &FGradient) -> Vec<(f64, AlphaColor<Srgb>)> {
    let mut v: Vec<(f64, AlphaColor<Srgb>)> = g.stops.iter().map(|s| (s.at.clamp(0.0, 1.0), colour(&s.color, 1.0))).collect();
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    if v.is_empty() {
        v.push((0.0, colour("#000000", 1.0)));
    }
    v
}

fn stop_list(stops: &[(f64, AlphaColor<Srgb>)], opacity: f64) -> ColorStops {
    let v: Vec<ColorStop> = stops
        .iter()
        .map(|(at, c)| {
            let [r, g, b, a] = c.components;
            ColorStop::from((*at as f32, AlphaColor::<Srgb>::new([r, g, b, a * opacity.clamp(0.0, 1.0) as f32])))
        })
        .collect();
    ColorStops::from(v.as_slice())
}

/// A canvas gradient's paint (`canvasGradient`): linear, radial from its middle out to `to`, or a sweep starting in the
/// direction of `to`. In view space when the matrix only turns and scales evenly; otherwise in its own space with the matrix
/// as the paint's transform (a squashed circle is an ellipse).
fn gradient_paint(g: &FGradient, opacity: f64, m: &Affine) -> Paint {
    let stops = stop_list(&sorted_stops(g), opacity);
    let c = m.as_coeffs();
    let k = scale_of(m);
    let similar = (c[0] - c[3]).abs() <= 1e-9 * k.max(1.0) && (c[1] + c[2]).abs() <= 1e-9 * k.max(1.0) && c[0] * c[3] - c[1] * c[2] > 0.0;
    let from = Point::new(g.from.x, g.from.y);
    let to = Point::new(g.to.x, g.to.y);
    let start = (to.y - from.y).atan2(to.x - from.x);
    let radius = (to.x - from.x).hypot(to.y - from.y).max(0.001);
    let (gradient, transform) = match g.kind {
        GradientKind::Linear => (Gradient::new_linear(*m * from, *m * to), None),
        GradientKind::Radial if similar => (Gradient::new_radial(*m * from, (radius * k) as f32), None),
        GradientKind::Radial => (Gradient::new_radial(from, radius as f32), Some(*m)),
        _ if similar => {
            let a = start + c[1].atan2(c[0]);
            (Gradient::new_sweep(*m * from, a as f32, (a + std::f64::consts::TAU) as f32), None)
        }
        _ => (Gradient::new_sweep(from, start as f32, (start + std::f64::consts::TAU) as f32), Some(*m)),
    };
    let gradient = Gradient { interpolation_alpha_space: InterpolationAlphaSpace::Unpremultiplied, ..gradient.with_stops(stops).with_extend(Extend::Pad) };
    Paint::Gradient { gradient, transform }
}
