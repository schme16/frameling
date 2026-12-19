//! Swipe to set: press a row's eye, lock or onion skin button and drag up or down, and every row the pointer passes takes the state the
//! first one went to. Plain data here, so the panel only feeds it rows and pointer positions.

use super::rows::Row;
use std::collections::HashSet;

/// The button column a swipe runs down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Col {
    Eye,
    Lock,
    Onion,
}

/// A row's state in one column. A pair with one half shown and one hidden is `Mixed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum St {
    On,
    Off,
    Mixed,
}

impl St {
    fn of(on: bool) -> St {
        if on {
            St::On
        } else {
            St::Off
        }
    }
}

/// The state a row shows in a column, or None when the row has no such button (a folder has only an eye, a pair no onion skin button).
pub fn state(row: &Row, col: Col) -> Option<St> {
    match row {
        Row::Folder { visible, .. } => (col == Col::Eye).then_some(St::of(*visible)),
        Row::Layer(l) => match l.half.as_deref() {
            Some(h) => {
                let both = |a: bool, b: bool| if a == b { St::of(a) } else { St::Mixed };
                match col {
                    Col::Eye => Some(both(l.visible, h.visible)),
                    Col::Lock => Some(both(l.locked, h.locked)),
                    Col::Onion => None,
                }
            }
            None => Some(St::of(match col {
                Col::Eye => l.visible,
                Col::Lock => l.locked,
                Col::Onion => l.onion,
            })),
        },
    }
}

/// One row as a swipe sees it: its id, and its state in the swipe's column (None: no such button on it).
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub id: String,
    pub st: Option<St>,
}

/// The Layers panel's rows as slots for one column.
pub fn slots(rows: &[Row], col: Col) -> Vec<Slot> {
    rows.iter().map(|r| Slot { id: row_id(r).to_string(), st: state(r, col) }).collect()
}

/// The state a press sets: anything not fully on turns on (a half-shown pair shows both), as a click on the button does.
pub fn press_sets(st: St) -> bool {
    st != St::On
}

/// One swipe under way.
#[derive(Debug)]
pub struct Swipe {
    pub col: Col,
    /// What every row passed over becomes.
    pub on: bool,
    /// The row the pointer was last over.
    last: usize,
    /// The ids already set, so a row is set once however often the pointer comes back over it.
    done: HashSet<String>,
}

pub fn row_id(row: &Row) -> &str {
    match row {
        Row::Folder { id, .. } => id,
        Row::Layer(l) => &l.id,
    }
}

impl Swipe {
    /// Starts on row `at`, which the press has already set to `on`.
    pub fn new(col: Col, on: bool, at: usize, id: &str) -> Swipe {
        Swipe { col, on, last: at, done: HashSet::from([id.to_string()]) }
    }

    /// How many rows the swipe has set, the first included.
    pub fn count(&self) -> usize {
        self.done.len()
    }

    /// The pointer is now over row `at`: the rows from the last one to here (so a quick flick misses none) that still need setting, in order.
    pub fn pass(&mut self, at: usize, rows: &[Slot]) -> Vec<usize> {
        if rows.is_empty() {
            return Vec::new();
        }
        let at = at.min(rows.len() - 1);
        let span: Vec<usize> = if at >= self.last { (self.last..=at).collect() } else { (at..=self.last).rev().collect() };
        self.last = at;
        let want = St::of(self.on);
        let mut out = Vec::new();
        for i in span {
            let r = &rows[i];
            let Some(now) = r.st else { continue };
            if !self.done.insert(r.id.clone()) {
                continue;
            }
            if now != want {
                out.push(i);
            }
        }
        out
    }
}

/// The row under a point `dy` below the top of the list, held to the list so dragging past either end still reaches the end row.
pub fn row_at(dy: f32, row_h: f32, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    ((dy / row_h).floor().max(0.0) as usize).min(n - 1)
}

/// The name of the whole swipe in Undo.
pub fn label(col: Col, on: bool, n: usize) -> &'static str {
    match (col, on, n > 1) {
        (Col::Eye, true, false) => "Show layer",
        (Col::Eye, false, false) => "Hide layer",
        (Col::Lock, true, false) => "Lock layer",
        (Col::Lock, false, false) => "Unlock layer",
        (Col::Onion, true, false) => "Show layer in onion skin",
        (Col::Onion, false, false) => "Leave layer out of onion skin",
        (Col::Eye, true, true) => "Show layers",
        (Col::Eye, false, true) => "Hide layers",
        (Col::Lock, true, true) => "Lock layers",
        (Col::Lock, false, true) => "Unlock layers",
        (Col::Onion, true, true) => "Show layers in onion skin",
        (Col::Onion, false, true) => "Leave layers out of onion skin",
    }
}

#[cfg(test)]
mod tests {
    use super::super::rows::{LayerRow, Row};
    use super::*;

