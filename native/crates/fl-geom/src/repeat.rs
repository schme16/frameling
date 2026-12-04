//! The placing maths for Repeat (a grid, a ring or a mirror image of a shape) and for the mirror drawing mode, as pure
//! functions on matrices. Both mirrors call [`axis_reflections`] and [`reflect_across`], so a mirror line that is up
//! and down or sideways gives the very same copy whichever of them made it. Nothing here touches a document.
//! A port of `src/geometry/repeat.ts`.

use crate::bezier::{V, v};
use crate::js::{hypot, max, min, round};
use crate::matrix::{IDENTITY, Matrix, about, flips, rotate_about, scale_about, translate};
use fl_format::types::{GridRepeat, Id, MirrorRepeat, Repeat, RingRepeat, Rest, Shape};
use serde_json::Value;

/// The most shapes one repeat makes, the original included.
pub const MAX_REPEAT: f64 = 400.0;
/// A ring that goes all the way round.
pub const RING_FULL: f64 = 360.0;
const RAD: f64 = std::f64::consts::PI / 180.0;

/// `Math.min(hi, Math.max(lo, v))`, the order the TypeScript uses here.
fn clamp_hl(x: f64, lo: f64, hi: f64) -> f64 {
    min(hi, max(lo, x))
}

/// `Math.round(x) || 1`.
fn round_or_1(x: f64) -> f64 {
    let r = round(x);
    if r == 0.0 || r.is_nan() { 1.0 } else { r }
}

// ---------------------------------------------------------------- mirrors, shared

/// A copy turned left to right across the up-and-down line at x = `ax`.
pub fn reflect_x(ax: f64) -> Matrix {
    scale_about(-1.0, 1.0, ax, 0.0)
}
/// A copy turned top to bottom across the sideways line at y = `ay`.
pub fn reflect_y(ay: f64) -> Matrix {
    scale_about(1.0, -1.0, 0.0, ay)
}
/// A copy turned through a point (a half turn, so it lands as a mirror in both directions at once).
pub fn reflect_through(x: f64, y: f64) -> Matrix {
    scale_about(-1.0, -1.0, x, y)
}

/// A copy flipped across the line through (`x`, `y`) at `angle` degrees (0 is sideways, 90 up and down).
pub fn reflect_across(x: f64, y: f64, angle: f64) -> Matrix {
    let a = ((angle % 180.0) + 180.0) % 180.0;
    if a == 90.0 {
        return reflect_x(x);
    }
    if a == 0.0 {
        return reflect_y(y);
    }
    let t = 2.0 * a * RAD;
    about(&[t.cos(), t.sin(), t.sin(), -t.cos(), 0.0, 0.0], x, y)
}

/// The copies the drawing mirror makes, as matrices: left and right (`h`), top and bottom (`v`), and both together,
/// which comes third. None when neither is on.
pub fn axis_reflections(h: bool, vv: bool, ax: f64, ay: f64) -> Vec<Matrix> {
    let mut out = Vec::new();
    if h {
        out.push(reflect_x(ax));
    }
    if vv {
        out.push(reflect_y(ay));
    }
    if h && vv {
        out.push(reflect_through(ax, ay));
    }
    out
}

/// A copy as its own plain shape: a new id, and none of what ties it to the original (group, where it came from, a
/// repeat of its own).
pub fn copy_as(moved: &Shape, id: Id) -> Shape {
    let mut copy = moved.clone();
    match &mut copy {
        Shape::Stroke(s) => {
            s.id = id;
            s.origin = None;
            s.group = None;
            s.repeat = None;
        }
        Shape::Fill(s) => {
            s.id = id;
            s.origin = None;
            s.group = None;
            s.repeat = None;
        }
        Shape::Path(s) => {
            s.id = id;
            s.origin = None;
            s.group = None;
            s.repeat = None;
        }
        Shape::Instance(s) => {
            s.id = id;
            s.origin = None;
            s.group = None;
            s.repeat = None;
        }
        Shape::Text(s) => {
            s.id = id;
            s.origin = None;
            s.group = None;
            s.repeat = None;
        }
        Shape::Particles(s) => {
            s.id = id;
            s.origin = None;
            s.group = None;
        }
    }
    copy
}

// ---------------------------------------------------------------- placing

/// How many a grid makes, held to the limit by taking rows away. Returns `(cols, rows)`.
pub fn grid_size(cols: f64, rows: f64) -> (f64, f64) {
    let c = clamp_hl(round_or_1(cols), 1.0, MAX_REPEAT);
    let r = clamp_hl(round_or_1(rows), 1.0, max(1.0, (MAX_REPEAT / c).floor()));
    (c, r)
}

