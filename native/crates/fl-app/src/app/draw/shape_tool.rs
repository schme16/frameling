//! The shape tools: Rectangle, Ellipse, Line, Polygon and Star (`src/tools/shapes.ts`, `polystar.ts`). Drag to draw. Shift keeps a
//! rectangle square, an ellipse round, a line at 45 degree steps and a polygon or star even; Alt draws from the middle. The outline
//! and fill come from the two colour boxes. This file is the geometry and the shape each drag makes (pure, held to the goldens); the
//! drag itself is in `mod.rs`, with the same snapping and the same one undo step as today's.
//!
//! Left for later waves: gradient wells, and the
//! second window that follows a shape while it is dragged.

use fl_doc::doc::uid;
use fl_doc::shape_kinds::ShapeBox;
use fl_format::types::{LineCap, LineJoin, PathStroke};
use fl_geom::bezier::V;
use fl_geom::line_style::{stroke_with_style, LineStyleChoice};
use fl_geom::perspective_plane::{choose_plane, plane_map, project_sub_path, projected_ellipse, Box2, PlaneChoice};
use serde_json::{json, Value};

pub type Pt = (f64, f64);

/// The control point distance that makes a quarter of a circle out of a cubic bezier.
const KAPPA: f64 = 0.5522847498307936;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rect,
    Ellipse,
    Line,
    Polygon,
    Star,
}

impl Kind {
    pub fn of(tool: &str) -> Option<Kind> {
        Some(match tool {
            "rect" => Kind::Rect,
            "ellipse" => Kind::Ellipse,
            "line" => Kind::Line,
            "polygon" => Kind::Polygon,
            "star" => Kind::Star,
            _ => return None,
        })
    }

    /// The tool's name in the step "Draw rectangle" and in "Rectangles draw on vector layers" (`label`, then plural).
    pub fn label(self) -> &'static str {
        match self {
            Kind::Rect => "Rectangle",
            Kind::Ellipse => "Ellipse",
            Kind::Line => "Line",
            Kind::Polygon => "Polygon",
            Kind::Star => "Star",
        }
    }

    /// What `canEdit` calls them in the hint.
    pub fn what(self) -> &'static str {
        match self {
            Kind::Rect => "Rectangles",
            Kind::Ellipse => "Ellipses",
            Kind::Line => "Lines",
            Kind::Polygon => "Polygons",
            Kind::Star => "Stars",
        }
    }
}

/// The settings the shape tools read (`ToolSettings`).
#[derive(Clone, Debug)]
pub struct ShapeSettings {
    /// Outline thickness.
    pub stroke: f64,
    pub corner_radius: f64,
    pub polygon_sides: f64,
    pub star_points: f64,
    /// How deep a star's dips go, 10 to 95 percent.
    pub star_inner: f64,
    /// New lines and shapes: dashes, width along the line and arrow heads.
    pub line: LineStyleChoice,
    /// Rectangles and ellipses with perspective guides showing: which plane they lie on, and the vanishing points to follow (empty when
    /// there are none showing). The tool fills the points in for each shape it builds.
    pub plane: PlaneChoice,
    pub vps: Vec<Pt>,
}

impl Default for ShapeSettings {
    fn default() -> Self {
        ShapeSettings {
            stroke: 4.0,
            corner_radius: 0.0,
            polygon_sides: 6.0,
            star_points: 5.0,
            star_inner: 45.0,
            line: LineStyleChoice { line_dash: Some("solid".into()), line_width: Some("even".into()), arrow_start: Some("none".into()), arrow_end: Some("none".into()) },
            plane: PlaneChoice::Auto,
            vps: Vec::new(),
        }
    }
}

/// The colours a shape is drawn with: the fill (or none), the outline (or none) and the line's own colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Colours {
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub line: String,
}

/// The two opposite corners a drag makes. Shift makes the box square, Alt grows it from the starting point.
pub fn drag_corners(a: Pt, b: Pt, shift: bool, alt: bool) -> (Pt, Pt) {
    let (mut dx, mut dy) = (b.0 - a.0, b.1 - a.1);
    if shift {
        let m = dx.abs().max(dy.abs());
        dx = if dx < 0.0 { -1.0 } else { 1.0 } * m;
        dy = if dy < 0.0 { -1.0 } else { 1.0 } * m;
    }
    (if alt { (a.0 - dx, a.1 - dy) } else { a }, (a.0 + dx, a.1 + dy))
}

/// The box a drag makes. Shift makes it square, Alt grows it from the starting point.
pub fn drag_rect(a: Pt, b: Pt, shift: bool, alt: bool) -> ShapeBox {
    let (p, q) = drag_corners(a, b, shift, alt);
    ShapeBox { x: p.0.min(q.0), y: p.1.min(q.1), w: (q.0 - p.0).abs(), h: (q.1 - p.1).abs() }
}

