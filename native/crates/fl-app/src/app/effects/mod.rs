//! The Effects panel (`src/effects/EffectsPanel.tsx`) and the effect commands (`src/effects/commands.ts`): how the active layer (or a folder
//! round it) mixes with what is under it, and its stack of effects. Every change is one undo step with today's label (`fl_doc::tl::ops::Ops`,
//! held to today's in `native/goldens/timeline-edit`), and shows on the canvas straight away.
//!
//! The panel can also change just the shapes picked on the canvas (`shapes.rs`): the "Change" row says which, and it asks nothing the first time
//! it is opened. Left for later: the A/B "Add effect" menu look (the tiles are the default, as today's).

pub mod commands;
pub mod layer_window;
mod logic;
pub mod menu;
pub mod shapes;
#[cfg(test)]
mod tests;

use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::theme::{font, Palette};
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::{layout, layout_fit, select, select_height, themed_scroll, with_alpha, Select};
use crate::app::timeline::edit::Hub;
use egui::{pos2, vec2, Color32, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use fl_doc::effects::{self, EFFECTS};
use fl_doc::jv::{f_or, has, list, s_or_empty};
use fl_doc::tl::blend::BLEND_MODES;
use logic::{around, shown_value, Tgt};
use serde_json::Value;
use std::rc::Rc;

const PAD: f32 = 12.0;

/// What a control asked for this frame, done once the drawing is over.
enum Act {
    Add(Tgt, &'static str),
    Remove(Tgt, String),
    Move(Tgt, String, i32),
    On(Tgt, String, bool),
    Value(Tgt, String, String, Value),
    Animate(Tgt, String, bool),
    RemoveKey(Tgt, String),
    Reset(Tgt, String),
    ResetAll(Tgt),
    Opacity(Tgt, f64),
    Blend(Tgt, String),
    MaskOn(String, bool),
    SetMask(String, Option<&'static str>),
    Command(&'static str),
}

pub struct EffectsPanel {
    hub: Rc<Hub>,
    /// What the panel changes when asked to: "layer", or a folder round the active layer. None is the picked shapes when there are
    /// some, else the layer.
    pick: Option<String>,
    /// The "more" menu of an effect: its id and where it opened.
    menu: Option<(String, egui::Pos2)>,
    height: f32,
    /// Keeps this copy's controls apart from another copy's on screen (the Layer window beside the panel).
    salt: &'static str,
    /// The layer it is about, when that is not the active one (the Layer window).
    fixed: Option<String>,
}

impl EffectsPanel {
    pub fn new(hub: Rc<Hub>) -> EffectsPanel {
        EffectsPanel { hub, pick: None, menu: None, height: 420.0, salt: "panel", fixed: None }
    }
}

impl Panel for EffectsPanel {
    fn id(&self) -> &str {
        "effects"
    }
    fn title(&self) -> &str {
        "Effects"
    }
    fn icon(&self) -> &str {
        "effects"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        self.draw(ui, cx);
    }
}

impl EffectsPanel {
    /// The panel's body in a scroll: what the dock shows, and the Layer window too.
    fn draw(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let before = self.height;
        let mut used = 0.0;
        let mut acts: Vec<Act> = Vec::new();
        themed_scroll(ui, &pal, (self.salt, "effects-scroll"), |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let skin = Skin::new(&pal, cx.look);
                self.body(ui, cx, skin, &mut acts);
            });
            used = ui.min_rect().bottom() - top;
        });
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
        self.apply(acts, cx);
    }
}

/// A small round button with an icon, lit when `on`. Says whether it was clicked.
fn icon_button(ui: &mut Ui, cx: &mut PanelCx<'_>, id: impl std::hash::Hash + std::fmt::Debug, icon: &str, on: bool, tip: &str) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
    let resp = ui.interact(r, Id::unique(id), Sense::click());
    crate::app::shell::pointer::hand(&resp);
    if resp.hovered() || on {
        ui.painter().rect_filled(r, crate::app::shell::theme::control_radius(), if on { with_alpha(cx.pal.chosen_bg, 0.9) } else { cx.pal.hover_bg });
    }
    let colour = if on { cx.pal.chosen_fg } else { cx.pal.muted };
    cx.shell.icons_mut().paint(ui, icon, Rect::from_center_size(r.center(), vec2(15.0, 15.0)), colour);
    resp.tip(tip).clicked()
}

fn words(ui: &mut Ui, s: Skin, text: &str, weight: u16, size: f32, colour: Color32) {
    let g = ui.painter().layout_job(egui::text::LayoutJob::simple(text.to_string(), font(s.look, weight, size), colour, ui.available_width()));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
}

impl EffectsPanel {
    fn body(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, acts: &mut Vec<Act>) {
        let (layer, folders, frame, picked, is_active) = {
            let st = cx.store.borrow();
            let doc = st.doc();
            let active = fl_doc::doc::find_layer(doc, st.ui().active_layer_id.as_deref()).or_else(|| fl_doc::doc::layers(doc).last()).cloned();
            // The Layer window is about its own layer, never the shapes picked on the canvas.
            let layer = match &self.fixed {
                Some(id) => fl_doc::doc::find_layer(doc, Some(id)).cloned(),
                None => active.clone(),
            };
            let is_active = layer.as_ref().map(|l| s_or_empty(l, "id")) == active.as_ref().map(|l| s_or_empty(l, "id"));
            let picked = if self.fixed.is_some() { Vec::new() } else { shapes::picked(&st) };
            (layer, doc.get("folders").cloned().unwrap_or(Value::Null), st.ui().frame, picked, is_active)
        };
        let Some(layer) = layer else {
            controls::tip(ui, s, "Add a layer to give it effects.");
            return;
        };
        let layer_id = s_or_empty(&layer, "id").to_string();
        let near = around(&folders, fl_doc::jv::s(&layer, "folder"));
        // Which one the panel changes: a folder round the layer when asked for, else the picked shapes, else the layer.
        let folder = self.pick.as_ref().and_then(|p| near.iter().find(|f| &f.0 == p)).cloned();
        let on_shapes = folder.is_none() && !picked.is_empty() && self.pick.as_deref() != Some("layer");
        let target = match (&folder, on_shapes) {
            (Some((id, _)), _) => Tgt::Folder(id.clone()),
            (None, true) => Tgt::Shapes,
            (None, false) => Tgt::Layer(layer_id.clone()),
        };
        let look: Value = match &folder {
            Some((id, _)) => folders.get(id).cloned().unwrap_or(Value::Null),
            None => layer.clone(),
        };
        let (stack, mixed) = if on_shapes { shapes::stack_of(&picked) } else { (list(&look, "effects").to_vec(), false) };
        let word = if picked.len() == 1 { "the picked shape".to_string() } else { format!("the {} picked shapes", picked.len()) };
        let is_mask = has(&layer, "mask");

        // The layer's own settings at the left and what is done to it at the right, when the room is wide; one under the other when not.
        let mut two = crate::app::dock::flow::Two::new(ui, 380.0, 280.0, 280.0, 520.0);
        {
            let ui = two.left(ui);
            if near.is_empty() && picked.is_empty() {
                // The Layer window has the name in a box above, so it is not said twice.
                if self.fixed.is_none() {
                    words(ui, s, s_or_empty(&layer, "name"), 800, 14.0, s.pal.text);
                }
            } else {
                let mut labels: Vec<String> = Vec::new();
                if !picked.is_empty() {
                    labels.push(if picked.len() == 1 { "Shape: the one you picked".to_string() } else { format!("Shape: {} you picked", picked.len()) });
                }
                let first_layer = labels.len();
                labels.push(format!("Layer: {}", s_or_empty(&layer, "name")));
                labels.extend(near.iter().map(|f| format!("Folder: {}", f.1)));
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                let at = if on_shapes { 0 } else { first_layer + folder.as_ref().and_then(|f| near.iter().position(|n| n.0 == f.0)).map_or(0, |i| i + 1) };
                if let Some(i) = controls::choice_rows(ui, s, (self.salt, "fx-target"), "Change", &refs, at, true, 1) {
                    self.pick = if i < first_layer { Some("shapes".to_string()) } else if i == first_layer { Some("layer".to_string()) } else { Some(near[i - first_layer - 1].0.clone()) };
                }
            }
            ui.add_space(controls::FIELD_GAP);

            // A mask only decides where, so how see-through it is changes nothing; a shape has neither opacity nor blend of its own here.
            if !on_shapes && (!is_mask || folder.is_some()) {
                let pct = (f_or(&look, "opacity", 1.0) * 100.0).round();
                let o = slider(ui, s, (self.salt, "fx-opacity"), "See-through (opacity)", pct, &SliderSpec::new(0.0, 100.0), &format!("{}%", pct as i64), true);
                if let Some(v) = o.value {
                    acts.push(Act::Opacity(target.clone(), v / 100.0));
                }
                ui.add_space(controls::FIELD_GAP);
                let cur = s_or_empty(&look, "blend");
                let cur = if cur.is_empty() { "normal" } else { cur };
                let at = BLEND_MODES.iter().position(|b| b.0 == cur).unwrap_or(0);
                controls::head(ui, s, "Blend (mix with what's under it)", None);
                ui.add_space(4.0);
                let labels: Vec<String> = BLEND_MODES.iter().map(|b| if b.1 == b.2 { b.1.to_string() } else { format!("{} ({})", b.1, b.2) }).collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), select_height(cx.look)), Sense::hover());
                if let Some(i) = select(ui, cx.look, &cx.pal, &Select { id: Id::unique((self.salt, "fx-blend")), labels: &refs, selected: at, enabled: true }, rect) {
                    acts.push(Act::Blend(target.clone(), BLEND_MODES[i].0.to_string()));
                }
                ui.add_space(4.0);
                words(ui, s, BLEND_MODES[at].3, 400, 11.0, s.pal.muted);
                ui.add_space(controls::FIELD_GAP);
            }

            if folder.is_none() && !on_shapes {
                // Clipping and masks go by the layer you are on, so a Layer window for another layer leaves them to its own row.
                if is_active {
                    self.clip_and_mask(ui, s, &layer, acts);
                } else {
                    words(ui, s, "To clip or mask this layer, pick it in the Layers panel.", 400, 11.0, s.pal.muted);
                }
                ui.add_space(controls::FIELD_GAP);
            }
            if on_shapes {
                let note = if mixed {
                    "These shapes have different effects. You see the first one's. Adding or changing an effect here goes on every shape that has it.".to_string()
                } else {
                    format!("These go on {word} only, before anything the layer does to all of it. They stay the same on every frame; to change them over time, give the shape a new key.")
                };
                words(ui, s, &note, 400, 12.0, s.pal.muted);
                ui.add_space(8.0);
            }
        }
        {
            let ui = two.right(ui);
            // The stack.
            let fx: Vec<Value> = stack;
            {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
                let p = ui.painter();
                let g = layout(p, "Effects", font(s.look, 700, 11.0), s.pal.muted);
                p.galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                if fx.len() > 1 {
                    let g = layout(p, "first to last", font(s.look, 400, 11.0), s.pal.faint);
                    p.galley(pos2(r.right() - g.size().x, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                }
            }
            ui.add_space(6.0);
            if fx.is_empty() {
                words(ui, s, "No effects yet. Pick one below: it shows on the canvas straight away.", 400, 12.0, s.pal.muted);
                ui.add_space(8.0);
            }
            for (i, e) in fx.iter().enumerate() {
                self.card(ui, cx, s, &target, e, i == 0, i + 1 == fx.len(), frame, acts);
                ui.add_space(8.0);
            }
            self.add_grid(ui, cx, s, &target, acts);
            ui.add_space(10.0);
            let plain = list(&look, "effects").is_empty() && s_or_empty(&look, "blend") == "" || (list(&look, "effects").is_empty() && s_or_empty(&look, "blend") == "normal");
            if on_shapes {
                let none = !picked.iter().any(|x| !list(x, "effects").is_empty());
                if controls::button(ui, s, (self.salt, "fx-reset-all"), "Take effects off", true, !none).tip("Take every effect off the picked shapes").clicked() {
                    acts.push(Act::ResetAll(target));
                }
            } else if controls::button(ui, s, (self.salt, "fx-reset-all"), "Reset to defaults", true, !plain).tip("Normal blend and no effects").clicked() {
                acts.push(Act::ResetAll(target));
            }
        }
        two.finish(ui);
    }

    fn clip_and_mask(&mut self, ui: &mut Ui, s: Skin, layer: &Value, acts: &mut Vec<Act>) {
        let id = s_or_empty(layer, "id").to_string();
        if controls::toggle(ui, s, (self.salt, "fx-clip"), "Clip to the layer below", has(layer, "clipToBelow"), true) {
            acts.push(Act::Command("layers.clipToBelow"));
        }
        ui.add_space(4.0);
        words(ui, s, "Only shows where the layer under it has drawing (a clipping mask).", 400, 11.0, s.pal.muted);
        ui.add_space(8.0);
        let mask = s_or_empty(layer, "mask");
        if !mask.is_empty() {
            if controls::toggle(ui, s, (self.salt, "fx-mask-on"), "Mask is on", has(layer, "visible"), true) {
                acts.push(Act::MaskOn(id.clone(), !has(layer, "visible")));
            }
            ui.add_space(8.0);
        }
        let at = match mask {
            "show" => 1,
            "hide" => 2,
            _ => 0,
        };
        if let Some(i) = controls::choice(ui, s, (self.salt, "fx-mask"), "Mask (layer mask)", &["Off", "Show", "Hide"], at, true) {
            match (i, mask.is_empty()) {
                (0, _) => acts.push(Act::SetMask(id, None)),
                (1, true) => acts.push(Act::Command("layers.useAsMask")),
                (_, true) => {
                    acts.push(Act::Command("layers.useAsMask"));
                    acts.push(Act::SetMask(id, Some("hide")));
                }
                (1, false) => acts.push(Act::SetMask(id, Some("show"))),
                (_, false) => acts.push(Act::SetMask(id, Some("hide"))),
            }
        }
    }

    fn add_grid(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, target: &Tgt, acts: &mut Vec<Act>) {
        let gap = 6.0;
        let avail = ui.available_width();
        let h = 52.0;
        // Each tile keeps its name whole and shares what is left of its row (`flex: 1 1 64px`, `min-width: max-content`), so a narrow
        // panel puts fewer tiles in a row instead of cutting the names.
        let fit = font(s.look, 600, 11.0);
        let mins: Vec<f32> = EFFECTS.iter().map(|e| (layout(ui.painter(), e.label, fit.clone(), cx.pal.text).size().x + 10.0).max(64.0)).collect();
        let mut rows: Vec<(usize, usize)> = Vec::new();
        let mut at = 0;
        while at < EFFECTS.len() {
            let mut end = at + 1;
            let mut sum = mins[at];
            while end < EFFECTS.len() && sum + gap + mins[end] <= avail {
                sum += gap + mins[end];
                end += 1;
            }
            rows.push((at, end));
            at = end;
        }
        for (from, to) in rows {
            let sum: f32 = mins[from..to].iter().sum::<f32>() + gap * (to - from - 1) as f32;
            let extra = ((avail - sum) / (to - from) as f32).max(0.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (e, min) in EFFECTS[from..to].iter().zip(&mins[from..to]) {
                    let w = min + extra;
                    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                    let resp = ui.interact(r, Id::unique((self.salt, "fx-add", e.kind)), Sense::click());
                    crate::app::shell::pointer::hand(&resp);
                    let p = ui.painter().clone();
                    p.rect_filled(r, s.look_radius(), if resp.hovered() { cx.pal.hover_bg } else { cx.pal.raised });
                    p.rect_stroke(r, s.look_radius(), Stroke::new(1.0, cx.pal.line), StrokeKind::Inside);
                    cx.shell.icons_mut().paint(ui, e.icon, Rect::from_center_size(pos2(r.center().x, r.top() + 18.0), vec2(18.0, 18.0)), cx.pal.text);
                    let g = layout_fit(&p, e.label, fit.clone(), cx.pal.text, w - 6.0, false);
                    p.galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - g.size().y - 5.0), g, Color32::PLACEHOLDER);
                    if resp.tip(format!("{} ({}): {}", e.label, e.term, e.description)).clicked() {
                        acts.push(Act::Add(target.clone(), e.kind));
                    }
                }
            });
            ui.add_space(gap);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn card(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, target: &Tgt, e: &Value, first: bool, last: bool, frame: f64, acts: &mut Vec<Act>) {
        let id = s_or_empty(e, "id").to_string();
        let kind = s_or_empty(e, "kind").to_string();
        let Some(info) = effects::info(&kind) else { return };
        let on = e.get("on") != Some(&Value::Bool(false));
        // A shape's effects are the same on every frame: no keys, so no Animate button.
        let shapes = *target == Tgt::Shapes;
        let animated = !shapes && !list(e, "keys").is_empty();
        let key_here = list(e, "keys").iter().any(|k| f_or(k, "frame", f64::NAN) == frame);
        let v = effects::values_at(e, if shapes { 0.0 } else { frame });
        let pal: Palette = cx.pal.clone();
        egui::Frame::NONE.fill(pal.panel_2).stroke(Stroke::new(1.0, pal.line)).corner_radius(s.look_radius()).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icon_button(ui, cx, (self.salt, "fx-on", &id), if on { "eye" } else { "eye-off" }, false, if on { "Turn this effect off for a moment" } else { "Turn this effect back on" }) {
                    acts.push(Act::On(target.clone(), id.clone(), !on));
                }
                let (ir, _) = ui.allocate_exact_size(vec2(18.0, 26.0), Sense::hover());
                cx.shell.icons_mut().paint(ui, info.icon, Rect::from_center_size(ir.center(), vec2(16.0, 16.0)), if on { pal.text } else { pal.faint });
                let room = (ui.available_width() - 26.0 * if shapes { 1.0 } else { 2.0 } - 12.0).max(40.0);
                let name = if info.term == info.label { info.label.to_string() } else { format!("{}  {}", info.label, info.term) };
                let g = layout_fit(ui.painter(), &name, font(s.look, 700, 12.0), if on { pal.text } else { pal.faint }, room, false);
                let (nr, _) = ui.allocate_exact_size(vec2(room, 26.0), Sense::hover());
                ui.painter().galley(pos2(nr.left(), nr.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                if !shapes && icon_button(ui, cx, (self.salt, "fx-anim", &id), "key", animated, if animated { "Animated: moving a slider sets a key on this frame. Click to stop animating." } else { "Animate: change the settings over time with keys" }) {
                    acts.push(Act::Animate(target.clone(), id.clone(), !animated));
                }
                let more = icon_button(ui, cx, (self.salt, "fx-more", &id), "more", self.menu.as_ref().is_some_and(|m| m.0 == id), "More: move up or down, reset, remove");
                if more {
                    let at = ui.min_rect().right_bottom();
                    self.menu = if self.menu.as_ref().is_some_and(|m| m.0 == id) { None } else { Some((id.clone(), pos2(at.x - 170.0, at.y + 2.0))) };
                }
            });
            if animated {
                ui.add_space(4.0);
                let text = if key_here { format!("Key on frame {}", frame as i64 + 1) } else { format!("Between keys. Move a slider to add a key on frame {}.", frame as i64 + 1) };
                words(ui, s, &text, 400, 11.0, pal.muted);
                if key_here && controls::button(ui, s, (self.salt, "fx-key", &id), "Remove key", false, true).clicked() {
                    acts.push(Act::RemoveKey(target.clone(), id.clone()));
                }
            }
            ui.add_space(6.0);
            for p in info.params {
                let cur = v.get(p.key).cloned().unwrap_or(Value::Null);
                if p.colour {
                    let hex = cur.as_str().unwrap_or("#000000");
                    controls::head(ui, s, p.label, Some(&hex.chars().take(7).collect::<String>()));
                    ui.add_space(2.0);
                    let label = format!("{} {}", info.label, p.label.to_lowercase());
                    let field = controls::ColourField { id: egui::Id::unique((self.salt, "fx-colour", &id, p.key)), label: &label, value: hex, alpha: false, why: "", size: 26.0, ring: false, square: false, edge: 1.0, quick: true };
                    if let Some(v) = controls::colour_field(ui, s, &field).changed {
                        acts.push(Act::Value(target.clone(), id.clone(), p.key.to_string(), Value::String(fl_doc::colour::solid_of(&v))));
                    }
                } else {
                    let n = effects::n(&v, p.key);
                    let n = if n.is_nan() { p.default } else { n };
                    let spec = SliderSpec::new(p.min, p.max).step(p.step);
                    let o = slider(ui, s, (self.salt, "fx-param", &id, p.key), p.label, n, &spec, &shown_value(n, p.step, p.unit), on);
                    if let Some(x) = o.value {
                        acts.push(Act::Value(target.clone(), id.clone(), p.key.to_string(), fl_doc::jv::num(x)));
                    }
                }
                ui.add_space(8.0);
            }
        });
        if let Some((mid, at)) = self.menu.clone() {
            if mid == id {
                self.more_menu(ui, cx, s, target, &id, info.label, first, last, at, acts);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn more_menu(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, s: Skin, target: &Tgt, id: &str, label: &str, first: bool, last: bool, at: egui::Pos2, acts: &mut Vec<Act>) {
        let pal = cx.pal.clone();
        let mut close = false;
        let area = egui::Area::new(Id::unique((self.salt, "fx-menu", id))).order(egui::Order::Foreground).fixed_pos(at).show(ui.ctx(), |ui| {
            egui::Frame::NONE.fill(pal.panel_2).stroke(Stroke::new(1.0, pal.line)).corner_radius(s.look_radius()).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                ui.set_width(164.0);
                words(ui, s, label, 700, 11.0, pal.muted);
                ui.add_space(4.0);
                let items: [(&str, bool, Option<Act>); 4] = [
                    ("Move up (earlier)", !first, Some(Act::Move(target.clone(), id.to_string(), -1))),
                    ("Move down (later)", !last, Some(Act::Move(target.clone(), id.to_string(), 1))),
                    ("Reset to defaults", true, Some(Act::Reset(target.clone(), id.to_string()))),
                    ("Remove effect", true, Some(Act::Remove(target.clone(), id.to_string()))),
                ];
                for (i, (text, enabled, act)) in items.into_iter().enumerate() {
                    if i == 2 {
                        ui.add_space(2.0);
                    }
                    if controls::button(ui, s, (self.salt, "fx-menu-item", id, i), text, true, enabled).clicked() {
                        if let Some(a) = act {
                            acts.push(a);
                        }
                        close = true;
                    }
                    ui.add_space(2.0);
                }
            });
        });
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let away = ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| !area.response.rect.contains(p));
        if close || esc || away {
            self.menu = None;
        }
    }

    /// Does what the controls asked, now the drawing of them is over.
    fn apply(&mut self, acts: Vec<Act>, cx: &mut PanelCx<'_>) {
        for a in acts {
            if let Act::Command(c) = a {
                cx.shell.request(c);
                continue;
            }
            let hub = self.hub.clone();
            let store = cx.store.clone();
            let mut st = store.borrow_mut();
            if let Some(edit) = shape_edit(&a) {
                if let Err(why) = shapes::run(&mut st, &hub.choices, &edit) {
                    hub.asks.toast(why, crate::app::ask::ToastOpts::default());
                }
                continue;
            }
            match a {
                Act::Add(t, kind) => drop(hub.run(&mut st, |o| o.add_effect(t.as_target(), kind))),
                Act::Remove(t, id) => drop(hub.run(&mut st, |o| o.remove_effect(t.as_target(), &id))),
                Act::Move(t, id, dir) => drop(hub.run(&mut st, |o| o.move_effect(t.as_target(), &id, dir))),
                Act::On(t, id, on) => drop(hub.run(&mut st, |o| o.set_effect_on(t.as_target(), &id, on))),
                Act::Value(t, id, key, v) => drop(hub.run(&mut st, |o| o.set_effect_value(t.as_target(), &id, &key, &v))),
                Act::Animate(t, id, on) => drop(hub.run(&mut st, |o| o.set_effect_animated(t.as_target(), &id, on))),
                Act::RemoveKey(t, id) => drop(hub.run(&mut st, |o| o.remove_effect_key(t.as_target(), &id))),
                Act::Reset(t, id) => drop(hub.run(&mut st, |o| o.reset_effect(t.as_target(), &id))),
                Act::ResetAll(t) => drop(hub.run(&mut st, |o| o.reset_look(t.as_target()))),
                Act::Opacity(Tgt::Layer(id), v) => drop(hub.run_say(&mut st, |o| o.set_layer_opacity(&id, v))),
                Act::Opacity(Tgt::Folder(id), v) => drop(hub.run(&mut st, |o| o.set_folder_opacity(&id, v))),
                Act::Opacity(Tgt::Shapes, _) => {}
                Act::Blend(t, mode) => drop(hub.run(&mut st, |o| o.set_blend(t.as_target(), &mode))),
                Act::MaskOn(id, on) => drop(hub.run(&mut st, |o| o.set_mask_on(&id, on))),
                Act::SetMask(id, mode) => drop(hub.run(&mut st, |o| o.set_mask(&id, mode))),
                Act::Command(_) => {}
            }
        }
    }
}

/// An action on the picked shapes, as the change to make; None for an action on a layer or a folder.
fn shape_edit(a: &Act) -> Option<shapes::ShapeEdit> {
    use shapes::ShapeEdit as E;
    Some(match a {
        Act::Add(Tgt::Shapes, kind) => E::Add((*kind).to_string()),
        Act::Remove(Tgt::Shapes, id) => E::Remove(id.clone()),
        Act::Move(Tgt::Shapes, id, dir) => E::Move(id.clone(), *dir),
        Act::On(Tgt::Shapes, id, on) => E::On(id.clone(), *on),
        Act::Value(Tgt::Shapes, id, key, v) => E::Value(id.clone(), key.clone(), v.clone()),
        Act::Reset(Tgt::Shapes, id) => E::Reset(id.clone()),
        Act::ResetAll(Tgt::Shapes) => E::Clear,
        _ => return None,
    })
}

impl Skin<'_> {
    /// The corner of a card or tile in this look.
    pub(crate) fn look_radius(&self) -> CornerRadius {
        CornerRadius::same(self.look.metrics().radius_small.round() as u8)
    }
}

