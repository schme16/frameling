//! Lottie JSON (`src/export/lottie.ts`), the first half: the numbers, the easing, the tracks that thin a value per frame down to a
//! few eased keys, and the shape groups. Plain JSON values, written the way `JSON.stringify` writes them, so the text can be held
//! to today's exactly. The second half (`lottie_build.rs`) is the layers, symbols, the stage and the file.

use fl_doc::jv::{f_or, list, num, s};
use fl_doc::symbols::decompose;
use fl_geom::curve_fit::{fit_closed, sample_midpoint_spline};
use fl_geom::js::{hypot, num_to_string};
use fl_geom::line_style::{dash_offset_px, dash_px};
use fl_geom::outline::stroke_outline;
use fl_format::types::PathShape;
use serde_json::{json, Map, Value};

pub type Json = Value;

/// `Math.round`.
pub fn jr(x: f64) -> f64 {
    fl_geom::js::round(x)
}

/// Three decimals, never -0.
pub fn r3(v: f64) -> f64 {
    let x = jr(v * 1000.0) / 1000.0;
    if x == 0.0 { 0.0 } else { x }
}

/// Path numbers: two decimals is a hundredth of a stage pixel.
pub fn rp(v: f64) -> f64 {
    let x = jr(v * 100.0) / 100.0;
    if x == 0.0 { 0.0 } else { x }
}

pub fn r6(v: f64) -> f64 {
    jr(v * 1e6) / 1e6
}

pub const FIT_TOLERANCE: f64 = 0.05;
pub const POS_TOL: f64 = 0.25;
pub const PATH_TOL: f64 = 0.25;
pub const COLOUR_TOL: f64 = 0.004;
pub const OPACITY_TOL: f64 = 0.5;
pub const WIDTH_TOL: f64 = 0.05;
pub const SCALE_TOL: f64 = 0.25;
pub const ANGLE_TOL: f64 = 0.5;
pub const COPY_POS_TOL: f64 = 0.05;
pub const RIGID_TOL: f64 = 0.05;
pub const SPLIT_TOL: f64 = 0.4;
pub const COPY_SCALE_TOL: f64 = 0.02;
pub const COPY_ANGLE_TOL: f64 = 0.02;
pub const CAMERA_PX: f64 = 0.1;
pub const SOFT_RADIUS: f64 = 5.0;

// ---------------------------------------------------------------- writing JSON the way JavaScript does

/// `JSON.stringify` of a value: numbers the JavaScript way (whole numbers plain, `NaN` as null), keys in their order.
pub fn js(v: &Json) -> String {
    let mut out = String::new();
    write_js(v, &mut out);
    out
}

fn write_js(v: &Json, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => match n.as_f64() {
            Some(x) if x.is_finite() => out.push_str(&if x == 0.0 { "0".to_string() } else { num_to_string(x) }),
            _ => out.push_str("null"),
        },
        Value::String(t) => out.push_str(&serde_json::to_string(t).unwrap_or_default()),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_js(x, out);
            }
            out.push(']');
        }
        Value::Object(m) => {
            out.push('{');
            for (i, (k, x)) in m.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k).unwrap_or_default());
                out.push(':');
                write_js(x, out);
            }
            out.push('}');
        }
    }
}

pub fn same(a: &Json, b: &Json) -> bool {
    js(a) == js(b)
}

pub fn nums(v: &[f64]) -> Json {
    Value::Array(v.iter().map(|&x| num(x)).collect())
}

pub fn stat(k: Json) -> Json {
    json!({"a": 0, "k": k})
}

pub fn stat_n(k: &[f64]) -> Json {
    stat(nums(k))
}

pub fn stat_1(k: f64) -> Json {
    stat(num(k))
}

/// An object from pairs (the order is the order written).
pub fn o(pairs: Vec<(&str, Json)>) -> Json {
    let mut m = Map::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), v);
    }
    Value::Object(m)
}

pub fn set(v: &mut Json, key: &str, value: Json) {
    if let Value::Object(m) = v {
        m.insert(key.to_string(), value);
    }
}

