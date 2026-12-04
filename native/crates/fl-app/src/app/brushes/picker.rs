//! The brush picker (`src/brushes/BrushPicker.tsx`, `BrushPickerPanel.tsx`): one button in the brush options that drops a list of every brush by
//! group, with your favourites and the ones you used lately on top. Each brush is a row with a stroke drawn across it (the half for the kind
//! of layer you are on), a Row size slider, one column or two, and a search box. It is the same list and the same picker on a vector layer and
//! a pixel layer. Pick one and it goes in the brush in use.

use super::samples;
use super::{Library, Listed, Side};
use crate::app::controls::{self, Skin, SliderSpec};
use crate::app::dock::panel::PanelCx;
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::{layout, layout_fit, select_height};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Id, Key, Modifiers, Order, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::brush_library as lib;
use std::rc::Rc;

#[derive(Default)]
pub struct State {
    /// Where the picker button is, when the list is open.
    pub open: Option<Rect>,
    /// The list was opened from the tool bar's button, which is the one that draws it (the panel's has one too).
    pub from_bar: bool,
    /// A command asked for the picker: it opens the next time the button is drawn.
    /// How many more frames to keep asking (the options may not be on screen the first frame).
    pub wanted: u8,
    query: String,
    /// The sections that are open (`group:<name>`, `favourites`, `recent`). None: only the group the brush in use is in.
    opened: Option<Vec<String>>,
    first: bool,
    /// Bring the group the brush in use is in into view, once, when the list opens.
    scroll: bool,
    /// The row the arrow keys are on (not picked until Enter), the rows as last drawn from top to bottom, and whether to bring the row into view.
    hot: Option<String>,
    order: Vec<String>,
    scroll_hot: bool,
    search_focus: bool,
}

/// Where the arrow keys, Page Up and Down, Home and End take the hot row among `n` rows (`moveHot`). None when the key is not one of them.
pub fn move_hot(at: Option<usize>, n: usize, key: Key, search_focus: bool) -> Option<usize> {
    if n == 0 {
        return None;
    }
    let last = n - 1;
    let at = at.unwrap_or(usize::MAX);
    Some(match key {
        Key::ArrowDown => if at == usize::MAX { 0 } else { (at + 1).min(last) },
        Key::ArrowUp => if at == usize::MAX { 0 } else { at.saturating_sub(1) },
        Key::PageDown => if at == usize::MAX { 0 } else { (at + 8).min(last) },
        Key::PageUp => if at == usize::MAX { 0 } else { at.saturating_sub(8) },
        Key::Home if !search_focus => 0,
        Key::End if !search_focus => last,
        _ => return None,
    })
}

/// With this many brushes or fewer the picker is a plain list: no search, no groups.
const SMALL_LIBRARY: usize = 8;
const RECENT_SHOWN: usize = 5;
const WIDTH: f32 = 400.0;

fn group_of(p: &Listed) -> String {
    if p.builtin {
        if p.group.is_empty() { lib::STARTERS_GROUP.to_string() } else { p.group.clone() }
    } else if p.group.is_empty() {
        lib::MY_GROUP.to_string()
    } else {
        p.group.clone()
    }
}

fn group_key(name: &str) -> String {
    format!("group:{}", name.to_lowercase())
}

/// My brushes first, then the groups that come with Frameling in their own order, then groups of your own by name. A pixel layer puts the
/// pixel groups first; a vector layer the vector ones. Groups the two sides share (Pencils, Pens...) take the place they have on the side shown.
fn group_order(name: &str, side: Side) -> usize {
    if name == lib::MY_GROUP {
        return 0;
    }
    if name == lib::STARTERS_GROUP {
        return 1;
    }
    let vector = super::vector_groups();
    let pixel = crate::app::draw::dab::starters::all().groups.clone();
    let order: Vec<String> = if side == Side::Pixel { pixel.into_iter().chain(vector).collect() } else { vector.into_iter().chain(pixel).collect() };
    2 + order.iter().position(|g| g.eq_ignore_ascii_case(name)).unwrap_or(order.len())
}

