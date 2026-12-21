//! A layer dragged out of the Layers list onto a row of the Artboards panel goes to that artboard: dropped it moves, with Alt held it
//! is copied. The two panels don't see each other, so the Artboards panel leaves where its rows are for the frame, and the layer drag
//! reads them and says which row it is over.

use egui::{Context, Id, Pos2, Rect};

/// A row a layer could be dropped on: where it is, its artboard, and whether it takes a layer (not the open one, not a variation).
#[derive(Clone, Debug, PartialEq)]
pub struct DropRow {
    pub rect: Rect,
    pub board: String,
    pub takes: bool,
}

#[derive(Clone, Default)]
struct Rows {
    frame: u64,
    rows: Vec<DropRow>,
}

fn rows_id() -> Id {
    Id::unique("fl-board-drop-rows")
}

fn over_id() -> Id {
    Id::unique("fl-board-drop-over")
}

/// The Artboards panel's rows this frame.
pub fn publish(ctx: &Context, rows: Vec<DropRow>) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(rows_id(), Rows { frame, rows }));
}

/// The row under `pt`, if the Artboards panel was drawn a moment ago (a panel that's closed leaves nothing to drop on).
pub fn row_at(ctx: &Context, pt: Pos2) -> Option<DropRow> {
    let now = ctx.cumulative_frame_nr();
    let rows = ctx.data(|d| d.get_temp::<Rows>(rows_id()))?;
    pick(&rows.rows, rows.frame, now, pt)
}

/// The pure part of [`row_at`].
pub fn pick(rows: &[DropRow], drawn: u64, now: u64, pt: Pos2) -> Option<DropRow> {
    if now.saturating_sub(drawn) > 2 {
        return None;
    }
    rows.iter().find(|r| r.rect.contains(pt)).cloned()
}

/// Which artboard a layer drag is over right now, for the panel to light up.
pub fn set_over(ctx: &Context, board: Option<(String, bool)>) {
    ctx.data_mut(|d| match board {
        Some(b) => {
            d.insert_temp(over_id(), b);
        }
        None => d.remove::<(String, bool)>(over_id()),
    });
}

pub fn over(ctx: &Context) -> Option<(String, bool)> {
    ctx.data(|d| d.get_temp::<(String, bool)>(over_id()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn a_drop_finds_the_row_under_the_pointer_only_while_the_panel_is_drawn() {
        let rows = vec![
            DropRow { rect: Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 30.0)), board: "A".into(), takes: false },
            DropRow { rect: Rect::from_min_size(pos2(0.0, 30.0), vec2(100.0, 30.0)), board: "B".into(), takes: true },
        ];
        assert_eq!(pick(&rows, 10, 10, pos2(5.0, 40.0)).map(|r| r.board), Some("B".into()));
        assert_eq!(pick(&rows, 10, 11, pos2(5.0, 5.0)).map(|r| r.board), Some("A".into()));
        assert_eq!(pick(&rows, 10, 11, pos2(500.0, 5.0)), None);
        assert_eq!(pick(&rows, 10, 20, pos2(5.0, 40.0)), None, "a closed panel takes no drops");
    }
}
