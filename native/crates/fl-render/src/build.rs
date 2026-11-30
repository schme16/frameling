//! The scene builder: a document, a frame and a view in, draw ops out (`src/core/render.ts` and what it calls).
//!
//! Posing (instances, tweens, repeats, tips, trims) comes from fl-doc, outlines and line styles from fl-geom. This file only
//! decides what to draw and in what order, and composes every matrix in f64 so the ops hold view-sized numbers.

use fl_doc::camera::{camera_view_at, layer_camera_matrix};
use fl_doc::folders::{layer_tree, TreeNode};
use fl_doc::gradient::rgba;
use fl_doc::jv::{self, f_or, list, s};
use fl_doc::pose::{pose_at, Kinds};
use fl_format::load::Blobs;
use fl_format::types::{FillShape, Gradient as FGradient, GradientKind, LineCap, LineJoin, PathShape, PathStroke, StrokeShape, SubPath};
use fl_geom::bezier::sp_points;
use fl_geom::line_style::{dash_offset_px, dash_px, expand_stroke, has_line_style, ExpandOptions};
use fl_geom::outline::compute_outline;
use kurbo::{Affine, BezPath, Cap, Dashes, Join, Point, Rect, Shape, Stroke, StrokeOpts};
use serde_json::Value;
use vello::peniko::color::{AlphaColor, Srgb};
use vello::peniko::{BlendMode, ColorStop, ColorStops, Compose, Extend, Fill, Gradient, InterpolationAlphaSpace, Mix};

use crate::pixels;
use crate::scene::{Op, Paint, RenderOptions, Scene, View};

/// A frame of a document as ops.
pub fn build_scene(doc: &Value, frame: f64, opts: &RenderOptions, view: &View) -> Scene {
    build_scene_blobs(doc, &Blobs::new(), frame, opts, view)
}

/// A frame of a document as ops, with the bytes its pixel drawings keep outside the document (`Loaded::blobs`).
pub fn build_scene_blobs(doc: &Value, blobs: &Blobs, frame: f64, opts: &RenderOptions, view: &View) -> Scene {
    let mut b = Builder { doc, blobs, frame, kinds: Kinds::new(), scene: Scene { width: view.width, height: view.height, ..Default::default() }, w: view.width as f64, h: view.height as f64, flatten: Some(opts.flatten).filter(|t| *t > 0.0) };
    b.frame(opts, Affine::new(view.transform));
    b.scene
}

struct Builder<'a> {
    doc: &'a Value,
    blobs: &'a Blobs,
    frame: f64,
    kinds: Kinds,
    scene: Scene,
    w: f64,
    h: f64,
    flatten: Option<f64>,
}

/// The colour of a CSS hex string, with `alpha` times its own alpha.
fn colour(c: &str, alpha: f64) -> AlphaColor<Srgb> {
    let [r, g, b, a] = rgba(c);
    AlphaColor::new([(r / 255.0) as f32, (g / 255.0) as f32, (b / 255.0) as f32, (a / 255.0 * alpha.clamp(0.0, 1.0)) as f32])
}

fn rect_path(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
    Rect::new(x0, y0, x1, y1).to_path(0.1)
}

/// How much a matrix scales lengths (the square root of its area factor).
fn scale_of(m: &Affine) -> f64 {
    let c = m.as_coeffs();
    (c[0] * c[3] - c[1] * c[2]).abs().sqrt()
}

