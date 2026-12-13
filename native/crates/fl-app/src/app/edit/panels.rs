//! The Position and size and the Align and space out sections of Properties (`src/symbols/SelectionNumbers.tsx`,
//! `src/select/AlignSection.tsx`). They only read the document and queue `EditCmd`s for the drawing tools, so a typed number, a button and
//! the Edit menu all land the same way, as one undo step.

use super::cmds::{EditCmd, InstanceField, NumChange};
use super::commands::{picked_count, Queue};
use super::state::EditState;
use super::widgets::{chip, note, num_box, shown, NumOut};
use crate::app::controls::Skin;
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::draw::clip::{selected_shapes, ToolCmd};
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::themed_scroll;
use egui::{pos2, vec2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::edit_ops::{self as eo, AlignKind, AlignTo, Axis};
use fl_doc::jv::s;
use fl_doc::shape_geom::shapes_bounds;
use fl_doc::shape_kinds::ShapeKinds;
use serde_json::Value;
use std::rc::Rc;

const PAD: f32 = 12.0;

fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

/// How the panel is laid out and how tall it came out, so a section of Properties is as tall as it needs.
pub(crate) fn scrolled(ui: &mut Ui, cx: &mut PanelCx<'_>, id: &str, height: &mut f32, body: impl FnOnce(&mut Ui, &mut PanelCx<'_>, Skin)) {
    let pal = cx.pal.clone();
    let before = *height;
    let mut used = 0.0;
    themed_scroll(ui, &pal, id, |ui| {
        let top = ui.cursor().top();
        egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
            let skin = Skin::new(&pal, cx.look);
            body(ui, cx, skin);
        });
        used = ui.min_rect().bottom() - top;
    });
    if used > 0.0 && (used - before).abs() > 0.5 {
        *height = used;
        ui.ctx().request_repaint();
    }
}

// ---------------------------------------------------------------- Align and space out

/// One align button's picture: the bar the shapes line up on, and two bars of different lengths lined up on it (16 x 16, as today's).
fn glyph(kind: Option<AlignKind>, axis: Option<Axis>) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
    // (lines as x1, y1, x2, y2), (rects as x, y, w, h)
    match (kind, axis) {
        (Some(AlignKind::Left), _) => (vec![[2.5, 1.5, 2.5, 14.5]], vec![[5.0, 3.5, 9.0, 3.4], [5.0, 9.1, 5.5, 3.4]]),
        (Some(AlignKind::Centre), _) => (vec![[8.0, 1.5, 8.0, 14.5]], vec![[3.0, 3.5, 10.0, 3.4], [4.8, 9.1, 6.4, 3.4]]),
        (Some(AlignKind::Right), _) => (vec![[13.5, 1.5, 13.5, 14.5]], vec![[2.0, 3.5, 9.0, 3.4], [5.5, 9.1, 5.5, 3.4]]),
        (Some(AlignKind::Top), _) => (vec![[1.5, 2.5, 14.5, 2.5]], vec![[3.5, 5.0, 3.4, 9.0], [9.1, 5.0, 3.4, 5.5]]),
        (Some(AlignKind::Middle), _) => (vec![[1.5, 8.0, 14.5, 8.0]], vec![[3.5, 3.0, 3.4, 10.0], [9.1, 4.8, 3.4, 6.4]]),
        (Some(AlignKind::Bottom), _) => (vec![[1.5, 13.5, 14.5, 13.5]], vec![[3.5, 2.0, 3.4, 9.0], [9.1, 5.5, 3.4, 5.5]]),
        (None, Some(Axis::Across)) => (vec![[1.5, 2.0, 1.5, 14.0], [14.5, 2.0, 14.5, 14.0]], vec![[5.4, 4.5, 5.2, 7.0]]),
        _ => (vec![[2.0, 1.5, 14.0, 1.5], [2.0, 14.5, 14.0, 14.5]], vec![[4.5, 5.4, 7.0, 5.2]]),
    }
}

