//! The Width tool (`src/tools/width.ts`): grab a line anywhere along it and drag its edge to make it fatter or thinner right there. It edits
//! the line's width stops (the ones Line style's "Fat in the middle" and the rest set), so a preset is a starting point and the tool
//! finishes the job by hand. Works on lines and outlines from the Pen, Line and shape tools. Alt+click a stop takes it away; Shift+drag
//! slides it along the line.

use super::ui::{self, ToWin, GRAB_PX};
use crate::app::draw::hit::HitIndex;
use crate::app::draw::pending::Then;
use crate::app::draw::{active_drawing, Cx, Draw};
use eframe::egui::{self, Color32, Stroke};
use fl_doc::jv::{list, s};
use fl_doc::store::{Store, UiPatch};
use fl_format::types::{SubPath, WidthStop};
use fl_geom::bezier::V;
use fl_geom::line_style::{clean_widths, width_at};
use fl_geom::width_edit::{add_stop_here, grab_offset, move_stop, nearest_spot, remove_stop, spot_at, stop_handles, width_from_drag, Spot};
use fl_pen::stream::ToolPointer;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Width,
    Slide,
}

pub(super) struct Drag {
    index: usize,
    key: String,
    mode: Mode,
    spot: Spot,
    grab: f64,
}

#[derive(Default)]
pub struct Width {
    pub(super) target: Option<String>,
    sub: usize,
    pub(super) picked: Option<usize>,
    drag: Option<Drag>,
    count: u64,
}

impl Width {
    pub fn pressed(&self) -> bool {
        self.drag.is_some()
    }
}

/// A path with an outline that has some width (a line or an outline from the Pen, Line and shape tools).
fn inked(v: &Value) -> bool {
    s(v, "type") == Some("path") && v.get("stroke").is_some_and(|st| st.get("width").and_then(Value::as_f64).is_some_and(|w| w > 0.0))
}

fn stops_of(t: &Value) -> Option<Vec<WidthStop>> {
    let w: Option<Vec<WidthStop>> = t.get("stroke")?.get("widths").and_then(|w| serde_json::from_value(w.clone()).ok());
    clean_widths(w.as_deref())
}

fn line_width(t: &Value) -> f64 {
    t.get("stroke").and_then(|st| st.get("width")).and_then(Value::as_f64).unwrap_or(1.0)
}

fn sub_of(t: &Value, sub: usize) -> Option<SubPath> {
    let p = list(t, "paths");
    serde_json::from_value(p.get(sub).or_else(|| p.first())?.clone()).ok()
}

fn raw_stops(t: &Value) -> Option<Vec<WidthStop>> {
    t.get("stroke")?.get("widths").and_then(|w| serde_json::from_value(w.clone()).ok())
}

impl Width {
    fn target_shape(&self, store: &Store) -> Option<Value> {
        let ui = store.ui();
        let d = active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("vector"))?;
        let d = &*d;
        let shapes = list(d, "shapes");
        if let Some(x) = self.target.as_deref().and_then(|id| shapes.iter().find(|x| s(x, "id") == Some(id))).filter(|x| inked(x)) {
            return Some(x.clone());
        }
        shapes.iter().find(|x| ui.selection.iter().any(|i| s(x, "id") == Some(i.as_str())) && inked(x)).cloned()
    }
}

impl Draw {
    /// Writes new width stops on the target (None = an even line), one undo step per gesture (`key`).
    fn width_write(&mut self, cx: &mut Cx, stops: Option<Vec<WidthStop>>, label: &str, key: Option<&str>) {
        let Some(t) = self.gest.width.target_shape(cx.store) else { return };
        let id = s(&t, "id").unwrap_or("").to_string();
        let v = stops.map(|st| crate::app::draw::stroke::norm(serde_json::to_value(st).expect("stops are JSON")));
        self.change_with(cx, label, key, Then::Nothing, move |shapes| {
            let Some(sh) = shapes.iter_mut().find(|x| s(x, "id") == Some(id.as_str())) else { return };
            let Some(st) = sh.get_mut("stroke").and_then(Value::as_object_mut) else { return };
            match v {
                Some(v) => {
                    st.insert("widths".into(), v);
                }
                None => {
                    st.remove("widths");
                }
            }
        });
    }

    /// The stop under the pointer, if any.
    fn width_hit_stop(&self, t: &Value, p: (f64, f64), zoom: f64) -> Option<usize> {
        let sp = sub_of(t, self.gest.width.sub)?;
        let tol = GRAB_PX / zoom;
        let (mut best, mut bd) = (None, tol);
        for h in stop_handles(&sp, raw_stops(t).as_deref(), line_width(t)) {
            for q in [h.left, h.right, h.centre] {
                let d = (q.x - p.0).hypot(q.y - p.1);
                if d <= bd {
                    bd = d;
                    best = Some(h.index);
                }
            }
        }
        best
    }