    fn layer(id: &str, visible: bool, locked: bool, onion: bool) -> Row {
        Row::Layer(LayerRow {
            id: id.into(),
            name: id.into(),
            kind: "vector".into(),
            depth: 0,
            visible,
            locked,
            onion,
            reference: false,
            mask: None,
            clip: false,
            opacity: 1.0,
            blend: "normal".into(),
            rig: false,
            pair: None,
            folder: None,
            half: None,
        })
    }

    fn folder(id: &str, visible: bool) -> Row {
        Row::Folder { id: id.into(), name: id.into(), depth: 0, open: true, visible }
    }

    #[test]
    fn sets_only_rows_not_already_there() {
        let rows = vec![layer("a", false, false, true), layer("b", true, false, true), layer("c", false, false, true), layer("d", true, false, true)];
        // Pressed a's eye: a was shown, now hidden. Dragging to d hides b and d; c is hidden already.
        let mut sw = Swipe::new(Col::Eye, false, 0, row_id(&rows[0]));
        assert_eq!(sw.pass(3, &slots(&rows, sw.col)), vec![1, 3]);
        assert_eq!(sw.count(), 4);
    }

    #[test]
    fn coming_back_never_flips_a_row() {
        let rows = vec![layer("a", true, false, true), layer("b", true, false, true), layer("c", true, false, true)];
        let mut sw = Swipe::new(Col::Lock, true, 0, row_id(&rows[0]));
        assert_eq!(sw.pass(1, &slots(&rows, sw.col)), vec![1]);
        assert!(sw.pass(0, &slots(&rows, sw.col)).is_empty());
        assert!(sw.pass(1, &slots(&rows, sw.col)).is_empty());
        assert_eq!(sw.pass(2, &slots(&rows, sw.col)), vec![2]);
    }

    #[test]
    fn a_quick_flick_misses_no_row_and_works_upwards() {
        let rows = vec![layer("a", true, false, true), layer("b", true, false, true), layer("c", true, false, true), layer("d", true, false, true)];
        let mut sw = Swipe::new(Col::Onion, false, 3, row_id(&rows[3]));
        assert_eq!(sw.pass(0, &slots(&rows, sw.col)), vec![2, 1, 0]);
    }

    #[test]
    fn each_column_on_its_own() {
        // Locks only: the eyes and onion skins are left as they are.
        let rows = vec![layer("a", false, false, false), layer("b", true, true, true)];
        let mut sw = Swipe::new(Col::Lock, true, 0, row_id(&rows[0]));
        assert!(sw.pass(1, &slots(&rows, sw.col)).is_empty());
        let mut sw = Swipe::new(Col::Onion, true, 0, row_id(&rows[0]));
        assert!(sw.pass(1, &slots(&rows, sw.col)).is_empty());
        let mut sw = Swipe::new(Col::Eye, true, 0, row_id(&rows[0]));
        assert!(sw.pass(1, &slots(&rows, sw.col)).is_empty());
        let mut sw = Swipe::new(Col::Eye, false, 0, row_id(&rows[0]));
        assert_eq!(sw.pass(1, &slots(&rows, sw.col)), vec![1]);
    }

    #[test]
    fn folders_take_the_eye_and_are_skipped_for_the_rest() {
        let rows = vec![layer("a", true, false, true), folder("f", true), layer("b", true, false, true)];
        let mut sw = Swipe::new(Col::Eye, false, 0, row_id(&rows[0]));
        assert_eq!(sw.pass(2, &slots(&rows, sw.col)), vec![1, 2]);
        let mut sw = Swipe::new(Col::Lock, true, 0, row_id(&rows[0]));
        assert_eq!(sw.pass(2, &slots(&rows, sw.col)), vec![2]);
    }

    #[test]
    fn a_half_shown_pair_is_set_whole() {
        let Row::Layer(mut p) = layer("p", true, false, true) else { unreachable!() };
        let Row::Layer(h) = layer("q", false, false, true) else { unreachable!() };
        p.half = Some(Box::new(h));
        let rows = vec![layer("a", false, false, true), Row::Layer(p)];
        assert_eq!(state(&rows[1], Col::Eye), Some(St::Mixed));
        assert_eq!(state(&rows[1], Col::Onion), None);
        let mut sw = Swipe::new(Col::Eye, false, 0, row_id(&rows[0]));
        assert_eq!(sw.pass(1, &slots(&rows, sw.col)), vec![1]);
    }

    #[test]
    fn a_press_turns_on_anything_not_fully_on() {
        assert!(press_sets(St::Off));
        assert!(press_sets(St::Mixed));
        assert!(!press_sets(St::On));
    }

    #[test]
    fn rows_under_the_pointer() {
        assert_eq!(row_at(-40.0, 36.0, 5), 0);
        assert_eq!(row_at(37.0, 36.0, 5), 1);
        assert_eq!(row_at(9999.0, 36.0, 5), 4);
        assert_eq!(row_at(10.0, 36.0, 0), 0);
    }

    #[test]
    fn undo_names() {
        assert_eq!(label(Col::Eye, false, 1), "Hide layer");
        assert_eq!(label(Col::Eye, false, 3), "Hide layers");
        assert_eq!(label(Col::Lock, true, 2), "Lock layers");
    }
}
