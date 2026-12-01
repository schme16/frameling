//! The layer column (`Layers.tsx`, `PieceRow.tsx`, `FolderRow` in `effects/TimelineBits.tsx`): the tools in the corner, then a
//! row for each layer, folder and property row, in the same order and heights as the grid beside it, so they always line up.

use super::grid::GridCtx;
use super::header::{draw_btn, text_w, Btn};
use super::layer_extras::{is_solo, layer_colour_name};
use super::layout::{RowKind, RowWindow};
use super::piece_row::{paint_button, paint_head, paint_name, PieceRow};
use super::style::*;
use crate::app::shell::widgets::with_alpha;
use egui::{pos2, vec2, Align2, Color32, Painter, Rect, Stroke};
use fl_doc::jv::{f, has, list, s, s_or_empty};

/// What a press on the layer column landed on.
#[derive(Clone, Debug, PartialEq)]
pub enum SideHit {
    /// A layer's row: pick it.
    Layer { layer: usize },
    /// A layer's twisty: fold or open its property rows.
    Twisty { layer: usize },
    /// A folder's row: shut or open it.
    Folder { id: String },
    /// A property row's name: pick all its keys.
    Prop { layer: usize, track: String },
}

/// Which row and part a point in the column is on. `x` and `y` are inside the rows' own area (y 0 is the top of the first row).
pub fn hit(c: &GridCtx, x: f32, y: f64) -> Option<SideHit> {
    let i = super::layout::row_at_y(c.layout, y)?;
    let r = &c.layout.rows[i];
    if y < 0.0 || y > c.layout.height {
        return None;
    }
    Some(match &r.kind {
        RowKind::Folder { folder, .. } => SideHit::Folder { id: s_or_empty(folder, "id").to_string() },
        RowKind::Prop { layer, track, .. } => SideHit::Prop { layer: *layer, track: track.id.clone() },
        RowKind::Layer { layer, depth, tracks, .. } => {
            let twisty_x = 7.0 + (*depth as f32) * 14.0;
            if c.detailed && !tracks.is_empty() && x >= twisty_x && x < twisty_x + 16.0 {
                SideHit::Twisty { layer: *layer }
            } else {
                SideHit::Layer { layer: *layer }
            }
        }
    })
}

/// The buttons over the layer list: the add buttons and the duplicate, mask and delete pair.
pub fn corner_buttons(env: &Env, p: &Painter, rect: Rect) -> Vec<Btn> {
    let top = rect.top() + 4.0;
    let h = 24.0;
    let mut out = Vec::new();
    let mk = |id: &str, icon: &'static str, text: Option<&str>, cmd: &'static str, tip: &str, x: f32, y: f32, w: f32| Btn { id: id.into(), rect: Rect::from_min_size(pos2(x, y), vec2(w, h)), icon: Some(icon), text: text.map(String::from), cmd: Some(cmd), tip: tip.into(), on: false, mini: false, pill: false, bordered: true };
    // Row one: the title, with the actions on the right (each 24 wide, 4 apart).
    let y1 = rect.top() + (rect.height() / 2.0 - h - 2.0).max(4.0);
    let ax = rect.right() - 8.0 - 3.0 * h - 2.0 * 4.0;
    out.push(mk("dup", "duplicate", None, "layers.duplicate", "Duplicate this layer with all its drawings", ax, y1, h));
    out.push(mk("mask", "mask", None, "layers.addMask", "Add a mask: a layer above this one that decides where it shows. Paint on it with any tool.", ax + h + 4.0, y1, h));
    out.push(mk("trash", "trash", None, "layers.delete", "Delete this layer", ax + 2.0 * (h + 4.0), y1, h));
    // Row two: "New layer" and the two buttons that add one.
    let y2 = y1 + h + 6.0;
    let label_w = text_w(p, env, "New layer", 600, 11.0) + 2.0 + 4.0;
    let x = rect.left() + 8.0 + label_w;
    let vw = 16.0 + 5.0 + text_w(p, env, "Vector", 400, env.small()) + 14.0;
    let pw = 16.0 + 5.0 + text_w(p, env, "Pixel", 400, env.small()) + 14.0;
    let _ = top;
    out.push(mk("vector", "vector", Some("Vector"), "layers.addVector", "New vector layer: smooth drawing you can resize and edit", x, y2, vw));
    out.push(mk("pixel", "pixel", Some("Pixel"), "layers.addPixel", "New pixel layer: pixel art, one square at a time", x + vw + 4.0, y2, pw));
    out
}

