//! What the Colours panel draws: the two boxes with their corner buttons, the row of kinds, the picker's square and strips, and the
//! swatches. Sizes and colours are `canvas.css`'s (`.cv-wells`, `.cv-kind`, `.cv-sv`, `.cv-hue`, `.cp-alpha`, `.cv-swatch`).

use crate::app::shell::tip::TipExt;
use super::Act;
use crate::app::shell::pointer::PointerExt;
use crate::app::controls::{paint_checker, paint_chip, Skin};
use crate::app::shell::icons::Icons;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, with_alpha};
use egui::epaint::{Mesh, Vertex};
use egui::{pos2, vec2, Color32, CornerRadius, Id, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use fl_doc::colour::{self as c, Hsv};
use serde_json::Value;

fn rad(s: Skin) -> CornerRadius {
    CornerRadius::same(s.look.metrics().radius_small.round() as u8)
}

fn rgba(hex: &str) -> [u8; 4] {
    c::parse_hex(hex).unwrap_or([0, 0, 0, 255])
}

fn col(hex: &str) -> Color32 {
    let a = rgba(hex);
    Color32::from_rgba_unmultiplied(a[0], a[1], a[2], a[3])
}

fn solid(hex: &str) -> Color32 {
    let a = rgba(hex);
    Color32::from_rgb(a[0], a[1], a[2])
}

/// Paints the panel's colour over the four corners of a box, so a gradient drawn in it has round corners. A fan from each corner to the
/// arc, which covers just the bit outside the curve.
fn round_corners(p: &Painter, r: Rect, radius: f32, bg: Color32) {
    if radius <= 0.5 {
        return;
    }
    let steps = 8;
    for (corner, cx, cy, a0) in [(r.left_top(), r.left() + radius, r.top() + radius, 180.0f32), (r.right_top(), r.right() - radius, r.top() + radius, 270.0), (r.right_bottom(), r.right() - radius, r.bottom() - radius, 0.0), (r.left_bottom(), r.left() + radius, r.bottom() - radius, 90.0)] {
        let mut m = Mesh::default();
        m.vertices.push(Vertex { pos: corner, uv: egui::epaint::WHITE_UV, color: bg });
        for i in 0..=steps {
            let a = (a0 + 90.0 * i as f32 / steps as f32).to_radians();
            m.vertices.push(Vertex { pos: pos2(cx + radius * a.cos(), cy + radius * a.sin()), uv: egui::epaint::WHITE_UV, color: bg });
        }
        for i in 1..=steps {
            m.indices.extend_from_slice(&[0, i as u32, i as u32 + 1]);
        }
        p.add(Shape::mesh(m));
    }
}

fn quad(r: Rect, tl: Color32, tr: Color32, br: Color32, bl: Color32) -> Mesh {
    let mut m = Mesh::default();
    for (pos, color) in [(r.left_top(), tl), (r.right_top(), tr), (r.right_bottom(), br), (r.left_bottom(), bl)] {
        m.vertices.push(Vertex { pos, uv: egui::epaint::WHITE_UV, color });
    }
    m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    m
}

// ---------------------------------------------------------------- the boxes

#[allow(clippy::too_many_arguments)]
pub fn wells(ui: &mut Ui, s: Skin, stack: Rect, fill: Option<&str>, stroke: Option<&str>, well: &str, acts: &mut Vec<Act>, icons: &mut Icons) {
    let fill_r = Rect::from_min_size(stack.min, vec2(38.0, 38.0));
    let stroke_r = Rect::from_min_size(stack.min + vec2(20.0, 20.0), vec2(38.0, 38.0));
    let order = if well == "fill" { [("stroke", stroke_r), ("fill", fill_r)] } else { [("fill", fill_r), ("stroke", stroke_r)] };
    let front_none = if well == "fill" { fill.is_none() } else { stroke.is_none() };
    for (which, r) in order {
        let front = which == well;
        let colour = if which == "fill" { fill } else { stroke };
        let resp = ui.interact(r, Id::unique(("well", which)), Sense::click()).hand();
        if resp.clicked() {
            acts.push(Act::Well(if which == "fill" { "fill" } else { "stroke" }));
        }
        let name = if which == "fill" { "Fill colour" } else { "Stroke colour" };
        let words = colour.unwrap_or("none");
        resp.tip(if front { format!("{name}: {words}. This is the one the picker and swatches change. X switches to the other.") } else { format!("{name}: {words}. Click to change this one instead (X switches).") });
        let r = if front { Rect::from_center_size(r.center(), r.size() * 1.05) } else { r };
        let p = ui.painter().clone();
        if front {
            // A little shadow, then the bold ring of the chosen colour with a gap inside it.
            for (grow, a) in [(4.0, 0.06), (3.0, 0.08), (2.0, 0.10)] {
                p.rect_filled(r.translate(vec2(0.0, 3.0)).expand(grow - 2.0), rad(s), Color32::from_black_alpha((255.0 * a) as u8));
            }
            p.rect_stroke(r.expand(2.0 + 1.5), CornerRadius::same(rad(s).nw + 3), Stroke::new(3.0, s.pal.chosen_bg), StrokeKind::Middle);
        }
        let edge = Stroke::new(1.0, with_alpha(s.pal.text, 0.25));
        // The box in front with nothing on it is see-through, so what is behind it is cut away where they overlap.
        if which == "stroke" && !front && front_none {
            // Drawn in full; the hole is made when the front box is painted.
        }
        match (which, colour) {
            (_, None) => {
                if which == "stroke" {
                    p.rect_filled(r, rad(s), s.pal.panel);
                }
                p.rect_stroke(r, rad(s), edge, StrokeKind::Inside);
                let slash = [pos2(r.left() + 2.0, r.bottom() - 2.0), pos2(r.right() - 2.0, r.top() + 2.0)];
                p.with_clip_rect(r).line_segment(slash, Stroke::new(3.0, s.pal.danger));
            }
            ("fill", Some(hex)) => {
                paint_chip(&p, r, rad(s), rgba(hex), s.pal);
                p.rect_stroke(r, rad(s), edge, StrokeKind::Inside);
            }
            (_, Some(hex)) => {
                // The stroke box is a ring: its colour round the edge, the panel showing through the middle.
                p.rect_filled(r, rad(s), s.pal.panel);
                paint_chip(&p.with_clip_rect(r), r, rad(s), rgba(hex), s.pal);
                p.rect_filled(r.shrink(9.0), CornerRadius::same(rad(s).nw.saturating_sub(2)), s.pal.panel);
                p.rect_stroke(r.shrink(9.0), CornerRadius::same(rad(s).nw.saturating_sub(2)), edge, StrokeKind::Inside);
                p.rect_stroke(r, rad(s), edge, StrokeKind::Inside);
            }
        }
    }
    // The corner buttons: swap at the top right, the default pair at the bottom left.
    let swap = Rect::from_min_size(pos2(stack.right() - 17.0, stack.top() - 9.0), vec2(26.0, 26.0));
    let dflt = Rect::from_min_size(pos2(stack.left() - 9.0, stack.bottom() - 17.0), vec2(26.0, 26.0));
    for (r, id, tip, is_swap) in [(swap, "swap", "Swap fill and stroke (Shift+X)", true), (dflt, "default", "Default colours: the theme's fill and a black stroke (Shift+D)", false)] {
        let resp = ui.interact(r, Id::unique(("well-corner", id)), Sense::click()).hand();
        if resp.hovered() {
            ui.painter().rect_filled(r, rad(s), s.pal.hover_bg);
        }
        if resp.clicked() {
            acts.push(if is_swap { Act::Swap } else { Act::Reset });
        }
        resp.tip(tip);
        let p = ui.painter();
        if is_swap {
            swap_arrow(p, r.center(), 16.0, s.pal.text);
        } else {
            let o = r.center() - vec2(8.5, 8.5);
            let line = Stroke::new(1.0, with_alpha(s.pal.text, 0.55));
            p.rect_filled(Rect::from_min_size(o + vec2(1.0, 1.0), vec2(10.0, 10.0)), 2.0, Color32::WHITE);
            p.rect_stroke(Rect::from_min_size(o + vec2(1.0, 1.0), vec2(10.0, 10.0)), 2.0, line, StrokeKind::Inside);
            p.rect_filled(Rect::from_min_size(o + vec2(6.0, 6.0), vec2(10.0, 10.0)), 2.0, Color32::BLACK);
            p.rect_stroke(Rect::from_min_size(o + vec2(6.0, 6.0), vec2(10.0, 10.0)), 2.0, line, StrokeKind::Inside);
        }
    }
    let _ = icons;
}

/// A curved arrow with a head at each end (`SwapArrow`).
fn swap_arrow(p: &Painter, centre: Pos2, size: f32, color: Color32) {
    let k = size / 14.0;
    let o = centre - vec2(size / 2.0, size / 2.0);
    let at = |x: f32, y: f32| o + vec2(x * k, y * k);
    let st = Stroke::new(1.6 * k, color);
    let mut pts = vec![at(4.0, 3.5), at(7.5, 3.5)];
    // The quarter circle from (7.5, 3.5) round to (11, 7).
    for i in 1..=6 {
        let a = (-90.0 + 90.0 * i as f32 / 6.0).to_radians();
        pts.push(at(7.5 + 3.5 * a.cos(), 7.0 + 3.5 * a.sin()));
    }
    pts.push(at(11.0, 10.5));
    p.add(Shape::line(pts, st));
    p.add(Shape::line(vec![at(6.0, 1.5), at(3.5, 3.5), at(6.0, 5.5)], st));
    p.add(Shape::line(vec![at(9.0, 8.5), at(11.0, 11.0), at(13.0, 8.5)], st));
}

// ---------------------------------------------------------------- what the box is made of

const KINDS: [(&str, &str, &str); 6] = [
    ("none", "None", "No colour: the fill or outline is left off"),
    ("solid", "Solid", "One colour"),
    ("linear", "Linear", "Colours blending along a straight line (linear gradient)"),
    ("radial", "Radial", "Colours blending out from the middle in a circle (radial gradient)"),
    ("angular", "Angular", "Colours sweeping round the middle like a colour wheel or a pie (angular, or conic, gradient)"),
    ("diamond", "Diamond", "Colours stepping out from the middle in a square turned on its corner (diamond gradient)"),
];

pub fn kinds(ui: &mut Ui, s: Skin, colour: &str, none: bool, kind: &str, pixel_wells: bool, acts: &mut Vec<Act>) {
    let w = ui.available_width();
    let cols = c::tile_columns(w as f64, KINDS.len());
    let gap = 4.0;
    let tile_w = (w - gap * (cols as f32 - 1.0)) / cols as f32;
    let tile_h = 50.0;
    let rows = KINDS.len().div_ceil(cols);
    let (area, _) = ui.allocate_exact_size(vec2(w, rows as f32 * tile_h + (rows as f32 - 1.0) * gap), Sense::hover());
    let base = c::solid_of(colour);
    let base = if c::alpha_byte(colour) < 255 { colour.to_string() } else { base };
    for (i, (id, label, tip)) in KINDS.iter().enumerate() {
        let (cx, cy) = (i % cols, i / cols);
        let r = Rect::from_min_size(area.min + vec2(cx as f32 * (tile_w + gap), cy as f32 * (tile_h + gap)), vec2(tile_w, tile_h));
        // Gradients are for the colour boxes; the Pixel workspace's Paint and Back wells are plain.
        let enabled = !pixel_wells || matches!(*id, "none" | "solid");
        let on = if *id == "none" { none } else { !none && *id == kind };
        let resp = ui.interact(r, Id::unique(("kind", *id)), if enabled { Sense::click() } else { Sense::hover() });
        if enabled {
            crate::app::shell::pointer::hand(&resp);
        }
        let p = ui.painter().clone();
        let fade = if enabled { 1.0 } else { 0.5 };
        p.rect_filled(r, rad(s), if resp.hovered() && enabled { s.pal.hover_bg } else { s.pal.panel_2 });
        p.rect_stroke(r, rad(s), Stroke::new(1.0, if on { s.pal.chosen_bg } else { s.pal.line_soft }), StrokeKind::Inside);
        if on {
            p.rect_stroke(r.shrink(1.0), rad(s), Stroke::new(1.0, s.pal.chosen_bg), StrokeKind::Inside);
        }
        let pic = Rect::from_center_size(pos2(r.center().x, r.top() + 5.0 + 11.0), vec2((r.width() - 8.0).min(34.0), 22.0));
        kind_picture(&p, s, pic, id, &base, fade);
        let g = layout(&p, label, font(s.look, 700, 10.0), with_alpha(if on || resp.hovered() { s.pal.text } else { s.pal.muted }, fade));
        p.galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - 4.0 - g.size().y), g, Color32::PLACEHOLDER);
        let tip = if enabled { tip.to_string() } else { format!("{tip}. The Paint and Back wells are plain colours; gradients are for the Fill and Stroke boxes.") };
        let resp = resp.tip(tip);
        if enabled && resp.clicked() {
            if *id == "none" {
                acts.push(Act::None);
            } else if *id == "solid" && none {
                // Solid on a box that has nothing: give it the colour in the picker.
                acts.push(Act::Solid(colour.to_string()));
            } else {
                acts.push(Act::Kind(match *id {
                    "linear" => "linear",
                    "radial" => "radial",
                    "angular" => "angular",
                    "diamond" => "diamond",
                    _ => "solid",
                }));
            }
        }
    }
}

