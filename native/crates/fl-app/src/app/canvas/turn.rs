//! Turning and flipping the view, to check a drawing the way a painter turns the page or looks at it in a mirror
//! (`src/canvas/turn.ts`).
//!
//! This is the VIEW only. Nothing here touches the document, the file or an export: it is a screen-side transform that
//! lives for the session (a new or opened file starts straight again). What you see = flip (a left-right mirror of the
//! screen) applied after the turn, so "flipped" always means what a mirror would show, whatever the angle.

use super::view::{js_round, Pt};

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Turn {
    /// Degrees, clockwise, 0 up to (not including) 360. Any angle (a tenth of a degree is the finest); the keys move in `TURN_STEP`s.
    pub angle: f64,
    /// Mirrored left to right on screen.
    pub flip: bool,
}

pub const NO_TURN: Turn = Turn { angle: 0.0, flip: false };

/// One turn step, in degrees.
pub const TURN_STEP: f64 = 15.0;

/// How close to a quarter turn (0, 90, 180, 270) a dragged angle sticks, in degrees: the page settles straight.
pub const TURN_MAGNET: f64 = 2.5;

pub fn is_turned(t: &Turn) -> bool {
    t.angle != 0.0 || t.flip
}

/// An angle brought into 0 up to (not including) 360 and rounded to a whole step.
pub fn snap_angle(deg: f64) -> f64 {
    if !deg.is_finite() {
        return 0.0;
    }
    let a = js_round(deg / TURN_STEP) * TURN_STEP;
    ((a % 360.0) + 360.0) % 360.0
}

/// An angle brought into 0 up to (not including) 360 and kept to a tenth of a degree, so any angle is allowed.
pub fn norm_angle(deg: f64) -> f64 {
    if !deg.is_finite() {
        return 0.0;
    }
    let tenths = ((js_round(deg * 10.0) % 3600.0) + 3600.0) % 3600.0;
    tenths / 10.0
}

/// Turn by some number of steps (negative turns the other way). From a free angle like 37 the first press lands on the next 15
/// in that direction (45, or 30 the other way), so the keys always bring you back onto the grid.
pub fn turned_by(t: &Turn, steps: i32) -> Turn {
    let here = t.angle / TURN_STEP;
    let on_grid = (here - js_round(here)).abs() < 1e-6;
    let mut n = js_round(here);
    let steps = steps as f64;
    if !on_grid && steps != 0.0 {
        n = if steps > 0.0 { here.ceil() + (steps - 1.0) } else { here.floor() + (steps + 1.0) };
    } else {
        n += steps;
    }
    Turn { angle: snap_angle(n * TURN_STEP), flip: t.flip }
}

/// The angle a drag gives. `from` is the angle the view had when the drag began, `swung` how far the pointer has gone round the
/// middle since (clockwise positive), `flip` whether the view is mirrored (which reverses the drag). `steps`: hold-a-key mode,
/// round to 15 degrees. Otherwise any angle, but within `TURN_MAGNET` of a quarter turn it sticks, so getting back to straight
/// needs no precision.
pub fn drag_angle(from: f64, swung: f64, flip: bool, steps: bool) -> f64 {
    let raw = from + if flip { -swung } else { swung };
    if steps {
        return snap_angle(raw);
    }
    let a = norm_angle(raw);
    let q = js_round(a / 90.0) * 90.0;
    if (a - q).abs() <= TURN_MAGNET { norm_angle(q) } else { a }
}

pub fn flipped(t: &Turn) -> Turn {
    Turn { angle: t.angle, flip: !t.flip }
}

fn rad(deg: f64) -> f64 {
    deg * std::f64::consts::PI / 180.0
}

/// The size of the box the canvas layers need so that, once turned, they still cover a window of w x h: the bounding box of the
/// window turned back. 0 and 180 degrees (and a flip) need nothing extra.
pub fn turn_box(w: f64, h: f64, t: &Turn) -> (f64, f64) {
    let c = rad(t.angle).cos().abs();
    let s = rad(t.angle).sin().abs();
    let bw = (w * c + h * s - 1e-6).ceil();
    let bh = (w * s + h * c - 1e-6).ceil();
    // Math.max passes a NaN on, which f64::max does not.
    let max = |a: f64, b: f64| if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) };
    (max(w, bw), max(h, bh))
}

