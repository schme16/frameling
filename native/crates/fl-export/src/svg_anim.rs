//! Animated SVG (`src/export/svg-anim.ts`): the whole animation in one SVG file that plays by itself in a browser, also inside an
//! `<img>` tag. Written with CSS `@keyframes`: every different picture a layer shows is written once and shown only on its frames
//! (visibility keyframes that switch exactly on frame boundaries); symbol copies moved by classic tweens are written once and moved
//! with transform keyframes, one per frame; the camera is a transform on each layer. How layers combine is the still SVG's (`svg.rs`).
//!
//! Effects are SVG filters whose settings that change are `<animate>`s switching on each frame (`svg/fx.rs`).

use crate::svg::{esc, layer_id, n2, n4, op, paint, tint_attr, tint_defs, Ctx};
use crate::trim_native::{native_trim, trim_span, NativeOptions};
use fl_doc::camera::{camera_view_at, layer_camera_matrix};
use fl_doc::folders::layer_tree;
use fl_doc::jv::{f, f_or, list, s, truthy};
use fl_doc::pose::pose_at;
use fl_doc::symbols::{is_instance, is_posed, symbol_content, symbol_frame};
use fl_format::load::Blobs;
use fl_geom::js::num_to_string;
use fl_render::composite::{build_plan_with, PStep};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Debug)]
pub struct AnimatedSvgOptions {
    /// Frames to include (inclusive).
    pub range: Option<(usize, usize)>,
    /// For each moment, which frame of the range (counted from its first) shows.
    pub order: Option<Vec<usize>>,
    pub scale: f64,
    pub transparent: bool,
    /// Play round and round (the default) or once and stop on the last frame.
    pub r#loop: bool,
}

impl Default for AnimatedSvgOptions {
    fn default() -> Self {
        AnimatedSvgOptions { range: None, order: None, scale: 1.0, transparent: false, r#loop: true }
    }
}

fn jr(x: f64) -> f64 {
    fl_geom::js::round(x)
}

fn pct(fr: usize, count: usize) -> String {
    format!("{}%", num_to_string(jr((fr as f64 / count as f64) * 1e6) / 1e4))
}

/// Frame runs `[start, end)` to visibility keyframes over `count` frames.
pub fn visibility_keyframes(runs: &[(usize, usize)], count: usize) -> String {
    let mut at: BTreeMap<usize, &str> = BTreeMap::new();
    at.insert(0, "hidden");
    for (a, b) in runs {
        at.insert(*a, "visible");
        if *b < count && !runs.iter().any(|(c, _)| c == b) {
            at.insert(*b, "hidden");
        }
    }
    let mut out: String = at.iter().map(|(f, v)| format!("{}{{visibility:{v}}}", pct(*f, count))).collect();
    out += &format!("100%{{visibility:{}}}", at.values().next_back().unwrap());
    out
}

fn runs_of(frames: &[usize]) -> Vec<(usize, usize)> {
    let mut sorted = frames.to_vec();
    sorted.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for fr in sorted {
        match out.last_mut() {
            Some(last) if last.1 == fr => last.1 = fr + 1,
            _ => out.push((fr, fr + 1)),
        }
    }
    out
}

fn mat_str(m: &[f64; 6]) -> String {
    format!("matrix({})", m.iter().map(|v| n4(*v)).collect::<Vec<_>>().join(","))
}

/// The state of the animation being written: the styles collected so far, and the moments.
#[derive(Debug)]
pub struct AnimState {
    count: usize,
    duration: f64,
    looping: bool,
    from: usize,
    to: usize,
    all_frames: Vec<usize>,
    views: Vec<Option<Value>>,
    pub(crate) styles: Vec<String>,
    n: usize,
}

impl AnimState {
    /// The document frame each moment shows, the length of the whole thing in seconds and whether it loops (what an animated effect is laid out by).
    pub(crate) fn all_frames(&self) -> &[usize] {
        &self.all_frames
    }
    pub(crate) fn duration(&self) -> f64 {
        self.duration
    }
    pub(crate) fn looping(&self) -> bool {
        self.looping
    }

    fn anim(&self, name: &str, timing: &str) -> String {
        format!("animation:{name} {}s {timing} {}", n4(self.duration), if self.looping { "infinite" } else { "1 forwards" })
    }

