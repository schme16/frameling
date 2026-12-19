//! The windows of sharing: Send with a code, Receive with a code, Join a live review, and the review card
//! (`src/io/ShareDialog.tsx`, `src/livereview/JoinDialog.tsx`, `ReviewCard.tsx`). Words are the same plain ones, said once.

use super::{Cmd, HostStage, Hosting, Sharing, remembered_name};
use crate::app::files::ctl::{Files, HostAction};
use crate::app::files::ui as fui;
use crate::app::prefs::widgets::{Cx, cr};
use crate::app::shell::Shell;
use egui::{Align2, Color32, Context, Id, Key, Modifiers, Rect, Stroke, pos2, vec2};
use fl_share::code::Why;
use fl_share::events::{ReceiveEvent, SendEvent};
use fl_share::job::Job;
use fl_share::net::Network;
use fl_share::review::inbox::InboxEntry;
use fl_share::review::wire::{POINTER_COLOURS, ReviewItem};

const PAD: f32 = 20.0;
const W: f32 = 460.0;

pub fn why_words(w: Why) -> String {
    match w {
        Why::Empty => "Type the four words you were given.".into(),
        Why::Short => "That is not four words yet. A code is four words, like river-lantern-copper-owl.".into(),
        Why::Long => "That is more than four words. A code is just four.".into(),
        Why::Unknown(w) => format!("\"{w}\" is not one of the code words. Check how it was spelled."),
    }
}

#[derive(Clone, Debug)]
pub enum SendStage {
    Packing,
    Starting,
    Ready { code: String, expires_at_ms: u64 },
    Connected,
    Progress(u64, u64),
    Sent,
    Wrong { tries: u32, left: u32 },
    Burned,
    Offline,
    Expired,
    Stopped,
    Failed(String),
}

#[derive(Clone, Debug)]
pub enum RecvStage {
    Typing(Option<String>),
    Starting,
    Looking,
    Checking,
    Progress(u64, u64),
    Wrong { left: u32 },
    Refused,
    NoOne,
    Offline,
    Dropped,
    Got(usize),
}

enum Modal {
    None,
    Send { stage: SendStage, job: Option<Job> },
    Receive { stage: RecvStage, job: Option<Job>, text: String },
    Join { text: String, name: String, error: Option<String>, status: Option<String> },
}

impl Default for Modal {
    fn default() -> Self {
        Modal::None
    }
}

#[derive(Default)]
pub struct Windows {
    modal: Modal,
    serial: u64,
    pub network: Option<Network>,
    pub inbox_card: bool,
    asked_focus: bool,
}

