//! The Marks tool's options (`MarksOptions.tsx`): what to draw, the pen's colour and thickness, where new marks belong, the one switch that
//! shows or hides every mark, and the two ways to clear them.

use super::GAP;
use crate::app::controls::{self, slider, SliderSpec, Skin};
use crate::app::dock::panel::PanelCx;
use egui::{vec2, Color32, Sense, Stroke, Ui};
use fl_doc::marks::{MARK_COLORS, MAX_W, MIN_W};

const SHAPES: [(&str, &str); 5] = [("arrow", "Arrow"), ("circle", "Circle"), ("scribble", "Sketch"), ("text", "Words"), ("erase", "Rub out")];
const PINS: [(&str, &str); 3] = [("frame", "This frame"), ("page", "The page"), ("layer", "This layer")];

/// The colour swatches (`MarkColours`).
fn swatches(ui: &mut Ui, s: Skin, pen: &crate::app::marks::Shared) {
    controls::head(ui, s, "Pen colour", None);
    ui.add_space(4.0);
    let now = pen.borrow().color.clone();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (value, name) in MARK_COLORS {
            let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
            let c = fl_doc::marks::colour_bytes(value).unwrap_or([0, 0, 0, 255]);
            let on = value == now;
            ui.painter().circle_filled(r.center(), 11.0, Color32::from_rgb(c[0], c[1], c[2]));
            ui.painter().circle_stroke(r.center(), 10.0, Stroke::new(if on { 2.5 } else { 1.5 }, if on { s.pal.focus } else { s.pal.line }));
            crate::app::shell::pointer::hand(&resp);
            let resp = resp.on_hover_text(name);
            if resp.clicked() {
                crate::app::marks::change(pen, |m| m.color = value.to_string());
            }
        }
    });
}

impl super::ToolOptionsPanel {
    pub(super) fn marks_options(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
        let Some(pen) = self.marks.clone() else { return };
        controls::tip(ui, s, "Drag to draw. Hold Shift for a straight 15 degree arrow or a true circle. Marks are for you and your reviewers: they never come out in an export.");
        ui.add_space(GAP);
        let (shape, w, show) = {
            let p = pen.borrow();
            (p.shape.clone(), p.w, p.show)
        };
        let names: Vec<&str> = SHAPES.iter().map(|x| x.1).collect();
        if let Some(i) = controls::choice_rows(ui, s, "marks-shape", "Draw", &names, SHAPES.iter().position(|x| x.0 == shape).unwrap_or(0), true, 3) {
            crate::app::marks::change(&pen, |m| m.shape = SHAPES[i].0.to_string());
        }
        ui.add_space(GAP);
        swatches(ui, s, &pen);
        ui.add_space(GAP);
        let out = slider(ui, s, "marks-thickness", "Thickness", w, &SliderSpec::new(MIN_W, MAX_W).step(1.0), &format!("{} px", w as i64), true);
        if let Some(v) = out.value {
            crate::app::marks::change(&pen, |m| m.w = v.round());
        }
        ui.add_space(GAP);
        let pin = self.choices.current_choice(crate::app::marks::PIN_CHOICE).unwrap_or_else(|| "frame".into());
        let pins: Vec<&str> = PINS.iter().map(|x| x.1).collect();
        if let Some(i) = controls::choice(ui, s, "marks-pin", "New marks belong to", &pins, PINS.iter().position(|x| x.0 == pin).unwrap_or(0), true) {
            self.choices.set_choice(crate::app::marks::PIN_CHOICE, Some(PINS[i].0));
        }
        ui.add_space(GAP);
        if controls::toggle(ui, s, "marks-show", "Show marks", show, true) {
            crate::app::marks::change(&pen, |m| m.show = !show);
        }
        ui.add_space(GAP);
        let (all, here) = fl_doc::marks::count_marks(cx.store.borrow().doc(), cx.store.borrow().ui().frame);
        if controls::button(ui, s, "marks-clear-frame", "Clear this frame", true, here > 0).on_hover_text("Remove the marks showing on this frame").clicked() {
            cx.shell.request("marks.clearFrame");
        }
        ui.add_space(4.0);
        if controls::button(ui, s, "marks-clear-all", "Clear all", true, all > 0).on_hover_text("Remove every mark on this page").clicked() {
            cx.shell.request("marks.clearAll");
        }
    }
}