/// The two ends of a line drag. Shift snaps to 45 degree steps, Alt makes the start the middle.
pub fn drag_line(a: Pt, b: Pt, shift: bool, alt: bool) -> (Pt, Pt) {
    let (mut dx, mut dy) = (b.0 - a.0, b.1 - a.1);
    if shift {
        let len = dx.hypot(dy);
        let step = std::f64::consts::PI / 4.0;
        let ang = js_round(fl_geom::jsmath::atan2(dy, dx) / step) * step;
        dx = fl_geom::jsmath::cos(ang) * len;
        dy = fl_geom::jsmath::sin(ang) * len;
    }
    if alt {
        ((a.0 - dx, a.1 - dy), (a.0 + dx, a.1 + dy))
    } else {
        (a, (a.0 + dx, a.1 + dy))
    }
}

fn pt(x: f64, y: f64) -> Value {
    json!({"x": x, "y": y})
}

fn pt_c(x: f64, y: f64, c1: (f64, f64), c2: (f64, f64)) -> Value {
    json!({"x": x, "y": y, "c1": {"x": c1.0, "y": c1.1}, "c2": {"x": c2.0, "y": c2.1}})
}

/// A rectangle outline; `radius` rounds the corners (with bezier arcs).
pub fn rect_sub_path(r: &ShapeBox, radius: f64) -> Value {
    let ShapeBox { x, y, w, h } = *r;
    let rad = 0f64.max(radius.min(w / 2.0).min(h / 2.0));
    if rad < 0.01 {
        return json!({"closed": true, "points": [pt(x, y), pt(x + w, y), pt(x + w, y + h), pt(x, y + h)]});
    }
    let k = KAPPA * rad;
    json!({"closed": true, "points": [
        pt_c(x + rad, y, (x, y + rad - k), (x + rad - k, y)),
        pt(x + w - rad, y),
        pt_c(x + w, y + rad, (x + w - rad + k, y), (x + w, y + rad - k)),
        pt(x + w, y + h - rad),
        pt_c(x + w - rad, y + h, (x + w, y + h - rad + k), (x + w - rad + k, y + h)),
        pt(x + rad, y + h),
        pt_c(x, y + h - rad, (x + rad - k, y + h), (x, y + h - rad + k)),
        pt(x, y + rad),
    ]})
}

/// An ellipse as four bezier curves.
pub fn ellipse_sub_path(r: &ShapeBox) -> Value {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (rx, ry) = (r.w / 2.0, r.h / 2.0);
    let (kx, ky) = (KAPPA * rx, KAPPA * ry);
    json!({"closed": true, "points": [
        // The first point carries the curve that closes the loop (from the top back round to the right).
        pt_c(cx + rx, cy, (cx + kx, cy - ry), (cx + rx, cy - ky)),
        pt_c(cx, cy + ry, (cx + rx, cy + ky), (cx + kx, cy + ry)),
        pt_c(cx - rx, cy, (cx - kx, cy + ry), (cx - rx, cy + ky)),
        pt_c(cx, cy - ry, (cx - rx, cy - ky), (cx - kx, cy - ry)),
    ]})
}

pub fn line_sub_path(a: Pt, b: Pt) -> Value {
    json!({"closed": false, "points": [pt(a.0, a.1), pt(b.0, b.1)]})
}

/// Corners of a polygon (or a star, with `inner` from 0 to 1) round a circle of radius 1, the first one pointing up.
pub fn poly_points(count: f64, inner: Option<f64>) -> Vec<Pt> {
    let n = 3.0f64.max(js_round(count)) as usize;
    let steps = if inner.is_none() { n } else { n * 2 };
    (0..steps)
        .map(|i| {
            let a = -std::f64::consts::PI / 2.0 + (i as f64 * std::f64::consts::PI * 2.0) / steps as f64;
            let r = match inner {
                Some(k) if i % 2 == 1 => k,
                _ => 1.0,
            };
            (fl_geom::jsmath::cos(a) * r, fl_geom::jsmath::sin(a) * r)
        })
        .collect()
}

/// `Math.round`: halves go up.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// The corners fitted into a box. `even` keeps the shape's own proportions (centred, as big as fits); otherwise it stretches to fill the box exactly.
pub fn fit_points(pts: &[Pt], r: &ShapeBox, even: bool) -> Vec<Pt> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in pts {
        x0 = x0.min(p.0);
        y0 = y0.min(p.1);
        x1 = x1.max(p.0);
        y1 = y1.max(p.1);
    }
    let (mut sx, mut sy) = (r.w / (x1 - x0), r.h / (y1 - y0));
    if even {
        let m = sx.min(sy);
        sx = m;
        sy = m;
    }
    let ox = r.x + (r.w - (x1 - x0) * sx) / 2.0 - x0 * sx;
    let oy = r.y + (r.h - (y1 - y0) * sy) / 2.0 - y0 * sy;
    pts.iter().map(|p| (ox + p.0 * sx, oy + p.1 * sy)).collect()
}

