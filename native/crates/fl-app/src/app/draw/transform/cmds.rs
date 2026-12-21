//! The Transform tool's commands (`src/transform/commands.ts`): Apply the transform (Enter), Put the transform back (Escape) and Pivot to the
//! middle. The tool itself is `tools.transform` (Q), which the tool list makes. They only queue a `ToolCmd`; the tools run it on the next frame, the
//! same way they run a pen stroke. Undo while a transform is open puts it back (nothing has landed yet) instead of undoing the step before it.

use super::maths::rect_centre;
use super::{NOT_EXACT, PUT_BACK};
use crate::app::draw::clip::ToolCmd;
use crate::app::draw::commands::{XFORM_BOX, XFORM_DIRTY};
use crate::app::draw::{Cx, Draw};
use crate::app::edit::UndoFirst;
use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::store::UiPatch;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XCmd {
    Apply,
    PutBack,
    PivotMiddle,
}

/// Registers the three commands. `flags` says what the tools know (`commands::XFORM_*`).
pub fn register(table: &mut CommandTable, store: &Rc<RefCell<fl_doc::store::Store>>, choices: &fl_doc::choices::Choices, cmds: &Rc<RefCell<Vec<ToolCmd>>>, flags: &Rc<Cell<u8>>) {
    for (id, x, bit) in [("transform.apply", XCmd::Apply, XFORM_DIRTY), ("transform.putBack", XCmd::PutBack, XFORM_DIRTY), ("transform.pivotMiddle", XCmd::PivotMiddle, XFORM_BOX)] {
        let (q, f, st, ch) = (cmds.clone(), flags.clone(), store.clone(), choices.clone());
        table.register(
            id,
            Handler::new(move || {
                // The command switches to the tool first, so it lands on the box you can see (the selection tool's box counts when it has the handles).
                if x == XCmd::PivotMiddle {
                    if let Ok(mut s) = st.try_borrow_mut() {
                        let own_box = s.ui().tool.starts_with("select") && super::super::sel_xf::is_on(ch.current_choice(super::super::sel_xf::HANDLES_CHOICE).as_deref());
                        if s.ui().tool != "transform" && !own_box {
                            s.set_ui(UiPatch { tool: Some("transform".into()), ..Default::default() });
                        }
                    }
                }
                q.borrow_mut().push(ToolCmd::Xform(x));
            })
            .enabled(move || f.get() & bit != 0),
        );
    }
}

/// Undo takes an open transform back before it reaches the drawing's own steps.
pub struct PutBackFirst {
    pub open: Rc<Cell<bool>>,
    pub cmds: Rc<RefCell<Vec<ToolCmd>>>,
}

impl UndoFirst for PutBackFirst {
    fn pending(&self) -> bool {
        self.open.get()
    }
    fn take_back(&self) -> bool {
        self.cmds.borrow_mut().push(ToolCmd::Xform(XCmd::PutBack));
        true
    }
}

/// What the options panel shows about the tool in hand: the box in numbers a person would say, whether something is open, and which kind of thing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Info {
    pub dirty: bool,
    pub boxed: bool,
    pub pixel: bool,
    /// How many picked layers the box is round, when it is round layers and not a selection.
    pub layers: usize,
    pub readout: Option<super::maths::Readout>,
}

impl Draw {
    /// What the options panel shows.
    pub fn xf_info(&self, store: &fl_doc::store::Store) -> Info {
        // Only the tool in hand has a box to read out.
        if !self.xf_tool_active(store) {
            return Info::default();
        }
        let frame = self.xf_current_frame(store);
        let pixel = self.xf.session().map(|s| s.is_pixel()).or_else(|| self.xf_selection_box(store).map(|b| b.pixel)).unwrap_or(false);
        Info { dirty: self.xf_dirty(), boxed: frame.is_some(), pixel, layers: if frame.is_none() && store.ui().tool == "transform" { self.many_count(store) } else { 0 }, readout: frame.as_ref().map(super::maths::readout) }
    }

    /// The commands, run in the frame after they were asked for. True when this took the command.
    pub(in crate::app::draw) fn xf_cmd(&mut self, c: XCmd, cx: &mut Cx) {
        match c {
            XCmd::Apply => {
                self.xf.says = true;
                let r = self.xf_commit(cx);
                if r.lossy {
                    self.says.push(NOT_EXACT.into());
                }
            }
            XCmd::PutBack => {
                self.xf_cancel();
                self.says.push(PUT_BACK.into());
            }
            XCmd::PivotMiddle => {
                if let Some(why) = self.xf_why_not(cx.store) {
                    if self.xf.session().is_none() {
                        self.says.push(why);
                        return;
                    }
                }
                let Some(f) = self.xf_begin(cx) else { return };
                self.xf_set_frame(f.m, rect_centre(&f.r0), None);
            }
        }
    }

    /// Keys of the tool in hand: Escape and the arrow keys come as the commands they are bound to, and the Transform tool takes them first.
    pub(in crate::app::draw) fn xf_intercept(&mut self, c: &ToolCmd, cx: &mut Cx) -> bool {
        if !self.xf_tool_active(cx.store) {
            return false;
        }
        // The selection tool's own nudge lands at once, so it only joins a change that is already open.
        let own = cx.store.ui().tool == "transform";
        match c {
            ToolCmd::SelectNone => self.xf_escape(),
            ToolCmd::Nudge { dx, dy } if own || self.xf.session().is_some() => self.xf_nudge(*dx, *dy, cx),
            _ => false,
        }
    }
}
