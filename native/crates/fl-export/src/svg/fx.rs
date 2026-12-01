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

/// How the frames of the file are laid out in time, for settings that change (`attrs` in svg-look.ts): the number of frames, how long
/// the whole thing lasts and whether it loops. A still has one frame.
struct Timing {
    count: usize,
    duration: f64,
    looping: bool,
}

/// `<tag fixed name="value".../>`; a setting that changes over the frames gets an `<animate>` that switches on each frame's boundary.
fn prim(t: &Timing, tag: &str, fixed: &str, values: &[(&str, Vec<f64>)]) -> String {
    let mut attr = String::new();
    let mut anim = String::new();
    for (name, vs) in values {
        let sv: Vec<String> = vs.iter().map(|v| n4(*v)).collect();
        attr += &format!(" {name}=\"{}\"", esc(&sv[0]));
        if sv.iter().all(|v| *v == sv[0]) {
            continue;
        }
        let key_times: Vec<String> = (0..sv.len()).map(|i| n4(i as f64 / t.count as f64)).collect();
        anim += &format!("<animate attributeName=\"{name}\" values=\"{}\" keyTimes=\"{}\" calcMode=\"discrete\" dur=\"{}s\" {}/>", esc(&sv.join(";")), key_times.join(";"), n4(t.duration), if t.looping { "repeatCount=\"indefinite\"" } else { "fill=\"freeze\"" });
    }
    if anim.is_empty() { format!("<{tag}{fixed}{attr}/>") } else { format!("<{tag}{fixed}{attr}>{anim}</{tag}>") }
}

fn num1(v: &Map<String, Value>, k: &str) -> f64 {
    let x = n(v, k);
    if x.is_nan() { 0.0 } else { x }
}


impl Ctx<'_> {
    /// The effects as one SVG filter put in the definitions (its id), or "" when none of them do anything. `owner` names the thing they
    /// are on for the notes (None for one shape, which has no name to quote).
    pub(super) fn effects_filter(&mut self, effects: &[Value], owner: Option<&str>) -> String {
        let mut defs = std::mem::take(&mut self.defs);
        let id = self.effects_filter_into(effects, owner, &mut defs, true);
        self.defs = defs;
        id
    }

    /// The same, with the definitions going where the caller says (a shape keeps its own beside it). `over_frames`: lay settings that change out over the
    /// frames of a moving SVG (a shape's never change).
    pub(super) fn effects_filter_into(&mut self, effects: &[Value], owner: Option<&str>, defs: &mut Vec<String>, over_frames: bool) -> String {
        // The frames the file shows (a moving SVG shows every one of them) and how they are laid out in time.
        let (frames, t) = match self.anim.as_ref().filter(|_| over_frames) {
            Some(a) => (a.all_frames().iter().map(|f| *f as f64).collect::<Vec<f64>>(), Timing { count: a.all_frames().len(), duration: a.duration(), looping: a.looping() }),
            None => (vec![self.frame], Timing { count: 1, duration: 1.0, looping: false }),
        };
        let list: Vec<&Value> = effects.iter().filter(|e| e.get("on") != Some(&Value::Bool(false)) && info(s(e, "kind").unwrap_or("")).is_some_and(|_| !frames.iter().all(|f| is_noop(s(e, "kind").unwrap_or(""), &values_at(e, *f))))).collect();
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
            let vs: Vec<Map<String, Value>> = frames.iter().map(|f| values_at(e, *f)).collect();
            let v = &vs[0];
            let num = |k: &str| -> Vec<f64> { vs.iter().map(|m| num1(m, k)).collect() };
            let (color, alpha) = split_color(v.get("color").and_then(Value::as_str).unwrap_or("#000000"));
            match kind {
                "blur" => {
                    let out = res();
                    parts.push(prim(&t, "feGaussianBlur", &format!(" in=\"{prev}\" result=\"{out}\""), &[("stdDeviation", num("radius"))]));
                    prev = out;
                }
                "shadow" => {
                    let (b, o, f, c, out) = (res(), res(), res(), res(), res());
                    // Chromium's canvas drop-shadow(x y b) blurs with a sigma of b itself (measured), not the CSS spec's b / 2.
                    parts.push(prim(&t, "feGaussianBlur", &format!(" in=\"{prev}\" result=\"{b}\""), &[("stdDeviation", num("softness"))]));
                    parts.push(prim(&t, "feOffset", &format!(" in=\"{b}\" result=\"{o}\""), &[("dx", num("x")), ("dy", num("y"))]));
                    parts.push(prim(&t, "feFlood", &format!(" flood-color=\"{color}\" result=\"{f}\""), &[("flood-opacity", num("opacity").iter().map(|o| (o * alpha).min(1.0)).collect())]));
                    parts.push(format!("<feComposite in=\"{f}\" in2=\"{o}\" operator=\"in\" result=\"{c}\"/>"));
                    parts.push(format!("<feMerge result=\"{out}\"><feMergeNode in=\"{c}\"/><feMergeNode in=\"{prev}\"/></feMerge>"));
                    prev = out;
                }
                "adjust" => {
                    let (hh, ss, bo, bc) = (res(), res(), res(), res());
                    parts.push(prim(&t, "feColorMatrix", &format!(" in=\"{prev}\" type=\"hueRotate\" result=\"{hh}\""), &[("values", num("hue"))]));
                    parts.push(prim(&t, "feColorMatrix", &format!(" in=\"{hh}\" type=\"saturate\" result=\"{ss}\""), &[("values", num("saturation").iter().map(|x| x / 100.0).collect())]));
                    // Brightness then contrast, as the canvas filter does them (each clamps).
                    let br: Vec<f64> = num("brightness").iter().map(|x| x / 100.0).collect();
                    let ct: Vec<f64> = num("contrast").iter().map(|x| x / 100.0).collect();
                    let fb = |ch: &str| prim(&t, &format!("feFunc{ch}"), " type=\"linear\"", &[("slope", br.clone())]);
                    let fc = |ch: &str| prim(&t, &format!("feFunc{ch}"), " type=\"linear\"", &[("slope", ct.clone()), ("intercept", ct.iter().map(|c| 0.5 - 0.5 * c).collect())]);
                    parts.push(format!("<feComponentTransfer in=\"{ss}\" result=\"{bo}\">{}{}{}</feComponentTransfer>", fb("R"), fb("G"), fb("B")));
                    parts.push(format!("<feComponentTransfer in=\"{bo}\" result=\"{bc}\">{}{}{}</feComponentTransfer>", fc("R"), fc("G"), fc("B")));
                    prev = bc;
                }
                "glow" => {
                    let (b, f, g, out) = (res(), res(), res(), res());
                    parts.push(prim(&t, "feGaussianBlur", &format!(" in=\"{prev}\" result=\"{b}\""), &[("stdDeviation", num("size").iter().map(|x| x / 2.0).collect())]));
                    parts.push(format!("<feFlood flood-color=\"{color}\" flood-opacity=\"{}\" result=\"{f}\"/>", n4(alpha)));
                    parts.push(format!("<feComposite in=\"{f}\" in2=\"{b}\" operator=\"in\" result=\"{g}\"/>"));
                    // Strength over 1 stacks the glow, like the picture (the last copy fainter for the part past a whole number).
                    let mut nodes = String::new();
                    let mut left = num("strength")[0];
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
                    let offs = outline_offsets_f64(num("width")[0]);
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
        let id = self.effects_filter_into(&plain, None, &mut defs, false);
        if id.is_empty() {
            return el;
        }
        format!("<defs>{}</defs><g filter=\"url(#{id})\">{el}</g>", defs.concat())
    }
}