impl Windows {
    pub fn start_send(&mut self, serial: u64, network: Network) {
        self.close();
        self.serial = serial;
        self.network = Some(network);
        self.modal = Modal::Send { stage: SendStage::Packing, job: None };
    }
    pub fn start_receive(&mut self, network: Network) {
        self.close();
        self.network = Some(network);
        self.asked_focus = false;
        self.modal = Modal::Receive { stage: RecvStage::Typing(None), job: None, text: String::new() };
    }
    pub fn start_join(&mut self, network: Network) {
        self.close();
        self.network = Some(network);
        self.asked_focus = false;
        self.modal = Modal::Join { text: String::new(), name: remembered_name(), error: None, status: None };
    }
    pub fn is_gen(&self, g: u64) -> bool {
        self.serial == g && matches!(self.modal, Modal::Send { .. })
    }
    pub fn send_failed(&mut self, why: String) {
        if let Modal::Send { stage, .. } = &mut self.modal {
            *stage = SendStage::Failed(why);
        }
    }
    pub fn sending(&mut self, j: Job) {
        if let Modal::Send { stage, job } = &mut self.modal {
            *stage = SendStage::Starting;
            *job = Some(j);
        }
    }
    pub fn on_send(&mut self, g: u64, e: SendEvent) {
        if g != self.serial {
            return;
        }
        let Modal::Send { stage, .. } = &mut self.modal else { return };
        *stage = match e {
            SendEvent::Starting => SendStage::Starting,
            SendEvent::Ready { code, expires_at_ms } => SendStage::Ready { code, expires_at_ms },
            SendEvent::Offline => SendStage::Offline,
            SendEvent::Connected => SendStage::Connected,
            SendEvent::Progress { done, total } => SendStage::Progress(done, total),
            SendEvent::Sent => SendStage::Sent,
            SendEvent::Wrong { tries, left } => SendStage::Wrong { tries, left },
            SendEvent::Burned => SendStage::Burned,
            SendEvent::Dropped => return,
            SendEvent::Expired => SendStage::Expired,
            SendEvent::Stopped => SendStage::Stopped,
        };
    }
    pub fn receiving(&mut self, serial: u64, j: Job) {
        self.serial = serial;
        if let Modal::Receive { stage, job, .. } = &mut self.modal {
            *stage = RecvStage::Starting;
            *job = Some(j);
        }
    }
    pub fn on_receive(&mut self, g: u64, e: ReceiveEvent) -> Option<Vec<u8>> {
        if g != self.serial {
            return None;
        }
        let Modal::Receive { stage, .. } = &mut self.modal else { return None };
        match e {
            ReceiveEvent::Starting => *stage = RecvStage::Starting,
            ReceiveEvent::Looking => *stage = RecvStage::Looking,
            ReceiveEvent::Checking => *stage = RecvStage::Checking,
            ReceiveEvent::Progress { done, total } => *stage = RecvStage::Progress(done, total),
            ReceiveEvent::Received { bytes } => {
                *stage = RecvStage::Got(bytes.len());
                return Some(bytes);
            }
            ReceiveEvent::Wrong { left, .. } => *stage = RecvStage::Wrong { left },
            ReceiveEvent::Refused => *stage = RecvStage::Refused,
            ReceiveEvent::NoOne => *stage = RecvStage::NoOne,
            ReceiveEvent::Offline => *stage = RecvStage::Offline,
            ReceiveEvent::Dropped => *stage = RecvStage::Dropped,
            ReceiveEvent::Stopped => {}
        }
        None
    }
    pub fn joined(&mut self) {
        if let Modal::Join { status, .. } = &mut self.modal {
            *status = Some("Looking for them...".into());
        }
    }
    pub fn joining(&self) -> bool {
        matches!(&self.modal, Modal::Join { status: Some(_), .. })
    }
    /// The reviewer is in: the window of their own takes over.
    pub fn joined_in(&mut self) {
        if matches!(self.modal, Modal::Join { .. }) {
            self.modal = Modal::None;
        }
    }
    pub fn join_status(&mut self, words: Option<String>) {
        if let Modal::Join { status, error, .. } = &mut self.modal {
            if let Some(w) = words {
                if w.starts_with("!") {
                    *error = Some(w[1..].to_string());
                    *status = None;
                } else {
                    *status = Some(w);
                }
            }
        }
    }
    fn close(&mut self) {
        match std::mem::take(&mut self.modal) {
            Modal::Send { job: Some(j), .. } | Modal::Receive { job: Some(j), .. } => j.cancel(),
            _ => {}
        }
    }
    pub fn open(&self) -> bool {
        !matches!(self.modal, Modal::None)
    }
}

fn text(ui: &mut egui::Ui, cx: &Cx, s: &str, weight: u16, muted: bool, width: f32) {
    let c = if muted { cx.pal.muted } else { cx.pal.text };
    fui::words(ui, s, weight, cx.look.metrics().fs, c, cx.look, width);
}

fn title(ui: &mut egui::Ui, cx: &Cx, s: &str, inner: f32) {
    egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 16, bottom: 4 }).show(ui, |ui| {
        ui.set_width(inner);
        fui::words(ui, s, 800, 18.0, cx.pal.text, cx.look, inner);
    });
}

fn body(ui: &mut egui::Ui, inner: f32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 8, bottom: 8 }).show(ui, |ui| {
        ui.set_width(inner);
        add(ui);
    });
}

/// The row of buttons at the bottom of a window. It sits inside the window's padding with room to spare: the strip is the width of the
/// text above it (the window less its two paddings), the buttons are kept apart so a gold keyboard ring has room, and nothing can reach
/// the window's edge however many buttons there are.
fn foot(ui: &mut egui::Ui, cx: &mut Cx, inner: f32, add: impl FnOnce(&mut egui::Ui, &mut Cx)) {
    fui::line(ui, cx.pal, W);
    egui::Frame::new().inner_margin(egui::Margin { left: PAD as i8, right: PAD as i8, top: 12, bottom: 16 }).show(ui, |ui| {
        ui.set_width(inner);
        ui.spacing_mut().item_spacing.x = BUTTON_GAP;
        // A ring is drawn a few points outside its button: the strip is that much narrower, so the ring stays inside the padding too.
        fui::right_aligned(ui, inner - RING, cx.look.metrics().control_h, |ui| add(ui, cx));
    });
}

