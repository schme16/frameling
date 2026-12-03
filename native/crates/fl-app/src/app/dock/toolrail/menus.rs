//! The tool rail's right-click menus (`toolMenu`, `groupMenu` and `toolsMenu` in `toolRail.ts` and `dockMenus.ts`) and what their
//! entries do. Each entry is a `RailAct` the dock does when it is picked.

use egui::Pos2;

use super::arrange::*;
use super::plan::Plan;
use crate::app::dock::lock::{Doing, LockKind, locked_why};
use crate::app::dock::menus::{Act, Entry, Menu};
use crate::app::dock::model::{ToolsPlace, Zone};
use crate::app::dock::ui::{Ask, Dock};
use crate::app::prefs::fields::ToolRail;

/// What a rail menu entry does.
#[derive(Clone, Debug, PartialEq)]
pub enum RailAct {
    Move(String, ToolPlace),
    Away(String),
    Divide(String),
    Join(String, String),
    Fold(String, bool),
    NameGroup(String),
    UsualName(String),
    /// Puts every tool back on the rail (or one).
    Show(Option<String>),
    PutBack,
    DockBack(Zone),
    Style,
    /// Opens or closes the Change the tools panel.
    Builder,
    Lock(bool),
    /// A line that is there to say something.
    Nothing,
}

fn item(label: impl Into<String>, act: RailAct) -> Entry {
    Entry::Item { label: label.into(), act: Act::Rail(act), disabled: false, why: None }
}

fn off(label: impl Into<String>, act: RailAct, disabled: bool) -> Entry {
    Entry::Item { label: label.into(), act: Act::Rail(act), disabled, why: None }
}

fn note(label: impl Into<String>, why: &str) -> Entry {
    Entry::Item { label: label.into(), act: Act::Rail(RailAct::Nothing), disabled: true, why: Some(why.into()) }
}

fn when_locked(locked: bool, items: Vec<Entry>) -> Vec<Entry> {
    if !locked {
        return items;
    }
    items
        .into_iter()
        .map(|e| match e {
            Entry::Item { label, act, why, .. } => Entry::Item { label, act, disabled: true, why: Some(why.unwrap_or_else(|| locked_why(LockKind::Tools))) },
            other => other,
        })
        .collect()
}

const WHERE: [(Zone, &str); 4] = [(Zone::Left, "the left"), (Zone::Right, "the right"), (Zone::Top, "the top"), (Zone::Bottom, "the bottom")];

impl Dock {
    /// The menu for one tool: where to move it, putting it away, dividing and folding its group.
    fn tool_menu_items(&self, plan: &Plan, id: &str) -> Vec<Entry> {
        let groups = &plan.whole;
        let here = groups.iter().find(|g| g.tools.iter().any(|t| t == id));
        let label = self.rail.table.by_id.get(id).map(|t| t.label.clone()).unwrap_or_else(|| id.to_string());
        let mut items = vec![Entry::Heading(label)];
        for g in groups {
            items.push(off(format!("Move to {}", group_name(g, groups)), RailAct::Move(id.into(), ToolPlace::Group { group: g.id.clone(), before: None }), here.is_some_and(|h| h.id == g.id)));
        }
        items.push(off("Move to a new group", RailAct::Move(id.into(), ToolPlace::NewGroupAt(groups.len() as i64)), here.is_some_and(|h| h.tools.len() == 1)));
        let first = here.is_none_or(|h| h.tools.iter().find(|t| plan.visible(t)).is_some_and(|t| t == id));
        items.push(Entry::Sep);
        items.push(off("Start a new group here", RailAct::Divide(id.into()), first));
        if let Some(h) = here {
            items.push(off("Join the group above", self.join_act(plan, &h.id), plan.group_above(&h.id).is_none()));
            items.push(off(if h.fold { "Show every tool in this group" } else { "Fold this group into one button" }, RailAct::Fold(h.id.clone(), !h.fold), plan.stacked()));
        }
        items.push(item("Hide this tool", RailAct::Away(id.into())));
        if let Some(h) = here {
            items.push(Entry::Sep);
            items.push(item(format!("Rename {}...", group_name(h, groups)), RailAct::NameGroup(h.id.clone())));
        }
        items
    }

    fn join_act(&self, plan: &Plan, gid: &str) -> RailAct {
        RailAct::Join(gid.into(), plan.group_above(gid).map(|g| g.id.clone()).unwrap_or_default())
    }

