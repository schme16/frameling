//! The clip flow in the native app (`src/flow/`): the Clip flow panel (a box for every clip, arrows for what follows what), the
//! `flow.*` commands, and "Try it", which plays the flow on the canvas. What each action does to the document, with today's undo
//! steps, is `fl_doc::flow` and `fl_doc::flow_ops`, held to today's through the real store (`native/goldens/artboards`).

pub mod commands;
pub mod panel;

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::flow::{input_defaults, pick_transition, start_clip, FlowEvent, FlowValue, FlowValues};
use fl_doc::flow_ops::FlowOps;
use fl_doc::jv::{f, s_or_empty};
use fl_doc::store::UiPatch;
use serde_json::Value;

use crate::app::canvas::playback::{entry_position, hold_position};
use crate::app::timeline::TimelinePanel;

/// A flow being tried: the clip playing now, and what the inputs are.
#[derive(Default)]
pub struct Try {
    pub clip: Option<String>,
    pub values: FlowValues,
    /// Said by the panel or the command, for the toast.
    pub says: Vec<String>,
}

/// What the panel, the commands and the host share.
pub struct Flow {
    pub ops: FlowOps,
    pub tl: Rc<RefCell<TimelinePanel>>,
    pub tried: RefCell<Try>,
    /// How many documents had been put in when it last looked: a new one ends a flow being tried.
    loads: std::cell::Cell<u64>,
}

/// The frame a finished clip holds, in the document's frame numbers (`holdFrame`).
pub fn hold_frame(c: &Value) -> f64 {
    let (a, b) = (f(c, "start"), f(c, "end"));
    let len = (b - a).abs() + 1.0;
    a.min(b) + hold_position(len, crate::app::canvas::playback::clip_direction(c), crate::app::canvas::playback::clip_plays(c))
}

/// The frame a clip starts on (`entryFrame`).
pub fn entry_frame(c: &Value) -> f64 {
    let (a, b) = (f(c, "start"), f(c, "end"));
    a.min(b) + entry_position((b - a).abs() + 1.0, crate::app::canvas::playback::clip_direction(c))
}

impl Flow {
    pub fn new(ops: FlowOps, tl: Rc<RefCell<TimelinePanel>>) -> Rc<Flow> {
        Rc::new(Flow { ops, tl, tried: RefCell::new(Try::default()), loads: std::cell::Cell::new(0) })
    }

    pub fn trying(&self) -> Option<String> {
        self.tried.borrow().clip.clone()
    }

    /// Switches to a clip and plays it from its first frame.
    fn enter(&self, id: &str) {
        let c = fl_doc::jv::list(self.ops.store.borrow().doc(), "clips").iter().find(|c| s_or_empty(c, "id") == id).cloned();
        let Some(c) = c else { return self.stop() };
        self.tried.borrow_mut().clip = Some(id.to_string());
        self.tl.borrow_mut().tl.clip_id = Some(id.to_string());
        self.ops.store.borrow_mut().set_ui(UiPatch { frame: Some(entry_frame(&c)), playing: Some(true), ..Default::default() });
    }

    /// Takes "as soon as" arrows that are ready, one after another (a few at most, so two pointing at each other can't spin).
    fn settle(&self) {
        for _ in 0..8 {
            let Some(cur) = self.trying() else { return };
            let values = self.tried.borrow().values.clone();
            let t = pick_transition(self.ops.store.borrow().doc(), &cur, &FlowEvent::Check, &values);
            let Some(t) = t else { return };
            self.enter(s_or_empty(&t, "to"));
        }
    }

    fn play(&self, id: &str) {
        self.enter(id);
        self.settle();
    }

    /// Plays the flow from its first clip, following it as clips end.
    pub fn start(&self) -> Result<(), String> {
        let (first, values) = {
            let st = self.ops.store.borrow();
            (start_clip(st.doc()).map(|c| s_or_empty(c, "id").to_string()), input_defaults(st.doc()))
        };
        let Some(first) = first else { return Err("Make some clips first: drag across the clip row at the top of the timeline.".into()) };
        self.tried.borrow_mut().values = values;
        self.play(&first);
        Ok(())
    }

    /// Follows a trigger from the clip playing now.
    pub fn fire(&self, name: &str) {
        let Some(cur) = self.trying() else { return };
        let values = self.tried.borrow().values.clone();
        let next = pick_transition(self.ops.store.borrow().doc(), &cur, &FlowEvent::Trigger(name.to_string()), &values);
        if let Some(n) = next {
            self.play(s_or_empty(&n, "to"));
        }
    }

    /// Sets an input while trying, and takes any "as soon as" arrow that is now ready.
    pub fn set_input(&self, name: &str, v: FlowValue) {
        if self.trying().is_none() {
            return;
        }
        self.tried.borrow_mut().values.insert(name.to_string(), v);
        self.settle();
    }

    pub fn stop(&self) {
        if self.tried.borrow_mut().clip.take().is_some() {
            self.ops.store.borrow_mut().set_ui(UiPatch { playing: Some(false), ..Default::default() });
        }
    }

    /// Once a frame: a clip that ended goes where its arrow says. `came_round` is a looping clip meeting its start again.
    pub fn tick(&self, came_round: bool) {
        let loads = self.ops.store.try_borrow().map(|s| s.loads).unwrap_or(self.loads.get());
        if loads != self.loads.get() {
            self.loads.set(loads);
            return self.stop();
        }
        let Some(cur) = self.trying() else { return };
        let (c, playing, frame, doc_id) = {
            let st = self.ops.store.borrow();
            (fl_doc::jv::list(st.doc(), "clips").iter().find(|c| s_or_empty(c, "id") == cur).cloned(), st.ui().playing, st.ui().frame, st.doc().clone())
        };
        let Some(c) = c else { return self.stop() };
        // The clip ended: it stopped on the frame it holds (a looping one is caught by `came_round`).
        let ended = frame == hold_frame(&c) && !playing || came_round;
        if !ended {
            return;
        }
        let values = self.tried.borrow().values.clone();
        if let Some(n) = pick_transition(&doc_id, &cur, &FlowEvent::End, &values) {
            self.play(s_or_empty(&n, "to"));
        }
    }
}