/// The room between two buttons in a row, and what a keyboard ring takes outside the button.
const BUTTON_GAP: f32 = 10.0;
const RING: f32 = 6.0;

fn network_line(ui: &mut egui::Ui, cx: &Cx, n: &Network, inner: f32) {
    text(ui, cx, &format!("Going through {}.", n.describe()), 400, true, inner);
}

fn bar(ui: &mut egui::Ui, cx: &Cx, done: u64, total: u64, inner: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(inner, 8.0), egui::Sense::hover());
    ui.painter().rect_filled(r, cr(4.0), cx.pal.panel_2);
    let f = if total == 0 { 0.0 } else { (done as f32 / total as f32).clamp(0.0, 1.0) };
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * f, r.height())), cr(4.0), cx.pal.sunny);
}

fn code_big(ui: &mut egui::Ui, cx: &Cx, code: &str, inner: f32) {
    egui::Frame::new().fill(cx.pal.panel_2).corner_radius(crate::app::shell::theme::card_radius()).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(inner - 28.0);
        // Long words shrink a little so a code always sits on one line.
        let size = ((inner - 28.0) / (code.chars().count().max(1) as f32 * 0.6)).clamp(15.0, 26.0);
        fui::words(ui, code, 800, size, cx.pal.text, cx.look, inner - 28.0);
    });
}

fn minutes_left(expires_at_ms: u64) -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    expires_at_ms.saturating_sub(now).div_ceil(60_000)
}

enum Do {
    None,
    Close,
    Copy(String),
    Go(String),
    Join(String, String),
    Again,
    Open,
    SaveCopy,
}

/// Every window of sharing: the one question that is up (Send, Receive or Join), and the review card.
pub fn show(sh: &mut Sharing, ctx: &Context, shell: &mut Shell, files: &mut Files, acts: &mut Vec<HostAction>) {
    if sh.ui.open() {
        modal(sh, ctx, shell, files, acts);
    }
    if sh.host.is_some() || sh.ui.inbox_card {
        card(sh, ctx, shell);
    }
}