pub fn paint_corner(env: &mut Env, p: &Painter, rect: Rect, buttons: &[(Btn, bool, bool, bool)], count: usize) {
    let pal = env.pal;
    p.rect_filled(rect, 0.0, pal.panel);
    hbar(p, rect.left(), rect.right(), rect.bottom() - 1.0, 1.0, pal.line);
    let y1 = buttons.first().map_or(rect.top() + 8.0, |b| b.0.rect.center().y);
    p.text(pos2(rect.left() + 8.0, y1), Align2::LEFT_CENTER, "Layers", env.font(700, env.small()), pal.muted);
    if let Some(b) = buttons.iter().find(|b| b.0.id == "vector") {
        p.text(pos2(rect.left() + 8.0, b.0.rect.center().y), Align2::LEFT_CENTER, "New layer", env.font(600, 11.0), pal.muted);
    }
    for (b, hover, down, disabled) in buttons {
        let off = b.id == "trash" && count < 2;
        draw_btn(env, p, b, *hover, *down, *disabled || off);
    }
    vbar(p, rect.right() - 1.0, rect.top(), rect.bottom(), 1.0, pal.line);
}

/// Draws the rows in `win`. `oy` is where the first row's top sits on screen.
pub fn paint_side(env: &mut Env, p: &Painter, c: &GridCtx, left: f32, oy: f32, win: RowWindow, hover_y: Option<f64>) {
    let pal = env.pal;
    let rows = &c.layout.rows;
    if rows.is_empty() || win.hi < win.lo {
        return;
    }
    let layers = list(c.doc, "layers");
    let w = c.sizes.side_w - 1.0;
    for r in &rows[win.lo as usize..=win.hi as usize] {
        let y = oy + r.y as f32;
        let rect = Rect::from_min_size(pos2(left, y), vec2(w, r.h as f32));
        let hovered = hover_y.is_some_and(|hy| hy >= r.y && hy < r.y + r.h);
        match &r.kind {
            RowKind::Folder { folder, layer_ids, collapsed, depth } => paint_folder(env, p, rect, folder, layer_ids.len(), *collapsed, *depth),
            RowKind::Prop { layer, track, last, .. } => paint_prop(env, p, rect, &layers[*layer], track, *last, hovered),
            RowKind::Layer { layer, half, in_folder, depth, tracks, open } => {
                let l = &layers[*layer];
                let active = c.active_id == s(l, "id") || half.is_some_and(|h| c.active_id == s(&layers[h], "id"));
                paint_layer(env, p, c, rect, l, active, hovered, *in_folder, *depth, tracks.len(), *open);
            }
        }
        hbar(p, left, left + w, y + r.h as f32 - 1.0, 1.0, pal.line_soft);
    }
    // The column's edge.
    let (y0, y1) = (oy + rows[win.lo as usize].y as f32, oy + (rows[win.hi as usize].y + rows[win.hi as usize].h) as f32);
    vbar(p, left + w, y0, y1, 1.0, pal.line);
}

