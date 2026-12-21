//! Choosing several tiles in the Tileset panel at once, so one action can do them all: Ctrl+click adds or takes away one, Shift+click takes
//! the run from the last one clicked. The tile you paint with (the brush) stays the one clicked last. All of it is plain functions of the
//! tile order, so the panel, the commands and the tests agree.

/// The tiles chosen together, beside the one you paint with.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TileSel {
    /// Keys of the chosen tiles. Empty or one means "just the tile you paint with".
    pub keys: Vec<u32>,
    /// Where a Shift+click starts its run: the tile clicked last without Shift.
    pub anchor: u32,
}

impl TileSel {
    /// The chosen tiles that are still in the set, in the order of the set. Fewer than two means there is no group.
    pub fn group(&self, order: &[u32]) -> Vec<u32> {
        let g: Vec<u32> = order.iter().copied().filter(|k| self.keys.contains(k)).collect();
        if g.len() >= 2 { g } else { Vec::new() }
    }

    /// Is there a group of two or more?
    pub fn is_group(&self, order: &[u32]) -> bool {
        !self.group(order).is_empty()
    }

    /// Is this tile one of a group?
    pub fn has(&self, order: &[u32], key: u32) -> bool {
        self.group(order).contains(&key)
    }

    /// The tiles an action works on: the group, else the tile you paint with, else none.
    pub fn targets(&self, order: &[u32], brush: u32) -> Vec<u32> {
        let g = self.group(order);
        if !g.is_empty() {
            g
        } else if order.contains(&brush) {
            vec![brush]
        } else {
            Vec::new()
        }
    }

    pub fn clear(&mut self) {
        self.keys.clear();
    }

    /// Drops keys that are no longer in the set, and a group that has shrunk to one tile. Says whether anything changed.
    pub fn tidy(&mut self, order: &[u32]) -> bool {
        let before = self.keys.clone();
        let g = self.group(order);
        self.keys = g;
        before != self.keys
    }

    /// A click on a tile, with the keys held. Returns the tile to paint with afterwards.
    pub fn click(&mut self, order: &[u32], brush: u32, key: u32, ctrl: bool, shift: bool) -> u32 {
        if !order.contains(&key) {
            return brush;
        }
        let current = self.targets(order, brush);
        if shift {
            let from = [self.anchor, brush].into_iter().find_map(|k| order.iter().position(|x| *x == k)).or_else(|| order.iter().position(|x| *x == key)).unwrap_or(0);
            let to = order.iter().position(|x| *x == key).unwrap_or(0);
            let (lo, hi) = (from.min(to), from.max(to));
            let mut set: Vec<u32> = if ctrl { current } else { Vec::new() };
            for k in &order[lo..=hi] {
                if !set.contains(k) {
                    set.push(*k);
                }
            }
            if self.anchor == 0 || !order.contains(&self.anchor) {
                self.anchor = order[from];
            }
            return self.finish(order, set, key);
        }
        if ctrl {
            let mut set = current;
            self.anchor = key;
            if let Some(p) = set.iter().position(|k| *k == key) {
                if set.len() == 1 {
                    return brush;
                }
                set.remove(p);
                let next = if brush == key { *order.iter().rev().find(|k| set.contains(k)).unwrap_or(&key) } else { brush };
                return self.finish(order, set, next);
            }
            set.push(key);
            return self.finish(order, set, key);
        }
        self.keys.clear();
        self.anchor = key;
        key
    }

    /// Everything in the set. The brush stays where it is, or is the first tile when there was none.
    pub fn select_all(&mut self, order: &[u32], brush: u32) -> u32 {
        self.keys = order.to_vec();
        if order.contains(&brush) { brush } else { order.first().copied().unwrap_or(0) }
    }

    /// The chosen tiles become exactly these (a group when there are two or more), with `brush` as the last one.
    pub fn set(&mut self, order: &[u32], keys: &[u32], brush: u32) {
        self.keys = keys.to_vec();
        self.anchor = brush;
        self.tidy(order);
    }

    fn finish(&mut self, order: &[u32], set: Vec<u32>, brush: u32) -> u32 {
        self.keys = set;
        self.tidy(order);
        brush
    }
}

/// "Duplicate 3 tiles", "Flip 2 tiles across": the undo label of an action on many tiles. `tail` goes after the count.
pub fn many_label(verb: &str, n: usize, tail: &str) -> String {
    format!("{verb} {n} tiles{tail}")
}

/// One row of the menu a group of tiles has: its id and its words.
pub const GROUP_ACTIONS: [(&str, &str); 6] = [
    ("dup", "Duplicate"),
    ("dupX", "Duplicate flipped across"),
    ("dupY", "Duplicate flipped up and down"),
    ("flipX", "Flip across"),
    ("flipY", "Flip up and down"),
    ("delete", "Delete"),
];

#[cfg(test)]
mod tests {
    use super::*;

    const ORDER: [u32; 6] = [10, 11, 12, 13, 14, 15];