fn modal(sh: &mut Sharing, ctx: &Context, shell: &mut Shell, files: &mut Files, acts: &mut Vec<HostAction>) {
    let (pal, look) = (shell.palette().clone(), shell.look());
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    // The wash and the window share a name, so a window raised over another comes with its wash.
    let mid = match sh.ui.modal {
        Modal::Send { .. } => "share-send",
        Modal::Receive { .. } => "share-receive",
        _ => "share-join",
    };
    fui::raise(ctx, mid);
    let esc = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    let hit = fui::backdrop(ctx, cx.pal, mid);
    let inner = W - 2.0 * PAD;
    let mut act = Do::None;
    let focus_first = !sh.ui.asked_focus;
    let w = &mut sh.ui;
    let net = w.network.clone().unwrap_or_default();
    let mut asked = false;
    match &mut w.modal {
        Modal::None => {}
        Modal::Send { stage, .. } => {
            fui::window(ctx, &mut cx, "share-send", W, false, |ui, cx| {
                title(ui, cx, "Send with a code", inner);
                body(ui, inner, |ui| {
                    match stage {
                        SendStage::Packing | SendStage::Starting => text(ui, cx, "Getting a code ready...", 400, false, inner),
                        SendStage::Ready { code, expires_at_ms } => {
                            text(ui, cx, "Tell them this code. They choose File > Receive with a code and type it in. You both need Frameling open.", 400, false, inner);
                            fui::gap(ui, 10.0);
                            code_big(ui, cx, code, inner);
                            fui::gap(ui, 10.0);
                            let m = minutes_left(*expires_at_ms);
                            text(ui, cx, &format!("It works for about {} more minute{}, and only for one person.", m, if m == 1 { "" } else { "s" }), 400, true, inner);
                        }
                        SendStage::Connected => text(ui, cx, "Somebody with the right code is here. Your drawing is on its way.", 400, false, inner),
                        SendStage::Progress(d, t) => {
                            text(ui, cx, "Sending your drawing...", 400, false, inner);
                            fui::gap(ui, 8.0);
                            bar(ui, cx, *d, *t, inner);
                        }
                        SendStage::Sent => text(ui, cx, "Sent. It has arrived safely, and the code has stopped working.", 400, false, inner),
                        SendStage::Wrong { tries, left } => text(ui, cx, &format!("Somebody tried the wrong code ({tries} so far). {left} more and this code stops working."), 400, false, inner),
                        SendStage::Burned => text(ui, cx, "Too many wrong tries, so this code has stopped working. Nothing was sent. Start again for a new code.", 400, false, inner),
                        SendStage::Offline => text(ui, cx, "Could not reach the network, so there is no code yet. Check your connection and try again, or use Send a copy to save a file you can hand over.", 400, false, inner),
                        SendStage::Expired => text(ui, cx, "Nobody used the code in time, so it has stopped working. Nothing was sent.", 400, false, inner),
                        SendStage::Stopped => text(ui, cx, "Stopped. The code no longer works.", 400, false, inner),
                        SendStage::Failed(why) => text(ui, cx, &format!("The drawing could not be got ready: {why}"), 400, false, inner),
                    }
                    fui::gap(ui, 8.0);
                    network_line(ui, cx, &net, inner);
                });
                let live = matches!(stage, SendStage::Packing | SendStage::Starting | SendStage::Ready { .. } | SendStage::Connected | SendStage::Progress(..) | SendStage::Wrong { .. });
                foot(ui, cx, inner, |ui, cx| {
                    if live {
                        if fui::io_btn(ui, cx, Id::unique("share-send-stop"), "Stop", false, false) {
                            act = Do::Close;
                        }
                        if let SendStage::Ready { code, .. } = stage {
                            if fui::io_btn(ui, cx, Id::unique("share-send-copy"), "Copy the code", true, true) {
                                act = Do::Copy(code.clone());
                            }
                        }
                    } else {
                        if matches!(stage, SendStage::Burned | SendStage::Expired | SendStage::Stopped | SendStage::Offline) && fui::io_btn(ui, cx, Id::unique("share-send-again"), "Try again", false, false) {
                            act = Do::Again;
                        }
                        if fui::io_btn(ui, cx, Id::unique("share-send-done"), "Done", true, true) {
                            act = Do::Close;
                        }
                    }
                });
            });
        }
        Modal::Receive { stage, text: code, .. } => {
            fui::window(ctx, &mut cx, "share-receive", W, false, |ui, cx| {
                title(ui, cx, "Receive with a code", inner);
                body(ui, inner, |ui| match stage {
                    RecvStage::Typing(err) => {
                        text(ui, cx, "Type the four words you were given. A link is fine too.", 400, false, inner);
                        fui::gap(ui, 10.0);
                        let r = fui::input(ui, cx, Id::unique("share-receive-code"), code, inner, "river-lantern-copper-owl");
                        if focus_first {
                            r.request_focus();
                            asked = true;
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !code.trim().is_empty() {
                            act = Do::Go(code.clone());
                        }
                        if let Some(e) = err {
                            fui::gap(ui, 8.0);
                            fui::words(ui, e, 600, cx.look.metrics().fs, cx.pal.danger, cx.look, inner);
                        }
                    }
                    RecvStage::Starting | RecvStage::Looking => text(ui, cx, "Looking for them... They need Frameling open with the code showing.", 400, false, inner),
                    RecvStage::Checking => text(ui, cx, "Found them. Checking the code...", 400, false, inner),
                    RecvStage::Progress(d, t) => {
                        text(ui, cx, "Getting the drawing...", 400, false, inner);
                        fui::gap(ui, 8.0);
                        bar(ui, cx, *d, *t, inner);
                    }
                    RecvStage::Wrong { left } => text(ui, cx, &format!("That code did not match. Trying again ({left} left)..."), 400, false, inner),
                    RecvStage::Refused => text(ui, cx, "That code did not work. Check the words with them, or ask for a new one.", 400, false, inner),
                    RecvStage::NoOne => text(ui, cx, "Nobody answered. Check they still have the code showing, and that you typed it right.", 400, false, inner),
                    RecvStage::Offline => text(ui, cx, "Could not reach the network. Check your connection and try again.", 400, false, inner),
                    RecvStage::Dropped => text(ui, cx, "The connection dropped part-way. Looking again...", 400, false, inner),
                    RecvStage::Got(n) => text(ui, cx, &format!("Got it: {} came across. Open it now, or save it as a file.", size_words(*n)), 400, false, inner),
                });
                foot(ui, cx, inner, |ui, cx| {
                    match stage {
                        RecvStage::Typing(_) => {
                            if fui::io_btn(ui, cx, Id::unique("share-receive-go"), "Receive", true, true) && !code.trim().is_empty() {
                                act = Do::Go(code.clone());
                            }
                            if fui::io_btn(ui, cx, Id::unique("share-receive-cancel"), "Cancel", false, false) {
                                act = Do::Close;
                            }
                        }
                        RecvStage::Got(_) => {
                            if fui::io_btn(ui, cx, Id::unique("share-receive-open"), "Open it", true, true) {
                                act = Do::Open;
                            }
                            if fui::io_btn(ui, cx, Id::unique("share-receive-save"), "Save as a file...", false, false) {
                                act = Do::SaveCopy;
                            }
                        }
                        RecvStage::Refused | RecvStage::NoOne | RecvStage::Offline => {
                            if fui::io_btn(ui, cx, Id::unique("share-receive-again"), "Try again", true, true) {
                                act = Do::Again;
                            }
                            if fui::io_btn(ui, cx, Id::unique("share-receive-close"), "Close", false, false) {
                                act = Do::Close;
                            }
                        }
                        _ => {
                            if fui::io_btn(ui, cx, Id::unique("share-receive-stop"), "Stop", false, false) {
                                act = Do::Close;
                            }
                        }
                    }
                });
                let _ = &net;
            });
        }
        Modal::Join { text: code, name, error, status } => {
            fui::window(ctx, &mut cx, "share-join", W, false, |ui, cx| {
                title(ui, cx, "Join a live review", inner);
                body(ui, inner, |ui| {
                    text(ui, cx, "Type the code you were given, or paste their link. You can look, point and leave notes. You cannot change their drawing.", 400, false, inner);
                    fui::gap(ui, 10.0);
                    text(ui, cx, "Their code", 700, true, inner);
                    let r = fui::input(ui, cx, Id::unique("share-join-code"), code, inner, "river-lantern-copper-owl");
                    if focus_first {
                        r.request_focus();
                        asked = true;
                    }
                    fui::gap(ui, 8.0);
                    text(ui, cx, "Your name, as they will see it", 700, true, inner);
                    let r2 = fui::input(ui, cx, Id::unique("share-join-name"), name, inner, "Reviewer");
                    if (r.lost_focus() || r2.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter)) && status.is_none() && !code.trim().is_empty() {
                        act = Do::Join(code.clone(), name.clone());
                    }
                    if let Some(e) = error {
                        fui::gap(ui, 8.0);
                        fui::words(ui, e, 600, cx.look.metrics().fs, cx.pal.danger, cx.look, inner);
                    }
                    if let Some(s) = status {
                        fui::gap(ui, 8.0);
                        text(ui, cx, s, 600, true, inner);
                    }
                });
                foot(ui, cx, inner, |ui, cx| {
                    if fui::io_btn(ui, cx, Id::unique("share-join-go"), "Join", true, true) && status.is_none() && !code.trim().is_empty() {
                        act = Do::Join(code.clone(), name.clone());
                    }
                    if fui::io_btn(ui, cx, Id::unique("share-join-cancel"), "Cancel", false, false) {
                        act = Do::Close;
                    }
                });
            });
        }
    }
    if asked {
        w.asked_focus = true;
    }
    if (esc || hit) && matches!(act, Do::None) {
        act = Do::Close;
    }
    match act {
        Do::None => {}
        Do::Close => {
            // Closing a join that is knocking leaves the review.
            let was_join = matches!(sh.ui.modal, Modal::Join { .. });
            sh.ui.close();
            if was_join {
                if let Some(r) = sh.reviewer.take() {
                    r.leave();
                }
            }
        }
        Do::Copy(code) => {
            ctx.copy_text(code);
            sh.toasts.push(("Copied the code.".into(), crate::app::ask::Kind::Success));
        }
        Do::Go(text) => {
            if let Err(e) = sh.go_receive(&text) {
                if let Modal::Receive { stage, .. } = &mut sh.ui.modal {
                    *stage = RecvStage::Typing(Some(e));
                }
            }
        }
        Do::Join(text, name) => {
            let name = if name.trim().is_empty() { "Reviewer".to_string() } else { name };
            if let Err(e) = sh.go_join(&text, &name) {
                sh.ui.join_status(Some(format!("!{e}")));
            } else {
                sh.ui.joined();
            }
        }
        Do::Again => {
            let then = if matches!(sh.ui.modal, Modal::Receive { .. }) { super::Then::Receive } else { super::Then::Send };
            sh.ui.close();
            sh.shared.asked.borrow_mut().push((then, String::new()));
        }
        Do::Open => {
            sh.ui.close();
            sh.open_received(files, shell, acts);
        }
        Do::SaveCopy => {
            if let Some(bytes) = sh.received.take() {
                let target = if let Some(dir) = std::env::var_os("FRAMELING_AUTOMATION_DIR") {
                    Some(std::path::PathBuf::from(dir).join("received.frameling"))
                } else {
                    crate::app::files::picker::Picker::new().set_title("Save the drawing you received").set_file_name("received.frameling").add_filter("Frameling drawings", &["frameling"]).save_file()
                };
                if let Some(p) = target {
                    match std::fs::write(&p, bytes) {
                        Ok(()) => {
                            sh.ui.close();
                            sh.toasts.push(("Saved.".into(), crate::app::ask::Kind::Success));
                        }
                        Err(e) => sh.toasts.push((crate::app::files::saver::friendly(&e, "saving the drawing"), crate::app::ask::Kind::Warn)),
                    }
                }
            }
        }
    }
}