pub fn poly_star_sub_path(kind: Kind, r: &ShapeBox, even: bool, s: &ShapeSettings) -> Value {
    let unit = if kind == Kind::Polygon { poly_points(s.polygon_sides, None) } else { poly_points(s.star_points, Some(0.05f64.max(0.95f64.min(s.star_inner / 100.0)))) };
    let pts: Vec<Value> = fit_points(&unit, r, even).iter().map(|p| pt(p.0, p.1)).collect();
    json!({"closed": true, "points": pts})
}

pub(crate) fn outline(color: &str, width: f64, join: LineJoin, s: &ShapeSettings) -> Value {
    let base = PathStroke { color: color.to_string(), width, join, cap: LineCap::Round, dash: None, dash_offset: None, arrow_start: None, arrow_end: None, arrow_size: None, widths: None, trim: None, rest: Default::default() };
    super::stroke::norm(serde_json::to_value(stroke_with_style(&base, &s.line)).expect("an outline is JSON"))
}

/// The shape for a drag, from the fill and outline colours (either can be none) and the tool's settings; None when it would be nothing.
/// A line is all outline, so it always uses the line colour. `id` is None for a shape that lands (it takes `uid("sh")`, only once it is
/// known to be a shape), "live" for the picture of one.
pub fn make_shape(kind: Kind, a: Pt, b: Pt, shift: bool, alt: bool, colours: &Colours, s: &ShapeSettings, id: Option<&str>) -> Option<Value> {
    let (path, fill, stroke) = match kind {
        Kind::Line => {
            let (p, q) = drag_line(a, b, shift, alt);
            if (q.0 - p.0).hypot(q.1 - p.1) < 1.0 {
                return None;
            }
            (line_sub_path(p, q), Value::Null, outline(&colours.line, s.stroke, LineJoin::Round, s))
        }
        Kind::Rect | Kind::Ellipse | Kind::Polygon | Kind::Star => {
            let r = drag_rect(a, b, shift, alt);
            if r.w < 1.0 || r.h < 1.0 || (colours.fill.is_none() && colours.stroke.is_none()) {
                return None;
            }
            let (path, join) = match kind {
                Kind::Rect => (on_plane(kind, rect_sub_path(&r, s.corner_radius), &r, (a, b, shift, alt), s), if s.corner_radius > 0.0 { LineJoin::Round } else { LineJoin::Miter }),
                Kind::Ellipse => (on_plane(kind, ellipse_sub_path(&r), &r, (a, b, shift, alt), s), LineJoin::Round),
                _ => (poly_star_sub_path(kind, &r, shift, s), LineJoin::Round),
            };
            let stroke = colours.stroke.as_deref().map_or(Value::Null, |c| outline(c, s.stroke, join, s));
            (path, colours.fill.clone().map_or(Value::Null, Value::from), stroke)
        }
    };
    let id = id.map_or_else(new_id, String::from);
    Some(json!({"id": id, "type": "path", "paths": [super::stroke::norm(path)], "fill": fill, "stroke": stroke, "opacity": 1}))
}

/// With perspective guides showing, a rectangle or ellipse follows the plane it is drawn on (`makeShape`'s `persp`): the flat outline, or the
/// same carried onto the plane the drag chose. Flat when there are no guides, "Flat" is chosen, or the drag crosses a vanishing point.
fn on_plane(kind: Kind, flat: Value, r: &ShapeBox, drag: (Pt, Pt, bool, bool), s: &ShapeSettings) -> Value {
    let vps: Vec<V> = s.vps.iter().map(|p| V { x: p.0, y: p.1 }).collect();
    let b = Box2 { x: r.x, y: r.y, w: r.w, h: r.h };
    let Some(plane) = choose_plane(s.plane, &vps, b) else { return flat };
    let (p, q) = drag_corners(drag.0, drag.1, drag.2, drag.3);
    let Some((_, map)) = plane_map(V { x: p.0, y: p.1 }, V { x: q.0, y: q.1 }, &plane) else { return flat };
    let warped = if kind == Kind::Rect {
        serde_json::from_value::<fl_format::types::SubPath>(flat.clone()).ok().and_then(|sp| project_sub_path(&sp, &map)).and_then(|sp| serde_json::to_value(sp).ok())
    } else {
        projected_ellipse(b, &map).and_then(|sp| serde_json::to_value(sp).ok())
    };
    warped.unwrap_or(flat)
}

/// The id a landed shape takes (`uid('sh')`).
pub fn new_id() -> String {
    uid("sh")
}
