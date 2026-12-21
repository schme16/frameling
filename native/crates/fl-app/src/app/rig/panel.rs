//! The Rig panel (`src/rig/RigPanel.tsx`): the skeleton's bones in a list you can pick, rename and pin; which bone each layer follows
//! (or that it bends with them); and the pose library.

use std::rc::Rc;

use egui::{pos2, vec2, Color32, CornerRadius, Id, Sense, Stroke, StrokeKind, Ui};
use fl_doc::jv::{has, list, s, s_or_empty};
use fl_doc::rig_ops::attachable_layers;
use serde_json::Value;

use super::actions::{rig_of, Acts};
use crate::app::controls::{self, Skin, FIELD_GAP};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout_fit, select, select_height, themed_scroll, with_alpha, Select};

const ROW_H: f32 = 28.0;
const PAD: f32 = 12.0;

/// What is being renamed: a bone or a saved pose, and the text so far.
struct Naming {
    id: String,
    text: String,
}

pub struct RigPanel {
    acts: Rc<Acts>,
    naming: Option<Naming>,
    height: f32,
    /// The right-click menu of a bone.
    menu: Option<crate::app::draw::sel_menu::SelMenu>,
}

impl RigPanel {
    pub fn new(acts: Rc<Acts>) -> RigPanel {
        RigPanel { acts, naming: None, height: 420.0, menu: None }
    }
}

/// Bones in tree order with their depth, for an indented list.
pub fn bone_tree(rig: &Value) -> Vec<(Value, usize)> {
    fn walk(rig: &Value, parent: Option<&str>, depth: usize, out: &mut Vec<(Value, usize)>, seen: &mut Vec<String>) {
        for b in list(rig, "bones") {
            if s(b, "parent") == parent {
                let id = s_or_empty(b, "id").to_string();
                if seen.contains(&id) {
                    continue;
                }
                seen.push(id.clone());
                out.push((b.clone(), depth));
                walk(rig, Some(&id), depth + 1, out, seen);
            }
        }
    }
    let mut out = Vec::new();
    walk(rig, None, 0, &mut out, &mut Vec::new());
    out
}

impl Panel for RigPanel {
    fn id(&self) -> &str {
        "rig"
    }
    fn title(&self) -> &str {
        "Rig"
    }
    fn icon(&self) -> &str {
        "rig"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let before = self.height;
        let mut used = 0.0;
        themed_scroll(ui, &pal, "rig-panel-scroll", |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let skin = Skin::new(&pal, cx.look);
                self.body(ui, skin);
            });
            used = ui.min_rect().bottom() - top;
        });
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
        if let Some(mut m) = self.menu.take() {
            if m.show(ui.ctx(), cx.shell) {
                self.menu = Some(m);
            }
        }
    }
}

