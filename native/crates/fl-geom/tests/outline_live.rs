//! `LiveOutline`, the outline of a line that is still growing, must give exactly what `get_stroke` gives for the same points at
//! every length: the kept work is only a shortcut.

use fl_geom::outline::*;

/// A small repeatable random source.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f64) / ((1u64 << 31) as f64)
    }
}

/// A hand-like line: mostly smooth, with turns, sharp reversals, pauses and (for pen lines) pressure.
fn line(seed: u64, n: usize, pen: bool) -> Vec<[f64; 3]> {
    let mut r = Rng(seed);
    let (mut x, mut y, mut a) = (200.0, 200.0, 0.0f64);
    let mut v = Vec::new();
    for i in 0..n {
        let roll = r.next();
        if roll < 0.03 {
            a += std::f64::consts::PI * (0.6 + 0.8 * r.next());
        } else {
            a += (r.next() - 0.5) * 0.9;
        }
        let step = if roll > 0.96 { 0.0 } else { 0.3 + r.next() * 9.0 };
        x += a.cos() * step;
        y += a.sin() * step;
        let p = if pen { 0.1 + 0.9 * ((i as f64 / 17.0).sin().abs()) } else { 0.5 };
        v.push([x, y, p]);
    }
    v
}

fn options(k: usize) -> StrokeOptions {
    let sizes = [3.0, 8.0, 20.0];
    let end = |t: f64, c: bool| EndOptions { taper: t, cap: c };
    StrokeOptions {
        size: sizes[k % 3],
        thinning: [0.0, 0.5, -0.4][(k / 3) % 3],
        smoothing: [0.5, 0.0, 1.0][(k / 9) % 3],
        streamline: [0.5, 0.0, 0.9][(k / 27) % 3],
        simulate_pressure: k % 2 == 0,
        start: end([0.0, 12.0][k % 2], k % 5 != 0),
        end: end([0.0, 30.0, 0.0][k % 3], k % 4 != 0),
        last: true,
    }
}

fn check_grows(pts: &[[f64; 3]], o: &StrokeOptions, what: &str) {
    let mut live = LiveOutline::new();
    for k in 1..=pts.len() {
        let got = live.outline(&pts[..k], o);
        let want = get_stroke(&pts[..k], o);
        assert!(got == want, "{what}: {k} of {} points differ ({} against {} vertices)", pts.len(), got.len(), want.len());
    }
}

#[test]
fn a_growing_line_gives_what_a_fresh_one_does() {
    for k in 0..40 {
        let pen = k % 3 == 0;
        let pts = line(1000 + k as u64, 260, pen);
        check_grows(&pts, &options(k), &format!("case {k}"));
    }
}

#[test]
fn many_option_mixes_on_one_line() {
    let pts = line(7, 150, true);
    for k in 0..81 {
        check_grows(&pts, &options(k), &format!("options {k}"));
    }
}

#[test]
fn the_last_point_can_move_and_come_back() {
    // The pulled tip: the last point is swapped for another and the line goes on from the real one.
    let pts = line(3, 120, false);
    let o = options(4);
    let mut live = LiveOutline::new();
    for k in 2..=pts.len() {
        let mut with_tip = pts[..k].to_vec();
        with_tip.push([pts[k - 1][0] + 6.0, pts[k - 1][1] - 4.0, 0.5]);
        assert!(live.outline(&with_tip, &o) == get_stroke(&with_tip, &o), "tip at {k}");
        assert!(live.outline(&pts[..k], &o) == get_stroke(&pts[..k], &o), "line at {k}");
    }
}

#[test]
fn a_different_line_or_brush_starts_over() {
    let a = line(11, 90, false);
    let b = line(12, 90, true);
    let (oa, ob) = (options(1), options(7));
    let mut live = LiveOutline::new();
    for k in 1..=90 {
        assert!(live.outline(&a[..k], &oa) == get_stroke(&a[..k], &oa));
    }
    // Another line on the same builder, and then the brush changes under the same points.
    for k in 1..=90 {
        assert!(live.outline(&b[..k], &oa) == get_stroke(&b[..k], &oa));
    }
    for k in 1..=90 {
        assert!(live.outline(&b[..k], &ob) == get_stroke(&b[..k], &ob));
    }
    // The line gets shorter (a stroke taken back).
    assert!(live.outline(&b[..40], &ob) == get_stroke(&b[..40], &ob));
    assert!(live.outline(&b[..90], &ob) == get_stroke(&b[..90], &ob));
}

#[test]
fn a_long_line_keeps_up() {
    // Thousands of points: the same answer, and the work done per point added stays small (checked by the answer's cost in `perf`).
    let pts = line(99, 4000, true);
    let o = options(5);
    let mut live = LiveOutline::new();
    for k in (1..=pts.len()).step_by(37).chain([pts.len()]) {
        assert!(live.outline(&pts[..k], &o) == get_stroke(&pts[..k], &o), "{k} points");
    }
}
