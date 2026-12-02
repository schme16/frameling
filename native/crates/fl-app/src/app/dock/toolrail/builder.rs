//! "Change the tools" (`src/ui/ToolbarBuilder.tsx`): the panel that sits beside the tool rail while it is being changed. The rail does the
//! moving (a tool is dragged, or right-clicked for its menu); this holds what belongs to no one tool: the Put away shelf, the button size,
//! the group names, the rail style, and putting it all back. Each choice here is the command of the same name, so the panel and the
//! palette are one thing.

use egui::{pos2, vec2, Color32, Id, Key, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};

use super::arrange::{away_places, show_all_tools, show_tool, slot_mates};
use super::plan::Plan;
use super::ui::Place;
use super::width::{RailSize, RailStyle};
use crate::app::dock::ui::{Dock, Env, Skin};
use crate::app::dock::view::cr;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::layout;

/// The width of the panel.
const WIDTH: f32 = 292.0;

/// One of a few words to pick from, side by side. Returns the one pressed.
fn segments(ui: &mut Ui, skin: &Skin, id: &str, options: &[&str], on: usize) -> Option<usize> {
    let pal = &skin.pal;
    let w = WIDTH - 24.0;
    let h = 28.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    ui.painter().rect_stroke(r, cr(skin.m.radius - 2.0), Stroke::new(1.0, pal.line), StrokeKind::Inside);
    let each = w / options.len() as f32;
    let cells: Vec<Rect> = (0..options.len()).map(|i| Rect::from_min_size(pos2(r.left() + each * i as f32, r.top()), vec2(each, h))).collect();
    crate::app::shell::widgets::segment_dividers(ui.painter(), pal, &cells, Some(on), 1.0);
    let mut pressed = None;
    for (i, label) in options.iter().enumerate() {
        let cell = Rect::from_min_size(pos2(r.left() + each * i as f32, r.top()), vec2(each, h));
        let resp = ui.interact(cell, Id::unique(("tool-builder-seg", id, i)), Sense::click());
        if on == i {
            ui.painter().rect_filled(cell.shrink(2.0), cr(skin.m.radius - 4.0), pal.chosen_bg);
        } else if resp.hovered() {
            ui.painter().rect_filled(cell.shrink(2.0), cr(skin.m.radius - 4.0), pal.hover_bg);
        }
        let g = layout(ui.painter(), label, font(skin.look, 700, skin.m.fs_small), if on == i { pal.chosen_fg } else { pal.text });
        ui.painter().galley(pos2(cell.center().x - g.size().x / 2.0, cell.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        if resp.clicked() {
            pressed = Some(i);
        }
    }
    pressed
}

fn head(ui: &mut Ui, skin: &Skin, text: &str) {
    ui.add_space(10.0);
    let g = layout(ui.painter(), text, font(skin.look, 800, skin.m.fs_small), skin.pal.muted);
    let (r, _) = ui.allocate_exact_size(vec2(WIDTH - 24.0, g.size().y + 4.0), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
}

fn note(ui: &mut Ui, skin: &Skin, text: &str) {
    let g = ui.painter().layout(text.to_string(), font(skin.look, 400, skin.m.fs_small), skin.pal.muted, WIDTH - 24.0);
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
}

/// A word that does something, drawn as a plain link.
fn link(ui: &mut Ui, skin: &Skin, id: &str, text: &str, on: bool) -> bool {
    let g = layout(ui.painter(), text, font(skin.look, 700, skin.m.fs_small), if on { skin.pal.accent } else { skin.pal.faint });
    let (r, resp) = ui.allocate_exact_size(g.size() + vec2(8.0, 8.0), if on { Sense::click() } else { Sense::hover() });
    let _ = id;
    ui.painter().galley(r.min + vec2(0.0, 4.0), g, Color32::PLACEHOLDER);
    on && resp.clicked()
}

impl Dock {
    /// Turns the panel on or off (`view.toolbarBuilder`).
    pub fn toggle_builder(&mut self) {
        self.rail.editing = !self.rail.editing;
    }

    /// The panel, beside the rail. `rail` is where the rail is on the screen.
    pub fn builder_ui(&mut self, ctx: &egui::Context, env: &mut Env, skin: &Skin, plan: &Plan, rail: Rect, place: Place) {
        if !self.rail.editing {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) || (self.model.borrow().is_locked(crate::app::dock::lock::LockKind::Tools)) {
            self.rail.editing = false;
            return;
        }
        let pal = &skin.pal;
        let screen = ctx.content_rect();
        let left_of = place == Place::Side(crate::app::dock::model::Zone::Right) || (place == Place::Float && rail.left() > screen.width() / 2.0);
        let pos: Pos2 = if place.sideways() {
            if place == Place::Side(crate::app::dock::model::Zone::Bottom) { pos2(rail.left().max(8.0), (rail.top() - 8.0 - 460.0).max(8.0)) } else { pos2(rail.left().max(8.0), rail.bottom() + 8.0) }
        } else if left_of {
            pos2((rail.left() - 8.0 - WIDTH).max(8.0), rail.top().max(8.0))
        } else {
            pos2(rail.right() + 8.0, rail.top().max(8.0))
        };
        let groups = self.current_groups();
        let mates = slot_mates(&self.rail.table.refs);
        let away: Vec<String> = away_places(&groups, &mates);
        let mut want: Vec<&'static str> = Vec::new();
        let mut back: Option<String> = None;
        let mut all_back = false;
        let mut done = false;
        let changed = self.rail_is_changed_with(plan);
        let (size, names, style, grey) = (plan.set.size, plan.set.names, plan.set.style, plan.set.grey);
        let table = self.rail.table.by_id.clone();
        let mut shelf_rect: Option<Rect> = None;
        let room = (screen.bottom() - pos.y - 10.0).max(160.0);
        let _resp = egui::Area::new(Id::unique("dock-tool-builder")).order(Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
          egui::Frame::NONE.fill(pal.panel).stroke(Stroke::new(1.0, pal.line)).corner_radius(cr(skin.m.radius)).inner_margin(egui::Margin::same(10)).shadow(pal.shadow.egui()).show(ui, |ui| {
           egui::ScrollArea::vertical().max_height(room).auto_shrink([true, true]).show(ui, |ui| {
            ui.set_width(WIDTH - 24.0);
            let g = layout(ui.painter(), "Change the tools", font(skin.look, 800, skin.m.fs + 2.0), pal.text);
            let (r, _) = ui.allocate_exact_size(vec2(WIDTH - 24.0, g.size().y + 2.0), Sense::hover());
            ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
            note(ui, skin, "Drag a tool to move it. Right-click one for more. Drag one here to put it away.");
            head(ui, skin, "Put away");
            // The shelf: a tool dropped on it is put away, and a press on one brings it back.
            let rows = ((away.len() as f32) / 6.0).ceil().max(1.0);
            let (sr, _) = ui.allocate_exact_size(vec2(WIDTH - 24.0, rows * 38.0 + 10.0), Sense::hover());
            shelf_rect = Some(sr);
            let on = matches!(self.rail.drag.as_ref().and_then(|d| d.mark.as_ref()), Some(super::ui::Mark::Shelf));
            ui.painter().rect_stroke(sr, cr(skin.m.radius - 2.0), Stroke::new(if on { 2.0 } else { 1.0 }, if on { pal.sunny_deep } else { pal.line }), StrokeKind::Inside);
            if away.is_empty() {
                let g = ui.painter().layout("Nothing put away. Drag a tool you never use here.".into(), font(skin.look, 400, skin.m.fs_small), pal.faint, sr.width() - 16.0);
                ui.painter().galley(sr.min + vec2(8.0, 8.0), g, Color32::PLACEHOLDER);
            }
            for (i, id) in away.iter().enumerate() {
                let Some(t) = table.get(id) else { continue };
                let cell = Rect::from_min_size(sr.min + vec2(5.0 + (i % 6) as f32 * 40.0, 5.0 + (i / 6) as f32 * 38.0), vec2(36.0, 34.0));
                let resp = ui.interact(cell, Id::unique(("tool-builder-away", id.as_str())), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(cell, cr(skin.m.radius - 3.0), pal.hover_bg);
                }
                env.shell.icons_mut().paint_at(ui, &t.icon, cell.center(), 20.0, pal.text);
                if resp.hovered() {
                    self.tip(ui, &resp, &t.label, Some("Press to bring it back to the place it had. Or drag it onto the rail."), &[]);
                }
                if resp.clicked() {
                    back = Some(id.clone());
                }
            }
            if away.len() > 1 && link(ui, skin, "all-back", "Bring them all back", true) {
                all_back = true;
            }
            head(ui, skin, "New group");
            note(ui, skin, "Right-click a tool and choose Start a new group here. Give the group no name and it is just a divider.");
            head(ui, skin, "Button size");
            if let Some(i) = segments(ui, skin, "size", &["Small", "Medium", "Large"], match size { RailSize::Small => 0, RailSize::Medium => 1, RailSize::Large => 2 }) {
                want.push(["view.toolSize.small", "view.toolSize.medium", "view.toolSize.large"][i]);
            }
            head(ui, skin, "Group names");
            if let Some(i) = segments(ui, skin, "names", &["Show", "Hide"], if names { 0 } else { 1 }) {
                if (i == 0) != names {
                    want.push("view.toolNames");
                }
            }
            head(ui, skin, "Tools that do not work on this layer");
            if let Some(i) = segments(ui, skin, "off", &["Hide them", "Grey them out"], if grey { 1 } else { 0 }) {
                want.push(["view.toolsOffLayer.hide", "view.toolsOffLayer.grey"][i]);
            }
            head(ui, skin, "Rail style");
            if let Some(i) = segments(ui, skin, "style", &["Every tool", "One per group"], if style == RailStyle::Stacked { 1 } else { 0 }) {
                want.push(["view.toolRail.two", "view.toolRail.stacked"][i]);
            }
            if style == RailStyle::Stacked {
                note(ui, skin, "Every group is one button. Choose Every tool to fold only some.");
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if link(ui, skin, "put-back", "Reset tools to defaults", changed) {
                    want.push("view.toolsReset");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let g = layout(ui.painter(), "Done", font(skin.look, 800, skin.m.fs), pal.chosen_fg);
                    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 28.0, 32.0), Sense::click());
                    ui.painter().rect_filled(r, cr(skin.m.radius - 2.0), pal.chosen_bg);
                    ui.painter().galley(r.center() - g.size() / 2.0, g, Color32::PLACEHOLDER);
                    if resp.clicked() {
                        done = true;
                    }
                });
            });
           });
          });
        });
        if let Some(r) = shelf_rect {
            self.rail.hits.shelf.push(r);
        }
        for id in want {
            self.shared.rail_cmds.borrow_mut().push(id.to_string());
        }
        if all_back {
            self.arrange(env.shell, show_all_tools);
        }
        if let Some(t) = back {
            self.arrange(env.shell, |g| show_tool(g, &t, &mates));
        }
        if done {
            self.rail.editing = false;
        }
    }
}
