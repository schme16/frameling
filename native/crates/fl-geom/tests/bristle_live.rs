//! A bristle line laid out a point at a time (`LiveBristles`) has, segment for segment, the hairs the whole line has.

use fl_format::types::{Shape, StrokeShape};
use fl_geom::bezier::sp_points;
use fl_geom::bristle_live::LiveBristles;
use fl_geom::tip::resolve_tip;
use fl_geom::tip_ribbon::bristle_shapes;
use serde_json::{json, Value};

type Seg = (usize, [u64; 4]);

fn shape(tip_extra: Value, brush_extra: Value, real: bool, pts: &[[f64; 3]]) -> StrokeShape {
    let mut brush = json!({"size": 8, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true, "tip": {"kind": "bristle", "seed": 7}});
    for (k, v) in tip_extra.as_object().unwrap() {
        brush["tip"][k] = v.clone();
    }
    for (k, v) in brush_extra.as_object().unwrap() {
        brush[k] = v.clone();
    }
    let mut v = json!({"id": "live", "type": "stroke", "points": pts.iter().map(|p| json!({"x": p[0], "y": p[1], "p": p[2]})).collect::<Vec<_>>(), "brush": brush, "color": "#336699", "opacity": 1});
    if real {
        v["realPressure"] = json!(true);
    }
    serde_json::from_value(v).unwrap()
}

/// A slow wander, about 2.7 px between points, so under 400 points stay under the finished line's cap of 1,200 spine sites (1,200 px at size 8).
fn wander(n: usize, pressure: bool) -> Vec<[f64; 3]> {
    (0..n)
        .map(|i| {
            let i = i as f64;
            let p = if pressure { 0.3 + 0.5 * (i / 17.0).sin().abs() } else { 0.5 };
            [(40.0 + i * 1.2 + 30.0 * (i / 23.0).sin() + 6.0 * (i / 5.0).sin()).floor(), (200.0 + 80.0 * (i / 41.0).cos() + 9.0 * (i / 3.0).cos()).floor(), p]
        })
        .collect()
}

fn bits(a: &[f64; 2], b: &[f64; 2]) -> [u64; 4] {
    [a[0].to_bits(), a[1].to_bits(), b[0].to_bits(), b[1].to_bits()]
}

/// Every segment of every hair of the whole line, with its bucket (shade * 2 + fine), sorted.
fn whole(s: &StrokeShape) -> Vec<Seg> {
    let t = resolve_tip(s.brush.tip.as_ref().unwrap());
    let mut out = Vec::new();
    for sh in bristle_shapes(s, &t).unwrap_or_default() {
        let Shape::Path(p) = sh else { panic!("a path") };
        let tail = p.id.rsplit('~').next().unwrap().to_string();
        let fine = tail.starts_with("b1");
        let shade: usize = tail[2..].parse().unwrap_or(0);
        for sp in &p.paths {
            let pts = sp_points(sp);
            for w in pts.windows(2) {
                out.push((shade * 2 + fine as usize, bits(&[w[0].x, w[0].y], &[w[1].x, w[1].y])));
            }
        }
    }
    out.sort();
    out
}

fn grows_like_whole(tip: Value, brush: Value, real: bool, pts: &[[f64; 3]], step: usize, what: &str) -> usize {
    let mut live = LiveBristles::new();
    let meta = shape(tip.clone(), brush.clone(), real, &[]);
    let (mut settled, mut epoch) = (Vec::new(), 0);
    let mut settled_at_end = 0;
    let mut n = 2;
    while n <= pts.len() {
        let now = &pts[..n];
        let want = whole(&shape(tip.clone(), brush.clone(), real, now));
        match live.update(&meta, now) {
            Some(got) => {
                if got.epoch != epoch {
                    (settled, epoch) = (Vec::new(), got.epoch);
                }
                settled.extend(got.fresh.iter().cloned());
                let mut have: Vec<Seg> = Vec::new();
                for p in settled.iter().chain(got.tail.iter()) {
                    for w in p.pts.windows(2) {
                        have.push((p.bucket, bits(&w[0], &w[1])));
                    }
                }
                have.sort();
                assert_eq!(have.len(), want.len(), "{what}, {n} points: how many segments");
                assert!(have == want, "{what}, {n} points: the segments");
                settled_at_end = settled.len();
            }
            None => assert!(want.is_empty(), "{what}, {n} points: nothing laid, yet the whole line has {} segments", want.len()),
        }
        n += step;
    }
    settled_at_end
}

#[test]
fn growing_by_a_point_is_the_whole_line() {
    let settled = grows_like_whole(json!({}), json!({}), false, &wander(260, false), 1, "plain bristles");
    assert!(settled > 5, "most of the line settles ({settled} pieces)");
}

#[test]
fn growing_in_bigger_steps_is_the_whole_line() {
    grows_like_whole(json!({}), json!({"size": 20}), false, &wander(700, false), 7, "plain bristles, steps of seven");
}

#[test]
fn streaks_of_colour_and_dry_gaps() {
    let tip = json!({"tone": 0.9, "amount": 0.7, "stiffness": 0.2, "count": 20, "body": 0.4});
    grows_like_whole(tip.clone(), json!({}), false, &wander(400, false), 3, "tone and dry gaps");
    grows_like_whole(tip, json!({"size": 30}), false, &wander(600, false), 5, "tone and dry gaps, big brush");
}

