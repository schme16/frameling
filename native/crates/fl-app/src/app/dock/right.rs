//! The right side as Properties plus a labelled rail (`RightDock.tsx`, `rightDock.css`), the other way to lay the right side out
//! beside the tabs (`Right side` in Preferences > General). Presentation only: which panels are here, which one is open and how wide it
//! is all still come from the dock layout, so workspaces, dragging and the View menu work as before.
//!   Properties: the sections for what you're doing now (tool options, colours, ...) in one scroll, each folding.
//!   The rail: Properties, then every other panel here with its name, in groups. A Panels button lists everything.
//! Stacked groups share this one rail: each group has a heading in it, and the content area beside it is split the same way.

use std::collections::HashSet;
use crate::app::shell::pointer::PointerExt;

use egui::epaint::text::{LayoutJob, TextFormat};
use egui::{Color32, Id, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

use super::drag::{AreaInfo, DragKind, PlaceAt, StripInfo, drop_index_for};
use super::info::{RightGroupPlan, plan_right};
use super::menus::panel_menu;
use super::model::*;
use super::ui::{Dock, Env, Region, Skin};
use super::view::{cr, to_r};
use crate::app::shell::theme::{Look, font};
use crate::app::shell::widgets::{themed_scroll, with_alpha};

/// How wide the labelled rail on the far right is.
pub const RAIL_W: f32 = 68.0;
/// How tall a group's heading row is (its icon, name, help and close).
const HEAD_H: f32 = 40.0;
const PROPS: &str = "__properties";
/// How tall a Properties section's header is (a section that is being carried is only that tall).
const SECT_HEAD: f32 = 38.0;

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 * t + y as f32 * (1.0 - t)).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Where scrolling words are cut: a little inside the frame's border, so the foot of a line scrolled up under the top edge
/// never shows as a speck on the border, and nothing paints over the frame's rounded corners.
pub fn scroll_clip(rect: Rect) -> Rect {
    Rect::from_min_max(pos2(rect.left(), rect.top() + 2.0), pos2(rect.right(), (rect.bottom() - 2.0).max(rect.top() + 2.0)))
}

