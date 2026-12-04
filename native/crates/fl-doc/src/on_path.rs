//! The parts of `src/text/onPath.ts` that keep words on a curve glued to their line (the curve out of a shape, moved
//! into the text's own space, and whether two curves are the same), and `transformMatrix` from `src/core/symbols.ts`.
//!
//! Matrices are `[a, b, c, d, tx, ty]` as in the TypeScript. fl-geom's bezier sampling and line simplification are used
//! as they are (they are held to today's by their own goldens).

use fl_format::load::js::n;
use fl_geom::bezier::{V, rdp, sample_sub_path, sub_path, path_point, vec2};
use fl_geom::js::{hypot, round};
use fl_geom::jsmath::{cos, sin, tan};
use serde_json::{Map, Value, json};

/// A point of a curve, with its bezier controls (both, or the curve is straight to it).
#[derive(Debug, Clone, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
    pub c1: Option<V>,
    pub c2: Option<V>,
}

/// A `SubPath`. `closed` is None for a document that has none written (which is not the same as false).
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    pub closed: Option<bool>,
    pub pts: Vec<Pt>,
}

fn v_of(v: Option<&Value>) -> Option<V> {
    let v = v.filter(|v| v.is_object())?;
    Some(V { x: v.get("x").and_then(Value::as_f64).unwrap_or(f64::NAN), y: v.get("y").and_then(Value::as_f64).unwrap_or(f64::NAN) })
}

impl Curve {
    /// Reads a subpath out of the document.
    pub fn from_value(sp: &Value) -> Curve {
        let pts = sp.get("points").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        Curve {
            closed: sp.get("closed").and_then(Value::as_bool),
            pts: pts.iter().map(|p| Pt { x: p.get("x").and_then(Value::as_f64).unwrap_or(f64::NAN), y: p.get("y").and_then(Value::as_f64).unwrap_or(f64::NAN), c1: v_of(p.get("c1")), c2: v_of(p.get("c2")) }).collect(),
        }
    }

    /// The subpath as the document holds it.
    pub fn to_value(&self) -> Value {
        let pv = |v: V| json!({"x": n(v.x), "y": n(v.y)});
        let mut o = Map::new();
        if let Some(c) = self.closed {
            o.insert("closed".into(), Value::Bool(c));
        }
        let pts = self
            .pts
            .iter()
            .map(|p| {
                let mut q = Map::new();
                q.insert("x".into(), n(p.x));
                q.insert("y".into(), n(p.y));
                if let Some(c) = p.c1 {
                    q.insert("c1".into(), pv(c));
                }
                if let Some(c) = p.c2 {
                    q.insert("c2".into(), pv(c));
                }
                Value::Object(q)
            })
            .collect();
        o.insert("points".into(), Value::Array(pts));
        Value::Object(o)
    }

    /// The curve as fl-geom's sampler wants it (a control pair counts only when both are there).
    pub fn sampled(&self, per: usize) -> Vec<V> {
        let pts = self.pts.iter().map(|p| {
            let mut q = path_point(p.x, p.y);
            if let (Some(a), Some(b)) = (p.c1, p.c2) {
                q.c1 = Some(vec2(a.x, a.y));
                q.c2 = Some(vec2(b.x, b.y));
            }
            q
        });
        sample_sub_path(&sub_path(pts.collect(), self.closed == Some(true)), per)
    }
}

/// Samples per bezier segment: enough that letters follow a bend smoothly.
const PER_SEGMENT: usize = 24;

/// The length of `polyOf(sp).length`: the curve flattened, points sitting on each other dropped, the steps added up.
pub fn poly_length(sp: &Curve) -> f64 {
    let mut pts = sp.sampled(PER_SEGMENT);
    if sp.closed == Some(true) && !pts.is_empty() {
        pts.push(pts[0]);
    }
    let kept: Vec<V> = pts.iter().enumerate().filter(|(i, p)| *i == 0 || hypot(p.x - pts[i - 1].x, p.y - pts[i - 1].y) > 1e-9).map(|(_, p)| *p).collect();
    let mut cum = 0.0;
    for i in 1..kept.len() {
        cum += hypot(kept[i].x - kept[i - 1].x, kept[i].y - kept[i - 1].y);
    }
    cum
}

/// How closely a drawn line is simplified before it is kept: the words won't notice, the file stays small.
const SIMPLIFY: f64 = 0.35;
const MAX_POINTS: usize = 600;

fn round2(v: f64) -> f64 {
    round(v * 100.0) / 100.0
}

fn round_path(sp: &Curve) -> Curve {
    let r = |v: V| V { x: round2(v.x), y: round2(v.y) };
    Curve {
        closed: sp.closed,
        pts: sp.pts.iter().map(|p| {
            let both = p.c1.is_some() && p.c2.is_some();
            Pt { x: round2(p.x), y: round2(p.y), c1: if both { p.c1.map(r) } else { None }, c2: if both { p.c2.map(r) } else { None } }
        }).collect(),
    }
}