    #[test]
    fn a_plain_click_goes_back_to_one_tile() {
        let mut s = TileSel { keys: vec![10, 12], anchor: 12 };
        assert_eq!(s.click(&ORDER, 12, 14, false, false), 14);
        assert!(!s.is_group(&ORDER));
        assert_eq!(s.anchor, 14);
        assert_eq!(s.targets(&ORDER, 14), vec![14]);
    }

    #[test]
    fn ctrl_click_adds_and_takes_away() {
        let mut s = TileSel::default();
        let b = s.click(&ORDER, 11, 13, true, false);
        assert_eq!((b, s.group(&ORDER)), (13, vec![11, 13]));
        let b = s.click(&ORDER, b, 10, true, false);
        assert_eq!((b, s.group(&ORDER)), (10, vec![10, 11, 13]));
        // Taking away the brush tile hands the brush to the last one left.
        let b = s.click(&ORDER, b, 10, true, false);
        assert_eq!((b, s.group(&ORDER)), (13, vec![11, 13]));
        // Taking away another keeps the brush; down to one is no group.
        let b = s.click(&ORDER, b, 11, true, false);
        assert_eq!((b, s.group(&ORDER)), (13, vec![]));
        assert_eq!(s.targets(&ORDER, b), vec![13]);
    }

    #[test]
    fn ctrl_click_on_the_only_tile_keeps_it() {
        let mut s = TileSel::default();
        assert_eq!(s.click(&ORDER, 12, 12, true, false), 12);
        assert_eq!(s.targets(&ORDER, 12), vec![12]);
    }

    #[test]
    fn shift_click_takes_the_run_from_the_last_click() {
        let mut s = TileSel::default();
        let b = s.click(&ORDER, 0, 11, false, false);
        let b = s.click(&ORDER, b, 14, false, true);
        assert_eq!((b, s.group(&ORDER)), (14, vec![11, 12, 13, 14]));
        // Going back the other way replaces the run, from the same start.
        let b = s.click(&ORDER, b, 10, false, true);
        assert_eq!((b, s.group(&ORDER)), (10, vec![10, 11]));
    }

    #[test]
    fn shift_click_starts_from_the_brush_when_nothing_was_clicked_yet() {
        let mut s = TileSel::default();
        let b = s.click(&ORDER, 13, 11, false, true);
        assert_eq!((b, s.group(&ORDER)), (11, vec![11, 12, 13]));
    }

    #[test]
    fn ctrl_shift_adds_a_run_to_what_is_there() {
        let mut s = TileSel::default();
        let b = s.click(&ORDER, 0, 10, false, false);
        let b = s.click(&ORDER, b, 14, true, false);
        let b = s.click(&ORDER, b, 15, true, true);
        assert_eq!((b, s.group(&ORDER)), (15, vec![10, 14, 15]));
    }

    #[test]
    fn a_click_on_a_tile_that_is_not_there_changes_nothing() {
        let mut s = TileSel { keys: vec![10, 11], anchor: 10 };
        assert_eq!(s.click(&ORDER, 10, 99, true, false), 10);
        assert_eq!(s.group(&ORDER), vec![10, 11]);
    }

    #[test]
    fn the_group_follows_the_set_when_tiles_go() {
        let mut s = TileSel { keys: vec![11, 13, 14], anchor: 11 };
        assert_eq!(s.group(&[10, 11, 13]), vec![11, 13]);
        assert_eq!(s.group(&[10, 11]), Vec::<u32>::new());
        assert!(s.tidy(&[10, 11, 14, 13]));
        assert_eq!(s.keys, vec![11, 14, 13]);
        assert!(s.tidy(&[10]));
        assert!(s.keys.is_empty());
    }

    #[test]
    fn the_group_is_in_the_order_of_the_set_not_the_order_clicked() {
        let s = TileSel { keys: vec![14, 10, 12], anchor: 14 };
        assert_eq!(s.group(&ORDER), vec![10, 12, 14]);
        assert!(s.has(&ORDER, 12) && !s.has(&ORDER, 11));
    }

    #[test]
    fn select_all_and_set() {
        let mut s = TileSel::default();
        assert_eq!(s.select_all(&ORDER, 0), 10);
        assert_eq!(s.group(&ORDER), ORDER.to_vec());
        assert_eq!(s.select_all(&ORDER, 13), 13);
        s.set(&ORDER, &[11], 11);
        assert!(!s.is_group(&ORDER));
        assert_eq!(s.select_all(&[], 0), 0);
    }

    #[test]
    fn targets_with_no_tiles_are_none() {
        assert!(TileSel::default().targets(&[], 0).is_empty());
        assert!(TileSel::default().targets(&ORDER, 99).is_empty());
    }

    #[test]
    fn labels_say_how_many() {
        assert_eq!(many_label("Duplicate", 3, ""), "Duplicate 3 tiles");
        assert_eq!(many_label("Flip", 2, " across"), "Flip 2 tiles across");
    }

    #[test]
    fn the_group_menu_leaves_out_what_only_means_one_tile() {
        let ids: Vec<&str> = GROUP_ACTIONS.iter().map(|a| a.0).collect();
        for single in ["edit", "rename", "earlier", "later"] {
            assert!(!ids.contains(&single));
        }
        assert_eq!(ids.len(), 6);
    }
}
