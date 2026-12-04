//! Floating windows (`DockFloats.tsx`, the `.ui-float*` rules of `ui.css`), each a window of its own on the desktop. They are built on
//! egui's extra windows ("viewports"), so a panel torn off the dock can be carried to any screen, and is remembered there. Where the
//! backend can't make windows (`embed_viewports`), egui draws them inside the main one instead, with the same contents.
//!
//! On X11 the window's place is ours to say and to ask. On Wayland an app cannot place or read the place of a window: it is made at
//! the size asked for, the compositor puts it, and only the size is remembered.

use std::time::{Duration, Instant};
use crate::app::shell::pointer::{Pointer, PointerExt};

use egui::{Color32, Context, CursorIcon, Id, Rect, ResizeDirection, Sense, Stroke, StrokeKind, Ui, Vec2, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};

use super::drag::{AreaInfo, DragKind, DragState, PlaceAt, StripInfo, drop_index_for};
use super::lock::Doing;
use super::menus::float_menu;
use super::model::*;
use super::ui::{Dock, Drag, Env, FloatMove, Region, Skin, UiState};
use super::view::{cr, layout_text, layout_width, to_r};
use crate::app::shell::Shell;
use crate::app::shell::theme::{Look, font};
use crate::app::shell::widgets::with_alpha;

pub fn viewport_of(id: &str) -> ViewportId {
    ViewportId::from_hash_of(("dock-float", id))
}

const BAR_H: f32 = 34.0;
const EDGES: [(&str, ResizeDirection); 8] = [
    ("n", ResizeDirection::North),
    ("s", ResizeDirection::South),
    ("e", ResizeDirection::East),
    ("w", ResizeDirection::West),
    ("ne", ResizeDirection::NorthEast),
    ("nw", ResizeDirection::NorthWest),
    ("se", ResizeDirection::SouthEast),
    ("sw", ResizeDirection::SouthWest),
];

/// The stacking a floating window asks the desktop for.
pub fn window_level(on_top: bool) -> egui::viewport::WindowLevel {
    if on_top { egui::viewport::WindowLevel::AlwaysOnTop } else { egui::viewport::WindowLevel::Normal }
}

impl UiState {
    /// True when any of Frameling's windows has the keyboard, or when that isn't known yet (a window just made).
    pub fn floats_on_top_now(&self, ctx: &Context, layout: &Layout) -> bool {
        let mut known = false;
        let mut focused = ctx.input_for(ViewportId::ROOT, |i| i.viewport().focused);
        known |= focused.is_some();
        let mut any = focused.unwrap_or(false);
        for f in &layout.floats {
            if self.float_sent.contains_key(&f.id) {
                focused = ctx.input_for(viewport_of(&f.id), |i| i.viewport().focused);
                known |= focused.is_some();
                any |= focused.unwrap_or(false);
            }
        }
        // Not told either way (some desktops never say): stay on top.
        any || !known
    }
}

