//! Artboards as the canvas sees them: where each board sits on the pasteboard, a board as a document of its own to draw, the view that
//! shows every board at once, and the boards the onion skin ghosts (`src/artboards/model.ts`, `ops.ts`, `Underlay.tsx` and `fit.ts` as
//! far as drawing goes; making, switching and arranging boards is the Artboards panel's). Pure functions on the plain document.

use super::view::{fit_rect_view, View};
use fl_doc::symbols::root_doc;
use serde_json::Value;

/// Room kept above the boards for their names, in screen points.
pub const NAME_ROOM: f64 = 28.0;

fn num(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

fn id_of(v: &Value) -> &str {
    v.get("id").and_then(Value::as_str).unwrap_or("")
}

/// One artboard's box on the pasteboard.
#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub id: String,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// A linked copy of another board (`variationOf`).
    pub variation: bool,
    pub open: bool,
}

/// True when the document has more than one artboard (`hasArtboards`).
pub fn has_artboards(doc: &Value) -> bool {
    doc.get("artboards").and_then(Value::as_array).is_some_and(|a| a.len() > 1)
}

/// The id of the open artboard: the one named, or the first.
pub fn active_id(doc: &Value) -> Option<&str> {
    let list = doc.get("artboards")?.as_array()?;
    doc.get("activeArtboard").and_then(Value::as_str).filter(|id| list.iter().any(|a| id_of(a) == *id)).or_else(|| list.first().map(id_of))
}

/// Every artboard's box. The open one has no content aside, so its size is the document's own.
pub fn boards(doc: &Value) -> Vec<Board> {
    let root = root_doc(doc);
    let open = active_id(&root).map(str::to_string);
    root.get("artboards").and_then(Value::as_array).into_iter().flatten().map(|a| {
        let (w, h) = match a.get("content") {
            Some(c) if !c.is_null() => (num(c, "width"), num(c, "height")),
            _ => (num(&root, "width"), num(&root, "height")),
        };
        Board { id: id_of(a).to_string(), name: a.get("name").and_then(Value::as_str).unwrap_or("").to_string(), x: num(a, "x"), y: num(a, "y"), w, h, variation: a.get("variationOf").is_some_and(|v| !v.is_null()), open: Some(id_of(a)) == open.as_deref() }
    }).collect()
}

/// How wide each board's name may be on screen, given the boards' boxes there and how high a name stands: up to the next board on its
/// right whose picture or own name is level with it. Infinite with nothing in the way.
pub fn name_rooms(boxes: &[egui::Rect], high: f32) -> Vec<f32> {
    const GAP: f32 = 6.0;
    boxes.iter().map(|b| {
        let level = |o: &&egui::Rect| o.left() > b.left() + 0.5 && o.top() - high < b.top() && o.bottom() > b.top() - high;
        boxes.iter().filter(level).map(|o| o.left() - b.left() - GAP).fold(f32::INFINITY, f32::min).max(0.0)
    }).collect()
}

/// The box round every board, on the pasteboard.
pub fn all_bounds(list: &[Board]) -> (f64, f64, f64, f64) {
    let x0 = list.iter().map(|b| b.x).fold(f64::INFINITY, f64::min);
    let y0 = list.iter().map(|b| b.y).fold(f64::INFINITY, f64::min);
    let x1 = list.iter().map(|b| b.x + b.w).fold(f64::NEG_INFINITY, f64::max);
    let y1 = list.iter().map(|b| b.y + b.h).fold(f64::NEG_INFINITY, f64::max);
    (x0, y0, x1 - x0, y1 - y0)
}

/// The box round every board, measured from the open board's corner (what the view for all boards fits). None with one board.
pub fn all_boards_rect(doc: &Value) -> Option<super::view::Rect> {
    if !has_artboards(doc) {
        return None;
    }
    let list = boards(doc);
    let open = list.iter().find(|b| b.open)?;
    let (x, y, w, h) = all_bounds(&list);
    Some(super::view::Rect { x: x - open.x, y: y - open.y, w, h })
}

