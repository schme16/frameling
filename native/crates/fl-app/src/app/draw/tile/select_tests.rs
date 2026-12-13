//! The Select tool on a tilemap layer, run through `Draw`: picking with boxes, carrying, nudging, cut, copy, paste, sending to another
//! layer, and the question when tiles would be covered. Each change is one undo step.

use super::super::clip::ToolCmd;
use super::super::*;
use super::select::TileCmd;
use fl_doc::choices::{Answer, ChoiceDef};
use fl_doc::owners::Owners;
use fl_doc::tiles::model::cells_of;
use fl_pen::buttons::PointerType;
use serde_json::json;

const A: &str = "a";
const B: &str = "b";

/// Two tile layers on a stage of 4 x 2 cells of 16 pixels. Layer a holds tiles 1 and 2 on its top row, and tile 3 below the first.
fn level(b_cells: Option<Vec<u32>>) -> Value {
    let mut layers = vec![json!({"id": "a", "name": "Tiles", "kind": "tilemap", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "ca", "start": 0, "length": 4, "drawingId": "da"}]})];
    let mut drawings = json!({"da": {"id": "da", "kind": "tilemap", "columns": 4, "rows": 2, "cells": [1, 2, 0, 0, 3, 0, 0, 0]}});
    let mut b = json!({"id": "b", "name": "Tiles 2", "kind": "tilemap", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []});
    if let Some(c) = b_cells {
        b["cels"] = json!([{"id": "cb", "start": 0, "length": 4, "drawingId": "db"}]);
        drawings["db"] = json!({"id": "db", "kind": "tilemap", "columns": 4, "rows": 2, "cells": c});
    }
    layers.push(b);
    json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 64, "height": 32, "fps": 12, "length": 4, "background": "#ffffff",
        "tileset": {"tileWidth": 16, "tileHeight": 16, "tiles": []}, "layers": layers, "drawings": drawings, "clips": [], "markers": [], "swatches": []})
}

struct Run {
    store: Store,
    draw: Draw,
    choices: Choices,
    pen: PenSettings,
    hints: Vec<String>,
}

fn answering(value: &'static str) -> fl_doc::choices::Asker {
    std::rc::Rc::new(move |_def: &fl_doc::choices::ChoiceDef, reply: fl_doc::choices::Reply| reply(Some(Answer { value: value.to_string(), remember: false })))
}

impl Run {
    fn new(doc: &Value) -> Run {
        let mut store = Store::new(doc.clone());
        store.clock = Box::new(|| 1_000_000.0);
        store.set_ui(UiPatch { active_layer_id: Some(Some(A.into())), tool: Some("tile-select".into()), ..Default::default() });
        let choices = Choices::new(Owners::new(), None);
        let mut draw = Draw::new();
        draw.snap.snap_draw = false;
        Run { store, draw, choices, pen: PenSettings::default(), hints: Vec::new() }
    }