    /// A class that shows an element only on these moments (0-based, within the export).
    fn shown_on(&mut self, frames: &[usize]) -> String {
        if frames.len() >= self.count {
            return String::new();
        }
        let name = format!("v{}", self.n);
        self.n += 1;
        self.styles.push(format!("@keyframes {name}{{{}}}", visibility_keyframes(&runs_of(frames), self.count)));
        self.styles.push(format!(".{name}{{visibility:hidden;{}}}", self.anim(&name, "step-end")));
        name
    }

    /// A class that draws a line on by its dash: the line is written at a length of 1000 (pathLength), and each frame says how much
    /// of it shows and where it starts.
    fn dashing(&mut self, frames: &[usize], spans: &[(f64, f64)], closed: bool) -> String {
        let name = format!("d{}", self.n);
        self.n += 1;
        let val = |sp: &(f64, f64)| {
            let len = jr(sp.1 * 1e5) / 100.0;
            let gap = if closed { jr((1000.0 - len) * 100.0) / 100.0 } else { 3000.0 };
            format!("stroke-dasharray:{} {};stroke-dashoffset:{};", num_to_string(len), num_to_string(gap), num_to_string(jr(-sp.0 * 1e5) / 100.0))
        };
        let mut keys: Vec<String> = Vec::new();
        for (i, fr) in frames.iter().enumerate() {
            keys.push(format!("{}{{{}}}", pct(*fr, self.count), val(&spans[i])));
            if i == frames.len() - 1 {
                keys.push(format!("100%{{{}}}", val(&spans[i])));
            }
            if i == 0 && *fr > 0 {
                keys.insert(0, format!("0%{{{}}}", val(&spans[i])));
            }
        }
        self.styles.push(format!("@keyframes {name}{{{}}}", keys.concat()));
        self.styles.push(format!(".{name}{{{}{}}}", val(&spans[0]), self.anim(&name, "linear")));
        name
    }

    /// A class moving and fading an element through one matrix and opacity per frame. Returns the class and what stays on the element.
    fn moving(&mut self, frames: &[usize], mats: &[[f64; 6]], opacities: &[f64]) -> (String, String) {
        let same_m = mats.iter().all(|m| mat_str(m) == mat_str(&mats[0]));
        let same_o = opacities.iter().all(|o| op(*o) == op(opacities[0]));
        let still = (if same_m { format!(" transform=\"{}\"", mat_str(&mats[0]).replace(',', " ")) } else { String::new() }) + &(if same_o && opacities[0] < 1.0 { format!(" opacity=\"{}\"", op(opacities[0])) } else { String::new() });
        if same_m && same_o {
            return (String::new(), still);
        }
        let name = format!("m{}", self.n);
        self.n += 1;
        let mut keys: Vec<String> = Vec::new();
        for (i, fr) in frames.iter().enumerate() {
            let props = (if same_m { String::new() } else { format!("transform:{};", mat_str(&mats[i])) }) + &(if same_o { String::new() } else { format!("opacity:{};", op(opacities[i])) });
            keys.push(format!("{}{{{props}}}", pct(*fr, self.count)));
            if i == frames.len() - 1 {
                keys.push(format!("100%{{{props}}}"));
            }
            if i == 0 && *fr > 0 {
                keys.insert(0, format!("0%{{{props}}}"));
            }
        }
        self.styles.push(format!("@keyframes {name}{{{}}}", keys.concat()));
        self.styles.push(format!(".{name}{{{}}}", self.anim(&name, "linear")));
        let keep = if same_m { still } else if same_o && opacities[0] < 1.0 { format!(" opacity=\"{}\"", op(opacities[0])) } else { String::new() };
        (name, keep)
    }
}

fn cls(names: &[&str]) -> String {
    let c: Vec<&str> = names.iter().copied().filter(|n| !n.is_empty()).collect();
    if c.is_empty() { String::new() } else { format!(" class=\"{}\"", c.join(" ")) }
}

fn mats_of(d: &[Value]) -> Vec<[f64; 6]> {
    d.iter().map(|sh| {
        let m: Vec<f64> = list(&sh["posed"], "matrix").iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect();
        [m[0], m[1], m[2], m[3], m[4], m[5]]
    }).collect()
}

impl Ctx<'_> {
    fn astate(&mut self) -> &mut AnimState {
        self.anim.as_mut().expect("writing the moving SVG")
    }

