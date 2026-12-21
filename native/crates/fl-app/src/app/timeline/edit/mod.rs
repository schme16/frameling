//! Editing in the timeline (phase 5): the part between the pure ops in `fl_doc::tl` and the panel's drawing. A [`Hub`] holds what
//! every edit needs that is not the document: the remembered answers (`Choices`), the toasts, what was copied, the things a
//! question leaves to do once it is answered, and the words for why an edit did nothing.
//!
//! Edits go through `Hub::ops(store)`, which is `fl_doc::tl::ops::Ops` with the behaviours read from the choices. After one, hand its
//! follow-ups to `Hub::finish` (it asks, or says, whatever the edit left for a person to settle).
//!
//! A question may be answered at once (it is remembered) or later (a sheet), and the answer may land while the store is busy being
//! drawn from. So an answer never edits the store itself: it leaves a [`Job`], and `Hub::run_pending` does them at a safe moment
//! (the host calls it every frame, and a command calls it as soon as it has run).

pub mod anywhere;
pub mod commands;
pub mod convert;
pub mod menu;
pub mod motions;
pub mod symbols;
pub mod to_board;

use super::state::Editing;

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::choices::{AskOpts, Choices, Gently};
use fl_doc::store::Store;
use fl_doc::tl::frame_clip::FrameClip;
use fl_doc::tl::ops::{Behave, Follow, Ops, Outcome, SoloMemory};

use crate::app::ask::{Kind, Queue, ToastOpts};

/// Something to do to the store once an answer is in.
pub type Job = Box<dyn FnOnce(&mut Store, &Rc<Hub>)>;

/// What an edit wants the timeline panel to do with its own state (the keys picked, the name box), left here because the panel
/// may be busy drawing when the edit finishes. The panel does it on its next turn (`TimelinePanel::apply_wants`).
#[derive(Default, Debug)]
pub struct Wants {
    /// Pick these keys (add to the ones picked when the flag is set).
    pub pick: Option<(Vec<String>, bool)>,
    pub clear_keys: bool,
    /// Open a name box.
    pub edit: Option<Editing>,
    /// Pick a clip (or let go of it).
    pub clip: Option<Option<String>>,
}

pub struct Hub {
    pub choices: Choices,
    pub asks: Queue,
    pending: RefCell<Vec<Job>>,
    /// The keys last copied (what a paste puts down).
    pub clip: RefCell<Option<FrameClip>>,
    /// What was showing before a solo.
    pub solo: RefCell<SoloMemory>,
    /// What the panel is asked to do with its own state.
    pub wants: RefCell<Wants>,
    /// Commands a menu item asked for.
    commands: RefCell<Vec<String>>,
    /// Panels a menu item wants brought forward.
    shows: RefCell<Vec<String>>,
    /// Layers whose settings window was asked for (the host opens it between frames).
    layer_windows: RefCell<Vec<String>>,
}

impl Hub {
    pub fn new(choices: Choices, asks: Queue) -> Rc<Hub> {
        Rc::new(Hub { choices, asks, pending: RefCell::new(Vec::new()), clip: RefCell::new(None), solo: RefCell::new(SoloMemory::default()), wants: RefCell::new(Wants::default()), commands: RefCell::new(Vec::new()), shows: RefCell::new(Vec::new()), layer_windows: RefCell::new(Vec::new()) })
    }

    /// The behaviours the edit code reads, from the remembered answers as they are now.
    pub fn behave(&self) -> Behave {
        Behave::from_choices(&self.choices)
    }