/// The groups and what each holds, in the order the picker lists them.
pub fn groups_of(all: &[Listed], side: Side) -> Vec<(String, Vec<Listed>)> {
    let mut out: Vec<(String, Vec<Listed>)> = Vec::new();
    for p in all {
        let g = group_of(p);
        match out.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(&g)) {
            Some((_, v)) => v.push(p.clone()),
            None => out.push((g, vec![p.clone()])),
        }
    }
    out.sort_by(|a, b| group_order(&a.0, side).cmp(&group_order(&b.0, side)).then_with(|| a.0.cmp(&b.0)));
    out
}

/// Search as people expect: every word, anywhere in the name or the group, capitals ignored. Name matches come first.
pub fn search(all: &[Listed], query: &str) -> Vec<Listed> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
    if words.is_empty() {
        return all.to_vec();
    }
    let (mut in_name, mut in_group) = (Vec::new(), Vec::new());
    for p in all {
        let name = p.name.to_lowercase();
        let text = format!("{name} {}", group_of(p).to_lowercase());
        if words.iter().all(|w| text.contains(w)) {
            if words.iter().all(|w| name.contains(w)) { in_name.push(p.clone()) } else { in_group.push(p.clone()) }
        }
    }
    in_name.extend(in_group);
    in_name
}

/// How tall the stroke is in the preview that doubles as the picker button.
pub const PREVIEW_H: f32 = 64.0;
/// The strip under the stroke that names the brush.
const NAME_H: f32 = 28.0;
/// How wide the stroke is in the tool bar's brush button.
const BAR_STROKE_W: f32 = 78.0;

/// Draws the brush's stroke into a rectangle of the button's own box.
pub type Paint<'a> = &'a mut dyn FnMut(&Ui, Rect);

/// The brush button, as a preview: which brush is in use, and the list when it is open (true when a brush was picked). The brush's own stroke drawn in a box with its name in a strip underneath, and clicking anywhere on it drops the
/// list. This is the one brush control on a panel: there is no second choice for the tip.
pub fn preview_button(lib_: &Rc<Library>, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, paint: Paint<'_>) -> bool {
    button_with(lib_, ui, cx, s, Some(paint), false)
}

/// The same button on one line, for the tool bar: a short stretch of the stroke, then the name, in the width it is given.
pub fn bar_button(lib_: &Rc<Library>, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, paint: Paint<'_>) -> bool {
    button_with(lib_, ui, cx, s, Some(paint), true)
}

