//! The right-click menus of the dock (`src/ui/dockMenus.ts`): a panel's tab and a floating window's title, as plain data so the mouse
//! and the commands run the same lists. Each entry is an `Act` the dock does when it is picked.

use egui::Pos2;

use super::back::{WindowsBack, panels_back_layout, panels_differ};
use super::drag::split_words;
use super::lock::{LockKind, locked_why};
use super::model::*;
use super::state::DockModel;
use super::ui::{Ask, Dock};

/// What a menu entry does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Place(String, DropTarget),
    JoinGroups(Zone),
    Float(String),
    Rename(Ask),
    ClearName(String),
    ClearFloatName(String),
    PutBack,
    Close(String),
    DockBack(String),
    CloseFloat(String),
    ResizeFloat(String, f64, f64),
    ResetFloatSize(String),
    DockAll,
    Lock(LockKind, bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Item { label: String, act: Act, disabled: bool, why: Option<String> },
    Sep,
    Heading(String),
}

#[derive(Clone, Debug)]
pub struct Menu {
    pub at: Pos2,
    pub items: Vec<Entry>,
}

const ALREADY: &str = "The panels are already the way they come.";

fn item(label: impl Into<String>, act: Act) -> Entry {
    Entry::Item { label: label.into(), act, disabled: false, why: None }
}

fn off(label: impl Into<String>, act: Act, disabled: bool) -> Entry {
    Entry::Item { label: label.into(), act, disabled, why: None }
}

/// Greys the entries a lock stops, each saying why. Separators and headings pass through.
fn when_locked(kind: LockKind, locked: bool, items: Vec<Entry>) -> Vec<Entry> {
    if !locked {
        return items;
    }
    items
        .into_iter()
        .map(|e| match e {
            Entry::Item { label, act, why, .. } => Entry::Item { label, act, disabled: true, why: Some(why.unwrap_or_else(|| locked_why(kind))) },
            other => other,
        })
        .collect()
}

fn lock_item(locked: bool) -> Entry {
    item(format!("{} the panels", if locked { "Unlock" } else { "Lock" }), Act::Lock(LockKind::Panels, !locked))
}

/// True when the panels are not the way this workspace comes: opened, closed, moved, reordered, resized, renamed, or in windows.
pub fn panels_are_changed(m: &DockModel) -> bool {
    panels_differ(&m.state.layout, &m.layout_now(), WindowsBack::Dock)
}

fn put_back_item(m: &DockModel, locked: bool) -> Entry {
    let changed = panels_are_changed(m);
    Entry::Item { label: "Put the panels back".into(), act: Act::PutBack, disabled: !changed, why: if changed || locked { None } else { Some(ALREADY.into()) } }
}

/// What can be done with a panel: where it lives, what it's called, closing it.
pub fn panel_menu(m: &DockModel, dock: &Dock, id: &str) -> Menu {
    let l = &m.state.layout;
    let here = locate(l, id);
    let locked = m.is_locked(LockKind::Panels);
    let zone = match &here {
        Some(Place::Zone { zone, .. }) => Some(*zone),
        _ => None,
    };
    let mut items = vec![item("To move it, drag its tab", Act::PutBack).tap_disabled()];
    if let (Some(zone), Some(at)) = (zone, &here) {
        let group = match at {
            Place::Zone { group, .. } => group.unwrap_or(0),
            _ => 0,
        };
        let count = group_count(&l[zone]);
        let alone = group_tabs(l, at).len() == 1;
        for edge in [Split::Before, Split::After] {
            items.push(off(format!("Move to a new group {}", split_words(zone, edge)), Act::Place(id.into(), DropTarget::Zone { zone, index: None, group: Some(group), split: Some(edge) }), alone || count >= MAX_GROUPS));
        }
        if group > 0 {
            items.push(item(format!("Move into the group {}", split_words(zone, Split::Before)), Act::Place(id.into(), DropTarget::Zone { zone, index: None, group: Some(group - 1), split: None })));
        }
        if group + 1 < count {
            items.push(item(format!("Move into the group {}", split_words(zone, Split::After)), Act::Place(id.into(), DropTarget::Zone { zone, index: None, group: Some(group + 1), split: None })));
        }
        if count > 1 {
            items.push(item("Join this side into one group", Act::JoinGroups(zone)));
        }
    }
    let alone_in_float = matches!(&here, Some(Place::Float(f)) if l.floats.iter().find(|x| &x.id == f).is_some_and(|f| f.tabs.len() == 1));
    items.push(off("Move to its own window", Act::Float(id.into()), alone_in_float));
    let others: Vec<&FloatWin> = l.floats.iter().filter(|f| !f.tabs.iter().any(|t| t == id)).collect();
    if !others.is_empty() {
        items.push(Entry::Sep);
        items.push(Entry::Heading("Group with a window".into()));
        for f in others {
            items.push(item(float_title(l, f, &|x| dock.title_of(l, x)), Act::Place(id.into(), DropTarget::Float { id: f.id.clone(), index: None })));
        }
    }
    items.push(Entry::Sep);
    items.push(item("Rename...", Act::Rename(Ask::Panel(id.into()))));
    if l.names.as_ref().is_some_and(|n| n.contains_key(id)) {
        items.push(item("Use its own name again", Act::ClearName(id.into())));
    }
    items.push(Entry::Sep);
    items.push(put_back_item(m, locked));
    items.push(Entry::Sep);
    items.push(item(format!("Close {}", dock.title_of(l, id)), Act::Close(id.into())));
    let mut out = vec![Entry::Heading(dock.title_of(l, id)), lock_item(locked), Entry::Sep];
    out.extend(when_locked(LockKind::Panels, locked, items));
    Menu { at: Pos2::ZERO, items: out }
}

