//! Picking tiles on a map: a set of cells that can be added to and taken from, moved by whole cells, copied, and put down on the
//! same map or another one. Pure functions of cell arrays, so the tools, the commands and the tests all land the same way.
//!
//! Empty cells can be picked too (so a block keeps its shape when it is copied), but an empty cell never covers anything when it
//! is put down: only tiles land.

use super::cells::{get_cell, in_map};
use std::collections::BTreeSet;

/// A cell on a map: column and row.
pub type Cell = (i64, i64);

/// A set of picked cells.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picked(pub BTreeSet<Cell>);

/// The cells of a rectangle (corners in any order), clipped to the map.
pub fn rect_cells(x0: i64, y0: i64, x1: i64, y1: i64, columns: i64, rows: i64) -> Vec<Cell> {
    let (ax, bx) = (x0.min(x1).max(0), x0.max(x1).min(columns - 1));
    let (ay, by) = (y0.min(y1).max(0), y0.max(y1).min(rows - 1));
    let mut out = Vec::new();
    for y in ay..=by {
        for x in ax..=bx {
            out.push((x, y));
        }
    }
    out
}

impl Picked {
    pub fn contains(&self, c: Cell) -> bool {
        self.0.contains(&c)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Picks the cells of a box too (Shift).
    pub fn add_rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, columns: i64, rows: i64) {
        self.0.extend(rect_cells(x0, y0, x1, y1, columns, rows));
    }

    /// Lets go of the cells of a box (Alt or Ctrl).
    pub fn take_rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, columns: i64, rows: i64) {
        for c in rect_cells(x0, y0, x1, y1, columns, rows) {
            self.0.remove(&c);
        }
    }

    /// The smallest box round the picked cells: left, top, right, bottom (all inclusive).
    pub fn bounds(&self) -> Option<(i64, i64, i64, i64)> {
        let mut it = self.0.iter();
        let first = it.next()?;
        Some(it.fold((first.0, first.1, first.0, first.1), |b, c| (b.0.min(c.0), b.1.min(c.1), b.2.max(c.0), b.3.max(c.1))))
    }

    pub fn shifted(&self, dx: i64, dy: i64) -> Picked {
        Picked(self.0.iter().map(|c| (c.0 + dx, c.1 + dy)).collect())
    }

    /// Every picked cell that is on the map.
    pub fn on_map(&self, columns: i64, rows: i64) -> Picked {
        Picked(self.0.iter().copied().filter(|c| in_map(columns, rows, c.0, c.1)).collect())
    }

    /// The edges round the picked cells, for drawing the outline: from (x, y) to (x2, y2) in cell corners. Edges between two picked cells are left out.
    pub fn outline(&self) -> Vec<(Cell, Cell)> {
        let mut out = Vec::new();
        for &(x, y) in &self.0 {
            if !self.contains((x, y - 1)) {
                out.push(((x, y), (x + 1, y)));
            }
            if !self.contains((x, y + 1)) {
                out.push(((x, y + 1), (x + 1, y + 1)));
            }
            if !self.contains((x - 1, y)) {
                out.push(((x, y), (x, y + 1)));
            }
            if !self.contains((x + 1, y)) {
                out.push(((x + 1, y), (x + 1, y + 1)));
            }
        }
        out
    }
}

/// How far the picked cells can really move: the wanted shift, cut back so the box round them stays on the map.
pub fn clamp_shift(p: &Picked, columns: i64, rows: i64, dx: i64, dy: i64) -> (i64, i64) {
    let Some((l, t, r, b)) = p.bounds() else { return (0, 0) };
    // A pick that already sticks out of the map (the map shrank) can only move back in.
    let lo_x = -l.max(0).min(l);
    let hi_x = (columns - 1 - r).max(0);
    let lo_y = -t.max(0).min(t);
    let hi_y = (rows - 1 - b).max(0);
    (dx.clamp(lo_x.min(hi_x), hi_x.max(lo_x)), dy.clamp(lo_y.min(hi_y), hi_y.max(lo_y)))
}