/// The view that shows every board at once, centred with margins and room for the names. None with only one board (`allBoardsView`).
#[allow(dead_code)]
pub fn all_boards_view(doc: &Value, vw: f64, vh: f64) -> Option<View> {
    all_boards_rect(doc).map(|r| fit_rect_view(&r, vw, vh, 48.0, NAME_ROOM))
}

/// One board as a document of its own: its size, layers and timeline, with the shared palette, symbols and tiles (`artboardDoc`, for
/// drawing; the drawings stay as they are rather than being cut down to the ones used). Not the open board: that is the document.
pub fn board_doc(doc: &Value, id: &str) -> Value {
    let root = root_doc(doc).into_owned();
    let Value::Object(mut out): Value = root.clone() else { return root };
    let board = root.get("artboards").and_then(Value::as_array).and_then(|l| l.iter().find(|a| id_of(a) == id));
    out.shift_remove("artboards");
    out.shift_remove("activeArtboard");
    out.shift_remove("editing");
    if let Some(Value::Object(c)) = board.and_then(|a| a.get("content")) {
        fl_format::variations::put_content(&mut out, c);
        // Shared layers: the stack stays the document's, only what is drawn on it is this board's.
        if root.get("sharedLayers").is_some_and(|v| !v.is_null() && v != &Value::Bool(false)) || c.get("cels").is_some() {
            let stack: Vec<Value> = root.get("layers").and_then(Value::as_array).cloned().unwrap_or_default();
            out.insert("layers".into(), Value::Array(fl_doc::shared_layers::layers_with_cels(&stack, c.get("cels"))));
        }
    }
    Value::Object(out)
}

/// A shot of `sw` x `sh` fitted whole into a picture of `W` x `H`, centred: its scale and where it starts (`fitPlacement`, bars).
pub fn fit_bars(sw: f64, sh: f64, pw: f64, ph: f64) -> (f64, f64, f64) {
    let k = (pw / sw).min(ph / sh);
    (k, (pw - sw * k) / 2.0, (ph - sh * k) / 2.0)
}

/// A board the onion skin ghosts.
#[derive(Clone, Debug, PartialEq)]
pub struct OnionBoard {
    pub id: String,
    pub before: bool,
    /// How many boards away (1 is the next one).
    pub dist: f64,
    /// Which frame of that board to show: its last for a board before, its first for one after.
    pub frame: f64,
    /// The matrix that fits that board's picture into the open one.
    pub fit: [f64; 6],
}

/// The boards to ghost round the open one, furthest first (`onionBoards`). Variations are skipped: a variation stands in for the board
/// it came from.
pub fn onion_boards(doc: &Value, before: f64, after: f64, on: bool) -> Vec<OnionBoard> {
    let editing = doc.get("editing").and_then(Value::as_array).is_some_and(|e| !e.is_empty());
    if !on || editing || !has_artboards(doc) {
        return Vec::new();
    }
    let root = root_doc(doc);
    let all = boards(&root);
    let list: Vec<&Board> = all.iter().filter(|b| !b.variation).collect();
    let Some(open) = all.iter().find(|b| b.open) else { return Vec::new() };
    let anchor = root.get("artboards").and_then(Value::as_array).and_then(|l| l.iter().find(|a| id_of(a) == open.id)).and_then(|a| a.get("variationOf")).and_then(Value::as_str).unwrap_or(&open.id).to_string();
    let Some(cur) = list.iter().position(|b| b.id == anchor) else { return Vec::new() };
    let (pw, ph) = (num(&root, "width"), num(&root, "height"));
    let mut out = Vec::new();
    let mut add = |at: Option<&&Board>, is_before: bool, dist: f64| {
        let Some(b) = at else { return };
        let c = board_doc(&root, &b.id);
        let length = num(&c, "length");
        let (k, x, y) = fit_bars(b.w, b.h, pw, ph);
        out.push(OnionBoard { id: b.id.clone(), before: is_before, dist, frame: if is_before { (length - 1.0).max(0.0) } else { 0.0 }, fit: [k, 0.0, 0.0, k, x, y] });
    };
    for k in 1..=(before as i64) {
        add(cur.checked_sub(k as usize).and_then(|i| list.get(i)), true, k as f64);
    }
    for k in 1..=(after as i64) {
        add(list.get(cur + k as usize), false, k as f64);
    }
    out.sort_by(|a, b| b.dist.partial_cmp(&a.dist).unwrap_or(std::cmp::Ordering::Equal));
    out
}

