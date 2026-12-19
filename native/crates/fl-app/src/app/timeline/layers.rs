//! The layer column (`Layers.tsx`, `PieceRow.tsx`, `FolderRow` in `effects/TimelineBits.tsx`): the tools in the corner, then a
//! row for each layer, folder and property row, in the same order and heights as the grid beside it, so they always line up.
//! This file draws it; pressing, dragging, menus and renaming are `layer_ui`, which reads the same boxes (`layer_parts`).

use super::grid::GridCtx;
use super::header::{draw_btn, text_w, Btn};
use super::layer_extras::{is_solo, layer_colour_name};
use super::layer_marks::{has_look, mask_links, MaskLinks};
use super::layer_menu::pair_name;
use super::layer_parts::*;
use super::layout::{RowKind, RowWindow};
use super::piece_row::{paint_button, paint_head, paint_name, PieceRow};
use super::style::*;
use crate::app::shell::widgets::with_alpha;
use egui::{pos2, vec2, Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};
use fl_doc::jv::{has, list, s, s_or_empty};
use fl_doc::tl::effects_edit::{Drop, Node};

/// What is being dragged in the column and where it would land, for the marks.
#[derive(Clone, Debug)]
pub struct DragView {
    pub node: Node,
    pub over: Option<(Node, Drop)>,
}

/// What the column needs to know about the pointer to draw the hover looks, the drop mark and the dragged row.
#[derive(Default)]
pub struct SideView<'a> {
    /// The pointer, when it is over the column.
    pub hover: Option<Pos2>,
    pub drag: Option<&'a DragView>,
}

/// What the folder button does, in the timeline and the Layers panel.
pub const FOLDER_TIP: &str = "Put this layer in a new folder, or all the layers you have picked. In a folder already, it makes a folder inside that one.";

/// The buttons over the layer list: the add buttons, then duplicate, folder, mask and delete.
pub fn corner_buttons(env: &Env, p: &Painter, rect: Rect) -> Vec<Btn> {
    let top = rect.top() + 4.0;
    let h = 24.0;
    let mut out = Vec::new();
    let mk = |id: &str, icon: &'static str, text: Option<&str>, cmd: &'static str, tip: &str, x: f32, y: f32, w: f32| Btn { id: id.into(), rect: Rect::from_min_size(pos2(x, y), vec2(w, h)), icon: Some(icon), text: text.map(String::from), cmd: Some(cmd), tip: tip.into(), on: false, mini: false, pill: false, bordered: true };
    // Row one: the title, with the actions on the right (each 24 wide, 4 apart).
    let y1 = rect.top() + (rect.height() / 2.0 - h - 2.0).max(4.0);
    let ax = rect.right() - 8.0 - 4.0 * h - 3.0 * 4.0;
    out.push(mk("dup", "duplicate", None, "layers.duplicate", "Duplicate this layer with all its drawings", ax, y1, h));
    out.push(mk("folder", "folder", None, "layers.newFolder", FOLDER_TIP, ax + h + 4.0, y1, h));
    out.push(mk("mask", "mask", None, "layers.addMask", "Add a mask: a layer above this one that decides where it shows. Paint on it with any tool.", ax + 2.0 * (h + 4.0), y1, h));
    out.push(mk("trash", "trash", None, "layers.delete", "Delete this layer", ax + 3.0 * (h + 4.0), y1, h));
    // Row two: "New layer" and the three buttons that add one; the label goes when the column is too narrow for both.
    let y2 = y1 + h + 6.0;
    let label_w = text_w(p, env, "New layer", 600, 11.0) + 2.0 + 4.0;
    let widths: Vec<f32> = ["Vector", "Pixel", "Tiles"].iter().map(|w| 16.0 + 5.0 + text_w(p, env, w, 400, env.small()) + 14.0).collect();
    let mut x = rect.left() + 8.0 + if corner_label_fits(rect.width(), label_w, &widths) { label_w } else { 0.0 };
    let _ = top;
    let adds = [
        ("vector", "vector", "Vector", "layers.addVector", "New vector layer: smooth drawing you can resize and edit"),
        ("pixel", "pixel", "Pixel", "layers.addPixel", "New pixel layer: pixel art, one square at a time"),
        ("tiles", "tilemap", "Tiles", "tiles.addLayer", "New tile layer: paint a game level with tiles from the Tileset panel"),
    ];
    for ((id, icon, word, cmd, tip), w) in adds.into_iter().zip(widths) {
        out.push(mk(id, icon, Some(word), cmd, tip, x, y2, w));
        x += w + 4.0;
    }
    out
}