fn kind_picture(p: &Painter, s: Skin, r: Rect, id: &str, base: &str, fade: f32) {
    let line = Stroke::new(1.0, Color32::from_black_alpha(77));
    let (white, c1) = (with_alpha(Color32::WHITE, fade), with_alpha(col(base), fade));
    match id {
        "none" => {
            p.rect_filled(r, 4.0, with_alpha(s.pal.raised, fade));
            p.with_clip_rect(r).line_segment([pos2(r.left(), r.bottom()), pos2(r.right(), r.top())], Stroke::new(3.0, with_alpha(s.pal.danger, fade)));
        }
        "solid" => {
            paint_chip(p, r, CornerRadius::same(4), rgba(base), s.pal);
        }
        "linear" => {
            p.add(Shape::mesh(quad(r, white, c1, c1, white)));
        }
        _ => {
            // Radial, angular and diamond: white in the middle (or at the start) blending out to the colour.
            let centre = r.center();
            let mut m = Mesh::default();
            m.vertices.push(Vertex { pos: centre, uv: egui::epaint::WHITE_UV, color: if id == "angular" { c1 } else { white } });
            let n = 24;
            for i in 0..=n {
                let t = i as f32 / n as f32;
                let a = t * std::f32::consts::TAU;
                let (dx, dy) = (a.cos(), a.sin());
                let k = if id == "diamond" { 1.0 / (dx.abs() / (r.width() / 2.0) + dy.abs() / (r.height() / 2.0)) } else { 1.0 / ((dx / (r.width() / 2.0)).powi(2) + (dy / (r.height() / 2.0)).powi(2)).sqrt() };
                let color = if id == "angular" { Color32::from_rgba_premultiplied(lerp_u8(white.r(), c1.r(), t), lerp_u8(white.g(), c1.g(), t), lerp_u8(white.b(), c1.b(), t), 255) } else { c1 };
                m.vertices.push(Vertex { pos: pos2(centre.x + dx * k, centre.y + dy * k), uv: egui::epaint::WHITE_UV, color });
            }
            for i in 1..=n {
                m.indices.extend_from_slice(&[0, i as u32, i as u32 + 1]);
            }
            p.with_clip_rect(r).add(Shape::mesh(m));
            round_corners(p, r, 4.0, s.pal.panel_2);
        }
    }
    if id != "none" {
        p.rect_stroke(r, 4.0, line, StrokeKind::Inside);
    } else {
        p.rect_stroke(r, 4.0, line, StrokeKind::Inside);
    }
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).round() as u8
}

