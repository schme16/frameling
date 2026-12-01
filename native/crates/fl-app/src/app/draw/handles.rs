//! The box round a selection and the handles on it (`src/canvas/geometry.ts`): where the four corners and the round turning handle
//! are, which one a click is on, and the matrix a drag of each one makes. Pure, in document pixels.

use fl_doc::shape_geom::rect_centre;
use fl_doc::shape_kinds::ShapeBox;
use fl_geom::matrix::{rotate_about, scale_about, Matrix};

/// How close (screen pixels) the pointer must be to grab a handle, and how far the rotate handle floats above the box.
pub const HANDLE_GRAB: f64 = 9.0;
pub const ROTATE_OFFSET: f64 = 28.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Nw,
    Ne,
    Se,
    Sw,
    Rotate,
}

impl Handle {
    pub fn opposite(self) -> Handle {
        match self {
            Handle::Nw => Handle::Se,
            Handle::Ne => Handle::Sw,
            Handle::Se => Handle::Nw,
            Handle::Sw => Handle::Ne,
            Handle::Rotate => Handle::Rotate,
        }
    }
}

pub fn handle_point(b: &ShapeBox, h: Handle, zoom: f64) -> (f64, f64) {
    match h {
        Handle::Nw => (b.x, b.y),
        Handle::Ne => (b.x + b.w, b.y),
        Handle::Se => (b.x + b.w, b.y + b.h),
        Handle::Sw => (b.x, b.y + b.h),
        Handle::Rotate => (b.x + b.w / 2.0, b.y - ROTATE_OFFSET / zoom),
    }
}

/// Which handle the point is on, if any (the turning handle first).
pub fn hit_handle(b: &ShapeBox, x: f64, y: f64, zoom: f64) -> Option<Handle> {
    [Handle::Rotate, Handle::Nw, Handle::Ne, Handle::Se, Handle::Sw].into_iter().find(|&h| {
        let p = handle_point(b, h, zoom);
        (p.0 - x).hypot(p.1 - y) * zoom <= HANDLE_GRAB
    })
}

/// The matrix for dragging a corner handle to (px, py). The opposite corner stays put (or the centre, with `from_centre`). `keep_aspect`
/// keeps proportions. Dragging past the opposite side flips the shapes, the way you'd expect.
pub fn scale_matrix_for_handle(b: &ShapeBox, handle: Handle, px: f64, py: f64, keep_aspect: bool, from_centre: bool) -> Matrix {
    let anchor = if from_centre { rect_centre(b) } else { handle_point(b, handle.opposite(), 1.0) };
    let h = handle_point(b, handle, 1.0);
    let (ox, oy) = (h.0 - anchor.0, h.1 - anchor.1);
    let mut sx = if ox.abs() < 1e-9 { 1.0 } else { (px - anchor.0) / ox };
    let mut sy = if oy.abs() < 1e-9 { 1.0 } else { (py - anchor.1) / oy };
    let floor = 0.001;
    if sx.abs() < floor {
        sx = if sx < 0.0 { -floor } else { floor };
    }
    if sy.abs() < floor {
        sy = if sy < 0.0 { -floor } else { floor };
    }
    if keep_aspect {
        let k = sx.abs().max(sy.abs());
        sx = if sx < 0.0 { -1.0 } else { 1.0 } * k;
        sy = if sy < 0.0 { -1.0 } else { 1.0 } * k;
    }
    scale_about(sx, sy, anchor.0, anchor.1)
}

/// The matrix for turning a box about its centre by dragging the rotate handle from `start_angle` to the pointer.
pub fn rotate_matrix_for_handle(b: &ShapeBox, start_angle: f64, px: f64, py: f64, snap: bool) -> Matrix {
    let c = rect_centre(b);
    let mut delta = fl_geom::jsmath::atan2(py - c.1, px - c.0) - start_angle;
    if snap {
        let step = std::f64::consts::PI / 12.0;
        delta = ((delta / step) + 0.5).floor() * step;
    }
    rotate_about(delta, c.0, c.1)
}

/// Angle from a box's centre to a point, in radians.
pub fn angle_from_centre(b: &ShapeBox, x: f64, y: f64) -> f64 {
    let c = rect_centre(b);
    fl_geom::jsmath::atan2(y - c.1, x - c.0)
}

/// Flip a box's contents across its vertical (`h`) or horizontal middle.
pub fn flip_matrix(b: &ShapeBox, horizontal: bool) -> Matrix {
    let c = rect_centre(b);
    if horizontal {
        scale_about(-1.0, 1.0, c.0, c.1)
    } else {
        scale_about(1.0, -1.0, c.0, c.1)
    }
}

pub fn rect_from_points(a: (f64, f64), b: (f64, f64)) -> ShapeBox {
    ShapeBox { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }
}

pub fn rects_intersect(a: &ShapeBox, b: &ShapeBox) -> bool {
    a.x <= b.x + b.w && b.x <= a.x + a.w && a.y <= b.y + b.h && b.y <= a.y + a.h
}