pub fn get_f(v: &Json, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

/// `#rgb[a]` / `#rrggbb[aa]` as Lottie's 0..1 rgb and an alpha.
pub fn lottie_color(c: &str) -> ([f64; 3], f64) {
    let mut h = c.replace('#', "").to_lowercase();
    if h.len() == 3 || h.len() == 4 {
        h = h.chars().flat_map(|x| [x, x]).collect();
    }
    let ok = (h.len() == 6 || h.len() == 8) && h.chars().all(|x| x.is_ascii_hexdigit());
    if !ok {
        return ([0.0, 0.0, 0.0], 1.0);
    }
    let n = |i: usize| i64::from_str_radix(&h[i..i + 2], 16).unwrap_or(0) as f64 / 255.0;
    ([r3(n(0)), r3(n(2)), r3(n(4))], if h.len() == 8 { n(6) } else { 1.0 })
}

// ---------------------------------------------------------------- easing

/// A bezier ease: the two handles, in Lottie's key shape.
pub fn bez(x1: f64, y1: f64, x2: f64, y2: f64) -> Json {
    json!({"o": {"x": [r6(x1)], "y": [r6(y1)]}, "i": {"x": [r6(x2)], "y": [r6(y2)]}})
}

const BACK: f64 = 1.70158;

fn ends(d0: f64, d1: f64) -> Json {
    bez(1.0 / 3.0, d0 / 3.0, 2.0 / 3.0, 1.0 - d1 / 3.0)
}

/// The easing as one or two exact bezier pieces (`[at, ease]`), or None when it can't be written exactly.
pub fn exact_ease(e: Option<&Value>) -> Option<Vec<(f64, Json)>> {
    match e? {
        Value::Array(a) => {
            let n = |i: usize| a.get(i).and_then(Value::as_f64).unwrap_or(f64::NAN);
            Some(vec![(0.0, bez(n(0), n(1), n(2), n(3)))])
        }
        Value::String(t) => match t.as_str() {
            "linear" => Some(vec![(0.0, ends(1.0, 1.0))]),
            "easeIn" => Some(vec![(0.0, ends(0.0, 3.0))]),
            "easeOut" => Some(vec![(0.0, ends(3.0, 0.0))]),
            "easeInOut" => Some(vec![(0.0, ends(0.0, 3.0)), (0.5, ends(3.0, 0.0))]),
            "backIn" => Some(vec![(0.0, ends(0.0, BACK + 3.0))]),
            "backOut" => Some(vec![(0.0, ends(BACK + 3.0, 0.0))]),
            _ => None,
        },
        _ => None,
    }
}

// ---------------------------------------------------------------- paths

/// A Lottie bezier shape: vertices with in and out handles relative to them.
#[derive(Clone, Debug, PartialEq)]
pub struct LPath {
    pub c: bool,
    pub v: Vec<[f64; 2]>,
    pub i: Vec<[f64; 2]>,
    pub o: Vec<[f64; 2]>,
}

impl LPath {
    pub fn to_json(&self) -> Json {
        let a = |l: &[[f64; 2]]| Value::Array(l.iter().map(|p| nums(p)).collect());
        json!({"c": self.c, "v": a(&self.v), "i": a(&self.i), "o": a(&self.o)})
    }

    pub fn flat(&self) -> Vec<f64> {
        self.v.iter().chain(self.i.iter()).chain(self.o.iter()).flat_map(|p| [p[0], p[1]]).collect()
    }
}

fn pt_xy(p: Option<&Value>) -> Option<(f64, f64)> {
    p.filter(|v| v.is_object()).map(|v| (get_f(v, "x"), get_f(v, "y")))
}

/// One subpath as a Lottie bezier shape.
pub fn lottie_path(sp: &Value) -> LPath {
    let pts = list(sp, "points");
    let closed = fl_doc::jv::truthy(sp.get("closed"));
    let n = pts.len();
    let (mut v, mut ii, mut oo) = (Vec::new(), Vec::new(), Vec::new());
    for k in 0..n {
        let p = &pts[k];
        let (px, py) = (get_f(p, "x"), get_f(p, "y"));
        v.push([rp(px), rp(py)]);
        let arrive = if k > 0 || closed { Some(p) } else { None };
        ii.push(match arrive.map(|a| (pt_xy(a.get("c2")), pt_xy(a.get("c1")))) {
            Some((Some(c2), Some(_))) => [rp(c2.0 - px), rp(c2.1 - py)],
            _ => [0.0, 0.0],
        });
        let next = if k + 1 < n { Some(&pts[k + 1]) } else if closed { Some(&pts[0]) } else { None };
        oo.push(match next.map(|q| (pt_xy(q.get("c1")), pt_xy(q.get("c2")))) {
            Some((Some(c1), Some(_))) => [rp(c1.0 - px), rp(c1.1 - py)],
            _ => [0.0, 0.0],
        });
    }
    LPath { c: closed, v, i: ii, o: oo }
}

/// The same outline with fewer points: cubics fitted to the smoothed outline, kept only when they are fewer.
fn fitted_outline(pts: &[[f64; 2]], n: usize) -> Option<LPath> {
    let cubics = fit_closed(&sample_midpoint_spline(pts, 0.75, 60.0), FIT_TOLERANCE);
    if !cubics.is_empty() && cubics.len() < n {
        let len = cubics.len();
        return Some(LPath {
            c: true,
            v: cubics.iter().map(|c| [rp(c[0][0]), rp(c[0][1])]).collect(),
            i: (0..len).map(|k| {
                let c = &cubics[(k + len - 1) % len];
                [rp(c[2][0] - c[3][0]), rp(c[2][1] - c[3][1])]
            }).collect(),
            o: cubics.iter().map(|c| [rp(c[1][0] - c[0][0]), rp(c[1][1] - c[0][1])]).collect(),
        });
    }
    None
}

/// A brush stroke's outline, smoothed like the canvas does it, as a Lottie shape (or None).
pub fn stroke_outline_path(sh: &Value, fit: bool) -> Option<LPath> {
    let typed = fl_doc::shape_geom::typed_stroke(sh)?;
    let p = stroke_outline(&typed);
    let n = p.len();
    if n < 2 {
        return None;
    }
    if fit && n >= 4 {
        if let Some(f) = fitted_outline(&p, n) {
            return Some(f);
        }
    }
    if n < 4 {
        return Some(LPath { c: true, v: p.iter().map(|q| [rp(q[0]), rp(q[1])]).collect(), i: vec![[0.0, 0.0]; n], o: vec![[0.0, 0.0]; n] });
    }
    let (mut v, mut ii, mut oo) = (Vec::new(), Vec::new(), Vec::new());
    for k in 0..n {
        let a = p[k];
        let b = p[(k + 1) % n];
        let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        v.push([rp(m[0]), rp(m[1])]);
        ii.push([rp((2.0 / 3.0) * (a[0] - m[0])), rp((2.0 / 3.0) * (a[1] - m[1]))]);
        oo.push([rp((2.0 / 3.0) * (b[0] - m[0])), rp((2.0 / 3.0) * (b[1] - m[1]))]);
    }
    Some(LPath { c: true, v, i: ii, o: oo })
}

/// A path with `n` points: the last point repeated, its curve moved onto the copy, so the outline is unchanged.
pub fn pad_path(p: &LPath, n: usize) -> LPath {
    if p.v.len() >= n || p.v.is_empty() {
        return p.clone();
    }
    let mut out = p.clone();
    let last = out.v.len() - 1;
    let outh = out.o[last];
    out.o[last] = [0.0, 0.0];
    while out.v.len() < n {
        out.v.push(out.v[last]);
        out.i.push([0.0, 0.0]);
        out.o.push([0.0, 0.0]);
    }
    let l = out.v.len() - 1;
    out.o[l] = outh;
    out
}

// ---------------------------------------------------------------- colour washes

#[derive(Clone, Debug, PartialEq)]
pub struct Tint {
    pub color: String,
    pub amount: f64,
}

pub fn tint_strength(t: &Tint) -> (f64, [f64; 3]) {
    let (rgb, alpha) = lottie_color(&t.color);
    (t.amount.min(1.0).max(0.0) * alpha, rgb)
}

/// A colour washed by symbol tints, innermost first.
pub fn tinted(c: &str, tints: &[Tint]) -> ([f64; 3], f64) {
    let (mut rgb, alpha) = lottie_color(c);
    for t in tints {
        let (a, w) = tint_strength(t);
        if a <= 0.0 {
            continue;
        }
        for i in 0..3 {
            rgb[i] = r3(rgb[i] * (1.0 - a) + w[i] * a);
        }
    }
    (rgb, alpha)
}

// ---------------------------------------------------------------- looks

/// A group transform for one frame.
#[derive(Clone, Debug)]
pub struct Tr {
    pub a: Option<[f64; 2]>,
    pub p: [f64; 2],
    pub s: [f64; 2],
    pub r: f64,
    pub sk: f64,
    pub o: f64,
}

pub fn tr_of(m: &[f64; 6], alpha: f64) -> Tr {
    let t = decompose(m, (0.0, 0.0));
    let g = |k: &str| get_f(&t, k);
    Tr { a: None, p: [r3(g("x")), r3(g("y"))], s: [r3(g("scaleX") * 100.0), r3(g("scaleY") * 100.0)], r: r3(g("rotation")), sk: r3(-g("skew")), o: r3(alpha * 100.0) }
}

#[derive(Clone, Debug)]
pub struct LGrad {
    pub t: f64,
    pub s: Vec<f64>,
    pub e: Vec<f64>,
    pub p: f64,
    pub k: Vec<f64>,
}

/// Lottie has linear and radial gradients only.
pub fn lottie_can_do(gr: Option<&Value>) -> Option<&Value> {
    gr.filter(|g| g.is_object() && !matches!(s(g, "kind"), Some("angular" | "diamond")))
}

pub fn lottie_gradient(gr: &Value, tints: &[Tint]) -> LGrad {
    let stops = fl_doc::gradient::sorted_stops(list(gr, "stops"));
    let mut k = Vec::new();
    let mut alphas = Vec::new();
    for st in &stops {
        let (rgb, alpha) = tinted(&st.color, tints);
        k.push(r3(st.at));
        k.extend_from_slice(&rgb);
        alphas.push(r3(st.at));
        alphas.push(r3(alpha));
    }
    if alphas.iter().enumerate().any(|(i, v)| i % 2 == 1 && *v < 1.0) {
        k.extend_from_slice(&alphas);
    }
    let from = gr.get("from").cloned().unwrap_or(Value::Null);
    let to = gr.get("to").cloned().unwrap_or(Value::Null);
    LGrad { t: if s(gr, "kind") == Some("radial") { 2.0 } else { 1.0 }, s: vec![r3(get_f(&from, "x")), r3(get_f(&from, "y"))], e: vec![r3(get_f(&to, "x")), r3(get_f(&to, "y"))], p: stops.len() as f64, k }
}

#[derive(Clone, Debug)]
pub struct LFill {
    pub rgb: [f64; 3],
    pub o: f64,
    pub grad: Option<LGrad>,
}

#[derive(Clone, Debug)]
pub struct LStroke {
    pub rgb: [f64; 3],
    pub o: f64,
    pub w: f64,
    pub lc: f64,
    pub lj: f64,
    pub grad: Option<LGrad>,
    pub dash: Option<(Vec<f64>, f64)>,
}

#[derive(Clone, Debug, Default)]
pub struct ShapeLook {
    pub paths: Vec<LPath>,
    pub fill: Option<LFill>,
    pub stroke: Option<LStroke>,
    /// Lottie's own trim path: start and end in percent, and the slide in degrees.
    pub trim: Option<(f64, f64, f64)>,
    pub soft: Option<[f64; 3]>,
    pub tr: Option<Tr>,
    pub tr_tol: Option<(f64, f64, f64)>,
}

fn cap_n(c: &str) -> f64 {
    match c {
        "butt" => 1.0,
        "square" => 3.0,
        _ => 2.0,
    }
}

fn join_n(c: &str) -> f64 {
    match c {
        "miter" => 1.0,
        "bevel" => 3.0,
        _ => 2.0,
    }
}

/// The look of a plain shape (paths, fills, brush strokes). `still`: the shape doesn't change over the run, so a brush outline may be refitted.
pub fn look_of(sh: &Value, tints: &[Tint], still: bool) -> ShapeLook {
    let ty = s(sh, "type").unwrap_or("");
    if !matches!(ty, "stroke" | "fill" | "path") {
        return ShapeLook::default();
    }
    let opacity = get_f(sh, "opacity");
    let color = s(sh, "color").unwrap_or("");
    if ty == "stroke" {
        let (rgb, alpha) = tinted(color, tints);
        let p = stroke_outline_path(sh, still);
        return ShapeLook { paths: p.into_iter().collect(), fill: Some(LFill { rgb, o: r3(alpha * opacity * 100.0), grad: None }), ..Default::default() };
    }
    let paths: Vec<LPath> = list(sh, "paths").iter().filter(|sp| !list(sp, "points").is_empty()).map(lottie_path).collect();
    if ty == "fill" {
        let (rgb, alpha) = tinted(color, tints);
        if let Some(g) = lottie_can_do(sh.get("gradient")) {
            return ShapeLook { paths, fill: Some(LFill { rgb, o: r3(opacity * 100.0), grad: Some(lottie_gradient(g, tints)) }), ..Default::default() };
        }
        return ShapeLook { paths, fill: Some(LFill { rgb, o: r3(alpha * opacity * 100.0), grad: None }), ..Default::default() };
    }
    let fill_color = sh.get("fill").and_then(Value::as_str).filter(|f| !f.is_empty());
    let f = fill_color.map(|c| tinted(c, tints));
    let fill = f.map(|(rgb, alpha)| match lottie_can_do(sh.get("fillGradient")) {
        Some(g) => LFill { rgb, o: r3(opacity * 100.0), grad: Some(lottie_gradient(g, tints)) },
        None => LFill { rgb, o: r3(alpha * opacity * 100.0), grad: None },
    });
    let stroke = sh.get("stroke").filter(|v| v.is_object()).map(|st| {
        let (rgb, alpha) = tinted(s(st, "color").unwrap_or(""), tints);
        let sg = lottie_can_do(sh.get("strokeGradient"));
        let typed: Option<PathShape> = serde_json::from_value(sh.clone()).ok();
        let dash = typed.as_ref().and_then(|t| dash_px(t.stroke.as_ref()).map(|d| (d.iter().map(|x| r3(*x)).collect::<Vec<_>>(), r3(dash_offset_px(t.stroke.as_ref().unwrap())))));
        LStroke {
            rgb,
            o: r3((if sg.is_some() { 1.0 } else { alpha }) * opacity * 100.0),
            w: r3(get_f(st, "width")),
            lc: cap_n(s(st, "cap").unwrap_or("")),
            lj: join_n(s(st, "join").unwrap_or("")),
            grad: sg.map(|g| lottie_gradient(g, tints)),
            dash,
        }
    });
    ShapeLook { paths, fill, stroke, ..Default::default() }
}

// ---------------------------------------------------------------- tracks

fn arr(v: &Json) -> Json {
    if v.is_array() { v.clone() } else { Value::Array(vec![v.clone()]) }
}

/// A property from one value per frame: static when they're all the same, else a key per frame (blending to the next key
/// when `blend`, holding otherwise). `wrap` runs on each value first.
pub fn track(values: &[Json], times: &[f64], blend: bool) -> Json {
    if values.iter().all(|v| same(v, &values[0])) {
        return stat(values[0].clone());
    }
    let mut k = Vec::new();
    for i in 0..values.len() {
        if i > 0 && i < values.len() - 1 && same(&values[i], &values[i - 1]) && same(&values[i], &values[i + 1]) {
            continue;
        }
        let mut key = o(vec![("t", num(times[i])), ("s", arr(&values[i]))]);
        if i < values.len() - 1 {
            if blend && !same(&values[i], &values[i + 1]) {
                merge(&mut key, bez(1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0));
            } else {
                set(&mut key, "h", num(1.0));
            }
        }
        k.push(key);
    }
    json!({"a": 1, "k": k})
}

/// `Object.assign(a, b)`.
pub fn merge(a: &mut Json, b: Json) {
    if let (Value::Object(m), Value::Object(n)) = (a, b) {
        for (k, v) in n {
            m.insert(k, v);
        }
    }
}

pub fn linear() -> Json {
    json!({"o": {"x": [0], "y": [0]}, "i": {"x": [1], "y": [1]}})
}

type Ease = (f64, f64);
const LINEAR: Ease = (1.0 / 3.0, 2.0 / 3.0);

fn key_of(v: &[f64], t: f64, next: Option<&[f64]>, ease: Ease) -> Json {
    let mut key = o(vec![("t", num(t)), ("s", nums(v))]);
    let Some(next) = next else { return key };
    if v == next {
        set(&mut key, "h", num(1.0));
    } else {
        merge(&mut key, if ease == LINEAR { linear() } else { bez(1.0 / 3.0, ease.0, 2.0 / 3.0, ease.1) });
    }
    key
}

fn fit_segment(vs: &[Vec<f64>], times: &[f64], a: usize, j: usize, tol: f64) -> Option<Ease> {
    if j == a + 1 {
        return Some(LINEAR);
    }
    let span = times[j] - times[a];
    let off = |ease: Ease| {
        let mut worst: f64 = 0.0;
        for i in a + 1..j {
            let u = (times[i] - times[a]) / span;
            let g = 3.0 * (1.0 - u) * (1.0 - u) * u * ease.0 + 3.0 * (1.0 - u) * u * u * ease.1 + u * u * u;
            for c in 0..vs[i].len() {
                worst = worst.max((vs[a][c] + (vs[j][c] - vs[a][c]) * g - vs[i][c]).abs());
            }
        }
        worst
    };
    if off(LINEAR) <= tol {
        return Some(LINEAR);
    }
    let (mut m00, mut m01, mut m11, mut r0, mut r1) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for i in a + 1..j {
        let u = (times[i] - times[a]) / span;
        let aa = 3.0 * (1.0 - u) * (1.0 - u) * u;
        let bb = 3.0 * (1.0 - u) * u * u;
        for c in 0..vs[i].len() {
            let d = vs[j][c] - vs[a][c];
            let r = vs[i][c] - vs[a][c] - d * u * u * u;
            m00 += d * d * aa * aa;
            m01 += d * d * aa * bb;
            m11 += d * d * bb * bb;
            r0 += d * r * aa;
            r1 += d * r * bb;
        }
    }
    let det = m00 * m11 - m01 * m01;
    if det.abs() < 1e-12 || det.is_nan() {
        return None;
    }
    let ease = ((r0 * m11 - r1 * m01) / det, (m00 * r1 - m01 * r0) / det);
    let r = (r6(ease.0), r6(ease.1));
    for k in 1..20 {
        let t = k as f64 / 20.0;
        let g = 3.0 * (1.0 - t) * (1.0 - t) * t * r.0 + 3.0 * (1.0 - t) * t * t * r.1 + t * t * t;
        if g < 0.0 || g > 1.0 {
            return None;
        }
    }
    if off(r) <= tol { Some(r) } else { None }
}

/// The frames that still need a key, each with the easing to the next one.
fn fit_keys(vs: &[Vec<f64>], times: &[f64], tol: f64) -> Vec<(usize, Ease)> {
    let mut out = Vec::new();
    let mut a = 0;
    while a + 1 < vs.len() {
        let mut best = a + 1;
        let mut best_ease = LINEAR;
        let mut misses = 0;
        let mut j = a + 2;
        while j < vs.len() && misses < 4 {
            match fit_segment(vs, times, a, j, tol) {
                None => misses += 1,
                Some(e) => {
                    misses = 0;
                    best = j;
                    best_ease = e;
                }
            }
            j += 1;
        }
        out.push((a, best_ease));
        a = best;
    }
    out.push((vs.len() - 1, LINEAR));
    out
}

/// A number track (one value per frame).
pub fn smooth_1(values: &[f64], times: &[f64], tol: f64) -> Json {
    let vs: Vec<Vec<f64>> = values.iter().map(|v| vec![*v]).collect();
    if vs.iter().all(|v| *v == vs[0]) {
        return stat_1(values[0]);
    }
    smooth_keys(&vs, times, tol)
}

/// A vector track (several numbers per frame).
pub fn smooth_n(values: &[Vec<f64>], times: &[f64], tol: f64) -> Json {
    if values.iter().all(|v| *v == values[0]) {
        return stat_n(&values[0]);
    }
    smooth_keys(values, times, tol)
}

fn smooth_keys(vs: &[Vec<f64>], times: &[f64], tol: f64) -> Json {
    let keys = fit_keys(vs, times, tol);
    let k: Vec<Json> = keys.iter().enumerate().map(|(n, (i, ease))| key_of(&vs[*i], times[*i], if n + 1 < keys.len() { Some(&vs[keys[n + 1].0]) } else { None }, *ease)).collect();
    json!({"a": 1, "k": k})
}

/// A position as separate x and y tracks, when that is smaller (and how many bytes it saves).
pub fn split_position(values: &[Vec<f64>], times: &[f64], tol: f64) -> Option<(Json, Json, f64)> {
    let joint = smooth_n(values, times, tol);
    if joint["a"] == json!(0) || values.len() < 4 {
        return None;
    }
    let xs: Vec<f64> = values.iter().map(|v| v[0]).collect();
    let ys: Vec<f64> = values.iter().map(|v| v[1]).collect();
    let x = smooth_1(&xs, times, tol * SPLIT_TOL);
    let y = smooth_1(&ys, times, tol * SPLIT_TOL);
    let saved = js(&joint).len() as f64 - js(&json!([x, y])).len() as f64;
    Some((x, y, saved))
}

pub fn position_track(values: &[Vec<f64>], times: &[f64], tol: f64) -> Json {
    let joint = smooth_n(values, times, tol);
    if let Some((x, y, saved)) = split_position(values, times, tol) {
        if saved > 0.15 * js(&joint).len() as f64 {
            return json!({"s": true, "x": x, "y": y});
        }
    }
    joint
}

/// A one-number track as a position track along one axis.
pub fn along(t: &Json, axis: usize) -> Json {
    let at = |v: f64| if axis == 0 { vec![v, 0.0] } else { vec![0.0, v] };
    if t["a"] != json!(1) {
        let k = &t["k"];
        let v = if k.is_array() { k[0].as_f64().unwrap_or(0.0) } else { k.as_f64().unwrap_or(0.0) };
        return stat_n(&at(v));
    }
    let keys: Vec<Json> = t["k"].as_array().unwrap().iter().map(|key| {
        let mut key = key.clone();
        let v = key["s"][0].as_f64().unwrap_or(0.0);
        set(&mut key, "s", nums(&at(v)));
        key
    }).collect();
    json!({"a": 1, "k": keys})
}

/// A path that changes over frames (every frame has the same number of points).
pub fn path_track(vals: &[LPath], times: &[f64], tol: f64) -> Json {
    let flat: Vec<Vec<f64>> = vals.iter().map(LPath::flat).collect();
    let keys = fit_keys(&flat, times, tol);
    let k: Vec<Json> = keys.iter().enumerate().map(|(n, (i, ease))| {
        let mut key = key_of(&flat[*i], times[*i], if n + 1 < keys.len() { Some(&flat[keys[n + 1].0]) } else { None }, *ease);
        set(&mut key, "s", json!([vals[*i].to_json()]));
        key
    }).collect();
    json!({"a": 1, "k": k})
}

/// Angles per frame without jumps of a whole turn.
pub fn unwrap_angles(rs: &[f64]) -> Vec<f64> {
    let mut out = rs.to_vec();
    for i in 1..out.len() {
        while out[i] - out[i - 1] > 180.0 {
            out[i] -= 360.0;
        }
        while out[i] - out[i - 1] < -180.0 {
            out[i] += 360.0;
        }
        out[i] = r3(out[i]);
    }
    out
}

pub fn no_tr() -> Json {
    json!({"ty": "tr", "p": stat_n(&[0.0, 0.0]), "a": stat_n(&[0.0, 0.0]), "s": stat_n(&[100.0, 100.0]), "r": stat_1(0.0), "o": stat_1(100.0)})
}

// ---------------------------------------------------------------- moving shapes

/// Moving shapes whose points are the same on every frame but carried along by a turn, a shift and maybe a uniform scale are
/// written as one path with an animated group transform. None when the paths aren't such a move.
pub fn rigid_moves(looks: &[ShapeLook]) -> Option<Vec<ShapeLook>> {
    let first = &looks[0];
    if looks.len() < 3 || first.paths.is_empty() || looks.iter().any(|l| l.tr.is_some() || l.soft.is_some() || l.fill.as_ref().is_some_and(|f| f.grad.is_some()) || l.stroke.as_ref().is_some_and(|f| f.grad.is_some())) {
        return None;
    }
    let same0 = |l: &ShapeLook| l.paths.len() == first.paths.len() && l.paths.iter().zip(&first.paths).all(|(p, q)| p.v.len() == q.v.len() && p.c == q.c);
    if !looks.iter().all(same0) || looks.iter().all(|l| l.paths == first.paths) {
        return None;
    }
    let pts = |l: &ShapeLook| -> Vec<[f64; 2]> { l.paths.iter().flat_map(|p| p.v.iter().copied()).collect() };
    let hands = |l: &ShapeLook| -> Vec<[f64; 2]> { l.paths.iter().flat_map(|p| p.i.iter().chain(p.o.iter()).copied()).collect() };
    let u0 = pts(first);
    let h0 = hands(first);
    let n = u0.len() as f64;
    let cx = u0.iter().fold(0.0, |s, q| s + q[0]) / n;
    let cy = u0.iter().fold(0.0, |s, q| s + q[1]) / n;
    let uu = u0.iter().fold(0.0, |s, q| s + (q[0] - cx).powi(2) + (q[1] - cy).powi(2));
    if uu < 1e-6 {
        return None;
    }
    let mut radius: f64 = 1.0;
    for q in &u0 {
        radius = radius.max(hypot(q[0] - cx, q[1] - cy));
    }
    for q in &h0 {
        radius = radius.max(hypot(q[0], q[1]));
    }
    let mut trs = Vec::new();
    for l in looks {
        let w = pts(l);
        let wx = w.iter().fold(0.0, |s, q| s + q[0]) / n;
        let wy = w.iter().fold(0.0, |s, q| s + q[1]) / n;
        let (mut dot, mut crs) = (0.0, 0.0);
        for j in 0..u0.len() {
            let (ax, ay) = (u0[j][0] - cx, u0[j][1] - cy);
            let (bx, by) = (w[j][0] - wx, w[j][1] - wy);
            dot += ax * bx + ay * by;
            crs += ax * by - ay * bx;
        }
        let a = dot / uu;
        let b = crs / uu;
        let e = wx - (a * cx - b * cy);
        let f = wy - (b * cx + a * cy);
        for j in 0..u0.len() {
            if hypot(a * u0[j][0] - b * u0[j][1] + e - w[j][0], b * u0[j][0] + a * u0[j][1] + f - w[j][1]) > RIGID_TOL {
                return None;
            }
        }
        let h = hands(l);
        for j in 0..h.len() {
            if hypot(a * h0[j][0] - b * h0[j][1] - h[j][0], b * h0[j][0] + a * h0[j][1] - h[j][1]) > RIGID_TOL {
                return None;
            }
        }
        if (first.stroke.is_some() || l.stroke.is_some()) && (hypot(a, b) - 1.0).abs() > 0.001 {
            return None;
        }
        let k = hypot(a, b);
        let snap = if (k - 1.0).abs() * radius < RIGID_TOL / 2.0 { k } else { 1.0 };
        let t = decompose(&[a / snap, b / snap, -b / snap, a / snap, e, f], (cx, cy));
        let g = |key: &str| get_f(&t, key);
        trs.push(Tr { a: Some([r3(cx), r3(cy)]), p: [r3(g("x")), r3(g("y"))], s: [r3(g("scaleX") * 100.0), r3(g("scaleY") * 100.0)], r: r3(g("rotation")), sk: 0.0, o: 100.0 });
    }
    let tol = (RIGID_TOL, (RIGID_TOL / radius * 100.0).max(0.005), (RIGID_TOL / radius * (180.0 / std::f64::consts::PI)).max(0.01));
    Some(looks.iter().zip(trs).map(|(l, tr)| ShapeLook { paths: first.paths.clone(), tr: Some(tr), tr_tol: Some(tol), ..l.clone() }).collect())
}

// ---------------------------------------------------------------- shape groups

fn grad_props(first: &LGrad, per: &[Option<&LGrad>], times: &[f64]) -> Vec<(&'static str, Json)> {
    let all: Vec<&LGrad> = per.iter().map(|g| g.unwrap_or(first)).collect();
    let blend = all.iter().all(|g| g.p == first.p && g.k.len() == first.k.len() && g.t == first.t);
    let pick: Vec<&LGrad> = if blend { all } else { all.iter().map(|_| first).collect() };
    let col = |f: &dyn Fn(&LGrad) -> Vec<f64>, tol: f64| smooth_n(&pick.iter().map(|g| f(g)).collect::<Vec<_>>(), times, tol);
    vec![
        ("t", num(first.t)),
        ("s", col(&|g| g.s.clone(), POS_TOL)),
        ("e", col(&|g| g.e.clone(), POS_TOL)),
        ("h", stat_1(0.0)),
        ("a", stat_1(0.0)),
        ("g", json!({"p": first.p, "k": col(&|g| g.k.clone(), COLOUR_TOL)})),
    ]
}

fn dash_items(dash: Option<&(Vec<f64>, f64)>) -> Vec<(&'static str, Json)> {
    let Some((d, off)) = dash else { return vec![] };
    let mut items: Vec<Json> = d.iter().enumerate().map(|(i, v)| {
        let nm = format!("{}{}", if i % 2 == 0 { "Dash" } else { "Gap" }, if i < 2 { String::new() } else { format!(" {}", i / 2 + 1) });
        json!({"n": if i % 2 == 0 { "d" } else { "g" }, "nm": nm, "v": stat_1(v.max(0.01))})
    }).collect();
    items.push(json!({"n": "o", "nm": "Offset", "v": stat_1(*off)}));
    vec![("d", Value::Array(items))]
}

/// A group for one shape over a run of frames.
pub fn shape_group(raw: &[ShapeLook], times: &[f64], name: &str) -> Option<Json> {
    let plain = shape_group_of(raw, times, name);
    let rigid = if plain.is_some() { rigid_moves(raw) } else { None };
    let Some(rigid) = rigid else { return plain };
    let moved = shape_group_of(&rigid, times, name);
    match (&moved, &plain) {
        (Some(m), Some(p)) if js(m).len() < js(p).len() => moved,
        _ => plain,
    }
}

fn shape_group_of(looks: &[ShapeLook], times: &[f64], name: &str) -> Option<Json> {
    let mut it: Vec<Json> = Vec::new();
    let n_paths = looks.iter().map(|l| l.paths.len()).max().unwrap_or(0);
    if n_paths == 0 {
        return None;
    }
    let paths_match = looks.iter().all(|l| l.paths.len() == n_paths);
    let _ = paths_match;
    for k in 0..n_paths {
        let mut vals: Vec<LPath> = looks.iter().map(|l| l.paths.get(k).cloned().unwrap_or(LPath { c: true, v: vec![], i: vec![], o: vec![] })).collect();
        let blend = vals.iter().all(|v| v.v.len() == vals[0].v.len());
        let most = vals.iter().map(|v| v.v.len()).max().unwrap_or(0);
        if !blend {
            for v in vals.iter_mut() {
                *v = pad_path(v, most);
            }
        }
        let all_same = vals.iter().all(|v| *v == vals[0]);
        let ks = if blend && !all_same {
            path_track(&vals, times, PATH_TOL)
        } else {
            let js_vals: Vec<Json> = vals.iter().map(LPath::to_json).collect();
            track(&js_vals, times, blend)
        };
        it.push(o(vec![("ty", json!("sh")), ("nm", json!(format!("Path {}", k + 1))), ("ks", ks)]));
    }
    if looks.iter().any(|l| l.trim.is_some()) {
        let at = |get: &dyn Fn(&(f64, f64, f64)) -> f64, whole: f64| smooth_1(&looks.iter().map(|l| l.trim.as_ref().map(get).unwrap_or(whole)).collect::<Vec<_>>(), times, OPACITY_TOL);
        it.push(o(vec![("ty", json!("tm")), ("nm", json!("Trim")), ("s", at(&|t| t.0, 0.0)), ("e", at(&|t| t.1, 100.0)), ("o", at(&|t| t.2, 0.0)), ("m", num(1.0))]));
    }
    if let Some(first_stroke) = looks.iter().find_map(|l| l.stroke.as_ref()) {
        let st = first_stroke;
        let sg = looks.iter().find_map(|l| l.stroke.as_ref().and_then(|s| s.grad.as_ref()));
        let mut m = Map::new();
        m.insert("ty".into(), json!(if sg.is_some() { "gs" } else { "st" }));
        m.insert("nm".into(), json!("Line"));
        if let Some(sg) = sg {
            let per: Vec<Option<&LGrad>> = looks.iter().map(|l| l.stroke.as_ref().and_then(|s| s.grad.as_ref())).collect();
            for (k, v) in grad_props(sg, &per, times) {
                m.insert(k.into(), v);
            }
        } else {
            let cs: Vec<Vec<f64>> = looks.iter().map(|l| { let r = l.stroke.as_ref().unwrap_or(st).rgb; vec![r[0], r[1], r[2], 1.0] }).collect();
            m.insert("c".into(), smooth_n(&cs, times, COLOUR_TOL));
        }
        m.insert("o".into(), smooth_1(&looks.iter().map(|l| l.stroke.as_ref().map(|s| s.o).unwrap_or(0.0)).collect::<Vec<_>>(), times, OPACITY_TOL));
        m.insert("w".into(), smooth_1(&looks.iter().map(|l| l.stroke.as_ref().map(|s| s.w).unwrap_or(0.0)).collect::<Vec<_>>(), times, WIDTH_TOL));
        m.insert("lc".into(), num(st.lc));
        m.insert("lj".into(), num(st.lj));
        m.insert("ml".into(), num(10.0));
        let dash = looks.iter().find_map(|l| l.stroke.as_ref().and_then(|s| s.dash.as_ref()));
        for (k, v) in dash_items(dash) {
            m.insert(k.into(), v);
        }
        it.push(Value::Object(m));
    }
    if let Some(f) = looks.iter().find_map(|l| l.fill.as_ref()) {
        let fg = looks.iter().find_map(|l| l.fill.as_ref().and_then(|s| s.grad.as_ref()));
        let ofill = smooth_1(&looks.iter().map(|l| l.fill.as_ref().map(|s| s.o).unwrap_or(0.0)).collect::<Vec<_>>(), times, OPACITY_TOL);
        if let Some(fg) = fg {
            let per: Vec<Option<&LGrad>> = looks.iter().map(|l| l.fill.as_ref().and_then(|s| s.grad.as_ref())).collect();
            let mut m = Map::new();
            m.insert("ty".into(), json!("gf"));
            m.insert("nm".into(), json!("Fill"));
            for (k, v) in grad_props(fg, &per, times) {
                m.insert(k.into(), v);
            }
            m.insert("o".into(), ofill);
            m.insert("r".into(), num(2.0));
            it.push(Value::Object(m));
        } else {
            let cs: Vec<Vec<f64>> = looks.iter().map(|l| { let r = l.fill.as_ref().unwrap_or(f).rgb; vec![r[0], r[1], r[2], 1.0] }).collect();
            it.push(o(vec![("ty", json!("fl")), ("nm", json!("Fill")), ("c", smooth_n(&cs, times, COLOUR_TOL)), ("o", ofill), ("r", num(2.0))]));
        }
    }
    if let Some(f) = looks.iter().find_map(|l| l.soft) {
        let stops = |c: [f64; 3]| -> Vec<f64> {
            let mut v = vec![0.0, c[0], c[1], c[2], 0.45, c[0], c[1], c[2], 1.0, c[0], c[1], c[2], 0.0, 1.0, 0.45, r3(0xaa as f64 / 255.0), 1.0, 0.0];
            v.shrink_to_fit();
            v
        };
        let ks: Vec<Vec<f64>> = looks.iter().map(|l| stops(l.soft.unwrap_or(f))).collect();
        it.push(o(vec![("ty", json!("gf")), ("nm", json!("Soft")), ("o", stat_1(100.0)), ("r", num(1.0)), ("t", num(2.0)), ("s", stat_n(&[0.0, 0.0])), ("e", stat_n(&[SOFT_RADIUS, 0.0])), ("h", stat_1(0.0)), ("a", stat_1(0.0)), ("g", json!({"p": 3, "k": smooth_n(&ks, times, COLOUR_TOL)}))]));
    }
    let mut outer: Option<Json> = None;
    if looks[0].tr.is_some() {
        let trs: Vec<&Tr> = looks.iter().map(|l| l.tr.as_ref().unwrap()).collect();
        let tol = looks[0].tr_tol.unwrap_or((POS_TOL, SCALE_TOL, ANGLE_TOL));
        let ps: Vec<Vec<f64>> = trs.iter().map(|t| t.p.to_vec()).collect();
        let sp = split_position(&ps, times, tol.0);
        let nested = sp.as_ref().is_some_and(|(x, y, _)| x["a"] == json!(1) && y["a"] == json!(1));
        if nested {
            let mut tr = no_tr();
            set(&mut tr, "p", along(&sp.as_ref().unwrap().0, 0));
            outer = Some(tr);
        }
        let a = trs[0].a.unwrap_or([0.0, 0.0]);
        it.push(o(vec![
            ("ty", json!("tr")),
            ("a", stat_n(&a)),
            ("p", if nested { along(&sp.as_ref().unwrap().1, 1) } else { smooth_n(&ps, times, tol.0) }),
            ("s", smooth_n(&trs.iter().map(|t| t.s.to_vec()).collect::<Vec<_>>(), times, tol.1)),
            ("r", smooth_1(&unwrap_angles(&trs.iter().map(|t| t.r).collect::<Vec<_>>()), times, tol.2)),
            ("o", smooth_1(&trs.iter().map(|t| t.o).collect::<Vec<_>>(), times, OPACITY_TOL)),
            ("sk", smooth_1(&trs.iter().map(|t| t.sk).collect::<Vec<_>>(), times, tol.2)),
            ("sa", stat_1(0.0)),
        ]));
    } else {
        it.push(no_tr());
    }
    if let Some(outer) = outer {
        let jp = smooth_n(&looks.iter().map(|l| l.tr.as_ref().unwrap().p.to_vec()).collect::<Vec<_>>(), times, looks[0].tr_tol.map(|t| t.0).unwrap_or(POS_TOL));
        let joint: Vec<Json> = it.iter().map(|x| if x["ty"] == json!("tr") { let mut y = x.clone(); set(&mut y, "p", jp.clone()); y } else { x.clone() }).collect();
        let two = json!({"ty": "gr", "nm": name, "it": [{"ty": "gr", "nm": "Move", "it": it}, outer]});
        let one = json!({"ty": "gr", "nm": name, "it": joint});
        if (js(&two).len() as f64) < js(&one).len() as f64 * 0.9 {
            return Some(two);
        }
        return Some(one);
    }
    Some(json!({"ty": "gr", "nm": name, "it": it}))
}

/// Used by the stage: opacity of a number `f_or` helper kept public for the second half.
pub fn fo(v: &Value, key: &str, d: f64) -> f64 {
    f_or(v, key, d)
}