    /// The menu for a group: its name, folding it, joining it.
    fn group_menu_items(&self, plan: &Plan, gid: &str) -> Vec<Entry> {
        let groups = &plan.whole;
        let Some(g) = groups.iter().find(|g| g.id == gid) else { return vec![] };
        let mut items = vec![Entry::Heading(group_name(g, groups)), item("Rename group...", RailAct::NameGroup(gid.into()))];
        if has_own_name(g, groups) {
            items.push(item("Use the usual name again", RailAct::UsualName(gid.into())));
        }
        items.push(Entry::Sep);
        items.push(off(if g.fold { "Show every tool in this group" } else { "Fold this group into one button" }, RailAct::Fold(gid.into(), !g.fold), plan.stacked()));
        items.push(off("Join the group above", self.join_act(plan, gid), plan.group_above(gid).is_none()));
        items
    }

    /// The menu for the whole rail.
    fn tools_menu_items(&self, plan: &Plan, env_changed: bool) -> Vec<Entry> {
        let m = self.model.borrow();
        let l = m.layout();
        let locked = m.is_locked(LockKind::Tools);
        let home = crate::app::dock::model::tools_home(l);
        let mut rest = vec![if l.tools.place == ToolsPlace::Float { item(format!("Dock them back on {}", WHERE.iter().find(|w| w.0 == home).map_or("the left", |w| w.1)), RailAct::DockBack(home)) } else { note("To move them, drag the grip", "") }];
        rest.push(Entry::Sep);
        rest.push(item("Change the tools...", RailAct::Builder));
        rest.push(off("Reset tools to defaults", RailAct::PutBack, !env_changed));
        let mut items = vec![Entry::Heading("Tools".into()), item(format!("{} the tools", if locked { "Unlock" } else { "Lock" }), RailAct::Lock(!locked)), Entry::Sep];
        items.extend(if locked { when_locked(true, rest) } else { rest });
        items.push(item(if plan.set.style == super::width::RailStyle::Two { "Show one button per group" } else { "Show every tool, two wide" }, RailAct::Style));
        items
    }

    /// Opens the rail's menu at a point: for a tool, for a group, or for the rail as a whole.
    pub fn rail_menu_at(&mut self, at: Pos2, plan: &Plan, tool: Option<&str>, group: Option<&str>) {
        let locked = self.model.borrow().is_locked(LockKind::Tools);
        let changed = self.rail_is_changed_with(plan);
        let mut items = match (tool, group) {
            (Some(t), _) => when_locked(locked, self.tool_menu_items(plan, t)),
            (None, Some(g)) => when_locked(locked, self.group_menu_items(plan, g)),
            _ => vec![],
        };
        if !items.is_empty() {
            items.push(Entry::Sep);
        }
        items.extend(self.tools_menu_items(plan, changed));
        self.st.menu = Some(Menu { at, items });
    }

    /// True when the rail is not as it comes: moved, named, hidden or folded tools, a button size, names or style set, or its width pulled.
    pub fn rail_is_changed_with(&self, plan: &Plan) -> bool {
        let m = self.model.borrow();
        let mine = m.state.rails.as_ref().is_some_and(|r| r.contains_key(&m.state.workspace_id));
        let wide = m.state.rail_widths.as_ref().is_some_and(|r| r.contains_key(&m.state.workspace_id));
        let d = crate::app::shell::prefs::Prefs::default();
        let _ = d;
        mine || wide || plan.set.names != true || plan.set.size != super::width::RailSize::Medium || plan.set.style != super::width::RailStyle::Two || plan.set.grey
    }

