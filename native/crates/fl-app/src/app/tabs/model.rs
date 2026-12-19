//! The list of open drawings, as plain data: which tabs there are, their order, which is in front, what each one shows, and what happens
//! to the order when one is closed. Nothing here touches a drawing; `files/ctl_tabs.rs` keeps the parked drawings and calls these.

use crate::app::files::names::{base_name, dir_name, path_key};

/// What a tab shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabInfo {
    pub name: String,
    pub path: Option<String>,
    pub dirty: bool,
    /// The drawing's own id (a copy made by Save as gets a new one).
    pub doc_id: String,
}

impl TabInfo {
    /// The name the tab shows: the file's name, else the drawing's own name, else "Untitled".
    pub fn shown(&self) -> String {
        crate::app::files::names::document_title(self.path.as_deref(), &self.name)
    }
}

/// One tab: its own number (which never changes while the app runs), what it shows, and the drawing parked behind it (None for the
/// one in front, which lives in the store).
pub struct Tab<P> {
    pub id: u64,
    pub info: TabInfo,
    pub parked: Option<P>,
    /// When it was last in front (bigger is more recent), so the undo budget favours the drawings in use.
    pub used: u64,
}

pub struct TabList<P> {
    pub tabs: Vec<Tab<P>>,
    pub active: usize,
    next_id: u64,
    clock: u64,
}

impl<P> Default for TabList<P> {
    fn default() -> Self {
        Self::new()
    }
}

/// The most tabs open before Frameling says it may slow down.
pub const MANY: usize = 10;

impl<P> TabList<P> {
    /// One tab, in front, with nothing parked.
    pub fn new() -> Self {
        TabList { tabs: vec![Tab { id: 1, info: TabInfo::default(), parked: None, used: 1 }], active: 0, next_id: 2, clock: 1 }
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn front(&self) -> &Tab<P> {
        &self.tabs[self.active]
    }

    pub fn front_mut(&mut self) -> &mut Tab<P> {
        &mut self.tabs[self.active]
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// Adds a tab at the end. It is not brought forward (`activate` does that). Returns its number.
    pub fn push(&mut self, info: TabInfo, parked: Option<P>) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.clock += 1;
        self.tabs.push(Tab { id, info, parked, used: self.clock });
        id
    }

    /// Makes tab `i` the one in front. The caller moves the drawings.
    pub fn activate(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.active = i;
            self.clock += 1;
            self.tabs[i].used = self.clock;
        }
    }

    /// The tab that comes forward after Ctrl+Tab (`1`) or Ctrl+Shift+Tab (`-1`), going round at the ends.
    pub fn step(&self, by: i32) -> usize {
        let n = self.tabs.len() as i32;
        (self.active as i32 + by).rem_euclid(n.max(1)) as usize
    }

    /// Takes tab `i` out. Returns it and the index to bring forward when it was the one in front: the tab that was to its right takes
    /// its place, else the one to its left. None when it is the only tab (the caller leaves a blank one instead).
    pub fn remove(&mut self, i: usize) -> Option<(Tab<P>, usize)> {
        if self.tabs.len() <= 1 || i >= self.tabs.len() {
            return None;
        }
        let gone = self.tabs.remove(i);
        let next = match i.cmp(&self.active) {
            // The one in front went: the one that was to its right now has its index, else the last.
            std::cmp::Ordering::Equal => i.min(self.tabs.len() - 1),
            // One before the front went: the front moved down a place.
            std::cmp::Ordering::Less => self.active - 1,
            std::cmp::Ordering::Greater => self.active,
        };
        self.active = next;
        Some((gone, next))
    }

    /// The tab that already shows this file, if there is one.
    pub fn find_path(&self, path: &str) -> Option<usize> {
        let key = path_key(path);
        self.tabs.iter().position(|t| t.info.path.as_deref().is_some_and(|p| path_key(p) == key))
    }

    /// The tab that shows the drawing with this id.
    pub fn find_doc(&self, doc_id: &str) -> Option<usize> {
        if doc_id.is_empty() {
            return None;
        }
        self.tabs.iter().position(|t| t.info.doc_id == doc_id)
    }