    /// A line that only draws itself across these frames, as one line with a dash animation. False when it changes in any other way.
    fn trimmed_line(&mut self, shapes: &[&Value], frames: &[usize], parts: &mut Vec<String>) -> bool {
        let Some(run) = native_trim(shapes, NativeOptions { dash: false, no_fill: false, no_open_slide: false }) else { return false };
        let p0 = &list(&run.base, "paths")[0];
        let closed = truthy(p0.get("closed")) && list(p0, "points").len() > 2;
        let spans: Vec<Option<(f64, f64)>> = run.trims.iter().map(|t| trim_span(t.as_ref(), closed)).collect();
        let mut shown = Vec::new();
        let mut kept = Vec::new();
        for (i, sp) in spans.iter().enumerate() {
            if let Some(sp) = sp {
                shown.push(frames[i]);
                kept.push(*sp);
            }
        }
        if shown.is_empty() {
            return true;
        }
        let dash = self.astate().dashing(&shown, &kept, closed);
        let svg = self.shape_to_svg(&run.base).replacen("<path ", &format!("<path pathLength=\"1000\" class=\"{dash}\" "), 1);
        let v = self.astate().shown_on(&shown);
        parts.push(format!("<g{}>{svg}</g>", cls(&[&v])));
        true
    }

    /// A posed instance's content at its posed frame.
    fn instance_content(&mut self, inst: &Value) -> String {
        // A symbol whose layers have looks of their own is composed inside its group at the frame it is posed at, the way the still SVG does it.
        if let Some(look) = inst["posed"].get("look").filter(|l| !l.is_null()) {
            let anim = self.anim.take();
            let was = std::mem::replace(&mut self.composing, true);
            let looked = self.compose_symbol(look);
            self.composing = was;
            self.anim = anim;
            if let Some(l) = looked {
                return l;
            }
        }
        let mut parts: Vec<String> = Vec::new();
        for l in list(&inst["posed"], "layers") {
            let drawing = &l["drawing"];
            let inner: Vec<String> = if s(drawing, "kind") == Some("vector") { list(drawing, "shapes").iter().map(|x| self.shape_to_svg(x)).filter(|x| !x.is_empty()).collect() } else { vec![] };
            if inner.is_empty() && s(drawing, "kind") != Some("vector") {
                // Pixel art inside a symbol: written through the still-SVG instance writer.
                let mut solo = inst.clone();
                if let Value::Object(m) = &mut solo {
                    m.insert("opacity".into(), fl_doc::jv::num(1.0));
                    m.insert("posed".into(), serde_json::json!({"matrix": [1, 0, 0, 1, 0, 0], "layers": [l]}));
                }
                let whole = self.shape_to_svg(&solo);
                if !whole.is_empty() {
                    parts.push(whole);
                }
                continue;
            }
            if !inner.is_empty() {
                let lo = f_or(l, "opacity", 1.0);
                parts.push(if lo < 1.0 { format!("<g opacity=\"{}\">{}</g>", op(lo), inner.concat()) } else { inner.concat() });
            }
        }
        parts.concat()
    }