// ---------------------------------------------------------------- the picker

pub fn square(ui: &mut Ui, s: Skin, r: Rect, hsv: Hsv) {
    let p = ui.painter().clone();
    let pure = solid(&c::hsv_to_hex(Hsv { h: hsv.h, s: 1.0, v: 1.0 }));
    p.add(Shape::mesh(quad(r, Color32::WHITE, pure, pure, Color32::WHITE)));
    p.add(Shape::mesh(quad(r, Color32::TRANSPARENT, Color32::TRANSPARENT, Color32::BLACK, Color32::BLACK)));
    round_corners(&p, r, s.look.metrics().radius_small, s.pal.panel);
    let at = pos2(r.left() + hsv.s as f32 * r.width(), r.top() + (1.0 - hsv.v as f32) * r.height());
    knob(&p.with_clip_rect(r.expand(9.0)), at, solid(&c::hsv_to_hex(hsv)));
}

fn knob(p: &Painter, at: Pos2, fill: Color32) {
    p.circle_filled(at + vec2(0.0, 1.0), 9.0, Color32::from_black_alpha(60));
    p.circle_filled(at, 9.0, Color32::from_black_alpha(128));
    p.circle_filled(at, 8.0, Color32::WHITE);
    p.circle_filled(at, 6.0, fill);
}