/// What was picked up: each picked cell on the map and what is in it (0 for an empty one), in reading order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grab {
    pub cells: Vec<(i64, i64, u32)>,
}

impl Grab {
    /// Takes what the picked cells hold.
    pub fn of(cells: &[u32], columns: i64, rows: i64, p: &Picked) -> Grab {
        Grab { cells: p.0.iter().filter(|c| in_map(columns, rows, c.0, c.1)).map(|c| (c.0, c.1, get_cell(cells, columns, rows, c.0, c.1))).collect() }
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// How many real tiles it holds.
    pub fn tile_count(&self) -> usize {
        self.cells.iter().filter(|c| c.2 != 0).count()
    }

    pub fn picked(&self) -> Picked {
        Picked(self.cells.iter().map(|c| (c.0, c.1)).collect())
    }
}

/// Empties the picked cells. Returns how many held a tile.
pub fn clear_picked(cells: &mut [u32], columns: i64, rows: i64, p: &Picked) -> usize {
    let mut n = 0;
    for &(x, y) in &p.0 {
        if in_map(columns, rows, x, y) {
            let i = (y * columns + x) as usize;
            if cells[i] != 0 {
                cells[i] = 0;
                n += 1;
            }
        }
    }
    n
}

/// What to do where a tile would land on one that is already there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overwrite {
    /// The new tile takes the place.
    Replace,
    /// The tile that is there stays, and the new one is not put down.
    Keep,
}

/// What putting a grab down would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    /// The map after.
    pub cells: Vec<u32>,
    /// The tiles that landed, by the cell they were picked up from.
    pub landed: Vec<Cell>,
    /// The tiles that did not (kept out by what was there, or off the edge), by the cell they were picked up from.
    pub left: Vec<Cell>,
    /// How many tiles would cover a different tile that stays on the map.
    pub covered: usize,
    /// How many tiles would fall off the edge of the map.
    pub off_map: usize,
}

/// Puts a grab down on `dest` shifted by (dx, dy). `vacate` is the cells the tiles were picked up from, when this is a move on the same map:
/// each of those is emptied if its tile lands, and is free for another tile to land on meanwhile.
#[allow(clippy::too_many_arguments)]
pub fn place(dest: &[u32], columns: i64, rows: i64, grab: &Grab, dx: i64, dy: i64, vacate: &Picked, mode: Overwrite) -> Placed {
    let tiles: Vec<(i64, i64, u32)> = grab.cells.iter().copied().filter(|c| c.2 != 0).collect();
    let target = |t: &(i64, i64, u32)| (t.0 + dx, t.1 + dy);
    let off = |t: &(i64, i64, u32)| {
        let (x, y) = target(t);
        !in_map(columns, rows, x, y)
    };
    let mut stays: BTreeSet<Cell> = tiles.iter().filter(|t| off(t)).map(|t| (t.0, t.1)).collect();
    // The tiles that stay put because something is in the way can in turn be in the way of others, so go round until nothing changes.
    loop {
        let before = stays.len();
        for t in &tiles {
            let at = (t.0, t.1);
            if stays.contains(&at) {
                continue;
            }
            let (x, y) = target(t);
            let there = get_cell(dest, columns, rows, x, y);
            let freed = vacate.contains((x, y)) && !stays.contains(&(x, y));
            if mode == Overwrite::Keep && there != 0 && !freed {
                stays.insert(at);
            }
        }
        if stays.len() == before {
            break;
        }
    }
    let mut cells = dest.to_vec();
    let mut landed = Vec::new();
    let mut left = Vec::new();
    for t in &tiles {
        if stays.contains(&(t.0, t.1)) {
            left.push((t.0, t.1));
        } else {
            landed.push((t.0, t.1));
        }
    }
    for c in &landed {
        if vacate.contains(*c) && in_map(columns, rows, c.0, c.1) {
            cells[(c.1 * columns + c.0) as usize] = 0;
        }
    }
    let mut covered = 0;
    for t in &tiles {
        if stays.contains(&(t.0, t.1)) && !off(t) {
            // Kept out by what is there.
            covered += 1;
        }
    }
    for t in tiles.iter().filter(|t| !stays.contains(&(t.0, t.1))) {
        let (x, y) = target(t);
        let i = (y * columns + x) as usize;
        if cells[i] != 0 && cells[i] != t.2 {
            covered += 1;
        }
        cells[i] = t.2;
    }
    Placed { cells, landed, left, covered, off_map: tiles.iter().filter(|t| off(t)).count() }
}

