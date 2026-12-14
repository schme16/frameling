//! The maths of the Transform box (`src/transform/box.ts`). Pure, no store and no screen, so every handle and every modifier can be tested alone.
//!
//! A **frame** is the box round what is selected: `r0` is the selection's box when the session began, and `m` is the whole change so far, as one
//! matrix that is always applied to the ORIGINAL shapes (or pixels). So however many drags a session takes, the document only ever sees one
//! matrix, and nothing is resampled twice. The box on screen is `r0` carried through `m`: a turned, stretched, slanted box. `pivot` is where
//! turning happens, kept in the original box's own coordinates so it travels with the box.
//!
//! Every drag works from the frame as it was when the pointer went down (`f0`) and gives the new whole matrix, so letting the pointer wander
//! back puts things back exactly. The typed numbers (`fl_doc::edit_ops`) and these drags build their matrices with the same functions
//! (`turn_box_by`, `slant_box_by`, `scale_about`), so a typed turn and a dragged turn agree to the last digit.

use crate::app::draw::handles::{HANDLE_GRAB, ROTATE_OFFSET};
use fl_doc::edit_ops::{slant_box_by, turn_box_by, Rect, MAX_SLANT};
use fl_geom::matrix::{apply, multiply, scale_about, translate, Matrix, IDENTITY};

pub type Pt = (f64, f64);

/// What a pointer can land on: a handle, the turn knob, the pivot, or the middle of the box (to move it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxHit {
    Nw,
    Ne,
    Se,
    Sw,
    N,
    E,
    S,
    W,
    Rotate,
    Pivot,
    Move,
}

/// The eight handles (corners and sides): what a stretch or a slant is dragged by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Nw,
    Ne,
    Se,
    Sw,
    N,
    E,
    S,
    W,
}

impl Handle {
    pub const CORNERS: [Handle; 4] = [Handle::Nw, Handle::Ne, Handle::Se, Handle::Sw];
    pub const EDGES: [Handle; 4] = [Handle::N, Handle::E, Handle::S, Handle::W];

    pub fn is_corner(self) -> bool {
        matches!(self, Handle::Nw | Handle::Ne | Handle::Se | Handle::Sw)
    }

    #[cfg(test)]
    pub fn of(id: &str) -> Option<Handle> {
        Some(match id {
            "nw" => Handle::Nw,
            "ne" => Handle::Ne,
            "se" => Handle::Se,
            "sw" => Handle::Sw,
            "n" => Handle::N,
            "e" => Handle::E,
            "s" => Handle::S,
            "w" => Handle::W,
            _ => return None,
        })
    }

    fn opposite(self) -> Handle {
        match self {
            Handle::Nw => Handle::Se,
            Handle::Se => Handle::Nw,
            Handle::Ne => Handle::Sw,
            Handle::Sw => Handle::Ne,
            Handle::N => Handle::S,
            Handle::S => Handle::N,
            Handle::E => Handle::W,
            Handle::W => Handle::E,
        }
    }

    pub fn hit(self) -> BoxHit {
        match self {
            Handle::Nw => BoxHit::Nw,
            Handle::Ne => BoxHit::Ne,
            Handle::Se => BoxHit::Se,
            Handle::Sw => BoxHit::Sw,
            Handle::N => BoxHit::N,
            Handle::E => BoxHit::E,
            Handle::S => BoxHit::S,
            Handle::W => BoxHit::W,
        }
    }
}

