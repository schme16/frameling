//! The dock's commands (`src/ui/dockCommands.ts`), handed to the shell's table so the palette, the menus and the keys run them one way.
//! The registry already lists them all; this says which the native app does. "This panel" is the one last clicked in or tabbed into.

use std::cell::RefCell;
use std::rc::Rc;

use super::lock::{LockKind, locked_reason, Doing};
use super::menus::Act;
use super::model::*;
use super::state::DockModel;
use super::ui::{Ask, Dock, Shared};
use crate::app::shell::Shell;
use crate::app::shell::commands::Handler;

fn where_words(z: Zone) -> &'static str {
    match z {
        Zone::Left => "the left side",
        Zone::Right => "the right side",
        Zone::Bottom => "the bottom",
        Zone::Top => "the top",
    }
}

struct Cx {
    model: Rc<RefCell<DockModel>>,
    shared: Rc<Shared>,
}

impl Cx {
    fn say(&self, s: impl Into<String>) {
        self.shared.notes.borrow_mut().push(s.into());
    }

    /// True (and a note) when the panels are locked.
    fn refused(&self, doing: Doing) -> bool {
        if !self.model.borrow().is_locked(LockKind::Panels) {
            return false;
        }
        self.say(locked_reason(LockKind::Panels, doing));
        true
    }

    /// The panel the "this panel" commands act on: the one last worked in, if it is still showing.
    fn this_panel(&self) -> Option<String> {
        let id = self.shared.last_panel.borrow().clone();
        if let Some(id) = id {
            if self.model.borrow().is_visible(&id) {
                return Some(id);
            }
        }
        self.say("Click inside a panel first, then try again.");
        None
    }
}

impl Dock {
    /// `timeline.fitLayers`: grows the bottom zone so the timeline's layers show (`src/timeline/fitHeight.ts`), and says what it did.
    pub fn register_fit_layers(&self, shell: &mut Shell, tl: Rc<RefCell<crate::app::timeline::TimelinePanel>>, window_h: Rc<std::cell::Cell<f32>>) {
        let c = Rc::new(Cx { model: self.model.clone(), shared: self.shared.clone() });
        shell.commands.register("timeline.fitLayers", Handler::new(move || {
            use crate::app::timeline::fit_height::fitted_size;
            let l = c.model.borrow().layout().clone();
            if !matches!(locate(&l, "timeline"), Some(Place::Zone { zone: Zone::Bottom, .. })) || l[Zone::Bottom].collapsed {
                return c.say("Fit layers works on the Timeline when it sits along the bottom.");
            }
            let over = tl.borrow().hidden_h;
            if over <= 0.0 {
                return c.say("All your layers are already showing.");
            }
            let now = l[Zone::Bottom].size;
            let next = fitted_size(now, over, window_h.get() as f64);
            if next <= now {
                return c.say("The Timeline is as tall as it can go without squeezing your drawing. The rest of the layers scroll.");
            }
            c.model.borrow_mut().resize_zone(Zone::Bottom, next, true);
            // Still cut off at the cap: the rest scrolls, which is what the cap is for.
            if next - now < over {
                c.say("The Timeline is as tall as it can go without squeezing your drawing. The rest of the layers scroll.");
            }
        }));
    }

    /// `timeline.showDrawings` and `timeline.findDrawing` (`clipSightCommands.ts`): bring the Drawings panel forward, the second with the
    /// cursor in its search box (the panel takes the note `find` leaves when it is drawn).
    pub fn register_drawings(&self, shell: &mut Shell, find: crate::app::drawings::FindWanted) {
        let c = Rc::new(Cx { model: self.model.clone(), shared: self.shared.clone() });
        let show = c.clone();
        shell.commands.register("timeline.showDrawings", Handler::new(move || show.model.borrow_mut().show_panel("clip-drawings")));
        shell.commands.register("timeline.findDrawing", Handler::new(move || {
            find.set(true);
            c.model.borrow_mut().show_panel("clip-drawings");
        }));
    }

