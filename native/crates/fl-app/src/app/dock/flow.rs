//! The shared rule for how a panel fits the room its dock gives it: tall and narrow (a side dock) or wide and short (the bottom or the
//! top). In a wide room a panel's sections sit side by side in columns; in a narrow one they stack, and rows of controls wrap rather
//! than clip. The sums are plain functions of a width, so they are tested without a window; `columns` draws with them.

use egui::{Rect, Ui, vec2};

/// The room between columns.
pub const GAP: f32 = 24.0;

/// The widest a one-column panel is drawn in a wide dock, and the width at which it counts as wide.
pub const COLUMN_W: f32 = 460.0;

/// A room narrower than this wraps its rows of buttons and drops the optional words.
pub const COMPACT_W: f32 = 260.0;

/// How a room is shaped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A side dock: stack everything, wrap controls.
    Narrow,
    /// Room for a couple of columns but not much height to spare.
    Wide,
}

/// Wide and short: a dock along the bottom or the top, or a window dragged that shape.
pub fn is_wide(rect: Rect) -> bool {
    rect.width() > COLUMN_W * 1.5 && rect.width() > rect.height() * 2.0
}

pub fn shape(rect: Rect) -> Shape {
    if is_wide(rect) { Shape::Wide } else { Shape::Narrow }
}

/// True when a row of controls should wrap and the optional words should go.
pub fn is_compact(width: f32) -> bool {
    width < COMPACT_W
}

/// The columns a width is cut into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cols {
    pub n: usize,
    /// Each column's width.
    pub w: f32,
    pub gap: f32,
}

/// How many columns of at least `min_w` fit in `width` (never more than `max_cols`, never fewer than one). Each is as wide as the room
/// allows, up to `max_w`.
pub fn cols_for(width: f32, min_w: f32, max_w: f32, gap: f32, max_cols: usize) -> Cols {
    let min_w = min_w.max(1.0);
    let fit = (((width + gap) / (min_w + gap)).floor() as usize).max(1);
    let n = fit.min(max_cols.max(1));
    let w = ((width - gap * (n - 1) as f32) / n as f32).min(max_w.max(min_w));
    Cols { n, w: w.max(1.0), gap }
}

/// How many number boxes sit in a row: two in a side dock (as they always have), then as many as fit at `min_w` each, up to `max`. A bottom
/// dock gets the whole set (X, Y, Width, Height, Turn, Slant) in one row.
pub fn cells_per_row(width: f32, min_w: f32, gap: f32, max: usize) -> usize {
    let fit = (((width + gap) / (min_w.max(1.0) + gap)).floor() as usize).max(2);
    let n = fit.min(max.max(2));
    // Five to a row leaves one stranded on the next: four and two look tidier.
    if n == 5 { 4 } else { n }
}

/// Which column each section goes in. Sections stay in order, so a column is a run of neighbours; the split keeps the tallest column as
/// short as it can be. `heights` are what each section needs (a guess is fine, a section that is always tall can say so).
pub fn assign(heights: &[f32], n: usize) -> Vec<usize> {
    let len = heights.len();
    let n = n.clamp(1, len.max(1));
    if n == 1 || len <= 1 {
        return vec![0; len];
    }
    let mut pre = vec![0.0f32; len + 1];
    for (i, h) in heights.iter().enumerate() {
        pre[i + 1] = pre[i] + h.max(0.0);
    }
    // best[k][i]: the shortest the tallest column can be for the first i sections in k columns.
    let inf = f32::INFINITY;
    let mut best = vec![vec![inf; len + 1]; n + 1];
    let mut cut = vec![vec![0usize; len + 1]; n + 1];
    best[0][0] = 0.0;
    for k in 1..=n {
        for i in 0..=len {
            for j in 0..=i {
                if best[k - 1][j].is_infinite() {
                    continue;
                }
                let tallest = best[k - 1][j].max(pre[i] - pre[j]);
                if tallest < best[k][i] - 1e-4 {
                    best[k][i] = tallest;
                    cut[k][i] = j;
                }
            }
        }
    }
    let mut out = vec![0; len];
    let (mut i, mut k) = (len, n);
    while k > 0 {
        let j = cut[k][i];
        for slot in out.iter_mut().take(i).skip(j) {
            *slot = k - 1;
        }
        i = j;
        k -= 1;
    }
    out
}

/// Two columns for a panel that has a main part and a side part: the widths each gets, or None when the room is too narrow for both and
/// they should stack. The left takes about `left_want` (never less than `left_min`), the right is as wide as is left, up to `right_max`.
pub fn split_widths(width: f32, left_want: f32, left_min: f32, right_min: f32, right_max: f32, gap: f32) -> Option<(f32, f32)> {
    if width < left_min + gap + right_min {
        return None;
    }
    let left = left_want.clamp(left_min, width - gap - right_min);
    let right = (width - left - gap).min(right_max).max(right_min);
    Some((left, right))
}