impl BoxHit {
    /// The handle this is, when it is one.
    pub fn handle(self) -> Option<Handle> {
        Some(match self {
            BoxHit::Nw => Handle::Nw,
            BoxHit::Ne => Handle::Ne,
            BoxHit::Se => Handle::Se,
            BoxHit::Sw => Handle::Sw,
            BoxHit::N => Handle::N,
            BoxHit::E => Handle::E,
            BoxHit::S => Handle::S,
            BoxHit::W => Handle::W,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The selection's box when the session began (document pixels).
    pub r0: Rect,
    /// The whole change so far, applied to the original shapes.
    pub m: Matrix,
    /// The turning point, in `r0`'s own coordinates.
    pub pivot: Pt,
    /// Where `r0` sits before any change: the identity for a box that is upright, or the turn and slant of a lone turned item, so the
    /// box lies along the item's own sides. `m` is still only the change (the box on the page is `m` after `base`, then `r0`).
    pub base: Matrix,
}

pub fn rect_centre(r: &Rect) -> Pt {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

pub fn frame_of(r0: Rect) -> Frame {
    Frame { r0, m: IDENTITY, pivot: rect_centre(&r0), base: IDENTITY }
}

/// A frame whose box `r0` lies along `base` (a turned item's own box and matrix), with nothing changed yet.
pub fn frame_turned(r0: Rect, base: Matrix) -> Frame {
    Frame { base, ..frame_of(r0) }
}

/// The whole matrix that puts the box's own coordinates on the page.
pub fn full(f: &Frame) -> Matrix {
    if f.base == IDENTITY {
        f.m
    } else {
        multiply(&f.m, &f.base)
    }
}

/// A change made in the box's own coordinates (`local`, a stretch or a slant along its sides) as the matrix to carry in `m`.
fn in_local(f0: &Frame, local: &Matrix) -> Matrix {
    if f0.base == IDENTITY {
        return multiply(&f0.m, local);
    }
    match inverse(&f0.base) {
        Some(inv) => multiply(&multiply(&f0.m, &multiply(&f0.base, local)), &inv),
        None => f0.m,
    }
}

const EPS: f64 = 1e-9;

/// Turns snap to this many degrees with Shift, and skews do too.
pub const SNAP_DEGREES: f64 = 15.0;

/// The matrix that undoes `m`, or none when `m` has squashed everything flat.
pub fn inverse(m: &Matrix) -> Option<Matrix> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < EPS || det.is_nan() {
        return None;
    }
    Some(fl_doc::symbols::invert(m))
}

pub fn is_identity(m: &Matrix) -> bool {
    m.iter().zip(IDENTITY.iter()).all(|(v, i)| (v - i).abs() < 1e-9)
}

/// The nine points of a box that handles and the pivot sit on, in the box's own coordinates.
pub struct Local {
    pub nw: Pt,
    pub n: Pt,
    pub ne: Pt,
    pub e: Pt,
    pub se: Pt,
    pub s: Pt,
    pub sw: Pt,
    pub w: Pt,
    pub centre: Pt,
}

impl Local {
    pub fn of(&self, h: Handle) -> Pt {
        match h {
            Handle::Nw => self.nw,
            Handle::N => self.n,
            Handle::Ne => self.ne,
            Handle::E => self.e,
            Handle::Se => self.se,
            Handle::S => self.s,
            Handle::Sw => self.sw,
            Handle::W => self.w,
        }
    }

    /// All nine, in the order the generator lists them.
    pub fn all(&self) -> [Pt; 9] {
        [self.nw, self.n, self.ne, self.e, self.se, self.s, self.sw, self.w, self.centre]
    }
}

pub fn local_points(r: &Rect) -> Local {
    let (x, y, w, h) = (r.x, r.y, r.w, r.h);
    Local { nw: (x, y), n: (x + w / 2.0, y), ne: (x + w, y), e: (x + w, y + h / 2.0), se: (x + w, y + h), s: (x + w / 2.0, y + h), sw: (x, y + h), w: (x, y + h / 2.0), centre: (x + w / 2.0, y + h / 2.0) }
}

/// Where a point of the original box is now (document pixels).
pub fn place(f: &Frame, p: Pt) -> Pt {
    let m = full(f);
    apply(&m, p.0, p.1)
}

/// The four corners of the box as it is now, clockwise from the top left corner of the original.
pub fn corners(f: &Frame) -> [Pt; 4] {
    let l = local_points(&f.r0);
    [place(f, l.nw), place(f, l.ne), place(f, l.se), place(f, l.sw)]
}

pub fn pivot_point(f: &Frame) -> Pt {
    place(f, f.pivot)
}

/// The turn knob: out past the middle of the top edge, along the way the box's top faces. Gives the foot of the stem and the knob.
pub fn rotate_knob(f: &Frame, zoom: f64) -> (Pt, Pt) {
    let l = local_points(&f.r0);
    let top = place(f, l.n);
    let mid = place(f, l.centre);
    let (mut dx, mut dy) = (top.0 - mid.0, top.1 - mid.1);
    let len = dx.hypot(dy);
    if len < EPS {
        (dx, dy) = (0.0, -1.0);
    } else {
        (dx, dy) = (dx / len, dy / len);
    }
    let off = ROTATE_OFFSET / zoom;
    (top, (top.0 + dx * off, top.1 + dy * off))
}

fn dist(a: Pt, b: Pt) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// How far a point is from a segment, and how far along it the nearest spot is (0 to 1).
fn near_on_segment(a: Pt, b: Pt, p: Pt) -> (f64, f64) {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let len2 = vx * vx + vy * vy;
    let t = if len2 < EPS { 0.0 } else { (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2).clamp(0.0, 1.0) };
    ((a.0 + vx * t - p.0).hypot(a.1 + vy * t - p.1), t)
}

/// True when the point is inside the four corners, however the box has been turned or flipped.
pub fn inside_quad(q: &[Pt], p: Pt) -> bool {
    let (mut pos, mut neg) = (0, 0);
    for i in 0..q.len() {
        let (a, b) = (q[i], q[(i + 1) % q.len()]);
        let cross = (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
        if cross > 0.0 {
            pos += 1;
        } else if cross < 0.0 {
            neg += 1;
        }
    }
    pos == 0 || neg == 0
}

/// What is under the pointer. The pivot first (it sits on top), then the turn knob, the corners, the edges (the whole length of one, not just
/// its little square), and last the inside, which moves. On a tiny box the grab zones shrink so the middle stays reachable.
pub fn hit_box(f: &Frame, x: f64, y: f64, zoom: f64) -> Option<BoxHit> {
    let p = (x, y);
    let grab = HANDLE_GRAB / zoom;
    let q = corners(f);
    let l = local_points(&f.r0);
    let shortest = dist(q[0], q[1]).min(dist(q[1], q[2]));
    // The pivot sits in the middle to begin with, so its grab is small enough to leave the rest of the middle for moving.
    if dist(pivot_point(f), p) <= (grab * 0.75).min(shortest / 5.0) {
        return Some(BoxHit::Pivot);
    }
    if dist(rotate_knob(f, zoom).1, p) <= grab {
        return Some(BoxHit::Rotate);
    }
    // A box only a few pixels across would be all handle; the grab zones shrink so its middle stays a middle.
    let g = grab.min(shortest / 3.0);
    for (i, h) in Handle::CORNERS.iter().enumerate() {
        if dist(q[i], p) <= g {
            return Some(h.hit());
        }
    }
    let mut best: Option<(Handle, f64)> = None;
    for (i, h) in Handle::EDGES.iter().enumerate() {
        let (d_near, t) = near_on_segment(q[i], q[(i + 1) % 4], p);
        // The middle square always grabs; along the rest of the edge a thinner strip does.
        let d = if dist(place(f, l.of(*h)), p) <= g {
            0.0
        } else if d_near <= g * 0.6 && t > 0.12 && t < 0.88 {
            d_near
        } else {
            f64::INFINITY
        };
        if d < best.map_or(f64::INFINITY, |b| b.1) {
            best = Some((*h, d));
        }
    }
    if let Some((h, _)) = best {
        return Some(h.hit());
    }
    inside_quad(&q, p).then_some(BoxHit::Move)
}

// ---------------------------------------------------------------- dragging

/// Sizes never go through zero in one step: past it the shape flips, which is what dragging over the far side means.
const FLOOR: f64 = 0.001;

fn ratio(to: f64, from: f64, handle: f64) -> f64 {
    let d = handle - from;
    if d.abs() < EPS {
        return 1.0;
    }
    let r = (to - from) / d;
    if r.abs() < FLOOR {
        if r < 0.0 {
            -FLOOR
        } else {
            FLOOR
        }
    } else {
        r
    }
}

/// The pointer in the original box's own coordinates (so a turned or slanted box is dragged along its own sides).
fn local_of(f0: &Frame, p: Pt) -> Option<Pt> {
    inverse(&full(f0)).map(|inv| apply(&inv, p.0, p.1))
}

/// Dragging a corner or an edge to `p`. The side or corner opposite stays put, or the pivot with `alt` (the middle, until it is moved). A corner
/// stretches both ways; with `shift` it keeps its proportions. An edge squashes or stretches one way only; with `shift` the other way follows,
/// to keep proportions.
pub fn stretch_box(f0: &Frame, handle: Handle, p: Pt, shift: bool, alt: bool) -> Matrix {
    let Some(q) = local_of(f0, p) else { return f0.m };
    let l = local_points(&f0.r0);
    let h = l.of(handle);
    let opp = l.of(handle.opposite());
    let anchor = if alt { f0.pivot } else { opp };
    let (mut sx, mut sy) = (1.0, 1.0);
    if handle.is_corner() {
        sx = ratio(q.0, anchor.0, h.0);
        sy = ratio(q.1, anchor.1, h.1);
        if shift {
            let k = sx.abs().max(sy.abs());
            sx = if sx < 0.0 { -1.0 } else { 1.0 } * k;
            sy = if sy < 0.0 { -1.0 } else { 1.0 } * k;
        }
    } else if matches!(handle, Handle::E | Handle::W) {
        sx = ratio(q.0, anchor.0, h.0);
        if shift {
            sy = sx;
        }
    } else {
        sy = ratio(q.1, anchor.1, h.1);
        if shift {
            sx = sy;
        }
    }
    // The other way of an edge drag scales about the middle (or the pivot), so the shape stays level with itself.
    let ax = if matches!(handle, Handle::N | Handle::S) { if alt { f0.pivot.0 } else { l.centre.0 } } else { anchor.0 };
    let ay = if matches!(handle, Handle::E | Handle::W) { if alt { f0.pivot.1 } else { l.centre.1 } } else { anchor.1 };
    in_local(f0, &scale_about(sx, sy, ax, ay))
}

/// Dragging an edge from `start` (where the pointer went down) to `p` as a skew: the edge slides along itself by how far the pointer has moved
/// since the press, and the opposite edge stays put (the pivot, with `alt`). The press can land anywhere on the edge, not only on its middle
/// square, so the slide is the pointer's travel and never its distance from the handle. The angle is worked out and built by `slant_box_by`,
/// the same as the Slant number. `snap` rounds it to steps.
pub fn skew_box(f0: &Frame, handle: Handle, start: Pt, p: Pt, alt: bool, snap: bool) -> Matrix {
    let (Some(q), Some(q0)) = (local_of(f0, p), local_of(f0, start)) else { return f0.m };
    let l = local_points(&f0.r0);
    let h = l.of(handle);
    let across = matches!(handle, Handle::N | Handle::S);
    let from = if alt { f0.pivot } else { l.of(handle.opposite()) };
    let run = if across { h.1 - from.1 } else { h.0 - from.0 };
    if run.abs() < EPS {
        return f0.m;
    }
    let slide = if across { q.0 - q0.0 } else { q.1 - q0.1 };
    let mut deg = (slide / run).atan().to_degrees();
    if snap {
        deg = js_round(deg / SNAP_DEGREES) * SNAP_DEGREES;
    }
    deg = deg.clamp(-MAX_SLANT, MAX_SLANT);
    match slant_box_by(f0.r0, deg, Some(from), across) {
        Some(local) => in_local(f0, &local),
        None => f0.m,
    }
}

/// `Math.round`: halves go up.
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// The angle (radians) of a point from the pivot, as it is in the document. Call when a turn begins.
pub fn angle_from_pivot(f: &Frame, p: Pt) -> f64 {
    let c = pivot_point(f);
    (p.1 - c.1).atan2(p.0 - c.0)
}

/// How far the box is turned (radians, clockwise on screen): the direction its top-left to top-right side points.
pub fn box_angle(m: &Matrix) -> f64 {
    m[1].atan2(m[0])
}

/// Dragging the turn knob to `p`, from where it was picked up (`start`, from `angle_from_pivot`). The turn is about the pivot. With `snap` the
/// box's own angle (not just this drag's) lands on whole steps, so a box that started crooked snaps to the straight angles rather than staying
/// crooked.
pub fn turn_box(f0: &Frame, start: f64, p: Pt, snap: bool) -> Matrix {
    let pv = pivot_point(f0);
    let mut delta = (p.1 - pv.1).atan2(p.0 - pv.0) - start;
    if snap {
        let step = SNAP_DEGREES * std::f64::consts::PI / 180.0;
        let at = box_angle(&full(f0));
        delta = js_round((at + delta) / step) * step - at;
    }
    match turn_box_by(f0.r0, delta * 180.0 / std::f64::consts::PI, Some(pv)) {
        Some(rot) => multiply(&rot, &f0.m),
        None => f0.m,
    }
}

/// Moving the whole box by an amount (document pixels).
pub fn move_box(f0: &Frame, dx: f64, dy: f64) -> Matrix {
    if dx != 0.0 || dy != 0.0 {
        multiply(&translate(dx, dy), &f0.m)
    } else {
        f0.m
    }
}

/// The way an arrow key nudges (one step right, left, down or up), or none for any other key.
#[cfg(test)]
pub fn arrow_step(key: &str) -> Option<(f64, f64)> {
    match key {
        "ArrowLeft" => Some((-1.0, 0.0)),
        "ArrowRight" => Some((1.0, 0.0)),
        "ArrowUp" => Some((0.0, -1.0)),
        "ArrowDown" => Some((0.0, 1.0)),
        _ => None,
    }
}

/// Where the pivot goes when dragged to `p`: it clings to the handles and the middle when close, and is otherwise free.
pub fn move_pivot(f: &Frame, p: Pt, zoom: f64, cling: bool) -> Pt {
    let Some(q) = local_of(f, p) else { return f.pivot };
    if !cling {
        return q;
    }
    let l = local_points(&f.r0);
    let reach = HANDLE_GRAB * 0.9 / zoom;
    let mut best: Option<Pt> = None;
    let mut bd = reach;
    for k in l.all() {
        let d = dist(place(f, k), p);
        if d <= bd {
            bd = d;
            best = Some(k);
        }
    }
    best.unwrap_or(q)
}

// ---------------------------------------------------------------- reading it back

/// The box in numbers a person would say: how wide and tall it is now, how far turned and how slanted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Readout {
    pub w: f64,
    pub h: f64,
    pub turn: f64,
    pub slant: f64,
}

pub fn readout(f: &Frame) -> Readout {
    let t = fl_doc::symbols::decompose(&full(f), (0.0, 0.0));
    let g = |k: &str| t[k].as_f64().unwrap_or(0.0);
    let tidy = |v: f64| {
        let r = js_round(v * 100.0) / 100.0;
        if r == 0.0 || r.is_nan() {
            0.0
        } else {
            r
        }
    };
    Readout { w: tidy(f.r0.w * g("scaleX").abs()), h: tidy(f.r0.h * g("scaleY").abs()), turn: tidy(g("rotation")), slant: tidy(g("skew")) }
}

/// The same matrix as it works on art pixels, for a pixel layer of this pixel size.
pub fn to_art(m: &Matrix, size: f64) -> Matrix {
    // x_art = x_doc / size, so the matrix works on art pixels: S^-1 * M * S.
    [m[0], m[1], m[2], m[3], m[4] / size, m[5] / size]
}