    fn cx(&mut self) -> (Cx<'_>, &mut Draw) {
        (Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom: 1.0, camera: false }, &mut self.draw)
    }

    fn settle(&mut self) {
        let (mut cx, draw) = self.cx();
        draw.frame(&mut cx);
        self.hints.append(&mut self.draw.hints);
    }

    /// A drag in cell coordinates (column, row of the middle of each cell).
    fn drag(&mut self, from: (i64, i64), to: (i64, i64), shift: bool, alt: bool, ctrl: bool) {
        let p = |c: (i64, i64)| ToolPointer {
            x: c.0 as f64 * 16.0 + 8.0,
            y: c.1 as f64 * 16.0 + 8.0,
            pressure: 0.5,
            has_pressure: false,
            shift,
            alt,
            modifier: ctrl,
            button: 0,
            pointer_type: PointerType::Mouse,
            time: 0.0,
            tilt_x: None,
            tilt_y: None,
            twist: None,
        };
        let t = Tool::of("tile-select").unwrap();
        let (mut cx, draw) = self.cx();
        draw.down(t, &p(from), &mut cx);
        draw.move_to(&p(to), &mut cx);
        draw.up(&p(to), &mut cx);
        self.hints.append(&mut self.draw.hints);
        self.settle();
    }

    fn cmd(&mut self, c: ToolCmd) {
        let (mut cx, draw) = self.cx();
        draw.run_cmd(c, &mut cx);
        self.hints.append(&mut self.draw.hints);
        self.settle();
    }

    fn cells(&self, layer: &str) -> Vec<u32> {
        let doc = self.store.doc();
        let l = fl_doc::doc::find_layer(doc, Some(layer)).unwrap();
        let Some(id) = list(l, "cels").first().and_then(|c| s(c, "drawingId")) else { return vec![0; 8] };
        cells_of(&doc["drawings"][id])
    }

    fn picked(&self) -> Vec<(i64, i64)> {
        self.draw.tile.sel.picked.0.iter().copied().collect()
    }

    fn undo_label(&self) -> Option<String> {
        self.store.undo_label().map(String::from)
    }
}

#[test]
fn boxes_pick_cells_and_shift_and_alt_add_and_take() {
    let mut r = Run::new(&level(None));
    r.drag((0, 0), (1, 1), false, false, false);
    assert_eq!(r.picked(), vec![(0, 0), (0, 1), (1, 0), (1, 1)]);
    // Shift adds a separate patch.
    r.drag((3, 0), (3, 1), true, false, false);
    assert_eq!(r.picked().len(), 6);
    // Alt takes cells away when the drag starts off the pick, and Ctrl always does.
    r.drag((2, 0), (1, 1), false, true, false);
    assert_eq!(r.picked().len(), 4);
    r.drag((3, 1), (3, 1), false, false, true);
    assert_eq!(r.picked(), vec![(0, 0), (0, 1), (3, 0)]);
    // A plain box starts again; a click off the map lets go.
    r.drag((2, 0), (2, 0), false, false, false);
    assert_eq!(r.picked(), vec![(2, 0)]);
    r.drag((9, 9), (9, 9), false, false, false);
    assert!(r.picked().is_empty());
    assert!(r.store.undo_label().is_none(), "picking is not an edit");
}

#[test]
fn dragging_picked_cells_carries_the_tiles_as_one_step() {
    let mut r = Run::new(&level(None));
    r.drag((0, 0), (1, 0), false, false, false);
    r.drag((0, 0), (2, 1), false, false, false);
    assert_eq!(r.cells(A), vec![0, 0, 0, 0, 3, 0, 1, 2]);
    assert_eq!(r.undo_label().as_deref(), Some("Move tiles"));
    assert_eq!(r.picked(), vec![(2, 1), (3, 1)]);
    r.store.undo();
    assert_eq!(r.cells(A), vec![1, 2, 0, 0, 3, 0, 0, 0]);
}

#[test]
fn alt_drag_carries_a_copy_and_leaves_the_tiles_behind() {
    let mut r = Run::new(&level(None));
    r.drag((0, 0), (1, 0), false, false, false);
    r.drag((0, 0), (2, 1), false, true, false);
    assert_eq!(r.cells(A), vec![1, 2, 0, 0, 3, 0, 1, 2]);
    assert_eq!(r.undo_label().as_deref(), Some("Copy tiles"));
}

#[test]
fn a_drag_stops_at_the_edge_of_the_map() {
    let mut r = Run::new(&level(None));
    r.drag((0, 0), (1, 0), false, false, false);
    r.drag((0, 0), (3, 0), false, false, false);
    assert_eq!(r.cells(A)[..4], [0, 0, 1, 2], "the pair stops against the right edge");
}