/// The stroke of the pixel brush in use, for a panel that has no picture of it of its own (soft paint, chalk and charcoal).
pub fn pixel_paint(lib_: &Rc<Library>, ui: &Ui, ink: [u8; 3], rect: Rect) {
    let ppp = ui.ctx().pixels_per_point();
    let spec = lib_.current_spec();
    let (pw, ph) = ((rect.width() * ppp).round().max(1.0) as u32, (rect.height() * ppp).round().max(1.0) as u32);
    let sheet = lib_.sheet_paper();
    let key = samples::key_of("pv", &spec, pw, ph, ink, &format!("{sheet:?}"));
    let id = lib_.samples.borrow_mut().texture(ui.ctx(), key, || samples::pixel_stroke_at(&spec, pw, ph, ppp as f64, ink, sheet), false);
    ui.painter().with_clip_rect(rect).image(id, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

fn button_with(lib_: &Rc<Library>, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, mut paint: Option<Paint<'_>>, bar: bool) -> bool {
    let side = lib_.side();
    let (lit, changed) = lib_.state(side);
    let current = lit.as_deref().and_then(|id| lib_.find(id)).map(|p| p.name).unwrap_or_else(|| "Your own brush".to_string());
    let current = if changed { format!("{current} (changed)") } else { current };
    let w = ui.available_width();
    let name_h = if paint.is_some() { NAME_H } else { select_height(s.look) };
    let h = if bar { crate::app::controls::inline::ROW_H } else if paint.is_some() { PREVIEW_H + name_h } else { name_h };
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    crate::app::shell::pointer::hand(&resp);
    let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
    let wanted = {
        let mut p = lib_.picker.borrow_mut();
        let w = p.wanted > 0;
        p.wanted = p.wanted.saturating_sub(1);
        w
    };
    let open = lib_.picker.borrow().open.is_some() && lib_.picker.borrow().from_bar == bar;
    let p = ui.painter().clone();
    p.rect_filled(r, rad, s.pal.panel_2);
    // In the bar the stroke sits at the left and the name beside it; on a panel the stroke is above and the name in a strip under it.
    let strip = if bar { Rect::from_min_max(pos2(r.left() + BAR_STROKE_W, r.top()), r.max) } else { Rect::from_min_max(pos2(r.left(), r.bottom() - name_h), r.max) };
    if let Some(paint) = paint.as_mut() {
        let area = if bar { Rect::from_min_max(r.min, pos2(strip.left(), r.bottom())) } else { Rect::from_min_max(r.min, pos2(r.right(), strip.top())) };
        if ui.is_rect_visible(r) {
            paint(ui, area);
        }
        if bar {
            p.line_segment([pos2(strip.left(), r.top() + 1.0), pos2(strip.left(), r.bottom() - 1.0)], Stroke::new(1.0, s.pal.line_soft));
        } else {
            p.line_segment([pos2(r.left() + 1.0, strip.top()), pos2(r.right() - 1.0, strip.top())], Stroke::new(1.0, s.pal.line_soft));
        }
    }
    p.rect_stroke(r, rad, Stroke::new(1.0, if open || resp.hovered() { s.pal.accent } else if paint.is_some() { s.pal.line_soft } else { s.pal.line }), StrokeKind::Inside);
    let g = layout_fit(&p, &current, font(s.look, if paint.is_some() { 600 } else { 400 }, s.look.metrics().fs), s.pal.text, strip.width() - 44.0, false);
    p.galley(pos2(strip.left() + 14.0, strip.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    let c = pos2(strip.right() - 14.0, strip.center().y);
    p.add(egui::Shape::convex_polygon(vec![pos2(c.x - 4.0, c.y - 2.0), pos2(c.x + 4.0, c.y - 2.0), pos2(c.x, c.y + 3.0)], s.pal.muted, Stroke::NONE));
    let clicked = resp.clicked();
    resp.tip("Click to choose a brush: the line it draws is shown here. Pick a ready-made one or one you saved. Change any slider below and it becomes your own.");
    if wanted {
        // Asked for by a command: bring the button into view, since the options may sit scrolled away.
        ui.scroll_to_rect(r, Some(egui::Align::Center));
    }
    if clicked || (wanted && !open) {
        let mut st = lib_.picker.borrow_mut();
        if open && clicked {
            st.open = None;
        } else {
            st.open = Some(r);
            st.from_bar = bar;
            st.query.clear();
            st.opened = None;
            st.first = true;
            st.scroll = true;
        }
    }
    let Some(anchor) = lib_.picker.borrow().open.filter(|_| lib_.picker.borrow().from_bar == bar) else { return false };
    let picked = popup(lib_, ui.ctx(), anchor, cx, side);
    if picked {
        let mut st = lib_.picker.borrow_mut();
        st.open = None;
        st.wanted = 0;
    }
    picked
}

fn star_polygon(c: egui::Pos2, r: f32) -> Vec<egui::Pos2> {
    (0..10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let rr = if i % 2 == 0 { r } else { r * 0.45 };
            pos2(c.x + a.cos() * rr, c.y + a.sin() * rr)
        })
        .collect()
}

/// What a row needs to be drawn.
struct RowEnv<'a> {
    lib: &'a Rc<Library>,
    side: Side,
    skin: Skin<'a>,
    scale: f32,
    two: bool,
    lit: Option<&'a str>,
    live_spec: &'a serde_json::Value,
    live_brush: &'a serde_json::Value,
    ink: [u8; 3],
    sheet: fl_dab::paper::PaperKind,
    ppp: f32,
    /// The row the arrow keys are on, and whether to bring it into view.
    hot: Option<&'a str>,
    scroll_hot: bool,
}

enum RowAct {
    Pick(String),
    Star(String),
}

/// One brush: its stroke, and under it its name and size. Returns what was done to it.
fn row(ui: &mut Ui, e: &RowEnv, p: &Listed, w: f32, fav: bool, section: &str) -> Option<RowAct> {
    let on = e.lit == Some(p.id.as_str());
    let stroke_h = ((if e.two { 26.0 } else { 30.0 }) * e.scale).round();
    let name_h = 16.0;
    let h = stroke_h + name_h + 11.0;
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    crate::app::shell::pointer::hand(&resp);
    let pal = e.skin.pal;
    let rad = CornerRadius::same(e.skin.look.metrics().radius_small.round() as u8);
    let (back, fore) = if on { (pal.chosen_bg, pal.chosen_fg) } else if resp.hovered() { (pal.hover_bg, pal.text) } else { (pal.panel_2, pal.text) };
    let painter = ui.painter().clone();
    painter.rect_filled(r, rad, back);
    if !on {
        painter.rect_stroke(r, rad, Stroke::new(1.0, pal.line_soft), StrokeKind::Inside);
    }
    if e.hot == Some(p.id.as_str()) {
        painter.rect_stroke(r, rad, Stroke::new(2.0, pal.focus), StrokeKind::Inside);
        if e.scroll_hot {
            ui.scroll_to_rect(r, None);
        }
    }
    let size_txt;
    if ui.is_rect_visible(r) {
        let half = e.lib.pick_half(p, e.side, on, e.live_spec, e.live_brush);
        let area = Rect::from_min_size(r.min + vec2(8.0, 5.0), vec2(w - 16.0, stroke_h));
        let (pw, ph) = ((area.width() * e.ppp).round().max(1.0) as u32, (area.height() * e.ppp).round().max(1.0) as u32);
        // Laid on whole screen pixels, so the picture is shown one pixel to one and not stretched a little (which blurs it).
        let area = Rect::from_min_size(pos2((area.min.x * e.ppp).round() / e.ppp, (area.min.y * e.ppp).round() / e.ppp), vec2(pw as f32 / e.ppp, ph as f32 / e.ppp));
        // The picture is drawn in the row's own colour, so the chosen row's stroke reads against its background.
        let ink = if on { [fore.r(), fore.g(), fore.b()] } else { e.ink };
        match half {
            super::Half2::Vector(b) => {
                size_txt = format!("{}", b["size"].as_f64().unwrap_or(8.0));
                let key = if on { samples::key_of("v", &b, pw, ph, ink, &format!("{:?}", e.sheet)) } else { samples::key_for_id("v", &p.id, e.lib.list_version(), pw, ph, ink, &format!("{:?}", e.sheet)) };
                let id = e.lib.samples.borrow_mut().texture(ui.ctx(), key, || samples::vector_stroke_at(&b, pw, ph, e.ppp as f64, ink, e.sheet), false);
                painter.with_clip_rect(r.shrink(1.0)).image(id, area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            super::Half2::Pixel(spec) => {
                size_txt = format!("{}", if spec["kind"] == "dab" { spec["dab"]["size"].as_f64().unwrap_or(6.0) } else { spec["size"].as_f64().unwrap_or(12.0) });
                let key = if on { samples::key_of("p", &spec, pw, ph, ink, &format!("{:?}", e.sheet)) } else { samples::key_for_id("p", &p.id, e.lib.list_version(), pw, ph, ink, &format!("{:?}", e.sheet)) };
                let id = e.lib.samples.borrow_mut().texture(ui.ctx(), key, || samples::pixel_stroke_at(&spec, pw, ph, e.ppp as f64, ink, e.sheet), false);
                painter.with_clip_rect(r.shrink(1.0)).image(id, area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
        let f = font(e.skin.look, 700, if e.two { 12.0 } else { 13.0 });
        let name = layout_fit(&painter, &p.name, f, fore, w - 16.0 - 60.0, false);
        let y = r.top() + 5.0 + stroke_h + 1.0;
        let name_w = name.size().x;
        painter.galley(pos2(r.left() + 8.0, y), name, Color32::PLACEHOLDER);
        let mut x = r.left() + 8.0 + name_w + 6.0;
        if !section.is_empty() {
            let g = layout(&painter, section, font(e.skin.look, 500, 11.0), fore.gamma_multiply(0.65));
            painter.galley(pos2(x, y + 1.0), g.clone(), Color32::PLACEHOLDER);
            x += g.size().x + 6.0;
        }
        let _ = x;
        let g = layout(&painter, &size_txt, font(e.skin.look, 600, 11.0), fore.gamma_multiply(0.6));
        painter.galley(pos2(r.right() - 26.0 - g.size().x, y + 1.0), g, Color32::PLACEHOLDER);
    }
    // The star, at the bottom right.
    let star = Rect::from_center_size(pos2(r.right() - 14.0, r.bottom() - 13.0), vec2(20.0, 20.0));
    let sresp = ui.interact(star, Id::unique(("star", &p.id, section)), Sense::click());
    let a = if fav { 0.9 } else if resp.hovered() || sresp.hovered() { 0.6 } else { 0.0 };
    if a > 0.0 {
        let col = fore.gamma_multiply(if sresp.hovered() { 1.0 } else { a });
        painter.add(egui::Shape::convex_polygon(star_polygon(star.center(), 6.5), if fav { col } else { Color32::TRANSPARENT }, Stroke::new(1.3, col)));
    }
    let near = if p.made_on(e.side) { String::new() } else { format!(" Made for {}, drawn as close as {} can here.", if e.side == Side::Pixel { "vectors" } else { "pixels" }, if e.side == Side::Pixel { "pixels" } else { "vectors" }) };
    resp.clone().on_hover_text(format!("{}, {}{}.{near}", p.name, group_of(p), if p.builtin { ", comes with Frameling" } else { "" }));
    sresp.clone().on_hover_text(if fav { "Take out of Favourites" } else { "Add to Favourites" });
    if sresp.clicked() {
        return Some(RowAct::Star(p.id.clone()));
    }
    resp.clicked().then(|| RowAct::Pick(p.id.clone()))
}

/// The list itself, as a floating box under the button. True when a brush was picked.
fn popup(lib_: &Rc<Library>, ctx: &egui::Context, anchor: Rect, cx: &mut PanelCx<'_>, side: Side) -> bool {
    let pal = cx.pal.clone();
    let look = cx.look;
    let skin = Skin::new(&pal, look);
    let (lit, _) = lib_.state(side);
    let all = lib_.every();
    let big = all.len() > SMALL_LIBRARY;
    let live_spec = lib_.current_spec();
    let live_brush = lib_.ui_brush_value();
    let sheet = lib_.sheet_paper();
    let ink = [pal.text.r(), pal.text.g(), pal.text.b()];
    let two = lib_.two_columns();
    let scale = lib_.row_scale() as f32;
    let mut picked = false;
    let mut shut = false;
    let mut act: Option<RowAct> = None;
    // The arrow keys, Page Up and Down, Home and End move a ring over the rows; Enter picks the one it is on.
    let enter_hot = {
        let mut st = lib_.picker.borrow_mut();
        let order = st.order.clone();
        let at = st.hot.as_ref().and_then(|h| order.iter().position(|x| x == h));
        for key in [Key::ArrowDown, Key::ArrowUp, Key::PageDown, Key::PageUp, Key::Home, Key::End] {
            if let Some(to) = move_hot(at, order.len(), key, st.search_focus) {
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                    st.hot = order.get(to).cloned();
                    st.scroll_hot = true;
                    break;
                }
            }
        }
        st.hot.clone().filter(|h| order.contains(h)).filter(|_| ctx.input(|i| i.key_pressed(Key::Enter)))
    };
    let width = WIDTH.min(ctx.content_rect().width() - 16.0).max(300.0);
    let screen_h = ctx.content_rect().height();
    let below = ctx.content_rect().bottom() - anchor.bottom();
    // As tall a list as the window allows; it hangs under the button when that fits, and is slid up to fit otherwise.
    let max_h = (screen_h - 190.0).clamp(160.0, 560.0);
    let total = max_h + 150.0;
    let left = anchor.left().min(ctx.content_rect().right() - width - 8.0).max(8.0);
    let top = if below > total + 8.0 { anchor.bottom() + 4.0 } else { (ctx.content_rect().bottom() - total - 8.0).max(8.0) };
    let rad = CornerRadius::same(look.metrics().radius_small.round() as u8 + 4);
    let area = egui::Area::new(Id::unique("brush-picker-pop")).order(Order::Foreground).fixed_pos(pos2(left, top)).show(ctx, |ui| {
        egui::Frame::new().fill(pal.panel).stroke(Stroke::new(1.0, pal.line)).corner_radius(rad).inner_margin(egui::Margin::same(10)).shadow(egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(70) }).show(ui, |ui| {
            ui.set_width(width - 20.0);
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            // The live controls: size, and smoothing for a vector brush.
            let (size, (lo, hi)) = lib_.size_now(side);
            let o = controls::slider(ui, skin, "picker-size", "Size", size, &SliderSpec::new(lo, hi).curved(hi), &format!("{}px", fmt(size)), true);
            if let Some(v) = o.value {
                lib_.set_size(side, v);
            }
            if side == Side::Vector {
                let smooth = (live_brush["streamline"].as_f64().unwrap_or(0.5) * 100.0).round();
                let o = controls::slider(ui, skin, "picker-smoothing", "Smoothing", smooth, &SliderSpec::new(0.0, 100.0), &format!("{}%", fmt(smooth)), true);
                if let Some(v) = o.value {
                    lib_.set_smoothing(v / 100.0);
                }
            }
            let mut st = lib_.picker.borrow_mut();
            if big {
                ui.horizontal(|ui| {
                    let te = egui::TextEdit::singleline(&mut st.query).hint_text("Search brushes").desired_width((width - 20.0 - 190.0).max(80.0));
                    let r = ui.add(te);
                    st.search_focus = r.has_focus();
                    if st.first {
                        r.request_focus();
                        st.first = false;
                    }
                    if controls::button(ui, skin, "picker-fold", "Fold all", false, true).clicked() {
                        st.opened = Some(vec![]);
                    }
                    if controls::button(ui, skin, "picker-cols", if two { "1 column" } else { "2 columns" }, false, true).clicked() {
                        lib_.flip_rows();
                    }
                });
            }
            let scroll_now = std::mem::take(&mut st.scroll);
            let query = st.query.clone();
            let searching = !query.trim().is_empty();
            let active = lit.as_ref().and_then(|id| all.iter().find(|p| p.id == *id));
            let opened: Vec<String> = st.opened.clone().unwrap_or_else(|| active.map(|p| vec![group_key(&group_of(p))]).unwrap_or_default());
            drop(st);
            let favs = lib_.favourites();
            let fav_list: Vec<Listed> = favs.iter().filter_map(|id| all.iter().find(|p| p.id == *id).cloned()).collect();
            let recent_list: Vec<Listed> = lib_.recent().iter().filter_map(|id| all.iter().find(|p| p.id == *id).cloned()).take(RECENT_SHOWN).collect();
            let (hot_now, scroll_hot) = { let mut st = lib_.picker.borrow_mut(); (st.hot.clone(), std::mem::take(&mut st.scroll_hot)) };
            let seen: std::cell::RefCell<Vec<String>> = Default::default();
            let env = RowEnv { lib: lib_, side, skin, scale, two, lit: lit.as_deref(), live_spec: &live_spec, live_brush: &live_brush, ink, sheet, ppp: ctx.pixels_per_point(), hot: hot_now.as_deref(), scroll_hot: scroll_hot };
            egui::ScrollArea::vertical().max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                let colw = if two { (ui.available_width() - 4.0) / 2.0 } else { ui.available_width() };
                let mut rows = |ui: &mut Ui, list: &[Listed], section_key: &str, show_group: bool| {
                    if two {
                        for pair in list.chunks(2) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                for p in pair {
                                    let grp = if show_group { group_of(p) } else { String::new() };
                                    seen.borrow_mut().push(p.id.clone());
                                    if let Some(a) = row(ui, &env, p, colw, favs.contains(&p.id), &grp) {
                                        act = Some(a);
                                    }
                                }
                            });
                        }
                    } else {
                        for p in list {
                            ui.push_id(section_key, |ui| {
                                let grp = if show_group { group_of(p) } else { String::new() };
                                seen.borrow_mut().push(p.id.clone());
                                if let Some(a) = row(ui, &env, p, colw, favs.contains(&p.id), &grp) {
                                    act = Some(a);
                                }
                            });
                        }
                    }
                };
                if !big {
                    rows(ui, &all, "flat", false);
                } else if searching {
                    let found = search(&all, &query);
                    let msg = if found.is_empty() { "No brush called that. Try a shorter word, like \"pen\".".to_string() } else { format!("{} found", found.len()) };
                    controls::tip(ui, skin, &msg);
                    rows(ui, &found, "found", true);
                    if let (Some(first), true) = (found.first(), ctx.input(|i| i.key_pressed(Key::Enter))) {
                        act = Some(RowAct::Pick(first.id.clone()));
                    }
                } else {
                    let mut toggled: Option<(String, bool)> = None;
                    let mut section = |ui: &mut Ui, key: String, name: &str, list: &[Listed], here: bool, hint: &str| {
                        let is_open = opened.contains(&key);
                        if section_head(ui, skin, name, list.len(), is_open, here, here && scroll_now) {
                            toggled = Some((key.clone(), !is_open));
                        }
                        if is_open {
                            if list.is_empty() {
                                controls::tip(ui, skin, hint);
                            }
                            rows(ui, list, &key, false);
                        }
                    };
                    section(ui, "favourites".into(), "Favourites", &fav_list, false, "Star a brush and it shows up here.");
                    section(ui, "recent".into(), "Recent", &recent_list, false, "The brushes you use show up here.");
                    ui.add_space(4.0);
                    controls::head(ui, skin, "All brushes", Some(&all.len().to_string()));
                    for (name, list) in groups_of(&all, side) {
                        let here = active.is_some_and(|a| list.iter().any(|p| p.id == a.id));
                        section(ui, group_key(&name), &name, &list, here, "");
                    }
                    if let Some((k, open)) = toggled {
                        let mut now = opened.clone();
                        now.retain(|x| *x != k);
                        if open {
                            now.push(k);
                        }
                        lib_.picker.borrow_mut().opened = Some(now);
                    }
                }
            });
            lib_.picker.borrow_mut().order = seen.into_inner();
            if let Some(h) = enter_hot {
                act = Some(RowAct::Pick(h));
            }
            // The row size.
            let o = controls::slider(ui, skin, "picker-row-size", "Row size", (scale as f64 * 100.0).round(), &SliderSpec::new(ROW_PCT.0, ROW_PCT.1).step(5.0), &format!("{}%", (scale * 100.0).round()), true);
            if let Some(v) = o.value {
                lib_.set_row_scale(v / 100.0);
            }
        });
    });
    match act {
        Some(RowAct::Pick(id)) => {
            lib_.pick(&id);
            picked = true;
        }
        Some(RowAct::Star(id)) => lib_.star(&id),
        None => {}
    }
    // Closed by Escape, or a press anywhere that is not the list or its button.
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        shut = true;
    }
    let pressed = ctx.input(|i| i.pointer.any_pressed());
    if pressed {
        if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
            if !area.response.rect.contains(pos) && !anchor.contains(pos) {
                shut = true;
            }
        }
    }
    if shut && !picked {
        let mut st = lib_.picker.borrow_mut();
        st.open = None;
        st.wanted = 0;
    }
    picked
}

