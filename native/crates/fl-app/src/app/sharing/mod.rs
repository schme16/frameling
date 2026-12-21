//! Sharing and live review (phase 9; `src/io/share.ts`, `src/io/ShareDialog.tsx`, `src/livereview/`): Send with a code, Receive with a
//! code, a live review with up to four people, the review card, and bringing in review comments. The words, the handshake and the
//! network are `fl-share` (held to today's through the goldens in `native/goldens/share`); this folder is the commands, the windows,
//! and what each one does to the drawing.
//!
//! - `mod.rs`: the commands, the one place events from the network are taken in, and what a live review does with the drawing.
//! - `ui.rs`: the Send, Receive and Join windows and the review card.
//! - `reviewer.rs`: the reviewer's own window.
//!
//! Whose servers carry a code is one choice, asked the first time and remembered (`share.network`): the public relays, this network
//! only, or servers of your own.

mod cover;
mod ink;
mod ink_view;
mod marks;
mod reviewer;
#[cfg(test)]
mod tests;
pub(crate) mod ui;

use crate::app::ask::{Kind as AskKind, ToastOpts};
use crate::app::files::ctl::{After, Files, HostAction};
use crate::app::shell::commands::Handler;
use crate::app::shell::prefs::config_dir;
use crate::app::shell::Shell;
use fl_doc::choices::{AskOpts, ChoiceDef, ChoiceOption, Choices};
use fl_doc::store::{Store, UpdateOpts};
use fl_share::code::{format_code, parse_code};
use fl_share::events::{ReceiveEvent, SendEvent};
use fl_share::job::{Job, ReceiveJobOptions, SendJobOptions, start_guest, start_host, start_receive, start_send};
use fl_share::link::{code_from_paste, text_to_copy};
use fl_share::live::{GuestEvent, HostEvent, LiveHost};
use fl_share::net::{Direct, Network};
use fl_share::review::comments::{read_comments, write_comments};
use fl_share::review::drift::drift_of;
use fl_share::review::for_reviewer::{for_reviewer, reviewer_patches};
use fl_share::review::inbox::{Inbox, keep_into};
use fl_share::review::wire::{MAX_REVIEWERS, ReviewItem};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};

pub use reviewer::Reviewer;

/// The ask-once choice for whose servers carry a code.
pub const NETWORK_CHOICE: &str = "share.network";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Send,
    Receive,
    ReviewToggle,
    ReviewJoin,
    /// Not a command: the question about what your viewers can see was answered, so the review goes on to start.
    ReviewGo,
    CopyLink,
    Card,
    SavePicture,
    BringIn,
    AddAsTheyCome,
    Keep,
}

/// What a command waits for once the network is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    Send,
    Receive,
    Host,
    Join,
}

/// Everything the network and the helper threads tell the window, numbered by the job that told it, so a late one from a job that was
/// replaced is dropped.
pub enum Msg {
    Packed(u64, Result<Vec<u8>, String>),
    Send(u64, SendEvent),
    Receive(u64, ReceiveEvent),
    Host(u64, HostEvent),
    Guest(u64, GuestEvent),
    /// The whole drawing, made ready for a seat (None: everybody).
    HostDoc(u64, Option<usize>, Result<Vec<u8>, String>),
}

pub struct Shared {
    cmds: RefCell<Vec<Cmd>>,
    asked: RefCell<Vec<(Then, String)>>,
    live: Cell<bool>,
    waiting: Cell<usize>,
    can_save_picture: Cell<bool>,
    link_ready: Cell<bool>,
    /// Comments go straight into the drawing right now: it is what was chosen, and nothing is covered.
    adds_at_once: Cell<bool>,
    /// What was chosen about adding comments as they come, whatever is covered.
    chose_all: Cell<bool>,
    /// Reviewers' names and words are covered right now (see `cover.rs`).
    covered: Cell<bool>,
    /// Signs of streaming the streaming side reports (Stream-safe is read from the preferences).
    audience_on: Cell<bool>,
    obs_on_air: Cell<bool>,
    stream_safe: Cell<bool>,
}

/// One of the four people in a live review, as the card shows them.
#[derive(Clone, Debug)]
pub struct Seat {
    pub name: String,
    pub present: bool,
    /// Where their pointer is on the page (stage pixels), and whether it left the picture.
    pub pointer: Option<(f64, f64)>,
}

