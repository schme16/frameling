//! The gradient part of the Colours panel (`src/canvas/panels/GradientEditor.tsx`): for a gradient, a bar of its colours with a marker per
//! colour. Click a marker to change its colour with the picker above, drag it to move it, drag it off the bar (or use Remove) to take it away,
//! and click the bar to add a colour there. Shapes you have picked come first: when they share a gradient the bar is theirs, and when they
//! differ it says so and offers to match.

use super::gradients::{View, Well};
use super::Act;
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::shell::theme::font;
use egui::{pos2, vec2, Color32, CornerRadius, Mesh, Rect, Sense, Shape, Stroke, StrokeKind, Ui};
use fl_doc::gradient::rgba;

/// How far below the bar (in screen pixels) a dragged marker has to go to be taken away.
const DRAG_OFF: f32 = 36.0;
const BAR_H: f32 = 26.0;
const MARKER_ROW: f32 = 20.0;

fn colour(c: &str) -> Color32 {
    let [r, g, b, a] = rgba(c);
    Color32::from_rgba_unmultiplied(r as u8, g as u8, b as u8, a as u8)
}

/// The bar, its markers and the buttons under them. `drag` is the marker being dragged now.
pub fn editor(ui: &mut Ui, s: Skin, view: &View, well: Well, sel: usize, drag: &mut Option<usize>, acts: &mut Vec<Act>) {
    if let Some(words) = view.bare_words(well) {
        controls::tip(ui, s, &words);
        ui.add_space(6.0);
    }
    match view {
        View::Colours { count, .. } => {
            controls::tip(ui, s, &format!("These {count} shapes have different colours. Click a swatch to give them all one."));
            ui.add_space(4.0);
            if controls::button(ui, s, "colours-match-colours", "Make them all match the first", false, true).clicked() {
                acts.push(Act::MatchColours);
            }
            return;
        }
        View::Differ { count, .. } => {
            controls::tip(ui, s, &format!("These {count} shapes have different gradients."));
            ui.add_space(4.0);
            if controls::button(ui, s, "colours-match-gradients", "Make them all match the first", false, true).clicked() {
                acts.push(Act::MatchGradients);
            }
            return;
        }
        _ => {}
    }
    let Some(st) = view.style() else { return };
    let w = ui.available_width();
    let (full, _) = ui.allocate_exact_size(vec2(w, BAR_H + MARKER_ROW + 4.0), Sense::hover());
    let bar = Rect::from_min_size(pos2(full.left() + 8.0, full.top() + 2.0), vec2(w - 16.0, BAR_H));
    let area = Rect::from_min_max(pos2(full.left(), bar.top()), pos2(full.right(), full.bottom()));
    let resp = ui.interact(area, controls_id("gradient-bar"), Sense::click_and_drag());
    let at_of = |x: f32| (((x - bar.left()) / bar.width().max(1.0)) as f64).clamp(0.0, 1.0);
    let near_marker = |x: f32| -> Option<usize> {
        st.stops.iter().enumerate().map(|(i, p)| (i, (bar.left() + bar.width() * p.at as f32 - x).abs())).filter(|(_, d)| *d <= 9.0).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)).map(|(i, _)| i)
    };
    if let Some(p) = resp.interact_pointer_pos() {
        if resp.drag_started() {
            *drag = near_marker(p.x);
            if let Some(i) = *drag {
                acts.push(Act::StopSelect(i));
            }
        } else if resp.dragged() {
            if let Some(i) = *drag {
                acts.push(Act::StopMove(i, at_of(p.x)));
            }
        }
    }
    if resp.drag_stopped() {
        if let (Some(i), Some(p)) = (drag.take(), ui.ctx().pointer_latest_pos()) {
            if st.stops.len() > 2 && p.y > bar.bottom() + DRAG_OFF {
                acts.push(Act::StopRemove(i));
            }
        }
        acts.push(Act::Used);
    } else if resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            match near_marker(p.x) {
                Some(i) => acts.push(Act::StopSelect(i)),
                None => {
                    acts.push(Act::StopAdd(at_of(p.x)));
                    acts.push(Act::Used);
                }
            }
        }
    }
    if resp.hovered() || drag.is_some() {
        crate::app::shell::pointer::set(ui.ctx(), if drag.is_some() { crate::app::shell::pointer::Pointer::Grabbing } else { crate::app::shell::pointer::Pointer::Pointer });
    }
    let p = ui.painter();
    let r = CornerRadius::same(5);
    p.rect_filled(bar, r, s.pal.raised);
    let mut m = Mesh::default();
    let mut stops = st.stops.clone();
    stops.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
    let edge = |at: f64, c: Color32, m: &mut Mesh| {
        let x = bar.left() + bar.width() * at as f32;
        let i = m.vertices.len() as u32;
        m.colored_vertex(pos2(x, bar.top()), c);
        m.colored_vertex(pos2(x, bar.bottom()), c);
        if i >= 2 {
            m.add_triangle(i - 2, i - 1, i);
            m.add_triangle(i - 1, i, i + 1);
        }
    };
    if let Some(first) = stops.first() {
        edge(0.0, colour(&first.color), &mut m);
    }
    for stop in &stops {
        edge(stop.at, colour(&stop.color), &mut m);
    }
    if let Some(last) = stops.last() {
        edge(1.0, colour(&last.color), &mut m);
    }
    p.with_clip_rect(bar).add(Shape::mesh(m));
    p.rect_stroke(bar, r, Stroke::new(1.0, s.pal.line), StrokeKind::Inside);
    for (i, stop) in st.stops.iter().enumerate() {
        let x = bar.left() + bar.width() * stop.at as f32;
        let c = pos2(x, bar.bottom() + 10.0);
        let on = i == sel;
        p.line_segment([pos2(x, bar.bottom() - 4.0), pos2(x, bar.bottom() + 3.0)], Stroke::new(1.5, Color32::WHITE));
        p.circle_filled(c, if on { 7.5 } else { 6.5 }, colour(&stop.color));
        p.circle_stroke(c, if on { 7.5 } else { 6.5 }, Stroke::new(if on { 2.5 } else { 2.0 }, if on { s.pal.chosen_bg } else { Color32::WHITE }));
        p.circle_stroke(c, if on { 9.0 } else { 7.5 }, Stroke::new(1.0, Color32::from_black_alpha(60)));
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if controls::button(ui, s, "colours-add-stop", "Add a colour", false, true).clicked() {
            acts.push(Act::StopAdd(0.5));
            acts.push(Act::Used);
        }
        if controls::button(ui, s, "colours-reverse", "Reverse", false, true).clicked() {
            acts.push(Act::Reverse);
            acts.push(Act::Used);
        }
        if st.stops.len() > 2 && controls::button(ui, s, "colours-remove-stop", "Remove colour", false, true).clicked() {
            acts.push(Act::StopRemove(sel));
            acts.push(Act::Used);
        }
    });
    if st.kind == "linear" {
        ui.add_space(8.0);
        let spec = SliderSpec::new(0.0, 359.0).step(1.0);
        let out = slider(ui, s, "colours-angle", "Direction", st.angle, &spec, &format!("{} deg", st.angle.round()), true);
        if let Some(v) = out.value {
            acts.push(Act::Angle(v));
        }
        if out.done {
            acts.push(Act::Used);
        }
    }
    let _ = font(s.look, 400, 10.0);
}

fn controls_id(s: &str) -> egui::Id {
    egui::Id::NULL.with(("colours", s))
}
