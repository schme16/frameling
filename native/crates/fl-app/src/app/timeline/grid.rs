//! The frame grid (`Grid.tsx`, with `Detail.tsx`'s rows and `timeline.css`): the ruler, the markers and clips lanes, a row for
//! each layer with its keys, holds and tweens, the property rows under an opened layer, the playhead and the play range. Only
//! what is on screen is drawn: the rows in view (and a few either side) and the frames across.

use super::clip_layout::{chip_box, ChipMode};
use super::geometry::{cel_gap, cel_label_box, label_step, thin_cels, CelPiece, MIN_LABEL_W};
use super::layer_extras::layer_colour_name;
use super::layout::{Layout, LayoutRow, RowKind, RowWindow};
use super::shared::{mark_fits, DrawingUse};
use super::style::*;
use super::tracks::{cel_ref, Track};
use crate::app::canvas::playback::in_out_range;
use crate::app::shell::theme::Palette;
use crate::app::shell::widgets::with_alpha;
use egui::{pos2, vec2, Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind};
use fl_doc::ease::tween_ease;
use fl_doc::jv::{f, f_or, has, list, s, s_or_empty};
use fl_doc::store::UiState;
use fl_doc::symbols::next_key;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Everything the grid reads to draw one frame of itself.
pub struct GridCtx<'a> {
    pub doc: &'a Value,
    pub ui: &'a UiState,
    pub layout: &'a Layout,
    pub shared: &'a BTreeMap<String, DrawingUse>,
    pub picked: &'a BTreeSet<String>,
    pub cw: f32,
    /// The frames across (first and last), with a few spare either side.
    pub from: f64,
    pub to: f64,
    pub detailed: bool,
    pub sizes: Sizes,
    pub active_id: Option<&'a str>,
    /// The frame at the end of the drawn area (the animation's end and what is past it).
    pub total: f64,
    pub fps: f64,
    pub length: f64,
    /// The clip picked as the play range, if any.
    pub clip: Option<(f64, f64)>,
}

fn layers_of(doc: &Value) -> &[Value] {
    list(doc, "layers")
}

/// A whole-number x for a frame boundary.
fn fx(ox: f32, frame: f64, cw: f32) -> f32 {
    ox + (frame as f32) * cw
}

// ---------------------------------------------------------------- the ruler

