//! The drags of the frames area (`Drag` and `Ghost` in `Grid.tsx`): what is being dragged, and where it would land if you let go
//! now. Nothing in the document changes until the drag ends; the ghost is only a picture. The sums are here, away from the
//! pointer, so they are tested without a window.

use super::hit::KeySpot;
use egui::Pos2;
use fl_doc::tl::retime;
use fl_doc::tl::MAX_LENGTH;
use fl_geom::js::round;
use serde_json::Value;

/// Which end of a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

/// Which end of the play range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoEdge {
    In,
    Out,
}

/// How far a mouse has to move before a press stops being a click and becomes a drag.
pub const SLOP: f32 = 3.0;

/// Picked keys being dragged.
#[derive(Clone, Debug)]
pub struct KeysDrag {
    pub refs: Vec<String>,
    pub start_x: f32,
    /// The frame of the key that was grabbed (or of the earliest one, when the grabbed one has gone).
    pub grab: f64,
    pub r#ref: String,
    /// It was already picked before this press (and Shift was not held), so a plain click picks only it.
    pub was_picked: bool,
    pub moved: bool,
    /// What the ghost showed last, so a still pointer does not work it out again.
    pub last: f64,
    /// Where the picked keys sit, worked out once when the press happens.
    pub spots: Vec<KeySpot>,
}

/// What a press in the frames area has started.
#[derive(Clone, Debug)]
pub enum Edit {
    /// Moving the playhead along; the ruler also pauses playing.
    Scrub { pause: bool },
    /// The handle on the animation's end.
    Length,
    /// A drawing, to move it (along its row, or onto another layer of the same kind).
    Move { layer_id: String, cel_id: String, grab: f64, start: Pos2, moved: bool },
    /// The end of a drawing, to hold it longer or shorter.
    Resize { layer_id: String, cel_id: String },
    Marker { id: String, start_x: f32, moved: bool },
    ClipNew { a: f64 },
    Clip { id: String, start_x: f32, moved: bool },
    ClipEdge { id: String, edge: Edge },
    /// Shift and drag along the ruler: a new play range.
    InOut { a: f64 },
    InOutEdge { edge: IoEdge },
    Keys(Box<KeysDrag>),
    /// A box to pick keys in, in the grid's own pixels (0 is the start of frame 0 and the top of the first row).
    Box { x0: f32, y0: f32, add: bool },
}

/// How picked keys move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyMove {
    /// By whole frames.
    Shift(f64),
    /// Stretched from the earliest key.
    Scale { factor: f64, anchor: f64 },
}

impl KeyMove {
    /// Where a frame lands.
    pub fn map(&self, frame: f64) -> f64 {
        match *self {
            KeyMove::Shift(by) => frame + by,
            KeyMove::Scale { factor, anchor } => retime::scale_map(anchor, factor)(frame),
        }
    }
}

/// Where it would land if you let go now.
#[derive(Clone, Debug, PartialEq)]
pub enum Ghost {
    Cel { layer_id: String, start: f64, length: f64, trim: bool },
    Length(f64),
    Marker { id: String, frame: f64 },
    Clip { id: Option<String>, start: f64, end: f64 },
    InOut { start: f64, end: f64 },
    Keys { by: KeyMove, text: String },
    Box { x0: f32, y0: f32, x1: f32, y1: f32 },
}

/// The words on the tag that follows dragged keys.
pub fn shift_words(by: f64) -> String {
    if by == 0.0 {
        "No room".to_string()
    } else {
        format!("{}{} frame{}", if by > 0.0 { "+" } else { "" }, fl_geom::js::num_to_string(by), if by.abs() == 1.0 { "" } else { "s" })
    }
}

pub fn stretch_words(factor: f64) -> String {
    format!("{}% as long", fl_geom::js::num_to_string(round(factor * 100.0)))
}

/// Dragging picked keys sideways by `by` whole frames (`onMove` case 'keys'): they go as far as they can without bumping into a key
/// that is staying. With Alt and two or more keys they are stretched instead, about the earliest one, so the grabbed key follows
/// the pointer. None when there is nothing to show (the grabbed key is the earliest one, so there is nothing to stretch).
pub fn key_ghost(doc: &Value, refs: &[&str], grab: f64, by: f64, alt: bool) -> Option<(KeyMove, String)> {
    if alt && refs.len() > 1 {
        let a = retime::first_frame_of(doc, refs).unwrap_or(0.0);
        let span = grab - a;
        if span <= 0.0 {
            return None;
        }
        let factor = 0.05f64.max((span + by) / span);
        return Some((KeyMove::Scale { factor, anchor: a }, stretch_words(factor)));
    }
    let ok = retime::clamp_shift(doc, refs, by);
    Some((KeyMove::Shift(ok), shift_words(ok)))
}

