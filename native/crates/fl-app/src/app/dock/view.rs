//! The docked zones (`DockView.tsx`, `DockGroup.tsx` and the `.ui-zone`, `.ui-tab*` and splitter rules of `ui.css`): a box for each of
//! the four sides, its groups of tabs, the tab bar over each, and the lines you pull to change a size.

use crate::app::shell::pointer::Pointer;
use crate::app::shell::pointer::PointerExt;
use egui::{Color32, CornerRadius, Id, Key, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use super::drag::{AreaInfo, DragKind, PlaceAt, StripInfo, drop_index_for, split_for};
use super::fit::{FitMode, NAMED_PANELS, TabFitInput, fit_tabs};
use super::menus::{Menu, panel_menu};
use super::model::*;
use super::rects::{Gaps, Rects, compute_with_rail};
use super::ui::{Dock, Env, Region, Skin, ZoneSplit, GroupSplit};
use crate::app::shell::theme::{Look, font};
use crate::app::shell::widgets::{layout, shadow_shape, with_alpha};

/// While a control has the keyboard the arrow keys are its own, so egui does not use them to move the focus along.
pub fn keep_arrows(ui: &Ui, resp: &egui::Response) {
    if resp.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, tab: false, escape: false }));
    }
}

pub fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

/// A dashed outline (the drop target's mark).
pub fn dashed(p: &egui::Painter, rect: Rect, stroke: Stroke) {
    let pts = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
    p.add(Shape::dashed_line(&pts, stroke, 6.0, 4.0));
}

impl Dock {
    pub fn draw_main(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, avail: Rect, centre: &mut dyn FnMut(&mut Ui, Rect)) {
        let mut layout = self.model.borrow().layout().clone();
        // On a small screen the panels start a little smaller (what was dragged to a size of your own is left alone).
        if crate::app::more6::screen::is_compact() {
            for z in crate::app::dock::model::ZONES {
                layout[z].size = crate::app::more6::screen::fit_zone_size(z, layout[z].size, true);
            }
        }
        // The page behind the zones: the gaps between them are this colour, not the window's own.
        ui.painter().rect_filled(avail, 0.0, skin.pal.bg);
        let gaps = Gaps { gap: skin.m.gap, pad: skin.m.pad, tab_h: skin.m.tab_h, right_rail: if env.shell.prefs.right_side == crate::app::prefs::fields::RightSide::Tabs { 0.0 } else { super::right::RAIL_W } };
        self.st.one_group_right = env.shell.prefs.right_side != crate::app::prefs::fields::RightSide::Tabs;
        let away = self.shared.away.get();
        // The tool rail docked on a side asks for its room first.
        let docked = match layout.tools.place {
            ToolsPlace::Zone(z) => Some(z),
            ToolsPlace::Float => None,
        };
        let extent = docked.map(|z| (z, self.rail_extent(env, skin, z)));
        let (mut rects, fx, fy) = compute_with_rail(avail, &layout, &gaps, away, self.st.folds_x, self.st.folds_y, extent);
        self.st.folds_x = fx;
        self.st.folds_y = fy;
        self.note_rail_geometry(&rects);
        self.rail.prev_hits = std::mem::take(&mut self.rail.hits);
        for z in ZONES {
            if let Some(r) = rects.of(z) {
                self.draw_zone(ui, env, skin, &layout, z, r, rects.folded[z.idx()]);
            }
        }
        if let (Some(r), Some(z)) = (rects.rail, docked) {
            self.draw_tool_rail(ui, env, skin, r, z);
        }
        // The tool bar takes a strip off the top of the canvas, so the rulers, the page and everything that asks where the canvas is sit below it.
        let whole = rects.canvas;
        if env.shell.prefs.tool_bar {
            if let Some(strip) = self.tool_bar_strip(whole) {
                self.draw_tool_bar(ui, env, skin, strip);
                rects.canvas = Rect::from_min_max(pos2(whole.left(), strip.bottom()), whole.max);
            }
        }
        centre(ui, rects.canvas);
        self.canvas_frame(ui, skin, whole);
        self.draw_splitters(ui, env, skin, &layout, &rects);
        if docked.is_none() {
            let win = ui.ctx().content_rect();
            self.draw_tool_float(ui, env, skin, win);
        }
        self.st.canvas = Some(rects.canvas);
    }

