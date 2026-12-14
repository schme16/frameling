//! Tile mode's neighbour slots: which tile shows in each of the eight places round the one being drawn. The slots are numbered like the
//! 3 x 3 view, left to right and top to bottom (1 2 3 / 4 5 6 / 7 8 9), and 5 is the tile being drawn, so it has no slot of its own.
//!
//! The picks are saved in the file as the optional top-level field `tileSlots`, one layout per artboard:
//! `{ "<board id>": { "2": { "board": "<other board id>", "flipX": true, "flipY": true } } }`. A slot that says nothing shows the board
//! itself repeated (what tile mode always did), `board` picks another artboard to show there, and the flips turn what shows. A drawing
//! with no `tileSlots` opens exactly as before. A pick that points at a board that is gone shows the board itself again.
//!
//! A tileset tile open for drawing works the same way, with the other tiles of the set in place of artboards: its document carries them
//! (`NEIGHBOURS_EXT`), a pick names one as `tile:<key>`, and the tile keeps its layout as its own optional `slots` field.

use crate::boards::{active_id, artboards_of};
use crate::jv::s_or_empty;
use crate::store::{Store, UpdateOpts};
use serde_json::{Map, Value};

/// The document field.
pub const KEY: &str = "tileSlots";

/// In a tileset tile's document: the other tiles of the set, `[{ "id": "tile:<key>", "name", "doc" }]`, each `doc` a small document that
/// shows that tile. Made when the tile opens and never written back.
pub const NEIGHBOURS_EXT: &str = "tiles.neighbours";

/// How a pick names a tile of the set.
pub const TILE_PREFIX: &str = "tile:";

/// The eight slot numbers, in reading order.
pub const NUMBERS: [u8; 8] = [1, 2, 3, 4, 6, 7, 8, 9];

/// How far a slot is from the middle one, in tiles: (columns, rows).
pub fn offset(n: u8) -> Option<(i32, i32)> {
    if !(1..=9).contains(&n) || n == 5 {
        return None;
    }
    Some(((n as i32 - 1) % 3 - 1, (n as i32 - 1) / 3 - 1))
}

/// The slot at an offset from the middle one (None for the middle, or anything further out).
pub fn number_at(dx: i32, dy: i32) -> Option<u8> {
    if !(-1..=1).contains(&dx) || !(-1..=1).contains(&dy) || (dx == 0 && dy == 0) {
        return None;
    }
    Some(((dy + 1) * 3 + dx + 2) as u8)
}

/// The slot the page point `(x, y)` is in, for a page `w` by `h` (None in the middle tile and outside the nine).
pub fn slot_of_point(x: f64, y: f64, w: f64, h: f64) -> Option<u8> {
    if !(w > 0.0 && h > 0.0) || !x.is_finite() || !y.is_finite() {
        return None;
    }
    number_at((x / w).floor().clamp(-2.0, 2.0) as i32, (y / h).floor().clamp(-2.0, 2.0) as i32)
}

/// What one slot shows. The default (`board: None`, no flips) is the board itself, repeated.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Slot {
    /// Another artboard to show here (its id), or None for this one.
    pub board: Option<String>,
    pub flip_x: bool,
    pub flip_y: bool,
}

impl Slot {
    /// Says nothing: shows the board itself, not turned.
    pub fn is_plain(&self) -> bool {
        self.board.is_none() && !self.flip_x && !self.flip_y
    }

    fn to_json(&self) -> Value {
        let mut o = Map::new();
        if let Some(b) = &self.board {
            o.insert("board".into(), Value::String(b.clone()));
        }
        if self.flip_x {
            o.insert("flipX".into(), Value::Bool(true));
        }
        if self.flip_y {
            o.insert("flipY".into(), Value::Bool(true));
        }
        Value::Object(o)
    }

