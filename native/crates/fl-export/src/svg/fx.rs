//! Effects as SVG filters (`effectsFilter` in `src/export/svg-look.ts`, and the shape half of `shapeToSvg`): Soften is a Gaussian blur,
//! Shadow a blurred, moved and coloured copy underneath, Colour adjust colour matrices, Glow a blurred coloured copy underneath (stacked by
//! strength), Outline the drawing moved round a ring of offsets the way the picture does it. Pixelate, film grain, wave, colour fringe,
//! dark corners, motion blur and paper tooth have no SVG equivalent and are left out (the notes say so).

use fl_doc::effects::{active_effects, info, is_noop, n, values_at};
use fl_doc::jv::{f_or, s};
use fl_geom::js::num_to_string;
use fl_render::fx::outline_offsets_f64;
use serde_json::{Map, Value};

use super::{esc, n4, split_color, Ctx};

/// `<tag fixed name="value".../>` (the SVG settings that change from frame to frame are all one value here: this is one frame).
fn prim(tag: &str, fixed: &str, values: &[(&str, String)]) -> String {
    let attr: String = values.iter().map(|(k, v)| format!(" {k}=\"{}\"", esc(v))).collect();
    format!("<{tag}{fixed}{attr}/>")
}

fn num(v: &Map<String, Value>, k: &str) -> f64 {
    let x = n(v, k);
    if x.is_nan() { 0.0 } else { x }
}