/// A square button with a picture of what it does; true when pressed.
fn glyph_button(ui: &mut Ui, s: Skin, id: Id, g: (Vec<[f32; 4]>, Vec<[f32; 4]>), tip: &str, desc: &str, enabled: bool) -> bool {
    let m = s.look.metrics();
    let (r, _) = ui.allocate_exact_size(vec2(32.0, 30.0), Sense::hover());
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    if enabled {
        crate::app::shell::pointer::hand(&resp);
    }
    let p = ui.painter();
    p.rect_filled(r, cr(m.radius_small), if resp.hovered() && enabled { s.pal.hover_bg } else { s.pal.bg });
    p.rect_stroke(r, cr(m.radius_small), Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
    let ink = if enabled { s.pal.text } else { s.pal.faint };
    let o = r.center() - vec2(8.0, 8.0);
    let st = Stroke::new(1.4, ink);
    for l in &g.0 {
        p.line_segment([o.to_vec2().to_pos2() + vec2(l[0], l[1]), o.to_vec2().to_pos2() + vec2(l[2], l[3])], st);
    }
    for b in &g.1 {
        let br = Rect::from_min_size(pos2(o.x + b[0], o.y + b[1]), vec2(b[2], b[3]));
        p.rect_stroke(br, cr(0.8), st, StrokeKind::Middle);
    }
    if resp.has_focus() {
        p.rect_stroke(r, cr(m.radius_small), Stroke::new(2.0, s.pal.focus), StrokeKind::Outside);
    }
    resp.clone().tip_full(tip, Some(desc), &[]);
    enabled && resp.clicked()
}

pub struct AlignPanel {
    store: Rc<std::cell::RefCell<fl_doc::store::Store>>,
    cmds: Queue,
    state: Rc<EditState>,
    gap: String,
    height: f32,
}

impl AlignPanel {
    pub fn new(store: Rc<std::cell::RefCell<fl_doc::store::Store>>, cmds: Queue, state: Rc<EditState>) -> AlignPanel {
        AlignPanel { store, cmds, state, gap: String::new(), height: 140.0 }
    }
}

const ALIGN_BUTTONS: [(AlignKind, &str, &str); 6] = [
    (AlignKind::Left, "Align left", "Line up on the left edges"),
    (AlignKind::Centre, "Align centre", "Line up on one middle line, side to side"),
    (AlignKind::Right, "Align right", "Line up on the right edges"),
    (AlignKind::Top, "Align top", "Line up on the top edges"),
    (AlignKind::Middle, "Align middle", "Line up on one middle line, up and down"),
    (AlignKind::Bottom, "Align bottom", "Line up on the bottom edges"),
];

impl Panel for AlignPanel {
    fn id(&self) -> &str {
        "align"
    }
    fn title(&self) -> &str {
        "Align and space out"
    }
    fn icon(&self) -> &str {
        "grid"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let (n, doc_dpi) = {
            let st = self.store.borrow();
            (picked_count(&st), st.doc().get("dpi").and_then(Value::as_f64))
        };
        let unit = cx.shell.prefs.units.clone();
        let wanted = self.state.align_to();
        let to = if n == 0 { AlignTo::Page } else { eo::align_target(n, wanted) };
        let where_ = if to == AlignTo::Page { "the page" } else { "the box round them" };
        let mut h = self.height;
        let (cmds, state, gap) = (self.cmds.clone(), self.state.clone(), &mut self.gap);
        scrolled(ui, cx, "align-scroll", &mut h, |ui, _cx, s| {
            let m = s.look.metrics();
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            ui.horizontal_wrapped(|ui| {
                for (kind, label, tip) in ALIGN_BUTTONS {
                    if glyph_button(ui, s, Id::unique(("align", label)), glyph(Some(kind), None), label, &format!("{tip}, to {where_}."), n > 0) {
                        cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::Align { kind, wanted }));
                    }
                }
            });
            if n > 1 {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let g = ui.painter().layout_no_wrap("Line up to".into(), font(s.look, 700, m.fs_small), s.pal.muted);
                    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
                    for (t, label, tip) in [(AlignTo::Selection, "Their box", "The box round everything you picked."), (AlignTo::Page, "The page", "The edges and middle of the page.")] {
                        if chip(ui, s, Id::unique(("align-to", label)), label, wanted == t, true).tip_full(label, Some(tip), &[]).clicked() {
                            state.set_align_to(t);
                        }
                    }
                });
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (axis, label, desc) in [(Axis::Across, "Space out across", "Make the gaps between three or more shapes the same, left to right."), (Axis::Down, "Space out down", "Make the gaps between three or more shapes the same, top to bottom.")] {
                    if glyph_button(ui, s, Id::unique(("spread", label)), glyph(None, Some(axis)), label, desc, n >= eo::MIN_SPREAD) {
                        let dpi = eo::clean_dpi(doc_dpi);
                        let g = gap.trim().parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| eo::to_px(v, &unit, dpi));
                        cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::Spread { axis, gap: g }));
                    }
                }
                ui.add_space((ui.available_width() - 84.0).max(0.0));
                let places = eo::unit_places(&unit);
                let id = Id::unique("align-gap");
                let suffix = if unit == "px" { "" } else { unit.as_str() };
                let _ = places;
                gap_box(ui, s, id, gap, suffix);
            });
            ui.add_space(6.0);
            let tip = match n {
                1 => "One shape lines up to the page.".to_string(),
                0 => "Lines up to the page. Spacing out needs three or more shapes.".to_string(),
                _ => format!("Pick three or more shapes to space them out. Lining up goes to {where_}."),
            };
            note(ui, s, &tip);
        });
        self.height = h;
    }
}