impl Dock {
    /// Every floating window, each in its own native window. Called from the main window's pass, after it has drawn.
    pub fn draw_floats(&mut self, ctx: &Context, env: &mut Env, skin: &Skin) {
        let layout = self.model.borrow().layout().clone();
        if self.shared.away.get() {
            return;
        }
        let n = layout.floats.len();
        // The windows stay above the main one while Frameling is the app in use, and no longer once something else is, so they don't
        // hang over a browser.
        let on_top = self.st.floats_on_top_now(ctx, &layout);
        self.st.floats_on_top = Some(on_top);
        for (z, f) in layout.floats.iter().enumerate() {
            let title = float_title(&layout, f, &|id| self.title_of(&layout, id));
            let (mut x, mut y, mut w, mut h) = (f.x as f32, f.y as f32, f.w as f32, f.h as f32);
            if !self.st.float_sent.contains_key(&f.id) {
                // A window comes up where it was left, unless that screen is gone: then on one that is there.
                if let Some(r) = self.placed_on_a_screen(ctx, f) {
                    (x, y, w, h) = (r.min.x, r.min.y, r.width(), r.height());
                    self.model.borrow_mut().set_float_window_box(&f.id, Some(x as f64), Some(y as f64), Some(w as f64), Some(h as f64), true);
                }
            }
            let mut b = ViewportBuilder::default().with_title(title.clone()).with_inner_size([w, h]).with_min_inner_size([FLOAT_MIN.0 as f32, FLOAT_MIN.1 as f32]).with_decorations(false).with_taskbar(false).with_app_id("frameling").with_window_level(window_level(on_top));
            let known = self.st.float_sent.contains_key(&f.id);
            if !known {
                // Made where it was left; a desktop that does not take a place leaves it to the compositor.
                b = b.with_position([x, y]);
                self.st.float_sent.insert(f.id.clone(), (x, y, w, h));
            } else {
                self.send_box_changes(ctx, f);
            }
            let front = z + 1 == n;
            let fid = f.id.clone();
            let vid = viewport_of(&fid);
            ctx.show_viewport_immediate(vid, b, |ui, class| {
                self.float_ui(ui, env, skin, &fid, front, class == egui::ViewportClass::EmbeddedWindow);
            });
        }
        // Windows that are gone are forgotten.
        self.st.float_sent.retain(|id, _| layout.floats.iter().any(|f| &f.id == id));
        self.st.float_rects.retain(|id, _| layout.floats.iter().any(|f| &f.id == id));
        self.st.regions.retain(|r| r.in_float.as_ref().is_none_or(|id| layout.floats.iter().any(|f| &f.id == id)));
    }

