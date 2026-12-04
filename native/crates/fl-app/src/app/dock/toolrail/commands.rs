//! The tool rail's commands (`dockCommands.ts`): the palette and the keys run what the right-click menus run. A command has no window
//! to draw in, so it only asks; the dock does it at the start of the next frame, when it has the document and the settings. What a
//! command needs to know to be on or ticked is copied into `Mirror` every frame.

use std::rc::Rc;

use super::arrange::*;
use super::width::*;
use crate::app::dock::lock::{Doing, LockKind};
use crate::app::dock::model::{ToolsPlace, Zone, tools_home};
use crate::app::dock::ui::{Dock, Env, Shared, Skin};
use crate::app::prefs::fields::{OffLayer, ToolRail, ToolSize};
use crate::app::shell::Shell;
use crate::app::shell::commands::Handler;

/// What the rail's commands may ask about, kept up to date each frame.
#[derive(Clone, Debug)]
pub struct Mirror {
    pub place: ToolsPlace,
    pub locked: bool,
    pub changed: bool,
    pub size: RailSize,
    pub names: bool,
    pub style: RailStyle,
    pub grey: bool,
    pub any_away: bool,
    pub folded_in_use: bool,
    pub width: f64,
    pub width_custom: bool,
    pub width_least: f64,
    pub editing: bool,
}

impl Default for Mirror {
    fn default() -> Mirror {
        Mirror { place: ToolsPlace::Zone(Zone::Left), locked: false, changed: false, size: RailSize::Medium, names: true, style: RailStyle::Two, grey: false, any_away: false, folded_in_use: false, width: 94.0, width_custom: false, width_least: 50.0, editing: false }
    }
}

const PLACES: [(&str, ToolsPlace); 5] = [("left", ToolsPlace::Zone(Zone::Left)), ("right", ToolsPlace::Zone(Zone::Right)), ("bottom", ToolsPlace::Zone(Zone::Bottom)), ("top", ToolsPlace::Zone(Zone::Top)), ("float", ToolsPlace::Float)];

pub fn register(shell: &mut Shell, shared: &Rc<Shared>) {
    let ask = |id: &str| {
        let (s, id) = (shared.clone(), id.to_string());
        move || s.rail_cmds.borrow_mut().push(id.clone())
    };
    let mirror = |f: fn(&Mirror) -> bool| {
        let s = shared.clone();
        move || f(&s.mirror.borrow())
    };
    let mut reg = |id: &str, h: Handler| shell.commands.register(id, h);
    for (name, place) in PLACES {
        let id = format!("view.toolsPlace.{name}");
        let s = shared.clone();
        reg(&id, Handler::new(ask(&id)).checked(move || s.mirror.borrow().place == place));
    }
    reg("view.toolsHome", Handler::new(ask("view.toolsHome")).enabled(mirror(|m| m.place == ToolsPlace::Float)));
    reg("view.toolGroupRename", Handler::new(ask("view.toolGroupRename")));
    reg("view.toolsReset", Handler::new(ask("view.toolsReset")).enabled(mirror(|m| m.changed)));
    reg("view.lockTools", Handler::new(ask("view.lockTools")).checked(mirror(|m| m.locked)));
    reg("view.toolHide", Handler::new(ask("view.toolHide")));
    reg("view.toolbarBuilder", Handler::new(ask("view.toolbarBuilder")).checked(mirror(|m| m.editing)));
    reg("view.toolsShowAll", Handler::new(ask("view.toolsShowAll")).enabled(mirror(|m| m.any_away)));
    reg("view.toolGroupFold", Handler::new(ask("view.toolGroupFold")).enabled(mirror(|m| m.style == RailStyle::Two)).checked(mirror(|m| m.folded_in_use)));
    reg("view.toolGroupStart", Handler::new(ask("view.toolGroupStart")));
    reg("view.toolGroupJoin", Handler::new(ask("view.toolGroupJoin")));
    reg("view.toolSize.small", Handler::new(ask("view.toolSize.small")).checked(mirror(|m| m.size == RailSize::Small)));
    reg("view.toolSize.medium", Handler::new(ask("view.toolSize.medium")).checked(mirror(|m| m.size == RailSize::Medium)));
    reg("view.toolSize.large", Handler::new(ask("view.toolSize.large")).checked(mirror(|m| m.size == RailSize::Large)));
    reg("view.toolsOffLayer.hide", Handler::new(ask("view.toolsOffLayer.hide")).checked(mirror(|m| !m.grey)));
    reg("view.toolsOffLayer.grey", Handler::new(ask("view.toolsOffLayer.grey")).checked(mirror(|m| m.grey)));
    reg("view.toolNames", Handler::new(ask("view.toolNames")).checked(mirror(|m| m.names)));
    reg("view.toolRail.two", Handler::new(ask("view.toolRail.two")).checked(mirror(|m| m.style == RailStyle::Two)));
    reg("view.toolRail.stacked", Handler::new(ask("view.toolRail.stacked")).checked(mirror(|m| m.style == RailStyle::Stacked)));
    reg("view.toolRailWider", Handler::new(ask("view.toolRailWider")).enabled(mirror(|m| m.width < RAIL_MAX)));
    reg("view.toolRailNarrower", Handler::new(ask("view.toolRailNarrower")).enabled(mirror(|m| m.width > m.width_least)));
    reg("view.toolRailFit", Handler::new(ask("view.toolRailFit")).enabled(mirror(|m| m.names)));
    reg("view.toolRailWidthReset", Handler::new(ask("view.toolRailWidthReset")).enabled(mirror(|m| m.width_custom)));
}

