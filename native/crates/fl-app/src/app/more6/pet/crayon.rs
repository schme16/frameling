//! A crayon copy: your drawing redrawn with a wobbly hand (`src/quillpet/crayon.ts`).
//!
//! Nothing here is generated, guessed or sent anywhere. It is arithmetic over the shapes you already drew: every point wanders a little,
//! the lines come out uneven, and the filled areas sit a touch off their outlines, the way they do when you colour in too fast. Pure and
//! seeded, so the same drawing and the same seed always give the same copy, which is what lets a present be kept as a recipe.

use fl_doc::doc::{new_vector_layer, uid};
use fl_doc::jv::{f, list, s_or_empty};
use fl_doc::new_doc::{new_doc, NewDoc};
use serde_json::{json, Map, Value};

/// How heavy the hand is. All the distances are in document pixels, at the scale the drawing was made.
#[derive(Clone, Copy, Debug)]
pub struct CrayonFeel {
    /// How far a point can wander.
    pub wobble: f64,
    /// How fast the wander changes along a line. Small is long lazy curves, large is the shakes.
    pub grain: f64,
    /// How far a filled area sits off its outline.
    pub off_register: f64,
    /// How much the line thickness varies, 0 (even) to 1 (all over the place).
    pub uneven: f64,
}

pub const CRAYON: CrayonFeel = CrayonFeel { wobble: 5.0, grain: 0.3, off_register: 5.5, uneven: 0.45 };

/// The size a feel is written for. A bigger drawing gets a proportionally bigger wobble.
const FEEL_AT: f64 = 480.0;

// ---------------------------------------------------------------- the wobbly hand

/// A small, fast, repeatable random number generator, so a seed always gives the same copy.
pub fn rng(seed: u32) -> impl FnMut() -> f64 {
    let mut a: u32 = if seed == 0 { 1 } else { seed };
    move || {
        a = a.wrapping_add(0x6d2b79f5);
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        (t ^ (t >> 14)) as f64 / 4_294_967_296.0
    }
}

fn ease(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// A wandering line: smooth, repeatable noise along one axis. Plain random per point would look like static; this drifts, which is what
/// a hand does.
pub struct Wander {
    r: Box<dyn FnMut() -> f64>,
    stops: Vec<f64>,
}

pub fn wander(seed: u32) -> Wander {
    Wander { r: Box::new(rng(seed)), stops: Vec::new() }
}

impl Wander {
    fn at(&mut self, i: usize) -> f64 {
        while self.stops.len() <= i {
            let v = (self.r)() * 2.0 - 1.0;
            self.stops.push(v);
        }
        self.stops[i]
    }

    pub fn value(&mut self, t: f64) -> f64 {
        let t = t.max(0.0);
        let i = t.floor();
        let fr = t - i;
        let i = i as usize;
        let (a, b) = (self.at(i), self.at(i + 1));
        a + (b - a) * ease(fr)
    }
}

/// The hand that moves points about: `nudge(x, y, t)` where `t` runs along the line.
struct Hand {
    wx: Wander,
    wy: Wander,
    amp: f64,
    grain: f64,
}

impl Hand {
    fn new(seed: u32, amp: f64, grain: f64) -> Hand {
        Hand { wx: wander(seed), wy: wander(seed ^ 0x9e3779b9), amp, grain }
    }
    fn at(&mut self, x: f64, y: f64, t: f64) -> (f64, f64) {
        (x + self.wx.value(t * self.grain) * self.amp, y + self.wy.value(t * self.grain) * self.amp)
    }
}

// ---------------------------------------------------------------- the shapes

fn num(v: &Value, k: &str, or: f64) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(or)
}

fn put(m: &mut Map<String, Value>, k: &str, x: f64) {
    m.insert(k.into(), fl_format::load::js::n(x));
}

fn crayon_stroke(s: &Value, seed: u32, amp: f64, feel: &CrayonFeel) -> Value {
    let mut hand = Hand::new(seed, amp, feel.grain);
    let mut r = rng(seed ^ 0x51ed270b);
    let points: Vec<Value> = list(s, "points")
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (x, y) = hand.at(num(p, "x", 0.0), num(p, "y", 0.0), i as f64);
            // The pressure wanders too, which is what makes the line come out uneven.
            let p2 = (num(p, "p", 0.5) + (r() * 2.0 - 1.0) * feel.uneven).max(0.05).min(1.0);
            json!({"x": fl_format::load::js::n(x), "y": fl_format::load::js::n(y), "p": fl_format::load::js::n(p2)})
        })
        .collect();
    let mut out = s.as_object().cloned().unwrap_or_default();
    out.insert("points".into(), Value::Array(points));
    let mut brush = s.get("brush").and_then(Value::as_object).cloned().unwrap_or_default();
    let size = (num(&Value::Object(brush.clone()), "size", 1.0) * (1.0 + (r() * 2.0 - 1.0) * feel.uneven * 0.5)).max(0.5);
    put(&mut brush, "size", size);
    // A crayon answers to pressure and doesn't smooth your hand out for you.
    let thinning = (num(s.get("brush").unwrap_or(&Value::Null), "thinning", 0.0) + feel.uneven * 0.4).clamp(-1.0, 1.0);
    put(&mut brush, "thinning", thinning);
    let streamline = (num(s.get("brush").unwrap_or(&Value::Null), "streamline", 0.0) * 0.4).max(0.0);
    put(&mut brush, "streamline", streamline);
    out.insert("brush".into(), Value::Object(brush));
    Value::Object(out)
}

