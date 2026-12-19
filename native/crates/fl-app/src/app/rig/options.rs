//! The tool options of the rig tools (`src/rig/Options.tsx`, `WeightsOptions.tsx`): the three bone tools, the Pose tool and the weights
//! brush, in today's words. Buttons run the same commands the palette does.

use std::rc::Rc;

use egui::{vec2, Id, Ui};
use fl_doc::rig_ops::{paint_bone, paint_target};
use fl_doc::rig_tool::PoseGrab;
use fl_doc::rig_weights::{heat_colour, BrushMode};
use fl_doc::jv::{list, s, s_or_empty};
use fl_doc::store::UiPatch;

use super::actions::{picked_bone, Acts};
use crate::app::controls::{self, slider, Skin, SliderSpec, FIELD_GAP};
use crate::app::dock::panel::PanelCx;

/// The three bone tools as buttons, so switching between adding, editing and removing is one click.
fn bone_tool_switch(ui: &mut Ui, s: Skin, cx: &mut PanelCx<'_>, tool: &str) {
    let on = ["bone", "bone-edit", "bone-remove"].iter().position(|t| *t == tool).unwrap_or(0);
    if let Some(i) = controls::choice(ui, s, "rig-bone-tool", "Bone tool", &["Add", "Edit", "Remove"], on, true) {
        let t = ["bone", "bone-edit", "bone-remove"][i];
        cx.store.borrow_mut().set_ui(UiPatch { tool: Some(t.to_string()), ..Default::default() });
    }
    ui.add_space(FIELD_GAP);
}

/// A row of buttons that wraps (`cv-row cv-wrap`). Each says what it was and, when it was pressed, a command to run.
fn buttons(ui: &mut Ui, s: Skin, acts: &Rc<Acts>, row: &[(&str, &str, bool)]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (text, command, enabled) in row {
            if controls::button(ui, s, ("rig-button", *command, *text), text, false, *enabled).clicked() {
                acts.hub.run_command(command);
            }
        }
    });
}

/// The picked bone's name, to change in place. Enter or clicking away keeps it, Escape puts it back.
fn bone_name(ui: &mut Ui, s: Skin, acts: &Rc<Acts>) {
    let picked = {
        let st = acts.store.borrow();
        let t = acts.tools.borrow();
        picked_bone(&st, &t).map(|b| (s_or_empty(b, "id").to_string(), s_or_empty(b, "name").to_string()))
    };
    let Some((id, name)) = picked else { return };
    controls::head(ui, s, "Picked bone", None);
    ui.add_space(4.0);
    let eid = Id::unique(("rig-bone-name", &id));
    let mut text: String = ui.data(|d| d.get_temp::<(String, String)>(eid)).filter(|(from, _)| *from == name).map(|(_, t)| t).unwrap_or_else(|| name.clone());
    let r = controls::text_box(ui, s, eid, &mut text, ui.available_width(), false, false, true);
    if acts.focus_name.take() {
        r.request_focus();
    }
    if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        text = name.clone();
        r.surrender_focus();
    }
    if r.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) || crate::app::controls::away_keeps() {
            if !text.trim().is_empty() && text != name {
                acts.rename_bone_of(&id, &text);
            }
        } else {
            text = name.clone();
        }
    }
    ui.data_mut(|d| d.insert_temp(eid, (name, text)));
    ui.add_space(FIELD_GAP);
}

fn add_bone(ui: &mut Ui, s: Skin, cx: &mut PanelCx<'_>, acts: &Rc<Acts>) {
    let (count, picked) = (acts.bone_count(), acts.selected_bone_exists());
    bone_tool_switch(ui, s, cx, "bone");
    controls::tip(
        ui,
        s,
        if count > 0 {
            "Drag from the tip of a bone to add the next one in the chain. Start on the middle of a bone to branch off (arms from a chest). Or pick a bone and press Add next bone."
        } else {
            "Drag over your character to draw its first bone, from the hips up is a good start. Then keep drawing from each tip."
        },
    );
    ui.add_space(FIELD_GAP);
    buttons(ui, s, acts, &[("Add next bone", "rig.addChildBone", picked), ("Remove bone", "rig.deleteBone", picked), ("Attach parts", "rig.autoAttach", count > 0), ("Rig panel", "view.panel.rig", true)]);
}

fn edit_bone(ui: &mut Ui, s: Skin, cx: &mut PanelCx<'_>, acts: &Rc<Acts>) {
    let (count, picked) = (acts.bone_count(), acts.selected_bone_exists());
    bone_tool_switch(ui, s, cx, "bone-edit");
    controls::tip(
        ui,
        s,
        if count > 0 {
            "Drag a joint (the big dot) or a tip (the small dot) to move it; bones hanging from a tip come along. Click a bone to pick it, then rename it, pin it or step along the chain with the buttons."
        } else {
            "There are no bones yet. Pick Add and draw some."
        },
    );
    ui.add_space(FIELD_GAP);
    bone_name(ui, s, acts);
    let pinned = pin_word(acts);
    buttons(ui, s, acts, &[("Add next bone", "rig.addChildBone", picked), (pinned, "rig.togglePin", picked), ("Remove bone", "rig.deleteBone", picked)]);
    ui.add_space(6.0);
    buttons(ui, s, acts, &[("Pick the one above", "rig.pickParent", picked), ("Pick the one below", "rig.pickChild", picked)]);
}