pub struct Hosting {
    pub serial: u64,
    pub host: Option<LiveHost>,
    pub job: Option<Job>,
    pub code: Option<String>,
    pub stage: HostStage,
    pub knocks: Vec<(u64, String)>,
    pub seats: [Option<Seat>; MAX_REVIEWERS],
    pub card: bool,
    last_version: u64,
    last_doc_id: String,
    need_doc: Option<Option<usize>>,
    packing: bool,
    last_whole: Option<std::time::Instant>,
    pointer_n: u64,
    pointer_sent: Option<(std::time::Instant, bool)>,
    last_frame: f64,
    /// The stroke in progress, said to the reviewers while it is drawn.
    ink: ink::InkOut,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostStage {
    Starting,
    Ready,
    Offline,
}

pub struct Sharing {
    pub(crate) ctx: egui::Context,
    store: Rc<RefCell<Store>>,
    choices: Choices,
    rt: Option<fl_share::Runtime>,
    shared: Rc<Shared>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    direct: Direct,
    serial: u64,
    pub(crate) ui: ui::Windows,
    pub(crate) host: Option<Hosting>,
    pub(crate) reviewer: Option<Reviewer>,
    pub(crate) inbox: Inbox,
    files_brought: usize,
    toasts: Vec<(String, AskKind)>,
    /// A drawing received, waiting for the person to say what to do with it.
    pub(crate) received: Option<Vec<u8>>,
    /// Covered comments the person pressed to read, and when (they are covered again after `cover::REVEAL`).
    pub(crate) revealed: std::collections::HashMap<String, std::time::Instant>,
}

fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

/// The choice about servers, and the one the review card keeps (`review.keep`) are registered by the catalogue; this one is ours.
fn network_choice() -> ChoiceDef {
    let mut c = ChoiceDef::new(
        NETWORK_CHOICE,
        "Whose servers carry a code",
        "Sending with a code needs a go-between to put the two of you in touch. Whose should carry it?",
        vec![
            {
                let mut o = ChoiceOption::new("public", "The public ones");
                o.detail = Some("Free relays and an address book run by the makers of the network library (n0). They see that two computers talked and when, never your drawing, the secret words or a comment. Works between cities, with nothing to set up.".into());
                o.did = Some("Using the public relays.".into());
                o
            },
            {
                let mut o = ChoiceOption::new("local", "This network only");
                o.detail = Some("No servers at all: the two copies find each other on the same wifi or wire. Perfect in a house or a studio, and it will not work between cities.".into());
                o.did = Some("Using this network only.".into());
                o
            },
            {
                let mut o = ChoiceOption::new("own", "My own servers");
                o.detail = Some("A relay and an address service you run yourself, so nothing leaves your servers. Put their two addresses on two lines in share-servers.txt in Frameling's settings folder.".into());
                o.did = Some("Using your own servers.".into());
                o
            },
        ],
        "public",
        "Sharing",
    );
    c.help = Some("share-with-a-code".into());
    c
}

impl Sharing {
    pub fn new(ctx: &egui::Context, store: Rc<RefCell<Store>>, choices: Choices) -> Sharing {
        choices.register_choice(network_choice());
        let (tx, rx) = channel();
        Sharing {
            ctx: ctx.clone(),
            store,
            choices,
            rt: None,
            shared: Rc::new(Shared { cmds: RefCell::new(Vec::new()), asked: RefCell::new(Vec::new()), live: Cell::new(false), waiting: Cell::new(0), can_save_picture: Cell::new(false), link_ready: Cell::new(false), adds_at_once: Cell::new(true), chose_all: Cell::new(true), covered: Cell::new(false), audience_on: Cell::new(false), obs_on_air: Cell::new(false), stream_safe: Cell::new(false) }),
            tx,
            rx,
            direct: Direct::from_env(),
            serial: 0,
            ui: ui::Windows::default(),
            host: None,
            reviewer: None,
            inbox: Inbox::new(),
            files_brought: 0,
            toasts: Vec::new(),
            received: None,
            revealed: Default::default(),
        }
    }

    /// What the streaming side knows: the audience features are on, and OBS is really going out. While either is true (or Stream-safe is
    /// on) a reviewer's name and words stay covered.
    pub fn set_streaming_signals(&self, audience_on: bool, obs_on_air: bool) {
        self.shared.audience_on.set(audience_on);
        self.shared.obs_on_air.set(obs_on_air);
    }

    /// Whether reviewers' names and words are covered right now.
    #[allow(dead_code)]
    pub fn covered(&self) -> bool {
        self.shared.covered.get()
    }

    pub fn register(&self, shell: &mut Shell) {
        let table: [(&str, Cmd); 10] = [
            ("file.shareCode", Cmd::Send),
            ("file.receiveCode", Cmd::Receive),
            ("review.toggle", Cmd::ReviewToggle),
            ("review.join", Cmd::ReviewJoin),
            ("review.copyLink", Cmd::CopyLink),
            ("review.card", Cmd::Card),
            ("review.savePicture", Cmd::SavePicture),
            ("review.bringIn", Cmd::BringIn),
            ("review.addAsTheyCome", Cmd::AddAsTheyCome),
            ("review.keep", Cmd::Keep),
        ];
        for (id, cmd) in table {
            let s = self.shared.clone();
            let mut h = Handler::new({
                let s = s.clone();
                move || s.cmds.borrow_mut().push(cmd)
            });
            match cmd {
                Cmd::ReviewToggle => {
                    let s = s.clone();
                    h = h.checked(move || s.live.get());
                }
                Cmd::CopyLink => {
                    let s2 = s.clone();
                    let s3 = s.clone();
                    h = h.enabled(move || s2.link_ready.get()).reason(move || (!s3.link_ready.get()).then(|| "Start a live review first, then there is a link to copy.".to_string()));
                }
                Cmd::Card => {
                    let (s2, s3) = (s.clone(), s.clone());
                    h = h.enabled(move || s2.live.get() || s2.waiting.get() > 0).reason(move || (!(s3.live.get() || s3.waiting.get() > 0)).then(|| "There is no live review, and no comments are waiting.".to_string()));
                }
                Cmd::SavePicture => {
                    let (s2, s3) = (s.clone(), s.clone());
                    h = h.enabled(move || s2.can_save_picture.get()).reason(move || (!s3.can_save_picture.get()).then(|| "There is no live review window open to save from. Join one first.".to_string()));
                }
                Cmd::AddAsTheyCome => {
                    let s2 = s.clone();
                    h = h.checked(move || s2.chose_all.get());
                }
                Cmd::Keep => {
                    let (s2, s3) = (s.clone(), s.clone());
                    h = h.enabled(move || s2.waiting.get() > 0).reason(move || (s3.waiting.get() == 0).then(|| "No reviewer comments are waiting.".to_string()));
                }
                _ => {}
            }
            shell.commands.register(id, h);
        }
    }