/// The Gap box: empty means "even"; a number sets the gap between each exactly.
fn gap_box(ui: &mut Ui, s: Skin, id: Id, text: &mut String, suffix: &str) {
    let m = s.look.metrics();
    let g = ui.painter().layout_no_wrap("Gap".into(), font(s.look, 700, m.fs_small), s.pal.muted);
    let label_h = g.size().y + 3.0;
    let (r, _) = ui.allocate_exact_size(vec2(84.0, label_h + 28.0), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
    let boxr = Rect::from_min_size(pos2(r.left(), r.top() + label_h), vec2(84.0, 28.0));
    ui.painter().rect_filled(boxr, cr(m.radius_small), s.pal.bg);
    let edit_r = Rect::from_min_max(pos2(boxr.left() + 8.0, boxr.top()), pos2(boxr.right() - if suffix.is_empty() { 4.0 } else { 24.0 }, boxr.bottom()));
    let te = egui::TextEdit::singleline(text).id(id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).font(font(s.look, 400, m.fs)).text_color(s.pal.text).hint_text(egui::RichText::new("even").color(s.pal.faint)).align(egui::Align2::LEFT_CENTER).desired_width(edit_r.width());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(edit_r));
    let resp = child.add(te).tip_full("Gap", Some("Leave this empty to share out the room the shapes already take. Type a number to set the gap between each one exactly."), &[]);
    if !suffix.is_empty() {
        let g = ui.painter().layout_no_wrap(suffix.to_string(), font(s.look, 400, m.fs_small), s.pal.faint);
        ui.painter().galley(pos2(boxr.right() - 8.0 - g.size().x, boxr.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    }
    ui.painter().rect_stroke(boxr, cr(m.radius_small), Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
    if resp.has_focus() {
        ui.painter().rect_stroke(boxr, cr(m.radius_small), Stroke::new(2.0, s.pal.focus), StrokeKind::Outside);
    }
}

// ---------------------------------------------------------------- Position and size

pub struct PositionPanel {
    store: Rc<std::cell::RefCell<fl_doc::store::Store>>,
    cmds: Queue,
    state: Rc<EditState>,
    kinds: ShapeKinds,
    keep: bool,
    height: f32,
}

impl PositionPanel {
    pub fn new(store: Rc<std::cell::RefCell<fl_doc::store::Store>>, cmds: Queue, state: Rc<EditState>) -> PositionPanel {
        PositionPanel { store, cmds, state, kinds: crate::app::draw::kinds::kinds(), keep: true, height: 200.0 }
    }
}

/// What the section shows for the picked shapes.
enum Body {
    Nothing,
    Pixels,
    Shapes(eo::Rect),
    Symbol(Value, eo::Rect),
}

impl Panel for PositionPanel {
    fn id(&self) -> &str {
        "selection-numbers"
    }
    fn title(&self) -> &str {
        "Position and size"
    }
    fn icon(&self) -> &str {
        "transform"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let (body, dpi) = {
            let st = self.store.borrow();
            let layer_kind = fl_doc::doc::find_layer(st.doc(), st.ui().active_layer_id.as_deref()).and_then(|l| s(l, "kind")).map(String::from);
            let dpi = eo::clean_dpi(st.doc().get("dpi").and_then(Value::as_f64));
            let body = if layer_kind.as_deref() == Some("pixel") {
                Body::Pixels
            } else {
                let sel = selected_shapes(&st);
                match shapes_bounds(st.doc(), &self.kinds, &sel) {
                    None => Body::Nothing,
                    Some(b) => {
                        let rect = eo::Rect { x: b.x, y: b.y, w: b.w, h: b.h };
                        match sel.as_slice() {
                            [one] if s(one, "type") == Some("instance") => Body::Symbol(one.clone(), rect),
                            _ => Body::Shapes(rect),
                        }
                    }
                }
            };
            (body, dpi)
        };
        let unit = cx.shell.prefs.units.clone();
        let mut focus = self.state.focus_numbers.take();
        let (cmds, mut keep, mut h) = (self.cmds.clone(), self.keep, self.height);
        scrolled(ui, cx, "position-scroll", &mut h, |ui, _cx, s| {
            let m = s.look.metrics();
            let len = |px: f64| shown(eo::px_to(px, &unit, dpi)).replace("-0", "0");
            let suffix = if unit == "px" { "" } else { unit.as_str() };
            let step = if unit == "px" { 1.0 } else { 10f64.powi(-(eo::unit_places(&unit) as i32)) };
            let send = |c: EditCmd| cmds.borrow_mut().push(ToolCmd::Edit(c));
            // Whatever was typed or stepped goes through the same place: the number in the unit, back to pixels.
            let px = |o: NumOut| match o {
                NumOut::Set(v) | NumOut::Step(v) => eo::to_px(v, &unit, dpi),
            };
            let plain = |o: NumOut| match o {
                NumOut::Set(v) | NumOut::Step(v) => v,
            };
            match body {
                Body::Nothing => note(ui, s, "Select something on the canvas to place it exactly."),
                Body::Pixels => note(ui, s, "Position and size for selected pixels, in whole pixels of the art, comes with the pixel work. Shapes work here already."),
                Body::Shapes(b) => {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    let mut cells = super::widgets::Cells::new(ui, 6);
                    let (a, c) = (cells.next(ui, s), cells.next(ui, s));
                    if let Some(o) = num_box(ui, s, Id::unique("num-x"), "X", &len(b.x), suffix, a, step, std::mem::take(&mut focus)) {
                        send(EditCmd::Number(NumChange::Move { x: Some(px(o)), y: None }));
                    }
                    if let Some(o) = num_box(ui, s, Id::unique("num-y"), "Y", &len(b.y), suffix, c, step, false) {
                        send(EditCmd::Number(NumChange::Move { x: None, y: Some(px(o)) }));
                    }
                    let (a, c) = (cells.next(ui, s), cells.next(ui, s));
                    if let Some(o) = num_box(ui, s, Id::unique("num-w"), "Width", &len(b.w), suffix, a, step, false) {
                        send(EditCmd::Number(NumChange::Size { w: Some(px(o)), h: None, keep }));
                    }
                    if let Some(o) = num_box(ui, s, Id::unique("num-h"), "Height", &len(b.h), suffix, c, step, false) {
                        send(EditCmd::Number(NumChange::Size { w: None, h: Some(px(o)), keep }));
                    }
                    let (a, c) = (cells.next(ui, s), cells.next(ui, s));
                    if let Some(o) = num_box(ui, s, Id::unique("num-turn"), "Turn by", "0", "\u{b0}", a, 1.0, false) {
                        send(EditCmd::Number(NumChange::Turn(plain(o))));
                    }
                    if let Some(o) = num_box(ui, s, Id::unique("num-slant"), "Slant by", "0", "\u{b0}", c, 1.0, false) {
                        send(EditCmd::Number(NumChange::Slant(plain(o))));
                    }
                    keep_box(ui, s, &mut keep);
                    note(ui, s, "X and Y are the left and top of the selection's box. Turn and Slant go by the amount you type, from where the shapes are now.");
                }
                Body::Symbol(inst, b) => {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    let mut cells = super::widgets::Cells::new(ui, 6);
                    let t = &inst["transform"];
                    let f = |k: &str, d: f64| t.get(k).and_then(Value::as_f64).unwrap_or(d);
                    let (a, c) = (cells.next(ui, s), cells.next(ui, s));
                    if let Some(o) = num_box(ui, s, Id::unique("inst-x"), "X", &len(f("x", 0.0)), suffix, a, step, std::mem::take(&mut focus)) {
                        send(EditCmd::Instance { field: InstanceField::X, value: px(o) });
                    }
                    if let Some(o) = num_box(ui, s, Id::unique("inst-y"), "Y", &len(f("y", 0.0)), suffix, c, step, false) {
                        send(EditCmd::Instance { field: InstanceField::Y, value: px(o) });
                    }
                    let (a, c) = (cells.next(ui, s), cells.next(ui, s));
                    if let Some(o) = num_box(ui, s, Id::unique("inst-sx"), "Width", &shown(f("scaleX", 1.0) * 100.0), "%", a, 1.0, false) {
                        send(EditCmd::Instance { field: InstanceField::ScaleX, value: plain(o) / 100.0 });
                    }
                    if let Some(o) = num_box(ui, s, Id::unique("inst-sy"), "Height", &shown(f("scaleY", 1.0) * 100.0), "%", c, 1.0, false) {
                        send(EditCmd::Instance { field: InstanceField::ScaleY, value: plain(o) / 100.0 });
                    }
                    let (a, c) = (cells.next(ui, s), cells.next(ui, s));
                    if let Some(o) = num_box(ui, s, Id::unique("inst-rot"), "Turn", &shown(f("rotation", 0.0)), "\u{b0}", a, 1.0, false) {
                        send(EditCmd::Instance { field: InstanceField::Rotation, value: plain(o) });
                    }
                    if let Some(o) = num_box(ui, s, Id::unique("inst-skew"), "Slant", &shown(f("skew", 0.0)), "\u{b0}", c, 1.0, false) {
                        send(EditCmd::Instance { field: InstanceField::Skew, value: plain(o) });
                    }
                    let g = ui.painter().layout(format!("Size on the page: {}", eo::format_size(b.w, b.h, &unit, dpi)), font(s.look, 400, m.fs_small), s.pal.muted, ui.available_width());
                    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
                    ui.add_space(8.0);
                    if crate::app::controls::button(ui, s, "inst-reset", "Reset size and turn", false, true).on_hover_text("Back to full size and straight, where it stands").clicked() {
                        send(EditCmd::ResetInstance);
                    }
                }
            }
        });
        self.keep = keep;
        self.height = h;
    }
}

/// "Keep proportions": typing a width also sets the height, and the other way round.
fn keep_box(ui: &mut Ui, s: Skin, on: &mut bool) {
    let m = s.look.metrics();
    let g = ui.painter().layout_no_wrap("Keep proportions".into(), font(s.look, 400, m.fs_small), s.pal.text);
    let (r, _) = ui.allocate_exact_size(vec2(16.0 + 8.0 + g.size().x, 20.0), Sense::hover());
    let resp = ui.interact(r, Id::unique("num-keep"), Sense::click());
    crate::app::shell::pointer::hand(&resp);
    let b = Rect::from_center_size(pos2(r.left() + 8.0, r.center().y), vec2(16.0, 16.0));
    let p = ui.painter();
    p.rect_filled(b, cr(3.0), if *on { s.pal.sunny } else { s.pal.bg });
    p.rect_stroke(b, cr(3.0), Stroke::new(1.0, if *on { s.pal.sunny } else { s.pal.faint }), StrokeKind::Inside);
    if *on {
        let c = b.center();
        p.line_segment([pos2(c.x - 4.0, c.y), pos2(c.x - 1.0, c.y + 3.5)], Stroke::new(2.0, s.pal.chosen_fg));
        p.line_segment([pos2(c.x - 1.0, c.y + 3.5), pos2(c.x + 4.5, c.y - 3.5)], Stroke::new(2.0, s.pal.chosen_fg));
    }
    p.galley(pos2(r.left() + 24.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    resp.clone().tip("Typing a width also sets the height, and the other way round, so the shape doesn't squash");
    if resp.clicked() {
        *on = !*on;
    }
}