/// Does "New layer" fit to the left of the add buttons (4 apart) in a column `col_w` wide, with 8 spare at each side?
pub fn corner_label_fits(col_w: f32, label_w: f32, widths: &[f32]) -> bool {
    8.0 + label_w + widths.iter().sum::<f32>() + 4.0 * widths.len().saturating_sub(1) as f32 + 8.0 <= col_w
}

pub fn paint_corner(env: &mut Env, p: &Painter, rect: Rect, buttons: &[(Btn, bool, bool, bool)], count: usize) {
    let pal = env.pal;
    p.rect_filled(rect, 0.0, pal.panel);
    hbar(p, rect.left(), rect.right(), rect.bottom() - 1.0, 1.0, pal.line);
    let y1 = buttons.first().map_or(rect.top() + 8.0, |b| b.0.rect.center().y);
    p.text(pos2(rect.left() + 8.0, y1), Align2::LEFT_CENTER, "Layers", env.font(700, env.small()), pal.muted);
    if let Some(b) = buttons.iter().find(|b| b.0.id == "vector").filter(|b| b.0.rect.left() > rect.left() + 12.0) {
        p.text(pos2(rect.left() + 8.0, b.0.rect.center().y), Align2::LEFT_CENTER, "New layer", env.font(600, 11.0), pal.muted);
    }
    for (b, hover, down, disabled) in buttons {
        let off = b.id == "trash" && count < 2;
        draw_btn(env, p, b, *hover, *down, *disabled || off);
    }
    vbar(p, rect.right() - 1.0, rect.top(), rect.bottom(), 1.0, pal.line);
}


