//! "Canvas size and speed" (`src/canvas/DocumentSettings.tsx`) and the See-through page switch (`src/canvas/seeThrough.ts`): the page size in the
//! chosen unit (pixels, mm, cm, inches or points), the frame rate, the dots per inch and the background, in one window. Changing the size
//! either makes room round the artwork (canvas size, with an anchor) or scales everything with it (image size). Whatever changes lands as one
//! undo step. The sums are `fl_doc::page_resize` and `fl_doc::edit_ops`, held to today's.
//!
//! Left for the pixel and artboard work: resizing a drawing that has pixel or tile layers, or several artboards, which says so. The frame
//! rate, the dots per inch and the background change on those too.

use super::state::{Ask, EditState, PageField};
use crate::app::ask::ToastOpts;
use crate::app::files::ui;
use crate::app::prefs::widgets::{cr, Cx};
use crate::app::shell::theme::font;
use crate::app::shell::Shell;
use egui::{pos2, vec2, Color32, Context, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::edit_ops::{self as eo, ANCHORS, MAX_PAGE};
use fl_doc::jv::{f, list};
use fl_doc::page_resize::{has_pixel_art, resize_canvas, scale_artwork, CROPPED_NOTE};
use fl_doc::shape_kinds::ShapeKinds;
use fl_doc::store::{Store, UpdateOpts};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Canvas,
    Scale,
}

/// The words for where the old page sits in the new one.
fn anchor_words(a: &str) -> &'static str {
    match a {
        "nw" => "top left",
        "n" => "top",
        "ne" => "top right",
        "w" => "left",
        "c" => "middle",
        "e" => "right",
        "sw" => "bottom left",
        "s" => "bottom",
        _ => "bottom right",
    }
}

struct Form {
    mode: Mode,
    doc_w: f64,
    doc_h: f64,
    w: f64,
    h: f64,
    w_text: String,
    h_text: String,
    link: bool,
    anchor: usize,
    dpi: f64,
    dpi_text: String,
    fps_text: String,
    fps0: f64,
    see: bool,
    bg: String,
    bg_text: String,
    animated: bool,
    pixel_art: bool,
    boards: bool,
    unit: String,
    field: Option<PageField>,
    focused: bool,
}

fn shown(px: f64, unit: &str, dpi: f64) -> String {
    eo::show_number(eo::px_to(px, unit, dpi), unit)
}

fn hex_ok(t: &str) -> bool {
    let t = t.trim().trim_start_matches('#');
    matches!(t.len(), 3 | 6) && t.chars().all(|c| c.is_ascii_hexdigit())
}

fn colour_of(t: &str) -> Color32 {
    let t = t.trim().trim_start_matches('#');
    let full: String = if t.len() == 3 { t.chars().flat_map(|c| [c, c]).collect() } else { t.to_string() };
    let n = u32::from_str_radix(&full, 16).unwrap_or(0xffffff);
    Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}

fn full_hex(t: &str) -> String {
    let t = t.trim().trim_start_matches('#');
    let full: String = if t.len() == 3 { t.chars().flat_map(|c| [c, c]).collect() } else { t.to_string() };
    format!("#{}", full.to_lowercase())
}

impl Form {
    fn new(doc: &Value, unit: &str, field: Option<PageField>) -> Form {
        let (w, h) = (f(doc, "width"), f(doc, "height"));
        let dpi = eo::clean_dpi(doc.get("dpi").and_then(Value::as_f64));
        let bg = doc.get("background").and_then(Value::as_str).unwrap_or("#ffffff").to_string();
        let length = f(doc, "length");
        Form {
            mode: Mode::Canvas,
            doc_w: w,
            doc_h: h,
            w,
            h,
            w_text: shown(w, unit, dpi),
            h_text: shown(h, unit, dpi),
            link: true,
            anchor: 4,
            dpi,
            dpi_text: eo::plain_number(dpi),
            fps_text: eo::plain_number(f(doc, "fps")),
            fps0: f(doc, "fps"),
            see: doc.get("background").is_some_and(Value::is_null),
            bg_text: bg.clone(),
            bg,
            animated: doc.get("animated").and_then(Value::as_bool).unwrap_or(length > 1.0),
            pixel_art: has_pixel_art(doc),
            boards: list(doc, "artboards").len() > 1,
            unit: unit.to_string(),
            field,
            focused: false,
        }
    }