/// A row of the lists: the words at the left, picked or not, clickable.
fn row(ui: &mut Ui, s: Skin, id: Id, indent: f32, text: &str, on: bool, right: f32) -> egui::Response {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::hover());
    let hit = egui::Rect::from_min_max(r.min, pos2(r.right() - right, r.bottom()));
    let resp = ui.interact(hit, id, Sense::click());
    crate::app::shell::pointer::hand(&resp);
    let p = ui.painter();
    let rad = CornerRadius::same(s.look.metrics().radius_small.round() as u8);
    if on {
        p.rect_filled(r, rad, with_alpha(s.pal.chosen_bg, 0.9));
    } else if resp.hovered() {
        p.rect_filled(r, rad, s.pal.hover_bg);
    }
    let ink = if on { s.pal.chosen_fg } else { s.pal.text };
    let g = layout_fit(p, text, font(s.look, 600, s.look.metrics().fs), ink, (hit.width() - indent - 12.0).max(10.0), false);
    p.galley(pos2(r.left() + 8.0 + indent, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    resp
}

/// A small button at the right of a row: a word, or a pin.
fn tool_button(ui: &mut Ui, s: Skin, id: Id, rect: egui::Rect, glyph: Glyph, on: bool, tip: &str) -> bool {
    use crate::app::shell::tip::TipExt;
    let resp = ui.interact(rect, id, Sense::click());
    crate::app::shell::pointer::hand(&resp);
    let p = ui.painter();
    if on {
        p.rect_filled(rect, 4.0, with_alpha(s.pal.rose, 0.25));
    } else if resp.hovered() {
        p.rect_filled(rect, 4.0, s.pal.hover_bg);
    }
    let ink = if on { s.pal.rose } else { s.pal.muted };
    let c = rect.center();
    match glyph {
        Glyph::Pin => {
            p.line_segment([pos2(c.x, c.y + 6.0), pos2(c.x, c.y - 1.0)], Stroke::new(1.8, ink));
            p.circle_filled(pos2(c.x, c.y - 4.0), 3.6, ink);
        }
        Glyph::Mirror => {
            p.line_segment([pos2(c.x, c.y - 6.0), pos2(c.x, c.y + 6.0)], Stroke::new(1.2, ink));
            p.add(egui::Shape::closed_line(vec![pos2(c.x - 2.0, c.y - 4.0), pos2(c.x - 7.0, c.y + 4.0), pos2(c.x - 2.0, c.y + 4.0)], Stroke::new(1.4, ink)));
            p.add(egui::Shape::closed_line(vec![pos2(c.x + 2.0, c.y - 4.0), pos2(c.x + 7.0, c.y + 4.0), pos2(c.x + 2.0, c.y + 4.0)], Stroke::new(1.4, ink)));
        }
        Glyph::Bin => {
            p.line_segment([pos2(c.x - 5.0, c.y - 4.0), pos2(c.x + 5.0, c.y - 4.0)], Stroke::new(1.5, ink));
            p.rect_stroke(egui::Rect::from_center_size(pos2(c.x, c.y + 1.5), vec2(8.0, 9.0)), 1.0, Stroke::new(1.5, ink), StrokeKind::Inside);
            p.line_segment([pos2(c.x - 2.0, c.y - 6.5), pos2(c.x + 2.0, c.y - 6.5)], Stroke::new(1.5, ink));
        }
    }
    let clicked = resp.clicked();
    resp.tip(tip);
    clicked
}

#[derive(Clone, Copy)]
enum Glyph {
    Pin,
    Mirror,
    Bin,
}

impl RigPanel {
    fn body(&mut self, ui: &mut Ui, s: Skin) {
        let acts = self.acts.clone();
        let (rig, layers, frame_poses) = {
            let st = acts.store.borrow();
            let rig = rig_of(&st).cloned();
            let layers: Vec<Value> = attachable_layers(st.doc()).into_iter().rev().cloned().collect();
            (rig, layers, ())
        };
        let _ = frame_poses;
        let Some(rig) = rig.filter(|r| !list(&r["rig"], "bones").is_empty()) else {
            controls::tip(ui, s, "No bones yet.");
            ui.add_space(8.0);
            ui.add_space(FIELD_GAP);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                if controls::button(ui, s, "rig-draw-bones", "Draw bones", false, true).clicked() {
                    acts.hub.run_command("rig.addBones");
                }
                if controls::button(ui, s, "rig-try-puppet", "Try the puppet template", false, true).clicked() {
                    acts.hub.run_command("file.new");
                }
            });
            return;
        };
        let rig_id = s_or_empty(&rig, "id").to_string();
        let tree = bone_tree(&rig["rig"]);
        let picked = acts.tools.borrow().ui.selected.clone();

        // Bones, the parts on them and the pose library: three columns in a wide dock (along the bottom), one under another in a narrow one.
        let heights = [30.0 + tree.len() as f32 * 34.0, 90.0 + layers.len() as f32 * 40.0, 70.0 + list(&rig["rig"], "poses").len() as f32 * 62.0];
        let stacked = crate::app::dock::flow::cols_for(ui.available_width(), 300.0, 420.0, crate::app::dock::flow::GAP, 3).n <= 1;
        crate::app::dock::flow::columns(ui, 300.0, 420.0, 3, &heights, |ui, i| match i {
            0 => {
            controls::head(ui, s, "Bones", None);
            ui.add_space(4.0);
            for (b, depth) in &tree {
                let id = s_or_empty(b, "id").to_string();
                let name = s_or_empty(b, "name").to_string();
                let on = picked.as_deref() == Some(id.as_str());
                if self.naming.as_ref().is_some_and(|n| n.id == id) {
                    self.name_box(ui, s, true);
                    continue;
                }
                let rid = Id::unique(("rig-bone-row", &id));
                let r = row(ui, s, rid, *depth as f32 * 12.0, &name, on, 34.0);
                if r.double_clicked() {
                    self.naming = Some(Naming { id: id.clone(), text: name.clone() });
                } else if r.clicked() {
                    acts.pick(Some(&id));
                }
                if r.secondary_clicked() {
                    // The bone under the pointer is the one the menu is about.
                    acts.pick(Some(&id));
                    if let Some(at) = r.interact_pointer_pos() {
                        self.menu = Some(crate::app::draw::sel_menu::SelMenu::open(at, crate::app::draw::sel_menu::Kind::Bone));
                    }
                }
                let pin = has(b, "pin");
                let rect = egui::Rect::from_min_size(pos2(r.rect.right() + 4.0, r.rect.top() + 2.0), vec2(26.0, ROW_H - 4.0));
                let rect = egui::Rect::from_min_size(pos2(ui.max_rect().right().min(ui.min_rect().right()) - 28.0, rect.top()), rect.size());
                if tool_button(ui, s, rid.with("pin"), rect, Glyph::Pin, pin, if pin { "Pinned: stays put while you move other bones. Click to free it." } else { "Pin it, so it stays put while you move other bones (like a planted foot)" }) {
                    acts.set_pin_of(&id, !pin);
                }
            }
            }
            1 => {
                if stacked {
                    ui.add_space(FIELD_GAP);
                }
            controls::head(ui, s, "Parts", None);
            ui.add_space(4.0);
            controls::tip(ui, s, "Each layer follows one bone, like a paper cut-out. Pick \"Bends\" to let it stretch smoothly over the joints instead.");
            ui.add_space(8.0);
            let bone_names: Vec<(String, String)> = tree.iter().map(|(b, _)| (s_or_empty(b, "id").to_string(), s_or_empty(b, "name").to_string())).collect();
            for l in &layers {
                let lid = s_or_empty(l, "id").to_string();
                let mine = fl_doc::jv::s(&l["bind"], "rig") == Some(rig_id.as_str());
                let mesh = mine && has(&l["bind"], "mesh");
                let current = if !mine { 0 } else if mesh { bone_names.len() + 1 } else { bone_names.iter().position(|b| Some(b.0.as_str()) == fl_doc::jv::s(&l["bind"], "bone")).map_or(0, |i| i + 1) };
                let mut labels: Vec<&str> = vec!["Not attached"];
                labels.extend(bone_names.iter().map(|b| b.1.as_str()));
                labels.push("Bends with the bones");
                let (name_w, h) = (ui.available_width() * 0.4, select_height(s.look));
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
                let g = layout_fit(ui.painter(), s_or_empty(l, "name"), font(s.look, 600, s.look.metrics().fs), s.pal.text, name_w - 8.0, false);
                ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                let box_r = egui::Rect::from_min_max(pos2(r.left() + name_w, r.top()), r.right_bottom());
                let picked_i = select(ui, s.look, s.pal, &Select { id: Id::unique(("rig-part", &lid)), labels: &labels, selected: current, enabled: true }, box_r);
                if let Some(i) = picked_i {
                    if i == 0 {
                        acts.attach_to(&lid, &rig_id, None);
                    } else if i == labels.len() - 1 {
                        acts.bend_named(&lid, &rig_id);
                    } else {
                        acts.attach_to(&lid, &rig_id, Some(&bone_names[i - 1].0));
                    }
                }
                ui.add_space(6.0);
            }
            if controls::button(ui, s, "rig-attach-rest", "Attach the rest", false, true).clicked() {
                acts.hub.run_command("rig.autoAttach");
            }
            }
            _ => {
                if stacked {
                    ui.add_space(FIELD_GAP);
                }
            controls::head(ui, s, "Pose library", None);
            ui.add_space(4.0);
            let poses: Vec<Value> = list(&rig["rig"], "poses").to_vec();
            if poses.is_empty() {
                ui.add_space(6.0);
            }
            for p in &poses {
                let id = s_or_empty(p, "id").to_string();
                if self.naming.as_ref().is_some_and(|n| n.id == id) {
                    self.name_box(ui, s, false);
                    continue;
                }
                let rid = Id::unique(("rig-pose-row", &id));
                let r = row(ui, s, rid, 0.0, s_or_empty(p, "name"), false, 62.0);
                if r.double_clicked() {
                    self.naming = Some(Naming { id: id.clone(), text: s_or_empty(p, "name").to_string() });
                } else if r.clicked() {
                    acts.apply_pose(&id, false);
                }
                let right = ui.max_rect().right().min(ui.min_rect().right());
                let top = r.rect.top() + 2.0;
                if tool_button(ui, s, rid.with("mirror"), egui::Rect::from_min_size(pos2(right - 58.0, top), vec2(26.0, ROW_H - 4.0)), Glyph::Mirror, false, "Put it on mirrored (left and right swapped)") {
                    acts.apply_pose(&id, true);
                }
                if tool_button(ui, s, rid.with("bin"), egui::Rect::from_min_size(pos2(right - 28.0, top), vec2(26.0, ROW_H - 4.0)), Glyph::Bin, false, "Delete this pose") {
                    acts.delete_pose(&id);
                }
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (text, cmd) in [("Save this pose", "rig.savePose"), ("Mirror", "rig.mirrorPose"), ("Reset", "rig.resetPose")] {
                    if controls::button(ui, s, ("rig-pose-button", cmd), text, false, true).clicked() {
                        acts.hub.run_command(cmd);
                    }
                }
            });
            }
        });
    }

    /// The name box in place of a row: Enter or clicking away keeps the name, Escape puts it back.
    fn name_box(&mut self, ui: &mut Ui, s: Skin, bone: bool) {
        let Some(n) = &mut self.naming else { return };
        let id = Id::unique(("rig-naming", &n.id));
        let r = controls::text_box(ui, s, id, &mut n.text, ui.available_width(), false, false, true);
        crate::app::controls::focus_when_opened(ui, &r);
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if escape || r.lost_focus() {
            let n = self.naming.take().unwrap();
            let keep = !escape && (ui.input(|i| i.key_pressed(egui::Key::Enter)) || crate::app::controls::away_keeps());
            if keep && !n.text.trim().is_empty() {
                if bone {
                    self.acts.rename_bone_of(&n.id, &n.text);
                } else {
                    self.acts.rename_pose(&n.id, &n.text);
                }
            }
        }
    }
}