    /// The strip of the canvas the tool bar takes, when there is room for it as well as a canvas worth drawing on.
    fn tool_bar_strip(&self, canvas: Rect) -> Option<Rect> {
        let h = crate::app::tool_options::BAR_H;
        (self.panels.has("tool-options") && canvas.height() >= h + 160.0 && canvas.width() >= 320.0).then(|| Rect::from_min_size(canvas.min, vec2(canvas.width(), h)))
    }

    /// The tool bar (`app/tool_options/bar.rs`): the tool's few main settings in a row above the canvas, in the panel's own colour.
    fn draw_tool_bar(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, strip: Rect) {
        let pal = &skin.pal;
        ui.painter().rect_filled(strip, 0.0, pal.panel);
        ui.painter().line_segment([pos2(strip.left(), strip.bottom() - 0.5), pos2(strip.right(), strip.bottom() - 0.5)], Stroke::new(1.0, pal.line_soft));
        let inner = strip.shrink2(vec2(14.0, 0.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)));
        child.set_clip_rect(strip.intersect(ui.clip_rect()));
        crate::app::quests::targets::note(ui.ctx(), "tool-bar", strip);
        let mut cx = crate::app::dock::panel::PanelCx { store: env.store, shell: env.shell, pal: skin.pal.clone(), look: skin.look };
        if let Some(p) = self.panels.get_mut("tool-options") {
            p.bar(&mut child, &mut cx);
        }
    }

    /// The canvas's own border (`.ui-canvas`): what is drawn on it is cut to the rounded corners of the zone, by painting the four
    /// corners over in the page colour, and a line goes round it. The crisp look has no rounding, only a line down each side.
    fn canvas_frame(&self, ui: &Ui, skin: &Skin, rect: Rect) {
        let pal = &skin.pal;
        if skin.look == Look::Crisp {
            for x in [rect.left() + 0.5, rect.right() - 0.5] {
                ui.painter().line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(1.0, pal.line_soft));
            }
            return;
        }
        let r = skin.m.radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
        // Each corner is a fan of triangles from the square's corner to points along the arc.
        let steps = 14;
        let mut mesh = egui::Mesh::default();
        for (corner, centre, a0) in [
            (rect.left_top(), rect.left_top() + vec2(r, r), std::f32::consts::PI),
            (rect.right_top(), rect.right_top() + vec2(-r, r), std::f32::consts::PI * 1.5),
            (rect.right_bottom(), rect.right_bottom() + vec2(-r, -r), 0.0),
            (rect.left_bottom(), rect.left_bottom() + vec2(r, -r), std::f32::consts::FRAC_PI_2),
        ] {
            let base = mesh.vertices.len() as u32;
            mesh.colored_vertex(corner, pal.bg);
            for i in 0..=steps {
                let a = a0 + std::f32::consts::FRAC_PI_2 * i as f32 / steps as f32;
                // A hair inside the rounding, under the line drawn over it, so no edge of the picture shows.
                mesh.colored_vertex(centre + vec2(a.cos(), a.sin()) * (r - 0.4), pal.bg);
            }
            for i in 0..steps as u32 {
                mesh.add_triangle(base, base + 1 + i, base + 2 + i);
            }
        }
        ui.painter().add(Shape::mesh(mesh));
        ui.painter().rect_stroke(rect, cr(r), Stroke::new(1.0, pal.line_soft), StrokeKind::Inside);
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
        // The right side as Properties and a labelled rail, when the preference says so.
        if zone == Zone::Right && env.shell.prefs.right_side != crate::app::prefs::fields::RightSide::Tabs {
            let merge = env.shell.prefs.right_side == crate::app::prefs::fields::RightSide::Inspector;
            self.draw_right(ui, env, skin, layout, rect, folded, merge);
            return;
        }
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
    pub(super) fn group_splitter(&mut self, ui: &mut Ui, skin: &Skin, zone: Zone, boundary: usize, grab: Rect, extent: f32, across: bool, shares: &[f64]) {
        let resp = ui.interact(grab, Id::new(("dock-gsplit", zone.name(), boundary)), Sense::click_and_drag());
        if resp.clicked() || resp.drag_started() {
            resp.request_focus();
        }
        keep_arrows(ui, &resp);
        if resp.has_focus() {
            self.st.moving_now = true;
        }
        if resp.has_focus() && !self.locked() {
            let (grow, shrink) = if across { (Key::ArrowRight, Key::ArrowLeft) } else { (Key::ArrowDown, Key::ArrowUp) };
            let step = if ui.input(|i| i.modifiers.shift) { 0.1 } else { 0.02 };
            let (g, sh, home, end, enter) = ui.input(|i| (i.num_presses(grow), i.num_presses(shrink), i.key_pressed(Key::Home), i.key_pressed(Key::End), i.key_pressed(Key::Enter)));
            if g > 0 {
                self.model.borrow_mut().nudge_group_split(zone, boundary as i64, step * g as f64);
            } else if sh > 0 {
                self.model.borrow_mut().nudge_group_split(zone, boundary as i64, -step * sh as f64);
            } else if home {
                self.model.borrow_mut().set_group_split(zone, boundary as i64, 0.0, true);
            } else if end {
                self.model.borrow_mut().set_group_split(zone, boundary as i64, 1.0, true);
            } else if enter {
                self.model.borrow_mut().even_group_split(zone, boundary as i64);
            }
        }
        if resp.hovered() && !resp.dragged() {
            self.tip(ui, &resp, "Share the room", Some("Drag to give one group more room, or press an arrow key. Double-click to share it evenly."), &[]);
        }
        if resp.hovered() || resp.dragged() {
            crate::app::shell::pointer::set(ui.ctx(), if across { Pointer::ColResize } else { Pointer::RowResize });
        }
        if resp.hovered() || resp.dragged() || resp.has_focus() {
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
            // A press on the line gives it the keyboard.
            if resp.clicked() || resp.drag_started() {
                resp.request_focus();
            }
            // Arrows resize (Shift for bigger steps), Home and End go to the smallest and largest, Enter resets.
            keep_arrows(ui, &resp);
            if resp.has_focus() {
                self.st.moving_now = true;
            }
            if resp.has_focus() && !self.locked() {
                let (grow, shrink) = match z {
                    Zone::Top => (Key::ArrowDown, Key::ArrowUp),
                    Zone::Left => (Key::ArrowRight, Key::ArrowLeft),
                    Zone::Right => (Key::ArrowLeft, Key::ArrowRight),
                    Zone::Bottom => (Key::ArrowUp, Key::ArrowDown),
                };
                let step = if ui.input(|i| i.modifiers.shift) { 64.0 } else { 16.0 };
                let (g, sh, home, end, enter) = ui.input(|i| (i.num_presses(grow), i.num_presses(shrink), i.key_pressed(Key::Home), i.key_pressed(Key::End), i.key_pressed(Key::Enter)));
                let now = layout[z].size;
                if g > 0 {
                    self.model.borrow_mut().resize_zone(z, now + step * g as f64, true);
                } else if sh > 0 {
                    self.model.borrow_mut().resize_zone(z, now - step * sh as f64, true);
                } else if home {
                    self.model.borrow_mut().resize_zone(z, z.min_size(), true);
                } else if end {
                    self.model.borrow_mut().resize_zone(z, z.max_size(), true);
                } else if enter {
                    self.model.borrow_mut().resize_zone(z, z.default_size(), true);
                }
            }
            if resp.hovered() && !resp.dragged() {
                self.tip(ui, &resp, &format!("Resize the {} panels", z.name()), Some("Drag to make the side bigger or smaller, or press an arrow key. Double-click for the usual size."), &[]);
            }
            if resp.hovered() || resp.dragged() {
                crate::app::shell::pointer::set(ui.ctx(), if vertical { Pointer::ColResize } else { Pointer::RowResize });
            }
            if resp.hovered() || resp.dragged() || resp.has_focus() {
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
            let resp = ui.interact(r, Id::new(("dock-rail-tab", &id)), Sense::click()).hand();
            let on = active.as_deref() == Some(id.as_str());
            if on || resp.hovered() {
                ui.painter().rect_filled(r, cr(skin.m.radius_small), if on { skin.pal.chosen_bg } else { skin.pal.hover_bg });
            }
            let col = if on { skin.pal.chosen_fg } else if resp.hovered() { skin.pal.text } else { skin.pal.muted };
            let icon = self.icon_of(&id);
            env.shell.icons_mut().paint_at(ui, &icon, r.center(), 15.0, col);
            let title = self.title_of(layout, &id);
            if resp.hovered() {
                self.tip(ui, &resp, &title, None, &[]);
            }
            if resp.clicked() {
                // Opening a tab from the rail opens the side.
                self.model.borrow_mut().set_active(zone, &id);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn icon_button(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, rect: Rect, icon: &str, size: f32, tip: &str, id: Id) -> bool {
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
        // The "+N" chip's own width, measured for the most it could say, so it never reaches the buttons at the bar's end.
        let more_w = layout_width(ui, &format!("+{}", g.tabs.len().saturating_sub(1)), font(skin.look, 800, m.fs_small)) as f64 + 16.0 + 14.0 + 4.0;
        let fit = fit_tabs(&TabFitInput { avail: avail as f64, gap: 2.0, full: &full, icon: &icon_w, active: active_ix, more: more_w, pinned: &pinned });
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
            // Where even the open tab with its name and the "+N" chip won't fit (the bar's narrowest), the open tab is just its icon, so the
            // chip stays clear of the buttons at the bar's end.
            let squeezed = on && fit.mode == FitMode::Overflow && !fit.hidden.is_empty() && full[i] + 2.0 + more_w > avail as f64;
            let named = (!icon_only || fit.named.contains(&i)) && !squeezed;
            let w = if named { full[i] as f32 } else { icon_w[i] as f32 };
            let tab = Rect::from_min_size(pos2(x, top), vec2(w, tab_h));
            x += w + 2.0;
            drawn.push((id.clone(), tab));
            let resp = ui.interact(tab, Id::new(("dock-tab", id)), Sense::click_and_drag()).hand();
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
                let cresp = ui.interact(cb, Id::new(("dock-tab-close", id)), Sense::click()).hand();
                if cresp.hovered() {
                    ui.painter().circle_filled(cb.center(), 9.0, with_alpha(fg, 0.18));
                }
                env.shell.icons_mut().paint_at(ui, "close", cb.center(), 12.0, with_alpha(fg, if cresp.hovered() { 1.0 } else { 0.6 }));
                if cresp.hovered() {
                    self.tip(ui, &cresp, &format!("Close {}", titles[i]), Some("Bring it back from the Panels button or the View menu."), &[]);
                }
                if cresp.clicked() {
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
                    self.tip(ui, &resp, &titles[i], Some(tip), &[]);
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
            let resp = ui.interact(b, Id::new(("dock-more", zone.name(), gi)), Sense::click()).hand();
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
    pub(super) fn mark_target(&self, ui: &Ui, skin: &Skin, zone: Zone, gi: usize, rect: Rect, body: Rect) {
        let Some(d) = self.st.drag.as_ref().filter(|d| d.state.kind != DragKind::Tools) else { return };
        let group = if gi == 0 { None } else { Some(gi) };
        let sunny = skin.pal.sunny;
        // On a layer of its own above everything in the panels, so no dropdown or field can sit over the marks.
        let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("dock-drop-marks"))).with_clip_rect(rect);
        dashed(&p, rect.shrink(4.0), Stroke::new(2.0, with_alpha(sunny, 0.8)));
        let over = drop_index_for(d.state.target.as_ref(), &PlaceAt::Zone { zone, group }, 0).is_some();
        if over {
            p.rect_stroke(rect.shrink(3.0), cr(2.0), Stroke::new(2.0, sunny), StrokeKind::Inside);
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
            p.rect_filled(half, cr(skin.m.radius_small), with_alpha(sunny, 0.28));
            p.rect_stroke(half, cr(skin.m.radius_small), Stroke::new(2.0, sunny), StrokeKind::Inside);
        }
    }

    /// The list under "+N".
    fn more_menu(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, anchor: Rect, rows: &[(String, String, String)]) -> Option<String> {
        let mut picked = None;
        let pal = &skin.pal;
        let area = crate::app::shell::popup::show(ui.ctx(), Id::unique("dock-more-menu"), crate::app::shell::popup::Anchor::Below { button: anchor, gap: 4.0, right: true }, pal, crate::app::shell::popup::Style { radius: skin.m.radius_small, margin: 4, min_width: 190.0, fill: None }, |ui| {
            {
                for (id, title, icon) in rows {
                    let (r, resp) = ui.allocate_exact_size(vec2(190.0, 28.0), Sense::click());
                    crate::app::shell::pointer::hand(&resp);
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
            }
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