    /// Moves a tab to a new place; the one in front stays in front.
    pub fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() || to >= self.tabs.len() || from == to {
            return;
        }
        let front = self.tabs[self.active].id;
        let t = self.tabs.remove(from);
        self.tabs.insert(to, t);
        self.active = self.index_of(front).unwrap_or(0);
    }

    /// The tabs with unsaved work, in order.
    pub fn unsaved(&self) -> Vec<usize> {
        self.tabs.iter().enumerate().filter(|(_, t)| t.info.dirty).map(|(i, _)| i).collect()
    }

    /// What each tab says. Two tabs with the same name say where they live as well: "Cat (Sarah)".
    pub fn labels(&self) -> Vec<String> {
        let names: Vec<String> = self.tabs.iter().map(|t| t.info.shown()).collect();
        names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let twin = names.iter().enumerate().any(|(j, m)| j != i && m == n);
                match (&self.tabs[i].info.path, twin) {
                    (Some(p), true) => {
                        let folder = base_name(&dir_name(p)).to_string();
                        if folder.is_empty() { n.clone() } else { format!("{n} ({folder})") }
                    }
                    _ => n.clone(),
                }
            })
            .collect()
    }
}

/// How much undo history all the open drawings may hold together: twice what one drawing may.
pub const SHARED_HISTORY_BYTES: usize = 2 * fl_format::history::HISTORY_BYTES;

/// How much undo history each drawing behind the front one may keep, from `total` shared by all: the front drawing's own `front` comes
/// off first, then the drawings behind keep theirs in the order they were last used, the most recent first, until it runs out. `parked`
/// is (when last used, its history's weight); the answer is in the same order.
pub fn parked_budgets(total: usize, front: usize, parked: &[(u64, usize)]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..parked.len()).collect();
    order.sort_by(|a, b| parked[*b].0.cmp(&parked[*a].0));
    let mut left = total.saturating_sub(front);
    let mut out = vec![0; parked.len()];
    for i in order {
        let keep = parked[i].1.min(left);
        out[i] = keep;
        left -= keep;
    }
    out
}

/// Is a drawing untouched and blank, so a file that is opened can take its place (a browser's empty tab)? Never saved, nothing done to
/// it, nothing on it.
pub fn reusable(path: Option<&str>, dirty: bool, has_history: bool, blank: bool) -> bool {
    path.is_none() && !dirty && !has_history && blank
}

/// A name for the list in the palette and the Drawings menu: its place in the row, and the tab's words.
pub fn list_label(i: usize, label: &str, dirty: bool) -> String {
    format!("{}. {}{}", i + 1, label, if dirty { " \u{25cf}" } else { "" })
}