/// A panel in two parts, side by side when there is room and stacked when there is not. Make it with `Two::new`, draw the parts with
/// `let ui = two.left(ui);` and `let ui = two.right(ui);` in blocks of their own (each is the panel's own `ui` when stacked), then `finish`.
pub struct Two {
    left: Option<Ui>,
    right: Option<Ui>,
}

impl Two {
    pub fn new(ui: &mut Ui, left_want: f32, left_min: f32, right_min: f32, right_max: f32) -> Two {
        let Some((lw, rw)) = split_widths(ui.available_width(), left_want, left_min, right_min, right_max, GAP) else { return Two { left: None, right: None } };
        let (origin, bottom) = (ui.cursor().min, ui.max_rect().bottom());
        let mut column = |x: f32, w: f32| ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(egui::pos2(origin.x + x, origin.y), egui::pos2(origin.x + x + w, bottom))).layout(egui::Layout::top_down(egui::Align::Min)));
        Two { left: Some(column(0.0, lw)), right: Some(column(lw + GAP, rw)) }
    }
    pub fn is_split(&self) -> bool {
        self.left.is_some()
    }
    pub fn left<'a>(&'a mut self, ui: &'a mut Ui) -> &'a mut Ui {
        self.left.as_mut().unwrap_or(ui)
    }
    pub fn right<'a>(&'a mut self, ui: &'a mut Ui) -> &'a mut Ui {
        self.right.as_mut().unwrap_or(ui)
    }
    /// Tells the panel's own `ui` how much room the two parts took.
    pub fn finish(self, ui: &mut Ui) {
        if let (Some(l), Some(r)) = (&self.left, &self.right) {
            ui.allocate_rect(l.min_rect().union(r.min_rect()), egui::Sense::hover());
        }
    }
}

/// Draws a one-column panel's content down a column that carries on in the next when it reaches the bottom of a wide, short room (a dock
/// along the bottom), as many columns as fit; anywhere else it is drawn as it is. Content needing more columns than fit makes the columns
/// taller from the next frame, so the panel scrolls to the rest rather than losing it off the side. `key` names what is drawn (a panel, a
/// tool) so each remembers that on its own. Headings keep their row with them (`controls::keep_room`).
pub fn wrapped(ui: &mut Ui, key: impl std::hash::Hash + std::fmt::Debug, f: impl FnOnce(&mut Ui)) {
    let room = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), ui.clip_rect().height()));
    if !is_wide(room) {
        return f(ui);
    }
    let top = ui.cursor().min;
    let seen = (ui.clip_rect().bottom() - top.y - 8.0).max(160.0);
    let c = cols_for(ui.available_width(), 320.0, COLUMN_W, GAP, 4);
    let id = egui::Id::new(("flow-wrapped", key, seen.round() as i32, c.n));
    let more = ui.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(1.0);
    let mut col = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(top, vec2(c.w, seen * more)))
            .layout(egui::Layout::top_down(egui::Align::Min).with_main_wrap(true)),
    );
    col.spacing_mut().item_spacing.x = GAP;
    f(&mut col);
    let used = ((col.min_rect().width() + GAP) / (c.w + GAP)).round().max(1.0);
    if used > c.n as f32 {
        // All of it, shared evenly between the columns there are, and a little over for where a column breaks.
        let total = seen * more * (used - 1.0) + (col.cursor().min.y - top.y).max(0.0);
        let want = (total / c.n as f32 + 32.0) / seen;
        ui.ctx().data_mut(|d| d.insert_temp(id, want.max(more * 1.02)));
        ui.ctx().request_repaint();
    }
    ui.allocate_rect(col.min_rect(), egui::Sense::hover());
}

