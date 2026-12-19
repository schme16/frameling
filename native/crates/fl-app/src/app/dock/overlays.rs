//! What lies over everything while the dock is used (`DockOverlays.tsx`, `PanelPicker.tsx`): the drop bands along the canvas edges and
//! the label that follows a carried panel, the right-click menu, the little name box, and the list of every panel.

use egui::{Area, Color32, Context, Id, Key, LayerId, Order, Rect, Sense, Stroke, StrokeKind, TextEdit, pos2, vec2};

use super::drag::{DragKind, drop_note};
use super::menus::Entry;
use super::model::*;
use super::ui::{Ask, Dock, Env, Region, Skin};
use super::view::cr;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, with_alpha};

const BAND: f32 = 56.0;

impl Dock {
    pub fn draw_overlays(&mut self, ctx: &Context, env: &mut Env, skin: &Skin) {
        self.drop_bands(ctx, env, skin);
        self.draw_rail_carry(ctx, skin);
        self.context_menu(ctx, env, skin);
        self.name_box(ctx, env, skin);
        self.picker(ctx, env, skin);
        self.draw_floats(ctx, env, skin);
        self.draw_toast(ctx, env.shell, skin);
        self.save_if_due(env.shell);
    }

    /// While a panel or window is carried: a band along each edge of the canvas to dock on, the outline of the window a drop would make,
    /// and a label.
    fn drop_bands(&mut self, ctx: &Context, env: &mut Env, skin: &Skin) {
        let Some(d) = self.st.drag.clone().filter(|d| d.state.kind != DragKind::Tools) else { return };
        let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("dock-drag-layer")));
        let pal = &skin.pal;
        let c = self.st.canvas.unwrap_or(Rect::NOTHING);
        let o = self.st.origin;
        // (A section being moved about in Properties is not headed for the band, whatever the first frame of the drag says.)
        let over = match &d.state.target {
            Some(DropTarget::Zone { zone, split: None, index: None, group: None }) if self.st.sect_was.is_none() => Some(*zone),
            _ => None,
        };
        let bands = [
            (Zone::Left, Rect::from_min_size(c.min, vec2(BAND, c.height())), "Dock left"),
            (Zone::Right, Rect::from_min_size(pos2(c.right() - BAND, c.top()), vec2(BAND, c.height())), "Dock right"),
            (Zone::Top, Rect::from_min_size(pos2(c.left() + BAND, c.top()), vec2((c.width() - BAND * 2.0).max(0.0), BAND - 8.0)), "Dock at the top"),
            (Zone::Bottom, Rect::from_min_size(pos2(c.left() + BAND, c.bottom() - (BAND - 8.0)), vec2((c.width() - BAND * 2.0).max(0.0), BAND - 8.0)), "Dock at the bottom"),
        ];
        let sunny = pal.sunny;
        for (z, r, label) in bands {
            let on = over == Some(z);
            p.rect_filled(r, cr(skin.m.radius), with_alpha(sunny, if on { 0.34 } else { 0.12 }));
            if on {
                p.rect_stroke(r, cr(skin.m.radius), Stroke::new(2.0, sunny), StrokeKind::Inside);
            } else {
                let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                p.add(egui::Shape::dashed_line(&pts, Stroke::new(2.0, with_alpha(sunny, 0.7)), 6.0, 4.0));
            }
            let g = p.layout_no_wrap(label.into(), font(skin.look, 800, skin.m.fs_small), pal.text);
            if z.horizontal() {
                p.galley(r.center() - g.size() / 2.0, g, Color32::PLACEHOLDER);
            } else {
                // Along the side bands the words run up (left) or down (right), centred.
                let ang = if z == Zone::Left { -std::f32::consts::FRAC_PI_2 } else { std::f32::consts::FRAC_PI_2 };
                let off = egui::emath::Rot2::from_angle(ang) * (g.size() / 2.0);
                p.add(egui::epaint::TextShape::new(r.center() - off, g, pal.text).with_angle(ang));
            }
            // They are places a drop can land (in screen coordinates).
            self.st.regions.push(Region { rect: r.translate(o), edge: Some(z), strip: None, area: None, in_float: None });
        }
        // The outline of the window a drop would make.
        if let Some(DropTarget::NewFloat { x, y, w, h }) = &d.state.target {
            let ghost = Rect::from_min_size(pos2(*x as f32 - o.x, *y as f32 - o.y), vec2(w.unwrap_or(FLOAT_DEFAULT.0) as f32, h.unwrap_or(FLOAT_DEFAULT.1) as f32).min(c.size() * 0.6));
            p.rect_filled(ghost, cr(skin.m.radius), with_alpha(sunny, 0.1));
            let pts = [ghost.left_top(), ghost.right_top(), ghost.right_bottom(), ghost.left_bottom(), ghost.left_top()];
            p.add(egui::Shape::dashed_line(&pts, Stroke::new(2.0, sunny), 6.0, 4.0));
        }
        // The label that follows the pointer (a section carried up and down Properties is drawn there instead).
        if std::mem::take(&mut self.st.reorder_live) {
            ctx.request_repaint();
            return;
        }
        let lay = self.model.borrow().layout().clone();
        let note = drop_note(&d.state, &lay, &|id| self.title_of(&lay, id));
        let at = pos2(d.state.x as f32, d.state.y as f32) - o + vec2(14.0, 14.0);
        let name = p.layout_no_wrap(d.state.label.clone(), font(skin.look, 800, skin.m.fs_small), pal.text);
        let note_g = (!note.is_empty()).then(|| p.layout_no_wrap(note, font(skin.look, 400, skin.m.fs_small), pal.muted));
        let w = 10.0 + 12.0 + 6.0 + name.size().x + note_g.as_ref().map_or(0.0, |g| 6.0 + g.size().x) + 10.0;
        let chip = Rect::from_min_size(at, vec2(w.min(320.0), 24.0));
        p.rect_filled(chip, cr(12.0), pal.raised);
        p.rect_stroke(chip, cr(12.0), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        let mut x = chip.left() + 10.0;
        env.shell.icons_mut().paint_at_layer(ctx, &p, "grip", pos2(x + 6.0, chip.center().y), 12.0, pal.muted);
        x += 18.0;
        p.galley(pos2(x, chip.center().y - name.size().y / 2.0), name.clone(), Color32::PLACEHOLDER);
        x += name.size().x + 6.0;
        if let Some(g) = note_g {
            p.galley(pos2(x, chip.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        }
        ctx.request_repaint();
    }

    /// The right-click menu of a tab or a window.
    fn context_menu(&mut self, ctx: &Context, env: &mut Env, skin: &Skin) {
        let Some(menu) = self.st.menu.clone() else { return };
        let pal = &skin.pal;
        let mut picked = None;
        let mut close = false;
        let area = crate::app::shell::popup::show(ctx, Id::unique("dock-context-menu"), crate::app::shell::popup::Anchor::At(menu.at), pal, crate::app::shell::popup::Style { radius: skin.m.radius_small, margin: 6, min_width: 230.0, fill: None }, |ui| {
            {
                for e in &menu.items {
                    match e {
                        Entry::Sep => {
                            let (r, _) = ui.allocate_exact_size(vec2(230.0, 11.0), Sense::hover());
                            ui.painter().line_segment([pos2(r.left() + 4.0, r.center().y), pos2(r.right() - 4.0, r.center().y)], Stroke::new(1.0, pal.line_soft));
                        }
                        Entry::Heading(h) => {
                            let g = layout(ui.painter(), h, font(skin.look, 800, 11.0), pal.faint);
                            let (r, _) = ui.allocate_exact_size(vec2(230.0, 24.0), Sense::hover());
                            ui.painter().galley(pos2(r.left() + 6.0, r.center().y - g.size().y / 2.0 + 2.0), g, Color32::PLACEHOLDER);
                        }
                        Entry::Item { label, act, disabled, why } => {
                            let h = 30.0 + if why.is_some() { 14.0 } else { 0.0 };
                            let (r, resp) = ui.allocate_exact_size(vec2(230.0, h), if *disabled { Sense::hover() } else { Sense::click() });
                            if !*disabled {
                                crate::app::shell::pointer::hand(&resp);
                            }
                            if resp.hovered() && !*disabled {
                                ui.painter().rect_filled(r, cr(skin.m.radius_small - 2.0), pal.hover_bg);
                            }
                            let col = if *disabled { pal.faint } else { pal.text };
                            let g = layout(ui.painter(), label, font(skin.look, 600, skin.m.fs), col);
                            let ty = if why.is_some() { r.top() + 8.0 } else { r.center().y - g.size().y / 2.0 };
                            ui.painter().galley(pos2(r.left() + 10.0, ty), g, Color32::PLACEHOLDER);
                            if let Some(w) = why {
                                let g = layout(ui.painter(), w, font(skin.look, 400, 11.0), pal.faint);
                                ui.painter().galley(pos2(r.left() + 10.0, r.top() + 24.0), g, Color32::PLACEHOLDER);
                            }
                            if resp.clicked() {
                                picked = Some(act.clone());
                                close = true;
                            }
                        }
                    }
                }
            }
        });
        let pressed_out = ctx.input(|i| i.pointer.any_pressed()) && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p));
        if pressed_out || ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        if close {
            crate::app::shell::popup::forget(ctx, Id::unique("dock-context-menu"));
            self.st.menu = None;
        }
        if let Some(a) = picked {
            self.run_act(env.shell, a);
        }
    }

    /// The little name box: for a panel, a window, or a workspace being saved.
    fn name_box(&mut self, ctx: &Context, env: &mut Env, skin: &Skin) {
        let ask = self.shared.ask.borrow().clone();
        if ask != self.st.rename_open {
            // A new question: the box starts with the name it is changing.
            self.st.rename_open = ask.clone();
            let lay = self.model.borrow().layout().clone();
            self.st.rename_text = match &ask {
                Some(Ask::Panel(id)) => self.title_of(&lay, id),
                Some(Ask::Float(id)) => lay.floats.iter().find(|f| &f.id == id).map(|f| float_title(&lay, f, &|x| self.title_of(&lay, x))).unwrap_or_default(),
                Some(Ask::ToolGroup(id)) => self.current_groups().iter().find(|g| &g.id == id).and_then(|g| g.name.clone()).unwrap_or_default(),
                _ => String::new(),
            };
        }
        let Some(ask) = ask else { return };
        let pal = &skin.pal;
        let (heading, hint) = match &ask {
            Ask::Panel(_) => ("Name this panel", "Leave it empty to use its own name"),
            Ask::Float(_) => ("Name this window", "Leave it empty to name it after its panel"),
            Ask::SaveWorkspace => ("Save this layout as a workspace", "Give it a name"),
            Ask::ToolGroup(_) => ("Name this group of tools", "Leave it empty to use its usual name"),
        };
        let mut done: Option<bool> = None;
        let screen = ctx.content_rect();
        Area::new(Id::new("dock-name-box")).order(Order::Foreground).fixed_pos(pos2(screen.center().x - 130.0, 120.0)).show(ctx, |ui| {
            egui::Frame::NONE.fill(pal.raised).stroke(Stroke::new(1.0, pal.line)).corner_radius(cr(skin.m.radius)).inner_margin(egui::Margin::same(12)).shadow(pal.shadow.egui()).show(ui, |ui| {
                ui.set_width(260.0);
                ui.label(egui::RichText::new(heading).font(font(skin.look, 800, skin.m.fs)).color(pal.text));
                let r = ui.add(TextEdit::singleline(&mut self.st.rename_text).hint_text(hint).desired_width(260.0).char_limit(40).font(font(skin.look, 600, skin.m.fs)));
                crate::app::controls::focus_when_opened(ui, &r);
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    done = Some(true);
                }
                ui.horizontal(|ui| {
                    if ui.button("Done").clicked() {
                        done = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(false);
                    }
                });
            });
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            done = Some(false);
        }
        if let Some(ok) = done {
            if ok {
                let t = self.st.rename_text.clone();
                match &ask {
                    Ask::Panel(id) => self.model.borrow_mut().rename_panel(id, &t),
                    Ask::Float(id) => self.model.borrow_mut().rename_float(id, &t),
                    Ask::ToolGroup(id) => {
                        self.arrange(env.shell, |g| super::toolrail::arrange::rename_group(g, id, &t));
                    }
                    Ask::SaveWorkspace => {
                        if self.model.borrow_mut().save_workspace(&t).is_none() {
                            env.shell.say("That name can't be used, or you already have the most workspaces you can keep.".into());
                        } else {
                            env.shell.say(format!("Saved as {}.", t.trim()));
                        }
                    }
                }
            }
            *self.shared.ask.borrow_mut() = None;
            self.st.rename_open = None;
        }
    }

    /// Every panel in one list, with a sentence on what each is for and a search. Opens one (bringing back one that was closed).
    fn picker(&mut self, ctx: &Context, env: &mut Env, skin: &Skin) {
        if !self.shared.picker.get() {
            return;
        }
        let pal = &skin.pal;
        let lay = self.model.borrow().layout().clone();
        let screen = ctx.content_rect();
        let anchor = self.st.panels_button.unwrap_or(Rect::from_min_size(pos2(screen.right() - 40.0, 90.0), vec2(24.0, 24.0)));
        let mut defs: Vec<(String, String, String)> = self.titles.iter().map(|(id, (t, i))| (id.clone(), t.clone(), i.clone())).collect();
        let order: Vec<String> = self.model.borrow().panels.iter().map(|p| p.id.clone()).collect();
        defs.sort_by_key(|(id, ..)| order.iter().position(|o| o == id).unwrap_or(usize::MAX));
        let q = self.st.picker_query.clone();
        let mut picked = None;
        let mut shut = false;
        let area = Area::new(Id::new("dock-panel-picker")).order(Order::Foreground).fixed_pos(pos2((anchor.right() - 380.0).max(8.0), anchor.bottom() + 4.0)).show(ctx, |ui| {
            egui::Frame::NONE.fill(pal.raised).stroke(Stroke::new(1.0, pal.line)).corner_radius(cr(skin.m.radius)).inner_margin(egui::Margin::same(8)).shadow(pal.shadow.egui()).show(ui, |ui| {
                ui.set_width(364.0);
                let r = ui.add(TextEdit::singleline(&mut self.st.picker_query).hint_text("Find a panel").desired_width(364.0).font(font(skin.look, 600, skin.m.fs)));
                r.request_focus();
                if r.changed() {
                    self.st.picker_cur = 0;
                }
                ui.add_space(4.0);
                ui.scope(|ui| {
                    ui.set_max_height((screen.height() - anchor.bottom() - 80.0).clamp(120.0, 520.0));
                    ui.set_min_height(ui.max_rect().height());
                    crate::app::shell::widgets::themed_scroll(ui, pal, "dock-picker-list", |ui| {
                    // Rows are as wide as the room the bar leaves, so it never sits on top of them.
                    let rw = ui.available_width();
                    let mut any = false;
                    for g in RAIL_GROUPS {
                        let rows: Vec<&(String, String, String)> = defs.iter().filter(|(id, t, _)| self.info.group_of(id) == g && self.info.match_panel(id, t, &q)).collect();
                        if rows.is_empty() {
                            continue;
                        }
                        any = true;
                        let h = layout(ui.painter(), &super::info::group_name(g).to_uppercase(), font(skin.look, 800, 10.5), pal.faint);
                        let (r, _) = ui.allocate_exact_size(vec2(rw, 22.0), Sense::hover());
                        ui.painter().galley(pos2(r.left() + 6.0, r.bottom() - 4.0 - h.size().y), h, Color32::PLACEHOLDER);
                        for (id, title, icon) in rows {
                            let blurb = self.info.info_for(id, title).blurb;
                            let when = self.info.when_shown(id);
                            let at = locate(&lay, id);
                            let where_ = match &at {
                                None => "Closed".to_string(),
                                Some(Place::Float(_)) => "Floating".to_string(),
                                Some(Place::Zone { zone, .. }) => super::drag::zone_name(*zone).to_string(),
                            };
                            let name = self.title_of(&lay, id);
                            let bg = layout(ui.painter(), &blurb, font(skin.look, 400, 11.5), pal.muted);
                            let blurb_g = ui.painter().layout(blurb.clone(), font(skin.look, 400, 11.5), pal.muted, rw - 50.0);
                            let when_g = when.map(|w| ui.painter().layout(w, font(skin.look, 600, 11.0), pal.accent, rw - 50.0));
                            let h = 12.0 + 16.0 + blurb_g.size().y + when_g.as_ref().map_or(0.0, |g| g.size().y + 2.0);
                            let _ = bg;
                            let (r, resp) = ui.allocate_exact_size(vec2(rw, h), Sense::click());
                            crate::app::shell::pointer::hand(&resp);
                            if resp.hovered() {
                                ui.painter().rect_filled(r, cr(skin.m.radius_small), pal.hover_bg);
                            }
                            env.shell.icons_mut().paint_at(ui, icon, pos2(r.left() + 16.0, r.top() + 14.0), 16.0, pal.text);
                            let ng = layout(ui.painter(), &name, font(skin.look, 700, skin.m.fs), pal.text);
                            ui.painter().galley(pos2(r.left() + 34.0, r.top() + 6.0), ng.clone(), Color32::PLACEHOLDER);
                            let wg = layout(ui.painter(), &where_, font(skin.look, 600, 10.5), if at.is_none() { pal.faint } else { pal.muted });
                            let wr = Rect::from_min_size(pos2(r.left() + 34.0 + ng.size().x + 8.0, r.top() + 7.0), wg.size() + vec2(12.0, 2.0));
                            ui.painter().rect_filled(wr, cr(999.0), with_alpha(pal.accent, 0.16));
                            ui.painter().galley(pos2(wr.left() + 6.0, wr.top() + 1.0), wg, Color32::PLACEHOLDER);
                            let mut y = r.top() + 6.0 + 16.0;
                            ui.painter().galley(pos2(r.left() + 34.0, y), blurb_g.clone(), Color32::PLACEHOLDER);
                            y += blurb_g.size().y + 2.0;
                            if let Some(w) = when_g {
                                ui.painter().galley(pos2(r.left() + 34.0, y), w, Color32::PLACEHOLDER);
                            }
                            if resp.clicked() {
                                picked = Some(id.clone());
                            }
                        }
                    }
                    if !any {
                        ui.label(egui::RichText::new("No panel matches that. Try another word.").color(pal.muted));
                    }
                    });
                });
            });
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            shut = true;
        }
        if ctx.input(|i| i.pointer.any_pressed()) && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p) && !anchor.contains(p)) {
            shut = true;
        }
        if let Some(id) = picked {
            self.model.borrow_mut().show_panel(&id);
            shut = true;
        }
        if shut {
            self.shared.picker.set(false);
            self.st.picker_query.clear();
        }
    }
}
