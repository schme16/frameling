//! Text in SVG: it stays text, so it can be edited afterwards (`textToSvg` in `src/text/exports.ts`).

use fl_doc::jv::{f_or, s};
use fl_geom::js::{num_to_string, round};
use serde_json::Value;

use crate::anim::{active_animators, glyph_looks, is_animated};
use crate::draw::{posed_frame, prepared, text_matrix, Prepared};
use crate::fonts::family_css_plain;

fn n2(v: f64) -> String {
    num_to_string(round(v * 100.0) / 100.0)
}

fn esc(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A colour as an SVG fill and its alpha (an 8 digit hex carries it).
fn svg_color(c: &str) -> (String, f64) {
    if c.len() == 9 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit()) {
        return (c[..7].to_string(), u32::from_str_radix(&c[7..], 16).unwrap_or(255) as f64 / 255.0);
    }
    (c.to_string(), 1.0)
}

/// The group for a text shape, or an empty string when it has nothing to show.
pub fn text_to_svg(shape: &Value) -> String {
    text_to_svg_with(shape, &prepared(shape))
}

/// The same with the layout handed in (the tests give it Chromium's widths).
pub fn text_to_svg_with(shape: &Value, p: &Prepared) -> String {
    let text = s(shape, "text").unwrap_or("");
    let opacity = f_or(shape, "opacity", 1.0);
    if text.is_empty() || opacity <= 0.0 {
        return String::new();
    }
    let (l, style) = (&p.layout, &p.style);
    let m = text_matrix(shape);
    let (fill, alpha) = svg_color(s(shape, "color").unwrap_or("#000000"));
    let fam = esc(&family_css_plain(&style.font).replace('"', "'"));
    let weight = round(style.weight.clamp(100.0, 900.0));
    let attrs = format!(
        "font-family=\"{fam}\" font-size=\"{}\" font-weight=\"{}\"{} fill=\"{}\"",
        n2(style.size),
        num_to_string(weight),
        if style.italic { " font-style=\"italic\"" } else { "" },
        fill
    ) + &if style.stretch != 100.0 { format!(" font-stretch=\"{}%\"", n2(style.stretch)) } else { String::new() };
    // What a stretch with a look of its own says over the group's font (nothing for the text's own).
    let (specs, colours) = (style.specs(), style.colours());
    let own = |st: usize| -> String {
        let (a, b) = (&specs[0], &specs[st]);
        let mut out = String::new();
        if let Some(c) = &colours[st] {
            let (f, al) = svg_color(c);
            out.push_str(&format!(" fill=\"{f}\""));
            if al < 1.0 {
                out.push_str(&format!(" fill-opacity=\"{}\"", n2(al)));
            }
        }
        if a.font != b.font {
            out.push_str(&format!(" font-family=\"{}\"", esc(&family_css_plain(&b.font).replace('"', "'"))));
        }
        if a.size != b.size {
            out.push_str(&format!(" font-size=\"{}\"", n2(b.size)));
        }
        if a.weight != b.weight {
            out.push_str(&format!(" font-weight=\"{}\"", num_to_string(round(b.weight.clamp(100.0, 900.0)))));
        }
        if a.italic != b.italic {
            out.push_str(if b.italic { " font-style=\"italic\"" } else { " font-style=\"normal\"" });
        }
        if a.stretch != b.stretch {
            out.push_str(&format!(" font-stretch=\"{}%\"", n2(b.stretch)));
        }
        out
    };
    let mut parts: Vec<String> = Vec::new();
    let animated = is_animated(shape);
    let looks = if animated || style.on_path.is_some() { Some(glyph_looks(&active_animators(shape), l, posed_frame(shape))) } else { None };
    let look_tf = |cx: f64, cy: f64, lk: &crate::anim::PieceLook| {
        if lk.dx != 0.0 || lk.dy != 0.0 || lk.rotation != 0.0 || lk.scale != 1.0 {
            format!("translate({} {}) rotate({}) scale({}) translate({} {})", n2(cx + lk.dx), n2(cy + lk.dy), n2(lk.rotation), n2(lk.scale), n2(-cx), n2(-cy))
        } else {
            String::new()
        }
    };
    if style.on_path.is_some() {
        // Words on a curve: one text element per letter, turned and placed where the curve puts it (still real text, so it can be selected and read).
        for (i, gl) in l.glyphs.iter().enumerate() {
            if gl.letter < 0 {
                continue;
            }
            let place = format!("translate({} {}) rotate({})", n2(gl.x), n2(gl.y), n2(gl.rot.unwrap_or(0.0) * 180.0 / std::f64::consts::PI));
            if !animated {
                parts.push(format!("<text{} transform=\"{place}\">{}</text>", own(gl.style), esc(&gl.ch)));
                continue;
            }
            let g = looks.as_ref().unwrap()[i];
            if g.look.opacity <= 0.001 || g.look.scale == 0.0 {
                continue;
            }
            let tf = look_tf(g.cx, g.cy, &g.look);
            let tf = if tf.is_empty() { tf } else { format!("{tf} ") };
            let op = if g.look.opacity < 1.0 { format!(" opacity=\"{}\"", n2(g.look.opacity)) } else { String::new() };
            parts.push(format!("<text{}{op} transform=\"{tf}{place}\">{}</text>", own(gl.style), esc(&gl.ch)));
        }
    } else if !animated {
        let ls = if style.letter_spacing != 0.0 { format!(" letter-spacing=\"{}\"", n2(style.letter_spacing)) } else { String::new() };
        for (x, y, words, st) in crate::draw::stretches(l, style.parts.is_empty()) {
            parts.push(format!("<text x=\"{}\" y=\"{}\"{}{ls} xml:space=\"preserve\">{}</text>", n2(x), n2(y), own(st), esc(&words)));
        }
    } else {
        for (i, gl) in l.glyphs.iter().enumerate() {
            if gl.letter < 0 {
                continue;
            }
            let g = looks.as_ref().unwrap()[i];
            if g.look.opacity <= 0.001 || g.look.scale == 0.0 {
                continue;
            }
            let tf = look_tf(g.cx, g.cy, &g.look);
            let tf = if tf.is_empty() { tf } else { format!(" transform=\"{tf}\"") };
            let op = if g.look.opacity < 1.0 { format!(" opacity=\"{}\"", n2(g.look.opacity)) } else { String::new() };
            parts.push(format!("<text x=\"{}\" y=\"{}\"{}{op}{tf}>{}</text>", n2(gl.x), n2(gl.y), own(gl.style), esc(&gl.ch)));
        }
    }
    if parts.is_empty() {
        return String::new();
    }
    let op = opacity * alpha;
    let mat: Vec<String> = m.iter().map(|v| n2(*v)).collect();
    format!("<g transform=\"matrix({})\" {attrs}{}>{}</g>", mat.join(" "), if op < 1.0 { format!(" opacity=\"{}\"", n2(op)) } else { String::new() }, parts.concat())
}