    fn fps(&self) -> f64 {
        let v = self.fps_text.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v != 0.0).unwrap_or(self.fps0);
        eo::js_round(v).clamp(1.0, 120.0)
    }

    /// The size a change would really give, and what the new page would be in pixels.
    fn result(&self) -> (f64, f64) {
        (eo::clamp_size(self.w), eo::clamp_size(self.h))
    }

    fn size_changed(&self) -> bool {
        let (w, h) = self.result();
        w != self.doc_w || h != self.doc_h
    }

    fn set_width(&mut self, px: f64) {
        self.w = eo::clamp_size(px);
        if self.link {
            self.h = eo::clamp_size(self.w * self.doc_h / self.doc_w);
            self.h_text = shown(self.h, &self.unit, self.dpi);
        }
    }

    fn set_height(&mut self, px: f64) {
        self.h = eo::clamp_size(px);
        if self.link {
            self.w = eo::clamp_size(self.h * self.doc_w / self.doc_h);
            self.w_text = shown(self.w, &self.unit, self.dpi);
        }
    }

    fn notes(&self) -> Vec<String> {
        let mut n = Vec::new();
        if self.size_changed() && self.mode == Mode::Canvas {
            let (w, h) = self.result();
            if w < self.doc_w || h < self.doc_h {
                n.push(CROPPED_NOTE.to_string());
            }
        }
        n
    }
}

pub struct PageSettings {
    store: Rc<RefCell<Store>>,
    form: Option<Form>,
    kinds: ShapeKinds,
}

impl PageSettings {
    pub fn new(store: Rc<RefCell<Store>>) -> PageSettings {
        PageSettings { store, form: None, kinds: crate::app::draw::kinds::kinds() }
    }

    /// Opens the window, ready to type in the field that was asked for.
    pub fn open(&mut self, field: Option<PageField>, shell: &mut Shell) {
        let doc = self.store.borrow().doc().clone();
        if doc.get("editing").and_then(Value::as_array).is_some_and(|e| !e.is_empty()) {
            shell.asks.toast("Close the symbol you are drawing inside first, then change the page.", ToastOpts::default());
            return;
        }
        self.form = Some(Form::new(&doc, &shell.prefs.units, field));
    }

    /// Lands the form as one undo step. Says what it did; None when the window should stay.
    fn apply(&mut self, shell: &mut Shell) -> bool {
        let Some(fm) = self.form.take() else { return true };
        let doc = self.store.borrow().doc().clone();
        let fps = fm.fps();
        let background = if fm.see { Value::Null } else { json!(full_hex(&fm.bg)) };
        let dpi = eo::clean_dpi(fm.dpi_text.trim().parse::<f64>().ok());
        let (w, h) = fm.result();
        let size_changed = fm.size_changed();
        let nothing = !size_changed && fps == f(&doc, "fps") && background == doc.get("background").cloned().unwrap_or(Value::Null) && dpi == eo::clean_dpi(doc.get("dpi").and_then(Value::as_f64));
        if nothing {
            return true;
        }
        if size_changed && (fm.pixel_art || fm.boards) {
            let why = if fm.pixel_art { "Changing the page size of a drawing with pixel or tile layers comes with the pixel work. The speed, the dots per inch and the background work now." } else { "Changing the page size of a drawing with several artboards comes with the artboards work. The speed, the dots per inch and the background work now." };
            shell.asks.toast(why, ToastOpts::default());
            self.form = Some(fm);
            return false;
        }
        let next = size_changed.then(|| if fm.mode == Mode::Canvas { resize_canvas(&doc, &self.kinds, w, h, ANCHORS[fm.anchor]).doc } else { scale_artwork(&doc, &self.kinds, w, h).doc });
        let label = if !size_changed { "Page settings" } else if fm.mode == Mode::Canvas { "Canvas size" } else { "Scale artwork" };
        self.store.borrow_mut().update(
            label,
            |d| {
                if let Some(n) = &next {
                    for key in ["width", "height", "layers", "drawings", "folders", "guides"] {
                        if let Some(v) = n.get(key) {
                            d.put_key(&[], key, Some(v.clone()));
                        }
                    }
                }
                d.put_key(&[], "fps", Some(json!(fps)));
                d.put_key(&[], "background", Some(background));
                d.put_key(&[], "dpi", (dpi != eo::DEFAULT_DPI).then(|| json!(dpi)));
            },
            UpdateOpts::default(),
        );
        if let Some(n) = next {
            shell.request("view.fit");
            shell.asks.toast(&format!("The page is now {}.", eo::format_size(f(&n, "width"), f(&n, "height"), &shell.prefs.units, dpi)), ToastOpts::default());
        }
        true
    }