pub fn hue_strip(ui: &mut Ui, s: Skin, r: Rect, hsv: Hsv) {
    let p = ui.painter().clone();
    let stops = [(0.0, "#ff0000"), (1.0 / 6.0, "#ffff00"), (2.0 / 6.0, "#00ff00"), (3.0 / 6.0, "#00ffff"), (4.0 / 6.0, "#0000ff"), (5.0 / 6.0, "#ff00ff"), (1.0, "#ff0000")];
    for w in stops.windows(2) {
        let (a, b) = (r.left() + w[0].0 * r.width(), r.left() + w[1].0 * r.width());
        let (ca, cb) = (solid(w[0].1), solid(w[1].1));
        p.add(Shape::mesh(quad(Rect::from_min_max(pos2(a, r.top()), pos2(b, r.bottom())), ca, cb, cb, ca)));
    }
    round_corners(&p, r, r.height() / 2.0, s.pal.panel);
    let at = pos2(r.left() + (hsv.h / 360.0) as f32 * r.width(), r.center().y);
    knob(&p, at, solid(&c::hsv_to_hex(Hsv { h: hsv.h, s: 1.0, v: 1.0 })));
}

pub fn opacity_strip(ui: &mut Ui, s: Skin, r: Rect, colour: &str) {
    let p = ui.painter().clone();
    paint_checker(&p, r, CornerRadius::ZERO, s.pal);
    let sol = solid(colour);
    p.add(Shape::mesh(quad(r, Color32::TRANSPARENT, sol, sol, Color32::TRANSPARENT)));
    round_corners(&p, r, r.height() / 2.0, s.pal.panel);
    p.rect_stroke(r, r.height() / 2.0, Stroke::new(1.0, with_alpha(s.pal.text, 0.25)), StrokeKind::Inside);
    let pct = c::alpha_percent(colour) as f32 / 100.0;
    let at = pos2(r.left() + pct * r.width(), r.center().y);
    knob(&p, at, solid(colour));
}