#[test]
fn arrow_keys_nudge_by_a_cell_and_shift_arrows_by_ten_up_to_the_edge() {
    let mut r = Run::new(&level(None));
    r.drag((0, 0), (1, 0), false, false, false);
    r.cmd(ToolCmd::Nudge { dx: 1.0, dy: 0.0 });
    assert_eq!(r.cells(A)[..4], [0, 1, 2, 0]);
    assert_eq!(r.picked(), vec![(1, 0), (2, 0)]);
    r.cmd(ToolCmd::Nudge { dx: 10.0, dy: 0.0 });
    assert_eq!(r.cells(A)[..4], [0, 0, 1, 2], "ten cells goes as far as the map allows");
    r.cmd(ToolCmd::Nudge { dx: 1.0, dy: 0.0 });
    assert!(r.hints.last().is_some_and(|h| h.contains("edge of the map")));
    r.cmd(ToolCmd::Nudge { dx: 0.0, dy: 1.0 });
    assert_eq!(r.cells(A), vec![0, 0, 0, 0, 3, 0, 1, 2]);
    assert_eq!(r.undo_label().as_deref(), Some("Move tiles"));
}

#[test]
fn delete_empties_the_picked_cells_and_escape_lets_go() {
    let mut r = Run::new(&level(None));
    r.drag((0, 0), (0, 1), false, false, false);
    r.cmd(ToolCmd::Delete);
    assert_eq!(r.cells(A), vec![0, 2, 0, 0, 0, 0, 0, 0]);
    assert_eq!(r.undo_label().as_deref(), Some("Clear tiles"));
    r.cmd(ToolCmd::SelectNone);
    assert!(r.picked().is_empty());
}

#[test]
fn a_move_onto_other_tiles_asks_and_cancel_changes_nothing() {
    let mut r = Run::new(&level(None));
    // Tile 1 carried onto tile 2's cell. With nobody to ask, it is a cancel.
    r.drag((0, 0), (0, 0), false, false, false);
    r.cmd(ToolCmd::Nudge { dx: 1.0, dy: 0.0 });
    assert_eq!(r.cells(A), vec![1, 2, 0, 0, 3, 0, 0, 0]);
    assert!(r.hints.iter().any(|h| h == "Nothing was changed."));
    // Asked, and answered Cancel.
    r.hints.clear();
    r.choices.set_asker(Some(answering("cancel")));
    r.cmd(ToolCmd::Nudge { dx: 1.0, dy: 0.0 });
    assert_eq!(r.cells(A), vec![1, 2, 0, 0, 3, 0, 0, 0]);
    assert!(r.store.undo_label().is_none());
}

#[test]
fn replace_covers_the_tile_and_keep_leaves_it_with_the_mover_staying_put() {
    let mut r = Run::new(&level(None));
    r.choices.set_asker(Some(answering("replace")));
    r.drag((0, 0), (0, 0), false, false, false);
    r.cmd(ToolCmd::Nudge { dx: 1.0, dy: 0.0 });
    assert_eq!(r.cells(A), vec![0, 1, 0, 0, 3, 0, 0, 0]);
    assert_eq!(r.undo_label().as_deref(), Some("Move tiles"));
    r.store.undo();

    let mut k = Run::new(&level(None));
    k.choices.set_asker(Some(answering("keep")));
    k.drag((0, 0), (0, 0), false, false, false);
    k.cmd(ToolCmd::Nudge { dx: 1.0, dy: 0.0 });
    assert_eq!(k.cells(A), vec![1, 2, 0, 0, 3, 0, 0, 0], "tile 2 stays, so tile 1 stays too");
    assert!(k.store.undo_label().is_none(), "nothing to undo when nothing moved");
}

#[test]
fn copy_then_paste_on_the_same_layer_steps_down_and_across() {
    let mut r = Run::new(&level(None));
    r.drag((0, 0), (1, 0), false, false, false);
    r.cmd(ToolCmd::Copy);
    assert!(r.draw.tile.sel.clip.is_some());
    r.cmd(ToolCmd::Paste);
    assert_eq!(r.cells(A), vec![1, 2, 0, 0, 3, 1, 2, 0]);
    assert_eq!(r.undo_label().as_deref(), Some("Paste tiles"));
    assert_eq!(r.picked(), vec![(1, 1), (2, 1)]);
}