    /// Where a window that is about to be made should go, when where it was left is not on any screen now (None: as it is). The
    /// monitors are only known on X11; elsewhere nothing is moved.
    fn placed_on_a_screen(&mut self, ctx: &Context, f: &FloatWin) -> Option<Rect> {
        let ppp = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0).max(0.1);
        let mons = super::screens::monitors(1.0 / ppp)?;
        let win = Rect::from_min_size(pos2(f.x as f32, f.y as f32), vec2(f.w as f32, f.h as f32));
        // The screen it was on when last saved, if it is still there (the same place and size).
        let was = self.st.saved_screens.get(&f.id).copied();
        let gone = was.is_some_and(|w| !mons.iter().any(|m| (m.min - w.min).length() < 1.0 && (m.size() - w.size()).length() < 1.0));
        let main = ctx.input(|i| i.viewport().outer_rect).unwrap_or(mons[0]);
        let home = super::screens::monitor_of(main, &mons);
        let out = super::screens::bring_onto(win, &mons, home);
        if out != win {
            return Some(out);
        }
        if gone {
            // Its screen has gone but the place is on another one by chance: keep it, and say it lives there now.
            return None;
        }
        None
    }

    /// The model changed a window's box (a keyboard step, a reset): the window is told.
    fn send_box_changes(&mut self, ctx: &Context, f: &FloatWin) {
        let want = (f.x as f32, f.y as f32, f.w as f32, f.h as f32);
        let Some(sent) = self.st.float_sent.get(&f.id).copied() else { return };
        if sent == want {
            return;
        }
        // If the window itself already says it is there, nothing to do; else ask it to go.
        let vid = viewport_of(&f.id);
        if sent.0 != want.0 || sent.1 != want.1 {
            ctx.send_viewport_cmd_to(vid, ViewportCommand::OuterPosition(pos2(want.0, want.1)));
        }
        if sent.2 != want.2 || sent.3 != want.3 {
            ctx.send_viewport_cmd_to(vid, ViewportCommand::InnerSize(vec2(want.2, want.3)));
        }
        self.st.float_sent.insert(f.id.clone(), want);
    }

    /// What the window really is, written back into the layout (the person moved or sized it with the system).
    fn follow_window(&mut self, ui: &Ui, fid: &str) {
        let info = ui.input(|i| i.viewport().clone());
        let size = ui.ctx().content_rect().size();
        let Some(sent) = self.st.float_sent.get(fid).copied() else { return };
        let pos = info.outer_rect.map(|r| r.min).unwrap_or(pos2(sent.0, sent.1));
        let have = (pos.x, pos.y, size.x, size.y);
        let fresh = have.2 >= 1.0 && have.3 >= 1.0;
        if let Some(r) = info.outer_rect {
            self.st.float_rects.insert(fid.to_string(), r);
        }
        if let Some(ms) = info.monitor_size {
            self.st.screens.insert(fid.to_string(), ms);
        }
        let moved = (have.0 - sent.0).abs() > 0.5 || (have.1 - sent.1).abs() > 0.5;
        let sized = (have.2 - sent.2).abs() > 0.5 || (have.3 - sent.3).abs() > 0.5;
        if fresh && (moved && info.outer_rect.is_some() || sized) {
            let (x, y) = if info.outer_rect.is_some() { (Some(pos.x.round() as f64), Some(pos.y.round() as f64)) } else { (None, None) };
            self.model.borrow_mut().set_float_window_box(fid, x, y, Some(size.x.round() as f64), Some(size.y.round() as f64), false);
            self.st.float_sent.insert(fid.to_string(), (x.map_or(sent.0, |v| v as f32), y.map_or(sent.1, |v| v as f32), size.x.round(), size.y.round()));
            self.st.box_dirty = Some(Instant::now());
        }
    }

    /// The ghost of a carried panel's tab, in the gap the other tabs have opened for it. Says how far it pushes the tabs after it.
    #[allow(clippy::too_many_arguments)]
    fn float_tab_ghost(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, id: &str, layout: &Layout, x: f32, top: f32, w: f32, h: f32) -> f32 {
        let pal = &skin.pal;
        let r = Rect::from_min_size(pos2(x, top), vec2(w, h));
        let rr = if skin.look == Look::Crisp { cr(0.0) } else { cr((skin.m.radius - 2.0).max(0.0)) };
        ui.painter().rect_filled(r, rr, with_alpha(pal.sunny, 0.12));
        super::view::dashed(ui.painter(), r.shrink(1.0), Stroke::new(1.5, with_alpha(pal.sunny, 0.8)));
        let c = pos2(r.left() + 10.0 + 7.5, r.center().y);
        let icon = self.icon_of(id);
        ui.ctx().request_repaint();
        let title = self.title_of(layout, id);
        let g = layout_text(ui, &title, font(skin.look, 700, skin.m.fs_small), with_alpha(pal.text, 0.45));
        ui.painter().galley(pos2(r.left() + 31.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        env.shell.icons_mut().paint_at(ui, &icon, c, 15.0, with_alpha(pal.text, 0.45));
        w + 2.0
    }

    #[allow(clippy::too_many_arguments)]
    fn float_ui(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, fid: &str, front: bool, embedded: bool) {
        let ctx = ui.ctx().clone();
        // Keys pressed here run the same commands as in the main window.
        env.shell.dispatch_keys(&ctx);
        let info = ctx.input(|i| i.viewport().clone());
        let origin = info.inner_rect.map_or(Vec2::ZERO, |r| r.min.to_vec2());
        self.st.cur_origin = origin;
        let layout = self.model.borrow().layout().clone();
        let Some(f) = layout.floats.iter().find(|x| x.id == fid).cloned() else { return };
        if info.close_requested() == true {
            self.model.borrow_mut().close_float_window(fid);
            return;
        }
        self.follow_window(ui, fid);
        // A window's first few pictures are asked for again, so what it shows has really been presented before the frames go quiet.
        let age = self.st.float_age.entry(fid.to_string()).or_insert(0);
        *age += 1;
        if *age < 12 {
            ctx.request_repaint();
            ctx.request_repaint_of(ViewportId::ROOT);
        }
        let m = &skin.m;
        let full = ui.max_rect();
        let pal = &skin.pal;
        ui.painter().rect_filled(full, cr(0.0), pal.panel);
        let border = if front { with_alpha(pal.sunny, 0.5) } else { pal.line };
        ui.painter().rect_stroke(full, cr(0.0), Stroke::new(1.0, border), StrokeKind::Inside);
        let locked = self.locked();
        let bar = Rect::from_min_size(full.min, vec2(full.width(), BAR_H));
        // Titled: the bar holds the name, and the tabs go in a row under it, only when there is more than one panel. Compact: the tabs are in the bar.
        let titled = env.shell.prefs.float_chrome == crate::app::prefs::fields::FloatChrome::Titled;
        let row = (titled && f.tabs.len() > 1).then(|| Rect::from_min_size(pos2(full.left(), bar.bottom()), vec2(full.width(), BAR_H)));
        let head_bottom = row.map_or(bar.bottom(), |r| r.bottom());
        ui.painter().rect_filled(Rect::from_min_max(bar.min, pos2(bar.right(), head_bottom)), cr(0.0), pal.panel_2);
        if let Some(r) = row {
            ui.painter().line_segment([pos2(r.left(), r.top() + 0.5), pos2(r.right(), r.top() + 0.5)], Stroke::new(1.0, pal.line_soft));
        }
        ui.painter().line_segment([pos2(bar.left(), head_bottom - 0.5), pos2(bar.right(), head_bottom - 0.5)], Stroke::new(1.0, pal.line_soft));
        let body = Rect::from_min_max(pos2(full.left(), head_bottom), full.max);
        let active = f.active.clone().or_else(|| f.tabs.first().cloned()).unwrap_or_default();
        let at = PlaceAt::Float(fid.to_string());

        // The bar: what moves the window (everything not a tab or button), then the tabs, then the buttons.
        let bar_resp = ui.interact(bar, Id::new(("float-bar", fid)), Sense::click_and_drag()).pointer(if locked { Pointer::Default } else { Pointer::Grab });
        let title = float_title(&layout, &f, &|id| self.title_of(&layout, id));
        let btn = |x: f32| Rect::from_center_size(pos2(x, bar.center().y), vec2(26.0, 26.0));
        let close_r = btn(bar.right() - 4.0 - 13.0);
        let dock_r = btn(close_r.left() - 13.0);
        let grip_r = Rect::from_center_size(pos2(bar.left() + 2.0 + 12.0, bar.center().y), vec2(24.0, 26.0));
        let (tabs_left, tabs_right) = match row {
            Some(r) => (r.left() + 4.0, r.right() - 4.0),
            None => (grip_r.right() + 4.0, dock_r.left() - 4.0),
        };
        let font_t = font(skin.look, 700, m.fs_small);
        let several = f.tabs.len() > 1;
        let titles: Vec<String> = f.tabs.iter().map(|id| self.title_of(&layout, id)).collect();
        let fulls: Vec<f32> = f.tabs.iter().enumerate().map(|(i, id)| 10.0 + 15.0 + 6.0 + layout_width(ui, &titles[i], font_t.clone()) + 10.0 + if *id == active && several { 23.0 } else { 0.0 }).collect();
        let total: f32 = fulls.iter().sum::<f32>() + 2.0 * (fulls.len().saturating_sub(1)) as f32;
        let squeeze = total > tabs_right - tabs_left;
        let dragged = self.st.drag.as_ref().filter(|d| d.state.kind == DragKind::Panel).and_then(|d| d.state.panels.first().cloned());
        let drop_at = self.st.drag.as_ref().and_then(|d| drop_index_for(d.state.target.as_ref(), &at, f.tabs.len()));
        // A carried panel headed for this window: the tabs close up round the gap it would land in, which shows a ghost of its tab.
        let carried_here = dragged.as_ref().filter(|_| drop_at.is_some()).cloned();
        let ghost_slot = match (&carried_here, drop_at) {
            (Some(c), Some(d)) => Some(f.tabs.iter().enumerate().filter(|(k, t)| (*k as i64) < d && *t != c).count()),
            _ => None,
        };
        let ghost_w = carried_here.as_ref().map(|c| 10.0 + 15.0 + 6.0 + layout_width(ui, &self.title_of(&layout, c), font_t.clone()) + 10.0);
        let mut ghost_shift = 0.0f32;
        let mut rest_i = 0usize;
        let mut x = tabs_left;
        let (top, tab_h) = match row {
            Some(r) => (r.top() + 1.0 + 3.0, BAR_H - 3.0 - 1.0 - 1.0),
            None => (bar.top() + 3.0, BAR_H - 3.0 - 1.0),
        };
        let mut drawn: Vec<(String, Rect)> = Vec::new();
        let mut on_tab = false;
        let mut hide = None;
        let mut pick = None;
        let mut menu = None;
        for (i, id) in f.tabs.iter().enumerate() {
            // A titled window with one panel shows its name where the tabs would be, and no tab.
            if titled && row.is_none() {
                break;
            }
            if carried_here.as_deref() == Some(id.as_str()) {
                continue;
            }
            if ghost_slot == Some(rest_i) && ghost_shift == 0.0 {
                ghost_shift = self.float_tab_ghost(ui, env, skin, carried_here.as_deref().unwrap_or_default(), &layout, x, top, ghost_w.unwrap_or(80.0), tab_h);
                x += ghost_shift;
            }
            rest_i += 1;
            let on = *id == active;
            let named = !squeeze || on;
            let w = if named { fulls[i] } else { 35.0 };
            let tab = Rect::from_min_size(pos2(x, top), vec2(w, tab_h));
            x += w + 2.0;
            if tab.right() > tabs_right + 1.0 {
                break;
            }
            // Where a drop would land is told by the tabs as they sit without the gap, so it doesn't flicker as the gap opens.
            drawn.push((id.clone(), tab.translate(origin - vec2(ghost_shift, 0.0))));
            let resp = ui.interact(tab, Id::new(("float-tab", id)), Sense::click_and_drag()).hand();
            on_tab |= resp.hovered() || resp.dragged();
            let hov = resp.hovered() && dragged.is_none();
            let (bg, fg) = if on { (Some(pal.chosen_bg), pal.chosen_fg) } else if hov { (Some(pal.hover_bg), pal.text) } else { (None, pal.muted) };
            let a = if dragged.as_deref() == Some(id.as_str()) { 0.4 } else { 1.0 };
            let top_r = (m.radius - 2.0).max(0.0).round() as u8;
            let rr = if skin.look == Look::Crisp { cr(0.0) } else { egui::CornerRadius { nw: top_r, ne: top_r, sw: 0, se: 0 } };
            if let Some(bg) = bg {
                ui.painter().rect_filled(tab, rr, with_alpha(bg, a));
            }
            let icon = self.icon_of(id);
            let ix = if named { tab.left() + 10.0 + 7.5 } else { tab.center().x };
            env.shell.icons_mut().paint_at(ui, &icon, pos2(ix, tab.center().y), 15.0, with_alpha(fg, a));
            if named {
                let g = layout_text(ui, &titles[i], font_t.clone(), with_alpha(fg, a));
                ui.painter().galley(pos2(tab.left() + 31.0, tab.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            }
            let mut closed = false;
            if on && several {
                let cb = Rect::from_center_size(pos2(tab.right() - 14.0, tab.center().y), vec2(18.0, 18.0));
                let cresp = ui.interact(cb, Id::new(("float-tab-close", id)), Sense::click()).hand();
                if cresp.hovered() {
                    ui.painter().circle_filled(cb.center(), 9.0, with_alpha(fg, 0.18));
                }
                env.shell.icons_mut().paint_at(ui, "close", cb.center(), 12.0, with_alpha(fg, if cresp.hovered() { 1.0 } else { 0.6 }));
                if cresp.clicked() {
                    hide = Some(id.clone());
                    closed = true;
                }
                on_tab |= cresp.hovered();
            }
            if !closed {
                if resp.clicked() {
                    pick = Some(id.clone());
                }
                if resp.drag_started() {
                    if locked {
                        env.shell.say(super::lock::locked_reason(super::lock::LockKind::Panels, Doing::Move));
                    } else {
                        self.begin_panel_drag(&ctx, id, titles[i].clone());
                    }
                }
                if resp.secondary_clicked() {
                    let p = ui.input(|i| i.pointer.interact_pos()).unwrap_or(tab.left_bottom());
                    menu = Some((p, super::menus::panel_menu(&self.model.borrow(), self, id)));
                }
            }
        }
        if ghost_slot == Some(rest_i) && ghost_shift == 0.0 {
            self.float_tab_ghost(ui, env, skin, carried_here.as_deref().unwrap_or_default(), &layout, x, top, ghost_w.unwrap_or(80.0), tab_h);
        }
        // A window with a single panel and no name shows its title as the one tab, which is the tab above. Buttons:
        let mut buttons = |ui: &mut Ui, shell: &mut Shell, r: Rect, icon: &str, key: &str| -> egui::Response {
            let resp = ui.interact(r, Id::new((key, fid)), Sense::click()).hand();
            if resp.hovered() {
                ui.painter().rect_filled(r, cr(m.radius_small), pal.hover_bg);
            }
            shell.icons_mut().paint_at(ui, icon, r.center(), 14.0, if resp.hovered() { pal.text } else { pal.muted });
            on_tab |= resp.hovered();
            resp
        };
        let dock_resp = buttons(ui, env.shell, dock_r, "dock", "float-dock");
        if dock_resp.hovered() {
            self.tip(ui, &dock_resp, "Dock back", Some("Put its panels back where they started."), &[]);
        }
        if dock_resp.clicked() && !self.refuse(env.shell, Doing::Move) {
            self.model.borrow_mut().dock_float_back(fid);
        }
        let close_resp = buttons(ui, env.shell, close_r, "close", "float-close");
        if close_resp.hovered() {
            self.tip(ui, &close_resp, "Close window", Some("Its panels close with it. Bring them back from the Panels list."), &[]);
        }
        if close_resp.clicked() && !self.refuse(env.shell, Doing::Arrange) {
            self.model.borrow_mut().close_float_window(fid);
        }
        if !locked {
            // The grip takes the keyboard (Tab to it): arrows move the window, Alt and the arrows resize it (Shift for bigger steps, Alt
            // and Enter for the usual size). A press on it still moves the window by the bar under it.
            let grip = ui.interact(grip_r, Id::new(("float-grip", fid)), Sense::focusable_noninteractive());
            let hot = grip.has_focus() || bar_resp.hovered() && grip_r.contains(ui.input(|i| i.pointer.hover_pos()).unwrap_or(egui::Pos2::ZERO));
            env.shell.icons_mut().paint_at(ui, "grip", grip_r.center(), 14.0, if hot { pal.text } else { pal.faint });
            if grip.has_focus() {
                super::view::keep_arrows(ui, &grip);
                self.st.moving_now = true;
                ui.painter().rect_stroke(grip_r, cr(m.radius_small), Stroke::new(2.0, pal.focus), StrokeKind::Inside);
                let step = if ui.input(|i| i.modifiers.shift) { 64.0 } else { 16.0 };
                let (l, r_, u, d, enter, alt) = ui.input(|i| (i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight), i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::Enter), i.modifiers.alt));
                let delta = if l { Some((-step, 0.0)) } else if r_ { Some((step, 0.0)) } else if u { Some((0.0, -step)) } else if d { Some((0.0, step)) } else { None };
                if let Some((dx, dy)) = delta {
                    if alt {
                        if let Some((w, h)) = self.model.borrow_mut().resize_float_by(fid, dx as f64, dy as f64) {
                            self.shared.notes.borrow_mut().push(format!("{w} wide, {h} tall"));
                        }
                    } else {
                        self.model.borrow_mut().set_float_window_box(fid, Some(f.x + dx as f64), Some(f.y + dy as f64), None, None, true);
                    }
                } else if enter && alt {
                    self.model.borrow_mut().reset_float_size(fid);
                }
            }
            if grip.hovered() && self.st.float_moves.is_empty() {
                self.tip(ui, &grip, "Move window", Some("Drag the title bar to move it. From the keyboard, arrow keys move it and Alt with the arrows resizes it (Shift for bigger steps, Alt with Enter for the usual size)."), &[]);
            }
        }
        if titled {
            // The window's name, in the bar: bold, cut with dots when it does not fit.
            let room = (dock_r.left() - 4.0) - (grip_r.right() + 4.0);
            if room > 8.0 {
                let g = crate::app::shell::widgets::layout_fit(ui.painter(), &title, font(skin.look, 800, m.fs_small), pal.text, room, false);
                ui.painter().galley(pos2(grip_r.right() + 4.0, bar.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            }
        }

        // The bar moves the window; double-click docks it; right-click is the window's menu.
        if !on_tab {
            if bar_resp.drag_started() && !locked && !embedded {
                let grab = ui.input(|i| i.pointer.press_origin().or(i.pointer.latest_pos())).map_or(Vec2::ZERO, |p| p - full.min);
                self.st.float_moves.insert(fid.to_string(), FloatMove { id: fid.to_string(), grab, last: self.st.float_rects.get(fid).copied(), changed: Instant::now(), moved: false });
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            } else if bar_resp.drag_started() && locked {
                env.shell.say(super::lock::locked_reason(super::lock::LockKind::Panels, Doing::Move));
            }
            if bar_resp.double_clicked() && !self.refuse(env.shell, Doing::Move) {
                self.model.borrow_mut().dock_float_back(fid);
            }
            if bar_resp.secondary_clicked() {
                let p = ui.input(|i| i.pointer.interact_pos()).unwrap_or(bar.center());
                self.st.menu = Some(super::menus::Menu { at: p, ..float_menu(&self.model.borrow(), self, fid) });
            }
        }
        if let Some((p, mnu)) = menu {
            self.st.menu = Some(super::menus::Menu { at: p, ..mnu });
        }
        if let Some(id) = hide {
            if !self.refuse(env.shell, Doing::Arrange) {
                self.model.borrow_mut().hide_panel(&id);
            }
        }
        if let Some(id) = pick {
            self.model.borrow_mut().set_float_active(fid, &id);
            *self.shared.last_panel.borrow_mut() = Some(id);
        }
        // A press in a window brings it to the front.
        if ui.input(|i| i.pointer.any_pressed()) && !front {
            self.model.borrow_mut().raise_float_window(fid);
        }

        // The panel.
        if body.height() > 1.0 {
            self.panel_body(ui, env, skin, &active, body);
        }

        // The edges, to pull a window bigger or smaller (where the system leaves that to us).
        if !locked && !embedded {
            for (name, dir) in EDGES {
                let t = 6.0;
                let r = match name {
                    "n" => Rect::from_min_max(pos2(full.left() + 10.0, full.top()), pos2(full.right() - 10.0, full.top() + t)),
                    "s" => Rect::from_min_max(pos2(full.left() + 10.0, full.bottom() - t), pos2(full.right() - 10.0, full.bottom())),
                    "w" => Rect::from_min_max(pos2(full.left(), full.top() + 10.0), pos2(full.left() + t, full.bottom() - 10.0)),
                    "e" => Rect::from_min_max(pos2(full.right() - t, full.top() + 10.0), pos2(full.right(), full.bottom() - 10.0)),
                    "ne" => Rect::from_min_max(pos2(full.right() - 10.0, full.top()), pos2(full.right(), full.top() + 10.0)),
                    "nw" => Rect::from_min_max(full.min, full.min + vec2(10.0, 10.0)),
                    "se" => Rect::from_min_max(full.max - vec2(10.0, 10.0), full.max),
                    _ => Rect::from_min_max(pos2(full.left(), full.bottom() - 10.0), pos2(full.left() + 10.0, full.bottom())),
                };
                let resp = ui.interact(r, Id::new(("float-rz", fid, name)), Sense::drag());
                if resp.hovered() || resp.dragged() {
                    ctx.set_cursor_icon(match name {
                        "n" | "s" => CursorIcon::ResizeVertical,
                        "e" | "w" => CursorIcon::ResizeHorizontal,
                        "ne" | "sw" => CursorIcon::ResizeNeSw,
                        _ => CursorIcon::ResizeNwSe,
                    });
                }
                if resp.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
                }
            }
        }

        // Where a drop on this window lands: its tab bar and the whole box.
        let o = origin;
        let strip = StripInfo { at: at.clone(), tabs: f.tabs.clone(), vertical: false, drawn: drawn.into_iter().map(|(id, r)| (id, to_r(r))).collect() };
        let area = AreaInfo { at: at.clone(), group: None, groups: None, across: false, rect: to_r(full.translate(o)), strip_rect: None };
        let head = Rect::from_min_max(bar.min, pos2(bar.max.x, head_bottom));
        let reg = Region { rect: full.translate(o), edge: None, strip: Some((head.translate(o), strip)), area: Some(area), in_float: Some(fid.to_string()) };
        self.st.regions.retain(|r| r.in_float.as_deref() != Some(fid));
        self.st.regions.push(reg);
        if self.st.drag.as_ref().is_some_and(|d| d.state.kind != DragKind::Tools) {
            let sunny = pal.sunny;
            if drop_index_for(self.st.drag.as_ref().and_then(|d| d.state.target.as_ref()), &at, 0).is_some() {
                ui.painter().rect_stroke(full.shrink(3.0), cr(2.0), Stroke::new(2.0, sunny), StrokeKind::Inside);
            }
        }
        // The window the pointer is held in keeps the pointer: it follows the drag and lets go.
        self.follow_drag(&ctx, origin, env.shell);
        if self.st.float_moves.contains_key(fid) || self.st.drag.is_some() {
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    }

    /// A window the system is moving says where the pointer is, and when it let go, by where it is and when it stops.
    pub fn follow_float_moves(&mut self, ctx: &Context, shell: &mut Shell) {
        // A box that changed while it was moved or sized is written out once it has been still a moment.
        if let Some(t) = self.st.box_dirty {
            if t.elapsed() > Duration::from_millis(400) {
                self.st.box_dirty = None;
                self.model.borrow_mut().flush();
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        let ids: Vec<String> = self.st.float_moves.keys().cloned().collect();
        for id in ids {
            let Some(rect) = self.st.float_rects.get(&id).copied() else { continue };
            let Some(mv) = self.st.float_moves.get_mut(&id) else { continue };
            if mv.last != Some(rect) {
                mv.moved |= mv.last.is_some();
                mv.last = Some(rect);
                mv.changed = Instant::now();
            }
            let est = rect.min + mv.grab;
            let (moved, still, grab) = (mv.moved, mv.changed.elapsed() > Duration::from_millis(350), mv.grab);
            let _ = grab;
            let t = self.target_at(est, Some(&id));
            let over = !matches!(t, DropTarget::NewFloat { .. });
            if moved && !still {
                // Being carried: the drop marks show where it would go.
                let label = self.model.borrow().layout().floats.iter().find(|f| f.id == id).map(|f| float_title(self.model.borrow().layout(), f, &|x| self.title_of(self.model.borrow().layout(), x))).unwrap_or_default();
                let panels = self.model.borrow().layout().floats.iter().find(|f| f.id == id).map(|f| f.tabs.clone()).unwrap_or_default();
                self.st.drag = Some(Drag { state: DragState { kind: DragKind::Group, panels, label, x: est.x as f64, y: est.y as f64, target: over.then_some(t), tools_at: None }, from: ViewportId::from_hash_of("system-move"), float: Some(id.clone()) });
                ctx.request_repaint_after(Duration::from_millis(100));
            } else if moved && still {
                // It stopped: over a drop place it docks there, anywhere else it stays.
                self.st.float_moves.remove(&id);
                let take = self.st.drag.take();
                if let Some(d) = take {
                    if let (Some(t), Some(fid)) = (d.state.target, d.float) {
                        self.model.borrow_mut().move_float_to(&fid, &t);
                        continue;
                    }
                }
                self.model.borrow_mut().flush();
            } else if !moved && still {
                // A press on the bar that never went anywhere.
                self.st.float_moves.remove(&id);
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        let _ = shell;
    }
}