    /// Does what a picked rail menu entry says.
    pub fn run_rail_act(&mut self, shell: &mut crate::app::shell::Shell, act: RailAct) {
        let mates = slot_mates(&self.rail.table.refs);
        let label = |d: &Dock, id: &str| d.rail.table.by_id.get(id).map(|t| t.label.clone()).unwrap_or_else(|| id.to_string());
        match act {
            RailAct::Move(id, to) => {
                let l = label(self, &id);
                let was_away = self.current_groups().iter().any(|g| g.is_hidden(&id));
                if self.arrange(shell, |g| move_tool(g, &id, &to, Some(&mates))) {
                    shell.say(format!("{l} {}.", if was_away { "is back" } else { "moved" }));
                }
            }
            RailAct::Away(id) => {
                let l = label(self, &id);
                if self.arrange(shell, |g| hide_tool(g, &id, &mates)) {
                    shell.say(format!("{l} put away. It comes back from the tools menu."));
                }
            }
            RailAct::Divide(id) => {
                let l = label(self, &id);
                if self.arrange(shell, |g| start_group_at(g, &id, &mates)) {
                    shell.say(format!("New group started at {l}."));
                }
            }
            RailAct::Join(gid, up) => {
                if !up.is_empty() && self.arrange(shell, |g| join_group_above(g, &gid, Some(&up))) {
                    shell.say("Group joined to the one above.".into());
                }
            }
            RailAct::Fold(gid, fold) => {
                if self.arrange(shell, |g| fold_group(g, &gid, fold)) {
                    shell.say(if fold { "Group folded into one button." } else { "Group opened out." }.into());
                }
            }
            RailAct::NameGroup(gid) => {
                if !self.refuse(shell, Doing::Arrange) {
                    self.ask_group_name(&gid);
                }
            }
            RailAct::UsualName(gid) => {
                self.arrange(shell, |g| rename_group(g, &gid, ""));
            }
            RailAct::Show(id) => {
                self.arrange(shell, |g| match &id {
                    Some(i) => show_tool(g, i, &mates),
                    None => show_all_tools(g),
                });
            }
            RailAct::PutBack => self.put_tools_back(shell),
            RailAct::DockBack(z) => self.model.borrow_mut().place_tools(ToolsPlace::Zone(z), None, true),
            RailAct::Style => {
                shell.prefs.tool_rail = if shell.prefs.tool_rail == ToolRail::Two { ToolRail::Stacked } else { ToolRail::Two };
                shell.prefs_changed();
            }
            RailAct::Builder => self.toggle_builder(),
            RailAct::Lock(on) => self.model.borrow_mut().set_lock(LockKind::Tools, on),
            RailAct::Nothing => {}
        }
    }

    /// Opens the name box for a group of the rail.
    pub fn ask_group_name(&mut self, gid: &str) {
        *self.shared.ask.borrow_mut() = Some(Ask::ToolGroup(gid.to_string()));
    }

    /// Puts it all back the way it comes: this workspace's groups, their names, what was hidden or folded, the width, and the button
    /// size, group names, rail style and what to do with tools that do not work on the layer. A toast offers Undo, because it undoes
    /// more than one thing.
    pub fn put_tools_back(&mut self, shell: &mut crate::app::shell::Shell) {
        if self.refuse(shell, Doing::Reset) {
            return;
        }
        let (id, before, before_w) = {
            let m = self.model.borrow();
            let id = m.state.workspace_id.clone();
            (id.clone(), m.state.rails.as_ref().and_then(|r| r.get(&id).cloned()), m.state.rail_widths.as_ref().and_then(|r| r.get(&id)).and_then(serde_json::Value::as_f64))
        };
        let (size, names, style, off_layer) = (shell.prefs.tool_size, shell.prefs.tool_names, shell.prefs.tool_rail, shell.prefs.tools_off_layer);
        let d = crate::app::shell::prefs::Prefs::default();
        let refs = self.rail.table.refs.clone();
        self.model.borrow_mut().set_tool_groups(None, &refs);
        self.model.borrow_mut().set_rail_width(None, true);
        shell.prefs.tool_size = d.tool_size;
        shell.prefs.tool_names = d.tool_names;
        shell.prefs.tool_rail = d.tool_rail;
        shell.prefs.tools_off_layer = d.tools_off_layer;
        shell.prefs_changed();
        self.toast_with_undo(
            "The tools are back the way they come.",
            "Undo",
            std::boxed::Box::new(move |dock: &mut Dock, shell: &mut crate::app::shell::Shell| {
                // Only in the workspace it was done in: if you moved on, leave that one alone.
                if dock.model.borrow().state.workspace_id == id {
                    if let Some(g) = before.as_ref().and_then(groups_from_value) {
                        dock.model.borrow_mut().set_tool_groups(Some(g), &refs);
                    }
                    if let Some(w) = before_w {
                        dock.model.borrow_mut().set_rail_width(Some(w), true);
                    }
                }
                shell.prefs.tool_size = size;
                shell.prefs.tool_names = names;
                shell.prefs.tool_rail = style;
                shell.prefs.tools_off_layer = off_layer;
                shell.prefs_changed();
            }),
        );
    }
}