impl Dock {
    /// The right side in the Properties style. `merge` folds the sections into Properties; off, every panel is a place on the rail.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_right(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, layout: &Layout, rect: Rect, folded: bool, merge: bool) {
        let zone = Zone::Right;
        let z = &layout[zone];
        let collapsed = z.collapsed || folded;
        // The right side is one group: Properties with its rail. Panels dropped here join it, and a layout that kept Top and Bottom
        // groups from before is made one (the Tabs style is the one that has groups).
        if group_count(z) > 1 {
            self.model.borrow_mut().join_groups(zone);
        }
        let tabs = zone_tabs(z);
        let active = groups_of(z).into_iter().find_map(|g| g.active.filter(|a| tabs.contains(a)));
        let input: Vec<(Vec<String>, Option<String>)> = vec![(tabs, active)];
        let plans = plan_right(&self.info, &input, merge, layout.rail_at.as_ref());
        let rail = Rect::from_min_max(pos2(rect.right() - RAIL_W, rect.top()), rect.max);
        let body = Rect::from_min_max(rect.min, pos2(rail.left(), rect.bottom()));
        if !collapsed {
            let n = plans.len();
            let shares = shares_of(z);
            let sep = 7.0;
            let extent = body.height() - sep * (n.saturating_sub(1)) as f32;
            let mut at = body.top();
            for (gi, p) in plans.iter().enumerate() {
                let len = extent * shares[gi] as f32;
                let sub = Rect::from_min_max(pos2(body.left(), at), pos2(body.right(), at + len));
                self.right_body(ui, env, skin, layout, p, sub, n);
                at += len;
                if gi + 1 < n {
                    let line = Rect::from_min_max(pos2(body.left(), at + 3.0), pos2(body.right(), at + 4.0));
                    ui.painter().rect_filled(line, 0.0, skin.pal.line_soft);
                    let grab = line.expand2(vec2(0.0, 4.0));
                    self.group_splitter(ui, skin, zone, gi, grab, extent, false, &shares);
                    at += sep;
                }
            }
        }
        self.right_rail(ui, env, skin, layout, &plans, rail, collapsed);
    }

    // ------------------------------------------------------------ the content beside the rail

    /// One group's content: Properties, or its front panel under a heading with help and close.
    #[allow(clippy::too_many_arguments)]
    fn right_body(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, layout: &Layout, plan: &RightGroupPlan, rect: Rect, count: usize) {
        // The whole group is a place a drop can land on; its edges toward the stack's ends make a new group. The heading row is not
        // an edge: it is the group's title bar, so a drop there joins the group, as one on a tab bar does.
        let at = PlaceAt::Zone { zone: Zone::Right, group: if plan.index == 0 { None } else { Some(plan.index) } };
        let o = self.st.cur_origin;
        // No edges that make a new group: the right side is one group, so a drop anywhere on it joins.
        let _ = count;
        let area = AreaInfo { at: at.clone(), group: None, groups: None, across: false, rect: to_r(rect.translate(o)), strip_rect: None };
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
        let bar = StripInfo { at: at.clone(), tabs: plan.tabs.clone(), vertical: false, drawn: Vec::new() };
        self.st.regions.push(Region { rect: rect.translate(o), edge: None, strip: Some((head.translate(o), bar)), area: Some(area), in_float: None });
        self.right_content(ui, env, skin, layout, plan, rect);
        // The marks of a carried panel go on last, over the content: the dropdowns and fields would hide them otherwise.
        // (A section being moved about in Properties shows its own gap instead.)
        let moving_section = plan.on_props && self.st.drag.as_ref().is_some_and(|d| d.state.kind == DragKind::Panel && d.state.panels.first().is_some_and(|p| plan.sections.contains(p)));
        if !moving_section {
            self.mark_target(ui, skin, Zone::Right, plan.index, rect, rect);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn right_content(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, layout: &Layout, plan: &RightGroupPlan, rect: Rect) {
        let pal = &skin.pal;
        if plan.on_props {
            self.inspector(ui, env, skin, layout, plan, rect);
            return;
        }
        let Some(id) = plan.active.clone().filter(|a| plan.tabs.contains(a)) else { return };
        // Right-click anywhere on the panel (the heading and its words too) gives its menu.
        let ground = self.menu_ground(ui, rect, &id, "whole");
        // F1 anywhere over the panel reads its help page.
        crate::app::help::point_at_rect(ui.ctx(), rect, &help_of(env, &id, "panels"));
        // The heading: the panel's icon and name, help, and close.
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
        let icon = self.icon_of(&id);
        env.shell.icons_mut().paint_at(ui, &icon, pos2(head.left() + 12.0 + 8.0, head.center().y + 1.0), 16.0, pal.text);
        let title = self.title_of(layout, &id);
        let g = layout_job(ui, &title, font(skin.look, 800, 14.0), pal.text, head.width() - 100.0);
        ui.painter().galley(pos2(head.left() + 12.0 + 16.0 + 8.0, head.center().y + 1.0 - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        let close = Rect::from_center_size(pos2(head.right() - 6.0 - 13.0, head.center().y + 1.0), vec2(26.0, 26.0));
        let help = Rect::from_center_size(pos2(close.left() - 8.0 - 13.0, close.center().y), vec2(26.0, 26.0));
        if self.icon_btn(ui, env, skin, help, "help", 14.0, &format!("What is {title}?"), Id::new(("rd-help", id.as_str()))) {
            crate::app::help::ask(ui.ctx(), &help_of(env, &id, "panels"), None);
        }
        if self.icon_btn(ui, env, skin, close, "close", 13.0, &format!("Close {title}"), Id::new(("rd-close", id.as_str()))) && !self.refuse(env.shell, super::lock::Doing::Arrange) {
            self.model.borrow_mut().hide_panel(&id);
        }
        let mut top = head.bottom();
        if env.shell.prefs.show_explanations {
            let blurb = self.info.info_for(&id, &title).blurb;
            let g = layout_job(ui, &blurb, font(skin.look, 400, skin.m.fs_small), pal.muted, rect.width() - 24.0);
            ui.painter().galley(pos2(rect.left() + 12.0, top), g.clone(), Color32::PLACEHOLDER);
            top += g.size().y + 6.0;
        }
        let content = Rect::from_min_max(pos2(rect.left(), top), rect.max);
        if content.height() > 1.0 {
            self.panel_body(ui, env, skin, &id, content);
        }
        self.open_menu_on(ui, &ground, &id);
    }

    /// Properties: the sections for what you are doing, folding, in one scroll.
    fn inspector(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, layout: &Layout, plan: &RightGroupPlan, rect: Rect) {
        let pal = &skin.pal;
        // The order the group has: Colours lead in a new layout (see `lead_with_colours`), and a section dragged elsewhere stays there.
        let sections: Vec<String> = plan.sections.clone();
        let active = plan.active.clone();
        // A section that was just let go of has landed where the person put it: it is not asked for like a new one (no opening, no scrolling).
        if self.st.drag.is_none() && self.st.sect_was.take().is_some() {
            self.st.last_section = plan.active.clone();
        }
        // A section's header being dragged: it follows the pointer and the others close up round the gap it would land in.
        let at = PlaceAt::Zone { zone: Zone::Right, group: if plan.index == 0 { None } else { Some(plan.index) } };
        let carried = self.st.drag.as_ref().filter(|d| d.state.kind == DragKind::Panel && d.float.is_none()).and_then(|d| d.state.panels.first().cloned()).filter(|id| sections.contains(id));
        let slot_tab = self.st.drag.as_ref().and_then(|d| drop_index_for(d.state.target.as_ref(), &at, plan.tabs.len()));
        let reordering = carried.is_some() && slot_tab.is_some();
        if carried.is_some() {
            self.st.sect_was = carried.clone();
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(scroll_clip(rect).intersect(ui.clip_rect()));
        // Asking for a section (the View menu, a button elsewhere) opens it.
        if let Some(a) = active.as_ref().filter(|a| sections.contains(a)) {
            if self.st.last_section.as_ref() != Some(a) {
                // The first look at the list is from the top (Colours first), not scrolled to whichever section is in front.
                let first = self.st.last_section.is_none();
                self.st.last_section = Some(a.clone());
                if !first {
                    self.st.folded.remove(a);
                    self.st.scroll_to = Some(a.clone());
                }
            }
        }
        // A tutorial step asked for these sections: open them, and scroll to them once they have been laid out.
        let mut asked = std::mem::take(&mut self.model.borrow_mut().reveal);
        let top = std::mem::take(&mut self.model.borrow_mut().reveal_top);
        let mut again = false;
        if top {
            self.st.reveal_hold = asked.first().map(|id| (id.clone(), 12));
        } else if asked.is_empty() {
            if let Some((id, n)) = self.st.reveal_hold.take() {
                if n > 0 {
                    asked = vec![id.clone()];
                    self.st.reveal_hold = Some((id, n - 1));
                    again = true;
                }
            }
        }
        if !asked.is_empty() {
            self.st.reveal = asked.into_iter().filter(|id| sections.contains(id)).collect();
            self.st.reveal_seen.clear();
            self.st.reveal_top = top || again;
            for id in self.st.reveal.clone() {
                self.st.folded.remove(&id);
            }
        }
        let view_h = rect.height();
        themed_scroll(&mut child, pal, "rd-props", |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let w = ui.available_width();
            // The heading.
            let (head, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
            crate::app::help::point_at_rect(ui.ctx(), head, "properties");
            env.shell.icons_mut().paint_at(ui, "sliders", pos2(head.left() + 12.0 + 8.0, head.center().y + 1.0), 16.0, pal.text);
            let g = layout_job(ui, "Properties", font(skin.look, 800, 14.0), pal.text, 200.0);
            ui.painter().galley(pos2(head.left() + 12.0 + 16.0 + 8.0, head.center().y + 1.0 - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            let help = Rect::from_center_size(pos2(head.right() - 6.0 - 13.0, head.center().y + 1.0), vec2(26.0, 26.0));
            if self.icon_btn(ui, env, skin, help, "help", 14.0, "What's this?", Id::new("rd-props-help")) {
                crate::app::help::ask(ui.ctx(), "properties", None);
            }
            let shown: Vec<String> = sections.iter().filter(|s| carried.as_deref() != Some(s.as_str())).cloned().collect();
            let list_top = ui.cursor().min.y;
            let ptr = ui.input(|i| i.pointer.latest_pos());
            // The middle of the dragged header: where the pointer took hold of it, carried along.
            let mid = ptr.map(|p| p.y - self.st.sect_grab + SECT_HEAD / 2.0);
            let slot = match (&carried, mid, reordering) {
                (Some(c), Some(mid), true) => {
                    let heights: Vec<f32> = sections.iter().map(|s| if s == c { SECT_HEAD } else { self.st.sect_h.get(s).copied().unwrap_or(SECT_HEAD) }).collect();
                    let order: Vec<usize> = (0..sections.len()).collect();
                    let at = sections.iter().position(|s| s == c).unwrap_or(0);
                    super::stack::stack_lifts(&order, &heights, 0.0, Some((at, mid - list_top))).slot
                }
                _ => None,
            };
            if carried.is_some() {
                // Where a drop would land is told by the others packed up, not by where the gap has pushed them.
                let hs: Vec<f32> = shown.iter().map(|s| self.st.sect_h.get(s).copied().unwrap_or(SECT_HEAD)).collect();
                let shift = self.st.sect_grab - SECT_HEAD / 2.0;
                let (left, right) = (ui.max_rect().left(), ui.max_rect().right());
                let o = self.st.cur_origin;
                let drawn: Vec<(String, super::drag::Rect)> = shown.iter().zip(super::stack::packed_spans(&hs, 0.0)).map(|(id, (t, b))| (id.clone(), to_r(Rect::from_min_max(pos2(left, list_top + t + shift), pos2(right, list_top + b + shift)).translate(o)))).collect();
                let bar = StripInfo { at: at.clone(), tabs: plan.tabs.clone(), vertical: true, drawn };
                let view = scroll_clip(rect);
                self.st.regions.push(Region { rect: rect.translate(o), edge: None, strip: Some((view.translate(o), bar)), area: None, in_float: None });
            }
            for (i, id) in shown.iter().enumerate() {
                if slot == Some(i) {
                    if let Some(c) = &carried {
                        self.section_gap(ui, env, skin, layout, c, w);
                    }
                }
                self.section(ui, env, skin, layout, id, &sections, w);
            }
            if slot == Some(shown.len()) {
                if let Some(c) = &carried {
                    self.section_gap(ui, env, skin, layout, c, w);
                }
            }
            if let (Some(c), Some(mid), true) = (&carried, mid, reordering) {
                self.st.reorder_live = true;
                let view = scroll_clip(rect);
                let head = Rect::from_min_size(pos2(ui.max_rect().left(), (mid - SECT_HEAD / 2.0).clamp(view.top(), (view.bottom() - SECT_HEAD).max(view.top()))), vec2(w, SECT_HEAD));
                self.section_carried(ui, env, skin, layout, c, head);
                // Near the top or the bottom edge the list scrolls on, so a section can be carried past what is in view.
                if let Some(p) = ptr.filter(|p| p.x >= view.left() && p.x <= view.right()) {
                    let edge = 40.0;
                    let dy = if p.y < view.top() + edge { (view.top() + edge - p.y).min(edge) } else if p.y > view.bottom() - edge { -(p.y - (view.bottom() - edge)).min(edge) } else { 0.0 };
                    if dy != 0.0 {
                        ui.scroll_with_delta(vec2(0.0, dy * 0.35));
                    }
                }
            }
            ui.add_space(12.0);
            // All the asked-for sections in view together when they fit, else the first one at the top.
            if !self.st.reveal.is_empty() {
                let seen = std::mem::take(&mut self.st.reveal_seen);
                self.st.reveal.clear();
                if let Some(first) = seen.first().copied() {
                    let all = seen.iter().fold(first, |a, r| a.union(*r));
                    if all.height() <= view_h - 8.0 && !std::mem::take(&mut self.st.reveal_top) {
                        ui.scroll_to_rect(all, None);
                    } else {
                        ui.scroll_to_rect(Rect::from_min_size(first.min, vec2(first.width(), 38.0)), Some(egui::Align::TOP));
                    }
                }
            }
        });
    }

    /// One section of Properties: a folding header (its icon, name and what it is about), and the panel under it.
    #[allow(clippy::too_many_arguments)]
    fn section(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, layout: &Layout, id: &str, all: &[String], w: f32) {
        let pal = &skin.pal;
        let open = !self.st.folded.contains(id);
        let title = self.title_of(layout, id);
        let icon = self.icon_of(id);
        let top = ui.cursor().min.y;
        let (head, _) = ui.allocate_exact_size(vec2(w, SECT_HEAD), Sense::hover());
        // The whole heading gives the panel's menu on a right-click; the fold button and help sit above this and answer first.
        let ground = self.menu_ground(ui, head, id, "section-head");
        if self.st.scroll_to.as_deref() == Some(id) {
            self.st.scroll_to = None;
            ui.scroll_to_rect(head, Some(egui::Align::TOP));
        }
        ui.painter().line_segment([pos2(head.left(), head.top()), pos2(head.right(), head.top())], Stroke::new(1.0, pal.line_soft));
        crate::app::help::point_at_rect(ui.ctx(), head, &help_of(env, id, "properties"));
        let help_r = Rect::from_center_size(pos2(head.right() - 6.0 - 12.0, head.center().y), vec2(24.0, 24.0));
        let toggle = Rect::from_min_max(pos2(head.left() + 4.0, head.top() + 1.0), pos2(help_r.left() - 2.0, head.bottom()));
        let resp = ui.interact(toggle, Id::new(("rd-sec", id)), Sense::click_and_drag()).hand();
        if resp.hovered() {
            ui.painter().rect_filled(toggle, cr(skin.m.radius_small), pal.hover_bg);
        }
        // The chevron turns to point right when the section is folded.
        let c = pos2(toggle.left() + 6.0 + 6.5, toggle.center().y);
        env.shell.icons_mut().paint_at(ui, if open { "chevron-down" } else { "chevron-right" }, c, 13.0, pal.muted);
        env.shell.icons_mut().paint_at(ui, &icon, pos2(c.x + 6.5 + 7.0 + 7.5, c.y), 15.0, pal.text);
        let g = layout_job(ui, &title, font(skin.look, 800, skin.m.fs), pal.text, (toggle.width() - 60.0).max(40.0));
        ui.painter().galley(pos2(c.x + 6.5 + 7.0 + 15.0 + 7.0, c.y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        if resp.clicked() {
            let alt = ui.input(|i| i.modifiers.alt);
            if alt {
                // Open only this one.
                for s in all {
                    if s != id {
                        self.st.folded.insert(s.clone());
                    }
                }
                self.st.folded.remove(id);
            } else if open {
                self.st.folded.insert(id.to_string());
            } else {
                self.st.folded.remove(id);
            }
        }
        if resp.secondary_clicked() {
            let p = ui.input(|i| i.pointer.interact_pos()).unwrap_or(toggle.left_bottom());
            self.st.menu = Some(super::menus::Menu { at: p, ..panel_menu(&self.model.borrow(), self, id) });
        }
        if resp.drag_started() {
            if self.locked() {
                env.shell.say(super::lock::locked_reason(super::lock::LockKind::Panels, super::lock::Doing::Move));
            } else {
                self.st.sect_grab = ui.input(|i| i.pointer.press_origin()).map_or(SECT_HEAD / 2.0, |p| p.y - head.top());
                self.begin_panel_drag(ui.ctx(), id, title.clone());
            }
        }
        if resp.hovered() && self.st.drag.is_none() {
            let blurb = self.info.info_for(id, &title).blurb;
            self.tip(ui, &resp, &format!("{} {title}", if open { "Fold" } else { "Open" }), Some(&format!("{blurb} Alt-click to open only this one. Drag it to put it in another place, or out to make a window.")), &[]);
        }
        if self.icon_btn(ui, env, skin, help_r, "help", 13.0, &format!("What is {title}?"), Id::new(("rd-sec-help", id))) {
            crate::app::help::ask(ui.ctx(), &help_of(env, id, "properties"), None);
        }
        self.open_menu_on(ui, &ground, id);
        if open {
            // A panel that has no body here yet says so, in a small box; one that has its own body gets room to draw.
            let h = if self.panels.is_stand_in(id) { self.panels.stand_in_height(id, w) } else { self.panels.section_height(id).unwrap_or(260.0) };
            let (body, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            if ui.is_rect_visible(body) {
                self.panel_body(ui, env, skin, id, body);
            }
            if self.st.reveal.iter().any(|r| r == id) {
                self.st.reveal_seen.push(head.union(body));
            }
        } else if self.st.reveal.iter().any(|r| r == id) {
            self.st.reveal_seen.push(head);
        }
        self.st.sect_h.insert(id.to_string(), ui.cursor().min.y - top);
    }

    /// The gap a carried section would land in: its header drawn faint, in a dashed outline.
    fn section_gap(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, layout: &Layout, id: &str, w: f32) {
        let pal = &skin.pal;
        let (r, _) = ui.allocate_exact_size(vec2(w, SECT_HEAD), Sense::hover());
        let inner = r.shrink2(vec2(6.0, 3.0));
        ui.painter().rect_filled(inner, cr(skin.m.radius_small), with_alpha(pal.sunny, 0.10));
        super::view::dashed(ui.painter(), inner, Stroke::new(1.5, with_alpha(pal.sunny, 0.8)));
        let title = self.title_of(layout, id);
        let icon = self.icon_of(id);
        let c = pos2(inner.left() + 12.0 + 6.5, inner.center().y);
        env.shell.icons_mut().paint_at(ui, &icon, c, 15.0, with_alpha(pal.text, 0.4));
        let g = layout_job(ui, &title, font(skin.look, 800, skin.m.fs), with_alpha(pal.text, 0.4), (inner.width() - 60.0).max(40.0));
        ui.painter().galley(pos2(c.x + 7.5 + 7.0, c.y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    }

    /// The section being carried: its header, raised, following the pointer up and down.
    fn section_carried(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, layout: &Layout, id: &str, head: Rect) {
        let pal = &skin.pal;
        let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::new("dock-carried-section")));
        let r = head.shrink2(vec2(4.0, 2.0));
        p.add(crate::app::shell::widgets::shadow_shape(r, skin.m.radius_small, &pal.shadow_small));
        p.rect_filled(r, cr(skin.m.radius_small), pal.raised);
        p.rect_stroke(r, cr(skin.m.radius_small), Stroke::new(1.0, pal.sunny), egui::StrokeKind::Inside);
        let title = self.title_of(layout, id);
        let icon = self.icon_of(id);
        let c = pos2(r.left() + 10.0 + 6.5, r.center().y);
        env.shell.icons_mut().paint_at_layer(ui.ctx(), &p, "grip", c, 13.0, pal.muted);
        env.shell.icons_mut().paint_at_layer(ui.ctx(), &p, &icon, pos2(c.x + 6.5 + 8.0, c.y), 15.0, pal.text);
        let g = p.layout_no_wrap(title, font(skin.look, 800, skin.m.fs), pal.text);
        p.galley(pos2(c.x + 6.5 + 8.0 + 7.5 + 7.0, c.y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    }

    // ------------------------------------------------------------ the rail

    #[allow(clippy::too_many_arguments)]
    fn right_rail(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, layout: &Layout, plans: &[RightGroupPlan], rail: Rect, collapsed: bool) {
        let pal = &skin.pal;
        let m = &skin.m;
        let cosy = skin.look == Look::Cosy;
        let radius = if cosy { m.radius } else { 0.0 };
        // The rail's own tinted ground, with a line down its left unless the side is folded away.
        let ground = mix(pal.bg, pal.panel, 0.35);
        let r2 = (radius as u8).min(255);
        ui.painter().rect_filled(rail.shrink(1.0), egui::CornerRadius { nw: 0, sw: 0, ne: r2.saturating_sub(1), se: r2.saturating_sub(1) }, ground);
        if !collapsed {
            ui.painter().line_segment([pos2(rail.left(), rail.top() + 1.0), pos2(rail.left(), rail.bottom() - 1.0)], Stroke::new(1.0, pal.line_soft));
        }
        let zone = Zone::Right;
        let stacked = plans.len() > 1;
        let first = &plans[0];
        let chosen_of = |p: &RightGroupPlan| -> Option<String> {
            if collapsed {
                None
            } else if p.on_props {
                Some(PROPS.to_string())
            } else {
                p.active.clone()
            }
        };
        let locked = self.locked();
        let dragged = self.st.drag.as_ref().filter(|d| d.state.kind != DragKind::Tools).and_then(|d| d.state.panels.first().cloned());
        let inner = Rect::from_min_max(pos2(rail.left() + 4.0, rail.top() + 6.0), pos2(rail.right() - 4.0, rail.bottom() - 6.0));
        // The places scroll when there are more than fit; the Panels and fold buttons stay at the foot.
        let footer_h = 7.0 + 18.0 + 3.0 + 12.0 + 6.0 + 2.0 + 26.0 + 6.0;
        let area = Rect::from_min_max(inner.min, pos2(inner.right(), (inner.bottom() - footer_h).max(inner.top() + 40.0)));
        if ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| area.contains(p)) {
            let d = ui.input(|i| i.smooth_scroll_delta.y);
            if d != 0.0 {
                self.st.rail_scroll = (self.st.rail_scroll - d).clamp(0.0, (self.st.rail_content - area.height()).max(0.0));
                ui.ctx().request_repaint();
            }
        }
        self.st.rail_scroll = self.st.rail_scroll.clamp(0.0, (self.st.rail_content - area.height()).max(0.0));
        let mut y = area.top() - self.st.rail_scroll;
        let y_start = y;
        let outer = ui;
        let mut child = outer.new_child(egui::UiBuilder::new().max_rect(area));
        child.set_clip_rect(area.intersect(outer.clip_rect()));
        let ui = &mut child;
        let mut pick: Option<(String, usize)> = None;
        let mut menu: Option<(Pos2, String)> = None;
        let mut hide: Option<String> = None;
        let w = inner.width();
        let label_font = font(skin.look, 700, 10.5);
        // Each item: an icon over its name.
        let mut item = |this: &mut Dock, ui: &mut Ui, env: &mut Env, y: &mut f32, id: &str, p: &RightGroupPlan, drawn: &mut Vec<(String, super::drag::Rect)>, drop_at: Option<i64>, index_in: i64| {
            let is_props = id == PROPS;
            let title = if is_props { "Properties".to_string() } else { this.title_of(layout, id) };
            let label = if is_props { "Properties".to_string() } else { layout.names.as_ref().and_then(|n| n.get(id).cloned()).unwrap_or_else(|| this.info.short_name(id, this.titles.get(id).map_or(id, |t| t.0.as_str()))) };
            let g = wrap_centered(ui, &label, label_font.clone(), pal.muted, w - 4.0);
            let h = 7.0 + 18.0 + 3.0 + g.size().y + 6.0;
            let r = Rect::from_min_size(pos2(inner.left(), *y), vec2(w, h));
            *y += h + 2.0;
            if !ui.is_rect_visible(r) {
                return;
            }
            drawn.push((id.to_string(), to_r(r.translate(this.st.cur_origin))));
            let on = chosen_of(p).as_deref() == Some(id);
            let resp = ui.interact(r, Id::new(("rd-item", id)), Sense::click_and_drag()).hand();
            let is_drag = dragged.as_deref() == Some(id);
            let hov = resp.hovered() && dragged.is_none();
            let (bg, fg) = if on { (Some(pal.chosen_bg), pal.chosen_fg) } else if hov { (Some(pal.hover_bg), pal.text) } else { (None, pal.muted) };
            let alpha = if is_drag { 0.4 } else { 1.0 };
            let br = if cosy { m.radius_small } else { 2.0 };
            if let Some(bg) = bg {
                ui.painter().rect_filled(r, cr(br), with_alpha(bg, alpha));
            }
            let icon = if is_props { "sliders".to_string() } else { this.icon_of(id) };
            env.shell.icons_mut().paint_at(ui, &icon, pos2(r.center().x, r.top() + 7.0 + 9.0), 18.0, with_alpha(fg, alpha));
            let g = wrap_centered(ui, &label, label_font.clone(), with_alpha(fg, alpha), w - 4.0);
            ui.painter().galley(pos2(r.center().x, r.top() + 7.0 + 18.0 + 3.0), g, Color32::PLACEHOLDER);
            // Where a carried tab would go.
            if let (Some(d), true) = (drop_at, dragged.is_some()) {
                if d == index_in {
                    ui.painter().rect_filled(Rect::from_min_size(pos2(r.left() + 6.0, r.top() - 3.0), vec2(r.width() - 12.0, 3.0)), cr(2.0), pal.accent);
                }
            }
            if resp.hovered() && dragged.is_none() {
                let blurb = if is_props { "Settings for what you are doing now: the tool, colours and whatever you have selected.".to_string() } else { this.info.info_for(id, &title).blurb };
                let how = if is_props { "" } else if locked { " Right-click for more." } else { " Drag to move it. Right-click for more." };
                this.tip(ui, &resp, &title, Some(&format!("{blurb}{how}")), &[]);
            }
            if resp.clicked() {
                pick = Some((id.to_string(), p.index));
            }
            if !is_props {
                if resp.drag_started() {
                    if locked {
                        env.shell.say(super::lock::locked_reason(super::lock::LockKind::Panels, super::lock::Doing::Move));
                    } else {
                        this.begin_panel_drag(ui.ctx(), id, title.clone());
                    }
                }
                if resp.secondary_clicked() {
                    menu = Some((ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.left_bottom()), id.to_string()));
                }
            }
            let _ = &mut hide;
        };
        let _ = &mut item;
        // The strip a drop lands on: every group's places in order.
        let mut strips: Vec<(Rect, StripInfo)> = Vec::new();
        let mut gy_start;
        for p in plans {
            let at = PlaceAt::Zone { zone, group: if p.index == 0 { None } else { Some(p.index) } };
            let drop_at = self.st.drag.as_ref().and_then(|d| drop_index_for(d.state.target.as_ref(), &at, p.tabs.len()));
            gy_start = y;
            let mut drawn: Vec<(String, super::drag::Rect)> = Vec::new();
            let mut index = 0i64;
            if !p.sections.is_empty() {
                item(self, ui, env, &mut y, PROPS, p, &mut drawn, drop_at, 0);
            }
            for (gi, (_, ids)) in p.places.iter().enumerate() {
                if gi > 0 || !p.sections.is_empty() {
                    y += 4.0;
                    ui.painter().line_segment([pos2(inner.left() + 8.0, y), pos2(inner.right() - 8.0, y)], Stroke::new(1.0, pal.line));
                    y += 1.0 + 4.0;
                }
                for id in ids {
                    let pos = p.tabs.iter().position(|t| t == id).map_or(index, |i| i as i64);
                    item(self, ui, env, &mut y, id, p, &mut drawn, drop_at, pos);
                    index += 1;
                }
            }
            let strip_rect = Rect::from_min_max(pos2(rail.left(), gy_start), pos2(rail.right(), y.max(gy_start + 1.0)));
            strips.push((strip_rect.translate(self.st.cur_origin), StripInfo { at: at.clone(), tabs: p.tabs.clone(), vertical: true, drawn }));
        }
        let _ = first;
        self.st.rail_content = y - y_start;
        let ui = outer;
        // The Panels button and the fold button, at the foot.
        let fold = Rect::from_center_size(pos2(rail.center().x, rail.bottom() - 6.0 - 13.0), vec2(26.0, 26.0));
        let (icon, tip) = if collapsed { ("chevron-left", "Open the side") } else { ("chevron-right", "Fold the side away") };
        if self.icon_btn(ui, env, skin, fold, icon, 14.0, tip, Id::new(("dock-fold", zone.name()))) {
            self.model.borrow_mut().toggle_collapsed(zone, None);
        }
        let ph = 7.0 + 18.0 + 3.0 + 12.0 + 6.0;
        let pb = Rect::from_min_size(pos2(inner.left(), fold.top() - 2.0 - ph), vec2(w, ph));
        let open = self.shared.picker.get();
        let resp = ui.interact(pb, Id::new("dock-panels-button"), Sense::click()).hand();
        if open || resp.hovered() {
            ui.painter().rect_filled(pb, cr(if cosy { m.radius_small } else { 2.0 }), if open { with_alpha(pal.accent, 0.22) } else { pal.hover_bg });
        }
        let col = if open || resp.hovered() { pal.text } else { pal.muted };
        env.shell.icons_mut().paint_at(ui, "workspace", pos2(pb.center().x, pb.top() + 7.0 + 9.0), 18.0, col);
        let g = wrap_centered(ui, "Panels", label_font.clone(), col, w - 4.0);
        ui.painter().galley(pos2(pb.center().x, pb.top() + 7.0 + 18.0 + 3.0), g, Color32::PLACEHOLDER);
        if resp.clicked() {
            self.shared.picker.set(!open);
        }
        if resp.hovered() {
            self.tip(ui, &resp, "All panels", Some("Every panel with what it's for. Open one, or bring back one you closed."), &[]);
        }
        self.st.panels_button = Some(pb);
        // They are places a drop can land (in screen coordinates).
        for (r, strip) in strips {
            self.st.regions.push(Region { rect: r, edge: None, strip: Some((r, strip)), area: None, in_float: None });
        }
        if let Some((id, gi)) = pick {
            if id == PROPS {
                let to = self.st.last_section.clone().filter(|s| plans[0].sections.contains(s)).or_else(|| plans[0].sections.first().cloned());
                if let Some(to) = to {
                    self.model.borrow_mut().set_active(zone, &to);
                }
            } else {
                let p = &plans[gi.min(plans.len() - 1)];
                // Pressing the open one again folds the side away, like Illustrator's icon strip (a stacked side keeps its groups in view).
                if !stacked && Some(&id) == p.active.as_ref() && !collapsed && !p.on_props {
                    self.model.borrow_mut().toggle_collapsed(zone, Some(true));
                } else {
                    self.model.borrow_mut().set_active(zone, &id);
                    *self.shared.last_panel.borrow_mut() = Some(id.clone());
                }
            }
        }
        if let Some((p, id)) = menu {
            self.st.menu = Some(super::menus::Menu { at: p, ..panel_menu(&self.model.borrow(), self, &id) });
        }
        let _: HashSet<String> = HashSet::new();
    }

    /// A small round-cornered icon button; true when pressed.
    #[allow(clippy::too_many_arguments)]
    pub fn icon_btn(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, rect: Rect, icon: &str, size: f32, tip: &str, id: Id) -> bool {
        let resp = ui.interact(rect, id, Sense::click()).hand();
        if resp.hovered() {
            ui.painter().rect_filled(rect, cr(skin.m.radius_small), skin.pal.hover_bg);
        }
        let col = if resp.hovered() { skin.pal.text } else { skin.pal.muted };
        env.shell.icons_mut().paint_at(ui, icon, rect.center(), size, col);
        if resp.hovered() {
            self.tip(ui, &resp, tip, None, &[]);
        }
        resp.clicked()
    }
}

fn layout_job(ui: &Ui, text: &str, f: egui::FontId, c: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::simple_format(text.to_string(), TextFormat { font_id: f, color: c, ..Default::default() });
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    ui.painter().layout_job(job)
}

/// A name centred under its icon, dropping to a second line at a space rather than running past the edge. A single word too long
/// for the line is the only thing broken part way.
fn wrap_centered(ui: &Ui, text: &str, f: egui::FontId, c: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let lay = |anywhere: bool| {
        let mut job = LayoutJob::simple_format(text.to_string(), TextFormat { font_id: f.clone(), color: c, line_height: Some((f.size * 1.15).round()), ..Default::default() });
        job.wrap.max_width = width.max(10.0);
        job.wrap.break_anywhere = anywhere;
        job.halign = egui::Align::Center;
        ui.painter().layout_job(job)
    };
    let g = lay(false);
    if g.size().x > width.max(10.0) + 0.5 { lay(true) } else { g }
}

/// The help topic a panel names (`panel.help`), or `fallback` when it names none.
fn help_of(env: &Env, id: &str, fallback: &str) -> String {
    env.shell.registry.get_panel(id).and_then(|p| p.help.clone()).unwrap_or_else(|| fallback.to_string())
}
