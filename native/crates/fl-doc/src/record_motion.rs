//! Record a move (`src/core/recordMotion.ts`): turns a drag (pointer positions with times) into a handful of keys, or one smooth path with the
//! timing kept. Pure maths on points. A raw drag is a position every few milliseconds, far too many to be useful as keys, so it is read off
//! once per frame, then thinned: a key stays only when leaving it out would make the thing stray further than a tolerance from where the hand
//! really was at that moment, and each stretch between two keys picks the easing that suits the hand best. Held to today's by
//! `goldens/geom/record` (`test/native/record.gen.test.ts`).

use fl_geom::bezier::{fit_curve, rdp, V};
use fl_geom::jsmath::pow;
use serde_json::{json, Value};

use crate::jv::num;

/// One pointer reading: seconds since the press, and where it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub t: f64,
    pub x: f64,
    pub y: f64,
}

/// A key of a recorded move. Positions are relative to where the move started, so (0, 0) is the first key.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveKey {
    /// Frames after the start.
    pub frame: f64,
    pub x: f64,
    pub y: f64,
    /// How it eases into the next key: a preset name or four numbers.
    pub ease: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Keys,
    Path,
}

/// A point of the line a move follows, relative to the start.
#[derive(Clone, Debug, PartialEq)]
pub struct PathPt {
    pub x: f64,
    pub y: f64,
    pub c1: Option<V>,
    pub c2: Option<V>,
}

#[derive(Clone, Debug)]
pub struct MovePlan {
    pub keep: Keep,
    /// Frames from the first key to the last.
    pub frames: f64,
    pub keys: Vec<MoveKey>,
    /// Path mode: the line to follow, and the easing that carries the timing along it.
    pub path: Option<(Vec<PathPt>, Value)>,
}

/// The most seconds one recording can run, so a forgotten mouse button doesn't make a giant document.
pub const MAX_RECORD_SECONDS: f64 = 30.0;

/// Where the Detail slider starts.
pub const DEFAULT_DETAIL: f64 = 0.5;

/// `toleranceFor`: how far (in stage pixels) a dropped key may leave the hand's real position. Detail 0 is loose and 1 keeps every frame.
pub fn tolerance_for(detail: f64, scale: f64) -> f64 {
    let d = detail.clamp(0.0, 1.0);
    if d >= 0.995 {
        return 0.0;
    }
    60.0 * scale * pow(0.03, d)
}

/// `stageScale`: the whole-number scale `tolerance_for` wants, from a stage's size.
pub fn stage_scale(width: f64, height: f64) -> f64 {
    fl_geom::js::max(fl_geom::js::max(width, height), 1.0) / 1000.0
}

fn dist(a: V, b: V) -> f64 {
    fl_geom::js::hypot(a.x - b.x, a.y - b.y)
}

fn cleaned(samples: &[Sample]) -> Vec<Sample> {
    let mut s: Vec<Sample> = samples.iter().filter(|p| p.t.is_finite() && p.x.is_finite() && p.y.is_finite()).copied().collect();
    s.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<Sample> = Vec::new();
    for p in s {
        match out.last_mut() {
            Some(l) if p.t - l.t < 1e-6 => *l = p,
            _ => out.push(p),
        }
    }
    out
}

/// `resample`: reads the drag once per frame: entry k is where the pointer was k frames after the first reading, in between readings by a
/// straight line.
pub fn resample(samples: &[Sample], fps: f64) -> Vec<V> {
    let s = cleaned(samples);
    if s.len() < 2 {
        return Vec::new();
    }
    let t0 = s[0].t;
    let dur = fl_geom::js::min(MAX_RECORD_SECONDS, s[s.len() - 1].t - t0);
    let n = fl_geom::js::max(1.0, fl_geom::js::round(dur * fps)) as usize;
    let mut out: Vec<V> = Vec::new();
    let mut j = 0usize;
    for k in 0..=n {
        let t = t0 + fl_geom::js::min(dur, k as f64 / fps);
        while j < s.len() - 2 && s[j + 1].t < t {
            j += 1;
        }
        let (a, b) = (s[j], s[j + 1]);
        let u = if b.t > a.t { ((t - a.t) / (b.t - a.t)).clamp(0.0, 1.0) } else { 0.0 };
        out.push(V { x: a.x + (b.x - a.x) * u, y: a.y + (b.y - a.y) * u });
    }
    let first = out[0];
    out.into_iter().map(|p| V { x: p.x - first.x, y: p.y - first.y }).collect()
}