// ---------------------------------------------------------------- swatches

const SW: f32 = 26.0;
const SW_GAP: f32 = 6.0;

fn grid_slots(w: f32, n: usize) -> (usize, usize) {
    let per = (((w + SW_GAP) / (SW + SW_GAP)).floor() as usize).max(1);
    (per, n.div_ceil(per).max(1))
}

pub fn swatch_grid(ui: &mut Ui, s: Skin, swatches: &[Value], colour: &str, has: bool, acts: &mut Vec<Act>, open_menu: &mut Option<(String, Pos2)>) {
    let w = ui.available_width();
    let total = swatches.len() + 1;
    let (per, rows) = grid_slots(w, total);
    let (area, _) = ui.allocate_exact_size(vec2(w, rows as f32 * SW + (rows as f32 - 1.0) * SW_GAP), Sense::hover());
    for i in 0..total {
        let r = Rect::from_min_size(area.min + vec2((i % per) as f32 * (SW + SW_GAP), (i / per) as f32 * (SW + SW_GAP)), vec2(SW, SW));
        if i < swatches.len() {
            let sw = &swatches[i];
            let (hex, name, id) = (sw.get("color").and_then(Value::as_str).unwrap_or("#000000"), sw.get("name").and_then(Value::as_str).unwrap_or(""), sw.get("id").and_then(Value::as_str).unwrap_or(""));
            let on = hex.eq_ignore_ascii_case(colour);
            let resp = ui.interact(r, Id::unique(("swatch", id)), Sense::click()).hand();
            let rr = if resp.hovered() { Rect::from_center_size(r.center(), r.size() * 1.12) } else { r };
            chip_box(ui.painter(), s, rr, hex, on);
            if resp.clicked() {
                acts.push(Act::Colour(hex.to_string()));
                acts.push(Act::Used);
            }
            if resp.secondary_clicked() {
                *open_menu = Some((id.to_string(), ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.left_bottom())));
            }
            resp.tip(format!("{name} ({hex}). Right-click to rename or remove."));
        } else {
            let resp = ui.interact(r, Id::unique("swatch-add"), if has { Sense::hover() } else { Sense::click() });
            if !has {
                crate::app::shell::pointer::hand(&resp);
            }
            let p = ui.painter();
            let fade = if has { 0.4 } else { 1.0 };
            p.rect_filled(r, rad(s), with_alpha(s.pal.raised, fade));
            p.rect_stroke(r, rad(s), Stroke::new(1.0, with_alpha(s.pal.line, fade)), StrokeKind::Inside);
            let g = layout(p, "+", font(s.look, 700, 16.0), with_alpha(s.pal.muted, fade));
            p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            if !has && resp.clicked() {
                acts.push(Act::AddSwatch(colour.to_string()));
            }
            resp.tip(if has { "This colour is already in your swatches" } else { "Add the current colour to your swatches" });
        }
    }
}