fn pin_word(acts: &Rc<Acts>) -> &'static str {
    let (st, t) = (acts.store.borrow(), acts.tools.borrow());
    if picked_bone(&st, &t).is_some_and(|b| fl_doc::jv::has(b, "pin")) { "Unpin" } else { "Pin" }
}

fn remove_bone(ui: &mut Ui, s: Skin, cx: &mut PanelCx<'_>, acts: &Rc<Acts>) {
    bone_tool_switch(ui, s, cx, "bone-remove");
    controls::tip(
        ui,
        s,
        if acts.bone_count() > 0 {
            "Click a bone to take it away. It turns pink first, so you can see what will go. Changed your mind? Undo (Ctrl+Z) brings it back."
        } else {
            "There are no bones to remove."
        },
    );
    ui.add_space(FIELD_GAP);
    let on = usize::from(acts.choices.current_choice("rig.removeBone").as_deref() == Some("branch"));
    if let Some(i) = controls::choice(ui, s, "rig-remove-how", "Bones hanging from it", &["Keep them", "Remove them too"], on, true) {
        acts.choices.set_choice("rig.removeBone", Some(if i == 1 { "branch" } else { "keep" }));
    }
}

fn pose(ui: &mut Ui, s: Skin, acts: &Rc<Acts>) {
    let count = acts.bone_count();
    let (grab, picked) = (acts.tools.borrow().ui.grab, acts.selected_bone_exists());
    let on = match grab {
        PoseGrab::Turn => 0,
        PoseGrab::Stretch => 1,
        PoseGrab::Pin => 2,
    };
    if let Some(i) = controls::choice(ui, s, "rig-grab", "Dragging a bone does", &["Turn and pull", "Stretch", "Pin"], on, true) {
        acts.tools.borrow_mut().ui.grab = [PoseGrab::Turn, PoseGrab::Stretch, PoseGrab::Pin][i];
    }
    ui.add_space(FIELD_GAP);
    controls::tip(
        ui,
        s,
        if count == 0 {
            "There are no bones yet. Draw some with the Bone tool (K) first."
        } else {
            match grab {
                PoseGrab::Stretch => "Drag along a bone to make it longer or shorter on this frame. Bones hanging from it stretch along.",
                PoseGrab::Pin => "Click a bone to pin it, so it stays put while you move the rest, like a planted foot. Click again to free it.",
                PoseGrab::Turn => "Drag a bone to turn it. Drag a tip (the small dot) to pull the chain along, like moving a hand (IK). Drag the first joint to move everything. Shift+drag stretches and Alt+click pins, for a moment.",
            }
        },
    );
    ui.add_space(FIELD_GAP);
    if let Some(cur) = acts.frame_bone_stretch() {
        let o = slider(ui, s, "rig-stretch", "Squash and stretch", (cur * 100.0).round(), &SliderSpec::new(fl_doc::rig::STRETCH_MIN * 100.0, fl_doc::rig::STRETCH_MAX * 100.0).step(1.0), &format!("{}%", (cur * 100.0).round()), true);
        if let Some(v) = o.value {
            acts.set_stretch_picked(v / 100.0);
        }
        controls::tip(ui, s, "How long the picked bone is on this frame. 100% is as drawn. Bones hanging from it stretch along.");
        ui.add_space(FIELD_GAP);
    }
    let pinned = pin_word(acts);
    buttons(ui, s, acts, &[(pinned, "rig.togglePin", picked), ("Save pose", "rig.savePose", count > 0), ("Mirror", "rig.mirrorPose", count > 0), ("Reset", "rig.resetPose", count > 0)]);
}

/// The colour key under the options: blue is "doesn't follow", red is "follows fully".
fn heat_key(ui: &mut Ui, s: Skin) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 12.0), egui::Sense::hover());
    let mut mesh = egui::epaint::Mesh::default();
    let n = 24;
    for i in 0..n {
        let (a, b) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
        let (ca, cb) = (heat_colour(a as f64), heat_colour(b as f64));
        let (xa, xb) = (r.left() + r.width() * a, r.left() + r.width() * b);
        let base = mesh.vertices.len() as u32;
        for (x, c, y) in [(xa, ca, r.top()), (xb, cb, r.top()), (xb, cb, r.bottom()), (xa, ca, r.bottom())] {
            mesh.colored_vertex(egui::pos2(x, y), egui::Color32::from_rgb(c[0], c[1], c[2]));
        }
        mesh.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    ui.painter().rect_stroke(r, 3.0, egui::Stroke::new(1.0, s.pal.line_soft), egui::StrokeKind::Inside);
    ui.add_space(2.0);
    let (r2, _) = ui.allocate_exact_size(vec2(w, 16.0), egui::Sense::hover());
    let f = crate::app::shell::theme::font(s.look, 400, s.look.metrics().fs_small);
    let p = ui.painter();
    let g1 = crate::app::shell::widgets::layout(p, "Stays put", f.clone(), s.pal.muted);
    let g2 = crate::app::shell::widgets::layout(p, "Follows fully", f, s.pal.muted);
    p.galley(r2.left_top(), g1, egui::Color32::PLACEHOLDER);
    let w2 = g2.size().x;
    p.galley(egui::pos2(r2.right() - w2, r2.top()), g2, egui::Color32::PLACEHOLDER);
}