    /// One key of a layer over its moments.
    fn cel_svg(&mut self, layer: &Value, cel: &Value, frames: &[usize], doc_frames: &[usize]) -> Vec<String> {
        let doc = self.doc;
        let kinds = fl_particles::kind::kinds();
        let drawings: Vec<Option<Value>> = doc_frames.iter().map(|fr| pose_at(&kinds, doc, layer, *fr as f64, 0).map(|d| d.into_owned())).collect();
        let mut out: Vec<String> = Vec::new();
        // Frames that show the very same picture share one copy of it.
        let mut by_drawing: Vec<(Value, Vec<usize>)> = Vec::new();
        for (i, d) in drawings.iter().enumerate() {
            if let Some(d) = d {
                match by_drawing.iter_mut().find(|(x, _)| x == d) {
                    Some(g) => g.1.push(frames[i]),
                    None => by_drawing.push((d.clone(), vec![frames[i]])),
                }
            }
        }
        let tween_kind = cel.get("tween").and_then(|t| s(t, "kind")).unwrap_or("classic");
        if by_drawing.len() == 1 || s(layer, "kind") != Some("vector") || tween_kind == "shape" {
            for (d, fs) in &by_drawing {
                let at = doc_frames[frames.iter().position(|x| *x == fs[0]).unwrap_or(0)];
                let inner = self.drawing_to_svg(layer, d, at as f64);
                if !inner.is_empty() {
                    let v = self.astate().shown_on(fs);
                    out.push(format!("<g{}>{}</g>", cls(&[&v]), inner.join("")));
                }
            }
            return out;
        }
        // Moving symbol copies: plain shapes stay put, each copy is one group moved by keyframes.
        let first = drawings[0].as_ref();
        let same_count = first.is_some_and(|fd| s(fd, "kind") == Some("vector") && drawings.iter().all(|d| d.as_ref().is_some_and(|d| s(d, "kind") == Some("vector") && list(d, "shapes").len() == list(fd, "shapes").len())));
        if !same_count {
            for (d, fs) in &by_drawing {
                let at = doc_frames[frames.iter().position(|x| *x == fs[0]).unwrap_or(0)];
                let inner = self.drawing_to_svg(layer, d, at as f64).join("");
                let v = self.astate().shown_on(fs);
                out.push(format!("<g{}>{inner}</g>", cls(&[&v])));
            }
            return out;
        }
        let first = first.unwrap();
        let mut parts: Vec<String> = Vec::new();
        for (k, s0) in list(first, "shapes").iter().enumerate() {
            if !is_instance(s0) {
                let all: Vec<&Value> = drawings.iter().map(|d| &list(d.as_ref().unwrap(), "shapes")[k]).collect();
                if all.iter().all(|x| *x == s0) {
                    parts.push(self.shape_to_svg(s0));
                } else if self.trimmed_line(&all, frames, &mut parts) {
                } else {
                    for (i, sh) in all.iter().enumerate() {
                        let v = self.astate().shown_on(&[frames[i]]);
                        let svg = self.shape_to_svg(sh);
                        parts.push(format!("<g{}>{svg}</g>", cls(&[&v])));
                    }
                }
                continue;
            }
            let insts: Vec<Value> = drawings.iter().map(|d| list(d.as_ref().unwrap(), "shapes")[k].clone()).filter(is_posed).collect();
            if insts.len() != drawings.len() {
                continue;
            }
            let (mc, mstill) = self.astate().moving(frames, &mats_of(&insts), &insts.iter().map(|x| f(x, "opacity")).collect::<Vec<_>>());
            // Its own animation: each different inner picture once, shown on its frames.
            let c = symbol_content(doc, s(s0, "symbolId").unwrap_or(""));
            let mut by_inner: Vec<(f64, Vec<usize>)> = Vec::new();
            for (i, inst) in insts.iter().enumerate() {
                let fr = match &c {
                    Some(c) => symbol_frame(inst, doc_frames[i] as f64 - f(cel, "start"), c.length),
                    None => 0.0,
                };
                match by_inner.iter_mut().find(|(x, _)| *x == fr) {
                    Some(g) => g.1.push(i),
                    None => by_inner.push((fr, vec![i])),
                }
            }
            let mut inner: Vec<String> = Vec::new();
            for (_, idx) in &by_inner {
                let body = self.instance_content(&insts[idx[0]]);
                if body.is_empty() {
                    continue;
                }
                if by_inner.len() == 1 {
                    inner.push(body);
                } else {
                    let v = self.astate().shown_on(&idx.iter().map(|i| frames[*i]).collect::<Vec<_>>());
                    inner.push(format!("<g{}>{body}</g>", cls(&[&v])));
                }
            }
            if !inner.is_empty() {
                parts.push(format!("<g{}{}{}>{}</g>", cls(&[&mc]), mstill, tint_attr(s0.get("tint")), inner.join("")));
            }
        }
        let v = self.astate().shown_on(frames);
        out.push(format!("<g{}>{}</g>", cls(&[&v]), parts.join("")));
        out
    }

    /// A layer's content over the whole animation (its cels, and the camera's move).
    pub(crate) fn anim_body(&mut self, layer: &Value) -> String {
        let (from, to, count) = {
            let a = self.anim.as_ref().unwrap();
            (a.from, a.to, a.count)
        };
        let all_frames = self.anim.as_ref().unwrap().all_frames.clone();
        let ordered = true;
        let mut parts: Vec<String> = Vec::new();
        for cel in list(layer, "cels") {
            let (start, len) = (f(cel, "start") as usize, f(cel, "length") as usize);
            let a = from.max(start);
            let b = to.min((start + len).saturating_sub(1));
            if a > b || start + len == 0 {
                continue;
            }
            let moments: Vec<usize> = if ordered {
                all_frames.iter().enumerate().filter(|(_, fr)| **fr >= a && **fr <= b).map(|(i, _)| i).collect()
            } else {
                (a..=b).map(|fr| fr - from).collect()
            };
            if moments.is_empty() {
                continue;
            }
            let docs: Vec<usize> = moments.iter().map(|i| all_frames[*i]).collect();
            parts.extend(self.cel_svg(layer, cel, &moments, &docs));
        }
        if parts.is_empty() {
            return String::new();
        }
        let mut ids = std::mem::take(&mut self.ids);
        let id = layer_id(s(layer, "name").unwrap_or(""), &mut ids, "layer");
        self.ids = ids;
        let mut g = format!("<g id=\"{}\"{}>\n{}\n</g>", esc(&id), if s(layer, "kind") != Some("vector") { " shape-rendering=\"crispEdges\"" } else { "" }, parts.join("\n"));
        let doc = self.doc;
        let views = self.anim.as_ref().unwrap().views.clone();
        let mats: Vec<[f64; 6]> = views.iter().map(|v| layer_camera_matrix(doc, layer, v.as_ref()).unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])).collect();
        if mats.iter().any(|m| mat_str(m) != "matrix(1,0,0,1,0,0)") {
            let (c, still) = self.astate().moving(&(0..count).collect::<Vec<_>>(), &mats, &vec![1.0; mats.len()]);
            g = format!("<g{}{}>\n{g}\n</g>", cls(&[&c]), still);
        }
        g
    }
}