impl Ctx<'_> {
    /// The effects as one SVG filter put in the definitions (its id), or "" when none of them do anything. `owner` names the thing they
    /// are on for the notes (None for one shape, which has no name to quote).
    pub(super) fn effects_filter(&mut self, effects: &[Value], owner: Option<&str>) -> String {
        let mut defs = std::mem::take(&mut self.defs);
        let id = self.effects_filter_into(effects, owner, &mut defs);
        self.defs = defs;
        id
    }

    /// The same, with the definitions going where the caller says (a shape keeps its own beside it).
    pub(super) fn effects_filter_into(&mut self, effects: &[Value], owner: Option<&str>, defs: &mut Vec<String>) -> String {
        let frame = self.frame;
        let list: Vec<&Value> = effects.iter().filter(|e| e.get("on") != Some(&Value::Bool(false)) && info(s(e, "kind").unwrap_or("")).is_some_and(|_| !is_noop(s(e, "kind").unwrap_or(""), &values_at(e, frame)))).collect();
        if list.is_empty() {
            return String::new();
        }
        let (w, h) = (f_or(self.doc, "width", 0.0), f_or(self.doc, "height", 0.0));
        let mut parts: Vec<String> = Vec::new();
        let mut prev = "SourceGraphic".to_string();
        let mut k = 0usize;
        let mut res = || {
            k += 1;
            format!("r{}", k - 1)
        };
        for e in list {
            let kind = s(e, "kind").unwrap_or("");
            let v = values_at(e, frame);
            let (color, alpha) = split_color(v.get("color").and_then(Value::as_str).unwrap_or("#000000"));
            match kind {
                "blur" => {
                    let out = res();
                    parts.push(prim("feGaussianBlur", &format!(" in=\"{prev}\" result=\"{out}\""), &[("stdDeviation", n4(num(&v, "radius")))]));
                    prev = out;
                }
                "shadow" => {
                    let (b, o, f, c, out) = (res(), res(), res(), res(), res());
                    // Chromium's canvas drop-shadow(x y b) blurs with a sigma of b itself (measured), not the CSS spec's b / 2.
                    parts.push(prim("feGaussianBlur", &format!(" in=\"{prev}\" result=\"{b}\""), &[("stdDeviation", n4(num(&v, "softness")))]));
                    parts.push(prim("feOffset", &format!(" in=\"{b}\" result=\"{o}\""), &[("dx", n4(num(&v, "x"))), ("dy", n4(num(&v, "y")))]));
                    parts.push(prim("feFlood", &format!(" flood-color=\"{color}\" result=\"{f}\""), &[("flood-opacity", n4((num(&v, "opacity") * alpha).min(1.0)))]));
                    parts.push(format!("<feComposite in=\"{f}\" in2=\"{o}\" operator=\"in\" result=\"{c}\"/>"));
                    parts.push(format!("<feMerge result=\"{out}\"><feMergeNode in=\"{c}\"/><feMergeNode in=\"{prev}\"/></feMerge>"));
                    prev = out;
                }
                "adjust" => {
                    let (hh, ss, bo, bc) = (res(), res(), res(), res());
                    parts.push(prim("feColorMatrix", &format!(" in=\"{prev}\" type=\"hueRotate\" result=\"{hh}\""), &[("values", n4(num(&v, "hue")))]));
                    parts.push(prim("feColorMatrix", &format!(" in=\"{hh}\" type=\"saturate\" result=\"{ss}\""), &[("values", n4(num(&v, "saturation") / 100.0))]));
                    // Brightness then contrast, as the canvas filter does them (each clamps).
                    let br = num(&v, "brightness") / 100.0;
                    let ct = num(&v, "contrast") / 100.0;
                    let fb = |ch: &str| prim(&format!("feFunc{ch}"), " type=\"linear\"", &[("slope", n4(br))]);
                    let fc = |ch: &str| prim(&format!("feFunc{ch}"), " type=\"linear\"", &[("slope", n4(ct)), ("intercept", n4(0.5 - 0.5 * ct))]);
                    parts.push(format!("<feComponentTransfer in=\"{ss}\" result=\"{bo}\">{}{}{}</feComponentTransfer>", fb("R"), fb("G"), fb("B")));
                    parts.push(format!("<feComponentTransfer in=\"{bo}\" result=\"{bc}\">{}{}{}</feComponentTransfer>", fc("R"), fc("G"), fc("B")));
                    prev = bc;
                }
                "glow" => {
                    let (b, f, g, out) = (res(), res(), res(), res());
                    parts.push(prim("feGaussianBlur", &format!(" in=\"{prev}\" result=\"{b}\""), &[("stdDeviation", n4(num(&v, "size") / 2.0))]));
                    parts.push(format!("<feFlood flood-color=\"{color}\" flood-opacity=\"{}\" result=\"{f}\"/>", n4(alpha)));
                    parts.push(format!("<feComposite in=\"{f}\" in2=\"{b}\" operator=\"in\" result=\"{g}\"/>"));
                    // Strength over 1 stacks the glow, like the picture (the last copy fainter for the part past a whole number).
                    let mut nodes = String::new();
                    let mut left = num(&v, "strength");
                    while left > 0.0 {
                        if left >= 1.0 {
                            nodes += &format!("<feMergeNode in=\"{g}\"/>");
                        } else {
                            let part = res();
                            parts.push(format!("<feColorMatrix in=\"{g}\" type=\"matrix\" values=\"1 0 0 0 0 0 1 0 0 0 0 0 1 0 0 0 0 0 {} 0\" result=\"{part}\"/>", n4(left)));
                            nodes += &format!("<feMergeNode in=\"{part}\"/>");
                        }
                        left -= 1.0;
                    }
                    parts.push(format!("<feMerge result=\"{out}\">{nodes}<feMergeNode in=\"{prev}\"/></feMerge>"));
                    prev = out;
                }
                "outline" => {
                    let offs = outline_offsets_f64(num(&v, "width"));
                    let names: Vec<String> = offs.iter().map(|_| res()).collect();
                    for (i, o) in offs.iter().enumerate() {
                        parts.push(format!("<feOffset in=\"{prev}\" dx=\"{}\" dy=\"{}\" result=\"{}\"/>", n4(o[0]), n4(o[1]), names[i]));
                    }
                    let (ring, f, c, out) = (res(), res(), res(), res());
                    parts.push(format!("<feMerge result=\"{ring}\">{}</feMerge>", names.iter().map(|nm| format!("<feMergeNode in=\"{nm}\"/>")).collect::<String>()));
                    parts.push(format!("<feFlood flood-color=\"{color}\" flood-opacity=\"{}\" result=\"{f}\"/>", n4(alpha)));
                    parts.push(format!("<feComposite in=\"{f}\" in2=\"{ring}\" operator=\"in\" result=\"{c}\"/>"));
                    parts.push(format!("<feMerge result=\"{out}\"><feMergeNode in=\"{c}\"/><feMergeNode in=\"{prev}\"/></feMerge>"));
                    prev = out;
                }
                other => {
                    let label = info(other).map_or("An effect", |i| i.label);
                    self.note(match owner {
                        None => format!("{label} on a shape was left out: SVG has nothing like it."),
                        Some(name) => format!("{label} on \"{name}\" was left out: SVG has nothing like it."),
                    });
                }
            }
        }
        if parts.is_empty() {
            return String::new();
        }
        let id = self.uid("fx");
        // A region well past the stage, so blurs and shadows near the edge aren't cut off.
        defs.push(format!("<filter id=\"{id}\" filterUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" color-interpolation-filters=\"sRGB\">{}</filter>", num_to_string(-w), num_to_string(-h), num_to_string(w * 3.0), num_to_string(h * 3.0), parts.concat()));
        id
    }

    /// A shape with effects sits in a group with a filter (the same filters a layer's effects use), so the effect works on that shape alone.
    /// A shape's effects are never animated, and keep to the order they are in.
    pub(super) fn shape_with_effects(&mut self, sh: &Value, el: String) -> String {
        let fx = fl_doc::jv::list(sh, "effects");
        if el.is_empty() || fx.is_empty() || active_effects(fx, self.frame, false).is_empty() {
            return el;
        }
        let plain: Vec<Value> = fx
            .iter()
            .map(|e| {
                let mut e = e.clone();
                if let Some(o) = e.as_object_mut() {
                    o.remove("keys");
                }
                e
            })
            .collect();
        let mut defs = Vec::new();
        let id = self.effects_filter_into(&plain, None, &mut defs);
        if id.is_empty() {
            return el;
        }
        format!("<defs>{}</defs><g filter=\"url(#{id})\">{el}</g>", defs.concat())
    }
}