    fn handle(&mut self) -> fl_share::Handle {
        if self.rt.is_none() {
            self.rt = Some(fl_share::new_runtime().expect("the network runtime"));
        }
        self.rt.as_ref().unwrap().handle().clone()
    }

    /// A callback the network calls from its own threads: the event goes in the post and the window is woken.
    fn post<T: Send + 'static>(&self, serial: u64, wrap: fn(u64, T) -> Msg) -> impl Fn(T) + Send + Sync + 'static {
        let (tx, ctx) = (std::sync::Mutex::new(self.tx.clone()), self.ctx.clone());
        move |e| {
            let _ = tx.lock().unwrap().send(wrap(serial, e));
            ctx.request_repaint();
        }
    }

    fn toast(&mut self, msg: &str, kind: AskKind) {
        self.toasts.push((msg.to_string(), kind));
    }

    // ------------------------------------------------------------------------------------------------------------ servers

    /// The servers this copy uses, or why it can't (a sentence for a toast).
    pub fn network(&self) -> Result<Network, String> {
        match self.choices.current_choice(NETWORK_CHOICE).as_deref() {
            Some("local") => Ok(Network::Local),
            Some("own") => {
                let file = config_dir().map(|d| d.join("share-servers.txt"));
                let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
                let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
                let (relay, discovery) = (lines.next().unwrap_or(""), lines.next().unwrap_or(""));
                match Network::from_setting(&format!("own {relay} {discovery}")) {
                    n @ Network::Own { .. } => Ok(n),
                    _ => Err(format!("Put your relay's address on the first line and your address service's on the second, in {}.", file.map(|f| f.display().to_string()).unwrap_or_else(|| "share-servers.txt".into()))),
                }
            }
            _ => Ok(Network::Public),
        }
    }

    /// Asks (once) whose servers to use, then carries on with `then`.
    fn with_network(&mut self, then: Then) {
        let queue = self.shared.clone();
        let ctx = self.ctx.clone();
        let ok = self.choices.with_choice(
            NETWORK_CHOICE,
            move |v| {
                queue.asked.borrow_mut().push((then, v.to_string()));
                ctx.request_repaint();
            },
            &AskOpts::default(),
        );
        if ok.is_err() {
            // Nobody to ask (a test run): the public ones.
            self.shared.asked.borrow_mut().push((then, "public".into()));
        }
    }

    // ------------------------------------------------------------------------------------------------------------ the frame

    /// Everything that happens between frames and while one is drawn. `rect` is where the page is on screen.
    pub fn show(&mut self, ctx: &egui::Context, shell: &mut Shell, files: &mut Files, canvas: &crate::app::canvas::CanvasView, rect: Option<egui::Rect>) -> Vec<HostAction> {
        let mut acts = Vec::new();
        self.shared.stream_safe.set(shell.prefs.stream_safe);
        let cmds: Vec<Cmd> = self.shared.cmds.borrow_mut().drain(..).collect();
        for c in cmds {
            self.run(c, shell, files, &mut acts);
        }
        let asked: Vec<(Then, String)> = self.shared.asked.borrow_mut().drain(..).collect();
        for (then, _) in asked {
            self.begin(then, shell);
        }
        while let Ok(m) = self.rx.try_recv() {
            self.take(m, shell);
        }
        self.mirror(ctx, canvas, rect, shell);
        self.settle_flags();
        ui::show(self, ctx, shell, files, &mut acts);
        reviewer::show(self, ctx, shell);
        if let (Some(h), Some(r)) = (&self.host, rect) {
            ui::paint_pointers(ctx, h, canvas, r, self.shared.covered.get());
        }
        for (msg, kind) in std::mem::take(&mut self.toasts) {
            shell.asks.toast(&msg, ToastOpts { kind: Some(kind), ..Default::default() });
        }
        acts
    }

