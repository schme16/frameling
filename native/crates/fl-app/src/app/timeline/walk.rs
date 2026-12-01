//! Walking the frames with the arrow keys (`onKey` in `Grid.tsx`): left and right step the playhead (with Ctrl, to the next key on the
//! row), up and down move to the next row, and Shift adds the keys between where you started and where you are to the ones picked.
//! The sum is pure, so it is held to today's by tests; `grid_edit.rs` reads the keys and does what this says.

use fl_doc::jv::{list, s_or_empty};
use fl_doc::tl::id_of;
use serde_json::Value;

use super::hit::{keys_in, row_keys};
use super::layout::{row_of_layer_in, Layout, RowKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

/// Where the walk has got to between key presses: the property row the cursor is on, and where a Shift walk started (frame, and the
/// middle of the row, down the page).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cursor {
    pub row: Option<String>,
    pub anchor: Option<(f64, f64)>,
}

/// What one arrow press does.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub frame: f64,
    pub layer_id: String,
    /// Keys to pick, when Shift was held.
    pub pick: Option<Vec<String>>,
    pub cursor: Cursor,
}

fn layer_of(doc: &Value, row: &super::layout::LayoutRow) -> Option<String> {
    match &row.kind {
        RowKind::Layer { layer, .. } | RowKind::Prop { layer, .. } => Some(id_of(&list(doc, "layers")[*layer]).to_string()),
        RowKind::Folder { .. } => None,
    }
}

