//! The pieces a Preferences page is made of, drawn by hand to match today's (`.ui-pref-row`, `.ui-segmented`, `.ui-switch`, `.ui-btn`,
//! the range slider, `PrefTitle`): a row with its name and words on the left and its control on the right, every size worked out
//! first so a row is as tall as what is in it and the control sits at the far edge.

use egui::{Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::app::shell::icons::Icons;
use crate::app::shell::theme::{Look, Palette, font};
use crate::app::shell::widgets::{Select, layout, layout_fit, select, select_height, select_width, with_alpha};

/// What every piece needs to draw itself.
pub struct Cx<'a> {
    pub pal: &'a Palette,
    pub look: Look,
    pub icons: &'a mut Icons,
}

impl Cx<'_> {
    pub fn radius_small(&self) -> f32 {
        self.look.metrics().radius_small
    }
    /// `--radius-pill` in the cosy look, and the small radius in the crisp one (`.ui-segmented`, `.ui-chip`).
    pub fn pill(&self, h: f32) -> f32 {
        if self.look == Look::Cosy { h / 2.0 } else { self.radius_small() }
    }
}

pub fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

pub fn with_alpha_pub(c: Color32, a: f32) -> Color32 {
    with_alpha(c, a)
}

pub const SEG_H: f32 = 26.0;
pub const SWITCH_W: f32 = 42.0;
pub const SWITCH_H: f32 = 24.0;
pub const SLIDER_W: f32 = 140.0;

/// One option of a segmented control: its word, its name, and an icon.
#[derive(Clone, Debug)]
pub struct Opt {
    pub id: String,
    pub label: String,
    pub icon: Option<&'static str>,
}

impl Opt {
    pub fn new(id: &str, label: &str) -> Opt {
        Opt { id: id.into(), label: label.into(), icon: None }
    }
    pub fn icon(mut self, icon: &'static str) -> Opt {
        self.icon = Some(icon);
        self
    }
}

/// The control at the right of a row.
#[derive(Clone, Debug)]
pub enum Control {
    Switch { on: bool },
    Seg { options: Vec<Opt>, value: String },
    /// A range with the number beside it.
    Slider { value: f64, min: f64, max: f64, step: f64, text: String },
    /// A drop-down list (the remembered answers).
    Select { options: Vec<Opt>, value: String, max: f32, min: f32 },
    /// One or more buttons side by side.
    Buttons(Vec<Btn>),
    /// A box of words (the address, a key hidden as dots) or, when `edit`, a text box to type in, with buttons beside it (today's `.rd-code` and `.rd-port`).
    Field { text: String, width: f32, edit: bool, buttons: Vec<Btn> },
}

#[derive(Clone, Debug)]
pub struct Btn {
    pub label: String,
    pub icon: Option<&'static str>,
    pub small: bool,
    pub primary: bool,
    pub quiet: bool,
    pub enabled: bool,
}

impl Btn {
    pub fn new(label: &str) -> Btn {
        Btn { label: label.into(), icon: None, small: false, primary: false, quiet: false, enabled: true }
    }
    pub fn small(mut self) -> Btn {
        self.small = true;
        self
    }
    pub fn icon(mut self, icon: &'static str) -> Btn {
        self.icon = Some(icon);
        self
    }
    pub fn quiet(mut self) -> Btn {
        self.quiet = true;
        self
    }
}

/// What the person did to a control.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Switch(bool),
    Seg(String),
    Slider(f64),
    Select(String),
    Button(usize),
    /// What the text box says now.
    Field(String),
}

fn text_w(ui: &Ui, text: &str, f: FontId) -> f32 {
    layout(ui.painter(), text, f, Color32::WHITE).size().x
}