pub fn paint_ruler(env: &mut Env, p: &Painter, c: &GridCtx, ox: f32, top: f32, right: f32) {
    let pal = env.pal;
    let cw = c.cw;
    let h = c.sizes.ruler_h;
    let det = c.detailed;
    let rect = Rect::from_min_max(pos2(ox.max(p.clip_rect().left()), top), pos2(right, top + h));
    p.rect_filled(rect, 0.0, pal.panel);
    let end = c.length;
    // The seconds band on top, one a second, every other one shaded, with the time written in.
    if det {
        let step = if (cw as f64) * c.fps >= 30.0 { 1 } else if (cw as f64) * c.fps >= 12.0 { 2 } else { 5 };
        let mut sec = (c.from / c.fps).floor() as i64;
        while (sec as f64) * c.fps <= c.to.min(c.total) {
            let x = fx(ox, sec as f64 * c.fps, cw);
            let w = (c.fps as f32) * cw;
            if sec % 2 != 0 {
                p.rect_filled(Rect::from_min_size(pos2(x, top), vec2(w, 13.0)), 0.0, soft(pal.text, 0.04));
            }
            if sec % step == 0 {
                let g = p.layout_no_wrap(format!("{sec}s"), env.font(700, 10.0), pal.muted);
                p.with_clip_rect(Rect::from_min_size(pos2(x, top), vec2(w, 13.0)).intersect(rect)).galley(pos2(x + 4.0, top + 6.5 - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            }
            hbar(p, x, x + w, top + 12.0, 1.0, pal.line_soft);
            sec += 1;
        }
    }
    // The picked clip's frames, and the onion skin's frames either side of this one.
    if let Some((a, b)) = c.clip {
        p.rect_filled(Rect::from_min_size(pos2(fx(ox, a, cw), top), vec2(((b - a + 1.0) as f32) * cw, h)), 0.0, soft(pal.sunny, 0.22));
    }
    if c.ui.onion.enabled {
        let doc_len = c.length;
        let shade = |a: f64, b: f64, colour: Color32| {
            let lo = a.max(0.0);
            let hi = b.min(doc_len - 1.0);
            if hi >= lo {
                p.rect_filled(Rect::from_min_size(pos2(fx(ox, lo, cw), top), vec2(((hi - lo + 1.0) as f32) * cw, h)), 0.0, soft(colour, 0.42));
            }
        };
        let o = &c.ui.onion;
        let (bc, ac) = (crate::app::shell::theme::parse_hex(&o.before_color).unwrap_or(pal.sky), crate::app::shell::theme::parse_hex(&o.after_color).unwrap_or(pal.rose));
        let look = crate::app::canvas::onion::OnionLook { before: o.before, after: o.after, keys_only: o.keys_only.unwrap_or(false), across_clips: o.across_clips.unwrap_or(false) };
        for (side, a, b) in crate::app::canvas::onion::onion_shading(c.doc, c.ui.frame, &look) {
            shade(a, b, if side == crate::app::canvas::onion::Side::Before { bc } else { ac });
        }
    }
    // A dot on each frame that has a note: filled while one is still open, an empty ring when they are all done.
    for (fr, n) in fl_doc::notes::frames_with_notes(c.doc) {
        if (fr as f64) < c.from || (fr as f64) > c.to || (fr as f64) >= c.total {
            continue;
        }
        let centre = pos2(fx(ox, fr as f64, cw) + cw / 2.0 + 0.5, top + h - 1.0 - 3.5);
        if n.open > 0 {
            p.circle_filled(centre, 3.0, pal.sunny);
        }
        p.circle_stroke(centre, 3.0, Stroke::new(1.0, pal.line));
    }
    // Ticks: a short one at the end of every frame, a longer one at the end of every fifth.
    let bottom = top + h;
    let (f0, f1) = (c.from.max(0.0) as i64, c.to.min(c.total) as i64);
    if cw >= 3.0 {
        for fr in f0..=f1 {
            let x = fx(ox, (fr + 1) as f64, cw) - 1.0;
            vbar(p, x, bottom - 4.0, bottom, 1.0, pal.faint);
        }
    }
    for fr in (f0 - f0 % 5).max(0)..=f1 {
        if (fr + 1) % 5 == 0 {
            let x = fx(ox, (fr + 1) as f64, cw) - 1.0;
            vbar(p, x, bottom - 9.0, bottom, 1.0, pal.muted);
        }
    }
    // Frame numbers, and where each second starts.
    let step = label_step(cw as f64) as i64;
    let num_font = env.font(400, if det { 10.0 } else { 11.0 });
    for fr in f0..=f1 {
        if fr == 0 || (fr + 1) % step == 0 {
            let cx = fx(ox, fr as f64, cw) + cw / 2.0;
            let y = if det { bottom - 7.0 - 6.0 } else { top + 3.0 + 6.0 };
            p.text(pos2(cx, y), Align2::CENTER_CENTER, format!("{}", fr + 1), num_font.clone(), pal.muted);
        }
        if fr > 0 && (fr as f64) % c.fps == 0.0 {
            let x = fx(ox, fr as f64, cw);
            if det {
                vbar(p, x, top, bottom, 1.0, soft(pal.sunny_deep, 0.7));
            } else {
                vbar(p, x, bottom - 13.0, bottom, 2.0, pal.sunny_deep);
                if (cw as f64) * c.fps >= 36.0 {
                    p.text(pos2(x + 4.0, bottom - 6.0), Align2::LEFT_CENTER, format!("{}s", num_text(fr as f64 / c.fps)), env.font(400, 10.0), pal.muted);
                }
            }
        }
    }
    // The play range: frames outside it are dimmed, with a bracket at each end.
    if let Some((a, b)) = in_out_range(c.doc) {
        let dim = soft(pal.bg, 0.72);
        p.rect_filled(Rect::from_min_max(pos2(ox, top), pos2(fx(ox, a, cw), bottom)), 0.0, dim);
        p.rect_filled(Rect::from_min_max(pos2(fx(ox, b + 1.0, cw), top), pos2(fx(ox, end, cw).max(fx(ox, b + 1.0, cw)), bottom)), 0.0, dim);
        let green = pal.mint;
        let l = fx(ox, a, cw) - 1.0;
        p.rect_stroke(Rect::from_min_max(pos2(l, top + 2.0), pos2(l + 8.0, bottom - 2.0)), egui::CornerRadius { nw: 3, sw: 3, ne: 0, se: 0 }, Stroke::new(2.0, green), StrokeKind::Inside);
        p.rect_filled(Rect::from_min_max(pos2(l + 6.0, top + 2.0), pos2(l + 8.0, bottom - 2.0)), 0.0, pal.panel);
        let r = fx(ox, b + 1.0, cw) - 7.0;
        p.rect_stroke(Rect::from_min_max(pos2(r, top + 2.0), pos2(r + 8.0, bottom - 2.0)), egui::CornerRadius { nw: 0, sw: 0, ne: 3, se: 3 }, Stroke::new(2.0, green), StrokeKind::Inside);
        p.rect_filled(Rect::from_min_max(pos2(r, top + 2.0), pos2(r + 2.0, bottom - 2.0)), 0.0, pal.panel);
    }
    // Past the end, and the handle to drag the end by.
    let ex = fx(ox, end, cw);
    p.rect_filled(Rect::from_min_max(pos2(ex, top), pos2(right.max(ex), bottom)), 0.0, soft(pal.bg, 0.55));
    vbar(p, ex, top, bottom, 1.0, pal.line);
    p.rect_filled(Rect::from_min_size(pos2(ex - 7.0 + 5.0, top + 4.0), vec2(4.0, h - 8.0)), 2.0, pal.sunny);
    hbar(p, rect.left(), right, bottom - 1.0, 1.0, pal.line_soft);
}

fn num_text(x: f64) -> String {
    fl_geom::js::num_to_string(x)
}

// ---------------------------------------------------------------- markers and clips

pub fn paint_markers(env: &mut Env, p: &Painter, c: &GridCtx, ox: f32, top: f32, right: f32) {
    let pal = env.pal;
    let (cw, h) = (c.cw, c.sizes.marks_h);
    p.rect_filled(Rect::from_min_max(pos2(ox.max(p.clip_rect().left()), top), pos2(right, top + h)), 0.0, pal.panel);
    let markers = list(c.doc, "markers");
    if markers.is_empty() {
        p.text(pos2(fx(ox, c.from.max(0.0), cw) + 8.0, top + h / 2.0), Align2::LEFT_CENTER, "Markers: double-click to name a moment", env.font(400, if c.detailed { 10.0 } else { 11.0 }), pal.faint);
    }
    for m in markers {
        let fr = f(m, "frame");
        if fr < c.from || fr > c.to {
            continue;
        }
        let x = fx(ox, fr, cw);
        let (my, mh) = if c.detailed { (top + 1.0, 15.0) } else { (top + 2.0, 16.0) };
        let name = s_or_empty(m, "name");
        let g = p.layout_no_wrap(name.to_string(), env.font(400, 11.0), pal.text);
        let w = (g.size().x + 3.0 + 12.0 + 3.0 + 6.0).min(150.0);
        let r = Rect::from_min_size(pos2(x, my), vec2(w, mh));
        p.rect_filled(r, egui::CornerRadius { nw: 0, sw: 0, ne: env.radius() as u8, se: env.radius() as u8 }, mix(pal.peach, pal.panel, 0.28));
        p.rect_filled(Rect::from_min_size(pos2(x - 1.0, my), vec2(2.0, mh + 3.0)), 0.0, pal.peach);
        env.icon(p, "marker", pos2(x + 9.0, my + mh / 2.0), 12.0, pal.peach);
        p.with_clip_rect(r).galley(pos2(x + 17.0, my + mh / 2.0 - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    }
    hbar(p, ox.max(p.clip_rect().left()), right, top + h - 1.0, 1.0, pal.line_soft);
}

pub fn paint_clips(env: &mut Env, p: &Painter, c: &GridCtx, ox: f32, top: f32, right: f32, picked: Option<&str>) {
    let pal = env.pal;
    let (cw, h) = (c.cw, c.sizes.clips_h);
    p.rect_filled(Rect::from_min_max(pos2(ox.max(p.clip_rect().left()), top), pos2(right, top + h)), 0.0, pal.panel);
    let clips = list(c.doc, "clips");
    if clips.is_empty() {
        p.text(pos2(fx(ox, c.from.max(0.0), cw) + 8.0, top + h / 2.0), Align2::LEFT_CENTER, "Clips: drag across frames to make one, like idle or run", env.font(400, if c.detailed { 10.0 } else { 11.0 }), pal.faint);
    }
    for cl in clips {
        let (a, b) = (f(cl, "start"), f(cl, "end"));
        if b < c.from || a > c.to {
            continue;
        }
        let bx = chip_box(a, b, cw as f64);
        let (cy, ch) = if c.detailed { (top + 1.0, 15.0) } else { (top + 2.0, 18.0) };
        let r = Rect::from_min_size(pos2(ox + bx.left as f32, cy), vec2(bx.width as f32, ch));
        let on = picked == s(cl, "id");
        let radius = if bx.mode == ChipMode::Bar { 2.0 } else { env.radius() };
        p.rect_filled(r, radius, if on { pal.chosen_bg } else { mix(pal.sky, pal.panel, 0.28) });
        p.rect_stroke(r, radius, Stroke::new(1.0, if on { pal.sunny_deep } else { soft(pal.sky, 0.6) }), StrokeKind::Inside);
        let ink = if on { pal.chosen_fg } else { pal.text };
        let q = p.with_clip_rect(r);
        match bx.mode {
            ChipMode::Full => {
                q.text(pos2(r.left() + 5.0, r.center().y), Align2::LEFT_CENTER, s_or_empty(cl, "name"), env.font(400, 11.0), ink);
                // How it plays, at the right: forward is plain, then back, back and forth, then loop or times.
                let mut x = r.right() - 6.0;
                let dir = s_or_empty(cl, "direction");
                if has(cl, "loop") {
                    env.icon(&q, "loop", pos2(x - 5.5, r.center().y), 11.0, soft(ink, 0.8));
                    x -= 15.0;
                } else if f(cl, "repeat") > 1.0 {
                    let t = q.layout_no_wrap(format!("x{}", num_text(f(cl, "repeat"))), env.font(700, 10.0), soft(ink, 0.85));
                    q.galley(pos2(x - t.size().x, r.center().y - t.size().y / 2.0), t.clone(), Color32::PLACEHOLDER);
                    x -= t.size().x + 4.0;
                }
                if dir == "pingpong" || dir == "pingpong-reverse" {
                    env.icon(&q, "pingpong", pos2(x - 5.5, r.center().y), 11.0, soft(ink, 0.8));
                } else if dir == "reverse" {
                    env.icon(&q, "play", pos2(x - 5.0, r.center().y), 10.0, soft(ink, 0.8));
                }
            }
            ChipMode::Icon => env.icon(&q, "clip", r.center(), 11.0, soft(ink, 0.8)),
            ChipMode::Bar => {}
        }
    }
    hbar(p, ox.max(p.clip_rect().left()), right, top + h - 1.0, 1.0, pal.line_soft);
}

// ---------------------------------------------------------------- the rows

/// Draws the rows in `win`: backgrounds, the grid lines over them, then each row's drawings.
pub fn paint_rows(env: &mut Env, p: &Painter, c: &GridCtx, ox: f32, oy: f32, win: RowWindow) {
    let pal = env.pal;
    let rows = &c.layout.rows;
    if rows.is_empty() || win.hi < win.lo {
        return;
    }
    let (lo, hi) = (win.lo as usize, win.hi as usize);
    let clip = p.clip_rect();
    let top_y = oy + rows[lo].y as f32;
    let bot_y = oy + (rows[hi].y + rows[hi].h) as f32;
    let layers = layers_of(c.doc);
    for r in &rows[lo..=hi] {
        let y = oy + r.y as f32;
        let (x0, x1) = (clip.left(), clip.right());
        p.rect_filled(Rect::from_min_max(pos2(x0, y), pos2(x1, y + r.h as f32)), 0.0, row_background(pal, c, r, layers));
    }
    paint_lines(p, c, pal, ox, top_y, bot_y);
    for r in &rows[lo..=hi] {
        let y = oy + r.y as f32;
        match &r.kind {
            RowKind::Folder { .. } => {}
            RowKind::Prop { layer, track, .. } => paint_prop_row(p, c, pal, &layers[*layer], track, ox, y, r.h as f32),
            RowKind::Layer { layer, tracks, open, .. } => {
                let l = &layers[*layer];
                let fx_tracks: Option<&[Track]> = if *open { None } else { Some(tracks.as_slice()) };
                if c.detailed { paint_detail_row(env, p, c, l, fx_tracks, ox, y, r.h as f32) } else { paint_clean_row(env, p, c, l, ox, y) }
            }
        }
        hbar(p, clip.left(), clip.right(), y + r.h as f32 - 1.0, 1.0, pal.line_soft);
    }
}

fn row_background(pal: &Palette, c: &GridCtx, r: &LayoutRow, layers: &[Value]) -> Color32 {
    match &r.kind {
        RowKind::Folder { .. } => mix(pal.grape, pal.panel_2, 0.08),
        RowKind::Prop { .. } => mix(pal.panel, pal.panel_2, 0.55),
        RowKind::Layer { layer, half, .. } => {
            let l = &layers[*layer];
            let active = c.active_id == s(l, "id") || half.is_some_and(|h| c.active_id == s(&layers[h], "id"));
            if active {
                if c.detailed { mix(layer_colour(pal, &layer_colour_name(l)), pal.panel_2, 0.08) } else { mix(pal.sunny, pal.panel_2, 0.07) }
            } else if has(l, "locked") {
                mix(pal.faint, pal.panel_2, 0.10)
            } else {
                pal.panel_2
            }
        }
    }
}

/// The lines between frames, every fifth frame, and (detailed) every second, over all the rows at once.
fn paint_lines(p: &Painter, c: &GridCtx, pal: &Palette, ox: f32, y0: f32, y1: f32) {
    let cw = c.cw;
    let (f0, f1) = (c.from.max(0.0) as i64, c.to.min(c.total) as i64);
    if cw >= 3.0 {
        let col = soft(pal.line_soft, 0.7);
        for fr in f0..=f1 {
            vbar(p, fx(ox, (fr + 1) as f64, cw) - 1.0, y0, y1, 1.0, col);
        }
    }
    if cw * 5.0 >= 3.0 {
        for fr in (f0 - f0 % 5)..=f1 {
            if (fr + 1) % 5 == 0 {
                vbar(p, fx(ox, (fr + 1) as f64, cw) - 1.0, y0, y1, 1.0, pal.line);
            }
        }
    }
    if c.detailed {
        let fps = c.fps.max(1.0) as i64;
        let mut fr = f0 - f0 % fps;
        while fr <= f1 {
            vbar(p, fx(ox, fr as f64, cw), y0, y1, 1.0, soft(pal.sunny_deep, 0.45));
            fr += fps;
        }
    }
}

/// A rectangle with a 1px inside outline, like `box-shadow: inset 0 0 0 1px`.
fn boxed(p: &Painter, r: Rect, radius: f32, fill: Color32, edge: Option<Color32>) {
    p.rect_filled(r, radius, fill);
    if let Some(e) = edge {
        p.rect_stroke(r, radius, Stroke::new(1.0, e), StrokeKind::Inside);
    }
}

fn diamond(p: &Painter, centre: Pos2, size: f32, fill: Color32, edge: Color32, w: f32) {
    // The CSS box is turned 45 degrees: its corners reach size * 0.707 either way.
    let r = size * std::f32::consts::FRAC_1_SQRT_2;
    p.add(Shape::convex_polygon(vec![pos2(centre.x, centre.y - r), pos2(centre.x + r, centre.y), pos2(centre.x, centre.y + r), pos2(centre.x - r, centre.y)], fill, Stroke::new(w, edge)));
}

/// The cels of a layer with any part on the frames across, as `(index, start, length)`.
fn shown_cels(layer: &Value, from: f64, to: f64) -> Vec<(usize, f64, f64)> {
    let mut out = Vec::new();
    for (i, cel) in list(layer, "cels").iter().enumerate() {
        let (start, length) = (f(cel, "start"), f(cel, "length"));
        if start > to {
            break;
        }
        if start + length >= from {
            out.push((i, start, length));
        }
    }
    out
}

/// The easing as a little curve, drawn inside a tween span.
fn ease_curve(p: &Painter, tween: Option<&Value>, x: f32, y: f32, width: f32, height: f32, colour: Color32) {
    let n = ((width / 5.0).round() as i32).clamp(6, 40);
    let mut tw = serde_json::Map::new();
    tw.insert("ease".into(), tween.and_then(|t| t.get("ease")).cloned().unwrap_or_else(|| json!("linear")));
    if let Some(sl) = tween.and_then(|t| t.get("slice")) {
        tw.insert("slice".into(), sl.clone());
    }
    let tw = Value::Object(tw);
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let v = tween_ease(&tw, t) as f32;
            pos2(x + (t as f32) * width, y + 1.0 + (height - 2.0) * (1.0 - v))
        })
        .collect();
    p.add(Shape::line(pts, Stroke::new(1.6, colour)));
}

fn dashed(p: &Painter, x0: f32, x1: f32, y: f32, colour: Color32) {
    let mut x = x0;
    while x < x1 {
        p.line_segment([pos2(x, y), pos2((x + 3.0).min(x1), y)], Stroke::new(1.5, colour));
        x += 6.0;
    }
}

/// The mark on a block whose drawing is shown in more than one place: a link and how many places.
pub fn paint_shared_mark(env: &mut Env, p: &Painter, use_: &DrawingUse, x: f32, cy: f32) {
    let pal = env.pal;
    let g = p.layout_no_wrap(format!("{}", use_.total), env.font(800, 10.0), pal.panel);
    let w = 4.0 + 10.0 + 2.0 + g.size().x + 4.0;
    p.rect_filled(Rect::from_min_size(pos2(x, cy - 7.0), vec2(w, 14.0)), 7.0, soft(pal.text, 0.88));
    env.icon(p, "link", pos2(x + 4.0 + 5.0, cy), 10.0, pal.panel);
    p.galley(pos2(x + 4.0 + 10.0 + 2.0, cy - g.size().y / 2.0), g, Color32::PLACEHOLDER);
}

fn names(env: &mut Env, p: &Painter, c: &GridCtx, layer: &Value, pieces: &[(CelPiece, usize)], ox: f32, y: f32, h: f32) {
    let cels = list(layer, "cels");
    let det: Vec<&(CelPiece, usize)> = pieces.iter().filter(|(pc, _)| !pc.dense).collect();
    for (k, (_pc, ci)) in det.iter().enumerate() {
        let cel = &cels[*ci];
        let name = s_or_empty(cel, "name");
        if name.is_empty() {
            continue;
        }
        let next = det.get(k + 1).map(|(_, n)| f(&cels[*n], "start"));
        let (left, width) = cel_label_box(f(cel, "start"), f(cel, "length"), next, c.cw as f64);
        if width < MIN_LABEL_W {
            continue;
        }
        let g = p.layout_no_wrap(name.to_string(), env.font(400, 11.0), env.pal.text);
        let w = (g.size().x + 8.0).min(width as f32);
        let r = Rect::from_min_size(pos2(ox + left as f32, y + h / 2.0 - 7.5), vec2(w, 15.0));
        p.rect_filled(r, env.radius(), soft(env.pal.panel_2, 0.78));
        p.with_clip_rect(r).galley(pos2(r.left() + 4.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    }
}

/// One layer's row on the detailed look: keys (a solid cell with a diamond), holds (a band with an end cap), tweens (an arrow
/// with the easing), and the small diamonds of effect keys while the layer is folded.
fn paint_detail_row(env: &mut Env, p: &Painter, c: &GridCtx, layer: &Value, fx_tracks: Option<&[Track]>, ox: f32, y: f32, h: f32) {
    let pal = env.pal;
    let cw = c.cw;
    let lc = layer_colour(pal, &layer_colour_name(layer));
    let hidden = !has(layer, "visible");
    let fade = |col: Color32| if hidden { with_alpha(col, 0.4) } else { col };
    let cels = list(layer, "cels");
    let shown = shown_cels(layer, c.from, c.to);
    let spans: Vec<(f64, f64)> = shown.iter().map(|&(_, a, b)| (a, b)).collect();
    let pieces: Vec<(CelPiece, usize)> = thin_cels(&spans, cw as f64).into_iter().map(|pc| { let ci = shown[pc.idx].0; (pc, ci) }).collect();
    let lid = s_or_empty(layer, "id");
    for (pc, ci) in &pieces {
        let cel = &cels[*ci];
        let (left, right) = (ox + pc.left as f32, ox + pc.right as f32);
        let w = right - left;
        let body = Rect::from_min_max(pos2(left, y + 4.0), pos2(right, y + h - 4.0));
        if pc.dense {
            p.rect_filled(body, 1.0, fade(mix(pal.cel_key, pal.panel_2, 0.7)));
            continue;
        }
        let tween = cel.get("tween").filter(|t| fl_doc::jv::truthy(Some(t)));
        let tweened = tween.is_some() && next_key(layer, *ci).is_some();
        let shape = tween.is_some_and(|t| s(t, "kind") == Some("shape"));
        let length = f(cel, "length");
        let auto = has(cel, "autoHold") && length > 1.0;
        let (fill, edge) = if tweened && shape {
            (mix(pal.mint, pal.panel_2, 0.20), soft(pal.mint, 0.5))
        } else if tweened {
            (mix(pal.grape, pal.panel_2, 0.20), soft(pal.grape, 0.45))
        } else {
            (mix(lc, pal.panel_2, 0.26), soft(lc, 0.4))
        };
        if auto {
            // Carried on by itself until the next drawing: a paler block with stripes, so a hold you chose still stands out, and a line
            // running from the drawing to the end of the hold, so you can see it carries on.
            if tweened {
                boxed(p, body, 3.0, fade(fill), Some(fade(edge)));
            } else {
                boxed(p, body, 3.0, fade(mix(lc, pal.panel_2, 0.12)), Some(fade(soft(lc, 0.3))));
            }
            let q = p.with_clip_rect(body.intersect(p.clip_rect()));
            let mut x = body.left() - body.height();
            while x < body.right() {
                q.line_segment([pos2(x, body.bottom()), pos2(x + body.height(), body.top())], Stroke::new(2.0, fade(soft(lc, 0.22))));
                x += 8.0;
            }
            if !tweened && w - cw > 16.0 {
                let cy = y + h / 2.0;
                p.line_segment([pos2(left + cw + 2.0, cy), pos2(right - 2.0 - cw.min(7.0), cy)], Stroke::new(2.0, fade(mix(lc, pal.text, 0.55))));
            }
        } else {
            boxed(p, body, 3.0, fade(fill), Some(fade(edge)));
        }
        // The key: a full height cell with a diamond.
        let kw = cw.min(w);
        let kr = Rect::from_min_size(pos2(left, y), vec2(kw, h));
        let key_ref = cel_ref(lid, s_or_empty(cel, "id"));
        let on = c.picked.contains(&key_ref);
        p.rect_filled(kr, 3.0, fade(mix(lc, pal.panel_2, 0.78)));
        if on && w > kw + 1.0 {
            // The whole of a picked drawing is ringed, not just its key, so a pick of several reads at a glance.
            p.rect_stroke(body, 3.0, Stroke::new(1.5, soft(pal.chosen_bg, 0.8)), StrokeKind::Inside);
        }
        if on {
            p.rect_stroke(kr, 3.0, Stroke::new(2.0, pal.chosen_bg), StrokeKind::Inside);
        }
        if cw >= 4.0 {
            let d = (cw * 0.42).clamp(5.0, 10.0);
            if on {
                diamond(p, kr.center(), d + 3.0, soft(pal.chosen_bg, 0.55), Color32::TRANSPARENT, 0.0);
                diamond(p, kr.center(), d, pal.chosen_bg, pal.chosen_fg, 1.5);
            } else {
                diamond(p, kr.center(), d, fade(Color32::WHITE), fade(mix(lc, Color32::BLACK, 0.6)), 1.5);
            }
        }
        // The corner tick of a drawing that sits somewhere other than where it was drawn.
        if cel.get("offset").is_some_and(|o| fl_doc::jv::truthy(Some(o))) && w > 12.0 {
            let (rx, by) = (kr.right(), kr.bottom());
            p.add(Shape::convex_polygon(vec![pos2(rx, by), pos2(rx, by - 7.0), pos2(rx - 7.0, by)], mix(lc, Color32::BLACK, 0.65), Stroke::NONE));
        }
        let cy = y + h / 2.0;
        if tweened && w - cw > 26.0 {
            let arrow = if shape { mix(pal.mint, pal.text, 0.75) } else { pal.grape };
            let (x0, x1) = (left + cw, right);
            p.line_segment([pos2(x0 + 3.0, cy), pos2(x1 - 8.0, cy)], Stroke::new(1.5, fade(soft(arrow, 0.55))));
            p.add(Shape::convex_polygon(vec![pos2(x1 - 8.0, cy - 4.0), pos2(x1 - 2.0, cy), pos2(x1 - 8.0, cy + 4.0)], fade(arrow), Stroke::NONE));
            ease_curve(p, tween, x0 + 4.0, cy - 6.0, (w - cw - 10.0).max(8.0), 12.0, fade(arrow));
        } else if tween.is_some() && !tweened && w - cw > 12.0 {
            dashed(p, left + cw + 3.0, right - 8.0, cy, fade(soft(pal.grape, 0.6)));
        }
        if !tweened && length > 1.0 {
            // Where a hold ends: a small hollow box, like the end of an exposure.
            let wd = cw.min(10.0).min(7.0);
            let r = Rect::from_min_max(pos2(right - 2.0 - wd, y + 8.0), pos2(right - 2.0, y + h - 8.0));
            p.rect_filled(r, 2.0, fade(pal.panel_2));
            p.rect_stroke(r, 2.0, Stroke::new(1.5, fade(mix(lc, pal.text, 0.7))), StrokeKind::Inside);
        }
        if let Some(u) = c.shared.get(s_or_empty(cel, "drawingId")) {
            p.rect_filled(Rect::from_min_max(pos2(body.left(), body.bottom() - 3.0), pos2(body.right(), body.bottom())), 1.0, soft(pal.text, 0.85));
            if mark_fits(w as f64, (cw + 3.0) as f64) {
                paint_shared_mark(env, p, u, left + cw + 3.0, cy);
            }
        }
    }
    names(env, p, c, layer, &pieces, ox, y, h);
    // Effect keys on a folded layer: small diamonds along the bottom edge.
    if let Some(tracks) = fx_tracks {
        for t in tracks.iter().filter(|t| t.id.starts_with("fx-")) {
            for k in t.keys.iter().filter(|k| k.frame >= c.from && k.frame <= c.to) {
                let on = c.picked.contains(&k.r#ref);
                let ctr = pos2(fx(ox, k.frame + 0.5, cw), y + h - 3.0 - 5.0);
                if on {
                    diamond(p, ctr, 10.0, pal.chosen_bg, pal.chosen_fg, 1.0);
                } else {
                    diamond(p, ctr, 7.0, pal.sunny_deep, mix(pal.sunny_deep, Color32::BLACK, 0.5), 1.0);
                }
            }
        }
    }
}

/// A property row under an opened layer: its keys as diamonds, with a line (and the easing) where it changes smoothly.
fn paint_prop_row(p: &Painter, c: &GridCtx, pal: &Palette, layer: &Value, track: &Track, ox: f32, y: f32, h: f32) {
    let cw = c.cw;
    let lc = layer_colour(pal, &layer_colour_name(layer));
    let hidden = !has(layer, "visible");
    let fade = |col: Color32| if hidden { with_alpha(col, 0.4) } else { col };
    let cy = y + h / 2.0;
    for sp in track.spans.iter().filter(|sp| sp.to >= c.from && sp.from <= c.to) {
        let x0 = fx(ox, sp.from + 0.5, cw);
        let w = ((sp.to - sp.from) as f32) * cw;
        if sp.kind == super::tracks::SpanKind::Even {
            let mut x = x0;
            while x < x0 + w {
                p.circle_filled(pos2(x + 1.0, cy), 1.0, fade(soft(lc, 0.6)));
                x += 4.0;
            }
        } else {
            p.rect_filled(Rect::from_min_size(pos2(x0, cy - 1.0), vec2(w, 2.0)), 0.0, fade(soft(lc, 0.45)));
            if w > 30.0 {
                let tw = json!({ "ease": sp.ease.clone().unwrap_or_else(|| json!("linear")), "slice": sp.slice.map(|s| json!([s[0], s[1]])).unwrap_or(Value::Null) });
                let tw = if sp.slice.is_none() { json!({ "ease": tw["ease"] }) } else { tw };
                ease_curve(p, Some(&tw), x0 + 7.0, cy - 5.0, w - 14.0, 10.0, fade(lc));
            }
        }
    }
    for k in track.keys.iter().filter(|k| k.frame >= c.from && k.frame <= c.to) {
        let on = c.picked.contains(&k.r#ref);
        let ctr = pos2(fx(ox, k.frame + 0.5, cw), cy);
        if on {
            diamond(p, ctr, 10.0 + 3.0, soft(pal.chosen_bg, 0.55), Color32::TRANSPARENT, 0.0);
            diamond(p, ctr, 10.0, pal.chosen_bg, pal.chosen_fg, 1.5);
        } else {
            diamond(p, ctr, 10.0, fade(lc), fade(mix(lc, Color32::BLACK, 0.55)), 1.5);
        }
    }
    let _ = h;
}

/// One layer's row on the clean look: plain blocks, a key at the start of each, and a band where it tweens.
fn paint_clean_row(env: &mut Env, p: &Painter, c: &GridCtx, layer: &Value, ox: f32, y: f32) {
    let pal = env.pal;
    let cw = c.cw;
    let hidden = !has(layer, "visible");
    let fade = |col: Color32| if hidden { with_alpha(col, 0.4) } else { col };
    let cels = list(layer, "cels");
    let shown = shown_cels(layer, c.from, c.to);
    let spans: Vec<(f64, f64)> = shown.iter().map(|&(_, a, b)| (a, b)).collect();
    let gap = cel_gap(cw as f64) as f32;
    let h = super::layout::CLEAN_ROW_H as f32;
    let pieces: Vec<(CelPiece, usize)> = thin_cels(&spans, cw as f64).into_iter().map(|pc| { let ci = shown[pc.idx].0; (pc, ci) }).collect();
    for (pc, ci) in &pieces {
        let cel = &cels[*ci];
        let left = ox + pc.left as f32 + gap / 2.0;
        let width = ((pc.right - pc.left) as f32 - gap).max(1.0);
        let body = Rect::from_min_size(pos2(left, y + 3.0), vec2(width, h - 6.0));
        if pc.dense {
            p.rect_filled(body, 1.0, fade(mix(pal.cel_key, pal.panel_2, 0.7)));
            continue;
        }
        let length = f(cel, "length");
        let auto = has(cel, "autoHold") && length > 1.0;
        p.rect_filled(body, env.radius(), fade(if auto { soft(pal.cel_hold, 0.55) } else { pal.cel_hold }));
        // A thin line at the end of each held frame.
        if cw >= 5.0 && length > 1.0 {
            for k in 1..(length as i32) {
                let x = ox + (f(cel, "start") as f32 + k as f32) * cw - 1.0;
                if x > body.left() && x < body.right() {
                    vbar(p, x, body.top(), body.bottom(), 1.0, fade(soft(pal.cel_key, 0.4)));
                }
            }
        }
        let kw = (cw.min(length as f32 * cw) - gap).max(1.0).min(width);
        let kr = Rect::from_min_size(body.min, vec2(kw, body.height()));
        p.rect_filled(kr, env.radius(), fade(pal.cel_key));
        if cw >= 4.0 {
            p.circle_filled(kr.center(), 3.0, fade(pal.raised));
        }
        let tween = cel.get("tween").filter(|t| fl_doc::jv::truthy(Some(t)));
        if tween.is_some() {
            let next = next_key(layer, *ci).is_some();
            let (x0, x1) = (left + cw.min(length as f32 * cw) - 2.0, left + width);
            let cy = body.center().y;
            if next {
                p.rect_filled(Rect::from_min_max(pos2(x0, body.top()), pos2(x1, body.bottom())), 4.0, fade(soft(pal.grape, 0.22)));
                p.line_segment([pos2(x0 + 4.0, cy), pos2(x1 - 7.0, cy)], Stroke::new(2.0, fade(pal.grape)));
                p.add(Shape::convex_polygon(vec![pos2(x1 - 8.0, cy - 4.0), pos2(x1 - 2.0, cy), pos2(x1 - 8.0, cy + 4.0)], fade(pal.grape), Stroke::NONE));
            } else {
                dashed(p, x0 + 4.0, x1 - 7.0, cy, fade(soft(pal.grape, 0.6)));
            }
        }
        if let Some(u) = c.shared.get(s_or_empty(cel, "drawingId")) {
            p.rect_filled(Rect::from_min_max(pos2(body.left(), body.bottom() - 3.0), pos2(body.right(), body.bottom())), 1.0, soft(pal.text, 0.85));
            if mark_fits(width as f64, (kw + 3.0) as f64) {
                paint_shared_mark(env, p, u, left + kw + 3.0, body.center().y);
            }
        }
    }
    names(env, p, c, layer, &pieces, ox, y, h);
}

// ---------------------------------------------------------------- over the top

/// The playhead: a pink line and a soft column on the frame you're on.
pub fn paint_playhead(env: &mut Env, p: &Painter, c: &GridCtx, ox: f32, y0: f32, y1: f32, ruler_top: f32, with_head: bool) {
    let pal = env.pal;
    let x = fx(ox, c.ui.frame, c.cw);
    p.rect_filled(Rect::from_min_max(pos2(x, y0), pos2(x + c.cw, y1)), 0.0, soft(pal.playhead, 0.13));
    let mid = x + c.cw / 2.0;
    p.rect_filled(Rect::from_min_max(pos2(mid - 1.0, y0), pos2(mid + 1.0, y1)), 1.0, pal.playhead);
    if with_head && c.cw >= 18.0 {
        let g = p.layout_no_wrap(format!("{}", c.ui.frame as i64 + 1), env.font(800, 10.0), pal.chosen_fg);
        let w = (g.size().x + 10.0).max(8.0);
        let r = Rect::from_center_size(pos2(mid, ruler_top + 2.0 + 8.0), vec2(w, 16.0));
        p.rect_filled(r, 8.0, pal.playhead);
        p.galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    } else if with_head {
        // Too narrow for a number: a small flag so the head is still there.
        p.rect_filled(Rect::from_center_size(pos2(mid, ruler_top + 6.0), vec2(8.0, 10.0)), 4.0, pal.playhead);
    }
}

/// The ring round the row the keys are working on, at the playhead.
pub fn paint_cursor(p: &Painter, c: &GridCtx, pal: &Palette, ox: f32, y: f32, h: f32) {
    let x = fx(ox, c.ui.frame, c.cw);
    p.rect_stroke(Rect::from_min_size(pos2(x, y), vec2(c.cw, h)), if c.detailed { 3.0 } else { 8.0 }, Stroke::new(2.0, pal.playhead), StrokeKind::Inside);
}

/// A faint dashed line down through the rows from each marker, so keys line up with it (detailed look).
pub fn paint_marker_lines(p: &Painter, c: &GridCtx, pal: &Palette, ox: f32, y0: f32, y1: f32) {
    for m in list(c.doc, "markers") {
        let fr = f(m, "frame");
        if fr < c.from || fr > c.to {
            continue;
        }
        let x = fx(ox, fr, c.cw);
        let mut y = y0;
        while y < y1 {
            p.line_segment([pos2(x, y), pos2(x, (y + 3.0).min(y1))], Stroke::new(1.0, soft(pal.peach, 0.7)));
            y += 6.0;
        }
    }
}

/// The animation's end, past which is slack: shaded, with a line at the edge.
pub fn paint_beyond(p: &Painter, c: &GridCtx, pal: &Palette, ox: f32, y0: f32, y1: f32, right: f32) {
    let x = fx(ox, c.length, c.cw);
    p.rect_filled(Rect::from_min_max(pos2(x, y0), pos2(right.max(x), y1)), 0.0, soft(pal.bg, 0.55));
    vbar(p, x, y0, y1, 1.0, pal.line);
}

pub fn f_len(doc: &Value) -> f64 {
    f_or(doc, "length", 1.0)
}