    pub fn show(&mut self, ctx: &Context, shell: &mut Shell, state: &EditState) {
        let asks: Vec<Ask> = std::mem::take(&mut *state.asks.borrow_mut());
        for a in asks {
            match a {
                Ask::PageSettings(field) => self.open(field, shell),
                other => state.asks.borrow_mut().push(other),
            }
        }
        let Some(mut fm) = self.form.take() else { return };
        let (pal, look) = (shell.palette().clone(), shell.look());
        let mut done = None::<bool>;
        ui::raise(ctx, "page-settings");
        if ui::backdrop(ctx, &pal, "page-settings") {
            done = Some(false);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            done = Some(false);
        }
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        ui::window(ctx, &mut cx, "page-settings", 540.0, true, |ui, cx| {
            body(ui, cx, &mut fm, enter, &mut done);
        });
        self.form = Some(fm);
        match done {
            Some(true) => {
                self.apply(shell);
            }
            Some(false) => self.form = None,
            None => {}
        }
    }
}

fn label(ui: &mut Ui, cx: &Cx, r: Rect, text: &str) -> f32 {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(cx.look, 600, cx.look.metrics().fs_small), cx.pal.muted);
    let h = g.size().y;
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
    h + 4.0
}

/// A labelled box at a place; true when the text changed.
fn field(ui: &mut Ui, cx: &Cx, id: &str, name: &str, text: &mut String, r: Rect, hint: &str, focus: bool) -> bool {
    let top = label(ui, cx, r, name);
    let m = cx.look.metrics();
    let box_r = Rect::from_min_size(pos2(r.left(), r.top() + top), vec2(r.width(), m.control_h + 2.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(box_r));
    let resp = ui::input(&mut child, cx, Id::unique(("page-settings", id)), text, r.width(), hint);
    if focus {
        resp.request_focus();
        if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), resp.id) {
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
            st.store(ui.ctx(), resp.id);
        }
    }
    resp.changed()
}

