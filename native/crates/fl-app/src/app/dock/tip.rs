//! The dock's way into the app's tooltips (`shell/tip.rs`): the same tip, except it stays quiet while something is carried or a menu
//! is open in the dock.

use egui::{Response, Ui};

#[allow(unused_imports)]
pub use crate::app::shell::tip::*;

use super::ui::Dock;

/// The tips' own state lives in the egui context now, so every panel and window shares it.
impl Dock {
    /// Says what the pointer is over, so the tip for it shows once the pointer has stayed a moment. Nothing shows while something is
    /// carried or a menu is open.
    pub fn tip(&mut self, ui: &Ui, resp: &Response, title: &str, desc: Option<&str>, keys: &[String]) {
        if self.st.drag.is_some() || self.rail.drag.is_some() || self.rail.carry.is_some() || self.st.menu.is_some() {
            return;
        }
        let _ = ui;
        crate::app::shell::tip::tip(resp, title, desc, keys);
    }
}