    fn settle_flags(&mut self) {
        let s = &self.shared;
        s.live.set(self.host.is_some());
        s.waiting.set(self.inbox.waiting());
        s.link_ready.set(self.host.as_ref().is_some_and(|h| h.code.is_some()));
        s.can_save_picture.set(self.reviewer.as_ref().is_some_and(|r| r.has_picture()));
        // Names and words are covered while you stream; comments wait for the cover to lift, and go in by themselves when it does.
        let was = s.covered.get();
        let streaming = cover::StreamingNow { stream_safe: s.stream_safe.get(), audience_on: s.audience_on.get(), obs_on_air: s.obs_on_air.get() };
        let covered = cover::cover_reviewers(streaming, self.choices.current_choice(cover::VIEW_CHOICE).as_deref());
        let chose = self.choices.current_choice("review.keep").as_deref().unwrap_or("all") == "all";
        if covered != was && std::env::var_os("FRAMELING_SHARE_PRINT_CODE").is_some() {
            eprintln!("frameling: reviewers covered {covered}");
        }
        s.covered.set(covered);
        s.chose_all.set(chose);
        s.adds_at_once.set(cover::lands_at_once(chose, covered));
        self.revealed.retain(|_, t| t.elapsed() < cover::REVEAL);
        if !covered {
            self.revealed.clear();
        }
        if was && !covered {
            self.land_waiting();
        }
    }

    fn run(&mut self, c: Cmd, shell: &mut Shell, files: &mut Files, acts: &mut Vec<HostAction>) {
        let _ = (files, acts);
        match c {
            Cmd::Send => self.with_network(Then::Send),
            Cmd::Receive => self.with_network(Then::Receive),
            Cmd::ReviewToggle => {
                if self.host.is_some() {
                    self.stop_review();
                } else if self.shared.covered.get() && self.choices.current_choice(cover::VIEW_CHOICE).is_some() {
                    // A review while you stream puts names and words near your screen: say once what your viewers can see, so the cover is right.
                    let (queue, ctx) = (self.shared.clone(), self.ctx.clone());
                    let asked = self.choices.with_choice(
                        cover::VIEW_CHOICE,
                        move |_| {
                            queue.cmds.borrow_mut().push(Cmd::ReviewGo);
                            ctx.request_repaint();
                        },
                        &AskOpts::default(),
                    );
                    if asked.is_err() {
                        self.with_network(Then::Host);
                    }
                } else {
                    self.with_network(Then::Host);
                }
            }
            Cmd::ReviewGo => self.with_network(Then::Host),
            Cmd::ReviewJoin => self.with_network(Then::Join),
            Cmd::CopyLink => match self.host.as_ref().and_then(|h| h.code.clone()) {
                Some(code) => self.copy_link(&code),
                None => self.toast("Start a live review first, then there is a link to copy.", AskKind::Info),
            },
            Cmd::Card => {
                if let Some(h) = &mut self.host {
                    h.card = !h.card;
                } else if self.inbox.waiting() > 0 {
                    self.ui.inbox_card = !self.ui.inbox_card;
                }
            }
            Cmd::SavePicture => {
                if let Some(r) = &mut self.reviewer {
                    r.save_picture(&mut self.toasts);
                }
            }
            Cmd::BringIn => self.bring_in_file(shell),
            Cmd::AddAsTheyCome => {
                let on = self.shared.chose_all.get();
                self.choices.set_choice("review.keep", Some(if on { "look" } else { "all" }));
                self.settle_flags();
                if !on {
                    self.land_waiting();
                }
                self.toast(if on { "Comments will wait in the card until you keep them." } else { "Comments will go straight into your drawing." }, AskKind::Info);
            }
            Cmd::Keep => self.keep_now(),
        }
    }

    /// The network is chosen: start what was asked for.
    fn begin(&mut self, then: Then, shell: &mut Shell) {
        let network = match self.network() {
            Ok(n) => n,
            Err(why) => {
                self.toast(&why, AskKind::Warn);
                return;
            }
        };
        self.serial += 1;
        let serial = self.serial;
        let _ = shell;
        match then {
            Then::Send => {
                self.ui.start_send(serial, network.clone());
                // The drawing is packed off the window's thread: a big one takes a moment.
                let (doc, blobs) = {
                    let s = self.store.borrow();
                    (s.doc().clone(), s.blobs.clone())
                };
                let post = self.post(serial, Msg::Packed);
                std::thread::spawn(move || post(pack(&doc, &blobs)));
            }
            Then::Receive => self.ui.start_receive(network),
            Then::Join => self.ui.start_join(network),
            Then::Host => self.start_review(network, serial),
        }
    }

    // ------------------------------------------------------------------------------------------------------------ send and receive

    pub(crate) fn go_receive(&mut self, text: &str) -> Result<(), String> {
        let parsed = parse_code(&code_from_paste(text)).map_err(ui::why_words)?;
        let Some(network) = self.ui.network.clone() else { return Err("Choose whose servers to use first.".into()) };
        self.serial += 1;
        let serial = self.serial;
        let h = self.handle();
        let mut o = ReceiveJobOptions::new(network, parsed);
        o.direct = self.direct.clone();
        let job = start_receive(&h, o, self.post(serial, Msg::Receive));
        self.ui.receiving(serial, job);
        Ok(())
    }

