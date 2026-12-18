//! The options of the selection tools (`src/tools/options/SelectOptions.tsx`, `src/select/ClingSlider.tsx`): what a drag picks, how
//! strongly the magnetic lasso clings to an edge, and how to use the way in hand.

use super::{ToolOptionsPanel, GAP};
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::PanelCx;
use crate::app::draw::sel_xf::{is_on, AUTO_LAYER_CHOICE, HANDLES_CHOICE};
use crate::app::draw::select::SCOPE_CHOICE;

fn words(v: f64) -> &'static str {
    if v <= 3.0 {
        "Light"
    } else if v <= 7.0 {
        "Medium"
    } else {
        "Strong"
    }
}

/// How far from an edge (screen pixels) the magnetic lasso still clings to it, for a cling setting of 1 to 10 (`clingReach`).
fn reach(v: f64) -> f64 {
    3.0 + v.round().clamp(1.0, 10.0) * 3.0
}

impl ToolOptionsPanel {
    /// How strongly the magnetic lasso clings (today's `select.cling`), the same on vector and pixel layers.
    pub(super) fn cling_slider(&mut self, ui: &mut egui::Ui, s: Skin) {
        let v = self.state.borrow().cling;
        let o = slider(ui, s, "tool-cling", "How strongly it clings", v, &SliderSpec::new(1.0, 10.0).step(1.0), &format!("{} ({} px)", words(v), reach(v)), true);
        if let Some(n) = o.value {
            self.state.borrow_mut().set_cling(n);
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "How far from an edge it still reaches for it. Light only catches an edge right under the pointer; Strong grabs one from further off, so a rough trace still lands on the outline.");
    }

    pub(super) fn select(&mut self, ui: &mut egui::Ui, cx: &mut PanelCx<'_>, s: Skin, tool: &str) {
        let (count, merge) = {
            let st = cx.store.borrow();
            (st.ui().selection.len(), crate::app::draw::is_merge(&st))
        };
        // A merge layer has its own way (a box cuts out the part inside), so the question is only for layers that keep shapes separate.
        if !merge {
            let now = self.choices.current_choice(SCOPE_CHOICE).unwrap_or_default();
            let pick = controls::choice(ui, s, "tool-select-picks", "Picks", &["Just the bit", "Whole shapes"], usize::from(now == "whole"), true);
            if let Some(i) = pick {
                self.choices.set_choice(SCOPE_CHOICE, Some(if i == 0 { "parts" } else { "whole" }));
            }
            ui.add_space(4.0);
            controls::tip(ui, s, "Just the bit picks only the points and edges inside your drag, so you can move one corner. Whole shapes picks any shape your drag touches, all of it. Hold Ctrl for the other one for a single drag.");
            ui.add_space(GAP);
        }
        if tool == "select-magnetic" {
            self.cling_slider(ui, s);
            ui.add_space(GAP);
        }
        // The Select tool's two options: picking from any layer, and the Transform handles.
        let auto = is_on(self.choices.current_choice(AUTO_LAYER_CHOICE).as_deref());
        if controls::toggle(ui, s, "tool-select-auto-layer", "Pick from any layer", auto, true) {
            self.choices.set_choice(AUTO_LAYER_CHOICE, Some(if auto { "off" } else { "on" }));
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "On: a click picks whatever you can see under the pointer, on any layer, and the layer list moves there. Hidden layers are skipped. Off: it only picks from the layer you are on.");
        ui.add_space(GAP);
        let handles = is_on(self.choices.current_choice(HANDLES_CHOICE).as_deref());
        if controls::toggle(ui, s, "tool-select-handles", "Transform handles", handles, true) {
            self.choices.set_choice(HANDLES_CHOICE, Some(if handles { "off" } else { "on" }));
        }
        ui.add_space(4.0);
        controls::tip(ui, s, "Move, stretch, squash, slant and turn what you picked without changing tools. Off: Select keeps its own corner and round handles.");
        ui.add_space(GAP);
        let how = match tool {
            "select-magnetic" => "Trace roughly round shapes and the outline clings to their edges. Click to place a point, Backspace takes one back, Enter closes it.",
            "select-lasso" | "select-polygon" => "Click a shape, or draw a lasso round several (hold Alt as you let go for straight sides).",
            _ => "Click a shape, or drag a box round several.",
        };
        let first = if count > 0 { format!("{count} selected. ") } else { String::new() };
        if handles {
            controls::tip(ui, s, &format!("{first}{how} Hold Shift to add more."));
            ui.add_space(GAP);
            self.transform_options(ui, cx, s);
        } else {
            controls::tip(ui, s, &format!("{first}{how} Hold Shift to add more. Drag a corner to resize and the round handle to turn."));
        }
    }
}