/// Draws `count` sections into the room `ui` has: stacked when it is narrow, in columns of `min_w` or more when it is wide.
/// `heights` says roughly how tall each is (for dealing them out); `section` draws the one it is told.
pub fn columns(ui: &mut Ui, min_w: f32, max_w: f32, max_cols: usize, heights: &[f32], mut section: impl FnMut(&mut Ui, usize)) {
    let c = cols_for(ui.available_width(), min_w, max_w, GAP, max_cols.min(heights.len().max(1)));
    if c.n <= 1 {
        for i in 0..heights.len() {
            section(ui, i);
        }
        return;
    }
    let at = assign(heights, c.n);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for col in 0..c.n {
            ui.allocate_ui_with_layout(vec2(c.w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(c.w);
                for i in (0..heights.len()).filter(|i| at[*i] == col) {
                    section(ui, i);
                }
            });
            if col + 1 < c.n {
                ui.add_space(c.gap);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn room(w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))
    }

    #[test]
    fn a_side_dock_is_narrow_and_a_bottom_dock_is_wide() {
        assert_eq!(shape(room(280.0, 800.0)), Shape::Narrow);
        assert_eq!(shape(room(460.0, 300.0)), Shape::Narrow);
        assert_eq!(shape(room(1200.0, 260.0)), Shape::Wide);
        // Wide but tall is a big window, not a strip: stays one column.
        assert_eq!(shape(room(900.0, 700.0)), Shape::Narrow);
    }

    #[test]
    fn columns_are_as_many_as_fit_and_never_fewer_than_one() {
        assert_eq!(cols_for(230.0, 260.0, 400.0, 24.0, 4).n, 1);
        assert_eq!(cols_for(0.0, 260.0, 400.0, 24.0, 4).n, 1);
        assert_eq!(cols_for(544.0, 260.0, 400.0, 24.0, 4).n, 2);
        assert_eq!(cols_for(543.0, 260.0, 400.0, 24.0, 4).n, 1);
        assert_eq!(cols_for(880.0, 260.0, 400.0, 24.0, 4).n, 3);
        assert_eq!(cols_for(2000.0, 260.0, 400.0, 24.0, 3).n, 3, "capped at max_cols");
    }

    #[test]
    fn a_column_is_never_wider_than_the_most_and_the_columns_fit_the_room() {
        let c = cols_for(1300.0, 260.0, 380.0, 24.0, 3);
        assert_eq!(c.n, 3);
        assert_eq!(c.w, 380.0);
        let c = cols_for(600.0, 260.0, 380.0, 24.0, 3);
        assert_eq!(c.n, 2);
        assert!(c.w * 2.0 + c.gap <= 600.0 + 0.01);
        assert!(c.w >= 260.0);
    }

    #[test]
    fn sections_stay_in_order_and_fill_every_column() {
        let a = assign(&[100.0, 100.0, 100.0, 100.0], 2);
        assert_eq!(a, vec![0, 0, 1, 1]);
        let a = assign(&[50.0, 50.0, 50.0], 3);
        assert_eq!(a, vec![0, 1, 2]);
        // One column holds everything.
        assert_eq!(assign(&[10.0, 20.0, 30.0], 1), vec![0, 0, 0]);
        // Nothing to place.
        assert!(assign(&[], 3).is_empty());
        // More columns than sections: one each.
        assert_eq!(assign(&[10.0, 20.0], 5), vec![0, 1]);
    }

    #[test]
    fn the_tallest_column_is_as_short_as_it_can_be() {
        // One tall section and three short ones: the tall one stands alone.
        let a = assign(&[300.0, 100.0, 100.0, 100.0], 2);
        assert_eq!(a, vec![0, 1, 1, 1]);
        let tallest = |h: &[f32], a: &[usize], n: usize| (0..n).map(|c| h.iter().zip(a).filter(|(_, x)| **x == c).map(|(h, _)| *h).sum::<f32>()).fold(0.0, f32::max);
        let h = [40.0, 80.0, 60.0, 30.0, 90.0, 20.0];
        let a = assign(&h, 3);
        assert!(a.windows(2).all(|w| w[0] <= w[1]), "in order");
        assert!(tallest(&h, &a, 3) <= 140.0 + 0.01, "got {a:?}");
    }

    #[test]
    fn two_parts_sit_side_by_side_only_when_both_fit() {
        assert_eq!(split_widths(880.0, 520.0, 300.0, 300.0, 340.0, 24.0), Some((520.0, 336.0)));
        assert_eq!(split_widths(1400.0, 520.0, 300.0, 300.0, 340.0, 24.0), Some((520.0, 340.0)), "the side part never gets wider than it is for");
        assert_eq!(split_widths(623.0, 520.0, 300.0, 300.0, 340.0, 24.0), None);
        assert_eq!(split_widths(230.0, 520.0, 300.0, 300.0, 340.0, 24.0), None, "a side dock stacks");
        // Tight: the main part gives way before the side part does.
        let (l, r) = split_widths(700.0, 520.0, 300.0, 300.0, 340.0, 24.0).unwrap();
        assert_eq!((l, r), (376.0, 300.0));
        assert!(l + r + 24.0 <= 700.0);
    }

    #[test]
    fn palette_ramps_flow_across_the_room_they_have() {
        // A ramp of four chips is 116 wide; the gap between ramps is 20.
        let n = |w: f32| cols_for(w, 116.0, 116.0, 20.0, 4).n;
        assert_eq!(n(190.0), 1, "a side dock: one ramp a row");
        assert_eq!(n(272.0), 2);
        assert_eq!(n(520.0), 3);
        assert_eq!(n(560.0), 4);
        assert_eq!(n(1200.0), 4, "never more than there are ramps");
    }

    #[test]
    fn number_boxes_go_two_to_a_row_in_a_side_dock_and_all_in_one_row_along_the_bottom() {
        let n = |w: f32| cells_per_row(w, 120.0, 8.0, 6);
        assert_eq!(n(190.0), 2, "a narrow side dock");
        assert_eq!(n(440.0), 3);
        assert_eq!(n(700.0), 4, "five would strand one");
        assert_eq!(n(850.0), 6, "a bottom dock beside the right panels");
        assert_eq!(n(900.0), 6, "never more than the set");
        assert_eq!(n(1380.0), 6);
        assert_eq!(n(40.0), 2, "never fewer than two");
    }

    #[test]
    fn compact_rooms_wrap_their_controls() {
        assert!(is_compact(230.0));
        assert!(!is_compact(300.0));
    }
}
