//! `brush.flatten`, "Turn brush lines into plain shapes" (`flattenBrushLines` in `src/brushes/own.ts`): the picked lines drawn with a tip become the
//! shapes they are drawn as. What it does to the shapes is `fl_doc::brush_flatten`.

use super::clip::ToolCmd;
use super::edit::{active_drawing, active_layer};
use super::pending::Then;
use super::{Cx, Draw};
use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::jv::{list, s};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

const LABEL: &str = "Turn brush lines into plain shapes";

impl Draw {
    pub(super) fn flatten_brush(&mut self, cx: &mut Cx) {
        let (li, problem) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if let Some(p) = problem {
            return self.say(p);
        }
        let ui = cx.store.ui();
        let drawing = active_drawing(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("vector"));
        let on_vector = li.is_some_and(|i| s(&list(cx.store.doc(), "layers")[i], "kind") == Some("vector"));
        let picked: HashSet<String> = ui.selection.iter().cloned().collect();
        let swapped = match (on_vector, drawing.as_deref()) {
            (true, Some(d)) => fl_doc::brush_flatten::flatten_brush_lines(list(d, "shapes"), &picked),
            _ => None,
        };
        match swapped {
            Some((next, count)) => {
                self.set_shapes(cx, LABEL, next, Then::Nothing);
                self.set_selection(cx, Vec::new());
                self.hints.push(format!("Turned {} into plain shapes. Undo brings the brush back.", if count == 1 { "a brush line".to_string() } else { format!("{count} brush lines") }));
            }
            None => self.hints.push("Select a line drawn with a chalk, stamp or other tip first. Plain lines are already plain.".into()),
        }
        self.live_changed = true;
    }
}

pub fn register(table: &mut CommandTable, cmds: &Rc<RefCell<Vec<ToolCmd>>>) {
    let q = cmds.clone();
    table.register("brush.flatten", Handler::new(move || q.borrow_mut().push(ToolCmd::Flatten)));
}