fn crayon_paths(paths: &[Value], seed: u32, amp: f64, feel: &CrayonFeel, slip: (f64, f64)) -> Vec<Value> {
    let mut t = 0.0;
    let mut hand = Hand::new(seed, amp, feel.grain);
    paths
        .iter()
        .map(|sp| {
            let mut out = sp.as_object().cloned().unwrap_or_default();
            let points: Vec<Value> = list(sp, "points")
                .iter()
                .map(|p| {
                    let (px, py) = (num(p, "x", 0.0), num(p, "y", 0.0));
                    let (mx, my) = hand.at(px, py, t);
                    t += 1.0;
                    let mut o = Map::new();
                    put(&mut o, "x", mx + slip.0);
                    put(&mut o, "y", my + slip.1);
                    // Curve handles come along for the ride, so a curve stays a curve.
                    for k in ["c1", "c2"] {
                        if let Some(c) = p.get(k).filter(|c| c.is_object()) {
                            o.insert(k.into(), json!({"x": fl_format::load::js::n(num(c, "x", 0.0) + (mx - px) + slip.0), "y": fl_format::load::js::n(num(c, "y", 0.0) + (my - py) + slip.1)}));
                        }
                    }
                    Value::Object(o)
                })
                .collect();
            out.insert("points".into(), Value::Array(points));
            Value::Object(out)
        })
        .collect()
}

/// Which way, and how far, this filled area sits off its outline.
fn slip_of(seed: u32, off: f64) -> (f64, f64) {
    let mut r = rng(seed ^ 0x2545f491);
    let a = r() * std::f64::consts::PI * 2.0;
    let d = off * (0.4 + r() * 0.6);
    (a.cos() * d, a.sin() * d)
}

fn crayon_fill(s: &Value, seed: u32, amp: f64, off: f64, feel: &CrayonFeel) -> Value {
    let mut out = s.as_object().cloned().unwrap_or_default();
    out.insert("paths".into(), Value::Array(crayon_paths(list(s, "paths"), seed, amp, feel, slip_of(seed, off))));
    Value::Object(out)
}

fn crayon_path(s: &Value, seed: u32, amp: f64, feel: &CrayonFeel) -> Value {
    let mut r = rng(seed ^ 0x85ebca6b);
    let mut out = s.as_object().cloned().unwrap_or_default();
    out.insert("paths".into(), Value::Array(crayon_paths(list(s, "paths"), seed, amp, feel, (0.0, 0.0))));
    let stroke = match s.get("stroke").filter(|x| x.is_object()) {
        Some(st) => {
            let width = (num(st, "width", 1.0) * (1.0 + (r() * 2.0 - 1.0) * feel.uneven * 0.6)).max(0.3);
            let mut m = st.as_object().cloned().unwrap_or_default();
            put(&mut m, "width", width);
            m.insert("join".into(), json!("round"));
            m.insert("cap".into(), json!("round"));
            Value::Object(m)
        }
        None => Value::Null,
    };
    out.insert("stroke".into(), stroke);
    Value::Object(out)
}

/// Redraws a list of shapes with a wobbly hand. Shapes Quill can't hold a crayon to (instances, text, particles) come through
/// untouched, because a present that quietly dropped half your drawing would be no present at all.
pub fn crayon_shapes(shapes: &[Value], seed: u32, scale: f64, feel: &CrayonFeel) -> Vec<Value> {
    let amp = feel.wobble * scale;
    let off = feel.off_register * scale;
    shapes
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let sub = ((seed as u64 + i as u64 * 0x7f4a7c15) & 0xffff_ffff) as u32;
            match s_or_empty(s, "type") {
                "stroke" => crayon_stroke(s, sub, amp, feel),
                "fill" => crayon_fill(s, sub, amp, off, feel),
                "path" => crayon_path(s, sub, amp, feel),
                _ => s.clone(),
            }
        })
        .collect()
}

// ---------------------------------------------------------------- the present itself

/// How much wobble suits a drawing this size.
pub fn scale_for(src: &Value) -> f64 {
    (f(src, "width").min(f(src, "height")) / FEEL_AT).clamp(0.35, 3.0)
}

