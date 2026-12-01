//! Preferences > Diagnostics: the rows that work now (looking for new versions, and telling the makers), beside the rows whose parts are
//! not in the native app yet (the plugin meter and the pen check), which stay greyed with their words.

use super::general::PageOut;
use super::index::{Kind, tables};
use super::page::PageCx;
use super::pages::Page;
use super::widgets::{Btn, Change, Control};
use crate::app::shell::prefs::Prefs;

/// A row that works: its key in the table, how it reads the preferences and how it writes them back.
pub const LOOK_FOR_UPDATES: &str = "diagnostics.look-for-new-versions";
pub const TELLING_THE_MAKERS: &str = "diagnostics.telling-the-makers";

pub fn show(pc: &mut PageCx, p: &mut Prefs) -> PageOut {
    let mut out = PageOut::default();
    pc.title(Page::Diagnostics.name());
    let soon = "Arrives with the pen check.";
    for r in tables().setting_rows.iter().filter(|r| r.page == Page::Diagnostics && r.kind == Kind::Setting) {
        match r.id.as_str() {
            LOOK_FOR_UPDATES => {
                // Off in a build made without the updater: the switch says so rather than doing nothing.
                let later = (!crate::app::release::update::enabled()).then_some("This copy has no updater, so it never looks.");
                if let Some(Change::Switch(on)) = pc.row(&r.id, &r.label, r.hint.as_deref(), Some(Control::Switch { on: p.update_check }), later) {
                    p.update_check = on;
                    out.changed = true;
                }
            }
            TELLING_THE_MAKERS => {
                if let Some(Change::Switch(on)) = pc.row(&r.id, &r.label, r.hint.as_deref(), Some(Control::Switch { on: p.beta_reports }), None) {
                    p.beta_reports = on;
                    out.changed = true;
                }
                let b = Control::Buttons(vec![Btn::new("Write a report...").icon("info")]);
                if let Some(Change::Button(_)) = pc.row("diagnostics.write-a-report", "Write a report", Some("Say what went wrong, read exactly what would go, and send it only if you want to."), Some(b), None) {
                    crate::app::release::REPORT_REQUESTED.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            _ => {
                pc.row(&r.id, &r.label, r.hint.as_deref(), Some(Control::Switch { on: false }), Some(soon));
            }
        }
    }
    out
}