fn body(ui: &mut Ui, cx: &mut Cx, fm: &mut Form, enter: bool, done: &mut Option<bool>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = 540.0 - 44.0;
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Canvas size and speed", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 12.0);
        // When the size changes: the page, or everything with it.
        let cards = [(Mode::Canvas, "Change the page", "Your drawing stays the same size. Space is added or removed around it (canvas size)."), (Mode::Scale, "Scale everything", "Your drawing grows or shrinks with the page (image size).")];
        let cw = (inner - 8.0) / 2.0;
        let g0 = ui::measure(ui, cards[0].2, 400, m.fs_small, look, cw - 24.0);
        let g1 = ui::measure(ui, cards[1].2, 400, m.fs_small, look, cw - 24.0);
        let ch = 14.0 + 18.0 + g0.size().y.max(g1.size().y) + 12.0;
        let (row, _) = ui.allocate_exact_size(vec2(inner, ch), Sense::hover());
        for (i, (mode, title, desc)) in cards.iter().enumerate() {
            let r = Rect::from_min_size(pos2(row.left() + i as f32 * (cw + 8.0), row.top()), vec2(cw, ch));
            let resp = ui.interact(r, Id::unique(("page-mode", i)), Sense::click());
            crate::app::shell::pointer::hand(&resp);
            let on = fm.mode == *mode;
            let p = ui.painter();
            p.rect_filled(r, cr(m.radius_small), if on { pal.chosen_bg.gamma_multiply(0.18) } else if resp.hovered() { pal.hover_bg } else { pal.raised });
            p.rect_stroke(r, cr(m.radius_small), Stroke::new(if on { 2.0 } else { 1.0 }, if on { pal.chosen_bg } else { pal.line }), StrokeKind::Inside);
            let t = p.layout_no_wrap(title.to_string(), font(look, 800, m.fs), pal.text);
            p.galley(pos2(r.left() + 12.0, r.top() + 12.0), t, Color32::PLACEHOLDER);
            let d = p.layout(desc.to_string(), font(look, 400, m.fs_small), pal.muted, cw - 24.0);
            p.galley(pos2(r.left() + 12.0, r.top() + 32.0), d, Color32::PLACEHOLDER);
            if resp.clicked() {
                fm.mode = *mode;
            }
        }
        ui::gap(ui, 14.0);

        // The size fields on the left, where the old page sits on the right.
        let left_w = inner - 150.0;
        let fh = 4.0 + 16.0 + m.control_h + 2.0;
        let rows_h = fh * 2.0 + 10.0 + 40.0;
        let (area, _) = ui.allocate_exact_size(vec2(inner, rows_h.max(184.0)), Sense::hover());
        let half = (left_w - 44.0) / 2.0;
        let wr = Rect::from_min_size(area.min, vec2(half, fh));
        let hr = Rect::from_min_size(pos2(area.left() + half + 44.0, area.top()), vec2(half, fh));
        let focus_size = fm.field == Some(PageField::Size) && !fm.focused;
        if field(ui, cx, "w", "Width", &mut fm.w_text, wr, "", focus_size) {
            if let Ok(v) = fm.w_text.trim().parse::<f64>() {
                if v > 0.0 {
                    fm.set_width(eo::to_px(v, &fm.unit, fm.dpi));
                }
            }
        }
        if field(ui, cx, "h", "Height", &mut fm.h_text, hr, "", false) {
            if let Ok(v) = fm.h_text.trim().parse::<f64>() {
                if v > 0.0 {
                    fm.set_height(eo::to_px(v, &fm.unit, fm.dpi));
                }
            }
        }
        if focus_size {
            fm.focused = true;
        }
        // The link between width and height.
        let lr = Rect::from_center_size(pos2(area.left() + half + 22.0, area.top() + 4.0 + 16.0 + (m.control_h + 2.0) / 2.0), vec2(28.0, 28.0));
        let lresp = ui.interact(lr, Id::unique("page-link"), Sense::click());
        crate::app::shell::pointer::hand(&lresp);
        {
            let p = ui.painter();
            p.rect_filled(lr, cr(m.radius_small), if fm.link { pal.chosen_bg.gamma_multiply(0.25) } else if lresp.hovered() { pal.hover_bg } else { Color32::TRANSPARENT });
            let ink = if fm.link { pal.text } else { pal.muted };
            let c = lr.center();
            let st = Stroke::new(1.6, ink);
            p.rect_stroke(Rect::from_center_size(c - vec2(5.0, 0.0), vec2(9.0, 6.0)), cr(3.0), st, StrokeKind::Middle);
            p.rect_stroke(Rect::from_center_size(c + vec2(5.0, 0.0), vec2(9.0, 6.0)), cr(3.0), st, StrokeKind::Middle);
            if fm.link {
                p.line_segment([c - vec2(2.0, 0.0), c + vec2(2.0, 0.0)], st);
            }
        }
        let lresp = lresp.clone();
        crate::app::shell::tip::tip(&lresp, if fm.link { "Width and height change together (keep proportions). Press to change them apart." } else { "Width and height change apart. Press to keep proportions." }, None, &[]);
        if lresp.clicked() {
            fm.link = !fm.link;
        }
        let mut y = area.top() + fh + 10.0;
        if fm.unit != "px" {
            let dr = Rect::from_min_size(pos2(area.left(), y), vec2(half, fh));
            if field(ui, cx, "dpi", "Dots per inch (DPI)", &mut fm.dpi_text, dr, "96", false) {
                if let Ok(v) = fm.dpi_text.trim().parse::<f64>() {
                    fm.dpi = eo::clean_dpi(Some(v));
                    fm.w_text = shown(fm.w, &fm.unit, fm.dpi);
                    fm.h_text = shown(fm.h, &fm.unit, fm.dpi);
                }
            }
            y += fh + 6.0;
        }
        let (rw, rh) = fm.result();
        let mut summary = format!("{rw} x {rh} px");
        if fm.unit != "px" {
            summary += &format!(", {}", eo::format_size(rw, rh, &fm.unit, fm.dpi));
        }
        if fm.size_changed() {
            summary += &format!(" (was {} x {} px)", fm.doc_w, fm.doc_h);
        }
        let g = ui.painter().layout(summary, font(look, 400, m.fs_small), pal.muted, left_w);
        ui.painter().galley(pos2(area.left(), y), g, Color32::PLACEHOLDER);
        // Where the old page sits in the new one, as a small picture, with the nine places to keep it.
        let pr = Rect::from_min_size(pos2(area.right() - 124.0, area.top()), vec2(120.0, 120.0));
        let big = fm.doc_w.max(fm.doc_h).max(rw).max(rh);
        let k = (120.0 / big) as f32;
        let (dx, dy) = if fm.mode == Mode::Canvas { eo::anchor_offset(fm.doc_w, fm.doc_h, rw, rh, ANCHORS[fm.anchor]) } else { (0.0, 0.0) };
        let (ow, oh) = if fm.mode == Mode::Canvas { (fm.doc_w, fm.doc_h) } else { (rw, rh) };
        let nr = Rect::from_min_size(pos2(pr.left() + (120.0 - rw as f32 * k) / 2.0, pr.top() + (120.0 - rh as f32 * k) / 2.0), vec2(rw as f32 * k, rh as f32 * k));
        let or = Rect::from_min_size(pos2(nr.left() + dx as f32 * k, nr.top() + dy as f32 * k), vec2(ow as f32 * k, oh as f32 * k));
        let p = ui.painter();
        p.rect_filled(nr, 0.0, pal.bg);
        p.rect_stroke(nr, 0.0, Stroke::new(1.0, pal.line), StrokeKind::Inside);
        p.rect_filled(or, 0.0, pal.chosen_bg.gamma_multiply(0.35));
        p.rect_stroke(or, 0.0, Stroke::new(1.5, pal.chosen_bg), StrokeKind::Inside);
        if fm.mode == Mode::Canvas {
            let ar = Rect::from_min_size(pos2(pr.left() + 30.0, pr.bottom() + 8.0), vec2(60.0, 60.0));
            for (i, a) in ANCHORS.iter().enumerate() {
                let c = Rect::from_min_size(pos2(ar.left() + (i % 3) as f32 * 20.0, ar.top() + (i / 3) as f32 * 20.0), vec2(20.0, 20.0)).shrink(3.0);
                let resp = ui.interact(c, Id::unique(("page-anchor", i)), Sense::click());
                crate::app::shell::pointer::hand(&resp);
                let on = fm.anchor == i;
                ui.painter().rect_filled(c, cr(4.0), if on { pal.chosen_bg } else if resp.hovered() { pal.hover_bg } else { pal.raised });
                ui.painter().rect_stroke(c, cr(4.0), Stroke::new(1.0, if on { pal.chosen_bg } else { pal.line }), StrokeKind::Inside);
                crate::app::shell::tip::tip(&resp, &format!("Keep the drawing at the {}", anchor_words(a)), None, &[]);
                if resp.clicked() {
                    fm.anchor = i;
                }
            }
        }
        ui::gap(ui, 4.0);
        for n in fm.notes() {
            ui::words(ui, &n, 400, m.fs_small, pal.muted, look, inner);
            ui::gap(ui, 6.0);
        }
        if fm.mode == Mode::Canvas {
            ui::words(ui, &format!("Drawing stays at the {} (anchor)", anchor_words(ANCHORS[fm.anchor])), 400, m.fs_small, pal.faint, look, inner);
            ui::gap(ui, 8.0);
        }

        // Speed and background.
        let (row, _) = ui.allocate_exact_size(vec2(inner, fh), Sense::hover());
        let mut x = row.left();
        if fm.animated {
            let fr = Rect::from_min_size(pos2(x, row.top()), vec2(170.0, fh));
            let focus_fps = fm.field == Some(PageField::Fps) && !fm.focused;
            field(ui, cx, "fps", "Speed (frames per second)", &mut fm.fps_text, fr, "12", focus_fps);
            if focus_fps {
                fm.focused = true;
            }
            x += 190.0;
        }
        let br = Rect::from_min_size(pos2(x, row.top()), vec2(110.0, fh));
        let enabled = !fm.see;
        let top = label(ui, cx, br, "Background");
        let _ = top;
        let box_r = Rect::from_min_size(pos2(br.left() + 38.0, br.top() + 20.0), vec2(100.0, m.control_h + 2.0));
        let chip = Rect::from_min_size(pos2(br.left(), br.top() + 20.0), vec2(32.0, m.control_h + 2.0));
        {
            let p = ui.painter();
            if fm.see {
                crate::app::controls::paint_checker(p, chip, cr(m.radius_small), &pal);
            } else {
                p.rect_filled(chip, cr(m.radius_small), colour_of(&fm.bg_text));
            }
            p.rect_stroke(chip, cr(m.radius_small), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(box_r));
        if !enabled {
            child.disable();
        }
        let resp = ui::input(&mut child, cx, Id::unique("page-bg"), &mut fm.bg_text, 100.0, "#ffffff");
        if resp.changed() && hex_ok(&fm.bg_text) {
            fm.bg = full_hex(&fm.bg_text);
        }
        ui::gap(ui, 10.0);
        ui::tick(ui, cx, Id::unique("page-see"), &mut fm.see, "See-through (transparent)", 600, pal.text, m.fs);
        ui::gap(ui, 6.0);
        if !hex_ok(&fm.bg_text) && !fm.see {
            ui::words(ui, "Type a colour like #ffffff.", 400, m.fs_small, pal.danger, look, inner);
        }
        if fm.size_changed() && fm.w >= MAX_PAGE - 1.0 {
            ui::words(ui, "That's the biggest page Frameling can make.", 400, m.fs_small, pal.muted, look, inner);
        }
    });
    ui::line(ui, &pal, 540.0);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, 36.0, |ui| {
            let label = if fm.size_changed() { if fm.mode == Mode::Canvas { "Change the page" } else { "Scale everything" } } else { "Done" };
            if ui::io_btn(ui, cx, Id::unique("page-apply"), label, true, false) || enter {
                *done = Some(true);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("page-cancel"), "Cancel", false, false) {
                *done = Some(false);
            }
        });
    });
}