/// The whole animation as one animated SVG, and plain words about anything SVG couldn't keep.
pub fn animated_svg_export(doc: &Value, blobs: &Blobs, opts: &AnimatedSvgOptions) -> crate::svg::SvgOut {
    let length = f(doc, "length") as usize;
    let from = opts.range.map_or(0, |r| r.0);
    let to = opts.range.map_or(length - 1, |r| r.1.min(length - 1));
    let order = opts.order.as_ref().filter(|o| !o.is_empty() && o.iter().all(|p| *p <= to - from));
    let count = order.map_or(to - from + 1, |o| o.len());
    let fps = f(doc, "fps");
    let (dw, dh) = (f_or(doc, "width", 1.0), f_or(doc, "height", 1.0));
    let w = jr(dw * opts.scale).max(1.0);
    let h = jr(dh * opts.scale).max(1.0);
    let all_frames: Vec<usize> = (0..count).map(|i| from + order.map_or(i, |o| o[i])).collect();
    let views: Vec<Option<Value>> = all_frames.iter().map(|fr| camera_view_at(doc, *fr as f64)).collect();
    let state = AnimState { count, duration: count as f64 / fps, looping: opts.r#loop, from, to, all_frames, views, styles: Vec::new(), n: 0 };
    let mut cx = Ctx { doc, blobs, frame: from as f64, kinds: fl_particles::kind::kinds(), defs: Vec::new(), notes: Vec::new(), ids: HashSet::new(), uid_n: 0, view: None, anim: Some(state), shared: Some(crate::svg::Shared::default()), composing: false, sym: None };
    let tree = layer_tree(doc);
    let include = |l: &Value| truthy(l.get("visible")) && !truthy(l.get("reference")) && s(l, "kind") != Some("camera");
    let steps = build_plan_with(&tree, &include, false);
    let out = cx.level(&steps);
    let content = if steps.iter().any(|st| matches!(st, PStep::Mask(_))) { format!("<g style=\"isolation:isolate\">{out}</g>") } else { out };
    let mut lines: Vec<String> = Vec::new();
    if let Some(bg) = doc.get("background").and_then(Value::as_str).filter(|b| !b.is_empty()) {
        if !opts.transparent {
            lines.push(format!("<rect width=\"{}\" height=\"{}\"{}/>", n2(dw), n2(dh), paint("fill", bg, 1.0)));
        }
    }
    if !content.is_empty() {
        lines.push(content.clone());
    }
    let styles = cx.anim.take().map(|a| a.styles).unwrap_or_default();
    let style = if styles.is_empty() { String::new() } else { format!("<style>\n{}\n</style>\n", styles.join("\n")) };
    let mut defs = cx.defs.clone();
    defs.extend(cx.shared.as_ref().map(crate::svg::Shared::defs).unwrap_or_default());
    let joined = format!("{content}{}", defs.join(""));
    defs.extend(tint_defs(&joined));
    let defs_block = if defs.is_empty() { String::new() } else { format!("<defs>\n{}\n</defs>\n", defs.join("\n")) };
    let inkscape = if content.contains("inkscape:label=") { " xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\"" } else { "" };
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\"{inkscape} width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\" style=\"isolation:isolate\">\n{style}{defs_block}{}\n</svg>\n", num_to_string(w), num_to_string(h), n2(dw), n2(dh), lines.join("\n"));
    crate::svg::SvgOut { svg, notes: cx.notes }
}