/// Float dust from the trig would show up as 1e-14 in coordinates: round it away.
fn round9(n: f64) -> f64 {
    let r = js_round(n * 1e9) / 1e9;
    if r == 0.0 { 0.0 } else { r }
}

/// A vector as the screen shows it (dx, dy from the window centre, or a movement) to the same vector in the box's own frame,
/// where the canvas layers and the tools work.
pub fn unturn_vector(t: &Turn, dx: f64, dy: f64) -> Pt {
    let fx = if t.flip { -dx } else { dx };
    let a = rad(t.angle);
    let (c, s) = (a.cos(), a.sin());
    // The inverse of a clockwise turn.
    Pt { x: round9(fx * c + dy * s), y: round9(-fx * s + dy * c) }
}

/// The reverse: a vector in the box's frame to how the screen shows it.
pub fn turn_vector(t: &Turn, x: f64, y: f64) -> Pt {
    let a = rad(t.angle);
    let (c, s) = (a.cos(), a.sin());
    let rx = x * c - y * s;
    let ry = x * s + y * c;
    Pt { x: round9(if t.flip { -rx } else { rx }), y: round9(ry) }
}

/// A pointer position inside the window (x, y from its top-left corner, window w x h) to the position inside the turn box,
/// which is the coordinate frame the view's pan and the canvases use.
pub fn window_to_box(t: &Turn, w: f64, h: f64, x: f64, y: f64) -> Pt {
    let b = turn_box(w, h, t);
    let v = unturn_vector(t, x - w / 2.0, y - h / 2.0);
    Pt { x: b.0 / 2.0 + v.x, y: b.1 / 2.0 + v.y }
}

/// How far a drag has swung, in degrees from where it began, taking the short way round (-180 up to 180).
pub fn turn_angle_for(from: f64, now: f64) -> f64 {
    let mut d = (now - from) % 360.0;
    if d > 180.0 {
        d -= 360.0;
    }
    if d < -180.0 {
        d += 360.0;
    }
    d
}

/// How far the box sticks out left and top of the window. Keeps the picture still when the box changes size.
pub fn box_offset(w: f64, h: f64, t: &Turn) -> Pt {
    let b = turn_box(w, h, t);
    Pt { x: (b.0 - w) / 2.0, y: (b.1 - h) / 2.0 }
}

/// The size a w x h rectangle takes up once turned (its bounding box), for fitting a turned page in the window.
pub fn turned_size(w: f64, h: f64, angle: f64) -> (f64, f64) {
    let c = rad(angle).cos().abs();
    let s = rad(angle).sin().abs();
    (w * c + h * s, w * s + h * c)
}

/// An angle as written for people: whole numbers plain, otherwise one decimal ("37", "37.5").
pub fn angle_text(deg: f64) -> String {
    if deg.is_finite() && deg.fract() == 0.0 { format!("{}", deg as i64) } else { format!("{deg:.1}") }
}

/// A short phrase for what the view is doing, for the status bar and the chip: "flipped", "turned 30 degrees".
pub fn describe_turn(t: &Turn) -> String {
    let mut parts: Vec<String> = Vec::new();
    if t.flip {
        parts.push("flipped".into());
    }
    if t.angle != 0.0 {
        parts.push(format!("turned {} degrees", angle_text(t.angle)));
    }
    parts.join(" and ")
}