    pub(crate) fn go_join(&mut self, text: &str, name: &str) -> Result<(), String> {
        let parsed = parse_code(&code_from_paste(text)).map_err(ui::why_words)?;
        let Some(network) = self.ui.network.clone() else { return Err("Choose whose servers to use first.".into()) };
        if self.host.as_ref().and_then(|h| h.code.as_deref()) == Some(format_code(&parsed).as_str()) {
            return Err("That is the code of your own review. Nobody joins their own review.".into());
        }
        self.serial += 1;
        let serial = self.serial;
        let h = self.handle();
        // A random id for this review, so a dropped link comes back as the same person.
        let gid = fl_share::review::wire::new_item_id("g", now_ms() as u64, rand_u32());
        let guest = start_guest(&h, network, self.direct.clone(), parsed, name, &gid, self.post(serial, Msg::Guest));
        self.reviewer = Some(Reviewer::new(serial, guest, name));
        self.ui.joined();
        remember_name(name);
        Ok(())
    }

    fn take(&mut self, m: Msg, shell: &mut Shell) {
        match m {
            Msg::Packed(g, r) => {
                if !self.ui.is_gen(g) {
                    return;
                }
                match r {
                    Err(why) => self.ui.send_failed(why),
                    Ok(bytes) => {
                        let Some(network) = self.ui.network.clone() else { return };
                        let h = self.handle();
                        let mut o = SendJobOptions::new(network, bytes);
                        o.direct = self.direct.clone();
                        let job = start_send(&h, o, self.post(g, Msg::Send));
                        self.ui.sending(job);
                    }
                }
            }
            Msg::Send(g, e) => {
                if let (SendEvent::Ready { code, .. }, true) = (&e, std::env::var_os("FRAMELING_SHARE_PRINT_CODE").is_some()) {
                    eprintln!("frameling: share code {code}");
                }
                self.ui.on_send(g, e)
            }
            Msg::Receive(g, e) => {
                if let Some(bytes) = self.ui.on_receive(g, e) {
                    self.received = Some(bytes);
                }
            }
            Msg::Host(g, e) => self.on_host(g, e, shell),
            Msg::Guest(g, e) => {
                if let Some(r) = &mut self.reviewer {
                    if r.serial == g {
                        r.on_event(e, &mut self.toasts);
                    }
                }
                if self.ui.joining() && self.reviewer.as_ref().is_some_and(|r| r.is_in()) {
                    self.ui.joined_in();
                }
                if let Some(r) = &self.reviewer {
                    self.ui.join_status(r.status_words());
                }
            }
            Msg::HostDoc(g, seat, r) => {
                let Some(h) = &mut self.host else { return };
                if h.serial != g {
                    return;
                }
                h.packing = false;
                if let (Some(host), Ok(bytes)) = (&h.host, r) {
                    host.send_doc(seat, &bytes);
                    h.last_whole = Some(std::time::Instant::now());
                }
            }
        }
    }

    /// Opens a drawing that came with a code, as a drawing of its own.
    pub(crate) fn open_received(&mut self, files: &mut Files, shell: &mut Shell, acts: &mut Vec<HostAction>) {
        let Some(bytes) = self.received.take() else { return };
        match fl_format::load::load_file(&bytes) {
            Ok(loaded) => files.guard(After::Load { path: None, loaded: Box::new(loaded), dirty: true, recent: false, hint: None }, shell, acts),
            Err(e) => self.toast(&e.message, AskKind::Warn),
        }
    }

    pub(crate) fn copy_link(&mut self, code: &str) {
        let message = self.choices.current_choice("review.linkShape").as_deref().unwrap_or("message") == "message";
        self.ctx.copy_text(text_to_copy(code, message));
        self.toast(if message { "Copied a message with the link and the four words." } else { "Copied the link." }, AskKind::Success);
    }

    // ------------------------------------------------------------------------------------------------------------ a live review

    fn start_review(&mut self, network: Network, serial: u64) {
        let h = self.handle();
        let (host, job) = start_host(&h, network, self.direct.clone(), None, self.post(serial, Msg::Host));
        let (version, id) = {
            let s = self.store.borrow();
            (s.doc_version, doc_id(s.doc()))
        };
        self.host = Some(Hosting {
            serial,
            host: Some(host),
            job: Some(job),
            code: None,
            stage: HostStage::Starting,
            knocks: Vec::new(),
            seats: Default::default(),
            card: true,
            last_version: version,
            last_doc_id: id,
            need_doc: None,
            packing: false,
            last_whole: None,
            pointer_n: 0,
            pointer_sent: None,
            last_frame: -1.0,
            ink: ink::InkOut::default(),
        });
    }

    pub(crate) fn stop_review(&mut self) {
        if let Some(h) = self.host.take() {
            if let Some(host) = &h.host {
                host.stop();
            }
            if let Some(j) = &h.job {
                j.cancel();
            }
        }
        // Whatever is still waiting is dealt with by the person's choice about comments.
        if self.inbox.waiting() > 0 {
            if self.shared.adds_at_once.get() {
                self.land_waiting();
            } else {
                self.ui.inbox_card = true;
            }
        }
    }