#[test]
fn cut_takes_the_tiles_away_and_paste_on_another_layer_lands_in_the_same_cells() {
    let mut r = Run::new(&level(None));
    r.drag((0, 0), (1, 0), false, false, false);
    r.cmd(ToolCmd::Cut);
    assert_eq!(r.cells(A), vec![0, 0, 0, 0, 3, 0, 0, 0]);
    assert_eq!(r.undo_label().as_deref(), Some("Cut tiles"));
    r.store.set_ui(UiPatch { active_layer_id: Some(Some(B.into())), ..Default::default() });
    r.cmd(ToolCmd::Paste);
    assert_eq!(r.cells(B), vec![1, 2, 0, 0, 0, 0, 0, 0]);
    assert_eq!(r.undo_label().as_deref(), Some("Paste tiles"));
    assert_eq!(r.picked(), vec![(0, 0), (1, 0)]);
}

#[test]
fn paste_on_another_layer_asks_when_it_would_cover() {
    let mut r = Run::new(&level(Some(vec![9, 0, 0, 0, 0, 0, 0, 0])));
    r.drag((0, 0), (1, 0), false, false, false);
    r.cmd(ToolCmd::Copy);
    r.store.set_ui(UiPatch { active_layer_id: Some(Some(B.into())), ..Default::default() });
    r.choices.set_asker(Some(answering("keep")));
    r.cmd(ToolCmd::Paste);
    assert_eq!(r.cells(B), vec![9, 2, 0, 0, 0, 0, 0, 0], "keep leaves the 9 and fills the empty cell");
}

#[test]
fn moving_to_another_layer_is_one_undo_step_across_both() {
    let mut r = Run::new(&level(None));
    r.drag((0, 0), (1, 0), false, false, false);
    r.cmd(ToolCmd::Tiles(TileCmd::ToLayer { moving: true }));
    assert_eq!(r.cells(A), vec![0, 0, 0, 0, 3, 0, 0, 0]);
    assert_eq!(r.cells(B), vec![1, 2, 0, 0, 0, 0, 0, 0]);
    assert_eq!(r.store.ui().active_layer_id.as_deref(), Some(A), "you stay on the layer you were on");
    assert_eq!(r.undo_label().as_deref(), Some("Move tiles to Tiles 2"));
    assert!(r.hints.iter().any(|h| h.starts_with("Moved 2 tiles to Tiles 2")));
    r.store.undo();
    assert_eq!(r.cells(A), vec![1, 2, 0, 0, 3, 0, 0, 0]);
    assert_eq!(r.cells(B), vec![0; 8], "the other layer is back to empty in the same step");
}

#[test]
fn copying_to_another_layer_leaves_the_tiles_and_a_cover_is_asked_about() {
    let mut r = Run::new(&level(Some(vec![0, 7, 0, 0, 0, 0, 0, 0])));
    r.choices.set_asker(Some(answering("replace")));
    r.drag((0, 0), (1, 0), false, false, false);
    r.cmd(ToolCmd::Tiles(TileCmd::ToLayer { moving: false }));
    assert_eq!(r.cells(A), vec![1, 2, 0, 0, 3, 0, 0, 0]);
    assert_eq!(r.cells(B), vec![1, 2, 0, 0, 0, 0, 0, 0]);
    assert_eq!(r.undo_label().as_deref(), Some("Copy tiles to Tiles 2"));
}

