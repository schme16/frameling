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

// ---------------------------------------------------------------- where a note shows, and what to do with one (`src/notes/model.ts`, `ops.ts`)

/// The most notes and the most words a note holds, so a damaged or hand-made file can't hold a note the size of a book.
pub const MAX_NOTES: usize = 2000;
pub const MAX_TEXT: usize = 4000;
pub const MAX_REPLIES: usize = 200;

/// `pinOf`: where the note belongs: "frame", "layer" or "page".
pub fn pin_of(n: &Value) -> &'static str {
    if s(n, "pin") == Some("frame") && n.get("frame").is_some_and(|v| !v.is_null()) {
        "frame"
    } else if s(n, "pin") == Some("layer") && s(n, "layer").is_some_and(|l| !l.is_empty()) {
        "layer"
    } else {
        "page"
    }
}

/// `layerShowsAt`: has the layer a drawing on this frame?
pub fn layer_shows_at(layer: &Value, frame: f64) -> bool {
    list(layer, "cels").iter().any(|c| frame >= f(c, "start") && frame < f(c, "start") + f(c, "length"))
}

/// `shownAt`: whether something pinned to the page, a frame or a layer shows on this frame of the open artboard.
pub fn shown_at(item: &Value, doc: &Value, frame: f64) -> bool {
    if !on_open_board(item, doc) {
        return false;
    }
    match pin_of(item) {
        "frame" => f(item, "frame") == frame,
        "layer" => match list(doc, "layers").iter().find(|l| s(l, "id") == s(item, "layer")) {
            Some(l) => layer_shows_at(l, frame),
            None => true,
        },
        _ => true,
    }
}

/// `visibleNotes`: the notes to show on a frame of the open artboard. None while a symbol is open.
pub fn visible_notes(doc: &Value, frame: f64, hide_done: bool) -> Vec<Value> {
    if list(doc, "notes").is_empty() || !list(doc, "editing").is_empty() {
        return Vec::new();
    }
    list(doc, "notes").iter().filter(|n| !(hide_done && truthy(n.get("done"))) && shown_at(n, doc, frame)).cloned().collect()
}

/// `sortedNotes`: notes in reading order for a list: page notes first, then layer notes, then by frame, then oldest first.
pub fn sorted_notes(notes: &[Value]) -> Vec<Value> {
    let rank = |n: &Value| match pin_of(n) {
        "page" => -2.0,
        "layer" => -1.0,
        _ => f(n, "frame"),
    };
    let mut v: Vec<(usize, &Value)> = notes.iter().enumerate().collect();
    v.sort_by(|a, b| rank(a.1).partial_cmp(&rank(b.1)).unwrap_or(std::cmp::Ordering::Equal).then(f(a.1, "at").partial_cmp(&f(b.1, "at")).unwrap_or(std::cmp::Ordering::Equal)).then(a.0.cmp(&b.0)));
    v.into_iter().map(|(_, n)| n.clone()).collect()
}

/// `jumpTarget`: where to take the playhead and the layer for a note: its frame, or the first frame its layer has a drawing on.
pub fn jump_target(doc: &Value, note: &Value, frame: f64) -> (f64, Option<String>) {
    let last = (f(doc, "length") - 1.0).max(0.0);
    match pin_of(note) {
        "frame" => (f(note, "frame").clamp(0.0, last), None),
        "layer" => match list(doc, "layers").iter().find(|l| s(l, "id") == s(note, "layer")) {
            None => (frame, None),
            Some(l) => {
                let id = s(l, "id").map(str::to_string);
                if layer_shows_at(l, frame) {
                    return (frame, id);
                }
                match list(l, "cels").iter().map(|c| f(c, "start")).reduce(f64::min) {
                    None => (frame, id),
                    Some(first) => (first.min(last), id),
                }
            }
        },
        _ => (frame, None),
    }
}