    fn on_host(&mut self, g: u64, e: HostEvent, shell: &mut Shell) {
        let _ = shell;
        let Some(h) = &mut self.host else { return };
        if h.serial != g {
            return;
        }
        match e {
            HostEvent::Starting => {}
            HostEvent::Ready { code } => {
                // For the scripts that drive two copies on one machine.
                if std::env::var_os("FRAMELING_SHARE_PRINT_CODE").is_some() {
                    eprintln!("frameling: share code {code}");
                }
                h.code = Some(code);
                h.stage = HostStage::Ready;
            }
            HostEvent::Offline => {
                h.stage = HostStage::Offline;
                self.toasts.push(("Could not reach the network, so there is no code to give out. Check your connection, or choose another way to share.".into(), AskKind::Warn));
            }
            HostEvent::Stopped => {}
            HostEvent::Wrong { tries, left } => self.toasts.push((format!("Somebody tried the wrong code ({tries} so far). {left} more and the code stops letting new people in."), AskKind::Warn)),
            HostEvent::Burned => self.toasts.push(("Too many wrong tries: the code no longer lets new people in. Stop the review and start another for a new code.".into(), AskKind::Warn)),
            HostEvent::Knock { conn, name } => {
                if std::env::var_os("FRAMELING_SHARE_PRINT_CODE").is_some() {
                    eprintln!("frameling: share knock");
                }
                h.knocks.push((conn, name.clone()));
                h.card = true;
            }
            HostEvent::Seated { seat, name, returning } => {
                h.knocks.retain(|(_, n)| *n != name);
                if seat < MAX_REVIEWERS {
                    h.seats[seat] = Some(Seat { name: name.clone(), present: true, pointer: None });
                }
                let who = if self.shared.covered.get() { cover::COVERED_NAME.to_string() } else { name.clone() };
                self.toasts.push((if returning { format!("{who} is back.") } else { format!("{who} joined the review.") }, AskKind::Info));
            }
            HostEvent::Left { seat, name } => {
                if let Some(Some(s)) = h.seats.get_mut(seat) {
                    s.present = false;
                    s.pointer = None;
                }
                let who = if self.shared.covered.get() { cover::COVERED_NAME.to_string() } else { name };
                self.toasts.push((format!("{who} left the review."), AskKind::Info));
            }
            HostEvent::TurnedAway { name, why } => {
                h.knocks.retain(|(_, n)| *n != name);
                if why == "full" {
                    let who = if self.shared.covered.get() { cover::COVERED_NAME.to_string() } else { name };
                    self.toasts.push((format!("{who} tried to join, but all four places are taken."), AskKind::Info));
                }
            }
            HostEvent::Item { seat, name, item } => {
                let drift = match &item {
                    ReviewItem::Note(n) => drift_of(n.sig.as_deref(), self.store.borrow().doc()),
                    ReviewItem::Mark(m) => drift_of(m.sig.as_deref(), self.store.borrow().doc()),
                    _ => false,
                };
                let added = self.inbox.add(seat, &name, item, now_ms(), drift);
                if let (Some(id), Some(host)) = (added, &h.host) {
                    host.ack(seat, &[id]);
                }
                if self.shared.adds_at_once.get() {
                    self.land_waiting();
                } else if let Some(h) = &mut self.host {
                    h.card = true;
                }
            }
            HostEvent::Pointer { seat, x, y, off, .. } => {
                if let Some(Some(s)) = h.seats.get_mut(seat) {
                    s.pointer = (!off).then_some((x, y));
                }
            }
            HostEvent::Done { name, .. } => {
                let who = if self.shared.covered.get() { cover::COVERED_NAME.to_string() } else { name };
                self.toasts.push((format!("{who} has finished looking."), AskKind::Info));
            }
            HostEvent::NeedDoc { seat } => h.need_doc = Some(match h.need_doc {
                Some(None) => None,
                Some(Some(a)) if Some(a) != seat => None,
                _ => seat,
            }),
        }
    }