const ROW_PCT: (f64, f64) = (60.0, 150.0);

fn fmt(v: f64) -> String {
    if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v:.1}") }
}

/// A group's heading: a chevron, its name and how many it holds. True when it was clicked.
fn section_head(ui: &mut Ui, s: Skin, name: &str, count: usize, open: bool, here: bool, scroll: bool) -> bool {
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 24.0), Sense::click());
    crate::app::shell::pointer::hand(&resp);
    if scroll {
        resp.scroll_to_me(Some(egui::Align::Center));
    }
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, crate::app::shell::theme::control_radius(), s.pal.hover_bg);
    }
    let c = pos2(r.left() + 10.0, r.center().y);
    let pts = if open { vec![pos2(c.x - 4.0, c.y - 2.0), pos2(c.x + 4.0, c.y - 2.0), pos2(c.x, c.y + 3.0)] } else { vec![pos2(c.x - 2.0, c.y - 4.0), pos2(c.x - 2.0, c.y + 4.0), pos2(c.x + 3.0, c.y)] };
    p.add(egui::Shape::convex_polygon(pts, s.pal.muted, Stroke::NONE));
    let g = layout(p, name, font(s.look, 700, 12.5), s.pal.text);
    p.galley(pos2(r.left() + 24.0, r.center().y - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
    if here {
        p.circle_filled(pos2(r.left() + 24.0 + g.size().x + 8.0, r.center().y), 3.0, s.pal.accent);
    }
    let n = layout(p, &count.to_string(), font(s.look, 600, 11.0), s.pal.muted);
    p.galley(pos2(r.right() - 8.0 - n.size().x, r.center().y - n.size().y / 2.0), n, Color32::PLACEHOLDER);
    resp.clicked()
}

/// The words under the button when the brush picked has parts this kind of layer cannot draw, with the reasons one by one.
pub fn kept_note(lib_: &Rc<Library>, ui: &mut Ui, s: Skin) {
    let side = lib_.side();
    let Some(p) = lib_.picked_listed() else { return };
    let kept = lib_.kept_for(&p, side);
    if kept.is_empty() {
        return;
    }
    ui.add_space(4.0);
    controls::tip(ui, s, &format!("{}.", super::translate::kept_line(&kept, side == Side::Vector)));
    let rows: Vec<&super::translate::Kept> = kept.iter().filter(|k| !k.no_row).collect();
    if rows.is_empty() {
        return;
    }
    let title = if side == Side::Vector { "Kept for pixel layers" } else { "Kept for vector layers" };
    controls::fold(ui, s, "brush-kept", title, "These are greyed here, and come back on a layer that draws them.", |ui| {
        for k in rows {
            let r = controls::head(ui, s, &k.label, Some(&k.value));
            ui.interact(r, Id::unique(("kept", &k.id)), Sense::hover()).on_hover_text(&k.why);
            controls::tip(ui, s, &k.why);
            ui.add_space(4.0);
        }
    });
}

/// What you can do to the brush in use: keep it, update it, put it back, rename it and delete it.
pub fn actions(lib_: &Rc<Library>, ui: &mut Ui, s: Skin) {
    let side = lib_.side();
    let (_, changed) = lib_.state(side);
    let own = lib_.active_own();
    let full = lib_.mine_count() >= lib::MAX_PRESETS;
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if controls::button(ui, s, "brush-save-as", "Save as...", false, !full).clicked() {
            lib_.card.borrow_mut().start(super::card::Mode::Save, "", "");
        }
        if own.is_some() && changed && controls::button(ui, s, "brush-update", "Update", false, true).clicked() {
            lib_.update_active();
        }
        if changed && controls::button(ui, s, "brush-revert", "Reset to defaults", false, true).clicked() {
            lib_.revert_active();
        }
        if let Some(o) = &own {
            if controls::button(ui, s, "brush-rename", "Rename", false, true).clicked() {
                lib_.card.borrow_mut().start(super::card::Mode::Rename, lib::name_of(o), o.get("group").and_then(|g| g.as_str()).unwrap_or(""));
            }
            if controls::button(ui, s, "brush-delete", "Delete", false, true).clicked() {
                lib_.delete_active();
            }
        }
    });
}

