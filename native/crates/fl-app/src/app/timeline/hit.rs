//! What is under a point in the frames area (what `Grid.tsx` finds with `closest('[data-key]')`, `.tl-cel-handle` and `.tl-cel`),
//! worked out from the layout and the document: a key to pick, the handle that stretches a hold, a drawing to move, or nothing.
//! Also the keys inside a box, and where the picked keys sit (for the ghost that follows a drag). Pure, so it is tested without a window.

use super::geometry::cel_gap;
use super::layout::{Layout, LayoutRow, RowKind};
use super::tracks::{cel_ref, Track};
use fl_doc::doc::cel_at;
use fl_doc::jv::{f, list, s_or_empty};
use serde_json::Value;
use std::collections::BTreeSet;

/// How wide the strip at the end of a drawing is, which stretches the hold when dragged (`.tl-cel-handle`).
pub const HANDLE_W: f64 = 7.0;
/// Narrower than this a frame has no handle (`.tl-main.is-tiny`).
pub const TINY_CW: f64 = 4.0;
/// A drawing narrower than this has none either (`.tl-cel.is-thin`).
pub const THIN_W: f64 = 8.0;

/// What is at a point of a row.
#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    /// A key you can pick (detailed look): a drawing's key cell, an effect's key dot, or a property's diamond.
    Key { r#ref: String, frame: f64 },
    /// The end strip of the drawing at this index in the layer's cels.
    Handle { cel: usize },
    /// The body of the drawing at this index.
    Cel { cel: usize },
    /// Nothing but the row.
    Empty,
}

/// The effect tracks of a layer row (the small diamonds along the bottom of a folded layer).
fn fx_tracks(tracks: &[Track]) -> impl Iterator<Item = &Track> {
    tracks.iter().filter(|t| t.id.starts_with("fx-"))
}

