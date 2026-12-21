//! The Transform tool's options (`src/transform/Options.tsx`): what the box has done so far in numbers, Apply and Put back, the pivot, and what
//! pixels go through.

use crate::app::controls::{self, Skin};
use crate::app::dock::panel::PanelCx;
use egui::Ui;

fn num(v: f64) -> String {
    let r = (v * 10.0 + 0.5).floor() / 10.0;
    if r == r.trunc() {
        format!("{}", r as i64)
    } else {
        format!("{r}")
    }
}

impl super::ToolOptionsPanel {
    pub(super) fn transform_options(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin) {
        let info = self.state.borrow().xf_info;
        let words = match info.readout {
            Some(r) => format!("Width {}, height {}, turned {}\u{b0}, slanted {}\u{b0}.", num(r.w), num(r.h), num(r.turn), num(r.slant)),
            None if info.layers > 0 => format!("{} picked. Drag in the box to move {} together, a corner or side to stretch, the knob to turn. Arrow keys nudge.", if info.layers == 1 { "1 layer".to_string() } else { format!("{} layers", info.layers) }, if info.layers == 1 { "it" } else { "them" }),
            None => "Nothing selected.".to_string(),
        };
        controls::tip(ui, s, &words);
        ui.add_space(super::GAP);
        if controls::button(ui, s, "transform-apply", "Apply", true, info.dirty).clicked() {
            cx.shell.request("transform.apply");
        }
        ui.add_space(4.0);
        if controls::button(ui, s, "transform-put-back", "Put back", true, info.dirty).clicked() {
            cx.shell.request("transform.putBack");
        }
        ui.add_space(4.0);
        if controls::button(ui, s, "transform-pivot", "Pivot to the middle", true, info.boxed).clicked() {
            cx.shell.request("transform.pivotMiddle");
        }
        ui.add_space(super::GAP);
        if info.pixel {
            controls::tip(ui, s, "Turning, slanting and stretching pixels blends them, so doing it over and over softens the art.");
            ui.add_space(super::GAP);
        }
        let skew = if self.choices.current_choice(crate::app::draw::transform::SKEW_CHOICE).as_deref() == Some("shift") { "Shift" } else { "Ctrl" };
        controls::tip(ui, s, &format!("Drag the middle to move. Corners stretch (Shift keeps the shape, Alt works from the pivot). Sides squash; hold {skew} to slant. The round knob turns, and Shift snaps it. Drag the little cross to move the pivot. Enter applies, Escape puts it back."));
    }
}