    /// The edits, on `store`.
    pub fn ops<'a>(&self, store: &'a mut Store) -> Ops<'a> {
        Ops::new(store, self.behave())
    }

    // ------------------------------------------------------------ saying

    /// A plain toast.
    pub fn say(&self, msg: &str) {
        self.asks.toast(msg, ToastOpts { duration_ms: Some(8000), ..Default::default() });
    }

    /// A toast for something that could not be done.
    pub fn warn(&self, msg: &str) {
        self.asks.toast(msg, ToastOpts { kind: Some(Kind::Warn), duration_ms: Some(8000), ..Default::default() });
    }

    /// `say(outcome)`: a refusal worth knowing about is said gently ("Nothing to change" is not).
    pub fn say_outcome(&self, o: &Outcome) -> bool {
        if !o.ok {
            if let Some(r) = o.reason {
                if r != fl_doc::tl::ops::Reason::NoChange {
                    self.asks.toast(r.why(), ToastOpts::default());
                }
            }
        }
        o.ok
    }

    /// Runs a command by its id, the way a key or the palette would (it runs between frames).
    pub fn run_command(&self, id: &str) {
        self.commands.borrow_mut().push(id.to_string());
    }

    /// Asks for a panel to be brought forward (the host does it between frames).
    pub fn show_panel(&self, id: &str) {
        self.shows.borrow_mut().push(id.to_string());
    }

    /// Asks for the Layer window (name, see-through, blend and effects) of a layer; the host opens it between frames.
    pub fn open_layer_window(&self, id: &str) {
        self.layer_windows.borrow_mut().push(id.to_string());
    }

    /// The layers whose window was asked for since last time.
    pub fn take_layer_windows(&self) -> Vec<String> {
        std::mem::take(&mut *self.layer_windows.borrow_mut())
    }

    /// The panels asked for since last time.
    pub fn take_shows(&self) -> Vec<String> {
        std::mem::take(&mut *self.shows.borrow_mut())
    }

    /// The command ids asked for since last time (the host hands them to the shell).
    pub fn take_commands(&self) -> Vec<String> {
        std::mem::take(&mut *self.commands.borrow_mut())
    }

    // ------------------------------------------------------------ asking the panel

    pub fn pick_keys(&self, refs: Vec<String>, add: bool) {
        let mut w = self.wants.borrow_mut();
        w.clear_keys = false;
        w.pick = Some((refs, add));
    }

    pub fn clear_picked_keys(&self) {
        let mut w = self.wants.borrow_mut();
        w.pick = None;
        w.clear_keys = true;
    }

    pub fn open_name_box(&self, e: Editing) {
        self.wants.borrow_mut().edit = Some(e);
    }

    pub fn pick_clip(&self, id: Option<String>) {
        self.wants.borrow_mut().clip = Some(id);
    }

    // ------------------------------------------------------------ jobs

    /// Leaves something to do to the store at the next safe moment.
    pub fn defer(&self, job: Job) {
        self.pending.borrow_mut().push(job);
    }

    /// Does what answers left to do. Call it with the store free (between frames, or right after running a command).
    pub fn run_pending(self: &Rc<Self>, store: &mut Store) {
        loop {
            let jobs: Vec<Job> = std::mem::take(&mut *self.pending.borrow_mut());
            if jobs.is_empty() {
                break;
            }
            for j in jobs {
                j(store, self);
            }
        }
    }

    /// Asks a remembered-choice question (or doesn't, when `matters` says every answer does the same), and leaves `job` to do
    /// with the answer. `gently`: do the usual thing and say so, with a Change button, instead of stopping the hand.
    pub fn ask(self: &Rc<Self>, id: &str, matters: Option<bool>, gently: bool, job: impl Fn(&mut Store, &Rc<Hub>, &str) + 'static) {
        let hub = self.clone();
        let job = Rc::new(job);
        let opts = AskOpts { matters, gently: gently.then_some(Gently::Yes) };
        let _ = self.choices.with_choice(
            id,
            move |answer| {
                let (job, answer) = (job.clone(), answer.to_string());
                hub.defer(Box::new(move |store, hub| job(store, hub, &answer)));
            },
            &opts,
        );
    }

    /// What an edit left for a person to settle: the empty frames on the end, a mask that left its folder.
    pub fn finish(self: &Rc<Self>, follow: Follow) {
        if follow.tidy_offer.is_some() {
            // Only empty frames go, and Undo brings them back, so it just happens and a toast says so (with a Change button).
            self.ask("timeline.tidyEnd", None, true, |store, hub, v| {
                if v == "tidy" {
                    let mut ops = hub.ops(store);
                    ops.tidy_end();
                    let f = ops.take_follow();
                    hub.finish(f);
                }
            });
        }
        if !follow.masks_left.is_empty() {
            let ids = follow.masks_left;
            self.ask("effects.maskLeavesFolder", None, false, move |store, hub, v| {
                if v == "plain" {
                    hub.ops(store).make_plain(&ids);
                }
            });
        }
    }

    /// Runs an edit on the store and settles what it left behind. The usual way to run one.
    pub fn run<R>(self: &Rc<Self>, store: &mut Store, f: impl FnOnce(&mut Ops) -> R) -> R {
        let (out, follow) = {
            let mut ops = self.ops(store);
            let out = f(&mut ops);
            (out, ops.take_follow())
        };
        self.finish(follow);
        self.run_pending(store);
        out
    }

    /// `say(ops.x())`: runs an edit and tells why it did nothing, when that is worth knowing.
    pub fn run_say(self: &Rc<Self>, store: &mut Store, f: impl FnOnce(&mut Ops) -> Outcome) -> Outcome {
        let o = self.run(store, f);
        self.say_outcome(&o);
        o
    }
}