// ---------------------------------------------------------------- see-through

/// What the page was before it went see-through, so the colour comes back (`lastColour`).
pub struct SeeThrough {
    last: RefCell<String>,
}

impl Default for SeeThrough {
    fn default() -> Self {
        SeeThrough { last: RefCell::new("#ffffff".into()) }
    }
}

impl SeeThrough {
    pub fn is_on(store: &Store) -> bool {
        store.doc().get("background").is_some_and(Value::is_null)
    }

    /// Turns the page see-through, or back to the colour it had. One undo step; says what happened in plain words.
    pub fn toggle(&self, store: &mut Store) -> String {
        if store.doc().get("editing").and_then(Value::as_array).is_some_and(|e| !e.is_empty()) {
            return "Close the symbol you are drawing inside first, then change the page.".into();
        }
        let on = Self::is_on(store);
        if !on {
            if let Some(c) = store.doc().get("background").and_then(Value::as_str) {
                *self.last.borrow_mut() = c.to_string();
            }
        }
        let next = if on { json!(self.last.borrow().clone()) } else { Value::Null };
        store.update(if on { "Page colour" } else { "See-through page" }, |d| void(d.put_key(&[], "background", Some(next))), UpdateOpts::default());
        if on { "The page has its colour back.".into() } else { "The page is see-through now. The checkerboard shows where the colour was, and exports keep it.".into() }
    }
}