const EASES: [&str; 4] = ["linear", "easeIn", "easeOut", "easeInOut"];

fn ease_fn(e: &Value, t: f64) -> f64 {
    match e.as_str() {
        Some("easeIn") => t * t * t,
        Some("easeOut") => 1.0 - pow(1.0 - t, 3.0),
        Some("easeInOut") => {
            if t < 0.5 {
                4.0 * t * t * t
            } else {
                1.0 - pow(-2.0 * t + 2.0, 3.0) / 2.0
            }
        }
        _ => t,
    }
}

/// The cubic bezier easing [x1, y1, x2, y2] at `t`, solved by bisection.
fn bezier_ease(c: [f64; 4], t: f64) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let [x1, y1, x2, y2] = c;
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;
    let (mut lo, mut hi, mut s) = (0.0, 1.0, t);
    for _ in 0..30 {
        let x = ((ax * s + bx) * s + cx) * s;
        if x < t {
            lo = s;
        } else {
            hi = s;
        }
        s = (lo + hi) / 2.0;
    }
    ((ay * s + by) * s + cy) * s
}

struct Span {
    err: f64,
    worst: usize,
    ease: &'static str,
}

fn fit_span(pts: &[V], i: usize, j: usize) -> Span {
    let (a, b) = (pts[i], pts[j]);
    let len = (j - i) as f64;
    let mut linear: Option<Span> = None;
    let mut best: Option<Span> = None;
    for e in EASES {
        let ev = Value::from(e);
        let (mut err, mut worst) = (0.0, i + 1);
        for k in i + 1..j {
            let u = ease_fn(&ev, (k - i) as f64 / len);
            let d = fl_geom::js::hypot(pts[k].x - (a.x + (b.x - a.x) * u), pts[k].y - (a.y + (b.y - a.y) * u));
            if d > err {
                err = d;
                worst = k;
            }
        }
        let here = Span { err, worst, ease: e };
        match (&linear, &best) {
            (None, _) => {
                linear = Some(Span { err, worst, ease: e });
                best = Some(here);
            }
            // A fancier easing has to be clearly better than steady, or plain keys win.
            (Some(l), Some(b)) if err < l.err * 0.6 && err < b.err => best = Some(here),
            _ => {}
        }
    }
    best.unwrap()
}

/// `thinKeys`: thins one reading per frame down to keys. `tol` is how far a dropped frame may stray, in stage pixels; 0 keeps every frame.
pub fn thin_keys(pts: &[V], tol: f64) -> Vec<MoveKey> {
    if pts.len() < 2 {
        return Vec::new();
    }
    let n = pts.len() - 1;
    let key = |frame: usize, ease: Value| MoveKey { frame: frame as f64, x: pts[frame].x, y: pts[frame].y, ease };
    if tol <= 0.0 {
        return (0..pts.len()).map(|f| key(f, "linear".into())).collect();
    }
    let mut keep: std::collections::BTreeMap<usize, &'static str> = Default::default();
    let mut stack = vec![(0usize, n)];
    while let Some((i, j)) = stack.pop() {
        let fit = if j - i > 1 { fit_span(pts, i, j) } else { Span { err: 0.0, worst: i, ease: "linear" } };
        if fit.err <= tol {
            keep.insert(i, fit.ease);
            continue;
        }
        stack.push((i, fit.worst));
        stack.push((fit.worst, j));
    }
    let mut frames: Vec<usize> = keep.keys().copied().collect();
    frames.push(n);
    frames.sort_unstable();
    frames.into_iter().map(|f| key(f, keep.get(&f).copied().unwrap_or("linear").into())).collect()
}