fn size_words(n: usize) -> String {
    if n >= 1 << 20 { format!("{:.1} MB", n as f64 / (1 << 20) as f64) } else { format!("{} KB", (n / 1024).max(1)) }
}

// ----------------------------------------------------------------------------------------------------------- the card

fn describe(e: &InboxEntry, name: &str, words: bool) -> String {
    let cut = |s: &str| {
        let s: String = s.chars().take(70).collect();
        s
    };
    match &e.item {
        ReviewItem::Note(n) => {
            let frame = n.frame.map(|f| format!(", frame {}", f + 1)).unwrap_or_default();
            if words { format!("{name}{frame}: {}", cut(&n.text)) } else { format!("{name} left a note{frame}") }
        }
        ReviewItem::Reply(r) => {
            if words { format!("{name} answered: {}", cut(&r.text)) } else { format!("{name} answered a note") }
        }
        ReviewItem::Tick(t) => format!("{name} {} a note", if t.done { "ticked off" } else { "reopened" }),
        ReviewItem::Mark(m) => {
            let kind = m.mark.get("kind").and_then(|k| k.as_str()).unwrap_or("mark");
            let what = match kind {
                "arrow" => "an arrow",
                "circle" => "a circle",
                "scribble" => "a sketch",
                _ => "some words",
            };
            format!("{name} drew {what}")
        }
    }
}