/// A whole document, ready to open and carry on working in: your drawing, redrawn by Quill. `src` is what a thing keeps of the drawing
/// it was given: `{ width, height, background, shapes }`.
pub fn crayon_doc(src: &Value, name: &str, seed: u32) -> Value {
    let background = match src.get("background") {
        Some(Value::String(s)) => Some(Some(s.clone())),
        _ => Some(None),
    };
    let mut doc = new_doc(&NewDoc { name: Some(name.into()), width: Some(f(src, "width")), height: Some(f(src, "height")), length: Some(1.0), background, ..Default::default() });
    let mut layer = new_vector_layer("Quill\u{2019}s crayons");
    let drawing_id = uid("v");
    let drawing = json!({"id": drawing_id, "kind": "vector", "shapes": crayon_shapes(list(src, "shapes"), seed, scale_for(src), &CRAYON)});
    layer["cels"] = json!([{"id": uid("c"), "start": 0, "length": 1, "drawingId": drawing_id}]);
    doc["drawings"] = json!({ drawing_id.clone(): drawing });
    doc["layers"] = json!([layer]);
    doc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke() -> Value {
        json!({"id": "s1", "type": "stroke", "points": (0..20).map(|i| json!({"x": i * 10, "y": 50, "p": 0.5})).collect::<Vec<_>>(),
               "brush": {"size": 6, "thinning": 0, "smoothing": 0.3, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true}, "color": "#204060", "opacity": 1})
    }

    fn fill() -> Value {
        json!({"id": "f1", "type": "fill", "paths": [{"points": [{"x": 0, "y": 0}, {"x": 40, "y": 0, "c1": {"x": 10, "y": 5}, "c2": {"x": 30, "y": 5}}, {"x": 40, "y": 40}], "closed": true}], "color": "#c0d080", "opacity": 1})
    }

    #[test]
    fn the_hand_is_the_same_one_today_has() {
        let mut r = rng(1);
        let got = [r(), r(), r()];
        for (g, want) in got.iter().zip([0.6270739405881613, 0.002735721180215478, 0.5274470399599522]) {
            assert!((g - want).abs() < 1e-12);
        }
        let mut r = rng(12345);
        assert!((r() - 0.9797282677609473).abs() < 1e-12 && (r() - 0.3067522644996643).abs() < 1e-12);
    }

    #[test]
    fn the_same_seed_gives_the_same_copy() {
        let a = crayon_shapes(&[stroke(), fill()], 7, 1.0, &CRAYON);
        assert_eq!(a, crayon_shapes(&[stroke(), fill()], 7, 1.0, &CRAYON));
        assert_ne!(crayon_shapes(&[stroke()], 8, 1.0, &CRAYON), crayon_shapes(&[stroke()], 7, 1.0, &CRAYON));
    }

    #[test]
    fn the_drawing_stays_where_it_was_only_wobblier() {
        let out = &crayon_shapes(&[stroke()], 3, 1.0, &CRAYON)[0];
        let was = stroke();
        assert_eq!(out["color"], was["color"]);
        let (a, b) = (list(out, "points"), list(&was, "points"));
        assert_eq!(a.len(), b.len());
        for (p, q) in a.iter().zip(b) {
            assert!((f(p, "x") - f(q, "x")).abs() < 6.0 && (f(p, "y") - f(q, "y")).abs() < 6.0);
            assert!(f(p, "p") > 0.0 && f(p, "p") <= 1.0);
        }
        assert!(a.iter().zip(b).any(|(p, q)| f(p, "x") != f(q, "x")));
    }

    #[test]
    fn a_curve_stays_a_curve() {
        let out = &crayon_shapes(&[fill()], 5, 1.0, &CRAYON)[0];
        let pts = list(&list(out, "paths")[0], "points");
        assert!(pts[1].get("c1").is_some() && pts[1].get("c2").is_some());
        assert_eq!(list(out, "paths")[0]["closed"], json!(true));
    }

    #[test]
    fn a_shape_he_cannot_hold_a_crayon_to_comes_through_untouched() {
        let odd = json!({"id": "x", "type": "text", "text": "hello"});
        let out = crayon_shapes(&[odd.clone(), stroke()], 2, 1.0, &CRAYON);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], odd);
    }

    #[test]
    fn a_bigger_drawing_gets_a_bigger_wobble_within_limits() {
        assert_eq!(scale_for(&json!({"width": 480, "height": 480})), 1.0);
        assert_eq!(scale_for(&json!({"width": 48, "height": 48})), 0.35);
        assert_eq!(scale_for(&json!({"width": 9000, "height": 9000})), 3.0);
    }

    #[test]
    fn the_present_opens_as_a_one_frame_drawing_with_his_crayons() {
        let src = json!({"width": 320, "height": 200, "background": null, "shapes": [stroke(), fill()]});
        let doc = crayon_doc(&src, "Sunset in crayon", 9);
        assert_eq!(doc["name"], "Sunset in crayon");
        assert_eq!(f(&doc, "length"), 1.0);
        assert!(doc["background"].is_null());
        let layers = list(&doc, "layers");
        assert_eq!(layers.len(), 1);
        let did = s_or_empty(&list(&layers[0], "cels")[0], "drawingId").to_string();
        assert_eq!(list(&doc["drawings"][&did], "shapes").len(), 2);
    }
}
