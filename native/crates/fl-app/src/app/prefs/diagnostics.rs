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
pub const MEASURE_PLUGINS: &str = "diagnostics.measure-my-plugins";
pub const CHECK_MY_PEN: &str = "diagnostics.check-my-pen-with-quill";

pub fn show(pc: &mut PageCx, p: &mut Prefs, choices: &fl_doc::choices::Choices) -> PageOut {
    let mut out = PageOut::default();
    pc.title(Page::Diagnostics.name());
    for r in tables().setting_rows.iter().filter(|r| r.page == Page::Diagnostics && r.kind == Kind::Setting) {
        match r.id.as_str() {
            LOOK_FOR_UPDATES => {
                // Off in a build made without the updater: the switch says so rather than doing nothing.
                let has_updater = crate::app::release::update::enabled();
                if let Some(on) = pc.title_switch(&r.id, "New versions", &r.label, true, p.update_check, has_updater) {
                    p.update_check = on;
                    out.changed = true;
                }
                pc.intro("A little after Frameling starts, and twice a day, it asks GitHub whether a newer version is out. Nothing is downloaded until you press Update now.");
                pc.status(if !has_updater {
                    "This copy has no updater, so it never looks."
                } else if p.update_check {
                    "On. What goes: one request to this project's releases on GitHub, which sees your internet address like any website does. Nothing of yours goes with it: no drawing, no name, no count of what you do."
                } else {
                    "Off. Nothing is asked of anyone. Frameling never looks by itself, and the button below still works whenever you want to know."
                });
            }
            TELLING_THE_MAKERS => {
                if let Some(on) = pc.title_switch(&r.id, "Telling the makers", &r.label, true, p.beta_reports, true) {
                    p.beta_reports = on;
                    out.changed = true;
                }
                pc.intro("Send a bug report or crash notes, and read every word of it first. On in a beta build, off in an ordinary one.");
                pc.status(if p.beta_reports {
                    "On. A crash is reported by itself, and anything you write below goes when you press Send."
                } else {
                    "Off. Nothing is being sent. No crash reports, no counting of what you do, no ping when it starts, and nothing at all leaves this computer."
                });
                let b = Control::Buttons(vec![Btn::new("Write a report...").icon("info")]);
                if let Some(Change::Button(_)) = pc.row("diagnostics.write-a-report", "Write a report", Some("Say what went wrong, read exactly what would go, and send it only if you want to."), Some(b), None) {
                    crate::app::release::REPORT_REQUESTED.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            MEASURE_PLUGINS => {
                if let Some(on) = pc.title_switch(&r.id, "Plugin measuring", &r.label, true, p.plugin_diagnostics, true) {
                    p.plugin_diagnostics = on;
                    out.changed = true;
                }
                pc.intro("See how much memory and time your plugins use. The numbers show in Preferences, Plugins. It uses more memory, because every plugin needs its own process to be measured.");
                pc.status(if p.plugin_diagnostics { "On. Each plugin that is running shows its memory and how fast it answers on the Plugins page." } else { "Off. Nothing is measured." });
            }
            CHECK_MY_PEN => {
                pc.group("Mouse wheel");
                super::wheel_check::show(pc, &super::canvas_link::CanvasSettings::read(choices));
                pc.group("Pen and tablet");
                let b = Control::Buttons(vec![Btn::new("Check my pen with Quill").icon("pen")]);
                let hint = "Pen or tablet acting up? A quick check walks you through hover, press, lean, twist and the buttons, shows what your tablet's keys and dials send, then saves a small file with what it saw. It asks you to hover, press, lean and so on. Nothing is sent anywhere.";
                if let Some(Change::Button(_)) = pc.row(&r.id, &r.label, Some(hint), Some(b), None) {
                    crate::app::more6::pen_check::CHECK_REQUESTED.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            _ => {
                pc.row(&r.id, &r.label, r.hint.as_deref(), Some(Control::Switch { on: false }), Some("Not in the native app yet."));
            }
        }
    }
    out
}
