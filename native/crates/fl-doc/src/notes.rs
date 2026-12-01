//! Where notes show (`src/notes/model.ts`): which frames of the open artboard have notes pinned to them, for the dots on the timeline's
//! ruler.

use serde_json::Value;
use std::collections::BTreeMap;

use crate::jv::{f, has, list, s, truthy};

/// `boardOf`: the artboard that is open, or None when the document has just the one page.
pub fn board_of(doc: &Value) -> Option<String> {
    let boards = list(doc, "artboards");
    if boards.is_empty() {
        return None;
    }
    let open: Vec<&Value> = boards.iter().filter(|b| !has(b, "content")).collect();
    let id = |b: &Value| s(b, "id").unwrap_or("").to_string();
    if let Some(active) = s(doc, "activeArtboard").filter(|a| !a.is_empty()) {
        if open.iter().any(|b| id(b) == active) {
            return Some(active.to_string());
        }
    }
    Some(id(open.first().copied().unwrap_or(&boards[0])))
}

/// `onOpenBoard`: true when the note belongs on the artboard that is open (a note whose artboard is gone shows on whichever is open).
pub fn on_open_board(note: &Value, doc: &Value) -> bool {
    let Some(b) = s(note, "board").filter(|b| !b.is_empty()) else { return true };
    if !list(doc, "artboards").iter().any(|a| s(a, "id") == Some(b)) {
        return true;
    }
    board_of(doc).as_deref() == Some(b)
}

/// `pinOf` for the one kind that matters here: is the note pinned to a frame?
fn frame_of(note: &Value) -> Option<f64> {
    (s(note, "pin") == Some("frame") && note.get("frame").is_some_and(|v| !v.is_null())).then(|| f(note, "frame"))
}

/// How many notes a frame has, and how many are still open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Count {
    pub total: u32,
    pub open: u32,
}

/// `framesWithNotes`: the frames that have notes pinned to them on the open artboard (none while a symbol is open).
pub fn frames_with_notes(doc: &Value) -> BTreeMap<i64, Count> {
    let mut out: BTreeMap<i64, Count> = BTreeMap::new();
    if !list(doc, "editing").is_empty() {
        return out;
    }
    for n in list(doc, "notes") {
        let Some(frame) = frame_of(n) else { continue };
        if !frame.is_finite() || !on_open_board(n, doc) {
            continue;
        }
        let at = out.entry(frame as i64).or_default();
        at.total += 1;
        if !truthy(n.get("done")) {
            at.open += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn frame_notes_are_counted_by_frame_and_done_ones_are_not_open() {
        let doc = json!({"notes": [
            {"id": "a", "pin": "frame", "frame": 3, "done": true},
            {"id": "b", "pin": "frame", "frame": 3},
            {"id": "c", "pin": "frame", "frame": 5, "done": true},
            {"id": "d", "pin": "page"},
            {"id": "e", "pin": "layer", "layer": "L1"},
            {"id": "f", "pin": "frame"}
        ]});
        let m = frames_with_notes(&doc);
        assert_eq!(m.len(), 2);
        assert_eq!(m[&3], Count { total: 2, open: 1 });
        assert_eq!(m[&5], Count { total: 1, open: 0 });
    }

    #[test]
    fn only_the_open_board_counts_and_a_symbol_hides_them() {
        let doc = json!({"artboards": [{"id": "b1"}, {"id": "b2"}], "activeArtboard": "b2", "notes": [
            {"id": "a", "pin": "frame", "frame": 1, "board": "b1"},
            {"id": "b", "pin": "frame", "frame": 2, "board": "b2"},
            {"id": "c", "pin": "frame", "frame": 4, "board": "gone"}
        ]});
        let m = frames_with_notes(&doc);
        assert_eq!(m.keys().copied().collect::<Vec<_>>(), vec![2, 4]);
        let mut inside = doc.clone();
        inside["editing"] = json!([{"layers": []}]);
        assert!(frames_with_notes(&inside).is_empty());
        assert_eq!(board_of(&json!({"artboards": [{"id": "x", "content": {}}, {"id": "y"}]})), Some("y".to_string()));
        assert_eq!(board_of(&json!({})), None);
    }
}