/// Where the degrees go between one copy of a ring and the next. A full ring spaces them evenly all the way round; a
/// fan puts the last one at the far end.
pub fn ring_step(count: f64, sweep: f64) -> f64 {
    if count <= 1.0 {
        return 0.0;
    }
    if sweep.abs() >= RING_FULL { sweep / count } else { sweep / (count - 1.0) }
}

/// How many a ring makes.
pub fn ring_count(count: f64) -> f64 {
    clamp_hl(round_or_1(count), 1.0, MAX_REPEAT)
}

/// How many shapes the repeat makes, the original included.
pub fn repeat_count(r: &Repeat) -> f64 {
    match r {
        Repeat::Grid(g) => {
            let (c, rows) = grid_size(g.cols, g.rows);
            c * rows
        }
        Repeat::Ring(g) => ring_count(g.count),
        Repeat::Mirror(_) => 2.0,
    }
}

/// A mirror's line as two points, `len` apart, for drawing it and for dragging its ends.
pub fn mirror_line(r: &MirrorRepeat, len: f64) -> (V, V) {
    let t = r.angle.unwrap_or(90.0) * RAD;
    (v(r.x - t.cos() * len, r.y - t.sin() * len), v(r.x + t.cos() * len, r.y + t.sin() * len))
}

/// The angle (degrees, 0 up to 180) of the line from `a` to `b`.
pub fn line_angle(a: V, b: V) -> f64 {
    let deg = ((b.y - a.y).atan2(b.x - a.x) / RAD + 360.0) % 180.0;
    // Snapped-to lines come out a hair off a straight angle; give them back clean.
    let near = round(deg / 90.0) * 90.0;
    if (deg - near).abs() < 1e-9 { near % 180.0 } else { deg }
}

/// Where each copy goes, as a matrix from the original: the first is always the original itself (no change). `pivot` is
/// the middle of what is being repeated; a ring whose copies stay upright moves that point round the ring and nothing else.
pub fn repeat_matrices(r: &Repeat, pivot: V) -> Vec<Matrix> {
    match r {
        Repeat::Grid(g) => {
            let (cols, rows) = grid_size(g.cols, g.rows);
            let mut out = Vec::new();
            for j in 0..rows as usize {
                for i in 0..cols as usize {
                    out.push(if i != 0 || j != 0 { translate(i as f64 * g.dx, j as f64 * g.dy) } else { IDENTITY });
                }
            }
            out
        }
        Repeat::Ring(g) => {
            let n = ring_count(g.count);
            let step = ring_step(n, g.sweep.unwrap_or(RING_FULL));
            let upright = g.turn == Some(false);
            let mut out = vec![IDENTITY];
            for i in 1..n as usize {
                let m = rotate_about(i as f64 * step * RAD, g.cx, g.cy);
                if !upright {
                    out.push(m);
                    continue;
                }
                let p = v(m[0] * pivot.x + m[2] * pivot.y + m[4], m[1] * pivot.x + m[3] * pivot.y + m[5]);
                out.push(translate(p.x - pivot.x, p.y - pivot.y));
            }
            out
        }
        Repeat::Mirror(g) => vec![IDENTITY, if g.point == Some(true) { reflect_through(g.x, g.y) } else { reflect_across(g.x, g.y, g.angle.unwrap_or(90.0)) }],
    }
}

// ---------------------------------------------------------------- reading

/// A repeat read from a file or a plugin, with every number sane, or `None` when it makes no sense.
pub fn clean_repeat(raw: &Value) -> Option<Repeat> {
    let Value::Object(r) = raw else { return None };
    let num = |k: &str| r.get(k).and_then(Value::as_f64);
    let pos = |k: &str, d: f64| num(k).map_or(d, |x| clamp_hl(x, -100000.0, 100000.0));
    match r.get("kind").and_then(Value::as_str) {
        Some("grid") => {
            let (cols, rows) = grid_size(num("cols").unwrap_or(1.0), num("rows").unwrap_or(1.0));
            Some(Repeat::Grid(GridRepeat { cols, rows, dx: pos("dx", 0.0), dy: pos("dy", 0.0), rest: Rest::new() }))
        }
        Some("ring") => {
            let mut out = RingRepeat { count: ring_count(num("count").unwrap_or(1.0)), cx: pos("cx", 0.0), cy: pos("cy", 0.0), sweep: None, turn: None, rest: Rest::new() };
            if let Some(s) = num("sweep").filter(|&s| s != RING_FULL) {
                out.sweep = Some(clamp_hl(s, -RING_FULL, RING_FULL));
            }
            if r.get("turn") == Some(&Value::Bool(false)) {
                out.turn = Some(false);
            }
            Some(Repeat::Ring(out))
        }
        Some("mirror") => {
            let mut out = MirrorRepeat { x: pos("x", 0.0), y: pos("y", 0.0), angle: None, point: None, rest: Rest::new() };
            if r.get("point") == Some(&Value::Bool(true)) {
                out.point = Some(true);
            } else if let Some(a) = num("angle") {
                let m = ((a % 180.0) + 180.0) % 180.0;
                if m != 90.0 {
                    out.angle = Some(m);
                }
            }
            Some(Repeat::Mirror(out))
        }
        _ => None,
    }
}