/// Why a button in the corner is off, or None when it works (the tips in `LayerTools`).
pub fn corner_off(doc: &serde_json::Value, active_id: Option<&str>, id: &str) -> Option<&'static str> {
    let layers = list(doc, "layers");
    match id {
        "trash" if layers.len() < 2 => Some("You need at least one layer"),
        "mask" => {
            let l = layers.iter().find(|x| active_id.is_some_and(|a| s(x, "id") == Some(a))).or_else(|| layers.last());
            match l {
                None => Some("Add a layer first."),
                Some(l) if has(l, "mask") => Some("This layer is a mask already. Pick the layer you want to mask."),
                Some(l) if s(l, "kind") == Some("camera") => Some("The camera has nothing to mask."),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Draws the rows in `win`. `oy` is where the first row's top sits on screen.
pub fn paint_side(env: &mut Env, p: &Painter, c: &GridCtx, left: f32, oy: f32, win: RowWindow, view: &SideView) {
    let pal = env.pal;
    let rows = &c.layout.rows;
    if rows.is_empty() || win.hi < win.lo {
        return;
    }
    let layers = list(c.doc, "layers");
    let links = mask_links(c.doc);
    let w = c.sizes.side_w - 1.0;
    for r in &rows[win.lo as usize..=win.hi as usize] {
        let y = oy + r.y as f32;
        let rect = Rect::from_min_size(pos2(left, y), vec2(w, r.h as f32));
        let hover = view.hover.filter(|h| rect.contains(*h));
        match &r.kind {
            RowKind::Folder { folder, layer_ids, collapsed, depth } => paint_folder(env, p, rect, folder, layer_ids.len(), *collapsed, *depth, hover),
            RowKind::Prop { layer, track, last, .. } => paint_prop(env, p, rect, &layers[*layer], track, *last, hover.is_some()),
            RowKind::Layer { layer, half, in_folder, depth, tracks, open } => {
                let l = &layers[*layer];
                let other = half.map(|h| &layers[h]);
                let active = c.active_id == s(l, "id") || other.is_some_and(|o| c.active_id == s(o, "id"));
                paint_layer(env, p, c, rect, l, other, active, hover, *in_folder, *depth, tracks.len(), *open, &links);
            }
        }
        hbar(p, left, left + w, y + r.h as f32 - 1.0, 1.0, pal.line_soft);
        if let Some(d) = view.drag {
            let node = match &r.kind {
                RowKind::Folder { folder, .. } => Some(Node::Folder(s_or_empty(folder, "id").to_string())),
                RowKind::Layer { layer, .. } => Some(Node::Layer(s_or_empty(&layers[*layer], "id").to_string())),
                RowKind::Prop { .. } => None,
            };
            if node.as_ref() == Some(&d.node) {
                p.rect_filled(rect, 0.0, with_alpha(pal.panel, 0.55));
            }
            if let (Some(n), Some((over, wh))) = (&node, &d.over) {
                if n == over {
                    paint_drop_mark(p, pal.accent, rect, *wh);
                }
            }
        }
    }
    // The column's edge.
    let (y0, y1) = (oy + rows[win.lo as usize].y as f32, oy + (rows[win.hi as usize].y + rows[win.hi as usize].h) as f32);
    vbar(p, left + w, y0, y1, 1.0, pal.line);
}

/// The line that says where a drop lands: above or below a row, or a frame round a folder it would go into.
pub fn paint_drop_mark(p: &Painter, accent: Color32, rect: Rect, wh: Drop) {
    match wh {
        Drop::Above => hbar(p, rect.left(), rect.right(), rect.top(), 2.0, accent),
        Drop::Below => hbar(p, rect.left(), rect.right(), rect.bottom() - 2.0, 2.0, accent),
        Drop::Into | Drop::IntoBottom => {
            p.rect_stroke(rect, 0.0, Stroke::new(2.0, accent), StrokeKind::Inside);
        }
    }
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

/// How a layer's row is shaped, from the layer and what masks cut it (also what a press works out its parts from).
pub fn shape_of(detailed: bool, l: &serde_json::Value, links: &MaskLinks, in_folder: bool, depth: usize, ntracks: usize, pair_row: bool) -> LayerShape {
    let chip = if has(l, "mask") {
        Chip::Mask
    } else if links.by.contains_key(s_or_empty(l, "id")) {
        Chip::Masked
    } else {
        Chip::None
    };
    LayerShape { detailed, depth: if in_folder { depth } else { 0 }, twisty: ntracks > 0, pair_row, chip, look: has_look(l) }
}

/// A small button with a hover look, for the ones that are not a plain icon.
fn hover_back(env: &Env, p: &Painter, r: Rect, hot: bool) {
    if hot {
        p.rect_filled(r, env.radius(), env.pal.raised);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_layer(env: &mut Env, p: &Painter, c: &GridCtx, rect: Rect, l: &serde_json::Value, other: Option<&serde_json::Value>, active: bool, hover: Option<Pos2>, in_folder: bool, depth: usize, ntracks: usize, open: bool, links: &MaskLinks) {
    let pal = env.pal;
    let lc = layer_colour(pal, &layer_colour_name(l));
    let det = c.detailed;
    let id = s_or_empty(l, "id");
    let hovered = hover.is_some();
    let is_mask = has(l, "mask");
    let masked = links.by.contains_key(id);
    let shape = shape_of(det, l, links, in_folder, depth, ntracks, other.is_some());
    let parts = layer_parts(rect, &shape);
    let hot = hover.map(|h| part_at(&parts, h));
    let both: Vec<&serde_json::Value> = std::iter::once(l).chain(other).collect();
    let hidden = both.iter().filter(|x| !has(x, "visible")).count();
    let locked_n = both.iter().filter(|x| has(x, "locked")).count();
    let visible = hidden < both.len();
    let fill = if is_mask && !(det && active) {
        mix(pal.grape, pal.panel, 0.13)
    } else if active {
        if det { mix(lc, pal.panel, 0.14) } else { pal.hover_bg }
    } else if hovered {
        pal.hover_bg
    } else {
        pal.panel
    };
    let paired = has(l, "pair").then(|| if s(l, "kind") == Some("pixel") { pal.mint } else { pal.sky });
    let pair_row = other.is_some();
    let name = if pair_row { pair_name(s_or_empty(l, "name")) } else { s_or_empty(l, "name").to_string() };
    let row = PieceRow {
        rect,
        bar: det.then_some(lc),
        fill,
        active,
        dim: !visible,
        depth: if in_folder { depth } else { 0 },
        detailed: det,
        icon: kind_icon(l),
        icon_back: if pair_row { soft(mix(pal.mint, pal.sky, 0.5), 0.34) } else if det { soft(lc, 0.26) } else if s(l, "kind") == Some("pixel") { soft(pal.mint, 0.30) } else { soft(pal.sky, 0.30) },
        name: &name,
        italic: has(l, "reference") || is_mask,
        bold: pair_row,
        paired: if pair_row { None } else { paired },
    };
    if !det && active && !masked {
        vbar(p, rect.left(), rect.top(), rect.bottom(), 3.0, pal.chosen_bg);
    }
    if masked {
        vbar(p, rect.left(), rect.top(), rect.bottom(), 3.0, soft(pal.grape, 0.75));
    }
    let twisty = if ntracks > 0 { Some(if open { "chevron-down" } else { "chevron-right" }) } else { None };
    let nx = paint_head(env, p, &row, twisty);
    debug_assert!((nx - name_x(rect.left(), det, if in_folder { depth } else { 0 })).abs() < 0.01, "the name starts where layer_parts says");
    if let (Some(icon), Some(r)) = (twisty, parts.iter().find(|x| x.0 == Part::Twisty)) {
        if hot == Some(Part::Twisty) {
            p.rect_filled(r.1, env.radius(), pal.raised);
            env.icon(p, icon, pos2(r.1.center().x, rect.center().y), 13.0, pal.text);
        }
    }
    let mut name_right = rect.right();
    let mut tag_w = 0.0;
    let ref_tag = has(l, "reference");
    let bind_tag = l.get("bind").is_some_and(|b| fl_doc::jv::truthy(Some(b)));
    if bind_tag {
        tag_w += 16.0;
    }
    if ref_tag {
        tag_w += 28.0;
    }
    for (part, r) in &parts {
        let centre = r.center();
        let is_hot = hot == Some(*part);
        match part {
            Part::More => {
                if hovered || active {
                    paint_button(env, p, centre, "more", false, is_hot);
                }
            }
            Part::Onion => {
                if both[0].get("onion") == Some(&serde_json::Value::Bool(false)) {
                    hover_back(env, p, *r, is_hot);
                    env.icon(p, "onion", centre, 15.0, with_alpha(pal.muted, 0.4));
                    p.line_segment([pos2(centre.x - 6.0, centre.y + 6.0), pos2(centre.x + 6.0, centre.y - 6.0)], Stroke::new(1.5, with_alpha(pal.muted, 0.7)));
                } else {
                    paint_button(env, p, centre, "onion", false, is_hot);
                }
            }
            Part::Lock => paint_button(env, p, centre, if locked_n > 0 { "lock" } else { "unlock" }, locked_n > 0, is_hot),
            Part::Eye => {
                if is_mask {
                    // A mask's switch, in place of the eye: off keeps the mask and cuts nothing.
                    hover_back(env, p, *r, is_hot);
                    if visible {
                        env.icon(p, "mask", centre, 15.0, pal.grape);
                    } else {
                        env.icon(p, "mask", centre, 15.0, with_alpha(pal.muted, 0.7));
                        p.line_segment([pos2(centre.x - 6.0, centre.y + 6.0), pos2(centre.x + 6.0, centre.y - 6.0)], Stroke::new(2.0, with_alpha(pal.muted, 0.7)));
                    }
                } else {
                    paint_button(env, p, centre, if hidden == both.len() { "eye-off" } else { "eye" }, hidden > 0, is_hot);
                }
            }
            Part::Solo => {
                let on = is_solo(c.doc, id);
                if on {
                    p.rect_filled(*r, env.radius(), pal.chosen_bg);
                } else {
                    hover_back(env, p, *r, is_hot);
                }
                p.text(centre, Align2::CENTER_CENTER, "S", env.font(800, 11.0), if on { pal.chosen_fg } else if is_hot || hovered { pal.text } else { with_alpha(pal.muted, 0.55) });
            }
            Part::MaskLink => {
                let cuts = !super::layer_marks::mask_targets(c.doc, id).is_empty();
                if shape.chip == Chip::Mask {
                    p.rect_filled(*r, 6.0, with_alpha(pal.grape, if is_hot && cuts { 0.30 } else { 0.18 }));
                    env.icon(p, "mask", centre, 13.0, with_alpha(pal.grape, if cuts { 1.0 } else { 0.7 }));
                } else {
                    if is_hot {
                        p.rect_filled(*r, 6.0, with_alpha(pal.grape, 0.30));
                    }
                    env.icon(p, "mask", centre, 12.0, pal.grape);
                }
            }
            Part::LookTag => env.icon(p, if has(l, "clipToBelow") { "clip-below" } else { "effects" }, centre, 12.0, pal.muted),
            Part::Half(k) => {
                // The two halves: pixels on the left, vectors on the right. The one you draw on is lit.
                let half = both.iter().copied().find(|x| (s(x, "kind") == Some("pixel")) == (*k == 0)).unwrap_or(l);
                let on = c.active_id == s(half, "id");
                let h_visible = has(half, "visible");
                if on {
                    p.rect_filled(*r, env.radius() - 1.0, soft(if *k == 0 { pal.mint } else { pal.sky }, 0.38));
                } else {
                    hover_back(env, p, *r, is_hot);
                }
                let ink = if on || is_hot { pal.text } else { pal.muted };
                env.icon(p, if *k == 0 { "pixel" } else { "vector" }, centre, 13.0, with_alpha(ink, if h_visible { 1.0 } else { 0.55 }));
                if !h_visible {
                    p.line_segment([pos2(r.left() + 5.0, centre.y + 4.0), pos2(r.right() - 5.0, centre.y - 4.0)], Stroke::new(1.5, with_alpha(ink, 0.8)));
                }
                if has(half, "locked") {
                    env.icon(p, "lock", pos2(r.right() - 5.0, r.bottom() - 5.0), 9.0, pal.text);
                }
            }
            Part::Name => name_right = r.right(),
            Part::Twisty | Part::Row => {}
        }
    }
    let w = paint_name(env, p, &row, nx, name_right - 4.0 - tag_w);
    let mut tx = nx + w + 6.0;
    if bind_tag {
        env.icon(p, "bone", pos2(tx + 5.0, rect.center().y), 10.0, pal.muted);
        tx += 16.0;
    }
    if ref_tag {
        let r = Rect::from_min_size(pos2(tx, rect.center().y - 7.0), vec2(22.0, 14.0));
        let g = p.layout_no_wrap("ref".into(), env.font(400, 10.0), with_alpha(pal.text, 0.75));
        p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        let pts = vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        p.add(Shape::dashed_line(&pts, Stroke::new(1.0, with_alpha(pal.text, 0.6)), 2.0, 2.0));
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_folder(env: &mut Env, p: &Painter, rect: Rect, folder: &serde_json::Value, count: usize, collapsed: bool, depth: usize, hover: Option<Pos2>) {
    let pal = env.pal;
    p.rect_filled(rect, 0.0, mix(pal.grape, pal.panel, 0.12));
    let cy = rect.center().y;
    let x = rect.left() + 4.0 + indent(depth);
    if depth > 0 {
        // One mark for each folder it sits inside.
        for k in 0..depth {
            vbar(p, rect.left() + 7.0 + indent(k), rect.top(), rect.bottom(), 2.0, soft(pal.grape, 0.6));
        }
    }
    let parts = folder_parts(rect, depth);
    let hot = hover.map(|h| part_at(&parts, h));
    let box_of = |part: Part| parts.iter().find(|x| x.0 == part).map(|x| x.1).unwrap_or(rect);
    let tw = box_of(Part::Twisty);
    if hot == Some(Part::Twisty) {
        p.rect_filled(tw, 6.0, pal.hover_bg);
    }
    env.icon(p, if collapsed { "chevron-right" } else { "chevron-down" }, tw.center(), 14.0, pal.muted);
    env.icon(p, "folder", pos2(x + 22.0 + 6.0 + 8.0, cy), 16.0, pal.text);
    let nx = x + 22.0 + 6.0 + 16.0 + 6.0;
    let visible = has(folder, "visible");
    let col = if visible { pal.text } else { with_alpha(pal.text, 0.5) };
    let look = super::layer_marks::folder_look(folder);
    let tag_w = if collapsed { 24.0 } else { 0.0 } + if look.is_empty() { 0.0 } else { 16.0 };
    let name_right = box_of(Part::Name).right();
    let g = crate::app::shell::widgets::layout_fit(p, s_or_empty(folder, "name"), env.font(800, env.small()), col, (name_right - tag_w - nx).max(4.0), false);
    let w = crate::app::shell::widgets::text_left_mid(p, nx, cy, &g);
    let mut tx = nx + w + 4.0;
    if collapsed {
        // How many layers are folded away in it.
        let g = p.layout_no_wrap(format!("{count}"), env.font(700, 10.0), pal.muted);
        let pw = (g.size().x + 8.0).max(16.0);
        let pill = Rect::from_center_size(pos2(tx + pw / 2.0, cy), vec2(pw, 14.0));
        p.rect_filled(pill, 999.0, pal.panel_2);
        p.galley(pos2(pill.center().x - g.size().x / 2.0, pill.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        tx += pw + 4.0;
    }
    if !look.is_empty() {
        env.icon(p, "effects", pos2(tx + 6.0, cy), 12.0, pal.muted);
    }
    let eye = box_of(Part::Eye);
    if hot == Some(Part::Eye) {
        p.rect_filled(eye, env.radius(), pal.raised);
    }
    env.icon(p, if visible { "eye" } else { "eye-off" }, eye.center(), 15.0, if hot == Some(Part::Eye) { pal.text } else { pal.muted });
    if hover.is_some() {
        let more = box_of(Part::More);
        if hot == Some(Part::More) {
            p.rect_filled(more, env.radius(), pal.raised);
        }
        env.icon(p, "more", more.center(), 16.0, if hot == Some(Part::More) { pal.text } else { pal.muted });
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn new_layer_label_shows_only_when_the_three_add_buttons_fit_beside_it() {
        let widths = [68.0, 59.0, 59.0];
        assert!(corner_label_fits(300.0, 61.0, &widths));
        assert!(!corner_label_fits(216.0, 61.0, &widths));
        assert!(corner_label_fits(216.0, 0.0, &widths));
    }

    #[test]
    fn the_corner_buttons_that_have_nothing_to_do_say_why() {
        let one = json!({"layers": [{"id": "a", "kind": "vector"}]});
        assert_eq!(corner_off(&one, None, "trash"), Some("You need at least one layer"));
        assert_eq!(corner_off(&one, None, "mask"), None);
        let two = json!({"layers": [{"id": "a", "kind": "vector"}, {"id": "m", "kind": "vector", "mask": "show"}, {"id": "c", "kind": "camera"}]});
        assert_eq!(corner_off(&two, None, "trash"), None);
        assert_eq!(corner_off(&two, Some("m"), "mask"), Some("This layer is a mask already. Pick the layer you want to mask."));
        assert_eq!(corner_off(&two, Some("c"), "mask"), Some("The camera has nothing to mask."));
        assert_eq!(corner_off(&two, Some("a"), "mask"), None);
        assert_eq!(corner_off(&json!({"layers": []}), None, "mask"), Some("Add a layer first."));
        assert_eq!(corner_off(&two, Some("a"), "dup"), None);
    }

    #[test]
    fn a_layer_cut_by_a_mask_gets_the_small_chip_and_a_mask_the_big_one() {
        let d = json!({"layers": [
            {"id": "a", "kind": "vector", "visible": true},
            {"id": "m", "kind": "vector", "visible": true, "mask": "show"},
            {"id": "z", "kind": "vector", "visible": true, "blend": "screen"}
        ]});
        let links = mask_links(&d);
        let l = list(&d, "layers");
        assert_eq!(shape_of(true, &l[0], &links, false, 0, 0, false).chip, Chip::Masked);
        assert_eq!(shape_of(true, &l[1], &links, false, 0, 0, false).chip, Chip::Mask);
        assert_eq!(shape_of(true, &l[2], &links, false, 0, 0, false).chip, Chip::None);
        assert!(shape_of(true, &l[2], &links, false, 0, 0, false).look);
        assert_eq!(shape_of(true, &l[0], &links, true, 2, 3, false).depth, 2);
        assert_eq!(shape_of(true, &l[0], &links, false, 2, 3, false).depth, 0, "off the stage's folders there is no step in");
    }
}
