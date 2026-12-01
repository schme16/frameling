//! Bones and rigs in the native app (`src/rig/`): the Bone, Edit bone, Remove bone, Pose and weights tools on the rail, what they
//! draw over the page (bones, the heat map of how much each part follows a bone), the Rig panel, the tools' options and the `rig.*`
//! commands. What the tools do to the document is `fl_doc::rig_tool` and `fl_doc::rig_ops`, held to today's through the real store
//! (`native/goldens/rig-ops`); this folder is the screen and the keys around them.

pub mod actions;
pub mod commands;
pub mod marks;
pub mod options;
pub mod panel;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::choices::Choices;
use fl_doc::rig_tool::{handles, Ptr, RigCx, RigTools};
use fl_doc::shape_kinds::ShapeKinds;
use fl_doc::store::Store;
use fl_pen::stream::{Out, ToolPointer};

pub use fl_doc::rig_tool::handles as handles_tool;

use eframe::egui;

/// The rig's tools, between the pen and the document.
pub struct Rig {
    pub tools: Rc<RefCell<RigTools>>,
    /// The tool the press in hand began with, so its moves and lift go to it even if the rail changes meanwhile.
    held: Option<String>,
    /// How many times a whole document has been put in, to let go of the picked bone when a new one comes.
    loads: u64,
}

impl Default for Rig {
    fn default() -> Rig {
        Rig::new()
    }
}

fn ptr_of(p: &ToolPointer) -> Ptr {
    Ptr { x: p.x, y: p.y, shift: p.shift, alt: p.alt, modifier: p.modifier }
}

impl Rig {
    pub fn new() -> Rig {
        Rig { tools: Rc::new(RefCell::new(RigTools::new())), held: None, loads: 0 }
    }

    /// Tells the tools what the pen did this frame. Returns the words the canvas should show near the cursor.
    pub fn apply(&mut self, outs: &[Out], store: &mut Store, kinds: &ShapeKinds, choices: &Choices, zoom: f64) -> Vec<String> {
        let mut tools = self.tools.borrow_mut();
        if store.loads != self.loads {
            self.loads = store.loads;
            tools.fresh_drawing();
        }
        let current = store.ui().tool.clone();
        let mut cx = RigCx { store, kinds, choices, zoom, hints: Vec::new() };
        for o in outs {
            match o {
                Out::Down { ptr, tool, .. } if handles(tool) => {
                    self.held = Some(tool.clone());
                    tools.down(tool, &ptr_of(ptr), &mut cx);
                }
                Out::Move { ptr, .. } => {
                    if let Some(t) = &self.held {
                        tools.moved(t, &ptr_of(ptr), &mut cx);
                    }
                }
                Out::Up { ptr, .. } => {
                    if let Some(t) = self.held.take() {
                        tools.up(&t, &ptr_of(ptr), &mut cx);
                    }
                }
                Out::Cancel { .. } => {
                    self.held = None;
                    tools.cancel();
                }
                Out::Hover { ptr, .. } if handles(&current) => tools.hover_to(&current, &ptr_of(ptr), &mut cx),
                _ => {}
            }
        }
        // Answers that came since the last frame (a removal waiting on a question).
        tools.pump(&mut cx);
        cx.hints
    }

    /// The pointer left the canvas.
    pub fn leave(&mut self) {
        self.tools.borrow_mut().leave();
    }
}

impl Rig {
    /// What the tool in hand draws over the page: the bones, the bone being drawn, the heat of the weights and the brush's ring.
    pub fn paint(&self, painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> egui::Pos2, zoom: f64, pal: &crate::app::shell::theme::Palette, store: &Store, choices: &Choices) {
        let tool = store.ui().tool.clone();
        if !handles(&tool) {
            return;
        }
        let tools = self.tools.borrow();
        let doomed = |id: &str| match actions::rig_of(store) {
            Some(r) => tools.doomed_by(r, id, choices),
            None => Vec::new(),
        };
        marks::paint(painter, to_win, zoom, pal, store, &tools, &tool, &doomed);
    }

    /// The pointer over the page for a rig tool (`cursor` in `src/rig/tools.ts`), or None for any other tool.
    pub fn cursor(tool: &str) -> Option<egui::CursorIcon> {
        match tool {
            "bone" => Some(egui::CursorIcon::Crosshair),
            "bone-edit" => Some(egui::CursorIcon::Move),
            "bone-remove" => Some(egui::CursorIcon::NotAllowed),
            "pose" => Some(egui::CursorIcon::Default),
            "weights" => Some(egui::CursorIcon::None),
            _ => None,
        }
    }
}