    /// The nearest place on the target's lines, if the pointer is on the line or close to its edge.
    fn width_hit_line(&self, t: &Value, p: (f64, f64), zoom: f64) -> Option<(Spot, f64, usize)> {
        let mut best: Option<(Spot, f64, usize)> = None;
        for (i, pa) in list(t, "paths").iter().enumerate() {
            let Ok(sp) = serde_json::from_value::<SubPath>(pa.clone()) else { continue };
            if let Some((spot, dist)) = nearest_spot(&sp, V { x: p.0, y: p.1 }) {
                if best.as_ref().is_none_or(|b| dist < b.1) {
                    best = Some((spot, dist, i));
                }
            }
        }
        let b = best?;
        let half = width_at(raw_stops(t).as_deref().and_then(|s| clean_widths(Some(s))).as_deref(), b.0.t) * line_width(t) / 2.0;
        (b.1 <= half + GRAB_PX / zoom).then_some(b)
    }

    pub(super) fn width_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if !self.gest_can_edit(cx.store, "The Width tool") {
            return;
        }
        self.gest.width.count += 1;
        let key = format!("width-{}", self.gest.width.count);
        if let Some(t) = self.gest.width.target_shape(cx.store) {
            let stops = stops_of(&t);
            // A point already on the line: grab it (Alt+click takes it away; Shift+drag slides it along).
            if let (Some(hit), Some(st)) = (self.width_hit_stop(&t, (e.x, e.y), cx.zoom), stops.as_ref()) {
                self.gest.width.target = s(&t, "id").map(String::from);
                if e.alt {
                    self.gest.width.picked = None;
                    self.width_write(cx, remove_stop(st, hit as i64), "Take away a width point", None);
                    self.live_changed = true;
                    return;
                }
                self.gest.width.picked = Some(hit);
                if let Some(spot) = sub_of(&t, self.gest.width.sub).and_then(|sp| spot_at(&sp, st[hit].at)) {
                    let grab = grab_offset(&spot, V { x: e.x, y: e.y }, st[hit].w, line_width(&t));
                    self.gest.width.drag = Some(Drag { index: hit, key, mode: if e.shift { Mode::Slide } else { Mode::Width }, spot, grab });
                    self.live_changed = true;
                    return;
                }
            }
            // Somewhere along the line: put a point there that leaves it looking the same, then drag it.
            if let Some((on, _, sub)) = self.width_hit_line(&t, (e.x, e.y), cx.zoom) {
                self.gest.width.target = s(&t, "id").map(String::from);
                self.gest.width.sub = sub;
                let (added, index) = add_stop_here(raw_stops(&t).as_deref(), on.t);
                let index = index.unwrap_or(0);
                self.width_write(cx, Some(added.clone()), "Change the line width", Some(&key));
                self.gest.width.picked = Some(index);
                let spot = sub_of(&t, sub).and_then(|sp| spot_at(&sp, on.t)).unwrap_or(on);
                let grab = grab_offset(&spot, V { x: e.x, y: e.y }, added.get(index).map_or(1.0, |a| a.w), line_width(&t));
                self.gest.width.drag = Some(Drag { index, key, mode: Mode::Width, spot, grab });
                self.live_changed = true;
                return;
            }
        }
        // Not on the line being shaped: pick up whichever line is under the pointer.
        let (doc, ui) = (cx.store.doc(), cx.store.ui());
        let shapes: Vec<Value> = active_drawing(doc, ui.active_layer_id.as_deref(), ui.frame).as_deref().filter(|d| s(d, "kind") == Some("vector")).map(|d| list(d, "shapes").to_vec()).unwrap_or_default();
        let under = HitIndex::new(doc, &self.kinds, &shapes).top_at(&shapes, doc, &self.kinds, e.x, e.y, 4.0 / cx.zoom).map(|i| shapes[i].clone());
        match under {
            Some(u) if inked(&u) => {
                let id = s(&u, "id").unwrap_or("").to_string();
                self.gest.width.target = Some(id.clone());
                self.gest.width.sub = 0;
                self.gest.width.picked = None;
                cx.store.set_ui(UiPatch { selection: Some(vec![id]), ..Default::default() });
            }
            other => {
                if let Some(u) = other {
                    self.hints.push(if s(&u, "type") == Some("stroke") {
                        "Brush lines take their width from the pen\u{2019}s pressure. To shape the width by hand, draw the line with the Pen or the Line tool.".into()
                    } else {
                        "That one has no outline to make fat or thin. The Width tool works on lines and outlines.".to_string()
                    });
                }
                self.gest.width.target = None;
                self.gest.width.picked = None;
            }
        }
        self.live_changed = true;
    }

    pub(super) fn width_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(d) = self.gest.width.drag.as_ref() else { return };
        let (index, key, mode, spot, grab) = (d.index, d.key.clone(), d.mode, d.spot, d.grab);
        let Some(t) = self.gest.width.target_shape(cx.store) else { return };
        let Some(stops) = stops_of(&t) else { return };
        let Some(cur) = stops.get(index) else { return };
        let p = V { x: e.x, y: e.y };
        if mode == Mode::Slide {
            if let Some((n, _)) = sub_of(&t, self.gest.width.sub).and_then(|sp| nearest_spot(&sp, p)) {
                self.width_write(cx, Some(move_stop(&stops, index as i64, cur.w, Some(n.t))), "Slide a width point", Some(&key));
            }
        } else {
            let w = width_from_drag(&spot, p, grab, line_width(&t));
            self.width_write(cx, Some(move_stop(&stops, index as i64, w, None)), "Change the line width", Some(&key));
        }
        self.live_changed = true;
    }

    pub(super) fn width_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if self.gest.width.drag.is_some() {
            self.width_move(e, cx);
        }
        self.gest.width.drag = None;
        self.live_changed = true;
    }

    pub(super) fn width_cancel(&mut self) {
        self.gest.width.drag = None;
    }

    /// Delete or Backspace with a stop chosen takes it away; false when there is none (the keys mean the selection's).
    pub fn width_key_delete(&mut self, cx: &mut Cx) -> bool {
        if super::Kind::of(&cx.store.ui().tool) != Some(super::Kind::Width) {
            return false;
        }
        let Some(t) = self.gest.width.target_shape(cx.store) else { return false };
        let (Some(st), Some(p)) = (stops_of(&t), self.gest.width.picked) else { return false };
        if p >= st.len() {
            return false;
        }
        self.width_write(cx, remove_stop(&st, p as i64), "Take away a width point", None);
        self.gest.width.picked = None;
        self.live_changed = true;
        true
    }

    /// The options' Delete point: the chosen stop goes, whatever tool is in hand.
    pub fn width_key_delete_now(&mut self, cx: &mut Cx) -> bool {
        let Some(t) = self.gest.width.target_shape(cx.store) else { return false };
        let (Some(st), Some(p)) = (stops_of(&t), self.gest.width.picked) else { return false };
        if p >= st.len() {
            return false;
        }
        self.width_write(cx, remove_stop(&st, p as i64), "Take away a width point", None);
        self.gest.width.picked = None;
        self.live_changed = true;
        true
    }

    pub fn width_key_escape(&mut self, cx: &mut Cx) -> bool {
        if super::Kind::of(&cx.store.ui().tool) != Some(super::Kind::Width) || self.gest.width.target_shape(cx.store).is_none() {
            return false;
        }
        if self.gest.width.picked.take().is_none() {
            self.gest.width.target = None;
            cx.store.set_ui(UiPatch { selection: Some(Vec::new()), ..Default::default() });
        }
        self.live_changed = true;
        true
    }

    /// "Back to the same width all the way along" on the line being shaped (the options' button).
    pub fn width_make_even(&mut self, cx: &mut Cx) {
        if self.gest.width.target_shape(cx.store).is_none() {
            return;
        }
        self.width_write(cx, None, "Make the line the same width all the way", None);
        self.gest.width.picked = None;
        self.live_changed = true;
    }

    pub(super) fn width_left(&mut self) {
        self.gest.width = Width::default();
    }

    /// For the options panel: the stops the line has, and whether one is chosen.
    pub fn width_state(&self, store: &Store) -> Option<(usize, bool)> {
        let t = self.gest.width.target_shape(store)?;
        Some((stops_of(&t).map_or(0, |s| s.len()), self.gest.width.picked.is_some()))
    }

    pub(super) fn width_paint(&self, painter: &egui::Painter, to: ToWin, store: &Store, ink: Color32) {
        let Some(t) = self.gest.width.target_shape(store) else { return };
        let Some(sp) = sub_of(&t, self.gest.width.sub) else { return };
        for h in stop_handles(&sp, raw_stops(&t).as_deref(), line_width(&t)) {
            painter.line_segment([to((h.left.x, h.left.y)), to((h.right.x, h.right.y))], Stroke::new(1.25, ink));
            let on = self.gest.width.picked == Some(h.index);
            ui::point(painter, to, (h.left.x, h.left.y), ink, on, false, false);
            ui::point(painter, to, (h.right.x, h.right.y), ink, on, false, false);
        }
    }
}
