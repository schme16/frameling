//! The timeline as a dock panel: `TimelinePanel::ui` (a plain widget, `app/timeline/`) in the room the dock gives it. Both this and the
//! window read the one timeline (its fit, its stats), so it is shared.

use std::cell::RefCell;
use std::rc::Rc;

use egui::{Align2, Ui};

use super::panel::{Panel, PanelCx};
use crate::app::shell::theme::font;
use crate::app::timeline::{Env as TimelineEnv, TimelinePanel};

pub struct TimelineDock {
    tl: Rc<RefCell<TimelinePanel>>,
}

impl TimelineDock {
    pub fn new(tl: Rc<RefCell<TimelinePanel>>) -> TimelineDock {
        TimelineDock { tl }
    }
}

impl Panel for TimelineDock {
    fn id(&self) -> &str {
        "timeline"
    }
    fn title(&self) -> &str {
        "Timeline"
    }
    fn icon(&self) -> &str {
        "timeline"
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        if cx.store.borrow().ui().file_path.is_none() {
            let r = ui.max_rect();
            ui.allocate_rect(r, egui::Sense::hover());
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "Open a drawing to see its timeline", font(cx.look, 600, 13.0), cx.pal.muted);
            return;
        }
        // For pictures beside today's app (scripts/native/timeline-compare.py): where the panel is, in window points.
        if std::env::var_os("FRAMELING_LOG_TIMELINE").is_some() {
            let r = ui.max_rect();
            println!("TIMELINE RECT {} {} {} {}", r.left(), r.top(), r.width(), r.height());
        }
        let mut requests = Vec::new();
        {
            let pal = cx.pal.clone();
            let mut env = TimelineEnv { pal: &pal, look: cx.look, icons: cx.shell.icons_mut(), requests: &mut requests };
            self.tl.borrow_mut().ui(ui, &mut cx.store.borrow_mut(), &mut env);
        }
        for id in requests {
            cx.shell.request(&id);
        }
    }
}
