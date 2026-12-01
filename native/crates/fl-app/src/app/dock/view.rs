//! The docked zones (`DockView.tsx`, `DockGroup.tsx` and the `.ui-zone`, `.ui-tab*` and splitter rules of `ui.css`): a box for each of
//! the four sides, its groups of tabs, the tab bar over each, and the lines you pull to change a size.

use egui::{Color32, CornerRadius, CursorIcon, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use super::drag::{AreaInfo, DragKind, PlaceAt, StripInfo, drop_index_for, split_for};
use super::fit::{FitMode, NAMED_PANELS, TabFitInput, fit_tabs};
use super::menus::{Menu, panel_menu};
use super::model::*;
use super::rects::{Gaps, Rects, compute};
use super::ui::{Dock, Env, Region, Skin, ZoneSplit, GroupSplit};
use crate::app::shell::theme::{Look, font};
use crate::app::shell::widgets::{layout, shadow_shape, with_alpha};

pub fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

/// A dashed outline (the drop target's mark).
pub fn dashed(ui: &Ui, rect: Rect, stroke: Stroke) {
    let pts = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
    ui.painter().add(Shape::dashed_line(&pts, stroke, 6.0, 4.0));
}

impl Dock {
    pub fn draw_main(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, avail: Rect, centre: &mut dyn FnMut(&mut Ui, Rect)) {
        let layout = self.model.borrow().layout().clone();
        let gaps = Gaps { gap: skin.m.gap, pad: skin.m.pad, tab_h: skin.m.tab_h };
        let away = self.shared.away.get();
        let (rects, fx, fy) = compute(avail, &layout, &gaps, away, self.st.folds_x, self.st.folds_y);
        self.st.folds_x = fx;
        self.st.folds_y = fy;
        for z in ZONES {
            if let Some(r) = rects.of(z) {
                self.draw_zone(ui, env, skin, &layout, z, r, rects.folded[z.idx()]);
            }
        }
        centre(ui, rects.canvas);
        self.draw_splitters(ui, env, skin, &layout, &rects);
        self.st.canvas = Some(rects.canvas);
    }

    fn zone_frame(&self, ui: &Ui, skin: &Skin, rect: Rect) {
        let radius = if skin.look == Look::Cosy { skin.m.radius } else { 0.0 };
        if skin.look == Look::Cosy {
            ui.painter().add(shadow_shape(rect, radius, &skin.pal.shadow_small));
        }
        ui.painter().rect_filled(rect, cr(radius), skin.pal.panel);
        ui.painter().rect_stroke(rect, cr(radius), Stroke::new(1.0, skin.pal.line_soft), StrokeKind::Inside);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_zone(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, layout: &Layout, zone: Zone, rect: Rect, folded: bool) {
        self.zone_frame(ui, skin, rect);
        let z = &layout[zone];
        let groups = groups_of(z);
        if folded {
            self.draw_rail(ui, env, skin, layout, zone, rect, &groups);
            return;
        }
        let shares = shares_of(z);
        let n = groups.len();
        let across = zone.horizontal();
        let sep = 7.0;
        let extent = (if across { rect.width() } else { rect.height() }) - sep * (n - 1) as f32;
        let mut at = if across { rect.left() } else { rect.top() };
        let radius = if skin.look == Look::Cosy { skin.m.radius } else { 0.0 };
        let clip = ui.painter().with_clip_rect(rect);
        let _ = (clip, radius);
        for (gi, g) in groups.iter().enumerate() {
            let len = extent * shares[gi] as f32;
            let sub = if across { Rect::from_min_max(pos2(at, rect.top()), pos2(at + len, rect.bottom())) } else { Rect::from_min_max(pos2(rect.left(), at), pos2(rect.right(), at + len)) };
            self.draw_group(ui, env, skin, layout, zone, gi, n, g, sub, false);
            at += len;
            if gi + 1 < n {
                // The line between two groups, pulled to share the room differently.
                let line = if across { Rect::from_min_max(pos2(at + 3.0, rect.top()), pos2(at + 4.0, rect.bottom())) } else { Rect::from_min_max(pos2(rect.left(), at + 3.0), pos2(rect.right(), at + 4.0)) };
                ui.painter().rect_filled(line, 0.0, skin.pal.line_soft);
                let grab = line.expand2(if across { vec2(4.0, 0.0) } else { vec2(0.0, 4.0) });
                self.group_splitter(ui, skin, zone, gi, grab, extent, across, &shares);
                at += sep;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn group_splitter(&mut self, ui: &mut Ui, skin: &Skin, zone: Zone, boundary: usize, grab: Rect, extent: f32, across: bool, shares: &[f64]) {
        let resp = ui.interact(grab, Id::new(("dock-gsplit", zone.name(), boundary)), Sense::click_and_drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(if across { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical });
            let c = grab.center();
            let r = if across { Rect::from_center_size(c, vec2(3.0, 44.0)) } else { Rect::from_center_size(c, vec2(44.0, 3.0)) };
            ui.painter().rect_filled(r, cr(3.0), skin.pal.sunny);
        }
        if resp.drag_started() && !self.locked() {
            self.st.group_split = Some(GroupSplit { zone, boundary, start_first: shares[boundary], start: ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()).map_or(0.0, |p| if across { p.x } else { p.y }), extent });
        }
        if resp.double_clicked() && !self.locked() {
            self.model.borrow_mut().even_group_split(zone, boundary as i64);
        }
        if let (Some(gs), true) = (self.st.group_split.clone(), resp.dragged()) {
            if gs.zone == zone && gs.boundary == boundary && gs.extent > 0.0 {
                if let Some(p) = resp.interact_pointer_pos() {
                    let now = if across { p.x } else { p.y };
                    self.model.borrow_mut().set_group_split(zone, boundary as i64, gs.start_first + ((now - gs.start) / gs.extent) as f64, false);
                }
            }
        }
        if resp.drag_stopped() && self.st.group_split.take().is_some() {
            self.model.borrow_mut().flush();
        }
    }

    fn draw_splitters(&mut self, ui: &mut Ui, _env: &mut Env, skin: &Skin, layout: &Layout, rects: &Rects) {
        for z in ZONES {
            let Some(r) = rects.splitter[z.idx()] else { continue };
            let resp = ui.interact(r, Id::new(("dock-split", z.name())), Sense::click_and_drag());
            let vertical = !z.horizontal();
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(if vertical { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical });
                let grip = if skin.look == Look::Crisp { if vertical { Rect::from_center_size(r.center(), vec2(2.0, r.height())) } else { Rect::from_center_size(r.center(), vec2(r.width(), 2.0)) } } else if vertical { Rect::from_center_size(r.center(), vec2(3.0, 44.0)) } else { Rect::from_center_size(r.center(), vec2(44.0, 3.0)) };
                ui.painter().rect_filled(grip, cr(if skin.look == Look::Crisp { 0.0 } else { 3.0 }), skin.pal.sunny);
            }
            if resp.drag_started() {
                if self.locked() {
                    // A press that goes nowhere says why.
                    _env.shell.say(super::lock::locked_reason(super::lock::LockKind::Panels, super::lock::Doing::Size));
                } else if let Some(p) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()) {
                    self.st.zone_split = Some(ZoneSplit { zone: z, start_size: layout[z].size, start: if vertical { p.x } else { p.y } });
                }
            }
            if resp.double_clicked() && !self.locked() {
                self.model.borrow_mut().resize_zone(z, z.default_size(), true);
            }
            if let (Some(zs), true) = (self.st.zone_split.clone(), resp.dragged()) {
                if zs.zone == z {
                    if let Some(p) = resp.interact_pointer_pos() {
                        // Dragging right grows the left side, left grows the right side; down grows the top, up grows the bottom.
                        let sign = if matches!(z, Zone::Left | Zone::Top) { 1.0 } else { -1.0 };
                        let now = if vertical { p.x } else { p.y };
                        self.model.borrow_mut().resize_zone(z, zs.start_size + sign * (now - zs.start) as f64, false);
                    }
                }
            }
            if resp.drag_stopped() && self.st.zone_split.take().is_some() {
                self.model.borrow_mut().flush();
            }
        }
    }

    /// A side folded away: a column of its icons (or, along the top and bottom, its tab bar alone).
    #[allow(clippy::too_many_arguments)]
    fn draw_rail(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, layout: &Layout, zone: Zone, rect: Rect, groups: &[Group]) {
        let tabs: Vec<String> = groups.iter().flat_map(|g| g.tabs.clone()).collect();
        if zone.horizontal() {
            if let Some(g) = groups.first() {
                self.draw_group(ui, env, skin, layout, zone, 0, 1, g, rect, true);
            }
            return;
        }
        // The fold button at the top, then an icon for each panel.
        let fold = Rect::from_center_size(pos2(rect.center().x, rect.top() + 6.0 + 12.0), vec2(24.0, 24.0));
        if self.icon_button(ui, env, skin, fold, if zone == Zone::Left { "chevron-right" } else { "chevron-left" }, 14.0, "Open panels", Id::new(("dock-fold", zone.name()))) {
            self.model.borrow_mut().toggle_collapsed(zone, Some(false));
        }
        let mut y = fold.bottom() + 8.0;
        let active = groups.first().and_then(|g| g.active.clone());
        for id in tabs {
            let r = Rect::from_center_size(pos2(rect.center().x, y + 16.0), vec2(32.0, 32.0));
            y += 36.0;
            let resp = ui.interact(r, Id::new(("dock-rail-tab", &id)), Sense::click());
            let on = active.as_deref() == Some(id.as_str());
            if on || resp.hovered() {
                ui.painter().rect_filled(r, cr(skin.m.radius_small), if on { skin.pal.chosen_bg } else { skin.pal.hover_bg });
            }
            let col = if on { skin.pal.chosen_fg } else if resp.hovered() { skin.pal.text } else { skin.pal.muted };
            let icon = self.icon_of(&id);
            env.shell.icons_mut().paint_at(ui, &icon, r.center(), 15.0, col);
            let title = self.title_of(layout, &id);
            if resp.on_hover_text(title).clicked() {
                // Opening a tab from the rail opens the side.
                self.model.borrow_mut().set_active(zone, &id);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn icon_button(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, rect: Rect, icon: &str, size: f32, tip: &str, id: Id) -> bool {
        let resp = ui.interact(rect, id, Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, cr(skin.m.radius_small), skin.pal.hover_bg);
        }
        let col = if resp.hovered() { skin.pal.text } else { skin.pal.muted };
        env.shell.icons_mut().paint_at(ui, icon, rect.center(), size, col);
        resp.on_hover_text(tip).clicked()
    }

    /// One group: its tab bar, and the front panel under it.
    #[allow(clippy::too_many_arguments)]
    fn draw_group(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, layout: &Layout, zone: Zone, gi: usize, count: usize, g: &Group, rect: Rect, folded_bar_only: bool) {
        let m = &skin.m;
        let bar_h = if folded_bar_only { m.tab_h + 4.0 } else { m.tab_h };
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), bar_h.min(rect.height())));
        let body = Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max);
        let at = PlaceAt::Zone { zone, group: if gi == 0 { None } else { Some(gi) } };
        let group_idx = if gi == 0 { None } else { Some(gi) };
        let active = g.active.clone().or_else(|| g.tabs.first().cloned()).unwrap_or_default();
        let first = gi == 0;
        let collapsed = layout[zone].collapsed || folded_bar_only;
        // Record the places a drop can land.
        let strip = StripInfo { at: at.clone(), tabs: g.tabs.clone(), vertical: false, drawn: vec![] };
        let mut drawn: Vec<(String, Rect)> = Vec::new();

        // The bar's line, and what is on it.
        if !folded_bar_only {
            ui.painter().line_segment([pos2(bar.left(), bar.bottom() - 0.5), pos2(bar.right(), bar.bottom() - 0.5)], Stroke::new(1.0, skin.pal.line_soft));
        }
        let fold_w = if first { 24.0 } else { 0.0 };
        let panels_w = if first && zone == Zone::Right { 24.0 } else { 0.0 };
        let avail = bar.width() - 8.0 - fold_w - panels_w - 6.0;
        let font_t = font(skin.look, 700, m.fs_small);
        let mut full = Vec::new();
        let mut icon_w = Vec::new();
        let titles: Vec<String> = g.tabs.iter().map(|id| self.title_of(layout, id)).collect();
        for (i, id) in g.tabs.iter().enumerate() {
            let tw = layout_width(ui, &titles[i], font_t.clone());
            full.push((10.0 + 15.0 + 6.0 + tw + 10.0 + if *id == active && !collapsed { 23.0 } else { 0.0 }) as f64);
            icon_w.push(35.0f64);
        }
        let pinned: Vec<i64> = g.tabs.iter().enumerate().filter(|(_, t)| NAMED_PANELS.contains(&t.as_str())).map(|(i, _)| i as i64).collect();
        let active_ix = g.tabs.iter().position(|t| *t == active).unwrap_or(0);
        let fit = fit_tabs(&TabFitInput { avail: avail as f64, gap: 2.0, full: &full, icon: &icon_w, active: active_ix, more: 40.0, pinned: &pinned });
        let icon_only = fit.mode != FitMode::Full;
        let dragged = self.st.drag.as_ref().filter(|d| d.state.kind != DragKind::Tools).and_then(|d| d.state.panels.first().cloned());
        let drop_at = self.st.drag.as_ref().and_then(|d| drop_index_for(d.state.target.as_ref(), &at, g.tabs.len()));

        let mut x = bar.left() + 4.0;
        let top = bar.top() + 4.0;
        let tab_h = (bar_h - 5.0).max(10.0);
        let mut menu: Option<(Pos2, Menu)> = None;
        let mut hide: Option<String> = None;
        let mut pick: Option<String> = None;
        for (i, id) in g.tabs.iter().enumerate() {
            if !fit.shown.contains(&i) {
                continue;
            }
            let on = *id == active;
            let named = !icon_only || fit.named.contains(&i);
            let w = if named { full[i] as f32 - if on && !collapsed { 0.0 } else { 0.0 } } else { icon_w[i] as f32 };
            let w = if named && !(on && !collapsed) { w } else { w };
            let tab = Rect::from_min_size(pos2(x, top), vec2(w, tab_h));
            x += w + 2.0;
            drawn.push((id.clone(), tab));
            let resp = ui.interact(tab, Id::new(("dock-tab", id)), Sense::click_and_drag());
            let chosen = on && !collapsed;
            let hov = resp.hovered() && dragged.is_none();
            let (bg, fg) = if chosen { (Some(skin.pal.chosen_bg), skin.pal.chosen_fg) } else if hov { (Some(skin.pal.hover_bg), skin.pal.text) } else { (None, skin.pal.muted) };
            let top_r = (m.radius - 2.0).max(0.0);
            let rr = if skin.look == Look::Crisp { cr(0.0) } else { CornerRadius { nw: top_r.round() as u8, ne: top_r.round() as u8, sw: 0, se: 0 } };
            let alpha = if dragged.as_deref() == Some(id.as_str()) { 0.4 } else { 1.0 };
            if let Some(bg) = bg {
                ui.painter().rect_filled(tab, rr, with_alpha(bg, alpha));
            }
            let icon = self.icon_of(id);
            let icon_x = if named { tab.left() + 10.0 + 7.5 } else { tab.center().x };
            env.shell.icons_mut().paint_at(ui, &icon, pos2(icon_x, tab.center().y), 15.0, with_alpha(fg, alpha));
            if named {
                let gal = layout_text(ui, &titles[i], font_t.clone(), with_alpha(fg, alpha));
                ui.painter().galley(pos2(tab.left() + 10.0 + 15.0 + 6.0, tab.center().y - gal.size().y / 2.0), gal, Color32::PLACEHOLDER);
            }
            // The mark where a dropped tab would go.
            if let Some(d) = drop_at {
                let bar_x = if d == i as i64 { Some(tab.left() - 3.0) } else if d == i as i64 + 1 && i + 1 == g.tabs.len() { Some(tab.right()) } else { None };
                if let (Some(bx), true) = (bar_x, dragged.is_some()) {
                    ui.painter().rect_filled(Rect::from_min_size(pos2(bx, tab.top() - 1.0), vec2(3.0, tab.height() + 1.0)), cr(2.0), skin.pal.accent);
                }
            }
            // The close button on the open tab.
            let mut closed = false;
            if chosen {
                let cb = Rect::from_center_size(pos2(tab.right() - 5.0 - 9.0, tab.center().y), vec2(18.0, 18.0));
                let cresp = ui.interact(cb, Id::new(("dock-tab-close", id)), Sense::click());
                if cresp.hovered() {
                    ui.painter().circle_filled(cb.center(), 9.0, with_alpha(fg, 0.18));
                }
                env.shell.icons_mut().paint_at(ui, "close", cb.center(), 12.0, with_alpha(fg, if cresp.hovered() { 1.0 } else { 0.6 }));
                if cresp.on_hover_text(format!("Close {}", titles[i])).clicked() {
                    hide = Some(id.clone());
                    closed = true;
                }
            }
            if !closed {
                if resp.clicked() {
                    pick = Some(id.clone());
                }
                if resp.drag_started() {
                    if self.locked() {
                        env.shell.say(super::lock::locked_reason(super::lock::LockKind::Panels, super::lock::Doing::Move));
                    } else {
                        self.begin_panel_drag(ui.ctx(), id, titles[i].clone());
                    }
                }
                if resp.secondary_clicked() {
                    let p = ui.input(|i| i.pointer.interact_pos()).unwrap_or(tab.left_bottom());
                    menu = Some((p, panel_menu(&self.model.borrow(), self, id)));
                }
                if resp.hovered() && dragged.is_none() {
                    let tip = if self.locked() { "Locked in place. Right-click for more." } else { "Drag to move it, out to a window, to another side or to the edge of a group to split. Right-click for more." };
                    resp.on_hover_text(format!("{}\n{}", titles[i], tip));
                }
            }
        }
        // "+N": the tabs there isn't room for.
        let mut after = x;
        if !fit.hidden.is_empty() {
            let label = format!("+{}", fit.hidden.len());
            let gal = layout_text(ui, &label, font(skin.look, 800, m.fs_small), skin.pal.text);
            let wpx = gal.size().x + 16.0 + 14.0;
            let b = Rect::from_min_size(pos2(x + 2.0, bar.top() + 3.0 + 1.0), vec2(wpx, tab_h - 4.0));
            let open = self.st.more == Some((zone, gi));
            let resp = ui.interact(b, Id::new(("dock-more", zone.name(), gi)), Sense::click());
            ui.painter().rect_filled(b, cr(999.0), with_alpha(skin.pal.accent, if open || resp.hovered() { 0.38 } else { 0.22 }));
            ui.painter().galley(pos2(b.left() + 8.0, b.center().y - gal.size().y / 2.0), gal.clone(), Color32::PLACEHOLDER);
            env.shell.icons_mut().paint_at(ui, "chevron-down", pos2(b.right() - 14.0, b.center().y), 12.0, skin.pal.text);
            if resp.clicked() {
                self.st.more = if open { None } else { Some((zone, gi)) };
            }
            after = b.right();
            if open {
                let rows: Vec<(String, String, String)> = fit.hidden.iter().map(|i| (g.tabs[*i].clone(), titles[*i].clone(), self.icon_of(&g.tabs[*i]))).collect();
                if let Some(id) = self.more_menu(ui, env, skin, b, &rows) {
                    pick = Some(id);
                    self.st.more = None;
                }
            }
        }
        let _ = after;

        // Fold button and the Panels button at the right end of the first group's bar.
        if first {
            let fold = Rect::from_center_size(pos2(bar.right() - 4.0 - 12.0, bar.center().y), vec2(24.0, 24.0));
            let (icon, tip) = if collapsed {
                (match zone { Zone::Left => "chevron-right", Zone::Right => "chevron-left", Zone::Bottom => "chevron-up", Zone::Top => "chevron-down" }, "Open panels")
            } else {
                (match zone { Zone::Left => "chevron-left", Zone::Right => "chevron-right", Zone::Bottom => "chevron-down", Zone::Top => "chevron-up" }, "Fold panels away")
            };
            if self.icon_button(ui, env, skin, fold, icon, 14.0, tip, Id::new(("dock-fold", zone.name()))) {
                self.model.borrow_mut().toggle_collapsed(zone, None);
            }
            if zone == Zone::Right {
                let pb = Rect::from_center_size(pos2(fold.left() - 12.0, bar.center().y), vec2(24.0, 24.0));
                if self.icon_button(ui, env, skin, pb, "workspace", 15.0, "All panels", Id::new("dock-panels-button")) {
                    self.shared.picker.set(!self.shared.picker.get());
                }
                self.st.panels_button = Some(pb);
            }
        }

        // The panel itself.
        if !collapsed && body.height() > 1.0 {
            self.panel_body(ui, env, skin, &active, body);
        }
        let _ = (count, group_idx);

        // Where a drop lands: the whole group joins its tabs; its edges toward the stack's ends make a new group.
        let mut strip = strip;
        let o = self.st.cur_origin;
        strip.drawn = drawn.into_iter().map(|(id, r)| (id, to_r(r.translate(o)))).collect();
        let area = AreaInfo { at: at.clone(), group: Some(gi), groups: Some(count), across: zone.horizontal(), rect: to_r(rect.translate(o)), strip_rect: Some(to_r(bar.translate(o))) };
        self.st.regions.push(Region { rect: rect.translate(o), edge: None, strip: Some((bar.translate(o), strip)), area: Some(area), in_float: None });
        self.mark_target(ui, skin, zone, gi, rect, body);

        if let Some(id) = hide {
            if !self.refuse(env.shell, super::lock::Doing::Arrange) {
                self.model.borrow_mut().hide_panel(&id);
            }
        }
        if let Some(id) = pick {
            self.model.borrow_mut().set_active(zone, &id);
            *self.shared.last_panel.borrow_mut() = Some(id);
        }
        if let Some((p, mnu)) = menu {
            self.st.menu = Some(Menu { at: p, ..mnu });
        }
    }

    /// The marks that say where a carried tab would land in this group.
    fn mark_target(&self, ui: &Ui, skin: &Skin, zone: Zone, gi: usize, rect: Rect, body: Rect) {
        let Some(d) = self.st.drag.as_ref().filter(|d| d.state.kind != DragKind::Tools) else { return };
        let group = if gi == 0 { None } else { Some(gi) };
        let sunny = skin.pal.sunny;
        dashed(ui, rect.shrink(4.0), Stroke::new(2.0, with_alpha(sunny, 0.8)));
        let over = drop_index_for(d.state.target.as_ref(), &PlaceAt::Zone { zone, group }, 0).is_some();
        if over {
            ui.painter().rect_stroke(rect.shrink(3.0), cr(2.0), Stroke::new(2.0, sunny), StrokeKind::Inside);
        }
        if let Some(s) = split_for(d.state.target.as_ref(), zone, group) {
            let across = zone.horizontal();
            let half = if across {
                if s == Split::Before { Rect::from_min_max(rect.min, pos2(rect.center().x, rect.bottom())) } else { Rect::from_min_max(pos2(rect.center().x, rect.top()), rect.max) }
            } else if s == Split::Before {
                Rect::from_min_max(rect.min, pos2(rect.right(), rect.center().y))
            } else {
                Rect::from_min_max(pos2(rect.left(), rect.center().y), rect.max)
            };
            let _ = body;
            ui.painter().rect_filled(half, cr(skin.m.radius_small), with_alpha(sunny, 0.28));
            ui.painter().rect_stroke(half, cr(skin.m.radius_small), Stroke::new(2.0, sunny), StrokeKind::Inside);
        }
    }

    /// The list under "+N".
    fn more_menu(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, anchor: Rect, rows: &[(String, String, String)]) -> Option<String> {
        let mut picked = None;
        let pal = &skin.pal;
        let area = egui::Area::new(Id::new("dock-more-menu")).order(egui::Order::Foreground).fixed_pos(pos2(anchor.right() - 190.0, anchor.bottom() + 4.0)).show(ui.ctx(), |ui| {
            egui::Frame::NONE.fill(pal.raised).stroke(Stroke::new(1.0, pal.line)).corner_radius(cr(skin.m.radius_small)).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                ui.set_min_width(190.0);
                for (id, title, icon) in rows {
                    let (r, resp) = ui.allocate_exact_size(vec2(190.0, 28.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, cr(skin.m.radius_small - 2.0), pal.hover_bg);
                    }
                    env.shell.icons_mut().paint_at(ui, icon, pos2(r.left() + 16.0, r.center().y), 14.0, pal.muted);
                    let g = layout(ui.painter(), title, font(skin.look, 600, skin.m.fs), pal.text);
                    ui.painter().galley(pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                    if resp.clicked() {
                        picked = Some(id.clone());
                    }
                }
            });
        });
        // A press outside closes it.
        if ui.input(|i| i.pointer.any_pressed()) && !area.response.rect.contains(ui.input(|i| i.pointer.interact_pos()).unwrap_or(Pos2::ZERO)) && !anchor.contains(ui.input(|i| i.pointer.interact_pos()).unwrap_or(Pos2::ZERO)) {
            self.st.more = None;
        }
        picked
    }
}

pub fn to_r(r: Rect) -> super::drag::Rect {
    super::drag::Rect { left: r.left() as f64, top: r.top() as f64, right: r.right() as f64, bottom: r.bottom() as f64 }
}

pub fn layout_width(ui: &Ui, text: &str, f: egui::FontId) -> f32 {
    layout(ui.painter(), text, f, Color32::WHITE).size().x
}

pub fn layout_text(ui: &Ui, text: &str, f: egui::FontId, c: Color32) -> std::sync::Arc<egui::Galley> {
    layout(ui.painter(), text, f, c)
}
