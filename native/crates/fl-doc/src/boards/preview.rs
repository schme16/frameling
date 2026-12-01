//! What the Preview plays when a sprite has several boards (`src/pixel/previewBoards.ts`, and `quillFits` in `preview.ts`). Frames on boards play in
//! order as one animation (each board is a frame, or as many frames as its own timeline has); sprites on a sheet play one sprite at a time, with a
//! picker. Plain functions on a document, held to goldens from today's TypeScript (`goldens/pixelrest3/preview-boards.json.gz`).

use super::way::{board_lengths, is_pixel_doc, way_of, Way};
use super::{artboards_of, has_artboards, size_of};
use crate::jv::{list, s_or_empty};
use serde_json::Value;

/// One board: a plain document, the boards played in order, or sprites to choose between.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewKind {
    Plain,
    Boards,
    Sprites,
}

impl PreviewKind {
    pub fn word(self) -> &'static str {
        match self {
            PreviewKind::Plain => "plain",
            PreviewKind::Boards => "boards",
            PreviewKind::Sprites => "sprites",
        }
    }
}

pub fn preview_kind(doc: &Value) -> PreviewKind {
    if !list(doc, "editing").is_empty() || !is_pixel_doc(doc) || !has_artboards(doc) {
        return PreviewKind::Plain;
    }
    match way_of(doc) {
        Way::Boards => PreviewKind::Boards,
        Way::Sheet => PreviewKind::Sprites,
        _ => PreviewKind::Plain,
    }
}

/// A board's place in the one long animation.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardSlot {
    pub id: String,
    pub name: String,
    /// The first frame of this board in the long animation.
    pub start: f64,
    /// How many frames it holds.
    pub length: f64,
}

/// Every board in order, with where it starts in the one long animation.
pub fn board_slots(doc: &Value) -> Vec<BoardSlot> {
    let lengths = board_lengths(doc);
    let mut at = 0.0;
    artboards_of(doc)
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let length = lengths.get(i).copied().unwrap_or(1.0).max(1.0);
            let slot = BoardSlot { id: s_or_empty(a, "id").to_string(), name: s_or_empty(a, "name").to_string(), start: at, length };
            at += length;
            slot
        })
        .collect()
}

/// Frames in the one long animation.
pub fn slots_length(slots: &[BoardSlot]) -> f64 {
    slots.iter().map(|s| s.length).sum()
}

/// Which board a frame of the long animation is on, and the frame within that board.
pub fn slot_at(slots: &[BoardSlot], frame: f64) -> (usize, f64) {
    for i in (0..slots.len()).rev() {
        if frame >= slots[i].start {
            return (i, (slots[i].length - 1.0).min(frame - slots[i].start));
        }
    }
    (0, 0.0)
}

/// The sprite the Preview plays on a sheet: the one picked in the picker, else the open board.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreviewPin {
    pub doc_id: String,
    pub id: Option<String>,
}

/// The board a pin names in this document, or none (follow the open board).
pub fn pinned_board(doc: &Value, pin: &PreviewPin) -> Option<String> {
    let id = pin.id.as_deref()?;
    if pin.doc_id != s_or_empty(doc, "id") {
        return None;
    }
    artboards_of(doc).iter().any(|a| s_or_empty(a, "id") == id).then(|| id.to_string())
}

/// The pin after picking a sprite to preview. Picking the open one, or the one already picked, goes back to following the open board.
pub fn pick_sprite(doc: &Value, pin: &PreviewPin, open: &str, id: &str) -> PreviewPin {
    let now = pinned_board(doc, pin);
    PreviewPin { doc_id: s_or_empty(doc, "id").to_string(), id: if id == open || now.as_deref() == Some(id) { None } else { Some(id.to_string()) } }
}

/// The biggest board's size, for scaling the preview so every board fits.
pub fn boards_box(doc: &Value) -> (f64, f64) {
    let (mut w, mut h) = (1.0f64, 1.0f64);
    for a in artboards_of(doc).iter() {
        let (bw, bh) = size_of(doc, a);
        w = w.max(bw);
        h = h.max(bh);
    }
    (w, h)
}

/// Quill's height in art pixels: his sprite is 48 pixels tall, so next to a sprite he shows how big it really is.
pub const QUILL_ART_HEIGHT: f64 = 48.0;

/// Does Quill fit beside the sprite in the stage at this scale? He needs his own width (48 art pixels) beside the sprite, a little gap, and his
/// height in the stage. Otherwise he stays out of the way.
pub fn quill_fits(scale: f64, art_w: f64, art_h: f64, stage_w: f64, stage_h: f64) -> bool {
    let q = QUILL_ART_HEIGHT * scale;
    art_w * scale + q + 12.0 <= stage_w - 16.0 && q.max(art_h * scale) <= stage_h - 16.0
}

/// What a board's button in the strip says: the number its name ends in, else the board's place in the list (counting from one). The sheet
/// lists sprites by their names.
pub fn strip_label(kind: PreviewKind, name: &str, index: usize) -> String {
    if kind != PreviewKind::Boards {
        return name.to_string();
    }
    let digits: String = name.trim_end().chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
    if digits.is_empty() { (index + 1).to_string() } else { digits }
}
