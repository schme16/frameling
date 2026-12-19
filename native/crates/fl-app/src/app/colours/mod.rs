//! The Colours panel (`src/canvas/panels/ColorsPanel.tsx`, `Wells.tsx`, `PaintKinds.tsx`, `src/ui/colour/ColourPicker.tsx`): the two
//! colour boxes (A and B), what the box in front is made of, the picker (square, hue strip, opacity strip, hex box), the swatches and the colours
//! used lately. It changes the same fields today's does (`ui.color`, `ui.fill_color`, `ui.stroke_on`, `ui.active_well`), which the drawing
//! tools read, and the drawing's swatches. The logic is in `fl_doc::colour`, held to today's.
//!
//! Left for the gradient tool: the Linear, Radial, Angular and Diamond tiles (they are shown and greyed), and recolouring selected shapes.
//! The Recolour the whole drawing button opens `recolour.rs`.

mod gradient_ui;
pub mod gradients;
mod paint;
pub mod recolour;
pub mod variation;
mod recent;

/// The pieces of the colour picker the Palette panel's colour window draws too: the square, the hue strip and the opacity strip.
pub(crate) mod picker_paint {
    pub use super::paint::{hue_strip, opacity_strip, square};
}

pub use recent::Recent;

use crate::app::shell::tip::TipExt;
use crate::app::controls::{self, Skin};
use crate::app::shell::pointer::{Pointer, PointerExt};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, self_sized_scroll, with_alpha};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::colour::{self as c, Picker};
use fl_doc::store::{Store, UiPatch};
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

const PAD: f32 = 12.0;
const GAP: f32 = 8.0;

/// Something the panel's controls asked for this frame, done once the drawing of it is over (the store is not touched while drawing).
enum Act {
    Well(&'static str),
    Colour(String),
    /// The drag or the typing ended: the colour counts as used.
    Used,
    Swap,
    Reset,
    None,
    Solid(String),
    AddSwatch(String),
    RenameSwatch(String, String),
    RemoveSwatch(String),
    Eyedropper,
    /// A tile of the kinds row: `solid`, `linear`, `radial`, `angular` or `diamond`.
    Kind(&'static str),
    StopSelect(usize),
    StopMove(usize, f64),
    StopAdd(f64),
    StopRemove(usize),
    Reverse,
    Angle(f64),
    MatchGradients,
    MatchColours,
    /// The Recolour the whole drawing button: opens its window.
    Recolour,
}

pub struct ColoursPanel {
    recent: Rc<RefCell<Recent>>,
    picker: Option<Picker>,
    /// What the picker last showed, to know when the colour changed from outside.
    shown: String,
    hex: String,
    hex_bad: bool,
    pct: String,
    height: f32,
    /// The swatch a right-click opened the menu for.
    menu: Option<SwatchMenu>,
    /// The pair Shift+D brings back, A then B: set by the Starting colours preference and the theme's highlight.
    start_pair: StartPair,
    /// What the boxes hold as gradients, shared with the commands and the drawing tools.
    wells: gradients::Handle,
    /// The Pixel workspace's plain colour boxes are on (no gradients there).
    pixel_wells: Rc<std::cell::Cell<bool>>,
    /// The marker being dragged along the gradient bar.
    drag: Option<usize>,
}

struct SwatchMenu {
    id: String,
    at: egui::Pos2,
    name: String,
}

impl ColoursPanel {
    pub fn new(recent: Rc<RefCell<Recent>>, start_pair: StartPair, wells: gradients::Handle, pixel_wells: Rc<std::cell::Cell<bool>>) -> ColoursPanel {
        ColoursPanel { recent, picker: None, shown: String::new(), hex: String::new(), hex_bad: false, pct: String::new(), height: 560.0, menu: None, start_pair, wells, pixel_wells, drag: None }
    }
}

impl Panel for ColoursPanel {
    fn id(&self) -> &str {
        "colors"
    }
    fn title(&self) -> &str {
        "Colours"
    }
    fn icon(&self) -> &str {
        "palette"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let mut acts: Vec<Act> = Vec::new();
        let before = self.height;
        let mut used = 0.0;
        let pal = cx.pal.clone();
        self_sized_scroll(ui, &pal, "colours-scroll", |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let skin = Skin::new(&pal, cx.look);
                self.body(ui, cx, skin, &mut acts);
            });
            used = ui.min_rect().bottom() - top;
        });
        // Whole pixels, and only a real change: half a pixel of noise would ask for a frame for ever.
        let used = used.ceil();
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
        self.apply(acts, cx);
    }
}