    /// Keeps the reviewers' picture up to date: the whole drawing when asked, patches as it changes, the pointer, and which frame.
    fn mirror(&mut self, ctx: &egui::Context, canvas: &crate::app::canvas::CanvasView, rect: Option<egui::Rect>, shell: &mut Shell) {
        let _ = shell;
        let Some(h) = &mut self.host else { return };
        let Some(host) = h.host.clone() else { return };
        if h.stage != HostStage::Ready || host.present().is_empty() {
            return;
        }
        let s = self.store.borrow();
        // The stroke in progress goes first: its end must be ahead of the patch that lands it.
        let (live, live_ver) = canvas.live_ink();
        if let Some(wait) = h.ink.tick(live, live_ver, s.ui().frame, &host) {
            ctx.request_repaint_after(wait);
        }
        let id = doc_id(s.doc());
        let mut whole = h.need_doc.take();
        if id != h.last_doc_id {
            h.last_doc_id = id;
            whole = Some(None);
        }
        if s.doc_version != h.last_version {
            let one_step = s.doc_version == h.last_version + 1;
            h.last_version = s.doc_version;
            if whole.is_none() {
                match reviewer_patches(s.last_patches()) {
                    Some(p) if one_step && !p.is_empty() && !has_blobs(&p) => host.send_patches(Value::Array(p.iter().map(fl_format::patch::Patch::to_value).collect())),
                    Some(p) if one_step && p.is_empty() => {}
                    _ => whole = Some(None),
                }
            }
        }
        if s.ui().frame != h.last_frame {
            h.last_frame = s.ui().frame;
            host.look(&json!({"frame": s.ui().frame}));
        }
        if whole.is_some() {
            // Somebody is being given the whole drawing: they are told the stroke in progress again from its start.
            h.ink.restart();
        }
        if let Some(seat) = whole {
            // At most a few a second, and one at a time: a drawing is packed off the window's thread.
            if h.packing || h.last_whole.is_some_and(|t| t.elapsed().as_millis() < 400) {
                h.need_doc = Some(seat);
            } else {
                h.packing = true;
                let (doc, blobs) = (for_reviewer(s.doc()), s.blobs.clone());
                let post = {
                    let (tx, c) = (std::sync::Mutex::new(self.tx.clone()), self.ctx.clone());
                    let serial = h.serial;
                    move |r| {
                        let _ = tx.lock().unwrap().send(Msg::HostDoc(serial, seat, r));
                        c.request_repaint();
                    }
                };
                std::thread::spawn(move || post(pack(&doc, &blobs)));
            }
        }
        drop(s);
        // The sharer's own pointer, in stage pixels.
        if let Some(r) = rect {
            let pos = ctx.pointer_latest_pos().filter(|p| r.contains(*p));
            let moved = pos.map(|p| stage_point(canvas, p, r));
            let recent = h.pointer_sent.is_some_and(|(t, _)| t.elapsed().as_millis() < 40);
            match (moved, h.pointer_sent) {
                (Some((x, y)), _) if !recent => {
                    h.pointer_n += 1;
                    host.pointer(h.pointer_n, x, y, false);
                    h.pointer_sent = Some((std::time::Instant::now(), true));
                }
                (None, Some((_, true))) => {
                    h.pointer_n += 1;
                    host.pointer(h.pointer_n, 0.0, 0.0, true);
                    h.pointer_sent = Some((std::time::Instant::now(), false));
                }
                _ => {}
            }
        }
    }

    // ------------------------------------------------------------------------------------------------------------ comments

    /// Writes what is waiting in the inbox into the drawing with no step in Undo (a reviewer's note must never become the sharer's last action).
    fn land_waiting(&mut self) -> usize {
        if !self.shared.adds_at_once.get() || self.inbox.waiting() == 0 {
            return 0;
        }
        let entries: Vec<_> = self.inbox.entries().iter().filter(|e| !e.kept).cloned().collect();
        let mut wrote = 0;
        let went = self.store.borrow_mut().update_quiet(|d| wrote = write_into(d, &entries, true));
        if !went && self.store.borrow().nested_tag().is_some() {
            // A tile or symbol is open: try again when it is closed.
            return 0;
        }
        self.inbox.mark_kept(Some(&entries.iter().map(|e| e.key.clone()).collect::<Vec<_>>()));
        if wrote > 0 {
            self.toasts.push((if wrote == 1 { "A reviewer's comment is in your drawing.".into() } else { format!("{wrote} reviewer comments are in your drawing.") }, AskKind::Info));
        }
        wrote
    }

    /// Keep: everything waiting, as one step that Undo takes back.
    fn keep_now(&mut self) {
        let entries: Vec<_> = self.inbox.entries().iter().filter(|e| !e.kept).cloned().collect();
        if entries.is_empty() {
            return;
        }
        let mut wrote = 0;
        self.store.borrow_mut().update("Keep reviewers' comments", |d| wrote = write_into(d, &entries, false), UpdateOpts::default());
        self.inbox.mark_kept(None);
        self.inbox.mark_read(None);
        self.toast(&if wrote == 1 { "1 comment is in your drawing. Undo takes it back.".to_string() } else { format!("{wrote} comments are in your drawing. Undo takes them back.") }, AskKind::Success);
    }

    fn bring_in_file(&mut self, shell: &mut Shell) {
        let _ = shell;
        let picked = if let Some(dir) = std::env::var_os("FRAMELING_AUTOMATION_DIR") {
            let p = std::path::PathBuf::from(dir).join("review-comments.json");
            p.exists().then_some(p)
        } else {
            crate::app::files::picker::Picker::new().set_title("Bring in review comments").add_filter("Review comments", &["json"]).pick_file()
        };
        let Some(path) = picked else { return };
        let Ok(text) = std::fs::read_to_string(&path) else {
            self.toast("That file could not be read.", AskKind::Warn);
            return;
        };
        let n = self.bring_in(&text);
        self.toast(
            &match n {
                None => "That is not a review comments file.".to_string(),
                Some(0) => "There was nothing new in that file.".to_string(),
                Some(1) => "1 comment is in your inbox.".to_string(),
                Some(n) => format!("{n} comments are in your inbox."),
            },
            if n.unwrap_or(0) > 0 { AskKind::Success } else { AskKind::Warn },
        );
    }