/// How many tiles would cover a different tile if they were put down this way (the question asked before a move or a paste).
#[allow(clippy::too_many_arguments)]
pub fn covered_by(dest: &[u32], columns: i64, rows: i64, grab: &Grab, dx: i64, dy: i64, vacate: &Picked) -> usize {
    place(dest, columns, rows, grab, dx, dy, vacate, Overwrite::Replace).covered
}

/// Where a paste lands: the cells it was copied from (0), or a step down and across for each paste when it goes back on the layer it came from,
/// so a paste on top of its own copy is not a paste of nothing.
pub fn paste_shift(same_layer: bool, pastes_so_far: u32) -> (i64, i64) {
    if same_layer {
        let n = i64::from(pastes_so_far) + 1;
        (n, n)
    } else {
        (0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: i64 = 6;
    const H: i64 = 4;

    fn map(f: impl Fn(i64, i64) -> u32) -> Vec<u32> {
        (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).map(|(x, y)| f(x, y)).collect()
    }

    fn at(cells: &[u32], x: i64, y: i64) -> u32 {
        get_cell(cells, W, H, x, y)
    }

    fn pick(x0: i64, y0: i64, x1: i64, y1: i64) -> Picked {
        let mut p = Picked::default();
        p.add_rect(x0, y0, x1, y1, W, H);
        p
    }

    #[test]
    fn a_box_is_clipped_to_the_map_whatever_order_the_corners_come_in() {
        assert_eq!(rect_cells(3, 2, 1, 1, W, H).len(), 6);
        assert_eq!(rect_cells(-5, -5, 1, 1, W, H), vec![(0, 0), (1, 0), (0, 1), (1, 1)]);
        assert!(rect_cells(10, 10, 12, 12, W, H).is_empty());
    }

    #[test]
    fn several_patches_can_be_added_and_taken_from() {
        let mut p = pick(0, 0, 1, 1);
        p.add_rect(4, 2, 5, 3, W, H);
        assert_eq!(p.len(), 8);
        assert_eq!(p.bounds(), Some((0, 0, 5, 3)));
        p.take_rect(1, 1, 4, 2, W, H);
        assert!(!p.contains((1, 1)) && !p.contains((4, 2)));
        assert_eq!(p.len(), 6);
        assert_eq!(Picked::default().bounds(), None);
    }

    #[test]
    fn the_outline_leaves_out_edges_between_picked_cells() {
        let edges = pick(1, 1, 2, 1).outline();
        assert_eq!(edges.len(), 6, "a two cell strip has six outer edges");
        assert_eq!(Picked(BTreeSet::from([(0, 0)])).outline().len(), 4);
        let corner = Picked(BTreeSet::from([(0, 0), (1, 0), (1, 1)]));
        assert_eq!(corner.outline().len(), 8);
    }

    #[test]
    fn a_move_stops_at_the_edge_of_the_map() {
        let p = pick(1, 1, 2, 2);
        assert_eq!(clamp_shift(&p, W, H, 1, 1), (1, 1));
        assert_eq!(clamp_shift(&p, W, H, 10, 10), (3, 1));
        assert_eq!(clamp_shift(&p, W, H, -10, -10), (-1, -1));
        assert_eq!(clamp_shift(&Picked::default(), W, H, 3, 3), (0, 0));
    }

    #[test]
    fn grabbing_keeps_the_shape_with_empty_cells_in_it() {
        let m = map(|x, y| if x == 1 && y == 1 { 7 } else { 0 });
        let g = Grab::of(&m, W, H, &pick(1, 1, 2, 1));
        assert_eq!(g.cells, vec![(1, 1, 7), (2, 1, 0)]);
        assert_eq!(g.tile_count(), 1);
        assert_eq!(g.picked(), pick(1, 1, 2, 1));
    }

    #[test]
    fn a_move_onto_empty_ground_lands_everything_and_empties_where_it_was() {
        let m = map(|x, y| if y == 0 && x < 2 { 5 + x as u32 } else { 0 });
        let p = pick(0, 0, 1, 0);
        let g = Grab::of(&m, W, H, &p);
        let out = place(&m, W, H, &g, 3, 2, &p, Overwrite::Replace);
        assert_eq!((at(&out.cells, 3, 2), at(&out.cells, 4, 2)), (5, 6));
        assert_eq!((at(&out.cells, 0, 0), at(&out.cells, 1, 0)), (0, 0));
        assert_eq!((out.landed.len(), out.left.len(), out.covered, out.off_map), (2, 0, 0, 0));
    }

    #[test]
    fn nudging_a_row_over_itself_covers_nothing() {
        let m = map(|x, y| if y == 0 && x < 3 { 1 + x as u32 } else { 0 });
        let p = pick(0, 0, 2, 0);
        let g = Grab::of(&m, W, H, &p);
        let out = place(&m, W, H, &g, 1, 0, &p, Overwrite::Replace);
        assert_eq!(out.covered, 0);
        assert_eq!((at(&out.cells, 0, 0), at(&out.cells, 1, 0), at(&out.cells, 2, 0), at(&out.cells, 3, 0)), (0, 1, 2, 3));
        assert_eq!(covered_by(&m, W, H, &g, 1, 0, &p), 0);
    }

    #[test]
    fn a_tile_landing_on_a_different_tile_is_counted_and_replace_takes_the_place() {
        let m = map(|x, y| match (x, y) {
            (0, 0) => 1,
            (2, 0) => 9,
            _ => 0,
        });
        let p = pick(0, 0, 0, 0);
        let g = Grab::of(&m, W, H, &p);
        assert_eq!(covered_by(&m, W, H, &g, 2, 0, &p), 1);
        let out = place(&m, W, H, &g, 2, 0, &p, Overwrite::Replace);
        assert_eq!((at(&out.cells, 0, 0), at(&out.cells, 2, 0)), (0, 1));
    }

    #[test]
    fn keep_leaves_what_is_there_and_the_tile_stays_where_it_was() {
        let m = map(|x, y| match (x, y) {
            (0, 0) => 1,
            (1, 0) => 2,
            (2, 0) => 9,
            _ => 0,
        });
        let p = pick(0, 0, 1, 0);
        let g = Grab::of(&m, W, H, &p);
        // Moving right by 1: tile 1 lands on tile 2's old cell (fine), tile 2 lands on the 9 (blocked, so it stays, and tile 1 is then blocked too).
        let out = place(&m, W, H, &g, 1, 0, &p, Overwrite::Keep);
        assert_eq!((at(&out.cells, 0, 0), at(&out.cells, 1, 0), at(&out.cells, 2, 0)), (1, 2, 9));
        assert_eq!((out.landed.len(), out.left.len()), (0, 2));
        // Moving down instead: nothing in the way.
        let down = place(&m, W, H, &g, 0, 1, &p, Overwrite::Keep);
        assert_eq!((at(&down.cells, 0, 1), at(&down.cells, 1, 1), at(&down.cells, 0, 0)), (1, 2, 0));
    }

    #[test]
    fn a_copy_fills_only_the_empty_cells_when_asked_to_keep() {
        let m = map(|x, y| match (x, y) {
            (0, 0) => 1,
            (1, 0) => 2,
            (3, 0) => 9,
            _ => 0,
        });
        let p = pick(0, 0, 1, 0);
        let g = Grab::of(&m, W, H, &p);
        // Copied 3 across: 1 lands on the 9, 2 lands on empty ground.
        let none = Picked::default();
        let out = place(&m, W, H, &g, 3, 0, &none, Overwrite::Keep);
        assert_eq!((at(&out.cells, 3, 0), at(&out.cells, 4, 0)), (9, 2));
        assert_eq!((out.landed, out.left), (vec![(1, 0)], vec![(0, 0)]));
        let rep = place(&m, W, H, &g, 3, 0, &none, Overwrite::Replace);
        assert_eq!((at(&rep.cells, 3, 0), at(&rep.cells, 4, 0)), (1, 2));
        assert_eq!(rep.covered, 1);
        // The copy leaves the originals alone.
        assert_eq!((at(&rep.cells, 0, 0), at(&rep.cells, 1, 0)), (1, 2));
    }

    #[test]
    fn empty_cells_in_a_grab_never_cover_anything() {
        let m = map(|x, y| match (x, y) {
            (0, 0) => 4,
            (3, 0) => 9,
            _ => 0,
        });
        let p = pick(0, 0, 1, 0);
        let g = Grab::of(&m, W, H, &p);
        let out = place(&m, W, H, &g, 3, 0, &Picked::default(), Overwrite::Replace);
        assert_eq!(at(&out.cells, 4, 0), 0);
        assert_eq!(out.covered, 1);
        let other = map(|x, y| if (x, y) == (4, 0) { 8 } else { 0 });
        let out = place(&other, W, H, &g, 3, 0, &Picked::default(), Overwrite::Replace);
        assert_eq!((at(&out.cells, 3, 0), at(&out.cells, 4, 0)), (4, 8), "the blank cell leaves the 8 alone");
        assert_eq!(out.covered, 0);
    }

    #[test]
    fn the_same_tile_on_the_same_tile_covers_nothing() {
        let m = map(|x, y| if (x, y) == (0, 0) || (x, y) == (1, 1) { 3 } else { 0 });
        let g = Grab::of(&m, W, H, &pick(0, 0, 0, 0));
        assert_eq!(covered_by(&m, W, H, &g, 1, 1, &Picked::default()), 0);
    }

    #[test]
    fn tiles_that_would_fall_off_the_edge_are_counted_and_stay() {
        let m = map(|x, y| if (x, y) == (5, 0) { 3 } else { 0 });
        let p = pick(5, 0, 5, 0);
        let g = Grab::of(&m, W, H, &p);
        let out = place(&m, W, H, &g, 1, 0, &p, Overwrite::Replace);
        assert_eq!((out.off_map, out.landed.len(), out.left.len()), (1, 0, 1));
        assert_eq!(out.cells, m);
    }

    #[test]
    fn clearing_the_picked_cells_counts_the_tiles() {
        let mut m = map(|x, _| if x < 2 { 1 } else { 0 });
        let n = clear_picked(&mut m, W, H, &pick(0, 0, 2, 0));
        assert_eq!(n, 2);
        assert_eq!(at(&m, 0, 0), 0);
        assert_eq!(at(&m, 0, 1), 1);
    }

    #[test]
    fn a_paste_steps_when_it_goes_back_on_the_layer_it_came_from() {
        assert_eq!(paste_shift(false, 0), (0, 0));
        assert_eq!(paste_shift(false, 3), (0, 0));
        assert_eq!(paste_shift(true, 0), (1, 1));
        assert_eq!(paste_shift(true, 2), (3, 3));
    }
}
