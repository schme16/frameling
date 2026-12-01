//! A read VectorCraft file as Frameling pieces and documents (`src/import/craft/build.ts`): one board is a drawing of its own size, or
//! layers added to the open drawing; several boards are a document with several artboards, laid out as they were.

use super::vectorcraft::{CraftBoard, VectorcraftFile};
use crate::pieces::{MAX_SIDE, Pieces, STILL_LENGTH, Stage, VectorLayerIn, doc_from_pieces, move_shape, vector_pieces};
use fl_doc::boards::FIRST_ID;
use fl_doc::doc::uid;
use fl_format::load::js::n;
use serde_json::{Value, json};

/// The one scale that brings every board under the size limit (1 = as drawn).
pub fn craft_scale(file: &VectorcraftFile) -> f64 {
    let biggest = file.boards.iter().map(|b| b.width.max(b.height)).fold(f64::NEG_INFINITY, f64::max);
    (MAX_SIDE / biggest).min(1.0)
}

struct Scaled {
    name: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    layers: Vec<VectorLayerIn>,
}

fn scaled(b: &CraftBoard, k: f64) -> Scaled {
    if k == 1.0 {
        return Scaled { name: b.name.clone(), x: b.x, y: b.y, width: b.width, height: b.height, layers: b.layers.iter().map(copy_layer).collect() };
    }
    Scaled {
        name: b.name.clone(),
        x: b.x * k,
        y: b.y * k,
        width: fl_geom::js::max(1.0, fl_geom::js::round(b.width * k)),
        height: fl_geom::js::max(1.0, fl_geom::js::round(b.height * k)),
        layers: b.layers.iter().map(|l| VectorLayerIn { shapes: l.shapes.iter().map(|s| move_shape(s, k, 0.0, 0.0)).collect(), ..copy_layer(l) }).collect(),
    }
}

fn copy_layer(l: &VectorLayerIn) -> VectorLayerIn {
    VectorLayerIn { name: l.name.clone(), visible: l.visible, opacity: l.opacity, locked: l.locked, shapes: l.shapes.clone() }
}

/// How many shapes (paths and text) a file brings in, and how many of them are text: the first board's only, or every board's.
pub fn craft_counts(file: &VectorcraftFile, every: bool) -> (usize, usize) {
    let boards = if every { &file.boards[..] } else { &file.boards[..1] };
    let shapes: Vec<&Value> = boards.iter().flat_map(|b| b.layers.iter().flat_map(|l| l.shapes.iter())).collect();
    (shapes.len(), shapes.iter().filter(|s| s["type"] == "text").count())
}

/// The first board as layers for the open drawing (`stage`) or for a drawing of its own (no stage).
pub fn craft_pieces(file: &VectorcraftFile, stage: Option<Stage>, length: f64) -> Pieces {
    let k = if stage.is_some() { 1.0 } else { craft_scale(file) };
    let b = scaled(&file.boards[0], k);
    let mut p = vector_pieces(&b.layers, Stage { width: b.width, height: b.height }, stage, length);
    if !file.swatches.is_empty() {
        p.swatches = Some(file.swatches.clone());
    }
    if k < 1.0 && p.scale.is_none() {
        p.scale = Some(k);
    }
    p
}

/// A document of its own: one board is the drawing, several are artboards in the places they had. Gives the document and the scale.
pub fn craft_doc(file: &VectorcraftFile, name: &str) -> (Value, f64, Pieces) {
    let k = craft_scale(file);
    let first = craft_pieces(file, None, STILL_LENGTH);
    let mut doc = doc_from_pieces(&first, name, None, None);
    if file.boards.len() > 1 {
        let (x0, y0) = (file.boards[0].x * k, file.boards[0].y * k);
        let mut list = vec![json!({"id": FIRST_ID, "name": file.boards[0].name, "x": 0, "y": 0})];
        for raw in &file.boards[1..] {
            let b = scaled(raw, k);
            let p = vector_pieces(&b.layers, Stage { width: b.width, height: b.height }, None, STILL_LENGTH);
            for (id, d) in &p.drawings {
                doc["drawings"][id] = d.clone();
            }
            list.push(json!({
                "id": uid("ab"), "name": b.name, "x": n(fl_geom::js::round(b.x - x0)), "y": n(fl_geom::js::round(b.y - y0)),
                "content": {"width": n(p.width), "height": n(p.height), "background": Value::Null, "length": n(STILL_LENGTH), "fps": doc["fps"], "layers": p.layers, "clips": [], "markers": []},
            }));
        }
        doc["artboards"] = Value::Array(list);
        doc["activeArtboard"] = json!(FIRST_ID);
    }
    (doc, k, first)
}
