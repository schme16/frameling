//! A stamp line laid out a point at a time (`LiveStamps`) is, stamp for stamp, the line laid out whole.

use fl_format::types::{FillShape, StrokeShape};
use fl_geom::bezier::sp_points;
use fl_geom::stamp_live::LiveStamps;
use fl_geom::tip::resolve_tip;
use fl_geom::tip_shapes::{stamp_list, Rings};
use serde_json::{json, Value};

fn shape(brush_extra: Value, opacity: f64, real: bool, pts: &[[f64; 3]]) -> StrokeShape {
    let mut brush = json!({"size": 8, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true, "tip": {"kind": "stamp", "shape": "leaf", "seed": 7}});
    for (k, v) in brush_extra.as_object().unwrap() {
        if k == "tip" {
            for (tk, tv) in v.as_object().unwrap() {
                brush["tip"][tk] = tv.clone();
            }
        } else {
            brush[k] = v.clone();
        }
    }
    let mut v = json!({"id": "live", "type": "stroke", "points": pts.iter().map(|p| json!({"x": p[0], "y": p[1], "p": p[2]})).collect::<Vec<_>>(), "brush": brush, "color": "#336699", "opacity": opacity});
    if real {
        v["realPressure"] = json!(true);
    }
    serde_json::from_value(v).unwrap()
}

/// A hand-like path: the same wander the measuring script draws.
fn wander(n: usize, pressure: bool) -> Vec<[f64; 3]> {
    (0..n)
        .map(|i| {
            let i = i as f64;
            let p = if pressure { 0.3 + 0.5 * (i / 17.0).sin().abs() } else { 0.5 };
            [(300.0 + 250.0 * (i / 37.0).sin() + 60.0 * (i / 5.0).sin()).floor(), (330.0 + 120.0 * (i / 23.0).cos() + 40.0 * (i / 3.0).cos()).floor(), p]
        })
        .collect()
}

/// The rings of a stamp the way the whole line lays them out.
fn rings_of(f: &FillShape) -> Rings {
    f.paths.iter().map(|sp| sp_points(sp).iter().map(|p| [p.x, p.y]).collect()).collect()
}

fn same(a: &[Rings], b: &[FillShape], what: &str) {
    assert_eq!(a.len(), b.len(), "{what}: how many stamps");
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        assert_eq!(x, &rings_of(y), "{what}: stamp {i}");
    }
}

/// Feeds the points a few at a time (as frames come) and checks every step against the whole line laid out at once.
fn grows_like_whole(brush: Value, opacity: f64, real: bool, pts: &[[f64; 3]], step: usize, what: &str) -> usize {
    let mut live = LiveStamps::new();
    let mut settled_at_end = 0;
    let mut n = 2;
    while n <= pts.len() {
        let now = &pts[..n];
        let s = shape(brush.clone(), opacity, real, now);
        let t = resolve_tip(s.brush.tip.as_ref().unwrap());
        let whole = stamp_list(&s, &t);
        let meta = shape(brush.clone(), opacity, real, &[]);
        if let Some(got) = live.update(&meta, now) {
            let all: Vec<Rings> = got.settled.iter().cloned().chain(got.tail.iter().cloned()).collect();
            same(&all, &whole, &format!("{what}, {n} points"));
            settled_at_end = got.settled.len();
        }
        n += step;
    }
    settled_at_end
}

#[test]
fn growing_by_a_point_is_the_whole_line() {
    let pts = wander(400, false);
    let settled = grows_like_whole(json!({}), 1.0, false, &pts, 1, "plain stamps");
    assert!(settled > 20, "most of the line settles ({settled})");
}

#[test]
fn growing_in_bigger_steps_is_the_whole_line() {
    let pts = wander(900, false);
    for step in [3, 17, 60] {
        grows_like_whole(json!({}), 1.0, false, &pts, step, &format!("steps of {step}"));
    }
}

#[test]
fn every_smoothing_every_shape_and_pressure() {
    let flat = wander(260, false);
    let pen = wander(260, true);
    for streamline in [0.0, 0.34, 0.5, 0.7, 1.0] {
        grows_like_whole(json!({"streamline": streamline}), 1.0, false, &flat, 7, &format!("streamline {streamline}"));
    }
    for shape in ["dot", "star", "diamond", "dash", "heart", "paw"] {
        grows_like_whole(json!({"tip": {"shape": shape}}), 1.0, false, &flat, 11, shape);
    }
    grows_like_whole(json!({}), 1.0, true, &pen, 5, "a pen's pressure");
    // Pressure that only starts varying part way: the stamps already laid change size.
    let mut late = wander(260, false);
    for p in late.iter_mut().skip(150) {
        p[2] = 0.8;
    }
    grows_like_whole(json!({}), 1.0, false, &late, 5, "pressure that varies late");
}