fn norm(v: V) -> V {
    let l = fl_geom::js::hypot(v.x, v.y);
    if l > 1e-12 { V { x: v.x / l, y: v.y / l } } else { V { x: 0.0, y: 0.0 } }
}

/// `fitPath`: the line the hand drew as a few curves (or every point, when `tol` is 0). None when the hand hardly moved.
pub fn fit_path(pts: &[V], tol: f64) -> Option<Vec<PathPt>> {
    let mut p: Vec<V> = Vec::new();
    for &q in pts {
        if p.last().is_none_or(|&l| dist(l, q) > 1e-6) {
            p.push(q);
        }
    }
    let plain = |q: &V| PathPt { x: q.x, y: q.y, c1: None, c2: None };
    if p.len() < 2 {
        return None;
    }
    if p.len() == 2 {
        return Some(vec![plain(&p[0]), plain(&p[1])]);
    }
    if tol <= 0.0 {
        return Some(p.iter().map(plain).collect());
    }
    let flat = rdp(&p, tol * 0.25);
    let k = 3.min(p.len() - 1);
    let t1 = norm(V { x: p[k].x - p[0].x, y: p[k].y - p[0].y });
    let last = p.len() - 1;
    let t2 = norm(V { x: p[last - k].x - p[last].x, y: p[last - k].y - p[last].y });
    if flat.len() == 2 {
        return Some(vec![plain(&flat[0]), plain(&flat[1])]);
    }
    let cubics = fit_curve(&p, tol, t1, t2);
    if cubics.is_empty() {
        return None;
    }
    let mut out = vec![plain(&cubics[0][0])];
    for [a, c1, c2, e] in cubics {
        let straight = c1.x == a.x && c1.y == a.y && c2.x == e.x && c2.y == e.y;
        out.push(PathPt { x: e.x, y: e.y, c1: if straight { None } else { Some(c1) }, c2: if straight { None } else { Some(c2) } });
    }
    Some(out)
}

/// `progressOf`: how far along the hand's line it had got at each frame, 0 to 1 (by distance, so a pause shows as a flat bit).
pub fn progress_of(pts: &[V]) -> Vec<f64> {
    let mut run = vec![0.0];
    for k in 1..pts.len() {
        let prev = run[k - 1];
        run.push(prev + dist(pts[k], pts[k - 1]));
    }
    let total = *run.last().unwrap_or(&0.0);
    if total > 0.0 {
        run.iter().map(|r| r / total).collect()
    } else {
        let n = fl_geom::js::max(1.0, (run.len() - 1) as f64);
        (0..run.len()).map(|k| k as f64 / n).collect()
    }
}

fn ease_error(progress: &[f64], f: &dyn Fn(f64) -> f64) -> f64 {
    let n = progress.len() - 1;
    let mut sum = 0.0;
    for (k, p) in progress.iter().enumerate() {
        let d = f(k as f64 / n as f64) - p;
        sum += d * d;
    }
    sum / (n + 1) as f64
}

