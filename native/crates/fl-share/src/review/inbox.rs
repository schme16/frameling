//! The sharer's inbox: what reviewers have said, held in memory, never written into the drawing until the sharer says Keep
//! (`src/review/inbox.ts`).
//!
//! This is deliberately not an ordinary store update. An update from outside the sharer's own hands would clear their redo stack and
//! become their next Undo, so a reviewer's note would turn into the sharer's last action. The inbox is in-memory state, and Keep is one
//! undoable step that writes the lot (or one quiet change, with no step at all).
//!
//! Pure: it knows nothing of the store or the screen. [`keep_into`] works on a document value.

use super::wire::{MAX_MARKS, MAX_NOTES, MAX_REPLIES, MAX_TEXT, ReviewItem};
use fl_format::patch::QUIET_PREFIX;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct InboxEntry {
    /// Seat plus id, so two reviewers' ids can never meet.
    pub key: String,
    pub seat: usize,
    /// The name they joined with, cleaned.
    pub by: String,
    /// When it arrived by the sharer's clock.
    pub at: f64,
    pub item: ReviewItem,
    /// The frames or layers have changed since it was written (see `drift`).
    pub drift: bool,
    /// Written into the drawing already.
    pub kept: bool,
    /// Seen by the sharer (it has been opened or the list was).
    pub read: bool,
}

/// The most that wait in the inbox: past that the oldest unkept ones are not taken (a reviewer cannot fill the memory).
pub const MAX_INBOX: usize = 1000;

fn key_of(seat: usize, id: &str) -> String {
    format!("{seat}:{id}")
}

#[derive(Default)]
pub struct Inbox {
    list: Vec<InboxEntry>,
    by: HashMap<String, usize>,
    /// Who wrote each note, so an answer or a tick can only go to a note of the same reviewer.
    owner: HashMap<String, usize>,
}

impl Inbox {
    pub fn new() -> Inbox {
        Inbox::default()
    }

    /// Takes what a reviewer said. Returns the id to acknowledge (the item was taken now or was already here), or None when it is
    /// refused (a full inbox, or an answer to a note that is not theirs). Sending twice is harmless.
    pub fn add(&mut self, seat: usize, name: &str, item: ReviewItem, now: f64, drift: bool) -> Option<String> {
        let id = item.id().to_string();
        let key = key_of(seat, &id);
        if self.by.contains_key(&key) {
            return Some(id);
        }
        if matches!(item, ReviewItem::Reply(_) | ReviewItem::Tick(_)) {
            let to = match &item {
                ReviewItem::Reply(r) => &r.to,
                ReviewItem::Tick(t) => &t.to,
                _ => unreachable!(),
            };
            if !self.owner.contains_key(&key_of(seat, to)) {
                return None;
            }
        }
        if self.list.len() >= MAX_INBOX {
            return None;
        }
        if matches!(item, ReviewItem::Note(_)) {
            self.owner.insert(key_of(seat, &id), seat);
        }
        let item = match item {
            ReviewItem::Mark(mut m) => {
                if let Some(o) = m.mark.as_object_mut() {
                    o.insert("by".into(), json!(name));
                    o.insert("at".into(), json!(now));
                }
                ReviewItem::Mark(m)
            }
            other => other,
        };
        self.by.insert(key.clone(), self.list.len());
        self.list.push(InboxEntry { key, seat, by: name.to_string(), at: now, item, drift, kept: false, read: false });
        Some(id)
    }

    pub fn entries(&self) -> &[InboxEntry] {
        &self.list
    }

    /// How many have not been read yet.
    pub fn unread(&self) -> usize {
        self.list.iter().filter(|e| !e.read).count()
    }

    /// How many are waiting to be kept.
    pub fn waiting(&self) -> usize {
        self.list.iter().filter(|e| !e.kept).count()
    }

    pub fn mark_read(&mut self, key: Option<&str>) {
        for e in &mut self.list {
            if key.is_none_or(|k| e.key == k) {
                e.read = true;
            }
        }
    }

    /// Entries that were kept (all of them when no keys are given).
    pub fn mark_kept(&mut self, keys: Option<&[String]>) {
        for e in &mut self.list {
            if keys.is_none_or(|ks| ks.contains(&e.key)) {
                e.kept = true;
            }
        }
    }

    pub fn clear(&mut self) {
        *self = Inbox::default();
    }
}

fn cut(s: &str, n: usize) -> String {
    super::clean::slice_units(s, n)
}

fn str_of<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