    fn from_json(v: &Value) -> Slot {
        Slot {
            board: v.get("board").and_then(Value::as_str).filter(|b| !b.is_empty()).map(str::to_string),
            flip_x: v.get("flipX") == Some(&Value::Bool(true)),
            flip_y: v.get("flipY") == Some(&Value::Bool(true)),
        }
    }
}

/// All nine slots of one board, indexed by number - 1 (slot 5 is always plain).
pub type Layout = [Slot; 9];

fn ids_of(doc: &Value) -> Vec<String> {
    artboards_of(doc).iter().map(|a| s_or_empty(a, "id").to_string()).collect()
}

/// Is this a tileset tile's document (the slots then show other tiles, not artboards)?
pub fn is_tile_doc(doc: &Value) -> bool {
    doc.get("ext").and_then(|e| e.get(NEIGHBOURS_EXT)).is_some()
}

fn neighbours(doc: &Value) -> &[Value] {
    doc.get("ext").and_then(|e| e.get(NEIGHBOURS_EXT)).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// What a slot can show besides the open board, as (id, name): the other artboards, or in a tileset tile the other tiles of the set.
pub fn sources(doc: &Value) -> Vec<(String, String)> {
    if is_tile_doc(doc) {
        return neighbours(doc).iter().map(|t| (s_or_empty(t, "id").to_string(), s_or_empty(t, "name").to_string())).collect();
    }
    let me = active_id(doc);
    artboards_of(doc).iter().map(|a| (s_or_empty(a, "id").to_string(), s_or_empty(a, "name").to_string())).filter(|(id, _)| *id != me).collect()
}

/// The document a slot shows for a pick: the other tile, or the other artboard.
pub fn source_doc(doc: &Value, id: &str) -> Value {
    if id.starts_with(TILE_PREFIX) {
        if let Some(d) = neighbours(doc).iter().find(|t| s_or_empty(t, "id") == id).and_then(|t| t.get("doc")) {
            return d.clone();
        }
    }
    crate::boards::artboard_doc(doc, id)
}

/// The layout saved for a board, as written (nothing checked against the boards that exist).
pub fn saved_layout(doc: &Value, board: &str) -> Layout {
    let mut out: Layout = Default::default();
    if let Some(m) = doc.get(KEY).and_then(|t| t.get(board)).and_then(Value::as_object) {
        for n in NUMBERS {
            if let Some(v) = m.get(&n.to_string()) {
                out[n as usize - 1] = Slot::from_json(v);
            }
        }
    }
    out
}

/// What the open board shows in each slot: the saved layout, with a pick of a board that is gone (or of the board itself) turned back
/// into "this one".
pub fn layout_of(doc: &Value) -> Layout {
    let me = active_id(doc);
    let ids: Vec<String> = sources(doc).into_iter().map(|(id, _)| id).collect();
    let mut out = saved_layout(doc, &me);
    for s in out.iter_mut() {
        if s.board.as_ref().is_some_and(|b| *b == me || !ids.contains(b)) {
            s.board = None;
        }
    }
    out[4] = Slot::default();
    out
}

/// Does the open board have any slot that says something?
pub fn has_layout(doc: &Value) -> bool {
    layout_of(doc).iter().any(|s| !s.is_plain())
}

/// The words for what a slot shows: the board's name, or "Same as this one".
pub fn slot_name(doc: &Value, s: &Slot) -> String {
    match &s.board {
        Some(id) => sources(doc).into_iter().find(|(i, _)| i == id).map(|(_, name)| name).unwrap_or_else(|| "Same as this one".into()),
        None => "Same as this one".into(),
    }
}

/// The `tileSlots` value for these layouts, with plain slots, empty boards and boards that are gone left out. None when nothing is left
/// (the field is then removed from the file).
fn tidy(layouts: Vec<(String, Layout)>, ids: &[String]) -> Option<Value> {
    let mut all = Map::new();
    for (board, layout) in layouts {
        if !ids.contains(&board) {
            continue;
        }
        let mut m = Map::new();
        for n in NUMBERS {
            let s = &layout[n as usize - 1];
            if !s.is_plain() {
                m.insert(n.to_string(), s.to_json());
            }
        }
        if !m.is_empty() {
            all.insert(board, Value::Object(m));
        }
    }
    (!all.is_empty()).then_some(Value::Object(all))
}

/// Every saved layout, in file order.
fn all_layouts(doc: &Value) -> Vec<(String, Layout)> {
    match doc.get(KEY).and_then(Value::as_object) {
        Some(m) => m.keys().map(|b| (b.clone(), saved_layout(doc, b))).collect(),
        None => Vec::new(),
    }
}

fn with_layout(doc: &Value, board: &str, layout: Layout) -> Option<Value> {
    let mut all = all_layouts(doc);
    match all.iter_mut().find(|(b, _)| b == board) {
        Some((_, l)) => *l = layout,
        None => all.push((board.to_string(), layout)),
    }
    tidy(all, &ids_of(doc))
}

/// The new `tileSlots` after the open board's slot `n` is set (None = remove the field). A pick of the board itself is "this one".
pub fn after_set(doc: &Value, n: u8, mut to: Slot) -> Option<Value> {
    let me = active_id(doc);
    if offset(n).is_none() {
        return doc.get(KEY).cloned();
    }
    if to.board.as_ref() == Some(&me) {
        to.board = None;
    }
    let mut layout = saved_layout(doc, &me);
    layout[n as usize - 1] = to;
    with_layout(doc, &me, layout)
}

/// The new `tileSlots` after the open board's slot `n` shows another board (or this one, with None) and keeps its flips.
pub fn after_pick(doc: &Value, n: u8, board: Option<&str>) -> Option<Value> {
    let cur = saved_layout(doc, &active_id(doc))[n.clamp(1, 9) as usize - 1].clone();
    after_set(doc, n, Slot { board: board.map(str::to_string), ..cur })
}

/// The new `tileSlots` after one flip of slot `n` is switched.
pub fn after_flip(doc: &Value, n: u8, horizontal: bool) -> Option<Value> {
    let mut s = saved_layout(doc, &active_id(doc))[n.clamp(1, 9) as usize - 1].clone();
    if horizontal {
        s.flip_x = !s.flip_x;
    } else {
        s.flip_y = !s.flip_y;
    }
    after_set(doc, n, s)
}

/// The new `tileSlots` after every slot of the open board goes back to showing this one.
pub fn after_reset(doc: &Value) -> Option<Value> {
    with_layout(doc, &active_id(doc), Default::default())
}

/// The new `tileSlots` after the open board's layout is given to every other board too. On a board that the layout names, that slot
/// shows the board itself again.
pub fn after_share(doc: &Value) -> Option<Value> {
    let ids = ids_of(doc);
    let mine = layout_of(doc);
    let layouts = ids
        .iter()
        .map(|id| {
            let mut l = mine.clone();
            for s in l.iter_mut() {
                if s.board.as_ref() == Some(id) {
                    s.board = None;
                }
            }
            (id.clone(), l)
        })
        .collect();
    tidy(layouts, &ids)
}

/// Do the two documents hold the same picks? (To tell whether a change is worth an undo step.)
pub fn same(a: &Option<Value>, doc: &Value) -> bool {
    a.as_ref() == doc.get(KEY)
}

/// A tileset tile's layout as its document holds it, ready to keep on the tile as `slots` (None when every slot says nothing).
pub fn tile_layout_of(sub: &Value) -> Option<Value> {
    sub.get(KEY).and_then(|t| t.get(active_id(sub))).filter(|l| l.as_object().is_some_and(|m| !m.is_empty())).cloned()
}

/// A tile's saved `slots` as the `tileSlots` of the document it opens in.
pub fn tile_slots_for_doc(tile: &Value) -> Option<Value> {
    let l = tile.get("slots").filter(|l| l.as_object().is_some_and(|m| !m.is_empty()))?;
    let mut m = Map::new();
    m.insert(crate::boards::FIRST_ID.to_string(), l.clone());
    Some(Value::Object(m))
}

/// Saves new picks in the open document (the tile, while one is open), as one undo step with this label. False (and no step) when
/// nothing would change.
pub fn put(store: &mut Store, label: &str, to: Option<Value>) -> bool {
    if same(&to, store.doc()) {
        return false;
    }
    store.update(
        label,
        |d| {
            d.put_key(&[], KEY, to);
        },
        UpdateOpts::default(),
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc() -> Value {
        json!({"artboards": [{"id": "a", "name": "Bench upper"}, {"id": "b", "name": "Bench middle", "content": {"width": 8, "height": 8}}, {"id": "c", "name": "Bench lower", "content": {"width": 8, "height": 8}}], "activeArtboard": "a"})
    }

    fn with(mut d: Value, tile_slots: Option<Value>) -> Value {
        match tile_slots {
            Some(v) => d[KEY] = v,
            None => {
                d.as_object_mut().unwrap().remove(KEY);
            }
        }
        d
    }

    #[test]
    fn slots_are_numbered_like_the_nine_squares() {
        assert_eq!(offset(1), Some((-1, -1)));
        assert_eq!(offset(2), Some((0, -1)));
        assert_eq!(offset(4), Some((-1, 0)));
        assert_eq!(offset(6), Some((1, 0)));
        assert_eq!(offset(9), Some((1, 1)));
        assert_eq!(offset(5), None);
        assert_eq!(offset(0), None);
        assert_eq!(offset(10), None);
        for n in NUMBERS {
            let (dx, dy) = offset(n).unwrap();
            assert_eq!(number_at(dx, dy), Some(n));
        }
        assert_eq!(number_at(0, 0), None);
        assert_eq!(number_at(2, 0), None);
    }

    #[test]
    fn a_point_belongs_to_the_slot_it_lies_in() {
        assert_eq!(slot_of_point(10.0, 10.0, 32.0, 32.0), None);
        assert_eq!(slot_of_point(-1.0, -1.0, 32.0, 32.0), Some(1));
        assert_eq!(slot_of_point(40.0, 10.0, 32.0, 32.0), Some(6));
        assert_eq!(slot_of_point(10.0, 70.0, 32.0, 32.0), None);
        assert_eq!(slot_of_point(10.0, 40.0, 32.0, 32.0), Some(8));
        assert_eq!(slot_of_point(f64::NAN, 1.0, 32.0, 32.0), None);
        assert_eq!(slot_of_point(1.0, 1.0, 0.0, 32.0), None);
    }

    #[test]
    fn a_drawing_with_no_picks_shows_itself_everywhere() {
        let d = doc();
        assert!(!has_layout(&d));
        assert!(layout_of(&d).iter().all(Slot::is_plain));
    }

    #[test]
    fn picking_a_board_saves_it_for_the_open_board_only() {
        let d = doc();
        let v = after_pick(&d, 2, Some("b")).unwrap();
        assert_eq!(v, json!({"a": {"2": {"board": "b"}}}));
        let d = with(d, Some(v));
        assert_eq!(layout_of(&d)[1].board.as_deref(), Some("b"));
        assert!(layout_of(&d)[0].is_plain());
        assert!(has_layout(&d));
        assert_eq!(slot_name(&d, &layout_of(&d)[1]), "Bench middle");
        assert_eq!(slot_name(&d, &layout_of(&d)[0]), "Same as this one");
    }

    #[test]
    fn picking_this_board_or_none_puts_the_slot_back() {
        let d = with(doc(), after_pick(&doc(), 2, Some("b")));
        assert_eq!(after_pick(&d, 2, None), None);
        assert_eq!(after_pick(&d, 2, Some("a")), None);
    }

    #[test]
    fn flips_are_kept_when_another_board_is_picked_and_dropped_with_the_last_pick() {
        let mut d = doc();
        d = with(d.clone(), after_flip(&d, 4, true));
        assert_eq!(d[KEY], json!({"a": {"4": {"flipX": true}}}));
        d = with(d.clone(), after_pick(&d, 4, Some("c")));
        assert_eq!(d[KEY], json!({"a": {"4": {"board": "c", "flipX": true}}}));
        d = with(d.clone(), after_flip(&d, 4, false));
        assert_eq!(d[KEY], json!({"a": {"4": {"board": "c", "flipX": true, "flipY": true}}}));
        d = with(d.clone(), after_flip(&d, 4, true));
        d = with(d.clone(), after_flip(&d, 4, false));
        d = with(d.clone(), after_pick(&d, 4, None));
        assert!(d.get(KEY).is_none());
    }

    #[test]
    fn a_pick_of_a_board_that_is_gone_shows_this_one() {
        let d = with(doc(), Some(json!({"a": {"3": {"board": "nope", "flipY": true}}})));
        let l = layout_of(&d);
        assert_eq!(l[2], Slot { board: None, flip_x: false, flip_y: true });
        // The saved text still says what it said, until someone changes it.
        assert_eq!(saved_layout(&d, "a")[2].board.as_deref(), Some("nope"));
    }

    #[test]
    fn the_middle_slot_cannot_be_set() {
        let d = doc();
        assert_eq!(after_pick(&d, 5, Some("b")), None);
        let d = with(d.clone(), Some(json!({"a": {"5": {"board": "b"}}})));
        assert!(layout_of(&d)[4].is_plain());
    }

    #[test]
    fn another_boards_layout_is_kept_apart() {
        let d = with(doc(), Some(json!({"b": {"1": {"board": "c"}}})));
        let v = after_pick(&d, 2, Some("c")).unwrap();
        assert_eq!(v, json!({"b": {"1": {"board": "c"}}, "a": {"2": {"board": "c"}}}));
        assert!(layout_of(&d)[0].is_plain());
    }

    #[test]
    fn reset_clears_the_open_boards_picks_and_leaves_the_rest() {
        let d = with(doc(), Some(json!({"a": {"1": {"board": "b"}}, "b": {"1": {"board": "c"}}})));
        assert_eq!(after_reset(&d), Some(json!({"b": {"1": {"board": "c"}}})));
        let d = with(doc(), Some(json!({"a": {"1": {"board": "b"}}})));
        assert_eq!(after_reset(&d), None);
    }

    #[test]
    fn sharing_gives_every_board_the_layout_and_a_board_never_shows_itself_by_name() {
        let d = with(doc(), after_pick(&doc(), 2, Some("b")));
        let v = after_share(&d).unwrap();
        // "a" shows "b" above; "b" has "b" there, which is itself, so it shows itself; "c" shows "b".
        assert_eq!(v, json!({"a": {"2": {"board": "b"}}, "c": {"2": {"board": "b"}}}));
    }

    #[test]
    fn boards_that_are_gone_are_dropped_when_the_picks_are_next_saved() {
        let d = with(doc(), Some(json!({"zzz": {"1": {"board": "b"}}, "b": {"1": {"board": "c"}}})));
        assert_eq!(after_pick(&d, 2, Some("c")), Some(json!({"b": {"1": {"board": "c"}}, "a": {"2": {"board": "c"}}})));
    }

    #[test]
    fn a_document_without_artboards_can_still_flip_its_copies() {
        let d = json!({"width": 8, "height": 8});
        let v = after_flip(&d, 6, true).unwrap();
        assert_eq!(v, json!({"artboard-1": {"6": {"flipX": true}}}));
        let d = with(d, Some(v));
        assert!(layout_of(&d)[5].flip_x);
        assert!(!same(&after_reset(&d), &d));
    }

    #[test]
    fn odd_saved_text_reads_as_plain() {
        let d = with(doc(), Some(json!({"a": {"2": 7, "3": {"board": 4, "flipX": "yes"}, "x": {}}})));
        assert!(layout_of(&d).iter().all(Slot::is_plain));
    }
}