/// What can be done with a window: rename it, dock it somewhere, close it.
pub fn float_menu(m: &DockModel, dock: &Dock, float_id: &str) -> Menu {
    let l = &m.state.layout;
    let Some(f) = l.floats.iter().find(|x| x.id == float_id) else { return Menu { at: Pos2::ZERO, items: vec![] } };
    let locked = m.is_locked(LockKind::Panels);
    let id = float_id.to_string();
    let mut items = vec![item("Rename window...", Act::Rename(Ask::Float(id.clone())))];
    if f.name.is_some() {
        items.push(item("Name it after its panel again", Act::ClearFloatName(id.clone())));
    }
    items.extend([
        Entry::Sep,
        item("Make it bigger", Act::ResizeFloat(id.clone(), 64.0, 48.0)),
        item("Make it smaller", Act::ResizeFloat(id.clone(), -64.0, -48.0)),
        item("Back to the usual size", Act::ResetFloatSize(id.clone())),
        Entry::Sep,
        item("Dock back where it started", Act::DockBack(id.clone())),
        Entry::Sep,
        put_back_item(m, locked),
        Entry::Sep,
        item("Close window", Act::CloseFloat(id.clone())),
        off("Dock every window back", Act::DockAll, l.floats.len() < 2),
    ]);
    let head = float_title(l, f, &|x| dock.title_of(l, x));
    let mut out = vec![Entry::Heading(head), lock_item(locked), Entry::Sep];
    out.extend(when_locked(LockKind::Panels, locked, items));
    Menu { at: Pos2::ZERO, items: out }
}

trait TapDisabled {
    fn tap_disabled(self) -> Self;
}
impl TapDisabled for Entry {
    /// A line that only says something (it does nothing when picked).
    fn tap_disabled(self) -> Self {
        match self {
            Entry::Item { label, act, why, .. } => Entry::Item { label, act, disabled: true, why },
            e => e,
        }
    }
}

impl Dock {
    /// Does what a picked menu entry says.
    pub fn run_act(&mut self, shell: &mut crate::app::shell::Shell, act: Act) {
        use super::lock::Doing;
        match act {
            Act::Place(id, to) => {
                self.model.borrow_mut().place_panel(&id, &to);
            }
            Act::JoinGroups(z) => self.model.borrow_mut().join_groups(z),
            Act::Float(id) => {
                let at = self.st.menu_float_at();
                self.model.borrow_mut().float_panel(&id, at);
            }
            Act::Rename(ask) => {
                if !self.refuse(shell, Doing::Arrange) {
                    *self.shared.ask.borrow_mut() = Some(ask);
                }
            }
            Act::ClearName(id) => self.model.borrow_mut().rename_panel(&id, ""),
            Act::ClearFloatName(id) => self.model.borrow_mut().rename_float(&id, ""),
            Act::PutBack => self.put_panels_back(shell),
            Act::Close(id) => self.model.borrow_mut().hide_panel(&id),
            Act::DockBack(id) => self.model.borrow_mut().dock_float_back(&id),
            Act::CloseFloat(id) => self.model.borrow_mut().close_float_window(&id),
            Act::ResizeFloat(id, dw, dh) => {
                self.model.borrow_mut().resize_float_by(&id, dw, dh);
            }
            Act::ResetFloatSize(id) => {
                self.model.borrow_mut().reset_float_size(&id);
            }
            Act::DockAll => self.model.borrow_mut().dock_everything_back(),
            Act::Lock(k, on) => self.model.borrow_mut().set_lock(k, on),
        }
    }

    /// Puts this workspace's panels back the way it comes: which are open, which group each is in, the order of the tabs, the size of
    /// each side and group, and every name. Panels in windows of their own are docked too.
    pub fn put_panels_back(&mut self, shell: &mut crate::app::shell::Shell) {
        if self.refuse(shell, super::lock::Doing::Reset) {
            return;
        }
        let (target, differs) = {
            let m = self.model.borrow();
            let t = m.layout_now();
            let d = panels_differ(&m.state.layout, &t, WindowsBack::Dock);
            (t, d)
        };
        if !differs {
            shell.say(ALREADY.into());
            return;
        }
        self.model.borrow_mut().set_panel_layout(|now| panels_back_layout(now, &target, WindowsBack::Dock));
        shell.say("The panels are back the way they come.".into());
    }
}