/// Whether an entry carries words somebody typed (what stays covered until it is read).
fn has_words(e: &InboxEntry) -> bool {
    matches!(&e.item, ReviewItem::Note(_) | ReviewItem::Reply(_))
}

/// The review card: the code, who is here, who is knocking, and what has been said. A floating card that stays out of the way.
fn card(sh: &mut Sharing, ctx: &Context, shell: &mut Shell) {
    let (pal, look) = (shell.palette().clone(), shell.look());
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    let live = sh.host.is_some();
    if live && !sh.host.as_ref().is_some_and(|h| h.card) {
        return;
    }
    let inner = 330.0;
    let waiting: Vec<InboxEntry> = sh.inbox.entries().iter().filter(|e| !e.kept).cloned().collect();
    // The last few comments, in or out of the drawing yet, newest last.
    let recent: Vec<InboxEntry> = sh.inbox.entries().iter().rev().take(5).rev().cloned().collect();
    let adds_at_once = sh.shared.chose_all.get();
    let covered = sh.shared.covered.get();
    let revealed: std::collections::HashSet<String> = sh.revealed.keys().cloned().collect();
    let shown_name = |n: &str| if covered { super::cover::COVERED_NAME.to_string() } else { n.to_string() };
    enum Act {
        Reveal(String),
        None,
        Stop,
        Hide,
        CopyCode(String),
        CopyLink(String),
        Admit(u64),
        Refuse(u64),
        Remove(usize),
        Keep,
        Toggle,
    }
    let mut act = Act::None;
    let m = cx.look.metrics();
    let area = egui::Area::new(Id::unique("review-card")).order(egui::Order::Foreground).anchor(Align2::RIGHT_TOP, vec2(-16.0, 56.0));
    area.show(ctx, |ui| {
        egui::Frame::new().fill(pal.panel).stroke(Stroke::new(1.0, pal.line)).corner_radius(cr(m.radius)).shadow(pal.shadow.egui()).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
            ui.set_width(inner);
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            let h: Option<&Hosting> = sh.host.as_ref();
            fui::words(ui, if live { "Live review" } else { "Review comments" }, 800, 16.0, pal.text, look, inner);
            if let Some(h) = h {
                match (&h.stage, &h.code) {
                    (HostStage::Offline, _) => {
                        fui::words(ui, "Could not reach the network, so there is no code. Stop, check your connection, and start again.", 400, m.fs, pal.danger, look, inner);
                    }
                    (_, Some(code)) => {
                        fui::words(ui, "Give this code to up to four people. They cannot change your drawing.", 400, m.fs, pal.muted, look, inner);
                        code_big(ui, &cx, code, inner);
                        ui.horizontal(|ui| {
                            if fui::io_btn(ui, &mut cx, Id::unique("card-copy"), "Copy the code", false, false) {
                                act = Act::CopyCode(code.clone());
                            }
                            if fui::io_btn(ui, &mut cx, Id::unique("card-link"), "Copy the link", false, false) {
                                act = Act::CopyLink(code.clone());
                            }
                        });
                    }
                    _ => {
                        fui::words(ui, "Getting your code ready...", 400, m.fs, pal.muted, look, inner);
                    }
                }
                for (n, (conn, name)) in h.knocks.iter().enumerate() {
                    fui::gap(ui, 4.0);
                    fui::words(ui, &format!("{} would like to look.", shown_name(name)), 700, m.fs, pal.text, look, inner);
                    ui.horizontal(|ui| {
                        let _ = n;
                        if fui::io_btn(ui, &mut cx, Id::unique(("card-admit", conn)), "Let in", true, false) {
                            act = Act::Admit(*conn);
                        }
                        if fui::io_btn(ui, &mut cx, Id::unique(("card-refuse", conn)), "Not now", false, false) {
                            act = Act::Refuse(*conn);
                        }
                    });
                }
                for (i, s) in h.seats.iter().enumerate() {
                    let Some(s) = s else { continue };
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                        let c = parse_hex(POINTER_COLOURS[i]);
                        ui.painter().circle_filled(r.center(), 5.0, if s.present { c } else { pal.faint });
                        fui::words(ui, &format!("{}{}", shown_name(&s.name), if s.present { "" } else { " (away)" }), 600, m.fs, if s.present { pal.text } else { pal.muted }, look, 200.0);
                        if s.present && fui::io_btn(ui, &mut cx, Id::unique(("card-remove", i)), "Send away", false, false) {
                            act = Act::Remove(i);
                        }
                    });
                }
            }
            if !waiting.is_empty() || live {
                fui::gap(ui, 4.0);
                fui::line(ui, &pal, inner);
                let head = if recent.is_empty() {
                    "No comments yet.".to_string()
                } else if covered && !waiting.is_empty() {
                    super::cover::covered_count(waiting.len())
                } else if waiting.is_empty() {
                    "Comments, all in your drawing".to_string()
                } else {
                    format!("{} comment{} waiting for you", waiting.len(), if waiting.len() == 1 { "" } else { "s" })
                };
                fui::words(ui, &head, 700, m.fs, pal.text, look, inner);
                egui::ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
                    for e in &recent {
                        let tag = if e.kept { "" } else { "  (waiting)" };
                        let open = !covered || revealed.contains(&e.key);
                        fui::words(ui, &format!("{}{tag}", describe(e, &shown_name(&e.by), open)), 400, m.fs - 1.0, if e.kept { pal.muted } else { pal.text }, look, inner - 10.0);
                        if !open && has_words(e) && fui::io_btn(ui, &mut cx, Id::unique(("card-read", &e.key)), "Read it", false, false) {
                            act = Act::Reveal(e.key.clone());
                        }
                    }
                });
                if covered {
                    fui::words(ui, super::cover::COVER_NOTE, 400, m.fs - 1.0, pal.muted, look, inner);
                    if adds_at_once && !waiting.is_empty() {
                        fui::words(ui, "They are covered while you stream, and go in when it is safe.", 400, m.fs - 1.0, pal.muted, look, inner);
                    }
                }
                let mut on = adds_at_once;
                if fui::tick(ui, &cx, Id::unique("card-addnow"), &mut on, "Add comments to my drawing as they come", 400, pal.text, m.fs) {
                    act = Act::Toggle;
                }
                if !waiting.is_empty() && fui::io_btn(ui, &mut cx, Id::unique("card-keep"), "Keep all in my drawing", true, false) {
                    act = Act::Keep;
                }
            }
            fui::gap(ui, 4.0);
            ui.horizontal(|ui| {
                if live {
                    if fui::io_btn(ui, &mut cx, Id::unique("card-stop"), "Stop the review", true, false) {
                        act = Act::Stop;
                    }
                }
                if fui::io_btn(ui, &mut cx, Id::unique("card-hide"), if live { "Hide" } else { "Close" }, false, false) {
                    act = Act::Hide;
                }
            });
        });
    });
    match act {
        Act::None => {}
        Act::Stop => sh.stop_review(),
        Act::Hide => {
            if let Some(h) = &mut sh.host {
                h.card = false;
            }
            sh.ui.inbox_card = false;
        }
        Act::CopyCode(c) => {
            ctx.copy_text(c);
            sh.toasts.push(("Copied the code.".into(), crate::app::ask::Kind::Success));
        }
        Act::CopyLink(c) => sh.copy_link(&c),
        Act::Admit(c) => {
            if let Some(h) = &mut sh.host {
                if let Some(host) = &h.host {
                    host.admit(c);
                }
                h.knocks.retain(|(k, _)| *k != c);
            }
        }
        Act::Refuse(c) => {
            if let Some(h) = &mut sh.host {
                if let Some(host) = &h.host {
                    host.refuse(c);
                }
                h.knocks.retain(|(k, _)| *k != c);
            }
        }
        Act::Remove(i) => {
            if let Some(host) = sh.host.as_ref().and_then(|h| h.host.clone()) {
                host.remove(i);
            }
        }
        Act::Reveal(key) => {
            sh.inbox.mark_read(Some(key.as_str()));
            sh.revealed.insert(key, std::time::Instant::now());
            ctx.request_repaint_after(super::cover::REVEAL);
        }
        Act::Keep => sh.shared.cmds.borrow_mut().push(Cmd::Keep),
        Act::Toggle => sh.shared.cmds.borrow_mut().push(Cmd::AddAsTheyCome),
    }
}

