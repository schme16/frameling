//! The comments file (`src/review/commentsFile.ts`): what a reviewer saves when the link would not come back (or never came), and what
//! the sharer brings in. It holds what the reviewer wrote and nothing of the drawing. It is read the way the live link is, through the
//! closed list of what a reviewer can say, so a file somebody made by hand can do no more than a live reviewer can: put words and marks
//! in the inbox.

use super::clean::clean_reviewer_name;
use super::wire::{FromReviewer, ReviewItem, read_from_reviewer};
use serde_json::{Value, json};

pub const COMMENTS_FORMAT: &str = "frameling-review";
/// The most a file may hold, and its size, so one cannot fill the memory.
pub const MAX_COMMENTS: usize = 2000;
pub const MAX_COMMENTS_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct CommentsFile {
    pub from: String,
    pub items: Vec<ReviewItem>,
}

/// What to write: the reviewer's name and everything they wrote, handed over or not.
pub fn write_comments(from: &str, items: &[ReviewItem], now: f64) -> String {
    let doc = json!({"format": COMMENTS_FORMAT, "version": 1, "from": from, "made": now, "items": items.iter().map(ReviewItem::to_json).collect::<Vec<_>>()});
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

/// Reads a comments file, or None when it is not one. Anything in it that is not on the reviewer's list is left out.
pub fn read_comments(text: &str, now: f64) -> Option<CommentsFile> {
    if text.encode_utf16().count() > MAX_COMMENTS_BYTES {
        return None;
    }
    let raw: Value = serde_json::from_str(text).ok()?;
    let o = raw.as_object()?;
    if o.get("format").and_then(Value::as_str) != Some(COMMENTS_FORMAT) || o.get("version").and_then(Value::as_f64) != Some(1.0) {
        return None;
    }
    let list = o.get("items")?.as_array()?;
    let items = list
        .iter()
        .take(MAX_COMMENTS)
        .filter_map(|r| match read_from_reviewer(r, now) {
            Some(FromReviewer::Item(i)) => Some(i),
            _ => None,
        })
        .collect();
    Some(CommentsFile { from: clean_reviewer_name(o.get("from").and_then(Value::as_str), "A reviewer"), items })
}
