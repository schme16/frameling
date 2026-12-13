//! The Firebot setup file (`streamdoor.firebotSetup`) and the walk-through for going live (`audience.walk`): `src/streamdoor/firebotFile.ts`,
//! `src/golive/`. The file's text is `fl_stream::firebot`. The walk-through is the Go live quest; this keeps what the person has done on
//! the Streaming page so its checks can tell a step really happened (a copy that worked, a file that saved), the way `streamMarks.ts` does.

use super::Stream;
use crate::app::ask::{Kind as ToastKind, Request, ToastOpts};
use crate::app::quests::runtime::{Cmd, QState};
use crate::app::quests::types::GoLiveSnapshot;
use crate::app::shell::commands::{CommandTable, Handler};
use fl_stream::firebot::{firebot_setup_text, FIREBOT_SETUP_FILE};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{channel, TryRecvError};

/// Things done on the Streaming page this session, for the Go live checks. Never saved.
pub const DOOR_ADDRESS: &str = "doorAddress";
pub const SETUP_FILE: &str = "setupFile";
pub const OVERLAY_ADDRESS: &str = "overlayAddress";
pub const OVERLAY_TEST: &str = "overlayTest";

/// The three things Go live needs switched on.
const NEEDS: [&str; 3] = ["stream-door", "stream-overlay", "stream-twitch"];

impl Stream {
    /// Says that something worked (called by the button or command itself, only once it has).
    pub fn mark(&self, m: &'static str) {
        self.st.borrow_mut().ui.marks.insert(m);
    }

    pub fn has_mark(&self, m: &str) -> bool {
        self.st.borrow().ui.marks.contains(m)
    }

    /// The quest clears them when it starts, so a step counts only when it is done during the quest.
    pub fn reset_marks(&self) {
        self.st.borrow_mut().ui.marks.clear();
    }

    /// The address to put in the file: the one in use, or the one the door will try when it is closed.
    pub fn setup_address(&self) -> String {
        let st = self.st.borrow();
        let s = st.server.status();
        if s.running && !s.address.is_empty() {
            s.address.clone()
        } else {
            format!("http://127.0.0.1:{}", st.saved.door_port)
        }
    }

    /// Asks where to save the file (on a thread of its own, so the window keeps turning), then writes it. `FRAMELING_AUTOMATION_DIR` answers
    /// for a test harness, as in the Export window.
    pub fn save_firebot_setup(&self) {
        if self.st.borrow().ui.firebot.is_some() {
            return;
        }
        let text = firebot_setup_text(&self.setup_address());
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        std::thread::Builder::new()
            .name("firebot-setup".into())
            .spawn(move || {
                let target = match std::env::var_os("FRAMELING_AUTOMATION_DIR") {
                    Some(d) => {
                        let d = std::path::PathBuf::from(d);
                        let _ = std::fs::create_dir_all(&d);
                        Some(d.join(FIREBOT_SETUP_FILE))
                    }
                    None => crate::app::files::picker::Picker::new().set_title("Save the Firebot setup file").set_file_name(FIREBOT_SETUP_FILE).add_filter("Firebot setup", &["firebotsetup"]).save_file(),
                };
                let _ = tx.send(target.map(|p| std::fs::write(p, text).is_ok()));
                ctx.request_repaint();
            })
            .expect("a thread to ask on");
        self.st.borrow_mut().ui.firebot = Some(rx);
    }

    /// Once a frame: the answer to "where to save", when it is in.
    pub fn poll_firebot_setup(&self) {
        let got = match &self.st.borrow().ui.firebot {
            None => return,
            Some(rx) => rx.try_recv(),
        };
        match got {
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) | Ok(None) => self.st.borrow_mut().ui.firebot = None,
            Ok(Some(saved)) => {
                self.st.borrow_mut().ui.firebot = None;
                if saved {
                    self.mark(SETUP_FILE);
                    self.toast("Saved. Your key is not in the file. In Firebot, open the File menu, then Firebot Setups, then Import Firebot Setup. Paste the key when it asks (Copy beside Key here).");
                } else {
                    self.hub.asks.toast("Could not save the Firebot setup file.", ToastOpts { kind: Some(ToastKind::Warn), ..Default::default() });
                }
            }
        }
    }

    /// The app as the Go live checks see it (`snapshot` in `src/golive/quest.ts`). The OBS link is not in this version yet, so that step never
    /// ticks by itself (it can be skipped, like the others you don't use).
    pub fn golive_snapshot(&self, stream_safe: bool) -> GoLiveSnapshot {
        GoLiveSnapshot {
            audience_on: self.audience_on(),
            setup_file_saved: self.has_mark(SETUP_FILE),
            door_address_copied: self.has_mark(DOOR_ADDRESS),
            obs_connected: false,
            stream_safe_on: stream_safe,
            twitch_signed_in: self.st.borrow().twitch.status().state == fl_stream::twitch::SignState::SignedIn,
            overlay_address_copied: self.has_mark(OVERLAY_ADDRESS),
            overlay_tested: self.has_mark(OVERLAY_TEST),
        }
    }

    /// The streaming tools the quest needs are all there.
    pub fn golive_ready(&self) -> bool {
        NEEDS.iter().all(|f| self.feature_on(f))
    }
}

pub fn register(t: &mut CommandTable, s: &Rc<Stream>) {
    let me = s.clone();
    t.register("streamdoor.firebotSetup", Handler::new(move || me.save_firebot_setup()));
}

/// `audience.walk`: the Go live quest, with the Streaming page open. Said plainly when the tools it walks through are switched off.
pub fn register_walk(t: &mut CommandTable, s: &Rc<Stream>, quests: Rc<RefCell<QState>>) {
    let me = s.clone();
    t.register(
        "audience.walk",
        Handler::new(move || {
            if !me.golive_ready() {
                me.hub.asks.toast("Go live needs the actions door, the overlay and Twitch switched on. Preferences > Streaming brings them back.", ToastOpts::default());
                return;
            }
            me.reset_marks();
            me.hub.asks.request(Request::OpenPrefs("streaming".into()));
            quests.borrow_mut().cmds.push(Cmd::Play("go-live".into()));
        }),
    );
}