#[test]
fn tips_jitter_spacing_and_tapers() {
    let pts = wander(500, true);
    grows_like_whole(json!({"tip": {"jitter": 0.6, "scatter": 0.5, "turn": 0.3, "gapVary": 0.8, "angle": "random"}}), 1.0, true, &pts, 9, "jitter");
    grows_like_whole(json!({"tip": {"spacing": 2.5}}), 1.0, true, &pts, 9, "wide spacing");
    grows_like_whole(json!({"tip": {"spacing": 0.3}}), 1.0, true, &pts[..200], 9, "close spacing");
    grows_like_whole(json!({"taperStart": 60, "taperEnd": 90}), 1.0, true, &pts, 9, "tapers");
    grows_like_whole(json!({"taperEnd": 400}), 1.0, true, &pts, 13, "a long end taper");
    grows_like_whole(json!({}), 0.5, true, &pts, 9, "see-through");
}

#[test]
fn a_pulled_tip_that_moves_is_the_whole_line() {
    // The last point is replaced every frame (a line pulled onto the end of another), and now and then the line grows.
    let base = wander(300, false);
    let mut live = LiveStamps::new();
    for n in 3..base.len() {
        for wobble in [0.0, 1.5, -2.0] {
            let mut now = base[..n].to_vec();
            now.push([base[n - 1][0] + 6.0 + wobble, base[n - 1][1] - wobble, 0.5]);
            let s = shape(json!({}), 1.0, false, &now);
            let t = resolve_tip(s.brush.tip.as_ref().unwrap());
            let whole = stamp_list(&s, &t);
            let meta = shape(json!({}), 1.0, false, &[]);
            let got = live.update(&meta, &now).expect("laid out");
            let all: Vec<Rings> = got.settled.iter().cloned().chain(got.tail.iter().cloned()).collect();
            same(&all, &whole, &format!("{n} points, tip at {wobble}"));
        }
    }
}

#[test]
fn another_line_or_another_brush_starts_again() {
    let a = wander(200, false);
    let mut live = LiveStamps::new();
    let meta = shape(json!({}), 1.0, false, &[]);
    let e0 = live.update(&meta, &a).unwrap().epoch;
    // The same line with one more point keeps its stamps.
    let e1 = live.update(&meta, &wander(201, false)).unwrap().epoch;
    assert_eq!(e0, e1);
    // A different line.
    let b: Vec<[f64; 3]> = a.iter().map(|p| [p[0] + 40.0, p[1], p[2]]).collect();
    let got = live.update(&meta, &b).unwrap();
    assert_ne!(got.epoch, e0);
    let s = shape(json!({}), 1.0, false, &b);
    let t = resolve_tip(s.brush.tip.as_ref().unwrap());
    let all: Vec<Rings> = got.settled.iter().cloned().chain(got.tail.iter().cloned()).collect();
    same(&all, &stamp_list(&s, &t), "a different line");
    // A different brush.
    let big = shape(json!({"size": 20}), 1.0, false, &[]);
    let e2 = live.update(&big, &b).unwrap().epoch;
    assert_ne!(e2, e0);
    // A different opacity (a line whose opacity follows the pressure has one that changes with every point) keeps the stamps.
    let dim = shape(json!({"size": 20}), 0.4, false, &[]);
    assert_eq!(live.update(&dim, &b).unwrap().epoch, e2);
}

#[test]
fn a_line_spread_over_the_cap_is_still_the_whole_line() {
    // So long that its stamps are spread (3,000 of them): every stamp moves as it grows, so none is kept, and each time is the whole line.
    let long: Vec<[f64; 3]> = (0..3000).map(|i| [i as f64 * 8.0, (i as f64 / 9.0).sin() * 40.0, 0.5]).collect();
    let brush = json!({"size": 4});
    let mut live = LiveStamps::new();
    let meta = shape(brush.clone(), 1.0, false, &[]);
    let mut spread = 0;
    for n in [200, 1000, 1400, 1600, 2000, 2500, 3000] {
        let s = shape(brush.clone(), 1.0, false, &long[..n]);
        let t = resolve_tip(s.brush.tip.as_ref().unwrap());
        let whole = stamp_list(&s, &t);
        let got = live.update(&meta, &long[..n]).expect("laid out");
        if whole.len() > 2900 {
            spread += 1;
            assert!(got.settled.is_empty(), "nothing is kept once the stamps are spread");
        }
        let all: Vec<Rings> = got.settled.iter().cloned().chain(got.tail.iter().cloned()).collect();
        same(&all, &whole, &format!("{n} points"));
    }
    assert!(spread >= 3, "the test reaches the cap ({spread})");
    // Grown past the cap and back (a pulled tip taking the end away): still the whole line.
    let s = shape(brush.clone(), 1.0, false, &long[..1200]);
    let t = resolve_tip(s.brush.tip.as_ref().unwrap());
    let got = live.update(&meta, &long[..1200]).expect("laid out");
    let all: Vec<Rings> = got.settled.iter().cloned().chain(got.tail.iter().cloned()).collect();
    same(&all, &stamp_list(&s, &t), "back under the cap");
}

#[test]
fn a_lone_click_and_a_still_line_are_left_to_the_whole_way() {
    let mut live = LiveStamps::new();
    let meta = shape(json!({}), 1.0, false, &[]);
    assert!(live.update(&meta, &[[10.0, 10.0, 0.5], [10.0, 10.0, 0.5]]).is_none());
    assert!(live.update(&meta, &[[10.0, 10.0, 0.5]]).is_none());
}