#[test]
fn pen_pressure_and_tapers() {
    let tip = json!({"tone": 0.5, "amount": 0.4});
    grows_like_whole(tip.clone(), json!({}), true, &wander(400, true), 2, "real pressure");
    grows_like_whole(tip.clone(), json!({"taperStart": 20, "taperEnd": 30}), false, &wander(400, false), 3, "tapers");
    grows_like_whole(tip, json!({"taperEnd": 18, "streamline": 1.0, "size": 14}), true, &wander(400, true), 3, "end taper, more smoothing, pressure");
}

#[test]
fn smoothing_and_size_variants() {
    for (k, brush) in [json!({"streamline": 0.0}), json!({"streamline": 0.3}), json!({"streamline": 1.0, "size": 40}), json!({"size": 3})].into_iter().enumerate() {
        grows_like_whole(json!({"tone": 0.6, "amount": 0.5}), brush, false, &wander(300, false), 4, &format!("variant {k}"));
    }
}

#[test]
fn pressure_arriving_late_starts_it_again() {
    // A line that is flat at first and then is not changes how wide every hair is: still the whole line.
    let mut pts = wander(300, false);
    for p in pts.iter_mut().skip(200) {
        p[2] = 0.8;
    }
    grows_like_whole(json!({}), json!({}), false, &pts, 3, "pressure arriving late");
}

#[test]
fn a_change_behind_the_end_starts_it_again() {
    let tip = json!({"tone": 0.5, "amount": 0.4});
    let meta = shape(tip.clone(), json!({}), false, &[]);
    let pts = wander(300, false);
    let mut live = LiveBristles::new();
    let e0 = live.update(&meta, &pts[..250]).unwrap().epoch;
    // The same points with one early one moved.
    let mut other = pts.clone();
    other[40][0] += 9.0;
    let got = live.update(&meta, &other[..260]).unwrap();
    assert_ne!(got.epoch, e0, "what was settled was thrown away");
    let mut have: Vec<Seg> = got.fresh.iter().chain(got.tail.iter()).flat_map(|p| p.pts.windows(2).map(|w| (p.bucket, bits(&w[0], &w[1]))).collect::<Vec<_>>()).collect();
    have.sort();
    assert!(have == whole(&shape(tip, json!({}), false, &other[..260])));
}

/// Past the finished line's cap of spine sites, the live line's spine stays one step apart, so it follows the smoothed line a little more closely
/// than the finished line does. How much, on lines of three hairs far enough apart to tell them apart (the numbers go to the output).
fn past_the_cap(what: &str, size: f64, pts: &[[f64; 3]], limit: f64) {
    let tip = json!({"amount": 0.0, "stiffness": 1.0, "count": 3});
    let brush = json!({"size": size});
    let meta = shape(tip.clone(), brush.clone(), false, &[]);
    let mut live = LiveBristles::new();
    let got = live.update(&meta, pts).unwrap();
    assert!(got.past_cap, "long enough to be past the cap");
    let hairs: Vec<(usize, Vec<[f64; 2]>)> = got.fresh.iter().chain(got.tail.iter()).map(|p| (p.bucket, p.pts.clone())).collect();
    let t = resolve_tip(meta.brush.tip.as_ref().unwrap());
    let done = bristle_shapes(&shape(tip, brush, false, pts), &t).unwrap();
    let mut segs: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for sh in done {
        let Shape::Path(p) = sh else { continue };
        for sp in &p.paths {
            let q = sp_points(sp);
            for w in q.windows(2) {
                segs.push(([w[0].x, w[0].y], [w[1].x, w[1].y]));
            }
        }
    }
    let dist = |p: [f64; 2]| {
        segs.iter()
            .map(|(a, b)| {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let l2 = dx * dx + dy * dy;
                let t = if l2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
                ((a[0] + t * dx - p[0]).powi(2) + (a[1] + t * dy - p[1]).powi(2)).sqrt()
            })
            .fold(f64::MAX, f64::min)
    };
    let total: f64 = pts.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()).sum();
    let (mut worst, mut sum, mut n) = (0.0f64, 0.0, 0usize);
    for (_, h) in hairs.iter().step_by(3) {
        for p in h.iter().step_by(11) {
            let d = dist(*p);
            worst = worst.max(d);
            sum += d;
            n += 1;
        }
    }
    eprintln!("past the cap, {what}: line about {total:.0} px long (the finished spine has a site every {:.1} px, the live one every {:.1}), {n} live hair points looked at, mean distance to the finished hairs {:.3} px, worst {worst:.3} px", total / 1199.0, (size * 0.12).max(1.0), sum / n as f64);
    assert!(worst < limit, "worst {worst}");
}

#[test]
fn past_the_cap_the_difference_is_small() {
    let pts: Vec<[f64; 3]> = (0..3600)
        .map(|i| {
            let i = i as f64;
            [(60.0 + i * 1.3 + 40.0 * (i / 53.0).sin()).floor(), (300.0 + 90.0 * (i / 71.0).cos() + 8.0 * (i / 9.0).sin()).floor(), 0.5]
        })
        .collect();
    past_the_cap("a long wander at size 24", 24.0, &pts, 3.0);
}

/// The scribble the measuring script draws (5,000 points): about ten times past the cap at the smallest size.
#[test]
fn past_the_cap_on_the_measuring_scribble() {
    let pts: Vec<[f64; 3]> = (0..5000)
        .map(|i| {
            let i = i as f64;
            [(300.0 + 250.0 * (i / 37.0).sin() + 60.0 * (i / 5.0).sin()).floor(), (330.0 + 120.0 * (i / 23.0).cos() + 40.0 * (i / 3.0).cos()).floor(), 0.5]
        })
        .collect();
    past_the_cap("the 5,000 point scribble at size 40", 40.0, &pts, 60.0);
}