#[test]
fn tiles_that_would_fall_off_a_smaller_map_are_refused_with_a_reason() {
    let mut doc = level(Some(vec![0; 8]));
    doc["drawings"]["db"]["columns"] = json!(2);
    doc["drawings"]["db"]["rows"] = json!(2);
    doc["drawings"]["db"]["cells"] = json!([0, 0, 0, 0]);
    doc["drawings"]["da"]["cells"] = json!([1, 2, 0, 4, 3, 0, 0, 0]);
    let mut r = Run::new(&doc);
    r.drag((0, 0), (3, 0), false, false, false);
    r.cmd(ToolCmd::Tiles(TileCmd::ToLayer { moving: true }));
    assert_eq!(r.cells(A), vec![1, 2, 0, 4, 3, 0, 0, 0]);
    assert!(r.hints.iter().any(|h| h.contains("fall off the edge")), "{:?}", r.hints);
    assert!(r.store.undo_label().is_none());
}

#[test]
fn with_no_other_tile_layer_it_says_so() {
    let mut doc = level(None);
    doc["layers"].as_array_mut().unwrap().pop();
    let mut r = Run::new(&doc);
    r.drag((0, 0), (1, 0), false, false, false);
    r.cmd(ToolCmd::Tiles(TileCmd::ToLayer { moving: true }));
    assert!(r.hints.iter().any(|h| h.contains("no other tile layer")));
}

#[test]
fn the_pick_lets_go_when_the_layer_or_the_tool_changes() {
    let mut r = Run::new(&level(None));
    r.drag((0, 0), (1, 0), false, false, false);
    assert!(!r.picked().is_empty());
    r.store.set_ui(UiPatch { active_layer_id: Some(Some(B.into())), ..Default::default() });
    r.settle();
    assert!(r.picked().is_empty());
    r.store.set_ui(UiPatch { active_layer_id: Some(Some(A.into())), ..Default::default() });
    r.drag((0, 0), (1, 0), false, false, false);
    r.store.set_ui(UiPatch { tool: Some("tile-brush".into()), ..Default::default() });
    r.settle();
    assert!(r.picked().is_empty());
}

#[test]
fn select_all_on_a_tile_layer_picks_every_cell_and_takes_up_the_tool() {
    let mut r = Run::new(&level(None));
    r.store.set_ui(UiPatch { tool: Some("tile-brush".into()), ..Default::default() });
    r.cmd(ToolCmd::SelectAll);
    assert_eq!(r.picked().len(), 8);
    assert_eq!(r.store.ui().tool, "tile-select");
}

#[test]
fn flips_and_turns_travel_with_the_tiles() {
    use fl_doc::tiles::cells::{make_cell, FLIP_X};
    let flipped = make_cell(5, FLIP_X);
    let mut doc = level(None);
    doc["drawings"]["da"]["cells"] = json!([flipped, 0, 0, 0, 0, 0, 0, 0]);
    let mut r = Run::new(&doc);
    r.drag((0, 0), (0, 0), false, false, false);
    r.cmd(ToolCmd::Nudge { dx: 0.0, dy: 1.0 });
    assert_eq!(r.cells(A)[4], flipped);
}

// ---------------------------------------------------------------- what to do about tiles in the way, without asking

fn asked_counter(value: &'static str, remember: bool) -> (fl_doc::choices::Asker, Rc<std::cell::Cell<u32>>) {
    let n = Rc::new(std::cell::Cell::new(0));
    let seen = n.clone();
    let asker: fl_doc::choices::Asker = Rc::new(move |_def: &fl_doc::choices::ChoiceDef, reply: fl_doc::choices::Reply| {
        seen.set(seen.get() + 1);
        reply(Some(Answer { value: value.to_string(), remember }))
    });
    (asker, n)
}

/// Tile 1 carried onto tile 2's cell, with `asker` ready (whatever it answers if it is ever asked).
fn move_onto_tile(r: &mut Run) {
    r.drag((0, 0), (0, 0), false, false, false);
    r.cmd(ToolCmd::Nudge { dx: 1.0, dy: 0.0 });
}

