//! The Repeat tool (`src/repeat/tool.ts`, `draw.ts`): grab the handle of a repeat on the page and move it. A ring's centre, a mirror line's
//! point and its turning end, and a grid's step all snap the way other points do (shape ends, path points, guides, the grid, the page middle),
//! so a centre or a line can be somewhere that matters instead of a number you nudge. Click a shape to see its repeat. Holding Ctrl lets go
//! of the snapping; Shift turns a mirror line in steps of 15 degrees. The change itself is `RepeatEdit::Drag`, one undo step a drag.

use super::cmds::{EditCmd, RepeatEdit};
use super::commands::Queue;
use crate::app::draw::clip::{selected_shapes, ToolCmd};
use crate::app::draw::edit::active_drawing;
use crate::app::draw::hit::HitIndex;
use crate::app::draw::pick::with_groups;
use crate::app::shell::theme::Palette;
use crate::app::snap::{snap_pt, Axis, SnapCx, SnapSettings, SnapShow};
use fl_doc::jv::{f, list, s};
use fl_doc::repeats::can_repeat;
use fl_doc::shape_geom::shapes_bounds;
use fl_doc::shape_kinds::ShapeKinds;
use fl_doc::store::{Store, UiPatch};
use fl_geom::bezier::v;
use fl_geom::matrix::apply;
use fl_geom::repeat::{clean_repeat, mirror_line, repeat_handles, repeat_matrices, HandleId};
use fl_format::types::Repeat;
use serde_json::Value;

/// How close a handle must be to be grabbed, in screen pixels.
const GRAB_PX: f64 = 8.0;
/// How far a mirror line's turning handle sits from its point, in screen pixels.
pub const END_REACH_PX: f64 = 110.0;

struct Drag {
    id: HandleId,
    key: u64,
    from: (f64, f64),
}

#[derive(Default)]
pub struct RepeatTool {
    drag: Option<Drag>,
    hot: Option<HandleId>,
    gestures: u64,
    /// The lines the last snap landed on, to show.
    snapped: SnapShow,
}

/// The repeat on the picked shapes, and the middle of what is repeated (`currentRepeat`, `pickedBox`).
struct Seen {
    repeat: Repeat,
    from: (f64, f64),
}

fn seen(store: &Store, kinds: &ShapeKinds) -> Option<Seen> {
    let picked: Vec<Value> = selected_shapes(store).into_iter().filter(can_repeat).collect();
    let repeat = picked.iter().find_map(|p| p.get("repeat").filter(|r| !r.is_null()).and_then(clean_repeat))?;
    let b = shapes_bounds(store.doc(), kinds, &picked)?;
    Some(Seen { repeat, from: (b.x + b.w / 2.0, b.y + b.h / 2.0) })
}

fn handles_of(store: &Store, kinds: &ShapeKinds, zoom: f64) -> Option<(Seen, Vec<(HandleId, (f64, f64))>)> {
    let s = seen(store, kinds)?;
    let hs = repeat_handles(&s.repeat, v(s.from.0, s.from.1), END_REACH_PX / zoom).into_iter().map(|(id, p)| (id, (p.x, p.y))).collect();
    Some((s, hs))
}

impl RepeatTool {
    /// Tells the tool what the pen did this frame (the store must not be borrowed). `tool` is the tool picked now.
    #[allow(clippy::too_many_arguments)]
    pub fn apply(&mut self, outs: &[fl_pen::stream::Out], store: &Rc<std::cell::RefCell<Store>>, cmds: &Queue, snap: &SnapSettings, kinds: &ShapeKinds, zoom: f64) {
        use fl_pen::stream::Out;
        let on = store.borrow().ui().tool == "repeat";
        for o in outs {
            match o {
                Out::Down { ptr, tool, .. } if tool == "repeat" => self.down(ptr.x, ptr.y, store, kinds, zoom),
                Out::Move { ptr, .. } if self.drag.is_some() => self.follow(ptr, store, cmds, snap, kinds, zoom),
                Out::Up { ptr, .. } if self.drag.is_some() => {
                    // Letting go lands the last place too, in case no move came with it.
                    self.follow(ptr, store, cmds, snap, kinds, zoom);
                    self.drag = None;
                    self.snapped = SnapShow::default();
                }
                Out::Cancel { .. } => {
                    self.drag = None;
                    self.snapped = SnapShow::default();
                }
                Out::Hover { ptr, .. } if on => {
                    let next = handles_of(&store.borrow(), kinds, zoom).and_then(|(_, hs)| hit(&hs, ptr.x, ptr.y, zoom));
                    self.hot = next;
                }
                _ => {}
            }
        }
        if !on {
            self.hot = None;
        }
    }