    /// Takes a comments file into the inbox. None when it is not one; otherwise how many were new.
    pub fn bring_in(&mut self, text: &str) -> Option<usize> {
        let f = read_comments(text, now_ms())?;
        // A file is a reviewer who is not here: a seat past the four, so it can never meet a live one's ids.
        let seat = 10 + self.files_brought;
        self.files_brought += 1;
        let doc = self.store.borrow().doc().clone();
        let mut n = 0;
        for item in f.items {
            let drift = match &item {
                ReviewItem::Note(x) => drift_of(x.sig.as_deref(), &doc),
                ReviewItem::Mark(x) => drift_of(x.sig.as_deref(), &doc),
                _ => false,
            };
            if self.inbox.add(seat, &f.from, item, now_ms(), drift).is_some() {
                n += 1;
            }
        }
        self.land_waiting();
        if n > 0 && self.inbox.waiting() > 0 {
            self.ui.inbox_card = true;
        }
        Some(n)
    }

    pub(crate) fn write_comments_file(&mut self, from: &str, items: &[ReviewItem]) {
        let text = write_comments(from, items, now_ms());
        let target = if let Some(dir) = std::env::var_os("FRAMELING_AUTOMATION_DIR") {
            Some(std::path::PathBuf::from(dir).join("my-review-comments.json"))
        } else {
            crate::app::files::picker::Picker::new().set_title("Save my comments").set_file_name("my-review-comments.json").add_filter("Review comments", &["json"]).save_file()
        };
        let Some(p) = target else { return };
        match std::fs::write(&p, text) {
            Ok(()) => self.toast("Saved. Send that file back and they can bring it in with File > Bring in review comments.", AskKind::Success),
            Err(e) => self.toast(&crate::app::files::saver::friendly(&e, "saving your comments"), AskKind::Warn),
        }
    }
}

/// The drawing as `.frameling` bytes, with no history: what Send a copy would save, for the other end to open.
pub fn pack(doc: &Value, blobs: &fl_format::blobs::Blobs) -> Result<Vec<u8>, String> {
    let opts = fl_format::save::SaveOptions { preview: None, history: None };
    fl_format::save::save_file(doc, blobs, "Frameling native", &crate::app::files::saver::iso_now(), &opts).map_err(|e| e.message)
}

fn doc_id(doc: &Value) -> String {
    doc.get("id").and_then(Value::as_str).unwrap_or("").to_string()
}

/// Whether a change carries pixels that live outside the document (a patch that names a blob, as a pixel stroke's does by its path, or
/// holds one in its value): those cannot go as a patch, the reviewer is sent the whole drawing, which has them.
fn has_blobs(patches: &[fl_format::patch::Patch]) -> bool {
    patches.iter().any(|p| p.path.iter().any(|seg| seg.as_key() == "$blob") || p.value.as_ref().is_some_and(|v| v.to_string().contains("$blob")))
}

/// Where the sharer's pointer is on the drawing, in stage pixels, which is what travels so a pointer lands on the same spot at any zoom or
/// window size. It is the stage as the window shows it, not the picked layer's art: looking through the camera does not move it (as today's
/// `ReviewPointers` reads it from the view's pan and zoom alone), so a reviewer sees the sharer pointing at the spot on the page.
pub fn stage_point(canvas: &crate::app::canvas::CanvasView, pos: egui::Pos2, rect: egui::Rect) -> (f64, f64) {
    canvas.window_to_doc(pos, rect)
}

/// `keep_into` on a draft: only the notes and marks are put aside and compared, never the whole drawing.
fn write_into(d: &mut fl_doc::draft::Draft, entries: &[fl_share::review::inbox::InboxEntry], quiet: bool) -> usize {
    let doc = d.doc();
    let mut scratch = serde_json::Map::new();
    for k in ["length", "artboards", "activeArtboard", "notes", "marks"] {
        if let Some(v) = doc.get(k) {
            scratch.insert(k.into(), v.clone());
        }
    }
    let mut scratch = Value::Object(scratch);
    let wrote = keep_into(&mut scratch, entries, quiet);
    if wrote > 0 {
        for k in ["notes", "marks"] {
            if let Some(v) = scratch.get(k) {
                if d.doc().get(k) != Some(v) {
                    d.put_key(&[], k, Some(v.clone()));
                }
            }
        }
    }
    wrote
}

fn rand_u32() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new().build_hasher().finish() as u32
}

/// The name last used to join a review, so it is there next time.
pub fn remembered_name() -> String {
    config_dir().and_then(|d| std::fs::read_to_string(d.join("review-name.txt")).ok()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "Reviewer".into())
}

fn remember_name(name: &str) {
    if let Some(d) = config_dir() {
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(d.join("review-name.txt"), name);
    }
}