/// Writes entries into a document, as notes, marks, answers and ticks, each stamped with who and when. Merging is by id: an entry
/// already there is left alone, so keeping twice changes nothing. Returns how many things were written. Frame notes land on the frame
/// the reviewer was looking at; everything else on the page (a reviewer cannot pin to a layer).
///
/// `quiet` is for the ones that go in without a step in Undo: their ids start with `rq`, which is how Undo knows to leave them be.
/// Either kind is found when an answer or a tick looks for its note.
pub fn keep_into(d: &mut Value, entries: &[InboxEntry], quiet: bool) -> usize {
    let mut wrote = 0;
    let board = fl_doc::notes::board_of(d);
    let length = d.get("length").and_then(Value::as_f64).unwrap_or(1.0);
    let last = (length - 1.0).max(0.0);
    let tag = if quiet { QUIET_PREFIX } else { "rv" };
    let other_tag = if quiet { "rv" } else { QUIET_PREFIX };
    let raw_id = |e: &InboxEntry, own: &str| format!("{}-{own}", e.seat);
    let ids = |e: &InboxEntry, own: &str| (format!("{tag}{}", raw_id(e, own)), format!("{other_tag}{}", raw_id(e, own)));
    let Some(root) = d.as_object_mut() else { return 0 };
    for e in entries {
        match &e.item {
            ReviewItem::Note(it) => {
                let notes = root.entry("notes").or_insert_with(|| json!([])).as_array_mut().unwrap();
                let (id, other) = ids(e, &it.id);
                if notes.iter().any(|n| str_of(n, "id") == Some(&id) || str_of(n, "id") == Some(&other)) || notes.len() >= MAX_NOTES {
                    continue;
                }
                let mut n = Map::new();
                n.insert("id".into(), json!(id));
                n.insert("x".into(), json!(it.x));
                n.insert("y".into(), json!(it.y));
                n.insert("text".into(), json!(cut(&it.text, MAX_TEXT)));
                n.insert("by".into(), json!(cut(&e.by, 80)));
                n.insert("at".into(), json!(e.at));
                if let Some(f) = it.frame {
                    n.insert("pin".into(), json!("frame"));
                    n.insert("frame".into(), json!((f as f64).min(last).max(0.0) as i64));
                }
                if let Some(b) = &board {
                    n.insert("board".into(), json!(b));
                }
                notes.push(Value::Object(n));
                wrote += 1;
            }
            ReviewItem::Reply(it) => {
                let (note_a, note_b) = (format!("rv{}", raw_id(e, &it.to)), format!("{QUIET_PREFIX}{}", raw_id(e, &it.to)));
                let (rid, rother) = ids(e, &it.id);
                let Some(note) = root.get_mut("notes").and_then(Value::as_array_mut).and_then(|a| a.iter_mut().find(|n| str_of(n, "id") == Some(&note_a) || str_of(n, "id") == Some(&note_b))) else { continue };
                let no = note.as_object_mut().unwrap();
                let reps = no.entry("replies").or_insert_with(|| json!([])).as_array_mut().unwrap();
                if reps.iter().any(|r| str_of(r, "id") == Some(&rid) || str_of(r, "id") == Some(&rother)) || reps.len() >= MAX_REPLIES {
                    if reps.is_empty() {
                        no.remove("replies");
                    }
                    continue;
                }
                reps.push(json!({"id": rid, "text": cut(&it.text, MAX_TEXT), "by": cut(&e.by, 80), "at": e.at}));
                wrote += 1;
            }
            ReviewItem::Tick(it) => {
                let (note_a, note_b) = (format!("rv{}", raw_id(e, &it.to)), format!("{QUIET_PREFIX}{}", raw_id(e, &it.to)));
                let Some(note) = root.get_mut("notes").and_then(Value::as_array_mut).and_then(|a| a.iter_mut().find(|n| str_of(n, "id") == Some(&note_a) || str_of(n, "id") == Some(&note_b))) else { continue };
                let no = note.as_object_mut().unwrap();
                if (no.get("done") == Some(&Value::Bool(true))) == it.done {
                    continue;
                }
                if it.done {
                    no.insert("done".into(), json!(true));
                } else {
                    no.remove("done");
                }
                wrote += 1;
            }
            ReviewItem::Mark(it) => {
                let marks = root.entry("marks").or_insert_with(|| json!([])).as_array_mut().unwrap();
                let own = it.mark.get("id").and_then(Value::as_str).unwrap_or("");
                let (id, other) = ids(e, own);
                if marks.iter().any(|m| str_of(m, "id") == Some(&id) || str_of(m, "id") == Some(&other)) || marks.len() >= MAX_MARKS {
                    continue;
                }
                let mut m = it.mark.as_object().cloned().unwrap_or_default();
                m.insert("id".into(), json!(id));
                m.insert("by".into(), json!(cut(&e.by, 80)));
                m.insert("at".into(), json!(e.at));
                if m.get("pin").and_then(Value::as_str) == Some("frame") {
                    if let Some(f) = m.get("frame").and_then(Value::as_f64) {
                        m.insert("frame".into(), json!(f.min(last).max(0.0) as i64));
                    }
                }
                if let Some(b) = &board {
                    m.insert("board".into(), json!(b));
                }
                marks.push(Value::Object(m));
                wrote += 1;
            }
        }
    }
    wrote
}