/// The matrix that does the turn in device pixels, taking a point in the box (centre `box_c`) to the window (centre `win_c`):
/// `p' = win_c + flip(rotate(p - box_c))`, as `[a, b, c, d, e, f]` (x' = a x + c y + e).
pub fn turn_matrix(t: &Turn, box_c: (f64, f64), win_c: (f64, f64)) -> [f64; 6] {
    let a = rad(t.angle);
    let (c, s) = (a.cos(), a.sin());
    // rotate: x' = c x - s y, y' = s x + c y; then flip: x' -> -x'
    let k = if t.flip { -1.0 } else { 1.0 };
    let (ma, mb, mc, md) = (k * c, s, -k * s, c);
    [ma, mb, mc, md, win_c.0 - (ma * box_c.0 + mc * box_c.1), win_c.1 - (mb * box_c.0 + md * box_c.1)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::canvas::testutil::*;
    use serde_json::Value;

    fn turn_of(v: &Value) -> Turn {
        Turn { angle: n(&v["angle"]), flip: v["flip"].as_bool().unwrap() }
    }

    #[test]
    fn matches_the_turn_goldens() {
        let tol = 1e-9;
        let mut count = 0;
        for (i, c) in golden("turn").iter().enumerate() {
            let out = &c["out"];
            let at = format!("turn case {i} {}", c["fn"]);
            match c["fn"].as_str().unwrap() {
                "snapAngle" => assert_close(&at, snap_angle(n(&c["deg"])), n(out), 1e-12),
                "normAngle" => assert_close(&at, norm_angle(n(&c["deg"])), n(out), 1e-12),
                "turnedBy" => {
                    let t = turned_by(&turn_of(&c["t"]), n(&c["steps"]) as i32);
                    assert_close(&at, t.angle, n(&out["angle"]), 1e-9);
                    assert_eq!(t.flip, out["flip"].as_bool().unwrap(), "{at}");
                }
                "turnBox" => {
                    let b = turn_box(n(&c["w"]), n(&c["h"]), &turn_of(&c["t"]));
                    assert_close(&at, b.0, n(&out["w"]), 0.0);
                    assert_close(&at, b.1, n(&out["h"]), 0.0);
                }
                "boxOffset" => {
                    let p = box_offset(n(&c["w"]), n(&c["h"]), &turn_of(&c["t"]));
                    assert_close(&at, p.x, n(&out["x"]), 0.0);
                    assert_close(&at, p.y, n(&out["y"]), 0.0);
                }
                "unturnVector" => {
                    let p = unturn_vector(&turn_of(&c["t"]), n(&c["dx"]), n(&c["dy"]));
                    assert_close(&at, p.x, n(&out["x"]), tol);
                    assert_close(&at, p.y, n(&out["y"]), tol);
                }
                "turnVector" => {
                    let p = turn_vector(&turn_of(&c["t"]), n(&c["x"]), n(&c["y"]));
                    assert_close(&at, p.x, n(&out["x"]), tol);
                    assert_close(&at, p.y, n(&out["y"]), tol);
                }
                "windowToBox" => {
                    let p = window_to_box(&turn_of(&c["t"]), n(&c["w"]), n(&c["h"]), n(&c["x"]), n(&c["y"]));
                    assert_close(&at, p.x, n(&out["x"]), tol);
                    assert_close(&at, p.y, n(&out["y"]), tol);
                }
                "turnedSize" => {
                    let s = turned_size(n(&c["w"]), n(&c["h"]), n(&c["angle"]));
                    assert_close(&at, s.0, n(&out["w"]), 1e-12);
                    assert_close(&at, s.1, n(&out["h"]), 1e-12);
                }
                "angleText" => assert_eq!(angle_text(n(&c["deg"])), out.as_str().unwrap(), "{at}"),
                "turnAngleFor" => assert_close(&at, turn_angle_for(n(&c["from"]), n(&c["now"])), n(out), 1e-12),
                "dragAngle" => assert_close(&at, drag_angle(n(&c["from"]), n(&c["swung"]), c["flip"].as_bool().unwrap(), c["steps"].as_bool().unwrap()), n(out), 1e-9),
                "turnCss" => {} // CSS text: the native window has no CSS, the matrix below does the same job
                "describeTurn" => assert_eq!(describe_turn(&turn_of(&c["t"])), out.as_str().unwrap(), "{at}"),
                other => panic!("an unknown function in the turn goldens: {other}"),
            }
            count += 1;
        }
        assert!(count > 400, "the turn goldens are there ({count})");
    }

    #[test]
    fn the_matrix_agrees_with_the_vectors() {
        // A point a vector away from the box centre lands the turned vector away from the window centre.
        for (angle, flip) in [(0.0, false), (30.0, false), (90.0, true), (137.5, true)] {
            let t = Turn { angle, flip };
            let m = turn_matrix(&t, (500.0, 300.0), (400.0, 250.0));
            let (x, y) = (37.0, -12.5);
            let p = (m[0] * (500.0 + x) + m[2] * (300.0 + y) + m[4], m[1] * (500.0 + x) + m[3] * (300.0 + y) + m[5]);
            let v = turn_vector(&t, x, y);
            assert_close("x", p.0, 400.0 + v.x, 1e-6);
            assert_close("y", p.1, 250.0 + v.y, 1e-6);
        }
    }
}
