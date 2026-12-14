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
        // Only the blank page the app starts with has no timeline to show: a new drawing from the cards or an imported one is a real
        // document even before it has a file.
        if is_placeholder(cx.store.borrow().doc()) {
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

/// True for the blank page the app starts with (`host::blank_doc`), which is not a drawing yet.
pub fn is_placeholder(doc: &serde_json::Value) -> bool {
    doc.get("id").and_then(serde_json::Value::as_str) == Some("d_blank")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::files::new_doc::{doc_from_preset, PRESETS};
    use crate::app::host::blank_doc;

    #[test]
    fn only_the_blank_page_the_app_starts_with_hides_the_timeline() {
        assert!(is_placeholder(&blank_doc()), "the start page has nothing to show");
        // It has no timeline, so it is a still picture: one frame, no frame keys, no playback, no frame in the status bar.
        assert!(!fl_doc::animation::is_animated(&blank_doc()) && !fl_export::plan::is_animated(&blank_doc()), "the start page is not an animation");
        // A new drawing from the start screen's cards has no file yet, and it is a real drawing: its timeline shows.
        for p in PRESETS.iter() {
            let doc = doc_from_preset(p);
            assert!(!is_placeholder(&doc), "{} starts with a timeline", p.title);
        }
        // So does an imported one, whatever its id.
        let imported = serde_json::json!({"id": "d_imported", "layers": []});
        assert!(!is_placeholder(&imported));
    }
}