/// Are two repeats the same? (Same kind, same numbers.)
pub fn same_repeat(a: Option<&Repeat>, b: Option<&Repeat>) -> bool {
    a == b
}

// ---------------------------------------------------------------- handles

/// A place a repeat can be grabbed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleId {
    /// A grid's step.
    Step,
    /// A ring's centre.
    Centre,
    /// A mirror line's point.
    Point,
    /// A mirror line's turning end.
    End,
}

/// The places a repeat can be grabbed and moved on the stage. `from` is the middle of what is being repeated and `reach`
/// how far from the point a mirror line's turning end sits. A grid's one handle sits where the next copy's middle goes.
pub fn repeat_handles(r: &Repeat, from: V, reach: f64) -> Vec<(HandleId, V)> {
    match r {
        Repeat::Grid(g) => vec![(HandleId::Step, v(from.x + g.dx, from.y + g.dy))],
        Repeat::Ring(g) => vec![(HandleId::Centre, v(g.cx, g.cy))],
        Repeat::Mirror(g) => {
            let mut out = vec![(HandleId::Point, v(g.x, g.y))];
            if g.point != Some(true) {
                out.push((HandleId::End, mirror_line(g, reach).1));
            }
            out
        }
    }
}

/// The repeat with one handle taken to `to`: the step to where the next copy lands, the centre or line point to there,
/// the line's end round to face it. `steps` snaps a line's angle to 15 degrees.
pub fn drag_repeat(r: &Repeat, id: HandleId, to: V, from: V, steps: bool) -> Repeat {
    match (r, id) {
        (Repeat::Grid(g), HandleId::Step) => Repeat::Grid(GridRepeat { dx: to.x - from.x, dy: to.y - from.y, ..g.clone() }),
        (Repeat::Ring(g), HandleId::Centre) => Repeat::Ring(RingRepeat { cx: to.x, cy: to.y, ..g.clone() }),
        (Repeat::Mirror(g), HandleId::Point) => Repeat::Mirror(MirrorRepeat { x: to.x, y: to.y, ..g.clone() }),
        (Repeat::Mirror(g), HandleId::End) => {
            if hypot(to.x - g.x, to.y - g.y) < 1e-6 {
                return r.clone();
            }
            let mut angle = line_angle(v(g.x, g.y), to);
            if steps {
                angle = (round(angle / 15.0) * 15.0) % 180.0;
            }
            let mut out = g.clone();
            out.angle = if angle == 90.0 { None } else { Some(angle) };
            Repeat::Mirror(out)
        }
        _ => r.clone(),
    }
}

// ---------------------------------------------------------------- carrying a repeat along

/// The repeat after the whole thing it belongs to is moved, scaled or flipped by `m` (a copy pasted somewhere else, the
/// page resized): the centre or the line goes where it goes, and a grid's steps grow and flip with it. A grid's rows and
/// columns stay straight, so a turn is not carried into them.
pub fn transform_repeat(r: &Repeat, m: &Matrix) -> Repeat {
    let at = |x: f64, y: f64| v(m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
    match r {
        Repeat::Grid(g) => Repeat::Grid(GridRepeat { dx: g.dx * m[0], dy: g.dy * m[3], ..g.clone() }),
        Repeat::Ring(g) => {
            let c = at(g.cx, g.cy);
            let mut out = RingRepeat { cx: c.x, cy: c.y, ..g.clone() };
            if let (true, Some(s)) = (flips(m), g.sweep) {
                if s.abs() < RING_FULL {
                    out.sweep = Some(-s);
                }
            }
            Repeat::Ring(out)
        }
        Repeat::Mirror(g) => {
            let p = at(g.x, g.y);
            let mut out = MirrorRepeat { x: p.x, y: p.y, ..g.clone() };
            if g.point != Some(true) {
                let t = g.angle.unwrap_or(90.0) * RAD;
                let dx = m[0] * t.cos() + m[2] * t.sin();
                let dy = m[1] * t.cos() + m[3] * t.sin();
                let a = line_angle(v(0.0, 0.0), v(dx, dy));
                out.angle = if a == 90.0 { None } else { Some(a) };
            }
            Repeat::Mirror(out)
        }
    }
}