/// What the two halves of the panel are drawn from, worked out once a frame.
struct Bits {
    well: String,
    fill: Option<String>,
    stroke: Option<String>,
    now: Option<String>,
    view: gradients::View,
    wid: gradients::Well,
    stop: usize,
    colour: String,
    swatches: Vec<Value>,
    tool: String,
    animated: bool,
}

/// Side by side once each half can be this wide, and never wider than the second.
const COL_MIN: f32 = 280.0;
const COL_MAX: f32 = 380.0;
const COL_GAP: f32 = 28.0;

impl ColoursPanel {
    fn body(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, acts: &mut Vec<Act>) {
        let (well, fill, color, stroke_on, swatches, tool) = {
            let st = cx.store.borrow();
            let ui_ = st.ui();
            (ui_.active_well.clone(), ui_.fill_color.clone(), ui_.color.clone(), ui_.stroke_on, st.doc().get("swatches").and_then(Value::as_array).cloned().unwrap_or_default(), ui_.tool.clone())
        };
        let stroke = if stroke_on { Some(color.clone()) } else { None };
        let now = if well == "fill" { fill.clone() } else { stroke.clone() };
        // What the picked shapes (or the box) hold on this side: a gradient, a colour, a mix, or nothing.
        let wid = gradients::Well::of(&well);
        let (view, stop) = {
            let mut st = cx.store.borrow_mut();
            let ctx = gradients::Ctx { store: &mut st, choices: &cx.shell.prefs_win.choices, wells: &self.wells, pixel_wells: self.pixel_wells.get() };
            (ctx.view(wid), ctx.wells.borrow().stop[usize::from(wid == gradients::Well::Stroke)])
        };
        // The picker shows the box in front; when that is none, colour A so there is somewhere to start. On a gradient it shows the marker being edited.
        let stop_colour = view.style().map(|g| g.stops[stop.min(g.stops.len() - 1)].color.clone());
        let colour = stop_colour.or_else(|| if let gradients::View::Colour { color, .. } = &view { Some(color.clone()) } else { None }).unwrap_or_else(|| now.clone().unwrap_or_else(|| color.clone()));
        let animated = cx.store.borrow().doc().get("length").and_then(Value::as_f64).unwrap_or(1.0) > 1.0;
        let k = Bits { well, fill, stroke, now, view, wid, stop, colour, swatches, tool, animated };
        // In a wide, short dock the picker and the swatches sit side by side; in a side dock, one under the other.
        let w = ui.available_width();
        let cols = crate::app::dock::flow::cols_for(w, COL_MIN, COL_MAX, COL_GAP, 2);
        if cols.n == 2 {
            let cw = cols.w;
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(vec2(cw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(cw);
                    self.body_picker(ui, cx, s, acts, &k);
                });
                ui.add_space(COL_GAP);
                ui.allocate_ui_with_layout(vec2(cw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(cw);
                    ui.add_space(6.0);
                    self.body_swatches(ui, cx, s, acts, &k);
                });
            });
        } else {
            self.body_picker(ui, cx, s, acts, &k);
            self.body_swatches(ui, cx, s, acts, &k);
        }
        self.swatch_menu(ui, s, acts);
    }

    /// The wells, what the colour is made of, the gradient's markers and the picker.
    fn body_picker(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, acts: &mut Vec<Act>, k: &Bits) {
        let Bits { well, fill, stroke, now, view, wid, stop, colour, tool, .. } = k;
        let (well, fill, stroke, now, wid, stop, colour, tool) = (well.as_str(), fill, stroke, now, *wid, *stop, colour.as_str(), tool.as_str());
        let _ = (now, view);
        let w = ui.available_width();
        // ---- the boxes
        ui.add_space(6.0);
        let (row, _) = ui.allocate_exact_size(vec2(w, 62.0), Sense::hover());
        let stack = Rect::from_min_size(pos2(row.left() + 6.0, row.top() + 2.0), vec2(58.0, 58.0));
        paint::wells(ui, s, stack, stroke.as_deref(), fill.as_deref(), well, acts, cx.shell.icons_mut());
        let tx = stack.right() + 24.0;
        let (head, blurb) = if well == c::WELL_B { ("Colour B", "Outlines, and right-click paint") } else { ("Colour A", "The brush, the bucket, and shape insides") };
        {
            let p = ui.painter();
            let g = layout(p, head, font(s.look, 800, s.look.metrics().fs), s.pal.text);
            let h1 = g.size().y;
            p.galley(pos2(tx, row.center().y - h1 - 1.0), g, Color32::PLACEHOLDER);
            let g = p.layout(blurb.to_string(), font(s.look, 400, s.look.metrics().fs_small), s.pal.muted, (row.right() - tx).max(40.0));
            p.galley(pos2(tx, row.center().y + 1.0), g, Color32::PLACEHOLDER);
        }
        ui.add_space(GAP);

        // ---- what it is made of
        paint::kinds(ui, s, &colour, now.is_none() && !matches!(view, gradients::View::Colour { .. } | gradients::View::Selection { .. } | gradients::View::Colours { .. } | gradients::View::Differ { .. }), view.kind(), self.pixel_wells.get(), acts);
        ui.add_space(GAP + 2.0);
        if !self.pixel_wells.get() {
            gradient_ui::editor(ui, s, &view, wid, stop, &mut self.drag, acts);
            ui.add_space(GAP);
        }

        // ---- the picker
        self.picker_ui(ui, cx, s, &colour, acts, &tool);
        ui.add_space(GAP + 4.0);

    }

    /// The swatches, the colours used lately and Recolour.
    fn body_swatches(&mut self, ui: &mut Ui, _cx: &mut PanelCx<'_>, s: Skin, acts: &mut Vec<Act>, k: &Bits) {
        let Bits { colour, swatches, animated, .. } = k;
        let (colour, animated) = (colour.as_str(), *animated);
        let w = ui.available_width();
        // ---- swatches
        let n = swatches.len();
        {
            let (hr, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
            let p = ui.painter();
            let g = layout(p, "Swatches", font(s.look, 700, s.look.metrics().fs_small), s.pal.muted);
            p.galley(pos2(hr.left(), hr.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            let count = if w >= 260.0 { c::swatches_count(n) } else { String::new() };
            let words = format!("{}{count}", c::swatches_where(n));
            let g = layout(p, &words, font(s.look, 400, s.look.metrics().fs_small), s.pal.muted);
            p.galley(pos2(hr.right() - g.size().x, hr.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        }
        ui.add_space(4.0);
        let has = c::has_swatch(&swatches, &colour);
        let mut open_menu: Option<(String, egui::Pos2)> = None;
        paint::swatch_grid(ui, s, &swatches, &colour, has, acts, &mut open_menu);
        if let Some((id, at)) = open_menu {
            let name = swatches.iter().find(|x| x.get("id").and_then(Value::as_str) == Some(id.as_str())).and_then(|x| x.get("name")).and_then(Value::as_str).unwrap_or("").to_string();
            self.menu = Some(SwatchMenu { id, at, name });
        }

        // ---- used lately
        let recent: Vec<String> = self.recent.borrow().list().to_vec();
        if !recent.is_empty() {
            ui.add_space(GAP + 4.0);
            let (hr, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
            let g = layout(ui.painter(), "Recently used", font(s.look, 700, s.look.metrics().fs_small), s.pal.muted);
            ui.painter().galley(pos2(hr.left(), hr.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            ui.add_space(4.0);
            paint::recent_grid(ui, s, &recent, &colour, acts);
        }

        // ---- recolour the whole drawing (the recolour window is its own job: here it says so)
        ui.add_space(GAP + 4.0);
        let word = if animated { "Recolour the whole animation..." } else { "Recolour the whole drawing..." };
        let r = controls::button(ui, s, "colours-recolour", word, false, true);
        if r.clicked() {
            acts.push(Act::Recolour);
        }
        r.tip("Swap one colour for another everywhere, on every frame and every layer, vector and pixel (palette swap), picking the new colour from your own palette.");
    }

    /// The picker: the square, the hue strip, the opacity strip and the hex box with the eyedropper.
    fn picker_ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, colour: &str, acts: &mut Vec<Act>, tool: &str) {
        let w = ui.available_width();
        let picker = self.picker.get_or_insert_with(|| Picker::new(colour));
        // The colour changed from outside (a swatch, the eyedropper, X): follow it unless it is the one the picker already shows.
        if self.shown != colour {
            picker.follow(colour);
            self.shown = colour.to_string();
        }
        let alpha = true;
        let byte = c::alpha_byte(colour);
        let id = Id::unique("colours-picker");
        // The square.
        let (sq, _) = ui.allocate_exact_size(vec2(w, 128.0), Sense::hover());
        let resp = ui.interact(sq, id.with("sv"), Sense::click_and_drag()).pointer(Pointer::Crosshair);
        let mut sent: Option<String> = None;
        let mut ended = false;
        if resp.drag_started() || resp.dragged() || resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                let (x, y) = (((p.x - sq.left()) / sq.width()).clamp(0.0, 1.0) as f64, ((p.y - sq.top()) / sq.height()).clamp(0.0, 1.0) as f64);
                sent = Some(picker.drag_square(x, y, byte, alpha));
            }
        }
        if resp.has_focus() {
            let (l, r, u, d, sh) = ui.input(|i| (i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight), i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown), i.modifiers.shift));
            let (dx, dy) = ((r as i32 - l as i32) as f64, (u as i32 - d as i32) as f64);
            if dx != 0.0 || dy != 0.0 {
                sent = Some(picker.key_square(dx, dy, sh, byte, alpha));
                ended = true;
            }
        }
        if resp.drag_stopped() || resp.clicked() {
            ended = true;
        }
        if resp.drag_started() || resp.clicked() {
            resp.request_focus();
        }
        paint::square(ui, s, sq, picker.hsv);
        ui.add_space(10.0);
        // The hue strip.
        let (hr, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
        let resp = ui.interact(hr.expand2(vec2(0.0, 3.0)), id.with("hue"), Sense::click_and_drag()).hand();
        if resp.drag_started() || resp.dragged() || resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                sent = Some(picker.drag_hue(((p.x - hr.left()) / hr.width()).clamp(0.0, 1.0) as f64, byte, alpha));
            }
        }
        if resp.has_focus() {
            let (l, r, sh) = ui.input(|i| (i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight), i.modifiers.shift));
            if l || r {
                sent = Some(picker.key_hue(if r { 1 } else { -1 }, sh, byte, alpha));
                ended = true;
            }
        }
        if resp.drag_stopped() || resp.clicked() {
            ended = true;
        }
        if resp.drag_started() || resp.clicked() {
            resp.request_focus();
        }
        paint::hue_strip(ui, s, hr, picker.hsv);
        ui.add_space(10.0);
        // The opacity strip, with a number box.
        let (or, _) = ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
        let label_w = 52.0;
        let box_w = 56.0;
        {
            let p = ui.painter();
            let g = layout(p, "Opacity", font(s.look, 700, s.look.metrics().fs_small), s.pal.muted);
            p.galley(pos2(or.left(), or.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        }
        let strip = Rect::from_min_max(pos2(or.left() + label_w + 6.0, or.center().y - 7.0), pos2(or.right() - box_w - 8.0, or.center().y + 7.0));
        let resp = ui.interact(strip.expand2(vec2(0.0, 4.0)), id.with("opacity"), Sense::click_and_drag()).hand();
        if resp.drag_started() || resp.dragged() || resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                sent = Some(picker.drag_opacity(((p.x - strip.left()) / strip.width()).clamp(0.0, 1.0) as f64));
            }
        }
        if resp.has_focus() {
            let (l, r, home, end, sh) = ui.input(|i| (i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::Home), i.key_pressed(egui::Key::End), i.modifiers.shift));
            let to = if home { Some(c::OpacityKey::Home) } else if end { Some(c::OpacityKey::End) } else if r { Some(c::OpacityKey::More) } else if l { Some(c::OpacityKey::Less) } else { None };
            if let Some(to) = to {
                sent = Some(picker.key_opacity(c::alpha_percent(colour), to, sh));
                ended = true;
            }
        }
        if resp.drag_stopped() || resp.clicked() {
            ended = true;
        }
        if resp.drag_started() || resp.clicked() {
            resp.request_focus();
        }
        paint::opacity_strip(ui, s, strip, colour);
        // The number box: a whole percent you can type; the arrows nudge it (Shift for ten).
        let pct = c::alpha_percent(colour);
        let bx = Rect::from_min_size(pos2(or.right() - box_w, or.center().y - 13.0), vec2(box_w, 26.0));
        {
            let id_t = id.with("pct");
            let focused = ui.ctx().memory(|m| m.has_focus(id_t));
            if !focused {
                self.pct = format!("{pct}");
            }
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bx));
            let (r, _) = child.allocate_exact_size(bx.size(), Sense::hover());
            child.painter().rect_filled(r, CornerRadius::same(s.look.metrics().radius_small.round() as u8), s.pal.raised);
            child.painter().rect_stroke(r, CornerRadius::same(s.look.metrics().radius_small.round() as u8), Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
            // The % is inside the box too, so a press on it is a press on the number.
            let mut inner = child.new_child(egui::UiBuilder::new().max_rect(r));
            let te = egui::TextEdit::singleline(&mut self.pct).id(id_t).frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 4, right: 24, top: 0, bottom: 0 })).font(font(s.look, 400, s.look.metrics().fs)).min_size(r.size()).align(egui::Align2::RIGHT_CENTER).desired_width(r.width());
            let te_r = inner.add(te);
            child.painter().text(pos2(r.right() - 7.0, r.center().y), Align2::RIGHT_CENTER, "%", font(s.look, 400, s.look.metrics().fs_small), s.pal.muted);
            if te_r.has_focus() {
                let (up, down, sh) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown), i.modifiers.shift));
                if up || down {
                    let n = c::nudge_percent(pct, if up { 1 } else { -1 }, sh);
                    self.pct = format!("{n}");
                    sent = Some(picker.set_opacity(n));
                    ended = true;
                }
            }
            if te_r.changed() {
                if let Some(n) = c::parse_percent(&self.pct) {
                    sent = Some(picker.set_opacity(n));
                }
            }
            if te_r.lost_focus() {
                ended = true;
            }
        }
        ui.add_space(10.0);
        // The hex row: the colour, the word, the box and the eyedropper.
        let (hr2, _) = ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
        let chip = Rect::from_min_size(hr2.left_top() + vec2(0.0, 1.0), vec2(28.0, 28.0));
        let eye = Rect::from_min_size(pos2(hr2.right() - 30.0, hr2.top()), vec2(30.0, 30.0));
        let mut x = hr2.left();
        if w >= 259.0 {
            let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
            let rgba = c::parse_hex(colour).unwrap_or([0, 0, 0, 255]);
            controls::paint_chip(ui.painter(), chip, rad, rgba, s.pal);
            ui.painter().rect_stroke(chip, rad, Stroke::new(1.0, with_alpha(s.pal.text, 0.25)), StrokeKind::Inside);
            x = chip.right() + 8.0;
        }
        {
            let p = ui.painter();
            let g = layout(p, "Hex", font(s.look, 700, s.look.metrics().fs_small), s.pal.muted);
            let gw = g.size().x;
            p.galley(pos2(x, hr2.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            x += gw + 8.0;
        }
        let box_r = Rect::from_min_max(pos2(x, hr2.top()), pos2(eye.left() - 8.0, hr2.bottom()));
        let id_h = id.with("hex");
        let focused = ui.ctx().memory(|m| m.has_focus(id_h));
        if !focused {
            self.hex = colour.to_string();
            self.hex_bad = false;
        }
        {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(box_r));
            let r = controls::text_box(&mut child, s, id_h, &mut self.hex, box_r.width(), true, self.hex_bad, true);
            if r.changed() {
                let typed = self.hex.trim().to_string();
                self.hex_bad = c::read_colour_text(&typed, true).is_none() && typed.len() > 3;
                if c::is_whole_colour(&typed) {
                    if let Some(h) = c::read_colour_text(&typed, alpha) {
                        sent = Some(picker.set_hex(&h, alpha));
                    }
                }
            }
            if r.lost_focus() {
                match c::read_colour_text(&self.hex, alpha) {
                    Some(h) => {
                        sent = Some(picker.set_hex(&h, alpha));
                        self.hex = h;
                        self.hex_bad = false;
                        ended = true;
                    }
                    None => self.hex_bad = true,
                }
            }
        }
        // The eyedropper: picks the Eyedropper tool (key I).
        let on = tool == "eyedropper";
        let resp = ui.interact(eye, id.with("eye"), Sense::click()).hand();
        {
            let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
            let p = ui.painter();
            p.rect_filled(eye, rad, if on { s.pal.chosen_bg } else if resp.hovered() { s.pal.hover_bg } else { s.pal.raised });
            p.rect_stroke(eye, rad, Stroke::new(1.0, if on { s.pal.chosen_bg } else { s.pal.line }), StrokeKind::Inside);
        }
        let ink = if on { s.pal.chosen_fg } else { s.pal.text };
        let tip = "Pick a colour from the drawing. This switches to the Eyedropper tool: click any colour you can see, then pick your drawing tool again.";
        resp.clone().tip(tip);
        if resp.clicked() {
            acts.push(Act::Eyedropper);
        }
        cx.shell.icons_mut().paint_at(ui, "eyedropper", eye.center(), 15.0, ink);
        if let Some(h) = sent {
            acts.push(Act::Colour(h));
        }
        if ended {
            acts.push(Act::Used);
        }
    }

    /// The small menu a right-click on a swatch opens: rename it, or take it out.
    fn swatch_menu(&mut self, ui: &mut Ui, s: Skin, acts: &mut Vec<Act>) {
        let Some(m) = self.menu.as_mut() else { return };
        let mut close = false;
        let spot = crate::app::shell::place::place_at(m.at, vec2(190.0, 104.0), ui.ctx().content_rect(), crate::app::shell::place::EDGE).rect;
        let area = egui::Area::new(Id::unique("swatch-menu")).order(egui::Order::Foreground).fixed_pos(spot.min).show(ui.ctx(), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(190.0, 104.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(s.look.metrics().radius_small.round() as u8), s.pal.raised);
            ui.painter().rect_stroke(r, CornerRadius::same(s.look.metrics().radius_small.round() as u8), Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
            let g = layout(ui.painter(), "Name", font(s.look, 700, s.look.metrics().fs_small), s.pal.muted);
            ui.painter().galley(pos2(r.left() + 10.0, r.top() + 8.0), g, Color32::PLACEHOLDER);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 26.0), vec2(170.0, 30.0))));
            let resp = controls::text_box(&mut child, s, Id::unique("swatch-name"), &mut m.name, 170.0, true, false, true);
            crate::app::controls::focus_when_opened(&child, &resp);
            let enter = resp.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape)) && (ui.input(|i| i.key_pressed(egui::Key::Enter)) || crate::app::controls::away_keeps());
            let rm = Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 64.0), vec2(170.0, 30.0));
            let rr = ui.interact(rm, Id::unique("swatch-remove"), Sense::click()).hand();
            if rr.hovered() {
                ui.painter().rect_filled(rm, crate::app::shell::theme::control_radius(), s.pal.hover_bg);
            }
            let g = layout(ui.painter(), "Remove from swatches", font(s.look, 600, s.look.metrics().fs), s.pal.danger);
            ui.painter().galley(pos2(rm.left() + 8.0, rm.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            (enter, rr.clicked())
        });
        let (enter, remove) = area.inner;
        if enter {
            acts.push(Act::RenameSwatch(m.id.clone(), m.name.clone()));
            close = true;
        }
        if remove {
            acts.push(Act::RemoveSwatch(m.id.clone()));
            close = true;
        }
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let away = ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p));
        if esc || away {
            // Leaving with a changed name keeps it, as the box does when it loses focus.
            if away && !close {
                acts.push(Act::RenameSwatch(m.id.clone(), m.name.clone()));
            }
            close = true;
        }
        if close {
            self.menu = None;
        }
    }

    /// Does what the controls asked, now the drawing of them is over.
    fn well_of(ctx: &gradients::Ctx) -> gradients::Well {
        gradients::Well::of(&ctx.store.ui().active_well.clone())
    }

    /// Runs something that changes the colours and the picked shapes (the store is free while the panel is not drawing).
    fn with_ctx(&self, cx: &mut PanelCx<'_>, f: impl FnOnce(&mut gradients::Ctx)) {
        let mut st = cx.store.borrow_mut();
        let mut ctx = gradients::Ctx { store: &mut st, choices: &cx.shell.prefs_win.choices, wells: &self.wells, pixel_wells: self.pixel_wells.get() };
        f(&mut ctx);
    }

    fn apply(&mut self, acts: Vec<Act>, cx: &mut PanelCx<'_>) {
        for a in acts {
            match a {
                Act::Well(w) => cx.store.borrow_mut().set_ui_with(|u| u.active_well = w.to_string()),
                Act::Colour(h) => self.with_ctx(cx, |ctx| ctx.pick_colour(&h)),
                Act::Used => {
                    let col = c::picker_colour(cx.store.borrow().ui());
                    self.recent.borrow_mut().note(&col);
                    self.wells.borrow_mut().end_gesture();
                }
                Act::Swap => self.with_ctx(cx, |ctx| ctx.swap_boxes()),
                Act::Reset => {
                    let (a, b) = self.start_pair.borrow().clone();
                    self.with_ctx(cx, |ctx| ctx.reset_boxes(&a, &b));
                }
                Act::None => self.with_ctx(cx, |ctx| ctx.set_none()),
                Act::Solid(col) => {
                    self.with_ctx(cx, |ctx| ctx.pick_colour(&col));
                    self.recent.borrow_mut().note(&col);
                }
                Act::Kind(kind) => {
                    self.with_ctx(cx, |ctx| {
                        let w = gradients::Well::of(&ctx.store.ui().active_well.clone());
                        ctx.set_paint_kind(w, kind);
                    });
                    self.wells.borrow_mut().end_gesture();
                }
                Act::StopSelect(i) => self.with_ctx(cx, |ctx| ctx.select_stop(Self::well_of(ctx), i)),
                Act::StopMove(i, at) => {
                    let mut now = i;
                    self.with_ctx(cx, |ctx| now = ctx.move_stop(Self::well_of(ctx), i, at));
                    if self.drag.is_some() {
                        self.drag = Some(now);
                    }
                }
                Act::StopAdd(at) => self.with_ctx(cx, |ctx| ctx.add_stop(Self::well_of(ctx), at)),
                Act::StopRemove(i) => self.with_ctx(cx, |ctx| ctx.remove_stop(Self::well_of(ctx), i)),
                Act::Reverse => self.with_ctx(cx, |ctx| ctx.reverse_stops(Self::well_of(ctx))),
                Act::Angle(a) => self.with_ctx(cx, |ctx| ctx.set_angle(Self::well_of(ctx), a)),
                Act::MatchGradients => {
                    self.with_ctx(cx, |ctx| ctx.match_gradients(Self::well_of(ctx)));
                    self.wells.borrow_mut().end_gesture();
                }
                Act::MatchColours => {
                    self.with_ctx(cx, |ctx| ctx.match_colours(Self::well_of(ctx)));
                    self.wells.borrow_mut().end_gesture();
                }
                Act::AddSwatch(col) => update_swatches(cx.store, "Add swatch", |v| v.push(c::new_swatch(&col))),
                Act::RenameSwatch(id, name) => {
                    let n = name.trim().to_string();
                    let cur = cx.store.borrow().doc().get("swatches").and_then(Value::as_array).and_then(|a| a.iter().find(|x| x.get("id").and_then(Value::as_str) == Some(id.as_str())).and_then(|x| x.get("name")).and_then(Value::as_str).map(str::to_string));
                    if !n.is_empty() && cur.as_deref() != Some(n.as_str()) && cur.is_some() {
                        update_swatches(cx.store, "Rename swatch", |v| {
                            if let Some(x) = v.iter_mut().find(|x| x.get("id").and_then(Value::as_str) == Some(id.as_str())) {
                                x["name"] = Value::String(n.clone());
                            }
                        });
                    }
                }
                Act::RemoveSwatch(id) => update_swatches(cx.store, "Remove swatch", |v| v.retain(|x| x.get("id").and_then(Value::as_str) != Some(id.as_str()))),
                Act::Eyedropper => cx.shell.request("tools.eyedropper"),
                Act::Recolour => cx.shell.request("colors.recolourAll"),
            }
        }
    }
}