pub fn recent_grid(ui: &mut Ui, s: Skin, recent: &[String], colour: &str, acts: &mut Vec<Act>) {
    let w = ui.available_width();
    let (per, rows) = grid_slots(w, recent.len());
    let (area, _) = ui.allocate_exact_size(vec2(w, rows as f32 * SW + (rows as f32 - 1.0) * SW_GAP), Sense::hover());
    for (i, hex) in recent.iter().enumerate() {
        let r = Rect::from_min_size(area.min + vec2((i % per) as f32 * (SW + SW_GAP), (i / per) as f32 * (SW + SW_GAP)), vec2(SW, SW));
        let on = hex.eq_ignore_ascii_case(colour);
        let resp = ui.interact(r, Id::unique(("recent", i)), Sense::click()).hand();
        let rr = if resp.hovered() { Rect::from_center_size(r.center(), r.size() * 1.12) } else { r };
        chip_box(ui.painter(), s, rr, hex, on);
        if resp.clicked() {
            acts.push(Act::Colour(hex.clone()));
        }
        resp.tip(hex.as_str());
    }
}

/// A square of colour (a chequerboard under it when see-through) with a line round it, and the chosen ring when it is the colour now.
fn chip_box(p: &Painter, s: Skin, r: Rect, hex: &str, on: bool) {
    paint_chip(p, r, rad(s), rgba(hex), s.pal);
    p.rect_stroke(r, rad(s), Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
    if on {
        p.rect_stroke(r.expand(4.0), CornerRadius::same(rad(s).nw + 3), Stroke::new(2.0, s.pal.chosen_bg), StrokeKind::Inside);
    }
}