/// `whereText`: where a note belongs, in plain words ("The page", "Frame 12", "Layer Lines").
pub fn where_text(doc: &Value, n: &Value) -> String {
    match pin_of(n) {
        "frame" => format!("Frame {}{}", f(n, "frame") as i64 + 1, if f(n, "frame") >= f(doc, "length") { " (past the end)" } else { "" }),
        "layer" => match list(doc, "layers").iter().find(|l| s(l, "id") == s(n, "layer")) {
            Some(l) => format!("Layer {}", s(l, "name").unwrap_or("")),
            None => "The page".to_string(),
        },
        _ => "The page".to_string(),
    }
}

/// `noteTitle`: the first line of a note, cut to fit a list row.
pub fn note_title(n: &Value, max: usize) -> String {
    let text = s(n, "text").unwrap_or("");
    let line = text.split('\n').find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    if line.is_empty() {
        return "Empty note".into();
    }
    if line.chars().count() > max {
        format!("{}\u{2026}", line.chars().take(max - 1).collect::<String>().trim_end())
    } else {
        line.to_string()
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The civil date (year, month 1 to 12, day) of a day count since 1970-01-01 (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// `whenText`: "just now", "5 minutes ago", "yesterday", "3 Nov" (and the year, when it is not this one). Empty when the time is not known.
/// Days are counted on the clock of Greenwich, so a note from just before or after midnight can read a day out from the wall clock.
pub fn when_text(at: Option<f64>, now: f64) -> String {
    let Some(at) = at.filter(|a| *a != 0.0 && a.is_finite()) else { return String::new() };
    let ago = now - at;
    if ago < 60_000.0 {
        return "just now".into();
    }
    let min = (ago / 60_000.0).floor() as i64;
    let plural = |n: i64| if n == 1 { "" } else { "s" };
    if min < 60 {
        return format!("{min} minute{} ago", plural(min));
    }
    let hrs = min / 60;
    if hrs < 24 {
        return format!("{hrs} hour{} ago", plural(hrs));
    }
    let day = |ms: f64| (ms / 86_400_000.0).floor() as i64;
    let days = day(now) - day(at);
    if days == 1 {
        return "yesterday".into();
    }
    if (2..7).contains(&days) {
        return format!("{days} days ago");
    }
    let (y, m, d) = civil(day(at));
    let (ny, _, _) = civil(day(now));
    format!("{d} {}{}", MONTHS[m as usize - 1], if y == ny { String::new() } else { format!(" {y}") })
}

/// `byLine`: "Shane, 2 hours ago", "Shane", "2 hours ago" or "" depending on what is known.
pub fn by_line(by: Option<&str>, at: Option<f64>, now: f64) -> String {
    [by.map(str::trim).unwrap_or("").to_string(), when_text(at, now)].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ")
}

/// `makeNote`: a new, empty note. A layer note with no layer to belong to is a page note.
pub fn make_note(id: &str, x: f64, y: f64, pin: &str, frame: f64, layer: Option<&str>, board: Option<&str>, by: Option<&str>, at: Option<f64>) -> Value {
    let r1 = |v: f64| fl_geom::js::round(v * 10.0) / 10.0;
    let mut n = serde_json::json!({"id": id, "x": crate::jv::num(r1(x)), "y": crate::jv::num(r1(y)), "text": ""});
    if pin == "frame" {
        n["pin"] = "frame".into();
        n["frame"] = crate::jv::num(fl_geom::js::round(frame).max(0.0));
    } else if let (true, Some(l)) = (pin == "layer", layer) {
        n["pin"] = "layer".into();
        n["layer"] = l.into();
    }
    if let Some(b) = board.filter(|b| !b.is_empty()) {
        n["board"] = b.into();
    }
    if let Some(b) = by.map(str::trim).filter(|b| !b.is_empty()) {
        n["by"] = b.chars().take(80).collect::<String>().into();
    }
    if let Some(a) = at.filter(|a| *a > 0.0) {
        n["at"] = crate::jv::num(a);
    }
    n
}

/// `repinned`: the note moved to another place to belong to (the rest of it kept).
pub fn repinned(n: &Value, pin: &str, frame: f64, layer: Option<&str>) -> Value {
    let mut out = n.clone();
    if let Value::Object(o) = &mut out {
        o.shift_remove("pin");
        o.shift_remove("frame");
        o.shift_remove("layer");
    }
    if pin == "frame" {
        out["pin"] = "frame".into();
        out["frame"] = crate::jv::num(fl_geom::js::round(frame).max(0.0));
    } else if let (true, Some(l)) = (pin == "layer", layer) {
        out["pin"] = "layer".into();
        out["layer"] = l.into();
    }
    out
}

/// `countNotes`: for the panel's header: all, still open, done.
pub fn count_notes(doc: &Value) -> (usize, usize, usize) {
    let all = list(doc, "notes").len();
    let done = list(doc, "notes").iter().filter(|n| truthy(n.get("done"))).count();
    (all, all - done, done)
}

/// Whether the marks over the picture (a reviewer's arrows, circles and words) are kept out of sight (`MarksLayer`'s `quiet`): while it plays,
/// and while you look through the camera, where what you see is what an export would be, and marks are never part of an export.
pub fn marks_quiet(playing: bool, looking_through: bool) -> bool {
    playing || looking_through
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_note_says_how_long_ago_in_plain_words() {
        let now = 1_700_000_000_000.0;
        assert_eq!(when_text(None, now), "");
        assert_eq!(when_text(Some(now - 5_000.0), now), "just now");
        assert_eq!(when_text(Some(now - 61_000.0), now), "1 minute ago");
        assert_eq!(when_text(Some(now - 3.0 * 3_600_000.0), now), "3 hours ago");
        assert_eq!(when_text(Some(now - 30.0 * 3_600_000.0), now), "yesterday");
        assert_eq!(when_text(Some(now - 3.0 * 86_400_000.0), now), "3 days ago");
        assert_eq!(when_text(Some(1_698_796_800_000.0), now), "1 Nov");
        assert_eq!(when_text(Some(1_600_000_000_000.0), now), "13 Sep 2020");
        assert_eq!(by_line(Some(" Sam "), Some(now - 1000.0), now), "Sam, just now");
        assert_eq!(by_line(None, None, now), "");
    }

    #[test]
    fn notes_are_read_in_order_page_then_layer_then_frame_oldest_first() {
        let notes = vec![
            json!({"id": "f9", "pin": "frame", "frame": 9, "at": 1}),
            json!({"id": "p", "at": 5}),
            json!({"id": "f2", "pin": "frame", "frame": 2, "at": 3}),
            json!({"id": "l", "pin": "layer", "layer": "L1", "at": 4}),
            json!({"id": "f2b", "pin": "frame", "frame": 2, "at": 2}),
        ];
        let ids: Vec<String> = sorted_notes(&notes).iter().map(|n| n["id"].as_str().unwrap().to_string()).collect();
        assert_eq!(ids, vec!["p", "l", "f2b", "f2", "f9"]);
    }

    #[test]
    fn a_note_shows_on_its_frame_or_while_its_layer_has_a_drawing() {
        let doc = json!({"length": 10, "layers": [{"id": "L1", "name": "Ink", "cels": [{"start": 4, "length": 2}]}], "notes": [
            {"id": "a"}, {"id": "b", "pin": "frame", "frame": 3}, {"id": "c", "pin": "layer", "layer": "L1"}, {"id": "d", "pin": "layer", "layer": "gone"}, {"id": "e", "done": true}
        ]});
        let ids = |frame: f64, hide: bool| visible_notes(&doc, frame, hide).iter().map(|n| n["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(ids(3.0, false), vec!["a", "b", "d", "e"]);
        assert_eq!(ids(4.0, true), vec!["a", "c", "d"]);
        assert_eq!(where_text(&doc, &doc["notes"][2]), "Layer Ink");
        assert_eq!(where_text(&doc, &doc["notes"][3]), "The page");
        assert_eq!(jump_target(&doc, &doc["notes"][2], 0.0), (4.0, Some("L1".to_string())));
    }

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

    #[test]
    fn marks_stay_out_of_sight_while_it_plays_and_through_the_camera() {
        assert!(!marks_quiet(false, false));
        assert!(marks_quiet(true, false));
        assert!(marks_quiet(false, true));
        assert!(marks_quiet(true, true));
    }
}