#[test]
fn a_remembered_replace_puts_tiles_down_without_asking_and_says_so() {
    let mut r = Run::new(&level(None));
    let (asker, asked) = asked_counter("cancel", false);
    r.choices.set_asker(Some(asker));
    r.choices.set_choice("tiles.overwrite", Some("replace"));
    move_onto_tile(&mut r);
    assert_eq!(asked.get(), 0);
    assert_eq!(r.cells(A), vec![0, 1, 0, 0, 3, 0, 0, 0]);
    assert!(r.hints.iter().any(|h| h.starts_with("Replaced 1 tile.") && h.contains("Select tool's options")), "{:?}", r.hints);
    assert_eq!(r.undo_label().as_deref(), Some("Move tiles"));
}

#[test]
fn a_remembered_keep_leaves_the_tiles_there_without_asking() {
    let mut r = Run::new(&level(Some(vec![9, 0, 0, 0, 0, 0, 0, 0])));
    let (asker, asked) = asked_counter("cancel", false);
    r.choices.set_asker(Some(asker));
    r.choices.set_choice("tiles.overwrite", Some("keep"));
    r.drag((0, 0), (1, 0), false, false, false);
    r.cmd(ToolCmd::Copy);
    r.store.set_ui(UiPatch { active_layer_id: Some(Some(B.into())), ..Default::default() });
    r.cmd(ToolCmd::Paste);
    assert_eq!(asked.get(), 0);
    assert_eq!(r.cells(B), vec![9, 2, 0, 0, 0, 0, 0, 0]);
    assert!(r.hints.iter().any(|h| h.starts_with("Kept the 1 tile that was there")), "{:?}", r.hints);
}

#[test]
fn a_drawing_with_its_own_answer_ignores_the_preference() {
    // The preference says replace; this drawing says keep.
    let mut doc = level(None);
    doc["tileOverwrite"] = json!("keep");
    let mut r = Run::new(&doc);
    r.choices.set_choice("tiles.overwrite", Some("replace"));
    move_onto_tile(&mut r);
    assert_eq!(r.cells(A), vec![1, 2, 0, 0, 3, 0, 0, 0], "keep: tile 2 stays, so tile 1 stays too");

    // The preference says keep; this drawing says replace.
    let mut doc = level(None);
    doc["tileOverwrite"] = json!("replace");
    let mut r = Run::new(&doc);
    r.choices.set_choice("tiles.overwrite", Some("keep"));
    move_onto_tile(&mut r);
    assert_eq!(r.cells(A), vec![0, 1, 0, 0, 3, 0, 0, 0]);
}

#[test]
fn a_drawing_that_says_ask_asks_even_when_the_preference_would_not() {
    let mut doc = level(None);
    doc["tileOverwrite"] = json!("ask");
    let mut r = Run::new(&doc);
    let (asker, asked) = asked_counter("cancel", false);
    r.choices.set_asker(Some(asker));
    r.choices.set_choice("tiles.overwrite", Some("replace"));
    move_onto_tile(&mut r);
    assert_eq!(asked.get(), 1);
    assert_eq!(r.cells(A), vec![1, 2, 0, 0, 3, 0, 0, 0]);
}

#[test]
fn an_old_drawing_with_no_preference_asks_as_before() {
    let mut r = Run::new(&level(None));
    let (asker, asked) = asked_counter("replace", false);
    r.choices.set_asker(Some(asker));
    move_onto_tile(&mut r);
    assert_eq!(asked.get(), 1);
    assert_eq!(r.choices.remembered_choice("tiles.overwrite"), None, "not ticked, so nothing is remembered");
}