impl Dock {
    /// Copies what the commands need to know, once a frame.
    pub fn update_rail_mirror(&mut self, env: &mut Env, skin: &Skin) {
        let plan = self.rail_plan(env, skin);
        let tool = plan.current.clone();
        let m = self.model.borrow();
        let sizes = plan.sizes;
        let width = rail_width_now(m.rail_width_of(), &sizes, plan.set.style, plan.set.names);
        let folded = plan.whole.iter().any(|g| g.fold && g.tools.contains(&tool));
        *self.shared.mirror.borrow_mut() = Mirror {
            place: m.layout().tools.place,
            locked: m.is_locked(LockKind::Tools),
            changed: self.rail_is_changed_with(&plan),
            size: plan.set.size,
            names: plan.set.names,
            style: plan.set.style,
            grey: plan.set.grey,
            any_away: !plan.away.is_empty(),
            folded_in_use: folded,
            width,
            width_custom: m.state.rail_widths.as_ref().is_some_and(|r| r.contains_key(&m.state.workspace_id)),
            width_least: min_rail_width(&sizes),
            editing: self.rail.editing,
        };
    }

    /// Does what the rail's commands asked for.
    pub fn run_rail_commands(&mut self, env: &mut Env, skin: &Skin) {
        let asked = std::mem::take(&mut *self.shared.rail_cmds.borrow_mut());
        for id in asked {
            let plan = self.rail_plan(env, skin);
            let tool = plan.current.clone();
            let in_group = plan.whole.iter().find(|g| g.tools.contains(&tool)).map(|g| g.id.clone());
            let mates = slot_mates(&self.rail.table.refs);
            let step = column_step(&plan.sizes);
            let width = rail_width_now(self.model.borrow().rail_width_of(), &plan.sizes, plan.set.style, plan.set.names);
            let locked_for = |d: &Dock, shell: &mut Shell, doing: Doing| d.refuse(shell, doing);
            match id.as_str() {
                "view.toolsPlace.left" | "view.toolsPlace.right" | "view.toolsPlace.top" | "view.toolsPlace.bottom" | "view.toolsPlace.float" => {
                    if locked_for(self, env.shell, Doing::Move) {
                        continue;
                    }
                    let to = PLACES.iter().find(|(n, _)| id.ends_with(&format!(".{n}"))).map(|p| p.1).unwrap_or(ToolsPlace::Zone(Zone::Left));
                    self.model.borrow_mut().place_tools(to, if to == ToolsPlace::Float { Some((90.0, 110.0)) } else { None }, true);
                }
                "view.toolsHome" => {
                    let home = tools_home(self.model.borrow().layout());
                    self.model.borrow_mut().place_tools(ToolsPlace::Zone(home), None, true);
                }
                "view.toolGroupRename" => {
                    if let Some(g) = in_group {
                        self.ask_group_name(&g);
                    }
                }
                "view.toolsReset" => self.put_tools_back(env.shell),
                "view.lockTools" => {
                    let on = self.model.borrow().is_locked(LockKind::Tools);
                    self.model.borrow_mut().set_lock(LockKind::Tools, !on);
                }
                "view.toolbarBuilder" => self.toggle_builder(),
                "view.toolHide" => {
                    self.arrange(env.shell, |g| hide_tool(g, &tool, &mates));
                }
                "view.toolsShowAll" => {
                    self.arrange(env.shell, show_all_tools);
                }
                "view.toolGroupFold" => {
                    if let Some(g) = in_group {
                        let now = plan.whole.iter().find(|x| x.id == g).is_some_and(|x| x.fold);
                        self.arrange(env.shell, |gs| fold_group(gs, &g, !now));
                    }
                }
                "view.toolGroupStart" => {
                    self.arrange(env.shell, |g| start_group_at(g, &tool, &mates));
                }
                "view.toolGroupJoin" => {
                    if let Some(g) = in_group {
                        if let Some(up) = plan.group_above(&g).map(|u| u.id.clone()) {
                            self.arrange(env.shell, |gs| join_group_above(gs, &g, Some(&up)));
                        }
                    }
                }
                "view.toolSize.small" | "view.toolSize.medium" | "view.toolSize.large" => {
                    env.shell.prefs.tool_size = if id.ends_with("small") { ToolSize::Small } else if id.ends_with("large") { ToolSize::Large } else { ToolSize::Medium };
                    env.shell.prefs_changed();
                }
                "view.toolsOffLayer.hide" | "view.toolsOffLayer.grey" => {
                    env.shell.prefs.tools_off_layer = if id.ends_with("grey") { OffLayer::Grey } else { OffLayer::Hide };
                    env.shell.prefs_changed();
                }
                "view.toolNames" => {
                    env.shell.prefs.tool_names = !env.shell.prefs.tool_names;
                    env.shell.prefs_changed();
                }
                "view.toolRail.two" | "view.toolRail.stacked" => {
                    env.shell.prefs.tool_rail = if id.ends_with("stacked") { ToolRail::Stacked } else { ToolRail::Two };
                    env.shell.prefs_changed();
                }
                "view.toolRailWider" => self.set_rail_width(width + step, &plan, true),
                "view.toolRailNarrower" => self.set_rail_width(width - step, &plan, true),
                "view.toolRailFit" => self.fit_rail_names_now(&plan),
                "view.toolRailWidthReset" => {
                    if !self.refuse(env.shell, Doing::Size) {
                        self.model.borrow_mut().set_rail_width(None, true);
                    }
                }
                _ => {}
            }
        }
    }
}