pub fn btn_size(ui: &Ui, cx: &Cx, b: &Btn) -> egui::Vec2 {
    let m = cx.look.metrics();
    let f = font(cx.look, 600, if b.small { m.fs_small } else { m.fs });
    let icon = if b.icon.is_some() { 14.0 + 6.0 } else { 0.0 };
    let pad = if b.small { 10.0 } else { 14.0 };
    vec2(text_w(ui, &b.label, f) + icon + pad * 2.0 + 2.0, if b.small { 24.0 } else { m.control_h })
}

impl Control {
    /// How wide it is and how tall.
    pub fn size(&self, ui: &Ui, cx: &Cx) -> egui::Vec2 {
        let m = cx.look.metrics();
        match self {
            Control::Switch { .. } => vec2(SWITCH_W, SWITCH_H),
            Control::Seg { options, .. } => {
                let f = font(cx.look, 700, m.fs);
                let w: f32 = options.iter().map(|o| text_w(ui, &o.label, f.clone()) + 24.0 + if o.icon.is_some() { 14.0 + 6.0 } else { 0.0 }).sum();
                vec2(w + 2.0 * (options.len().saturating_sub(1)) as f32 + 6.0 + 2.0, SEG_H + 8.0)
            }
            Control::Slider { text, .. } => vec2(SLIDER_W + 8.0 + text_w(ui, text, font(cx.look, 700, m.fs)).max(40.0), 24.0),
            Control::Select { options, max, min, .. } => {
                let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
                vec2(select_width(ui.painter(), cx.look, &labels, *max).max(*min), select_height(cx.look))
            }
            Control::Buttons(bs) => {
                let sizes: Vec<_> = bs.iter().map(|b| btn_size(ui, cx, b)).collect();
                vec2(sizes.iter().map(|s| s.x).sum::<f32>() + 8.0 * sizes.len().saturating_sub(1) as f32, sizes.iter().map(|s| s.y).fold(0.0, f32::max))
            }
            Control::Field { width, buttons, .. } => {
                let sizes: Vec<_> = buttons.iter().map(|b| btn_size(ui, cx, b)).collect();
                vec2(*width + sizes.iter().map(|s| s.x + 8.0).sum::<f32>(), m.control_h + 2.0)
            }
        }
    }
}