/// What the tab's tooltip says: the file's whole path, or that it has not been saved.
pub fn tooltip(info: &TabInfo) -> String {
    match &info.path {
        Some(p) => p.clone(),
        None => format!("{}\nNot saved yet", info.shown()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(name: &str, path: Option<&str>) -> TabInfo {
        TabInfo { name: name.into(), path: path.map(str::to_string), dirty: false, doc_id: format!("d_{name}") }
    }

    fn list(n: usize) -> TabList<u8> {
        let mut l = TabList::new();
        l.tabs[0].info = info("t0", None);
        for i in 1..n {
            l.push(info(&format!("t{i}"), None), Some(i as u8));
        }
        l
    }

    #[test]
    fn ctrl_tab_goes_round_in_both_directions() {
        let mut l = list(3);
        assert_eq!(l.step(1), 1);
        assert_eq!(l.step(-1), 2, "back from the first goes to the last");
        l.activate(2);
        assert_eq!(l.step(1), 0, "on from the last goes to the first");
        assert_eq!(list(1).step(1), 0, "one tab: nowhere to go");
    }

    #[test]
    fn closing_the_front_tab_brings_the_one_on_its_right_forward_else_the_left() {
        let mut l = list(4);
        l.activate(1);
        let (gone, next) = l.remove(1).unwrap();
        assert_eq!(gone.info.name, "t1");
        assert_eq!((next, l.front().info.name.as_str()), (1, "t2"), "the right-hand one slid into its place");
        l.activate(2);
        let (_, next) = l.remove(2).unwrap();
        assert_eq!((next, l.front().info.name.as_str()), (1, "t2"), "the last one closed: the left-hand one");
    }

    #[test]
    fn closing_another_tab_keeps_the_front_tab_in_front() {
        let mut l = list(4);
        l.activate(2);
        l.remove(0).unwrap();
        assert_eq!(l.front().info.name, "t2");
        assert_eq!(l.active, 1);
        l.remove(2).unwrap();
        assert_eq!(l.front().info.name, "t2");
        assert_eq!(l.active, 1);
    }

    #[test]
    fn the_only_tab_is_never_taken_out() {
        let mut l = list(1);
        assert!(l.remove(0).is_none());
        assert_eq!(l.len(), 1);
    }

    #[test]
    fn a_file_that_is_already_open_is_found_by_its_path() {
        let mut l = list(2);
        l.tabs[1].info = info("cat", Some("/home/x/cat.frameling"));
        assert_eq!(l.find_path("/home/x/cat.frameling"), Some(1));
        assert_eq!(l.find_path("/home/x//cat.frameling"), Some(1), "the same file spelled another way");
        assert_eq!(l.find_path("/home/x/dog.frameling"), None);
        assert_eq!(l.find_doc("d_cat"), Some(1));
        assert_eq!(l.find_doc(""), None);
    }

    #[test]
    fn two_tabs_with_one_name_say_which_folder_they_are_in() {
        let mut l = list(3);
        l.tabs[0].info = info("a", Some("/home/sarah/Cat.frameling"));
        l.tabs[1].info = info("b", Some("/home/shane/Cat.frameling"));
        l.tabs[2].info = info("c", Some("/home/shane/Dog.frameling"));
        assert_eq!(l.labels(), vec!["Cat (sarah)", "Cat (shane)", "Dog"]);
    }

    #[test]
    fn two_unsaved_drawings_with_the_same_name_are_left_alone() {
        let mut l = list(2);
        l.tabs[0].info = info("Untitled", None);
        l.tabs[1].info = info("Untitled", None);
        assert_eq!(l.labels(), vec!["Untitled", "Untitled"]);
    }

    #[test]
    fn moving_a_tab_keeps_the_front_one_in_front() {
        let mut l = list(4);
        l.activate(1);
        l.move_tab(3, 0);
        assert_eq!(l.front().info.name, "t1");
        assert_eq!(l.tabs.iter().map(|t| t.info.name.as_str()).collect::<Vec<_>>(), vec!["t3", "t0", "t1", "t2"]);
    }

    #[test]
    fn the_undo_budget_keeps_the_front_drawing_whole_and_favours_the_drawings_used_last() {
        // 100 in all; the front holds 40, so 60 is left for three behind it.
        let parked = [(1, 30), (5, 25), (3, 20)];
        assert_eq!(parked_budgets(100, 40, &parked), vec![15, 25, 20], "the one used longest ago gives up what is over");
        assert_eq!(parked_budgets(1000, 40, &parked), vec![30, 25, 20], "room for all: nothing changes");
        assert_eq!(parked_budgets(30, 40, &parked), vec![0, 0, 0], "the front alone is over: the rest keep only their last few steps");
        assert!(parked_budgets(100, 0, &[]).is_empty());
    }

    #[test]
    fn coming_to_the_front_marks_a_tab_as_the_most_recently_used() {
        let mut l = list(3);
        l.activate(1);
        l.activate(2);
        l.activate(0);
        assert!(l.tabs[0].used > l.tabs[2].used && l.tabs[2].used > l.tabs[1].used);
    }

    #[test]
    fn unsaved_tabs_are_listed_in_order() {
        let mut l = list(4);
        l.tabs[1].info.dirty = true;
        l.tabs[3].info.dirty = true;
        assert_eq!(l.unsaved(), vec![1, 3]);
    }

    #[test]
    fn only_a_blank_untouched_drawing_is_reused() {
        assert!(reusable(None, false, false, true));
        assert!(!reusable(Some("/a.frameling"), false, false, true), "it has a file");
        assert!(!reusable(None, true, false, true), "unsaved");
        assert!(!reusable(None, false, true, true), "something was done and undone");
        assert!(!reusable(None, false, false, false), "something is drawn on it");
    }

    #[test]
    fn ids_are_never_reused() {
        let mut l = list(2);
        let a = l.push(info("x", None), None);
        l.remove(2).unwrap();
        let b = l.push(info("y", None), None);
        assert_ne!(a, b);
    }

    #[test]
    fn the_list_in_the_palette_numbers_the_tabs_and_marks_unsaved_ones() {
        assert_eq!(list_label(0, "Cat", false), "1. Cat");
        assert_eq!(list_label(2, "Dog", true), "3. Dog \u{25cf}");
    }
}