fn weights(ui: &mut Ui, s: Skin, acts: &Rc<Acts>) {
    let target = {
        let st = acts.store.borrow();
        paint_target(st.doc(), st.ui().active_layer_id.as_deref()).map(|t| {
            let bone = paint_bone(st.doc(), &t, acts.tools.borrow().ui.selected.as_deref());
            let rig = list(st.doc(), "layers").iter().find(|l| s_or(l) == t.rig_id).cloned();
            (bone, rig)
        })
    };
    let Some((bone, rig)) = target else {
        controls::tip(ui, s, "This brush paints how much each part of a bending layer follows each bone. Pick a layer that bends with the bones first (Rig > Bend this layer with the bones).");
        ui.add_space(FIELD_GAP);
        buttons(ui, s, acts, &[("Bend this layer", "rig.bendLayer", true)]);
        return;
    };
    let rig_bones: Vec<(String, String)> = rig.as_ref().map(|r| list(&r["rig"], "bones").iter().map(|b| (s_or_empty(b, "id").to_string(), s_or_empty(b, "name").to_string())).collect()).unwrap_or_default();
    controls::head(ui, s, "Bone", None);
    ui.add_space(4.0);
    {
        let labels: Vec<&str> = rig_bones.iter().map(|b| b.1.as_str()).collect();
        let sel = rig_bones.iter().position(|b| b.0 == bone).unwrap_or(0);
        let rect = ui.allocate_exact_size(vec2(ui.available_width(), crate::app::shell::widgets::select_height(s.look)), egui::Sense::hover()).0;
        let picked = crate::app::shell::widgets::select(ui, s.look, s.pal, &crate::app::shell::widgets::Select { id: Id::unique("rig-weights-bone"), labels: &labels, selected: sel, enabled: !labels.is_empty() }, rect);
        if let Some(i) = picked {
            acts.pick(Some(&rig_bones[i].0));
        }
    }
    ui.add_space(FIELD_GAP);
    let b = acts.tools.borrow().weights.brush;
    let on = match b.mode {
        BrushMode::More => 0,
        BrushMode::Less => 1,
        BrushMode::Smooth => 2,
    };
    if let Some(i) = controls::choice(ui, s, "rig-brush-mode", "Brush", &["More", "Less", "Smooth"], on, true) {
        acts.tools.borrow_mut().set_brush(Some([BrushMode::More, BrushMode::Less, BrushMode::Smooth][i]), None, None);
    }
    ui.add_space(FIELD_GAP);
    let o = slider(ui, s, "rig-brush-size", "Size", b.size.round(), &SliderSpec::new(2.0, 200.0).step(1.0), &format!("{} px", b.size.round()), true);
    if let Some(v) = o.value {
        acts.tools.borrow_mut().set_brush(None, Some(v), None);
    }
    ui.add_space(FIELD_GAP);
    let pct = (b.strength * 100.0).round();
    let o = slider(ui, s, "rig-brush-strength", "Strength", pct, &SliderSpec::new(2.0, 100.0).step(1.0), &format!("{pct}%"), true);
    if let Some(v) = o.value {
        acts.tools.borrow_mut().set_brush(None, None, Some(v / 100.0));
    }
    ui.add_space(FIELD_GAP);
    heat_key(ui, s);
    ui.add_space(FIELD_GAP);
    controls::tip(ui, s, "Red follows the bone fully, blue doesn't follow it at all. Ctrl+click a bone to paint it. Try posing first, then paint where it bends badly.");
    ui.add_space(FIELD_GAP);
    buttons(ui, s, acts, &[("Smooth all", "rig.smoothWeights", true), ("Even out totals", "rig.normaliseWeights", true), ("Start over", "rig.bendLayer", true)]);
}

fn s_or(l: &serde_json::Value) -> String {
    s(l, "id").unwrap_or("").to_string()
}

/// Draws the options of one of the rig's tools.
pub fn show(ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin, tool: &str, acts: &Rc<Acts>) {
    match tool {
        "bone" => add_bone(ui, sk, cx, acts),
        "bone-edit" => edit_bone(ui, sk, cx, acts),
        "bone-remove" => remove_bone(ui, sk, cx, acts),
        "pose" => pose(ui, sk, acts),
        "weights" => weights(ui, sk, acts),
        _ => {}
    }
}