/// The first outline of a path or filled shape that has at least two points (the longest of them when there are several).
fn main_sub_path(paths: &[Value]) -> Option<Curve> {
    let mut best: Option<Curve> = None;
    let mut best_len = -1.0;
    for sp in paths {
        let c = Curve::from_value(sp);
        if c.pts.len() < 2 {
            continue;
        }
        let l = poly_length(&c);
        if l > best_len {
            best = Some(c);
            best_len = l;
        }
    }
    best
}

/// `curveOfShape`: a shape's line as a curve in the drawing's space, or None when it has none.
pub fn curve_of_shape(s: &Value) -> Option<Curve> {
    match s.get("type").and_then(Value::as_str) {
        Some("path") | Some("fill") => {
            let paths = s.get("paths").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
            let sp = main_sub_path(paths)?;
            (poly_length(&sp) > 0.0).then(|| round_path(&sp))
        }
        Some("stroke") => {
            let mut pts: Vec<V> = s.get("points").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]).iter().map(|p| V { x: p.get("x").and_then(Value::as_f64).unwrap_or(f64::NAN), y: p.get("y").and_then(Value::as_f64).unwrap_or(f64::NAN) }).collect();
            if pts.len() < 2 {
                return None;
            }
            if pts.len() > 3 {
                pts = rdp(&pts, SIMPLIFY);
            }
            // A very long wobbly line is thinned further, so it cannot make the file heavy.
            let mut eps = SIMPLIFY * 2.0;
            while pts.len() > MAX_POINTS {
                pts = rdp(&pts, eps);
                eps *= 2.0;
            }
            let sp = Curve { closed: Some(false), pts: pts.iter().map(|p| Pt { x: p.x, y: p.y, c1: None, c2: None }).collect() };
            (poly_length(&sp) > 0.0).then(|| round_path(&sp))
        }
        _ => None,
    }
}

/// `curveThrough`: a curve moved by a matrix (bezier controls too).
pub fn curve_through(sp: &Curve, m: &[f64; 6]) -> Curve {
    let f = |p: V| V { x: m[0] * p.x + m[2] * p.y + m[4], y: m[1] * p.x + m[3] * p.y + m[5] };
    Curve {
        closed: sp.closed,
        pts: sp.pts.iter().map(|p| {
            let q = f(V { x: p.x, y: p.y });
            let both = p.c1.is_some() && p.c2.is_some();
            Pt { x: q.x, y: q.y, c1: if both { p.c1.map(f) } else { None }, c2: if both { p.c2.map(f) } else { None } }
        }).collect(),
    }
}

/// `invert` from `src/core/symbols.ts`.
pub fn invert(m: &[f64; 6]) -> [f64; 6] {
    let det = m[0] * m[3] - m[1] * m[2];
    if det == 0.0 || det.is_nan() {
        return [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    }
    let (a, b, c, d) = (m[3] / det, -m[1] / det, -m[2] / det, m[0] / det);
    [a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])]
}

/// `curveInTextSpace`: the curve in the text's own space, given the curve in the drawing's space and the text's matrix.
pub fn curve_in_text_space(doc_curve: &Curve, text_mat: &[f64; 6]) -> Curve {
    round_path(&curve_through(doc_curve, &invert(text_mat)))
}

/// `sameCurve`: true when two curves are the same to a fraction of a pixel.
pub fn same_curve(a: &Curve, b: &Curve, eps: f64) -> bool {
    if a.closed != b.closed || a.pts.len() != b.pts.len() {
        return false;
    }
    let near = |p: Option<V>, q: Option<V>| match (p, q) {
        (None, None) => true,
        (Some(p), Some(q)) => (p.x - q.x).abs() <= eps && (p.y - q.y).abs() <= eps,
        _ => false,
    };
    a.pts.iter().zip(&b.pts).all(|(p, q)| near(Some(V { x: p.x, y: p.y }), Some(V { x: q.x, y: q.y })) && near(p.c1, q.c1) && near(p.c2, q.c2))
}

/// The default `eps` of `sameCurve`.
pub const SAME_EPS: f64 = 0.011;

/// `transformMatrix(t, {x: 0, y: 0})`: instance space to the space the instance sits in.
pub fn transform_matrix(t: &Value, origin: (f64, f64)) -> [f64; 6] {
    let g = |k: &str| t.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let rad = std::f64::consts::PI / 180.0;
    let c = cos(g("rotation") * rad);
    let s = sin(g("rotation") * rad);
    let k = tan(g("skew") * rad);
    let a = c * g("scaleX");
    let b = s * g("scaleX");
    let cc = (c * k - s) * g("scaleY");
    let d = (s * k + c) * g("scaleY");
    [a, b, cc, d, g("x") - (a * origin.0 + cc * origin.1), g("y") - (b * origin.0 + d * origin.1)]
}