#[allow(dead_code)]
fn _unused(_: Align2) {}

#[cfg(test)]
mod hot_tests {
    use super::*;

    #[test]
    fn the_arrow_keys_move_a_ring_over_the_rows_and_stop_at_the_ends() {
        assert_eq!(move_hot(None, 5, Key::ArrowDown, false), Some(0));
        assert_eq!(move_hot(Some(0), 5, Key::ArrowDown, false), Some(1));
        assert_eq!(move_hot(Some(4), 5, Key::ArrowDown, false), Some(4));
        assert_eq!(move_hot(Some(0), 5, Key::ArrowUp, false), Some(0));
        assert_eq!(move_hot(Some(3), 5, Key::ArrowUp, false), Some(2));
        assert_eq!(move_hot(Some(1), 30, Key::PageDown, false), Some(9));
        assert_eq!(move_hot(Some(20), 30, Key::PageUp, false), Some(12));
        assert_eq!(move_hot(Some(2), 30, Key::End, false), Some(29));
        assert_eq!(move_hot(Some(2), 30, Key::Home, false), Some(0));
        assert_eq!(move_hot(Some(2), 0, Key::ArrowDown, false), None);
        assert_eq!(move_hot(Some(2), 30, Key::A, false), None);
    }

    #[test]
    fn home_and_end_belong_to_the_search_box_while_it_has_the_keys() {
        assert_eq!(move_hot(Some(2), 30, Key::Home, true), None);
        assert_eq!(move_hot(Some(2), 30, Key::End, true), None);
        assert_eq!(move_hot(Some(2), 30, Key::ArrowDown, true), Some(3));
    }
}