/// What is at `x` (0 is the start of frame 0) and `y` (0 is the top of the row) in a row.
pub fn spot_in_row(doc: &Value, row: &LayoutRow, x: f64, y: f64, cw: f64, detailed: bool) -> Spot {
    match &row.kind {
        RowKind::Folder { .. } => Spot::Empty,
        RowKind::Prop { track, .. } => {
            if (y - row.h / 2.0).abs() <= 7.0 {
                if let Some(k) = track.keys.iter().find(|k| (x - (k.frame + 0.5) * cw).abs() <= 6.0) {
                    return Spot::Key { r#ref: k.r#ref.clone(), frame: k.frame };
                }
            }
            Spot::Empty
        }
        RowKind::Layer { layer, tracks, open, .. } => {
            let l = &doc_layers(doc)[*layer];
            if detailed && !open && (y - (row.h - 8.0)).abs() <= 6.0 {
                for t in fx_tracks(tracks) {
                    if let Some(k) = t.keys.iter().find(|k| (x - (k.frame + 0.5) * cw).abs() <= 5.0) {
                        return Spot::Key { r#ref: k.r#ref.clone(), frame: k.frame };
                    }
                }
            }
            let frame = (x / cw).floor();
            let Some(ci) = cel_at(l, frame) else { return Spot::Empty };
            let cel = &list(l, "cels")[ci];
            let (start, length) = (f(cel, "start"), f(cel, "length"));
            let gap = if detailed { 0.0 } else { cel_gap(cw) };
            let (left, right) = (start * cw + gap / 2.0, (start + length) * cw - gap / 2.0);
            if x < left || x > right {
                return Spot::Empty;
            }
            if cw >= TINY_CW && right - left >= THIN_W && x >= right - HANDLE_W {
                return Spot::Handle { cel: ci };
            }
            if detailed && x < start * cw + cw {
                return Spot::Key { r#ref: cel_ref(s_or_empty(l, "id"), s_or_empty(cel, "id")), frame: start };
            }
            Spot::Cel { cel: ci }
        }
    }
}

fn doc_layers(doc: &Value) -> &[Value] {
    list(doc, "layers")
}

/// The keys on a row, with their frames: a layer's drawings (and its effect keys while folded), or a property's keys.
pub fn row_keys(doc: &Value, row: &LayoutRow) -> Vec<(f64, String)> {
    match &row.kind {
        RowKind::Folder { .. } => Vec::new(),
        RowKind::Prop { track, .. } => track.keys.iter().map(|k| (k.frame, k.r#ref.clone())).collect(),
        RowKind::Layer { layer, tracks, open, .. } => {
            let l = &doc_layers(doc)[*layer];
            let id = s_or_empty(l, "id");
            let mut out: Vec<(f64, String)> = list(l, "cels").iter().map(|c| (f(c, "start"), cel_ref(id, s_or_empty(c, "id")))).collect();
            if !*open {
                out.extend(fx_tracks(tracks).flat_map(|t| t.keys.iter().map(|k| (k.frame, k.r#ref.clone()))));
            }
            out
        }
    }
}

/// Keys inside a box of rows and frames (`keysIn`): `y0`..`y1` in the rows' own height, `f0`..`f1` frames, both ends included.
pub fn keys_in(doc: &Value, layout: &Layout, y0: f64, y1: f64, f0: f64, f1: f64) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    // The rows are in order down the page, so jump to the first one that can reach the box.
    let first = layout.rows.partition_point(|r| r.y + r.h <= y0);
    for r in &layout.rows[first..] {
        if r.y >= y1 {
            break;
        }
        for (frame, rf) in row_keys(doc, r) {
            if frame >= f0 && frame <= f1 && seen.insert(rf.clone()) {
                out.push(rf);
            }
        }
    }
    out
}

/// A picked key as it sits on screen: its frame, the middle of its row, and whether it is a small (property row) diamond.
#[derive(Clone, Debug, PartialEq)]
pub struct KeySpot {
    pub r#ref: String,
    pub frame: f64,
    pub y: f64,
    pub small: bool,
}

/// Where the picked keys sit, to draw them as they are dragged.
pub fn key_spots(doc: &Value, layout: &Layout, refs: &BTreeSet<String>) -> Vec<KeySpot> {
    let mut out = Vec::new();
    for r in &layout.rows {
        for (frame, rf) in row_keys(doc, r) {
            if refs.contains(&rf) {
                out.push(KeySpot { r#ref: rf, frame, y: r.y + r.h / 2.0, small: matches!(r.kind, RowKind::Prop { .. }) });
            }
        }
    }
    out
}

/// The room a marker's flag takes, from the width of its name (what `paint_markers` draws).
pub fn marker_w(name_w: f32) -> f32 {
    (name_w + 3.0 + 12.0 + 3.0 + 6.0).min(150.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::timeline::layout::{build_layout, Style};
    use crate::app::timeline::rows::timeline_rows;
    use crate::app::timeline::tracks::layer_tracks;
    use serde_json::json;

    fn doc() -> Value {
        json!({
            "length": 12, "fps": 12,
            "layers": [{
                "id": "l1", "name": "Ink", "kind": "vector", "visible": true,
                "cels": [
                    { "id": "a", "start": 0, "length": 3, "drawingId": "d1" },
                    { "id": "b", "start": 5, "length": 1, "drawingId": "d2" }
                ]
            }],
            "drawings": { "d1": { "kind": "vector", "shapes": [] }, "d2": { "kind": "vector", "shapes": [] } },
        })
    }

    fn layout_of(doc: &Value, style: Style) -> Layout {
        let rows = timeline_rows(doc, &Default::default());
        let layers = list(doc, "layers");
        build_layout(doc, &rows, style, &Default::default(), &mut |i| layer_tracks(doc, &layers[i]))
    }

    #[test]
    fn a_key_cell_a_body_and_an_end_handle() {
        let d = doc();
        let lay = layout_of(&d, Style::Detailed);
        let row = &lay.rows[0];
        let cw = 20.0;
        // The first frame of a drawing is its key.
        assert_eq!(spot_in_row(&d, row, 5.0, 14.0, cw, true), Spot::Key { r#ref: "c:l1:a".into(), frame: 0.0 });
        // The middle of a hold is the body, to move it by.
        assert_eq!(spot_in_row(&d, row, 35.0, 14.0, cw, true), Spot::Cel { cel: 0 });
        // The last 7 px of it stretch the hold.
        assert_eq!(spot_in_row(&d, row, 58.0, 14.0, cw, true), Spot::Handle { cel: 0 });
        // A frame with no drawing.
        assert_eq!(spot_in_row(&d, row, 4.0 * cw + 3.0, 14.0, cw, true), Spot::Empty);
        // A one frame drawing's right edge is its handle too, and the rest of it is its key.
        assert_eq!(spot_in_row(&d, row, 5.0 * cw + 3.0, 14.0, cw, true), Spot::Key { r#ref: "c:l1:b".into(), frame: 5.0 });
        assert_eq!(spot_in_row(&d, row, 6.0 * cw - 2.0, 14.0, cw, true), Spot::Handle { cel: 1 });
    }

    #[test]
    fn the_clean_look_has_no_keys_to_pick_and_a_gap_between_blocks() {
        let d = doc();
        let lay = layout_of(&d, Style::Clean);
        let row = &lay.rows[0];
        let cw = 20.0;
        assert_eq!(spot_in_row(&d, row, 5.0, 14.0, cw, false), Spot::Cel { cel: 0 });
        // The one pixel gap before the block belongs to the row.
        assert_eq!(spot_in_row(&d, row, 0.5, 14.0, cw, false), Spot::Empty);
        assert_eq!(spot_in_row(&d, row, 58.0, 14.0, cw, false), Spot::Handle { cel: 0 });
    }

    #[test]
    fn no_handle_when_the_frames_are_tiny() {
        let d = doc();
        let lay = layout_of(&d, Style::Detailed);
        let row = &lay.rows[0];
        // At 3 px a frame the three frame drawing is 9 px wide, and there is no handle.
        assert_eq!(spot_in_row(&d, row, 8.0, 14.0, 3.0, true), Spot::Cel { cel: 0 });
    }

    #[test]
    fn keys_in_a_box_are_found_once_in_order() {
        let d = doc();
        let lay = layout_of(&d, Style::Detailed);
        assert_eq!(keys_in(&d, &lay, 0.0, 10.0, 0.0, 12.0), vec!["c:l1:a".to_string(), "c:l1:b".to_string()]);
        assert_eq!(keys_in(&d, &lay, 0.0, 10.0, 1.0, 5.0), vec!["c:l1:b".to_string()]);
        assert!(keys_in(&d, &lay, 40.0, 60.0, 0.0, 12.0).is_empty(), "below every row");
    }

    #[test]
    fn spots_sit_in_the_middle_of_their_rows() {
        let d = doc();
        let lay = layout_of(&d, Style::Detailed);
        let picked: BTreeSet<String> = ["c:l1:b".to_string()].into();
        let spots = key_spots(&d, &lay, &picked);
        assert_eq!(spots, vec![KeySpot { r#ref: "c:l1:b".into(), frame: 5.0, y: 14.0, small: false }]);
    }

    #[test]
    fn a_marker_flag_is_as_wide_as_its_name_up_to_a_limit() {
        assert_eq!(marker_w(30.0), 54.0);
        assert_eq!(marker_w(400.0), 150.0);
    }
}

/// The pointer's shape over a spot in a row (the `cursor:` rules of `.tl-cel`, `.tl-cel-handle`, `.tl-dkey-cell`, `.tl-fxdot` and
/// `.tl-pkey`): an open hand over a drawing, left and right arrows over a hold's end or a key, and the no-entry sign over a drawing
/// on a locked layer. The empty row keeps the arrow.
pub fn spot_pointer(spot: &Spot, locked: bool) -> Option<crate::app::shell::pointer::Pointer> {
    use crate::app::shell::pointer::Pointer;
    match spot {
        Spot::Key { .. } | Spot::Handle { .. } => Some(Pointer::EwResize),
        Spot::Cel { .. } => Some(if locked { Pointer::NotAllowed } else { Pointer::Grab }),
        Spot::Empty => None,
    }
}

#[cfg(test)]
mod pointer_tests {
    use super::*;
    use crate::app::shell::pointer::Pointer;

    #[test]
    fn each_spot_has_the_shape_the_css_gives_it() {
        assert_eq!(spot_pointer(&Spot::Cel { cel: 0 }, false), Some(Pointer::Grab));
        assert_eq!(spot_pointer(&Spot::Cel { cel: 0 }, true), Some(Pointer::NotAllowed));
        assert_eq!(spot_pointer(&Spot::Handle { cel: 0 }, false), Some(Pointer::EwResize));
        assert_eq!(spot_pointer(&Spot::Handle { cel: 0 }, true), Some(Pointer::EwResize));
        assert_eq!(spot_pointer(&Spot::Key { r#ref: "k".into(), frame: 1.0 }, false), Some(Pointer::EwResize));
        assert_eq!(spot_pointer(&Spot::Empty, false), None);
    }
}
