//! Mirror drawing's options and command (`src/tools/options/MirrorOptions.tsx`, `pixel.mirror`): off, left and right, top and bottom or both
//! ways, and where the mirror lines stand. Shown in the options of the brush, the pencil, the shapes and the eraser on a vector layer.

use super::{fmt, ToolOptionsPanel, ToolState, GAP};
use crate::app::ask::{Queue, ToastOpts};
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::draw::mirror::Mode;
use crate::app::shell::commands::{CommandTable, Handler};
use egui::Ui;
use std::cell::RefCell;
use std::rc::Rc;

const WAYS: [(Mode, &str); 4] = [(Mode::Off, "Off"), (Mode::Across, "Left and right"), (Mode::Down, "Top and bottom"), (Mode::Both, "Both ways")];

impl ToolOptionsPanel {
    /// "Mirror drawing" with its two lines, for a page `w` by `h`.
    pub(super) fn mirror_options(&mut self, ui: &mut Ui, s: Skin, w: f64, h: f64) {
        let m = self.state.borrow().mirror;
        let labels: Vec<&str> = WAYS.iter().map(|(_, l)| *l).collect();
        let now = WAYS.iter().position(|(k, _)| *k == m.mode).unwrap_or(0);
        if let Some(i) = controls::choice(ui, s, "tool-mirror", "Mirror drawing", &labels, now, true) {
            self.state.borrow_mut().set_mirror(|x| x.mode = WAYS[i].0);
        }
        if m.mode == Mode::Off || w <= 0.0 {
            return;
        }
        let shown = |at: Option<f64>, mid: f64| if at.is_none() { format!("Middle ({})", fmt(mid)) } else { fmt(at.unwrap_or(mid)) };
        if matches!(m.mode, Mode::Across | Mode::Both) {
            ui.add_space(GAP);
            let o = slider(ui, s, "tool-mirror-x", "Mirror line across", m.axis_x.unwrap_or(w / 2.0), &SliderSpec::new(0.0, w).step(1.0), &shown(m.axis_x, w / 2.0), true);
            if let Some(v) = o.value {
                self.state.borrow_mut().set_mirror(|x| x.axis_x = Some(v));
            }
        }
        if matches!(m.mode, Mode::Down | Mode::Both) {
            ui.add_space(GAP);
            let o = slider(ui, s, "tool-mirror-y", "Mirror line down", m.axis_y.unwrap_or(h / 2.0), &SliderSpec::new(0.0, h).step(1.0), &shown(m.axis_y, h / 2.0), true);
            if let Some(v) = o.value {
                self.state.borrow_mut().set_mirror(|x| x.axis_y = Some(v));
            }
        }
        if m.axis_x.is_some() || m.axis_y.is_some() {
            ui.add_space(GAP);
            if controls::button(ui, s, "tool-mirror-reset", "Back to the middle", true, true).clicked() {
                self.state.borrow_mut().set_mirror(|x| (x.axis_x, x.axis_y) = (None, None));
            }
        }
        ui.add_space(GAP);
    }
}

/// Shift+M: the next way round (`cycleMirror`), and what it now is, said in a toast.
pub fn register(table: &mut CommandTable, state: &Rc<RefCell<ToolState>>, asks: &Queue) {
    let (st, st2, q) = (state.clone(), state.clone(), asks.clone());
    let h = Handler::new(move || {
        let next = st.borrow().mirror.mode.next();
        st.borrow_mut().set_mirror(|x| x.mode = next);
        q.toast(next.words(), ToastOpts::default());
    })
    .checked(move || st2.borrow().mirror.mode != Mode::Off);
    table.register("pixel.mirror", h);
}