/// One arrow press. `None` only when there is no row at all to stand on (the key is used up either way: the arrows are the frames' own).
#[allow(clippy::too_many_arguments)]
pub fn walk(doc: &Value, layout: &Layout, cursor: &Cursor, active: Option<&str>, frame: f64, length: f64, arrow: Arrow, shift: bool, ctrl: bool) -> Option<Step> {
    let last_layer = list(doc, "layers").last().map(|l| s_or_empty(l, "id").to_string());
    let active = active.map(str::to_string).or(last_layer);
    // The row the cursor is on: the property row it was left on (while that layer is still the one in use), else the layer's own.
    let here = cursor
        .row
        .as_ref()
        .and_then(|k| layout.rows.iter().position(|r| &r.key == k && matches!(&r.kind, RowKind::Prop { .. }) && layer_of(doc, r) == active))
        .or_else(|| row_of_layer_in(doc, layout, active.as_deref()));
    let horiz = matches!(arrow, Arrow::Left | Arrow::Right);
    let dir = if matches!(arrow, Arrow::Left | Arrow::Up) { -1.0 } else { 1.0 };
    let mut to = frame;
    let mut row = here;
    if horiz && ctrl && here.is_some() {
        let mut frames: Vec<f64> = row_keys(doc, &layout.rows[here?]).into_iter().map(|k| k.0).collect();
        frames.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let found = if dir > 0.0 { frames.iter().copied().find(|x| *x > frame) } else { frames.iter().rev().copied().find(|x| *x < frame) };
        if let Some(f) = found {
            to = f;
        }
    } else if horiz {
        to = (frame + dir).min(length - 1.0).max(0.0);
    } else if let Some(i) = here {
        let mut j = i as i64 + dir as i64;
        while j >= 0 && (j as usize) < layout.rows.len() {
            if !matches!(layout.rows[j as usize].kind, RowKind::Folder { .. }) {
                row = Some(j as usize);
                break;
            }
            j += dir as i64;
        }
    }
    let row = &layout.rows[row?];
    let layer_id = layer_of(doc, row)?;
    let y = row.y + row.h / 2.0;
    let mut cursor_out = Cursor { row: matches!(row.kind, RowKind::Prop { .. }).then(|| row.key.clone()), anchor: cursor.anchor };
    let mut pick = None;
    if shift {
        let a = cursor.anchor.unwrap_or_else(|| {
            let h = here.map(|i| &layout.rows[i]);
            (frame, h.map_or(0.0, |h| h.y) + h.map_or(0.0, |h| h.h) / 2.0)
        });
        cursor_out.anchor = Some(a);
        pick = Some(keys_in(doc, layout, a.1.min(y), a.1.max(y) + 1.0, a.0.min(to), a.0.max(to)));
    } else {
        cursor_out.anchor = Some((to, y));
    }
    Some(Step { frame: to, layer_id, pick, cursor: cursor_out })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::timeline::layout::{build_layout, Style};
    use crate::app::timeline::rows::timeline_rows;
    use serde_json::json;
    use std::collections::BTreeSet;

    fn doc() -> Value {
        let cel = |id: &str, start: u32, len: u32| json!({"id": id, "start": start, "length": len, "drawingId": "d"});
        json!({"format": "frameling", "version": 5, "id": "t", "name": "t", "width": 100, "height": 100, "fps": 12, "length": 12, "background": "#ffffff",
            "layers": [
                {"id": "a", "name": "Back", "kind": "vector", "visible": true, "cels": [cel("a1", 0, 3), cel("a2", 3, 4)]},
                {"id": "b", "name": "Front", "kind": "vector", "visible": true, "cels": [cel("b1", 0, 6), cel("b2", 8, 2)]}
            ],
            "drawings": {"d": {"id": "d", "kind": "vector", "shapes": []}}, "clips": [], "markers": []})
    }

    fn layout(d: &Value) -> Layout {
        build_layout(d, &timeline_rows(d, &BTreeSet::new()), Style::Detailed, &BTreeSet::new(), &mut |_| Vec::new())
    }

    #[test]
    fn left_and_right_step_the_playhead_and_stop_at_the_ends() {
        let d = doc();
        let l = layout(&d);
        let go = |frame, arrow| walk(&d, &l, &Cursor::default(), Some("b"), frame, 12.0, arrow, false, false).unwrap();
        assert_eq!(go(4.0, Arrow::Right).frame, 5.0);
        assert_eq!(go(4.0, Arrow::Left).frame, 3.0);
        assert_eq!(go(0.0, Arrow::Left).frame, 0.0);
        assert_eq!(go(11.0, Arrow::Right).frame, 11.0);
    }

    #[test]
    fn ctrl_jumps_to_the_next_key_on_the_row() {
        let d = doc();
        let l = layout(&d);
        let go = |frame, arrow| walk(&d, &l, &Cursor::default(), Some("b"), frame, 12.0, arrow, false, true).unwrap().frame;
        // Front has keys at 0 and 8.
        assert_eq!(go(2.0, Arrow::Right), 8.0);
        assert_eq!(go(9.0, Arrow::Left), 8.0);
        assert_eq!(go(8.0, Arrow::Left), 0.0);
        // Nothing further on: it stays.
        assert_eq!(go(9.0, Arrow::Right), 9.0);
    }

    #[test]
    fn up_and_down_change_the_layer_in_use() {
        let d = doc();
        let l = layout(&d);
        // The rows run top of the picture first: Front, then Back.
        let down = walk(&d, &l, &Cursor::default(), Some("b"), 2.0, 12.0, Arrow::Down, false, false).unwrap();
        assert_eq!(down.layer_id, "a");
        assert_eq!(down.frame, 2.0);
        // Back is the last row: nowhere to go, so the layer stays.
        assert_eq!(walk(&d, &l, &Cursor::default(), Some("a"), 2.0, 12.0, Arrow::Down, false, false).unwrap().layer_id, "a");
    }

    #[test]
    fn shift_picks_the_keys_between_where_it_started_and_where_it_is() {
        let d = doc();
        let l = layout(&d);
        let first = walk(&d, &l, &Cursor::default(), Some("b"), 0.0, 12.0, Arrow::Down, true, false).unwrap();
        let mut got = first.pick.clone().unwrap();
        got.sort();
        assert_eq!(got, vec!["c:a:a1", "c:b:b1"]);
        // Walking on to the right widens the box, still from the same starting corner.
        let more = walk(&d, &l, &first.cursor, Some(&first.layer_id), 0.0, 12.0, Arrow::Right, true, true).unwrap();
        assert_eq!(more.frame, 3.0);
        let mut got = more.pick.unwrap();
        got.sort();
        assert_eq!(got, vec!["c:a:a1", "c:a:a2", "c:b:b1"]);
    }
}