/// What the length handle would make the animation: whole frames, at least one.
pub fn length_at(x: f64, cw: f64) -> f64 {
    1f64.max(MAX_LENGTH.min(round(x / cw)))
}

/// The play range a drag of one of its ends makes, from the range now (or the whole animation when there is none).
pub fn io_edge_range(current: Option<(f64, f64)>, length: f64, edge: IoEdge, frame: f64) -> (f64, f64) {
    let (a, b) = current.unwrap_or((0.0, length - 1.0));
    match edge {
        IoEdge::In => (frame.min(b), b),
        IoEdge::Out => (a, frame.max(a)),
    }
}

/// The clip a drag of one of its edges makes.
pub fn clip_edge_range(start: f64, end: f64, edge: Edge, frame: f64) -> (f64, f64) {
    match edge {
        Edge::Start => (frame.min(end), end),
        Edge::End => (start, frame.max(start)),
    }
}

/// The frames a drawing would cover when dropped with the pointer at `frame` (`grab` frames in from its start), which cannot go before
/// the first frame.
pub fn cel_drop_start(frame: f64, grab: f64) -> f64 {
    0f64.max(frame - grab)
}

/// How long a drawing becomes when its end is dragged to `frame`.
pub fn cel_resized(start: f64, frame: f64) -> f64 {
    1f64.max(frame + 1.0 - start)
}

/// The box a drag marks out, as frames and pixels from the rows' top: `(f0, f1, y0, y1)`.
pub fn box_range(x0: f32, y0: f32, x1: f32, y1: f32, cw: f64) -> (f64, f64, f64, f64) {
    let (lo, hi) = (x0.min(x1) as f64, x0.max(x1) as f64);
    ((lo / cw).floor(), (hi / cw).floor(), y0.min(y1) as f64, y0.max(y1) as f64 + 1.0)
}

/// Is this a click rather than a drag, from where the pointer is now to where it was pressed?
pub fn is_click(from: Pos2, now: Pos2) -> bool {
    (now.x - from.x).abs() < SLOP && (now.y - from.y).abs() < SLOP
}