    fn down(&mut self, x: f64, y: f64, store: &Rc<std::cell::RefCell<Store>>, kinds: &ShapeKinds, zoom: f64) {
        let mut st = store.borrow_mut();
        let (_, problem) = crate::app::draw::edit::active_layer(st.doc(), st.ui().active_layer_id.as_deref());
        if problem.is_some() {
            return;
        }
        if let Some((sn, hs)) = handles_of(&st, kinds, zoom) {
            if let Some(id) = hit(&hs, x, y, zoom) {
                self.gestures += 1;
                self.drag = Some(Drag { id, key: self.gestures, from: sn.from });
                return;
            }
        }
        // Anywhere else: pick the shape under the pointer, to see its repeat.
        let ui = st.ui();
        let Some(d) = active_drawing(st.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("vector")) else { return };
        let d = &*d;
        let shapes = list(d, "shapes").to_vec();
        let idx = HitIndex::new(st.doc(), kinds, &shapes);
        let top = idx.top_at(&shapes, st.doc(), kinds, x, y, GRAB_PX / zoom).and_then(|i| s(&shapes[i], "id").map(String::from));
        let sel = top.map(|id| with_groups(&shapes, &[id])).unwrap_or_default();
        st.set_ui(UiPatch { selection: Some(sel), ..Default::default() });
    }

    /// Takes the handle being dragged to the pointer, snapped.
    fn follow(&mut self, ptr: &fl_pen::stream::ToolPointer, store: &Rc<std::cell::RefCell<Store>>, cmds: &Queue, snap: &SnapSettings, kinds: &ShapeKinds, _zoom: f64) {
        let Some(d) = &self.drag else { return };
        let st = store.borrow();
        let ui = st.ui();
        let cx = SnapCx { kinds: Some(kinds), ..SnapCx::new(st.doc(), ui.frame, &ui.selection, ui.active_layer_id.as_deref(), snap) };
        let (p, show) = snap_pt(&cx, (ptr.x, ptr.y), _zoom, ptr.modifier, false, None);
        self.snapped = show;
        cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::RepeatChange(RepeatEdit::Drag { id: d.id, to: p, from: d.from, steps: ptr.shift, gesture: d.key })));
    }

    /// What the tool draws on the page: where each copy lands, the line or circle that shows the repeat, and the handles to grab.
    pub fn paint(&self, painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> egui::Pos2, zoom: f64, pal: &Palette, store: &Store, kinds: &ShapeKinds) {
        if store.ui().tool != "repeat" {
            return;
        }
        let Some((sn, hs)) = handles_of(store, kinds, zoom) else { return };
        let ink = if pal.mode == crate::app::shell::theme::Mode::Dark { pal.chosen_bg } else { pal.sunny_deep };
        let hot = self.drag.as_ref().map(|d| d.id).or(self.hot);
        let (white, thin, thick) = (egui::Color32::from_white_alpha(180), egui::Stroke::new(1.25, ink), egui::Stroke::new(3.0, egui::Color32::from_white_alpha(180)));
        let line = |a: (f64, f64), b: (f64, f64)| {
            let pts = [to_win(a), to_win(b)];
            painter.extend(egui::Shape::dashed_line(&pts, thick, 6.0, 4.0));
            painter.extend(egui::Shape::dashed_line(&pts, thin, 6.0, 4.0));
        };
        let _ = white;
        match &sn.repeat {
            Repeat::Ring(r) => {
                let rad = ((sn.from.0 - r.cx).powi(2) + (sn.from.1 - r.cy).powi(2)).sqrt();
                if rad > 0.5 {
                    let c = to_win((r.cx, r.cy));
                    painter.circle_stroke(c, (rad * zoom) as f32, egui::Stroke::new(1.25, ink.gamma_multiply(0.7)));
                }
                line((r.cx, r.cy), sn.from);
            }
            Repeat::Mirror(m) => {
                if m.point == Some(true) {
                    line((m.x, m.y), sn.from);
                } else {
                    let (w, h) = (f(store.doc(), "width"), f(store.doc(), "height"));
                    let (a, b) = mirror_line(m, w.hypot(h));
                    line((a.x, a.y), (b.x, b.y));
                }
            }
            Repeat::Grid(_) => {
                if let Some((_, p)) = hs.first() {
                    line(sn.from, *p);
                }
            }
        }
        // A small dot where each copy's middle lands.
        for m in repeat_matrices(&sn.repeat, v(sn.from.0, sn.from.1)).iter().skip(1).take(119) {
            let p = apply(m, sn.from.0, sn.from.1);
            painter.circle_filled(to_win(p), 2.5, ink.gamma_multiply(0.55));
        }
        for (id, p) in &hs {
            let c = to_win(*p);
            let on = hot == Some(*id);
            painter.circle_filled(c, if on { 8.0 } else { 6.5 }, if on { ink } else { egui::Color32::WHITE });
            painter.circle_stroke(c, if on { 8.0 } else { 6.5 }, egui::Stroke::new(2.0, ink));
        }
        // What the last snap landed on.
        for l in &self.snapped.lines {
            let (a, b) = match l.axis {
                Axis::X => (to_win((l.at, -1.0e6)), to_win((l.at, 1.0e6))),
                Axis::Y => (to_win((-1.0e6, l.at)), to_win((1.0e6, l.at))),
            };
            painter.line_segment([a, b], egui::Stroke::new(1.0, pal.rose));
        }
        if let Some(m) = self.snapped.mark {
            painter.circle_stroke(to_win(m), 7.0, egui::Stroke::new(1.5, pal.rose));
        }
    }
}