#[test]
fn ticking_remember_on_the_sheet_keeps_replace_or_keep_for_next_time_but_never_cancel() {
    let mut r = Run::new(&level(None));
    let (asker, asked) = asked_counter("replace", true);
    r.choices.set_asker(Some(asker));
    move_onto_tile(&mut r);
    assert_eq!(asked.get(), 1);
    assert_eq!(r.choices.remembered_choice("tiles.overwrite").as_deref(), Some("replace"));
    // Next time it does not ask.
    r.store.undo();
    move_onto_tile(&mut r);
    assert_eq!(asked.get(), 1);

    let mut c = Run::new(&level(None));
    let (asker, _) = asked_counter("cancel", true);
    c.choices.set_asker(Some(asker));
    move_onto_tile(&mut c);
    assert_eq!(c.choices.remembered_choice("tiles.overwrite"), None);
}

#[test]
fn the_sheet_and_the_preferences_row_agree_and_remembering_starts_unticked() {
    let (_, defs) = crate::app::shell::data::load_catalogue();
    let reg = defs.iter().find(|d| d.id == "tiles.overwrite").expect("registered, so Preferences lists it");
    let asked = super::select::cover_question(3, "Moving");
    let kinds = |d: &ChoiceDef| d.options.iter().map(|o| (o.value.clone(), o.label.clone(), o.once == Some(true))).collect::<Vec<_>>();
    assert_eq!(kinds(reg), kinds(&asked));
    assert_eq!((reg.title.as_str(), reg.category.as_str()), (asked.title.as_str(), asked.category.as_str()));
    assert_eq!((reg.remember_off, asked.remember_off), (Some(true), Some(true)));
    assert_eq!(kinds(&asked)[..2], [("replace".to_string(), "Replace them".to_string(), false), ("keep".to_string(), "Keep what's there".to_string(), false)]);
}

#[test]
fn flip_mirrors_the_picked_block_and_each_tile_as_one_step() {
    use fl_doc::tiles::cells::{make_cell, FLIP_X, FLIP_Y};
    let mut r = Run::new(&level(None));
    // Tiles 1 and 2 on the top row, picked as a box of two cells across.
    r.drag((0, 0), (1, 0), false, false, false);
    r.cmd(ToolCmd::Flip { horizontal: true });
    assert_eq!(r.cells(A)[..4], [make_cell(2, FLIP_X), make_cell(1, FLIP_X), 0, 0]);
    assert_eq!(r.undo_label().as_deref(), Some("Flip tiles across"));
    assert_eq!(r.picked(), vec![(0, 0), (1, 0)], "the pick follows the block");
    r.store.undo();
    assert_eq!(r.cells(A), vec![1, 2, 0, 0, 3, 0, 0, 0]);
    // Up and down: the block of two rows swaps its rows.
    r.cmd(ToolCmd::SelectNone);
    r.drag((0, 0), (0, 1), false, false, false);
    r.cmd(ToolCmd::Flip { horizontal: false });
    assert_eq!(r.cells(A)[0], make_cell(3, FLIP_Y));
    assert_eq!(r.cells(A)[4], make_cell(1, FLIP_Y));
    assert_eq!(r.undo_label().as_deref(), Some("Flip tiles up and down"));
}

#[test]
fn flip_with_nothing_picked_or_only_empty_cells_changes_nothing_and_says_so() {
    let mut r = Run::new(&level(None));
    r.cmd(ToolCmd::Flip { horizontal: true });
    assert!(r.store.undo_label().is_none());
    r.drag((2, 0), (3, 1), false, false, false);
    r.cmd(ToolCmd::Flip { horizontal: true });
    assert!(r.store.undo_label().is_none());
    assert!(r.hints.last().is_some_and(|h| h.contains("only empty ones")));
}

#[test]
fn duplicate_puts_a_copy_a_step_down_and_across_and_picks_it() {
    let mut r = Run::new(&level(None));
    r.drag((0, 0), (0, 0), false, false, false);
    r.cmd(ToolCmd::Duplicate);
    // Tile 1 stays, and a copy lands one cell across and down, where tile 1's row below was empty.
    assert_eq!(r.cells(A), vec![1, 2, 0, 0, 3, 1, 0, 0]);
    assert_eq!(r.picked(), vec![(1, 1)]);
}
