//! Doing one thing to several tiles at once: each action is one undo step with the count in its label, the single-tile
//! actions are what one tile gets, and the chosen group follows the set.

use fl_doc::store::Store;
use fl_doc::tiles::model::tiles_of;
use fl_doc::tiles::ops::Tiles;
use serde_json::json;

fn start(n: usize) -> (Tiles, Store, Vec<u32>) {
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 32, "height": 32, "fps": 12, "length": 1, "layers": [], "drawings": {}, "clips": [], "markers": [],
        "tileset": {"tileWidth": 2, "tileHeight": 2, "tiles": []}});
    let (mut t, mut st) = (Tiles::default(), Store::new(doc));
    for _ in 0..n {
        t.new_tile(&mut st, false);
    }
    let keys = t.order(&st);
    (t, st, keys)
}

fn steps(st: &Store) -> usize {
    st.history_list().0.len()
}

fn names(st: &Store) -> Vec<String> {
    tiles_of(st.doc()).iter().map(|x| x["name"].as_str().unwrap_or("").to_string()).collect()
}

#[test]
fn duplicating_several_is_one_step_and_selects_the_copies() {
    let (mut t, mut st, keys) = start(3);
    let before = steps(&st);
    let made = t.duplicate_tiles(&mut st, &keys[..2], None);
    assert_eq!(made.len(), 2);
    assert_eq!(steps(&st), before + 1);
    assert_eq!(st.undo_label(), Some("Duplicate 2 tiles"));
    assert_eq!(tiles_of(&st.doc()).len(), 5);
    // Each copy sits just after its original.
    let order = t.order(&st);
    assert_eq!(order, vec![keys[0], made[0], keys[1], made[1], keys[2]]);
    assert_eq!(t.ui.sel.group(&order), made);
    assert_eq!(t.ui.brush, made[1]);
    st.undo();
    assert_eq!(tiles_of(&st.doc()).len(), 3);
}

#[test]
fn duplicating_flipped_says_which_way() {
    let (mut t, mut st, keys) = start(2);
    t.duplicate_tiles(&mut st, &keys, Some(true));
    assert_eq!(st.undo_label(), Some("Duplicate 2 tiles flipped across"));
    t.duplicate_tiles(&mut st, &keys, Some(false));
    assert_eq!(st.undo_label(), Some("Duplicate 2 tiles flipped up and down"));
    assert_eq!(tiles_of(&st.doc()).len(), 6);
}

#[test]
fn flipping_several_is_one_step() {
    let (mut t, mut st, keys) = start(3);
    let before = steps(&st);
    assert_eq!(t.flip_tiles(&mut st, &keys, false), 3);
    assert_eq!(steps(&st), before + 1);
    assert_eq!(st.undo_label(), Some("Flip 3 tiles up and down"));
    assert_eq!(t.flip_tiles(&mut st, &keys[..2], true), 2);
    assert_eq!(st.undo_label(), Some("Flip 2 tiles across"));
}

#[test]
fn deleting_several_is_one_step_and_says_it_once() {
    let (mut t, mut st, keys) = start(4);
    // Put one of them on a map so there is something to clear.
    st.update("map", |d| {
        d.root()["drawings"]["m"] = json!({"id": "m", "kind": "tilemap", "cells": [keys[0], keys[1], keys[3], 0]});
    }, Default::default());
    let (before, says) = (steps(&st), t.says.len());
    t.ui.sel.set(&keys, &[keys[0], keys[1]], keys[1]);
    assert_eq!(t.delete_tiles(&mut st, &[keys[0], keys[1]]), 2);
    assert_eq!(steps(&st), before + 1);
    assert_eq!(st.undo_label(), Some("Delete 2 tiles"));
    assert_eq!(t.order(&st), vec![keys[2], keys[3]]);
    assert_eq!(t.ui.brush, keys[2], "the brush lands where the first one was");
    assert!(!t.ui.sel.is_group(&t.order(&st)));
    assert_eq!(t.says.len(), says + 1, "one message for the set, not one each");
    assert!(t.says.last().unwrap().contains("2 places"));
    let cells = |st: &Store| st.doc()["drawings"]["m"]["cells"].clone();
    assert_eq!(cells(&st), json!([0, 0, keys[3], 0]));
    st.undo();
    assert_eq!(t.order(&st), keys);
    assert_eq!(cells(&st), json!([keys[0], keys[1], keys[3], 0]));
}

#[test]
fn one_tile_gets_the_single_action() {
    let (mut t, mut st, keys) = start(2);
    t.duplicate_tiles(&mut st, &keys[..1], None);
    assert_eq!(st.undo_label(), Some("Duplicate tile"));
    t.flip_tiles(&mut st, &keys[..1], true);
    assert_eq!(st.undo_label(), Some("Flip tile across"));
    assert_eq!(t.delete_tiles(&mut st, &keys[..1]), 1);
    assert!(st.undo_label().unwrap().starts_with("Delete tile"));
    assert_eq!(t.delete_tiles(&mut st, &[9999]), 0);
}

#[test]
fn keys_that_are_not_there_are_left_out() {
    let (mut t, mut st, keys) = start(3);
    let made = t.duplicate_tiles(&mut st, &[keys[0], 9999, keys[2]], None);
    assert_eq!(made.len(), 2);
    assert_eq!(st.undo_label(), Some("Duplicate 2 tiles"));
    assert_eq!(names(&st).len(), 5);
}

#[test]
fn the_group_drops_tiles_that_go() {
    let (mut t, mut st, keys) = start(4);
    t.ui.sel.set(&keys, &keys[..3], keys[2]);
    assert_eq!(t.targets(&st), keys[..3].to_vec());
    t.delete_tile(&mut st, keys[0]);
    assert_eq!(t.targets(&st), keys[1..3].to_vec());
    t.delete_tile(&mut st, keys[1]);
    // One left is no group: actions go to the tile you paint with.
    t.ui.brush = keys[3];
    assert_eq!(t.targets(&st), vec![keys[3]]);
}