/// The earliest start among a layer's picked cels' frames, for the playhead after a move: where the grabbed key went.
pub fn frame_after(grab: f64, by: f64) -> f64 {
    0f64.max(grab + by)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc() -> Value {
        json!({
            "length": 12, "fps": 12,
            "layers": [{
                "id": "l1", "name": "Ink", "kind": "vector", "visible": true,
                "cels": [
                    { "id": "a", "start": 0, "length": 1, "drawingId": "d1" },
                    { "id": "b", "start": 2, "length": 1, "drawingId": "d2" },
                    { "id": "c", "start": 4, "length": 1, "drawingId": "d3" },
                    { "id": "d", "start": 7, "length": 1, "drawingId": "d4" }
                ]
            }],
            "drawings": { "d1": {"kind":"vector","shapes":[]}, "d2": {"kind":"vector","shapes":[]}, "d3": {"kind":"vector","shapes":[]}, "d4": {"kind":"vector","shapes":[]} },
        })
    }

    #[test]
    fn the_tag_words() {
        assert_eq!(shift_words(0.0), "No room");
        assert_eq!(shift_words(1.0), "+1 frame");
        assert_eq!(shift_words(3.0), "+3 frames");
        assert_eq!(shift_words(-2.0), "-2 frames");
        assert_eq!(shift_words(-1.0), "-1 frame");
        assert_eq!(stretch_words(1.5), "150% as long");
        assert_eq!(stretch_words(0.05), "5% as long");
    }

    #[test]
    fn dragging_a_key_stops_before_it_bumps_into_one_that_stays() {
        let d = doc();
        // The key on frame 4 can go two frames later (to 6), and not three (that is 7, which is taken).
        let (m, text) = key_ghost(&d, &["c:l1:c"], 4.0, 2.0, false).unwrap();
        assert_eq!((m, text.as_str()), (KeyMove::Shift(2.0), "+2 frames"));
        let (m, text) = key_ghost(&d, &["c:l1:c"], 4.0, 3.0, false).unwrap();
        assert_eq!((m, text.as_str()), (KeyMove::Shift(2.0), "+2 frames"));
        // Earlier by two would land on the key on frame 2: it can go one frame, to 3.
        let (m, _) = key_ghost(&d, &["c:l1:c"], 4.0, -2.0, false).unwrap();
        assert_eq!(m, KeyMove::Shift(-1.0));
        assert_eq!(m.map(4.0), 3.0);
        // Squeezed against the neighbour there is no room at all.
        let (m, text) = key_ghost(&d, &["c:l1:b"], 2.0, -2.0, false).unwrap();
        assert_eq!(m, KeyMove::Shift(-1.0));
        let _ = text;
        let (m, text) = key_ghost(&d, &["c:l1:a"], 0.0, -2.0, false).unwrap();
        assert_eq!((m, text.as_str()), (KeyMove::Shift(0.0), "No room"));
    }

    #[test]
    fn alt_and_drag_with_two_or_more_keys_stretches_from_the_earliest() {
        let d = doc();
        let refs = ["c:l1:b", "c:l1:c"];
        // Grabbed the key on frame 4, two frames after the earliest (2): dragging it 2 frames later doubles the gap.
        let (m, text) = key_ghost(&d, &refs, 4.0, 2.0, true).unwrap();
        assert_eq!(m, KeyMove::Scale { factor: 2.0, anchor: 2.0 });
        assert_eq!(text, "200% as long");
        assert_eq!(m.map(4.0), 6.0);
        assert_eq!(m.map(2.0), 2.0, "the earliest stays put");
        // Dragged all the way back it never goes to nothing.
        let (m, text) = key_ghost(&d, &refs, 4.0, -9.0, true).unwrap();
        assert_eq!(m, KeyMove::Scale { factor: 0.05, anchor: 2.0 });
        assert_eq!(text, "5% as long");
        // Grabbing the earliest key has nothing to stretch.
        assert!(key_ghost(&d, &refs, 2.0, 2.0, true).is_none());
        // One key on its own just moves, Alt or not.
        let (m, _) = key_ghost(&d, &["c:l1:c"], 4.0, 1.0, true).unwrap();
        assert_eq!(m, KeyMove::Shift(1.0));
    }

    #[test]
    fn the_length_handle_rounds_to_whole_frames_and_keeps_at_least_one() {
        assert_eq!(length_at(100.0, 20.0), 5.0);
        assert_eq!(length_at(109.0, 20.0), 5.0);
        assert_eq!(length_at(111.0, 20.0), 6.0);
        assert_eq!(length_at(-50.0, 20.0), 1.0);
        assert_eq!(length_at(1e9, 20.0), MAX_LENGTH);
    }

    #[test]
    fn a_play_range_edge_cannot_cross_the_other_one() {
        assert_eq!(io_edge_range(Some((3.0, 8.0)), 12.0, IoEdge::In, 5.0), (5.0, 8.0));
        assert_eq!(io_edge_range(Some((3.0, 8.0)), 12.0, IoEdge::In, 10.0), (8.0, 8.0));
        assert_eq!(io_edge_range(Some((3.0, 8.0)), 12.0, IoEdge::Out, 1.0), (3.0, 3.0));
        assert_eq!(io_edge_range(None, 12.0, IoEdge::Out, 6.0), (0.0, 6.0));
    }

    #[test]
    fn a_clip_edge_cannot_cross_the_other_one() {
        assert_eq!(clip_edge_range(2.0, 6.0, Edge::Start, 4.0), (4.0, 6.0));
        assert_eq!(clip_edge_range(2.0, 6.0, Edge::Start, 9.0), (6.0, 6.0));
        assert_eq!(clip_edge_range(2.0, 6.0, Edge::End, 0.0), (2.0, 2.0));
        assert_eq!(clip_edge_range(2.0, 6.0, Edge::End, 8.0), (2.0, 8.0));
    }

    #[test]
    fn a_drawing_cannot_be_dropped_before_the_start_and_is_at_least_a_frame_long() {
        assert_eq!(cel_drop_start(6.0, 2.0), 4.0);
        assert_eq!(cel_drop_start(1.0, 3.0), 0.0);
        assert_eq!(cel_resized(4.0, 6.0), 3.0);
        assert_eq!(cel_resized(4.0, 2.0), 1.0);
    }

    #[test]
    fn a_box_covers_the_frames_and_rows_it_crosses() {
        // Dragged from the bottom right to the top left it is the same box.
        assert_eq!(box_range(100.0, 50.0, 30.0, 10.0, 20.0), (1.0, 5.0, 10.0, 51.0));
        assert_eq!(box_range(30.0, 10.0, 100.0, 50.0, 20.0), (1.0, 5.0, 10.0, 51.0));
    }

    #[test]
    fn a_press_that_hardly_moved_is_a_click() {
        assert!(is_click(egui::pos2(10.0, 10.0), egui::pos2(12.0, 11.0)));
        assert!(!is_click(egui::pos2(10.0, 10.0), egui::pos2(13.0, 10.0)));
        assert!(!is_click(egui::pos2(10.0, 10.0), egui::pos2(10.0, 14.0)));
    }
}
