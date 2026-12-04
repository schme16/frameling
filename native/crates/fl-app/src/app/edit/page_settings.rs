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
use fl_doc::jv::{f, list, s};
use fl_doc::page_resize::{pixel_scale_step, resize_canvas_with, scale_artwork_with, scaled_size_for, CROPPED_NOTE};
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
    /// The whole steps pixel art scales by (1/step), 0 when there is none.
    step: i64,
    /// An artboard that is a variation is open: its size is only its picture, which the variations work will take over.
    on_variation: bool,
    unit: String,
    field: Option<PageField>,
    focused: bool,
}

fn shown(px: f64, unit: &str, dpi: f64) -> String {
    eo::show_number(eo::px_to(px, unit, dpi), unit)
}

/// Is the artboard that is open a variation of another?
fn open_is_variation(doc: &Value) -> bool {
    let open = fl_doc::boards::active_id(doc);
    list(doc, "artboards").iter().any(|a| s(a, "id") == Some(open.as_str()) && s(a, "variationOf").is_some())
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
            pixel_art: pixel_scale_step(doc) > 0,
            step: pixel_scale_step(doc),
            on_variation: open_is_variation(doc),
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
        if self.mode == Mode::Scale && self.pixel_art {
            // Pixel art scales in whole steps, so this is what would really come out.
            return scaled_size_for((self.doc_w, self.doc_h), self.step, self.w, self.h);
        }
        (eo::clamp_size(self.w), eo::clamp_size(self.h))
    }

    /// Scaling pixel art keeps its shape, so width and height stay linked.
    fn linked(&self) -> bool {
        self.link || (self.mode == Mode::Scale && self.pixel_art)
    }

    fn size_changed(&self) -> bool {
        let (w, h) = self.result();
        w != self.doc_w || h != self.doc_h
    }

    fn set_width(&mut self, px: f64) {
        self.w = eo::clamp_size(px);
        if self.linked() {
            self.h = eo::clamp_size(self.w * self.doc_h / self.doc_w);
            self.h_text = shown(self.h, &self.unit, self.dpi);
        }
    }

    fn set_height(&mut self, px: f64) {
        self.h = eo::clamp_size(px);
        if self.linked() {
            self.w = eo::clamp_size(self.h * self.doc_w / self.doc_h);
            self.w_text = shown(self.w, &self.unit, self.dpi);
        }
    }

    fn notes(&self) -> Vec<String> {
        let mut n = Vec::new();
        if self.size_changed() && self.mode == Mode::Canvas && !self.on_variation {
            let (w, h) = self.result();
            if w < self.doc_w || h < self.doc_h {
                n.push(CROPPED_NOTE.to_string());
            }
            if self.pixel_art {
                let (dx, dy) = eo::anchor_offset(self.doc_w, self.doc_h, self.w, self.h, ANCHORS[self.anchor]);
                if (dx as i64) % self.step != 0 || (dy as i64) % self.step != 0 {
                    n.push(fl_doc::page_resize::note_text("pixel-shift").to_string());
                }
            }
        }
        if self.mode == Mode::Scale && self.pixel_art {
            let (rw, rh) = self.result();
            if rw != self.w || rh != self.h {
                n.push(format!("{} It will be {} x {} px.", fl_doc::page_resize::note_text("rounded"), rw, rh));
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
        // A variation's size is only its picture (a camera frames the art), so it goes the way dragging its edge does, framed on its original.
        let open_variation = (size_changed && fm.on_variation).then(|| fl_doc::boards::active_id(&doc));
        let frame_mode = fl_doc::boards::fit::FitMode::from_word(&shell.prefs_win.choices.current_choice("variations.frame").unwrap_or_else(|| "fill".into()));
        if let Some(open) = &open_variation {
            // Tried on a copy first, so a refusal leaves the window open with the drawing untouched.
            let mut probe = doc.clone();
            if let Err(why) = fl_doc::boards::variation_ops::set_variation_size(&mut probe, open, w, h, frame_mode) {
                shell.asks.toast(&why, ToastOpts::default());
                self.form = Some(fm);
                return false;
            }
        }
        let resized = (size_changed && open_variation.is_none()).then(|| {
            let blobs = &self.store.borrow().blobs;
            if fm.mode == Mode::Canvas { resize_canvas_with(&doc, &self.kinds, w, h, ANCHORS[fm.anchor], blobs) } else { scale_artwork_with(&doc, &self.kinds, w, h, blobs) }
        });
        let (next, copies) = match resized {
            Some(r) => (Some(r.doc), r.copies),
            None => (None, Vec::new()),
        };
        let label = if !size_changed { "Page settings" } else if fm.mode == Mode::Canvas { "Canvas size" } else { "Scale artwork" };
        let mut st = self.store.borrow_mut();
        let version = st.doc_version;
        st.update(
            label,
            |d| {
                if let Some(open) = &open_variation {
                    let _ = fl_doc::boards::variation_ops::set_variation_size(d.root(), open, w, h, frame_mode);
                }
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
        if st.doc_version != version {
            for c in copies {
                c.apply(&mut st.blobs);
            }
        }
        drop(st);
        if let Some(n) = next {
            shell.request("view.fit");
            shell.asks.toast(&format!("The page is now {}.", eo::format_size(f(&n, "width"), f(&n, "height"), &shell.prefs.units, dpi)), ToastOpts::default());
        } else if open_variation.is_some() {
            shell.request("view.fit");
            shell.asks.toast(&format!("The page is now {}.", eo::format_size(w, h, &shell.prefs.units, dpi)), ToastOpts::default());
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
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 14, bottom: 12 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Canvas size and speed", 800, 16.0, pal.text, look, inner);
        ui::gap(ui, 8.0);

        // Row one: width, the link, height and (when the sizes are in a real unit) the dots per inch, with what they come to under them.
        let fh = 4.0 + 16.0 + m.control_h + 2.0;
        let dpi_on = fm.unit != "px";
        let (link_w, g) = (28.0, 8.0);
        let (cols, gaps) = if dpi_on { (3.0, 3.0) } else { (2.0, 2.0) };
        let cw = (inner - link_w - g * gaps) / cols;
        let (rw, rh) = fm.result();
        let mut summary = format!("{rw} x {rh} px");
        if dpi_on {
            summary += &format!(", {}", eo::format_size(rw, rh, &fm.unit, fm.dpi));
        }
        if fm.size_changed() {
            summary += &format!(" (was {} x {} px)", fm.doc_w, fm.doc_h);
        }
        let sg = ui.painter().layout(summary, font(look, 400, m.fs_small), pal.muted, inner);
        let (area, _) = ui.allocate_exact_size(vec2(inner, fh + 2.0 + sg.size().y), Sense::hover());
        let wr = Rect::from_min_size(area.min, vec2(cw, fh));
        let hr = Rect::from_min_size(pos2(area.left() + cw + g + link_w + g, area.top()), vec2(cw, fh));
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
        if dpi_on {
            let dr = Rect::from_min_size(pos2(hr.right() + g, area.top()), vec2(cw, fh));
            if field(ui, cx, "dpi", "Dots per inch (DPI)", &mut fm.dpi_text, dr, "96", false) {
                if let Ok(v) = fm.dpi_text.trim().parse::<f64>() {
                    fm.dpi = eo::clean_dpi(Some(v));
                    fm.w_text = shown(fm.w, &fm.unit, fm.dpi);
                    fm.h_text = shown(fm.h, &fm.unit, fm.dpi);
                }
            }
        }
        // The link between width and height.
        let lr = Rect::from_center_size(pos2(area.left() + cw + g + link_w / 2.0, area.top() + 4.0 + 16.0 + (m.control_h + 2.0) / 2.0), vec2(link_w, link_w));
        let lresp = ui.interact(lr, Id::unique("page-link"), Sense::click());
        crate::app::shell::pointer::hand(&lresp);
        {
            let p = ui.painter();
            p.rect_filled(lr, cr(m.radius_small), if fm.linked() { pal.chosen_bg.gamma_multiply(0.25) } else if lresp.hovered() { pal.hover_bg } else { Color32::TRANSPARENT });
            let ink = if fm.linked() { pal.text } else { pal.muted };
            let c = lr.center();
            let st = Stroke::new(1.6, ink);
            p.rect_stroke(Rect::from_center_size(c - vec2(5.0, 0.0), vec2(9.0, 6.0)), cr(3.0), st, StrokeKind::Middle);
            p.rect_stroke(Rect::from_center_size(c + vec2(5.0, 0.0), vec2(9.0, 6.0)), cr(3.0), st, StrokeKind::Middle);
            if fm.linked() {
                p.line_segment([c - vec2(2.0, 0.0), c + vec2(2.0, 0.0)], st);
            }
        }
        let lresp = lresp.clone();
        crate::app::shell::tip::tip(&lresp, if fm.linked() { "Width and height change together (keep proportions). Press to change them apart." } else { "Width and height change apart. Press to keep proportions." }, None, &[]);
        // Scaling pixel art keeps its shape, so the link is held on then.
        if lresp.clicked() && !(fm.mode == Mode::Scale && fm.pixel_art) {
            fm.link = !fm.link;
        }
        ui.painter().galley(pos2(area.left(), area.top() + fh + 2.0), sg, Color32::PLACEHOLDER);
        ui::gap(ui, 10.0);

        // Row two: the page or everything with it, in two stacked choices, beside where the old page sits in the new one with the nine places to keep it.
        let cards = [(Mode::Canvas, "Change the page", "Your drawing stays the same size. Space is added or removed around it (canvas size)."), (Mode::Scale, "Scale everything", "Your drawing grows or shrinks with the page (image size).")];
        let (pv, pg, grid_w) = (88.0, 10.0, 60.0);
        let side_w = pv + pg + grid_w;
        let col_gap = 14.0;
        let card_w = inner - side_w - col_gap;
        let heights: Vec<f32> = cards.iter().map(|c| 8.0 + 18.0 + ui::measure(ui, c.2, 400, m.fs_small, look, card_w - 24.0).size().y + 8.0).collect();
        let canvas_mode = fm.mode == Mode::Canvas;
        let caption = format!("Drawing stays at the {} (anchor)", anchor_words(ANCHORS[fm.anchor]));
        let cap_h = if canvas_mode { ui::measure(ui, &caption, 400, m.fs_small, look, side_w).size().y + 4.0 } else { 0.0 };
        let cards_h = heights[0] + heights[1] + 6.0;
        let (row, _) = ui.allocate_exact_size(vec2(inner, cards_h.max(pv + cap_h)), Sense::hover());
        let mut y = row.top();
        for (i, (mode, title, desc)) in cards.iter().enumerate() {
            let r = Rect::from_min_size(pos2(row.left(), y), vec2(card_w, heights[i]));
            y += heights[i] + 6.0;
            let resp = ui.interact(r, Id::unique(("page-mode", i)), Sense::click());
            crate::app::shell::pointer::hand(&resp);
            let on = fm.mode == *mode;
            let p = ui.painter();
            p.rect_filled(r, cr(m.radius_small), if on { pal.chosen_bg.gamma_multiply(0.18) } else if resp.hovered() { pal.hover_bg } else { pal.raised });
            p.rect_stroke(r, cr(m.radius_small), Stroke::new(if on { 2.0 } else { 1.0 }, if on { pal.chosen_bg } else { pal.line }), StrokeKind::Inside);
            let t = p.layout_no_wrap(title.to_string(), font(look, 800, m.fs), pal.text);
            p.galley(pos2(r.left() + 12.0, r.top() + 8.0), t, Color32::PLACEHOLDER);
            let d = p.layout(desc.to_string(), font(look, 400, m.fs_small), pal.muted, card_w - 24.0);
            p.galley(pos2(r.left() + 12.0, r.top() + 26.0), d, Color32::PLACEHOLDER);
            if resp.clicked() {
                fm.mode = *mode;
            }
        }
        let side_x = row.right() - side_w;
        let side_top = row.top() + ((row.height() - (pv + cap_h)) / 2.0).max(0.0);
        let pr = Rect::from_min_size(pos2(if canvas_mode { side_x } else { side_x + (side_w - pv) / 2.0 }, side_top), vec2(pv, pv));
        let big = fm.doc_w.max(fm.doc_h).max(rw).max(rh);
        let k = (pv as f64 / big) as f32;
        let (dx, dy) = if canvas_mode { eo::anchor_offset(fm.doc_w, fm.doc_h, rw, rh, ANCHORS[fm.anchor]) } else { (0.0, 0.0) };
        let (ow, oh) = if canvas_mode { (fm.doc_w, fm.doc_h) } else { (rw, rh) };
        let nr = Rect::from_min_size(pos2(pr.left() + (pv - rw as f32 * k) / 2.0, pr.top() + (pv - rh as f32 * k) / 2.0), vec2(rw as f32 * k, rh as f32 * k));
        let or = Rect::from_min_size(pos2(nr.left() + dx as f32 * k, nr.top() + dy as f32 * k), vec2(ow as f32 * k, oh as f32 * k));
        let p = ui.painter();
        p.rect_filled(nr, 0.0, pal.bg);
        p.rect_stroke(nr, 0.0, Stroke::new(1.0, pal.line), StrokeKind::Inside);
        p.rect_filled(or, 0.0, pal.chosen_bg.gamma_multiply(0.35));
        p.rect_stroke(or, 0.0, Stroke::new(1.5, pal.chosen_bg), StrokeKind::Inside);
        if canvas_mode {
            let ar = Rect::from_min_size(pos2(pr.right() + pg, pr.center().y - grid_w / 2.0), vec2(grid_w, grid_w));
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
            let cg = ui.painter().layout(caption, font(look, 400, m.fs_small), pal.muted, side_w);
            ui.painter().galley(pos2(side_x, pr.bottom() + 4.0), cg, Color32::PLACEHOLDER);
        }
        ui::gap(ui, 10.0);
        if fm.pixel_art {
            let words = if fm.mode == Mode::Scale {
                if fm.step == 1 { "Pixel layers scale in whole steps only (2x, 3x...), so every pixel stays a crisp square. Nothing is blurred.".to_string() } else { format!("Pixel layers scale in steps of 1/{} (their pixels are {} or more page pixels wide), so every pixel stays a crisp square.", fm.step, fm.step) }
            } else {
                "Pixel layers keep their pixel size; they gain or lose rows and columns of pixels.".to_string()
            };
            ui::words(ui, &words, 400, m.fs_small, pal.muted, look, inner);
            ui::gap(ui, 6.0);
        }
        if fm.on_variation {
            ui::words(ui, "A variation keeps all the art, and its camera frames it for the new size.", 400, m.fs_small, pal.muted, look, inner);
            ui::gap(ui, 6.0);
        }
        for n in fm.notes() {
            ui::words(ui, &n, 400, m.fs_small, pal.muted, look, inner);
            ui::gap(ui, 6.0);
        }

        // Row three: speed, the background and see-through, side by side (see-through drops under them only when the window is too narrow).
        let tick_label = "See-through (transparent)";
        let tick_w = 24.0 + ui::measure(ui, tick_label, 600, m.fs, look, 1000.0).size().x;
        let (speed_w, chip_w, hex_w) = (150.0, 30.0, 92.0);
        let bg_x = if fm.animated { speed_w + 12.0 } else { 0.0 };
        let tick_x = bg_x + chip_w + 6.0 + hex_w + 14.0;
        let wraps = tick_x + tick_w > inner;
        let (row, _) = ui.allocate_exact_size(vec2(inner, fh + if wraps { 26.0 } else { 0.0 }), Sense::hover());
        if fm.animated {
            let fr = Rect::from_min_size(row.min, vec2(speed_w, fh));
            let focus_fps = fm.field == Some(PageField::Fps) && !fm.focused;
            field(ui, cx, "fps", "Speed (frames per second)", &mut fm.fps_text, fr, "12", focus_fps);
            if focus_fps {
                fm.focused = true;
            }
        }
        let br = Rect::from_min_size(pos2(row.left() + bg_x, row.top()), vec2(chip_w + 6.0 + hex_w, fh));
        label(ui, cx, br, "Background");
        let chip = Rect::from_min_size(pos2(br.left(), br.top() + 20.0), vec2(chip_w, m.control_h + 2.0));
        let box_r = Rect::from_min_size(pos2(br.left() + chip_w + 6.0, br.top() + 20.0), vec2(hex_w, m.control_h + 2.0));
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
        if fm.see {
            child.disable();
        }
        let resp = ui::input(&mut child, cx, Id::unique("page-bg"), &mut fm.bg_text, hex_w, "#ffffff");
        if resp.changed() && hex_ok(&fm.bg_text) {
            fm.bg = full_hex(&fm.bg_text);
        }
        let tick_pos = if wraps { pos2(row.left(), row.top() + fh + 4.0) } else { pos2(row.left() + tick_x, br.top() + 20.0 + (m.control_h + 2.0 - 20.0) / 2.0) };
        let mut tui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(tick_pos, vec2(tick_w + 4.0, 24.0))));
        ui::tick(&mut tui, cx, Id::unique("page-see"), &mut fm.see, tick_label, 600, pal.text, m.fs);
        if !hex_ok(&fm.bg_text) && !fm.see {
            ui::gap(ui, 4.0);
            ui::words(ui, "Type a colour like #ffffff.", 400, m.fs_small, pal.danger, look, inner);
        }
        if fm.size_changed() && fm.w >= MAX_PAGE - 1.0 {
            ui::gap(ui, 4.0);
            ui::words(ui, "That's the biggest page Frameling can make.", 400, m.fs_small, pal.muted, look, inner);
        }
    });
    ui::line(ui, &pal, 540.0);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 10, bottom: 12 }).show(ui, |ui| {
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
