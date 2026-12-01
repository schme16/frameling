//! The Plugins page's Remote door rows (`src/remotedoor/PrefsRow.tsx`) and the door: what the rows show is the door's own state, and what they
//! are asked to do is what the door's window does, so the two never disagree.

use super::door::{Door, Outcome, SHOW_FOR};
use crate::app::prefs::plugins_link::{DoorAct, DoorLine, PluginsLink};
use crate::app::shell::Shell;
use std::time::Instant;

impl Door {
    /// Every frame: fills what the page shows, and does what it was asked. Call before `frame`, so a switch is acted on at once.
    pub fn sync_prefs(&mut self, ctx: &egui::Context, shell: &mut Shell) {
        let acts: Vec<DoorAct> = std::mem::take(&mut shell.plugins_link.borrow_mut().door_acts);
        let safe = shell.prefs.stream_safe;
        for a in acts {
            self.do_act(a, safe, shell);
        }
        // A shown key hides itself, and never stays on show once the window is shut or stream-safe is on.
        if safe || !shell.prefs_win.open || self.key_shown_at.is_some_and(|t| t.elapsed() >= SHOW_FOR) {
            self.key_shown_at = None;
        }
        if let Some(t) = self.key_shown_at {
            ctx.request_repaint_after(SHOW_FOR.saturating_sub(t.elapsed()) + std::time::Duration::from_millis(30));
        }
        if !shell.prefs_win.open {
            return;
        }
        let key = self.key_shown_at.map(|_| self.key());
        let mut link = shell.plugins_link.borrow_mut();
        fill(self, &mut link, key, safe);
    }

    fn do_act(&mut self, a: DoorAct, safe: bool, shell: &mut Shell) {
        match a {
            DoorAct::Switch(on) => self.wants().borrow_mut().toggle = Some(on),
            DoorAct::CopyAddress => self.wants().borrow_mut().copy_address = true,
            DoorAct::CopyKey => self.wants().borrow_mut().copy_key = true,
            DoorAct::Roll => self.wants().borrow_mut().roll = true,
            DoorAct::ToggleKey => {
                self.key_shown_at = if self.key_shown_at.is_some() || safe { None } else { Some(Instant::now()) };
            }
            DoorAct::Port(t) => self.port_text = t,
            DoorAct::UsePort => {
                let t = self.port_text.clone();
                if self.set_port(&t) {
                    let n = self.port;
                    self.says.push(if self.running() { format!("The remote door will use port {n} the next time you switch it on.") } else { format!("The remote door will use port {n}.") });
                } else {
                    self.says.push("Pick a port between 1024 and 65535.".into());
                }
            }
            DoorAct::Help => shell.open_help(Some("remote-door"), None, None),
        }
    }
}

fn fill(door: &Door, link: &mut PluginsLink, key: Option<String>, safe: bool) {
    let d = &mut link.door;
    d.running = door.running();
    d.moved = door.moved();
    d.port = if door.running() { door.address().rsplit(':').next().and_then(|p| p.trim_end_matches('/').parse().ok()).unwrap_or(door.port) } else { door.port };
    d.address = door.address();
    d.problem = door.problem.map(|p| if p == super::server::Problem::PortBusy { "port-busy" } else { "failed" });
    d.port_text = door.port_text.clone();
    d.key = key;
    d.safe = safe;
    d.log = door
        .log
        .iter()
        .take(12)
        .map(|e| DoorLine {
            at: e.at.clone(),
            what: e.what.clone(),
            note: e.note.clone(),
            outcome: match e.outcome {
                Outcome::Done => "done",
                Outcome::Refused => "refused",
                Outcome::Failed => "failed",
            },
        })
        .collect();
}