impl Builder<'_> {
    fn flag(&mut self, what: &str) {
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
        self.nodes(&tree, opts, view, cam.as_ref());
    }

    fn nodes(&mut self, nodes: &[TreeNode], opts: &RenderOptions, view: Affine, cam: Option<&Value>) {
        for n in nodes {
            match n {
                TreeNode::Layer { layer, .. } => self.layer(layer, opts, view, cam),
                TreeNode::Folder { folder, children, .. } => {
                    if !jv::has(folder, "visible") && !opts.include_hidden {
                        continue;
                    }
                    let opacity = f_or(folder, "opacity", 1.0);
                    if opacity <= 0.0 {
                        continue;
                    }
                    if jv::has(folder, "blend") && s(folder, "blend") != Some("normal") {
                        self.flag("folder blend modes");
                    }
                    if list(folder, "effects").iter().any(|e| e.get("on") != Some(&Value::Bool(false))) {
                        self.flag("folder effects");
                    }
                    let group = opacity < 1.0;
                    if group {
                        self.push_group(opacity);
                    }
                    self.nodes(children, opts, view, cam);
                    if group {
                        self.scene.ops.push(Op::PopLayer);
                    }
                }
            }
        }
    }

    fn layer(&mut self, l: &Value, opts: &RenderOptions, view: Affine, cam: Option<&Value>) {
        if !opts.include_hidden && !jv::has(l, "visible") {
            return;
        }
        let kind = s(l, "kind").unwrap_or("vector");
        if kind == "camera" {
            return;
        }
        if jv::has(l, "mask") {
            self.flag("masks");
            return;
        }
        if jv::has(l, "clipToBelow") {
            self.flag("clip to the layer below");
        }
        if jv::has(l, "blend") && s(l, "blend") != Some("normal") {
            self.flag("layer blend modes");
        }
        if list(l, "effects").iter().any(|e| e.get("on") != Some(&Value::Bool(false))) {
            self.flag("layer effects");
        }
        if jv::has(l, "bind") {
            self.flag("rig");
        }
        let opacity = f_or(l, "opacity", 1.0);
        if opacity <= 0.0 {
            return;
        }
        let m = match layer_camera_matrix(self.doc, l, cam) {
            Some(c) => view * Affine::new(c),
            None => view,
        };
        let Some(d) = pose_at(&self.kinds, self.doc, l, self.frame, 0) else { return };
        let d = d.into_owned();
        let group = opacity < 1.0;
        if group {
            self.push_group(opacity);
        }
        let ps = if kind == "vector" { 1.0 } else { f_or(l, "pixelSize", 1.0) };
        self.drawing(&d, &m, ps, self.frame);
        if group {
            self.scene.ops.push(Op::PopLayer);
        }
    }

    // ------------------------------------------------------------ drawings and shapes

    /// One drawing: `ps` is its layer's pixel size, `frame` the frame tilemaps animate on (a symbol's own inside a symbol).
    fn drawing(&mut self, d: &Value, m: &Affine, ps: f64, frame: f64) {
        match s(d, "kind") {
            Some("vector") => {
                for sh in list(d, "shapes") {
                    self.shape(sh, m);
                }
            }
            Some("pixel") => {
                if let Some(p) = pixels::pixel_drawing(d, self.blobs, ps, m, (self.w, self.h)) {
                    self.image(p);
                }
            }
            Some("tilemap") => {
                for p in pixels::tilemap(self.doc, self.blobs, d, frame, ps, m, (self.w, self.h)) {
                    self.image(p);
                }
            }
            _ => {}
        }
    }

    fn shape(&mut self, sh: &Value, m: &Affine) {
        let ty = s(sh, "type").unwrap_or("");
        if ty == "instance" {
            if sh.get("posed").is_some() {
                self.instance(sh, m);
            }
            return;
        }
        if list(sh, "effects").iter().any(|e| e.get("on") != Some(&Value::Bool(false))) {
            self.flag("shape effects");
        }
        match ty {
            "stroke" => {
                if let Ok(t) = serde_json::from_value::<StrokeShape>(sh.clone()) {
                    self.brush_stroke(&t, m);
                }
            }
            "fill" => {
                if let Ok(t) = serde_json::from_value::<FillShape>(sh.clone()) {
                    let path = sub_paths(&t.paths, true);
                    self.fill_style(&path, t.gradient.as_ref(), &t.color, t.opacity, m);
                }
            }
            "path" => {
                if let Ok(t) = serde_json::from_value::<PathShape>(sh.clone()) {
                    if has_line_style(t.stroke.as_ref()) {
                        for part in expand_stroke(&t, ExpandOptions::default()) {
                            self.plain_path(&part.shape, m);
                        }
                    } else {
                        self.plain_path(&t, m);
                    }
                }
            }
            other => self.flag(&format!("{other} shapes")),
        }
    }

    fn brush_stroke(&mut self, t: &StrokeShape, m: &Affine) {
        let outline = compute_outline(t, false);
        let path = outline_path(&outline);
        self.fill(&path.transformed(m), Fill::NonZero, Paint::Solid(colour(&t.color, t.opacity)), m);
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
        let outline = kurbo::stroke(local.iter(), &style, &StrokeOpts::default(), tol);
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
        if opacity <= 0.0 || layers.is_empty() {
            return;
        }
        let mat = posed.get("matrix").and_then(Value::as_array).map(|a| a.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect::<Vec<_>>());
        let inner = match mat.as_deref() {
            Some([a, b, c, d, e, f]) => *m * Affine::new([*a, *b, *c, *d, *e, *f]),
            _ => *m,
        };
        if posed.get("look").is_some_and(|l| !l.is_null()) {
            self.flag("blend modes, effects, clipping or masks inside a symbol");
        }
        let tint = sh.get("tint").filter(|t| jv::truthy(Some(t)) && f_or(t, "amount", 0.0) > 0.0);
        let group = opacity < 1.0 || tint.is_some();
        if group {
            self.push_group(opacity);
        }
        for l in layers {
            let lo = f_or(l, "opacity", 1.0);
            if l.get("mesh").is_some_and(|x| !x.is_null()) {
                self.flag("bent (mesh) drawings");
            }
            if lo <= 0.0 {
                continue;
            }
            if lo < 1.0 {
                self.push_group(lo);
            }
            if let Some(d) = l.get("drawing") {
                self.drawing(d, &inner, f_or(l, "pixelSize", 1.0), l.get("frame").and_then(Value::as_f64).unwrap_or(self.frame));
            }
            if lo < 1.0 {
                self.scene.ops.push(Op::PopLayer);
            }
        }
        if let Some(t) = tint {
            let amount = f_or(t, "amount", 0.0).min(1.0);
            let c = colour(s(t, "color").unwrap_or("#000000"), 1.0);
            self.scene.ops.push(Op::PushLayer { clip: None, blend: BlendMode::new(Mix::Normal, Compose::SrcAtop), alpha: amount as f32 });
            self.scene.ops.push(Op::Fill { path: rect_path(0.0, 0.0, self.w, self.h), rule: Fill::NonZero, paint: Paint::Solid(c) });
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
    fn image(&mut self, (image, transform): pixels::Placed) {
        let q = pixels::image_quad(&image, &transform);
        let (x0, x1) = (q.iter().map(|p| p.x).fold(f64::MAX, f64::min), q.iter().map(|p| p.x).fold(f64::MIN, f64::max));
        let (y0, y1) = (q.iter().map(|p| p.y).fold(f64::MAX, f64::min), q.iter().map(|p| p.y).fold(f64::MIN, f64::max));
        if x1 < 0.0 || y1 < 0.0 || x0 > self.w || y0 > self.h {
            return;
        }
        self.scene.ops.push(Op::Image { image, transform });
    }

    /// Adds a fill of a view-space path, unless nothing of it can show.
    fn fill(&mut self, path: &BezPath, rule: Fill, paint: Paint, _m: &Affine) {
        if path.elements().is_empty() {
            return;
        }
        if matches!(&paint, Paint::Solid(c) if c.components[3] <= 0.0) {
            return;
        }
        let bb = path.control_box();
        if bb.x1 < -2.0 || bb.y1 < -2.0 || bb.x0 > self.w + 2.0 || bb.y0 > self.h + 2.0 {
            return;
        }
        let path = match self.flatten {
            Some(tol) => {
                let mut flat = BezPath::new();
                kurbo::flatten(path.iter(), tol, |el| flat.push(el));
                flat
            }
            None => path.clone(),
        };
        self.scene.ops.push(Op::Fill { path, rule, paint });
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