/// `fitEase`: the easing that carries the hand's timing along a path: the best of the four plain ones, or when none is close, a custom curve
/// found by a small search.
pub fn fit_ease(progress: &[f64]) -> Value {
    if progress.len() < 3 {
        return "linear".into();
    }
    let mut best = "linear";
    let mut best_err = ease_error(progress, &|t| t);
    for e in EASES {
        let ev = Value::from(e);
        let err = ease_error(progress, &|t| ease_fn(&ev, t));
        // Steady wins ties and near ties: it's the plainest answer.
        if err < best_err * 0.7 {
            best = e;
            best_err = err;
        }
    }
    // Under about 2% of the line off, a plain easing is close enough.
    if best_err < 0.0004 {
        return best.into();
    }
    let mut c: [f64; 4] = match best {
        "easeIn" => [0.55, 0.0, 0.9, 0.5],
        "easeOut" => [0.1, 0.5, 0.45, 1.0],
        _ => [0.42, 0.0, 0.58, 1.0],
    };
    let mut cur = ease_error(progress, &|t| bezier_ease(c, t));
    let mut step = 0.2;
    while step > 0.004 {
        for _round in 0..6 {
            let mut moved = false;
            for i in 0..4 {
                for dir in [-1.0, 1.0] {
                    let mut next = c;
                    next[i] += dir * step;
                    // The two time handles stay inside the span, the two progress handles inside 0 to 1, so it never runs backwards.
                    next[i] = next[i].clamp(0.0, 1.0);
                    let err = ease_error(progress, &|t| bezier_ease(next, t));
                    if err < cur - 1e-9 {
                        c = next;
                        cur = err;
                        moved = true;
                    }
                }
            }
            if !moved {
                break;
            }
        }
        step *= 0.6;
    }
    // A custom curve only when it clearly beats the plain one.
    if cur > best_err * 0.5 {
        return best.into();
    }
    Value::Array(c.iter().map(|v| num(fl_geom::js::round(v * 100.0) / 100.0)).collect())
}

/// `planMove`: everything a recording turns into. `detail` is the slider (0 loose, 1 every frame); `scale` is `stage_scale`. None when the
/// hand didn't move, or the press was too short to hold even one frame.
pub fn plan_move(samples: &[Sample], fps: f64, detail: f64, keep: Keep, scale: f64) -> Option<MovePlan> {
    let pts = resample(samples, fps);
    if pts.len() < 2 {
        return None;
    }
    if !pts.iter().any(|p| fl_geom::js::hypot(p.x, p.y) > 0.5) {
        return None;
    }
    let tol = tolerance_for(detail, scale);
    let frames = pts.len() - 1;
    if keep == Keep::Path {
        let mut line = fit_path(&pts, tol)?;
        let end = pts[frames];
        // The path ends where the hand did, exactly, so the keys and the line agree.
        if let Some(l) = line.last_mut() {
            l.x = end.x;
            l.y = end.y;
        }
        let ease = fit_ease(&progress_of(&pts));
        return Some(MovePlan {
            keep,
            frames: frames as f64,
            keys: vec![MoveKey { frame: 0.0, x: 0.0, y: 0.0, ease: ease.clone() }, MoveKey { frame: frames as f64, x: end.x, y: end.y, ease: "linear".into() }],
            path: Some((line, ease)),
        });
    }
    Some(MovePlan { keep, frames: frames as f64, keys: thin_keys(&pts, tol), path: None })
}

impl MovePlan {
    /// As JSON, the shape today's `planMove` gives (for the goldens).
    pub fn to_json(&self) -> Value {
        let mut out = json!({
            "keep": if self.keep == Keep::Path { "path" } else { "keys" },
            "frames": num(self.frames),
            "keys": self.keys.iter().map(|k| json!({"frame": num(k.frame), "x": num(k.x), "y": num(k.y), "ease": k.ease})).collect::<Vec<_>>(),
        });
        if let Some((pts, ease)) = &self.path {
            out["path"] = json!({"points": pts.iter().map(PathPt::to_json).collect::<Vec<_>>(), "ease": ease});
        }
        out
    }
}

impl PathPt {
    pub fn to_json(&self) -> Value {
        let mut o = json!({"x": num(self.x), "y": num(self.y)});
        if let Some(c) = self.c1 {
            o["c1"] = json!({"x": num(c.x), "y": num(c.y)});
        }
        if let Some(c) = self.c2 {
            o["c2"] = json!({"x": num(c.x), "y": num(c.y)});
        }
        o
    }
}