/// Draws a control into `rect` (its own size, at the right place) and says what the person did. `enabled` false draws it faint and inert.
pub fn control(ui: &mut Ui, cx: &mut Cx, id: Id, rect: Rect, c: &Control, enabled: bool) -> Option<Change> {
    let pal = cx.pal;
    let m = cx.look.metrics();
    let fade = if enabled { 1.0 } else { 0.45 };
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let mut out = None;
    match c {
        Control::Switch { on } => {
            let r = ui.interact(rect, id, sense);
            let p = ui.painter();
            let (bg, border, knob) = if *on { (pal.chosen_bg, Color32::TRANSPARENT, pal.chosen_fg) } else { (pal.bg, pal.line, pal.faint) };
            p.rect_filled(rect, cr(SWITCH_H / 2.0), with_alpha(bg, fade));
            p.rect_stroke(rect, cr(SWITCH_H / 2.0), Stroke::new(1.0, with_alpha(border, fade)), StrokeKind::Inside);
            // The knob slides over a fifth of a second.
            let t = ui.ctx().animate_bool_with_time(id.with("knob"), *on, 0.2);
            let x = rect.left() + 2.0 + 18.0 * t + 9.0;
            p.circle_filled(pos2(x, rect.center().y), 9.0, with_alpha(knob, fade));
            if r.clicked() {
                out = Some(Change::Switch(!on));
            }
            if enabled && r.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        Control::Seg { options, value } => {
            let f = font(cx.look, 700, m.fs);
            let outer = Rect::from_center_size(rect.center(), vec2(rect.width(), SEG_H + 8.0));
            let pillr = cx.pill(SEG_H + 8.0);
            let p = ui.painter().clone();
            p.rect_filled(outer, cr(pillr), with_alpha(pal.bg, fade));
            p.rect_stroke(outer, cr(pillr), Stroke::new(1.0, with_alpha(pal.line, fade)), StrokeKind::Inside);
            let mut x = outer.left() + 1.0 + 3.0;
            let inner_r = if cx.look == Look::Cosy { SEG_H / 2.0 } else { (m.radius_small - 1.0).max(0.0) };
            let mut cells = Vec::with_capacity(options.len());
            for o in options.iter() {
                let icon = if o.icon.is_some() { 14.0 + 6.0 } else { 0.0 };
                let w = text_w(ui, &o.label, f.clone()) + 24.0 + icon;
                cells.push(Rect::from_min_size(pos2(x, outer.center().y - SEG_H / 2.0), vec2(w, SEG_H)));
                x += w + 2.0;
            }
            crate::app::shell::widgets::segment_dividers(&p, pal, &cells, options.iter().position(|o| &o.id == value), fade);
            for (i, o) in options.iter().enumerate() {
                let w = cells[i].width();
                let r = cells[i];
                let resp = ui.interact(r, id.with(i), sense);
                let chosen = &o.id == value;
                let fg = if chosen { pal.chosen_fg } else if resp.hovered() && enabled { pal.text } else { pal.muted };
                if chosen {
                    p.rect_filled(r, cr(inner_r), with_alpha(pal.chosen_bg, fade));
                }
                let mut tx = r.left() + 12.0;
                if let Some(ic) = o.icon {
                    cx.icons.paint_at(ui, ic, pos2(tx + 7.0, r.center().y), 14.0, with_alpha(fg, fade));
                    tx += 20.0;
                }
                let g = layout(&p, &o.label, f.clone(), with_alpha(fg, fade));
                p.galley(pos2(tx, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                if resp.clicked() && !chosen {
                    out = Some(Change::Seg(o.id.clone()));
                }
                if enabled && resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let _ = w;
            }
        }
        Control::Slider { value, min, max, step, text } => {
            let track = Rect::from_min_size(pos2(rect.left(), rect.center().y - 12.0), vec2(SLIDER_W, 24.0));
            let r = ui.interact(track, id, if enabled { Sense::click_and_drag() } else { Sense::hover() });
            let t = ((value - min) / (max - min)).clamp(0.0, 1.0) as f32;
            // The browser's own range: a dark track with a pale edge, filled in the deep gold up to a round thumb.
            let tr = Rect::from_center_size(track.center(), vec2(track.width() - 16.0, 8.0));
            let p = ui.painter();
            p.rect_filled(tr, cr(4.0), with_alpha(Color32::from_gray(59), fade));
            p.rect_stroke(tr, cr(4.0), Stroke::new(1.0, with_alpha(Color32::from_gray(133), fade)), StrokeKind::Inside);
            let x = tr.left() + tr.width() * t;
            p.rect_filled(Rect::from_min_max(tr.min, pos2(x, tr.max.y)), cr(4.0), with_alpha(pal.sunny_deep, fade));
            p.circle_filled(pos2(x, track.center().y), 8.0, with_alpha(pal.sunny_deep, fade));
            if r.dragged() || r.clicked() {
                if let Some(pos) = r.interact_pointer_pos() {
                    let t = ((pos.x - tr.left()) / tr.width()).clamp(0.0, 1.0) as f64;
                    let raw = min + (max - min) * t;
                    let v = (min + ((raw - min) / step).round() * step).clamp(*min, *max);
                    if (v - value).abs() > step / 1000.0 {
                        out = Some(Change::Slider(v));
                    }
                }
            }
            let g = layout(p, text, font(cx.look, 700, m.fs), with_alpha(pal.text, fade));
            p.galley(pos2(rect.right() - g.size().x, rect.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        }
        Control::Select { options, value, .. } => {
            let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
            let selected = options.iter().position(|o| &o.id == value).unwrap_or(0);
            let ctl = Rect::from_center_size(rect.center(), vec2(rect.width(), select_height(cx.look)));
            if let Some(i) = select(ui, cx.look, pal, &Select { id, labels: &labels, selected, enabled }, ctl) {
                out = Some(Change::Select(options[i].id.clone()));
            }
        }
        Control::Buttons(bs) => {
            let mut x = rect.left();
            for (i, b) in bs.iter().enumerate() {
                let sz = btn_size(ui, cx, b);
                let r = Rect::from_center_size(pos2(x + sz.x / 2.0, rect.center().y), sz);
                if button(ui, cx, id.with(i), r, b, enabled && b.enabled) {
                    out = Some(Change::Button(i));
                }
                x += sz.x + 8.0;
            }
        }
        Control::Field { text, width, edit, buttons } => {
            let r = Rect::from_min_size(pos2(rect.left(), rect.center().y - (m.control_h + 2.0) / 2.0), vec2(*width, m.control_h + 2.0));
            if *edit {
                let mut t = text.clone();
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min)));
                crate::app::files::ui::input(&mut child, cx, id.with("text"), &mut t, *width, "");
                if t != *text {
                    out = Some(Change::Field(t));
                }
            } else {
                let p = ui.painter();
                p.rect_filled(r, cr(m.radius_small), with_alpha(cx.pal.bg, fade));
                p.rect_stroke(r, cr(m.radius_small), Stroke::new(1.0, with_alpha(cx.pal.line, fade)), StrokeKind::Inside);
                let g = layout_fit(p, text, font(cx.look, 500, m.fs_small), with_alpha(cx.pal.text, fade), width - 20.0, false);
                p.galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            }
            let mut x = r.right() + 8.0;
            for (i, b) in buttons.iter().enumerate() {
                let sz = btn_size(ui, cx, b);
                let br = Rect::from_center_size(pos2(x + sz.x / 2.0, rect.center().y), sz);
                if button(ui, cx, id.with(i), br, b, enabled && b.enabled) {
                    out = Some(Change::Button(i));
                }
                x += sz.x + 8.0;
            }
        }
    }
    out
}

/// A button (`.ui-btn`): raised with a line round it, gold when primary, bare when quiet. True when pressed.
pub fn button(ui: &mut Ui, cx: &mut Cx, id: Id, r: Rect, b: &Btn, enabled: bool) -> bool {
    let pal = cx.pal;
    let m = cx.look.metrics();
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    let hot = resp.hovered() && enabled;
    let fade = if enabled { 1.0 } else { 0.45 };
    let (bg, border, fg) = if b.primary {
        (if hot { pal.sunny_deep } else { pal.chosen_bg }, Color32::TRANSPARENT, pal.chosen_fg)
    } else if b.quiet {
        (if hot { pal.hover_bg } else { Color32::TRANSPARENT }, Color32::TRANSPARENT, pal.muted)
    } else {
        (if hot { pal.hover_bg } else { pal.raised }, if hot { pal.faint } else { pal.line }, pal.text)
    };
    let p = ui.painter().clone();
    p.rect_filled(r, cr(m.radius_small), with_alpha(bg, fade));
    p.rect_stroke(r, cr(m.radius_small), Stroke::new(1.0, with_alpha(border, fade)), StrokeKind::Inside);
    let f = font(cx.look, 600, if b.small { m.fs_small } else { m.fs });
    let g = layout(&p, &b.label, f, with_alpha(fg, fade));
    let icon = if b.icon.is_some() { 14.0 + 6.0 } else { 0.0 };
    let total = g.size().x + icon;
    let mut x = r.center().x - total / 2.0;
    if let Some(ic) = b.icon {
        cx.icons.paint_at(ui, ic, pos2(x + 7.0, r.center().y), 14.0, with_alpha(fg, fade));
        x += 20.0;
    }
    p.galley(pos2(x, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

// ---------------------------------------------------------------- rows

/// What a row says about itself.
pub struct RowText<'a> {
    pub label: &'a str,
    pub hint: Option<&'a str>,
    /// A short friendly note for a row whose feature is not in the native app yet.
    pub note: Option<&'a str>,
    /// For the odd row that is shaped differently (the Themes page's mode bar).
    pub shape: RowShape,
}

/// How a row differs from the usual: the padding above and below, the most the words may be wide, how tall the name's line is.
#[derive(Clone, Copy)]
pub struct RowShape {
    pub pad_top: f32,
    pub pad_bottom: f32,
    pub words_max: f32,
    pub name_h: f32,
    /// The line height of the words under the name, when the page sets one (`line-height: 1.35`).
    pub words_line: Option<f32>,
}

impl Default for RowShape {
    fn default() -> Self {
        RowShape { pad_top: ROW_PAD, pad_bottom: ROW_PAD, words_max: f32::INFINITY, name_h: 20.0, words_line: None }
    }
}

/// What a row did this frame.
pub struct RowOut {
    pub change: Option<Change>,
    pub rect: Rect,
    /// The `?` beside the name was pointed at: show its words.
    pub explain: Option<(Pos2, String, String)>,
}

pub const ROW_PAD: f32 = 12.0;

/// One row of a page (`.ui-pref-row`): the name (with a `?` for its words, or the words under it when explanations are on show) at
/// the left, the control at the right, a line under. `show_words` is the Explanations preference. `lit` lights the row (`.is-lit`),
/// `enabled` false greys the whole row and shows its note.
pub fn row(ui: &mut Ui, cx: &mut Cx, id: Id, text: &RowText, show_words: bool, ctl: Option<&Control>, enabled: bool, lit: f32) -> RowOut {
    let pal = cx.pal;
    let m = cx.look.metrics();
    let width = ui.available_width();
    let ctl_size = ctl.map(|c| c.size(ui, cx)).unwrap_or(vec2(0.0, 0.0));
    let gap = 20.0;
    // The words get what the control leaves, and never less than 150, so a wide control drops under them.
    let sh = text.shape;
    let text_w = (width - ctl_size.x - gap).max(150.0).min(sh.words_max);
    let stacked = ctl_size.x > 0.0 && (width - ctl_size.x - gap).max(150.0) + ctl_size.x + gap > width + 0.5;
    let fade = if enabled { 1.0 } else { 0.5 };
    let name = layout(ui.painter(), text.label, font(cx.look, 700, m.fs), with_alpha(pal.text, fade));
    let q = 20.0;
    let name_w = name.size().x + if text.hint.is_some() && !show_words { 4.0 + q } else { 0.0 };
    let _ = name_w;
    let mut lines: Vec<(std::sync::Arc<egui::Galley>, bool)> = Vec::new();
    let mut wrap_job = |s: &str, italic: bool, colour: Color32| {
        let mut job = egui::text::LayoutJob::simple(s.to_string(), font(cx.look, 400, m.fs_small), colour, text_w);
        job.wrap.max_width = text_w;
        if let Some(h) = sh.words_line {
            for sec in &mut job.sections {
                sec.format.line_height = Some(h);
            }
        }
        if italic {
            for sec in &mut job.sections {
                sec.format.italics = true;
            }
        }
        lines.push((ui.painter().layout_job(job), italic));
    };
    if let (Some(h), true) = (text.hint, show_words) {
        wrap_job(h, false, with_alpha(pal.muted, fade));
    }
    if let Some(n) = text.note {
        wrap_job(n, true, with_alpha(pal.peach, 1.0));
    }
    let text_h = name.size().y.max(sh.name_h) + lines.iter().map(|(g, _)| g.size().y + 2.0).sum::<f32>();
    let pads = sh.pad_top + sh.pad_bottom;
    // The line under the row is a border, which comes on top of the padding and the words.
    let h = 1.0 + if stacked { pads + text_h + 8.0 + ctl_size.y } else { pads + text_h.max(ctl_size.y) };
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let p = ui.painter().clone();
    // Lit for a moment: a wash of the sunny colour with a ring.
    if lit > 0.0 {
        let a = lit.clamp(0.0, 1.0);
        // Wider than the words by the row's side padding, so they sit inside the wash and not on its edge.
        let lr = rect.expand2(vec2(m.row_pad_x, 0.0)).shrink2(vec2(0.0, 2.0));
        p.rect_filled(lr, cr(m.radius_small), with_alpha(pal.focus, 0.26 * a + 0.0));
        p.rect_stroke(lr, cr(m.radius_small), Stroke::new(2.0, with_alpha(pal.focus, 0.6 * a)), StrokeKind::Outside);
    }
    p.line_segment([pos2(rect.left(), rect.bottom() - 0.5), pos2(rect.right(), rect.bottom() - 0.5)], Stroke::new(1.0, pal.line_soft));
    let mut out = RowOut { rect, change: None, explain: None };
    // The name, and the `?`.
    let content_h = if stacked { text_h } else { text_h.max(ctl_size.y) };
    let top = rect.top() + sh.pad_top + if stacked { 0.0 } else { (content_h - text_h) / 2.0 };
    let name_pos = pos2(rect.left(), top + (sh.name_h - name.size().y).max(0.0) / 2.0);
    p.galley(name_pos, name.clone(), Color32::PLACEHOLDER);
    if let (Some(h), false) = (text.hint, show_words) {
        let c = pos2(rect.left() + name.size().x + 4.0 + 10.0, top + 10.0);
        let r = Rect::from_center_size(c, vec2(20.0, 20.0));
        // Pressing the `?` opens the page about Preferences, as the link at the end of today's tip does.
        let resp = ui.interact(r, id.with("explain"), Sense::click());
        if resp.clicked() {
            crate::app::help::ask(ui.ctx(), "preferences", None);
        }
        let col = if resp.hovered() { pal.text } else { pal.faint };
        cx.icons.paint_at(ui, "help", c, 13.0, with_alpha(col, fade));
        if resp.hovered() {
            out.explain = Some((r.center_bottom() + vec2(0.0, 6.0), text.label.to_string(), h.to_string()));
        }
    }
    let mut y = top + name.size().y.max(sh.name_h);
    for (g, _) in lines {
        p.galley(pos2(rect.left(), y + 1.0), g.clone(), Color32::PLACEHOLDER);
        y += g.size().y + 2.0;
    }
    if let Some(c) = ctl {
        let mid_y = rect.top() + sh.pad_top + (h - 1.0 - pads) / 2.0;
        let crect = if stacked { Rect::from_min_size(pos2(rect.right() - ctl_size.x, rect.bottom() - sh.pad_bottom - ctl_size.y), ctl_size) } else { Rect::from_center_size(pos2(rect.right() - ctl_size.x / 2.0, mid_y), ctl_size) };
        out.change = control(ui, cx, id.with("ctl"), crect, c, enabled);
    }
    out
}

/// The tip over a `?`: the name, then the words, in the tooltip colours.
pub fn tip(ctx: &egui::Context, cx: &Cx, at: Pos2, title: &str, words: &str) {
    let pal = cx.pal;
    let m = cx.look.metrics();
    egui::Area::new(Id::unique("prefs-tip")).order(egui::Order::Tooltip).fixed_pos(at).interactable(false).show(ctx, |ui| {
        let p = ui.painter().clone();
        let w = layout_fit_wrap(&p, words, font(cx.look, 400, m.fs_small), pal.tip_soft, 300.0);
        let t = layout(&p, title, font(cx.look, 700, m.fs), pal.tip_fg);
        let size = vec2(w.size().x.max(t.size().x) + 24.0, t.size().y + w.size().y + 4.0 + 16.0);
        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
        p.add(crate::app::shell::widgets::shadow_shape(r, m.radius_small, &pal.shadow_small));
        p.rect_filled(r, cr(m.radius_small), pal.tip_bg);
        p.rect_stroke(r, cr(m.radius_small), Stroke::new(1.0, pal.tip_line), StrokeKind::Inside);
        p.galley(r.min + vec2(12.0, 8.0), t.clone(), Color32::PLACEHOLDER);
        p.galley(r.min + vec2(12.0, 8.0 + t.size().y + 4.0), w, Color32::PLACEHOLDER);
    });
    let _ = layout_fit;
}

fn layout_fit_wrap(p: &egui::Painter, text: &str, f: FontId, c: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    p.layout_job(egui::text::LayoutJob::simple(text.to_string(), f, c, width))
}

/// A page title (`h3`, 18px).
pub fn title(ui: &mut Ui, cx: &Cx, text: &str) -> Rect {
    let g = layout(ui.painter(), text, font(cx.look, 800, 18.0), cx.pal.text);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 20.0), Sense::hover());
    ui.painter().galley(pos2(r.left(), r.top() + 10.0), g, Color32::PLACEHOLDER);
    r
}

/// A page or group title with its own on/off switch hard right, opposite the heading (`PrefTitle.tsx`): the words On or Off, then the
/// switch. `group` is the smaller heading used inside a page. Says what the person did, if anything.
pub fn title_switch(ui: &mut Ui, cx: &mut Cx, id: Id, text: &str, group: bool, on: bool, enabled: bool) -> (Rect, Option<bool>) {
    let m = cx.look.metrics();
    let g = layout(ui.painter(), text, font(cx.look, 800, if group { 15.0 } else { 18.0 }), cx.pal.text);
    let (above, below) = if group { (22.0, 8.0) } else { (10.0, 10.0) };
    let h = g.size().y.max(SWITCH_H) + above + below;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let mid = r.top() + above + g.size().y.max(SWITCH_H) / 2.0;
    ui.painter().galley(pos2(r.left(), mid - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    let sw = Rect::from_center_size(pos2(r.right() - SWITCH_W / 2.0, mid), vec2(SWITCH_W, SWITCH_H));
    // A greyed switch is not telling you its state, so it has no word.
    if enabled {
        let state = layout(ui.painter(), if on { "On" } else { "Off" }, font(cx.look, 700, m.fs_small), cx.pal.muted);
        ui.painter().galley(pos2(sw.left() - 10.0 - state.size().x, mid - state.size().y / 2.0), state, Color32::PLACEHOLDER);
    }
    let out = match control(ui, cx, id, sw, &Control::Switch { on }, enabled) {
        Some(Change::Switch(v)) => Some(v),
        _ => None,
    };
    (r, out)
}

/// What the switch above means right now, in the page's own text colour and small (`.ui-pref-title-status`).
pub fn status(ui: &mut Ui, cx: &Cx, text: &str) {
    let m = cx.look.metrics();
    let g = ui.painter().layout_job(egui::text::LayoutJob::simple(text.to_string(), font(cx.look, 400, m.fs_small), cx.pal.text, ui.available_width()));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 12.0), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
}

/// A small heading over a group (`h4` in the keyboard list, 11px spaced capitals).
pub fn group_title(ui: &mut Ui, cx: &Cx, text: &str) -> Rect {
    let g = crate::app::shell::widgets::layout_spaced(ui.painter(), &text.to_uppercase(), font(cx.look, 800, 11.0), cx.pal.faint, 0.88);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 22.0), Sense::hover());
    ui.painter().galley(pos2(r.left(), r.top() + 18.0), g, Color32::PLACEHOLDER);
    r
}

/// A line of words under a title (`.ui-pref-intro`, muted).
pub fn intro(ui: &mut Ui, cx: &Cx, text: &str) {
    let m = cx.look.metrics();
    let g = ui.painter().layout_job(egui::text::LayoutJob::simple(text.to_string(), font(cx.look, 400, m.fs), cx.pal.muted, ui.available_width()));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 12.0), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
}