fn void(_: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Value {
        json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 400, "height": 300, "fps": 12, "length": 24, "background": "#ffeecc", "layers": [], "drawings": {}, "clips": [], "markers": [], "swatches": []})
    }

    #[test]
    fn the_form_reads_the_page_and_links_width_to_height() {
        let mut f = Form::new(&doc(), "px", None);
        assert_eq!((f.w_text.as_str(), f.h_text.as_str()), ("400", "300"));
        f.set_width(800.0);
        assert_eq!(f.result(), (800.0, 600.0));
        assert!(f.size_changed());
        f.link = false;
        f.set_height(100.0);
        assert_eq!(f.result(), (800.0, 100.0));
    }

    #[test]
    fn sizes_show_in_the_chosen_unit() {
        let f = Form::new(&doc(), "mm", None);
        assert_eq!(f.w_text, "105.8");
        assert_eq!(f.fps(), 12.0);
    }

    #[test]
    fn the_speed_stays_between_one_and_a_hundred_and_twenty() {
        let mut f = Form::new(&doc(), "px", None);
        f.fps_text = "500".into();
        assert_eq!(f.fps(), 120.0);
        f.fps_text = "".into();
        assert_eq!(f.fps(), 12.0);
        f.fps_text = "0.4".into();
        assert_eq!(f.fps(), 1.0);
    }

    #[test]
    fn colours_are_checked_and_kept_in_full() {
        assert!(hex_ok("#abc") && hex_ok("ffeedd") && !hex_ok("#abcd") && !hex_ok("zzz"));
        assert_eq!(full_hex("#ABC"), "#aabbcc");
    }

    #[test]
    fn see_through_goes_and_the_colour_comes_back() {
        let mut s = Store::new(doc());
        let st = SeeThrough::default();
        assert!(!SeeThrough::is_on(&s));
        st.toggle(&mut s);
        assert!(SeeThrough::is_on(&s));
        st.toggle(&mut s);
        assert_eq!(s.doc()["background"], json!("#ffeecc"));
        s.undo();
        assert!(SeeThrough::is_on(&s));
    }
}