    pub fn register_commands(&self, shell: &mut Shell) {
        let mk = || Rc::new(Cx { model: self.model.clone(), shared: self.shared.clone() });
        let reg = |shell: &mut Shell, id: &str, h: Handler| shell.commands.register(id, h);

        super::toolrail::commands::register(shell, &self.shared);


        let c = mk();
        reg(shell, "view.floatPanel", Handler::new(move || {
            if c.refused(Doing::Move) {
                return;
            }
            let Some(id) = c.this_panel() else { return };
            if matches!(c.model.borrow().place_of(&id), Some(Place::Float(_))) {
                return c.say("That panel already has a window.");
            }
            c.model.borrow_mut().float_panel(&id, None);
        }));

        let c = mk();
        reg(shell, "view.renamePanel", Handler::new(move || {
            if let Some(id) = c.this_panel() {
                *c.shared.ask.borrow_mut() = Some(Ask::Panel(id));
            }
        }));

        let c = mk();
        reg(shell, "view.splitPanelGroup", Handler::new(move || {
            if c.refused(Doing::Move) {
                return;
            }
            let Some(id) = c.this_panel() else { return };
            let l = c.model.borrow().layout().clone();
            let Some(at @ Place::Zone { zone, group }) = locate(&l, &id) else { return c.say("Dock the panel on a side first. Windows have no groups.") };
            if group_tabs(&l, &at).len() == 1 {
                return c.say("That panel is already a group of its own.");
            }
            if group_count(&l[zone]) >= MAX_GROUPS {
                return c.say(format!("A side holds up to {MAX_GROUPS} groups."));
            }
            c.model.borrow_mut().place_panel(&id, &DropTarget::Zone { zone, index: None, group: Some(group.unwrap_or(0)), split: Some(Split::After) });
            c.say(format!("That panel has its own group, {}.", super::drag::split_words(zone, Split::After)));
        }));

        let c = mk();
        reg(shell, "view.joinPanelGroups", Handler::new(move || {
            if c.refused(Doing::Move) {
                return;
            }
            let Some(id) = c.this_panel() else { return };
            let l = c.model.borrow().layout().clone();
            match locate(&l, &id) {
                Some(Place::Zone { zone, .. }) if group_count(&l[zone]) >= 2 => c.model.borrow_mut().join_groups(zone),
                _ => c.say("That side is already one group."),
            }
        }));

        let (c, e) = (mk(), mk());
        reg(shell, "view.dockAllWindows", Handler::new(move || {
            if !c.refused(Doing::Move) {
                c.model.borrow_mut().dock_everything_back();
            }
        }).enabled(move || !e.model.borrow().layout().floats.is_empty()));

        let (c, k) = (mk(), mk());
        reg(shell, "view.hidePanels", Handler::new(move || c.shared.away.set(!c.shared.away.get())).checked(move || k.shared.away.get()));

        for (id, step) in [("view.nextWorkspace", 1i64), ("view.previousWorkspace", -1)] {
            let c = mk();
            reg(shell, id, Handler::new(move || {
                let (list, now) = {
                    let m = c.model.borrow();
                    (m.list_workspaces(), m.state.workspace_id.clone())
                };
                if list.is_empty() {
                    return;
                }
                let at = list.iter().position(|w| w.id == now).unwrap_or(0) as i64;
                let to = (at + step).rem_euclid(list.len() as i64) as usize;
                c.model.borrow_mut().apply_workspace(&list[to].id);
            }));
        }

        for z in ZONES {
            let c = mk();
            reg(shell, &format!("view.movePanel.{}", z.name()), Handler::new(move || {
                if c.refused(Doing::Move) {
                    return;
                }
                let Some(id) = c.this_panel() else { return };
                c.model.borrow_mut().place_panel(&id, &DropTarget::zone(z));
                c.say(format!("Moved to {}.", where_words(z)));
            }));
        }

        let (c, k) = (mk(), mk());
        reg(shell, "view.lockPanels", Handler::new(move || {
            let on = c.model.borrow().is_locked(LockKind::Panels);
            c.model.borrow_mut().set_lock(LockKind::Panels, !on);
        }).checked(move || k.model.borrow().is_locked(LockKind::Panels)));

        let c = mk();
        reg(shell, "view.panelsReset", Handler::new(move || c.shared.pending.borrow_mut().push(Act::PutBack)));

        let c = mk();
        reg(shell, "view.allPanels", Handler::new(move || c.shared.picker.set(true)));

        let c = mk();
        reg(shell, "view.saveWorkspace", Handler::new(move || *c.shared.ask.borrow_mut() = Some(Ask::SaveWorkspace)));

        // One command for each panel (open it, or close it when it is already in front), and for each workspace.
        let ids: Vec<String> = self.model.borrow().panels.iter().map(|p| p.id.clone()).collect();
        for id in ids {
            let (c, k) = (mk(), mk());
            let (a, b) = (id.clone(), id.clone());
            reg(shell, &format!("view.panel.{id}"), Handler::new(move || c.model.borrow_mut().toggle_panel(&a)).checked(move || k.model.borrow().is_visible(&b)));
        }
        for id in ["draw", "animate", "pixel"] {
            let (c, k) = (mk(), mk());
            reg(shell, &format!("view.workspace.{id}"), Handler::new(move || {
                c.model.borrow_mut().apply_workspace(id);
            }).checked(move || k.model.borrow().state.workspace_id == id));
        }
    }
}