fn kind_icon(l: &serde_json::Value) -> &'static str {
    match s(l, "kind") {
        Some("pixel") => "pixel",
        Some("tilemap") => "tilemap",
        Some("camera") => "camera",
        _ => {
            if has(l, "rig") {
                "bone"
            } else {
                "vector"
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_layer(env: &mut Env, p: &Painter, c: &GridCtx, rect: Rect, l: &serde_json::Value, active: bool, hovered: bool, in_folder: bool, depth: usize, ntracks: usize, open: bool) {
    let pal = env.pal;
    let lc = layer_colour(pal, &layer_colour_name(l));
    let det = c.detailed;
    let visible = has(l, "visible");
    let fill = if active {
        if det { mix(lc, pal.panel, 0.14) } else { pal.hover_bg }
    } else if hovered {
        pal.hover_bg
    } else {
        pal.panel
    };
    let paired = has(l, "pair").then(|| if s(l, "kind") == Some("pixel") { pal.mint } else { pal.sky });
    let row = PieceRow {
        rect,
        bar: det.then_some(lc),
        fill,
        active,
        dim: !visible,
        depth: if in_folder { depth } else { 0 },
        detailed: det,
        icon: kind_icon(l),
        icon_back: if det { soft(lc, 0.26) } else if s(l, "kind") == Some("pixel") { soft(pal.mint, 0.30) } else { soft(pal.sky, 0.30) },
        name: s_or_empty(l, "name"),
        italic: has(l, "reference"),
        bold: false,
        paired,
    };
    if !det && active {
        vbar(p, rect.left(), rect.top(), rect.bottom(), 3.0, pal.chosen_bg);
    }
    let twisty = if ntracks > 0 { Some(if open { "chevron-down" } else { "chevron-right" }) } else { None };
    let nx = paint_head(env, p, &row, twisty);
    // The buttons on the right: solo (detailed), eye, lock and onion skin.
    let cy = rect.center().y;
    let mut slots = Vec::new();
    let mut bx = rect.right() - 4.0 - 10.5;
    // The "..." menu button shows on hover and on the picked row, but keeps its room always.
    slots.push(("more", true, false));
    let solo = det.then(|| is_solo(c.doc, s_or_empty(l, "id")));
    let onion_off = l.get("onion") == Some(&serde_json::Value::Bool(false));
    slots.push(("onion", true, !onion_off));
    slots.push((if has(l, "locked") { "lock" } else { "unlock" }, true, has(l, "locked")));
    slots.push((if visible { "eye" } else { "eye-off" }, true, !visible));
    if solo.is_some() {
        slots.push(("solo", true, solo.unwrap_or(false)));
    }
    let mut left_edge = rect.right() - 4.0;
    for (name, _, on) in slots {
        if name == "solo" {
            let r = Rect::from_center_size(pos2(bx, cy), vec2(21.0, 21.0));
            if on {
                p.rect_filled(r, env.radius(), pal.chosen_bg);
            }
            p.text(r.center(), Align2::CENTER_CENTER, "S", env.font(800, 11.0), if on { pal.chosen_fg } else { with_alpha(pal.muted, if hovered { 1.0 } else { 0.55 }) });
        } else if name == "more" {
            if hovered || active {
                paint_button(env, p, pos2(bx, cy), "more", false, false);
            }
        } else if name == "onion" && onion_off {
            env.icon(p, "onion", pos2(bx, cy), 15.0, with_alpha(pal.muted, 0.4));
            p.line_segment([pos2(bx - 6.0, cy + 6.0), pos2(bx + 6.0, cy - 6.0)], Stroke::new(1.5, with_alpha(pal.muted, 0.7)));
        } else {
            paint_button(env, p, pos2(bx, cy), name, on && name != "onion", false);
        }
        left_edge = bx - 10.5;
        bx -= 23.0;
    }
    paint_name(env, p, &row, nx, left_edge - 4.0);
    if let Some(t) = l.get("bind").filter(|b| fl_doc::jv::truthy(Some(b))) {
        let _ = t;
    }
}

fn paint_folder(env: &mut Env, p: &Painter, rect: Rect, folder: &serde_json::Value, count: usize, collapsed: bool, depth: usize) {
    let pal = env.pal;
    p.rect_filled(rect, 0.0, mix(pal.grape, pal.panel, 0.12));
    let cy = rect.center().y;
    let x = rect.left() + 4.0 + (depth as f32) * 14.0;
    if depth > 0 {
        // One mark for each folder it sits inside.
        for k in 0..depth {
            vbar(p, rect.left() + 7.0 + (k as f32) * 14.0, rect.top(), rect.bottom(), 2.0, soft(pal.grape, 0.6));
        }
    }
    env.icon(p, if collapsed { "chevron-right" } else { "chevron-down" }, pos2(x + 11.0, cy), 14.0, pal.muted);
    env.icon(p, "folder", pos2(x + 22.0 + 6.0 + 8.0, cy), 16.0, pal.text);
    let nx = x + 22.0 + 6.0 + 16.0 + 6.0;
    let visible = has(folder, "visible");
    let col = if visible { pal.text } else { with_alpha(pal.text, 0.5) };
    let g = crate::app::shell::widgets::layout_fit(p, s_or_empty(folder, "name"), env.font(800, env.small()), col, (rect.right() - 36.0 - nx).max(4.0), false);
    crate::app::shell::widgets::text_left_mid(p, nx, cy, &g);
    let _ = count;
    let _ = f(folder, "opacity");
    env.icon(p, if visible { "eye" } else { "eye-off" }, pos2(rect.right() - 4.0 - 12.0, cy), 15.0, pal.muted);
}

fn paint_prop(env: &mut Env, p: &Painter, rect: Rect, layer: &serde_json::Value, track: &super::tracks::Track, last: bool, hovered: bool) {
    let pal = env.pal;
    let lc = layer_colour(pal, &layer_colour_name(layer));
    p.rect_filled(rect, 0.0, mix(lc, pal.panel, if hovered { 0.10 } else { 0.05 }));
    p.rect_filled(Rect::from_min_size(rect.min, vec2(4.0, rect.height())), 0.0, soft(lc, 0.45));
    // The little elbow joining it to its layer.
    let ex = rect.left() + 22.0;
    p.line_segment([pos2(ex, rect.top()), pos2(ex, rect.center().y)], Stroke::new(1.0, pal.line));
    p.line_segment([pos2(ex, rect.center().y), pos2(ex + 8.0, rect.center().y)], Stroke::new(1.0, pal.line));
    if !last {
        p.line_segment([pos2(ex, rect.center().y), pos2(ex, rect.bottom())], Stroke::new(1.0, pal.line));
    }
    let ink = if hovered { pal.text } else { pal.muted };
    env.icon(p, &track.icon, pos2(rect.left() + 40.0 + 6.0, rect.center().y), 12.0, ink);
    let n = format!("{}", track.keys.len());
    let g = p.layout_no_wrap(n, env.font(400, 10.0), ink);
    let pw = (g.size().x + 8.0).max(16.0);
    let pill = Rect::from_center_size(pos2(rect.right() - 8.0 - pw / 2.0, rect.center().y), vec2(pw, 14.0));
    p.rect_filled(pill, 999.0, pal.panel_2);
    p.galley(pos2(pill.center().x - g.size().x / 2.0, pill.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    let nx = rect.left() + 40.0 + 12.0 + 6.0;
    let g = crate::app::shell::widgets::layout_fit(p, &track.label, env.font(400, 11.0), ink, (pill.left() - 6.0 - nx).max(4.0), false);
    crate::app::shell::widgets::text_left_mid(p, nx, rect.center().y, &g);
}