pub fn parse_hex(h: &str) -> Color32 {
    let v = u32::from_str_radix(h.trim_start_matches('#'), 16).unwrap_or(0x888888);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Where a pointer at these stage pixels is in the window: the stage as the view shows it, whatever the camera does to the art (the other
/// way of `stage_point`).
pub fn pointer_at(canvas: &crate::app::canvas::CanvasView, stage: (f64, f64), rect: Rect) -> egui::Pos2 {
    canvas.doc_to_window(stage, rect)
}

/// Each reviewer's pointer, as a dot in their colour with their name, over the page.
pub fn paint_pointers(ctx: &Context, h: &Hosting, canvas: &crate::app::canvas::CanvasView, rect: Rect, covered: bool) {
    let any = h.seats.iter().flatten().any(|s| s.present && s.pointer.is_some());
    if !any {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("review pointers"))).with_clip_rect(rect);
    for (i, s) in h.seats.iter().enumerate() {
        let Some(s) = s else { continue };
        let (true, Some((x, y))) = (s.present, s.pointer) else { continue };
        let at = pointer_at(canvas, (x, y), rect);
        let c = parse_hex(POINTER_COLOURS[i]);
        painter.circle_filled(at, 7.0, c);
        painter.circle_stroke(at, 7.0, Stroke::new(2.0, Color32::WHITE));
        // A covered pointer is a dot with no name: the colour alone says which of them it is.
        if covered {
            continue;
        }
        let g = painter.layout_no_wrap(s.name.clone(), egui::FontId::proportional(12.0), Color32::WHITE);
        let tag = Rect::from_min_size(at + vec2(10.0, 6.0), g.size() + vec2(10.0, 4.0));
        painter.rect_filled(tag, cr(4.0), c);
        painter.galley(tag.min + vec2(5.0, 2.0), g, Color32::WHITE);
    }
    let _ = pos2(0.0, 0.0);
}
