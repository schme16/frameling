//! Drawing and changing marks (`src/notes/marksOps.ts`): keeping a finished one, rubbing one out, clearing them. Every change to the file is
//! one undo step with a plain name. A stroke is not in the file until the pen lifts (and, the first time, until you say where marks belong).
//! Held to today's by `goldens/timeline-edit` (`script-marks-*`).

use serde_json::Value;

use super::ops::Ops;
use crate::jv::{list, s, s_or_empty};
use crate::marks::{kind_label, make_mark, mark_at, visible_marks, NewMark, REACH_PX};
use crate::notes::board_of;

/// "Draw an arrow", "Draw a circle", "Draw a sketch" or "Add words".
fn doing(kind: &str) -> String {
    if kind == "text" {
        return "Add words".into();
    }
    let word = kind_label(kind).to_lowercase();
    format!("Draw {} {}", if word.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" }, word)
}

impl<'a> Ops<'a> {
    /// `keepMark`: puts a finished mark in the file, belonging where `pin` ("frame", "page" or "layer") says. One undo step.
    pub fn keep_mark(&mut self, m: &Value, pin: &str) {
        let (frame, active) = (self.store.ui().frame, self.store.ui().active_layer_id.clone());
        let layer: Option<String> = s(m, "layer").map(str::to_string).or(active);
        let where_ = if pin == "layer" && layer.as_deref().is_none_or(str::is_empty) { "page" } else { pin };
        let pts = crate::marks::pts_of(m);
        let kept = make_mark(&NewMark {
            id: s_or_empty(m, "id"),
            kind: s_or_empty(m, "kind"),
            pts: &pts,
            color: s(m, "color"),
            w: m.get("w").and_then(Value::as_f64),
            text: s(m, "text"),
            pin: where_,
            frame: m.get("frame").and_then(Value::as_f64).unwrap_or(frame),
            layer: layer.as_deref(),
            board: s(m, "board"),
        });
        let have = self.store.doc().get("marks").is_some_and(Value::is_array);
        self.plain(&doing(s_or_empty(m, "kind")), None, move |d, _| {
            if !have {
                d.set(&crate::path!(), "marks", serde_json::json!([]));
            }
            d.append(&crate::path!["marks"], kept);
        });
    }

    fn drop_marks(&mut self, label: &str, coalesce: Option<String>, gone: std::collections::HashSet<String>) {
        let kept: Vec<Value> = list(self.store.doc(), "marks").iter().filter(|m| !gone.contains(s_or_empty(m, "id"))).cloned().collect();
        self.plain(label, coalesce, move |d, _| {
            if kept.is_empty() {
                d.put_key(&[], "marks", None);
            } else if let Some(slot) = d.at(&crate::path!["marks"]) {
                *slot = Value::Array(kept);
            }
        });
    }

    /// `removeMark`: takes one away (the list goes too when it was the last).
    pub fn remove_mark(&mut self, id: &str) -> bool {
        if !list(self.store.doc(), "marks").iter().any(|m| s_or_empty(m, "id") == id) {
            return false;
        }
        self.drop_marks("Rub out a mark", None, [id.to_string()].into());
        true
    }

    /// `eraseAt`: rubs out the top mark under a stage point, if there is one. Dragging over several is one undo step.
    pub fn erase_at(&mut self, x: f64, y: f64, zoom: f64) -> bool {
        let frame = self.store.ui().frame;
        let shown = visible_marks(self.store.doc(), frame);
        let Some(hit) = mark_at(&shown, x, y, REACH_PX / fl_geom::js::max(zoom, 0.01)) else { return false };
        let id = s_or_empty(hit, "id").to_string();
        self.drop_marks("Rub out a mark", Some("marks-erase".into()), [id].into());
        true
    }

    /// `clearMarks`: takes the marks showing on this frame (or every mark on the open artboard) out of the file. Gives how many went.
    pub fn clear_marks(&mut self, all: bool) -> usize {
        let (doc, ui) = (self.store.doc(), self.store.ui());
        let open: Vec<Value> = if list(doc, "editing").is_empty() { list(doc, "marks").to_vec() } else { Vec::new() };
        let board = board_of(doc);
        let gone: Vec<Value> = if all {
            open.into_iter()
                .filter(|m| {
                    let b = s_or_empty(m, "board");
                    b.is_empty() || Some(b) == board.as_deref() || !list(doc, "artboards").iter().any(|a| s_or_empty(a, "id") == b)
                })
                .collect()
        } else {
            visible_marks(doc, ui.frame)
        };
        let ids: std::collections::HashSet<String> = gone.iter().map(|m| s_or_empty(m, "id").to_string()).collect();
        if ids.is_empty() {
            return 0;
        }
        let n = ids.len();
        self.drop_marks(if all { "Clear every mark" } else { "Clear the marks on this frame" }, None, ids);
        n
    }
}
