//! Starting a font: one artboard for each character, all on one shared stack of layers, so ninety-five letters don't mean ninety-five sets of
//! layers to look after.

use crate::chars::{self, name_of};
use crate::info::FontInfo;
use fl_doc::boards::{add_artboard, arrange_artboards, boxes, ensure_artboards, gap_for, next_spot, NewBoard};
use fl_doc::jv::f;
use serde_json::{json, Value};

/// Artboards in a row: printable ASCII makes six rows of sixteen, the order of every character chart.
pub const COLUMNS: usize = 16;

/// Room between rows: enough for each letter's name to sit above its artboard with every letter in view, and not over the letter before.
fn row_gap(w: f64, h: f64) -> f64 {
    gap_for(w).max((h * 0.45).round())
}

/// Turns a drawing with one artboard into a font with one for each of these characters, in this order. The artboard it has becomes the first.
pub fn make_font(doc: &mut Value, list: &[char]) {
    ensure_artboards(doc);
    let Some(first) = list.first() else { return };
    doc["artboards"][0]["name"] = json!(name_of(*first));
    doc["sharedLayers"] = json!(true);
    // Each artboard is a picture of its own, not a frame of an animation.
    doc["sprite"] = json!({"way": "sheet"});
    for c in &list[1..] {
        add_artboard(doc, &NewBoard { name: Some(name_of(*c)), ..Default::default() });
    }
    arrange_artboards(doc, COLUMNS);
    let (w, h) = (f(doc, "width"), f(doc, "height"));
    let top = f(&doc["artboards"][0], "y");
    for (i, a) in doc["artboards"].as_array_mut().into_iter().flatten().enumerate() {
        a["y"] = json!(top + (i / COLUMNS) as f64 * (h + row_gap(w, h)));
    }
    let height = crate::glyphs::board_pixels(doc).1 as i32;
    FontInfo::for_height(height).write(doc);
}

/// Adds artboards for the characters that don't have one yet, in rows under the rest. Returns how many, and the first one's id.
pub fn add_characters(doc: &mut Value, list: impl IntoIterator<Item = char>) -> (usize, Option<String>) {
    let mut have: std::collections::HashSet<char> = crate::glyphs::boards(doc).into_iter().filter_map(|b| b.ch).collect();
    let new: Vec<char> = list.into_iter().filter(|c| !c.is_control() && have.insert(*c)).collect();
    if new.is_empty() {
        return (0, None);
    }
    let (w, h) = (f(doc, "width"), f(doc, "height"));
    let gap = gap_for(w);
    let all = boxes(doc);
    let left = all.iter().map(|b| b.x).fold(f64::INFINITY, f64::min);
    let bottom = all.iter().map(|b| b.y + b.h).fold(f64::NEG_INFINITY, f64::max);
    let (left, top) = if all.is_empty() { next_spot(doc, w) } else { (left, bottom + row_gap(w, h)) };
    let mut first = None;
    for (i, c) in new.iter().enumerate() {
        let (col, row) = ((i % COLUMNS) as f64, (i / COLUMNS) as f64);
        let id = add_artboard(doc, &NewBoard { name: Some(chars::name_of(*c)), x: Some(left + col * (w + gap)), y: Some(top + row * (h + row_gap(w, h))), ..Default::default() });
        first.get_or_insert(id);
    }
    (new.len(), first)
}