/// A change to the drawing's swatches as one undo step (the recipes in `ColorsPanel.tsx`).
fn update_swatches(store: &Rc<RefCell<Store>>, label: &str, edit: impl FnOnce(&mut Vec<Value>)) {
    let mut st = store.borrow_mut();
    let mut v = st.doc().get("swatches").and_then(Value::as_array).cloned().unwrap_or_default();
    edit(&mut v);
    st.update(label, |d| void(d.put_key(&[], "swatches", Some(Value::Array(v)))), Default::default());
}

fn void<T>(_: T) {}

/// The commands the panel's keys run: X (swap A and B), Shift+X (which box is in front), Shift+D, / and the eyedropper (`src/tools/wells.ts`, `src/tools/eyedropper.ts`), and the
/// gradient commands (an angular or a diamond box, and making picked shapes match).
pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, start_pair: StartPair, wells: &gradients::Handle, choices: &fl_doc::choices::Choices, pixel_wells: &Rc<std::cell::Cell<bool>>) {
    let run = |table: &mut CommandTable, id: &str, f: Rc<dyn Fn(&mut gradients::Ctx)>| {
        let (st, wl, ch, px) = (store.clone(), wells.clone(), choices.clone(), pixel_wells.clone());
        table.register(id, Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                let mut ctx = gradients::Ctx { store: &mut s, choices: &ch, wells: &wl, pixel_wells: px.get() };
                f(&mut ctx);
            }
        }));
    };
    let on = |table: &mut CommandTable, id: &str, f: Rc<dyn Fn(&mut fl_doc::store::UiState)>| {
        let st = store.clone();
        table.register(id, Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui_with(|u| f(u));
            }
        }));
    };
    on(table, "colors.toggleWell", Rc::new(c::toggle_well));
    run(table, "colors.swap", Rc::new(|ctx| ctx.swap_boxes()));
    let tf = start_pair.clone();
    run(table, "colors.reset", Rc::new(move |ctx| {
        let (a, b) = tf.borrow().clone();
        ctx.reset_boxes(&a, &b)
    }));
    run(table, "colors.none", Rc::new(|ctx| ctx.set_none()));
    for kind in ["angular", "diamond"] {
        let (st, wl, ch, px) = (store.clone(), wells.clone(), choices.clone(), pixel_wells.clone());
        let (st2, wl2, ch2, px2) = (store.clone(), wells.clone(), choices.clone(), pixel_wells.clone());
        table.register(
            &format!("colors.{kind}"),
            Handler::new(move || {
                if let Ok(mut s) = st.try_borrow_mut() {
                    let mut ctx = gradients::Ctx { store: &mut s, choices: &ch, wells: &wl, pixel_wells: px.get() };
                    let w = gradients::Well::of(&ctx.store.ui().active_well.clone());
                    ctx.set_paint_kind(w, kind);
                    wl.borrow_mut().end_gesture();
                }
            })
            .enabled(move || st2.try_borrow_mut().map(|mut s| {
                let ctx = gradients::Ctx { store: &mut s, choices: &ch2, wells: &wl2, pixel_wells: px2.get() };
                let w = gradients::Well::of(&ctx.store.ui().active_well.clone());
                !px2.get() && !matches!(ctx.view(w), gradients::View::Nothing { .. }) || false
            }).unwrap_or(false))
            .reason(|| Some("Pick a shape that has a fill or an outline first, or click a colour so there is something to blend.".to_string())),
        );
    }
    for (id, gradient, words) in [("colors.matchGradients", true, "Pick shapes with different gradients first."), ("colors.matchColours", false, "Pick shapes with different colours first.")] {
        let (st, wl, ch, px) = (store.clone(), wells.clone(), choices.clone(), pixel_wells.clone());
        let (st2, wl2, ch2, px2) = (store.clone(), wells.clone(), choices.clone(), pixel_wells.clone());
        table.register(
            id,
            Handler::new(move || {
                if let Ok(mut s) = st.try_borrow_mut() {
                    let mut ctx = gradients::Ctx { store: &mut s, choices: &ch, wells: &wl, pixel_wells: px.get() };
                    let w = gradients::Well::of(&ctx.store.ui().active_well.clone());
                    if gradient { ctx.match_gradients(w) } else { ctx.match_colours(w) }
                    wl.borrow_mut().end_gesture();
                }
            })
            .enabled(move || st2.try_borrow_mut().map(|mut s| {
                let many = s.ui().selection.len() > 1;
                let ctx = gradients::Ctx { store: &mut s, choices: &ch2, wells: &wl2, pixel_wells: px2.get() };
                let w = gradients::Well::of(&ctx.store.ui().active_well.clone());
                many && match ctx.view(w) { gradients::View::Differ { .. } => gradient, gradients::View::Colours { .. } => !gradient, _ => false }
            }).unwrap_or(false))
            .reason(move || Some(words.to_string())),
        );
    }
    let (st, st2) = (store.clone(), store.clone());
    table.register(
        "tools.eyedropper",
        Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui(UiPatch { tool: Some("eyedropper".into()), ..Default::default() });
            }
        })
        .checked(move || st2.try_borrow().map(|s| s.ui().tool == "eyedropper").unwrap_or(false)),
    );
}

/// The fill the theme goes with: its highlight colour as `#rrggbb` (`themeFill`), so a new shape reads on white paper.
/// Colour A and colour B as Shift+D brings them back: the Starting colours preference's pair (`classic` borrows the theme's highlight).
pub type StartPair = Rc<RefCell<(String, String)>>;

pub fn start_pair_of(kind: &str, pal: &crate::app::shell::theme::Palette) -> (String, String) {
    fl_doc::colour::start_pair(kind, &theme_fill_of(pal))
}

pub fn theme_fill_of(pal: &crate::app::shell::theme::Palette) -> String {
    format!("#{:02x}{:02x}{:02x}", pal.chosen_bg.r(), pal.chosen_bg.g(), pal.chosen_bg.b())
}
