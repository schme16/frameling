//! Changing notes (`src/notes/ops.ts`): writing in one, moving it, answering it, ticking it off, pinning it and taking it away. Every change
//! to the file is one undo step with a plain name; writing and moving join the next change of the same note. A new note is not in the file
//! until it has words. Held to `goldens/timeline-edit` (`script-notes-*`).

use serde_json::Value;

use super::ops::Ops;
use crate::jv::{list, s_or_empty};
use crate::notes::{repinned, MAX_REPLIES, MAX_TEXT};

fn index_of(doc: &Value, id: &str) -> Option<usize> {
    list(doc, "notes").iter().position(|n| s_or_empty(n, "id") == id)
}

impl<'a> Ops<'a> {
    /// A note with words joins the file: "Add note".
    pub fn add_note(&mut self, note: Value) {
        let have = self.store.doc().get("notes").is_some_and(Value::is_array);
        self.plain("Add note", None, move |d, _| {
            if !have {
                d.set(&crate::path!(), "notes", serde_json::json!([]));
            }
            d.append(&crate::path!["notes"], note);
        });
    }

    /// Sets some fields of a note (a field given as `Value::Null` goes), under `label`.
    pub fn change_note(&mut self, id: &str, patch: &[(&str, Value)], label: &str, coalesce: Option<String>) -> bool {
        let Some(i) = index_of(self.store.doc(), id) else { return false };
        let patch: Vec<(String, Value)> = patch.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        self.plain(label, coalesce, move |d, _| {
            for (k, v) in patch {
                if v.is_null() {
                    d.put_key(&crate::path!["notes", i], &k, None);
                } else {
                    d.put_key(&crate::path!["notes", i], &k, Some(v));
                }
            }
        });
        true
    }

    /// `writeNote`.
    pub fn write_note(&mut self, id: &str, text: &str) -> bool {
        let t: String = text.chars().take(MAX_TEXT).collect();
        self.change_note(id, &[("text", Value::String(t))], "Edit note", Some(format!("note-text:{id}")))
    }

    /// `moveNote`.
    pub fn move_note(&mut self, id: &str, x: f64, y: f64) -> bool {
        let r1 = |v: f64| crate::jv::num(fl_geom::js::round(v * 10.0) / 10.0);
        self.change_note(id, &[("x", r1(x)), ("y", r1(y))], "Move note", Some(format!("note-move:{id}")))
    }

    /// `tickNote`.
    pub fn tick_note(&mut self, id: &str, done: bool) -> bool {
        self.change_note(id, &[("done", if done { Value::Bool(true) } else { Value::Null })], if done { "Tick off note" } else { "Reopen note" }, None)
    }

    /// `repinNote`: moves a note to the page, this frame or this layer.
    pub fn repin_note(&mut self, id: &str, pin: &str, frame: f64, layer: Option<&str>) -> bool {
        let Some(i) = index_of(self.store.doc(), id) else { return false };
        let next = repinned(&list(self.store.doc(), "notes")[i], pin, frame, layer);
        let get = |k: &str| next.get(k).cloned().unwrap_or(Value::Null);
        self.change_note(id, &[("pin", get("pin")), ("frame", get("frame")), ("layer", get("layer"))], "Pin note", None)
    }

    /// `answerNote`: adds an answer to a note. Empty answers are ignored.
    pub fn answer_note(&mut self, id: &str, text: &str, by: Option<&str>, at: f64) -> bool {
        let t: String = text.trim().chars().take(MAX_TEXT).collect();
        let Some(i) = index_of(self.store.doc(), id) else { return false };
        let mut replies: Vec<Value> = list(&list(self.store.doc(), "notes")[i], "replies").to_vec();
        if t.is_empty() || replies.len() >= MAX_REPLIES {
            return false;
        }
        let mut reply = serde_json::json!({"id": crate::doc::uid("r"), "text": t});
        if let Some(b) = by.map(str::trim).filter(|b| !b.is_empty()) {
            reply["by"] = b.into();
        }
        reply["at"] = crate::jv::num(at);
        replies.push(reply);
        self.change_note(id, &[("replies", Value::Array(replies))], "Answer note", None)
    }

    /// `removeNote`: takes a note away (the list goes too when it was the last).
    pub fn remove_note(&mut self, id: &str) -> bool {
        let Some(i) = index_of(self.store.doc(), id) else { return false };
        let last = list(self.store.doc(), "notes").len() == 1;
        self.plain("Remove note", None, move |d, _| {
            if last {
                d.put_key(&[], "notes", None);
            } else if let Some(Value::Array(a)) = d.at(&crate::path!["notes"]) {
                a.remove(i);
            }
        });
        true
    }

    /// `clearDoneNotes`: removes every note that is ticked off. Gives how many went.
    pub fn clear_done_notes(&mut self) -> usize {
        let n = list(self.store.doc(), "notes").iter().filter(|x| crate::jv::truthy(x.get("done"))).count();
        if n == 0 {
            return 0;
        }
        let all = list(self.store.doc(), "notes").len();
        let kept: Vec<Value> = list(self.store.doc(), "notes").iter().filter(|x| !crate::jv::truthy(x.get("done"))).cloned().collect();
        self.plain("Remove finished notes", None, move |d, _| {
            if all == n {
                d.put_key(&[], "notes", None);
            } else if let Some(slot) = d.at(&crate::path!["notes"]) {
                *slot = Value::Array(kept);
            }
        });
        n
    }
}