use std::rc::Rc;

fn hit(hs: &[(HandleId, (f64, f64))], x: f64, y: f64, zoom: f64) -> Option<HandleId> {
    hs.iter().map(|(id, p)| (*id, (p.0 - x).hypot(p.1 - y) * zoom)).filter(|(_, d)| *d <= GRAB_PX + 3.0).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)).map(|(id, _)| id)
}

/// The repeat with one handle taken to a point (`dragRepeat`), as the JSON the shape holds.
pub fn dragged(r: &Value, id: HandleId, to: (f64, f64), from: (f64, f64), steps: bool) -> Value {
    let Some(rep) = clean_repeat(r) else { return r.clone() };
    let out = fl_geom::repeat::drag_repeat(&rep, id, v(to.0, to.1), v(from.0, from.1), steps);
    serde_json::to_value(out).unwrap_or_else(|_| r.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dragging_a_rings_centre_moves_only_the_centre() {
        let r = json!({"kind": "ring", "count": 8, "cx": 50.0, "cy": 50.0});
        let out = dragged(&r, HandleId::Centre, (70.0, 20.0), (10.0, 10.0), false);
        assert_eq!(out["cx"], 70.0);
        assert_eq!(out["cy"], 20.0);
        assert_eq!(out["count"], 8.0);
        assert_eq!(out["kind"], "ring");
    }

    #[test]
    fn dragging_a_grids_step_sets_the_step_from_the_middle() {
        let r = json!({"kind": "grid", "cols": 3, "rows": 2, "dx": 10.0, "dy": 10.0});
        let out = dragged(&r, HandleId::Step, (40.0, 25.0), (10.0, 10.0), false);
        assert_eq!((out["dx"].as_f64(), out["dy"].as_f64()), (Some(30.0), Some(15.0)));
    }

    #[test]
    fn a_mirror_lines_end_turns_it_and_shift_steps_it() {
        let r = json!({"kind": "mirror", "x": 0.0, "y": 0.0});
        let out = dragged(&r, HandleId::End, (100.0, 40.0), (0.0, 0.0), true);
        // 21.8 degrees steps to 30 (a multiple of 15), the line's angle being measured from sideways.
        assert!(out["angle"].as_f64().is_some_and(|a| (a % 15.0).abs() < 1e-9), "{out}");
        let plain = dragged(&r, HandleId::End, (100.0, 40.0), (0.0, 0.0), false);
        assert!(plain["angle"].as_f64().is_some_and(|a| (a % 15.0).abs() > 1e-6), "{plain}");
    }

    #[test]
    fn a_damaged_repeat_is_left_alone() {
        let r = json!({"kind": "swirl"});
        assert_eq!(dragged(&r, HandleId::Centre, (1.0, 1.0), (0.0, 0.0), false), r);
    }
}