impl super::CanvasView {
    /// Fits again after tile mode or the artboards changed what "the whole picture" is, when the view is following the window.
    pub fn refit_if_following(&mut self, store: &mut fl_doc::store::Store) {
        if self.ctl.is_auto_fit() {
            self.pull_view(store);
            let doc = Self::doc_size(store);
            self.ctl.fit(true, &doc);
            self.push_view(store);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc() -> Value {
        json!({"width": 200, "height": 100, "length": 8, "layers": [], "drawings": {}, "activeArtboard": "b", "artboards": [
            {"id": "a", "name": "One", "x": -300, "y": 0, "content": {"width": 100, "height": 100, "length": 4, "layers": [], "clips": [], "markers": []}},
            {"id": "b", "name": "Two", "x": 0, "y": 0},
            {"id": "c", "name": "Three", "x": 300, "y": 0, "content": {"width": 400, "height": 200, "length": 12, "layers": [], "clips": [], "markers": []}},
            {"id": "d", "name": "Two, pink", "x": 0, "y": 200, "variationOf": "b", "content": {"width": 200, "height": 100, "length": 8, "layers": []}}]})
    }

    #[test]
    fn boards_sit_where_the_document_says_with_the_open_ones_size_from_the_document() {
        let list = boards(&doc());
        assert_eq!(list.len(), 4);
        assert!(list[1].open && (list[1].w, list[1].h) == (200.0, 100.0));
        assert_eq!((list[2].w, list[2].h), (400.0, 200.0));
        assert!(list[3].variation);
        assert_eq!(all_bounds(&list), (-300.0, 0.0, 1000.0, 300.0));
        assert!(has_artboards(&doc()) && !has_artboards(&json!({"artboards": [{"id": "x"}]})));
    }

    #[test]
    fn the_view_for_all_boards_holds_them_all() {
        let v = all_boards_view(&doc(), 1000.0, 600.0).unwrap();
        // The pasteboard is 1000 wide in a window 1000 wide with 48 margin each side, so it is zoomed out.
        assert!(v.zoom < 1.0 && v.zoom > 0.5, "{}", v.zoom);
        // Its left edge (-300 from the open board) is on screen.
        assert!(v.pan_x - 300.0 * v.zoom > 0.0);
        assert!(all_boards_view(&json!({"width": 1, "height": 1}), 10.0, 10.0).is_none());
    }

    #[test]
    fn a_board_is_a_document_of_its_own() {
        let c = board_doc(&doc(), "c");
        assert_eq!((c["width"].as_f64(), c["height"].as_f64(), c["length"].as_f64()), (Some(400.0), Some(200.0), Some(12.0)));
        assert!(c.get("artboards").is_none() && c.get("activeArtboard").is_none());
        let b = board_doc(&doc(), "b");
        assert_eq!(b["width"].as_f64(), Some(200.0));
    }

    #[test]
    fn the_onion_skin_ghosts_the_boards_either_side_and_skips_variations() {
        // Before: One. After: Three (the variation is skipped, so there is no second board on). Both are one away, so before comes first.
        let out = onion_boards(&doc(), 1.0, 2.0, true);
        let got: Vec<(&str, bool, f64)> = out.iter().map(|o| (o.id.as_str(), o.before, o.dist)).collect();
        assert_eq!(got, vec![("a", true, 1.0), ("c", false, 1.0)]);
        // A board before shows its last frame, one after its first.
        assert_eq!(out.iter().find(|o| o.id == "a").unwrap().frame, 3.0);
        assert_eq!(out.iter().find(|o| o.id == "c").unwrap().frame, 0.0);
        assert!(onion_boards(&doc(), 1.0, 2.0, false).is_empty());
    }

    #[test]
    fn bars_fit_a_shot_whole_and_centred() {
        assert_eq!(fit_bars(100.0, 100.0, 200.0, 100.0), (1.0, 50.0, 0.0));
        assert_eq!(fit_bars(400.0, 200.0, 200.0, 100.0), (0.5, 0.0, 0.0));
    }
}
