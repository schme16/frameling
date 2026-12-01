//! The Artboard tool [Shift+W] (`src/artboards/tool.ts`): drag on the empty pasteboard to make a new artboard, drag one to move it,
//! drag its edges or corners to resize it, Alt+drag to copy it. Clicking an artboard opens it. Sizes and places snap to whole art
//! pixels on pixel art, and to the edges and middles of the other boards unless the modifier key is held.

use fl_doc::boards::{self, active_artboard, active_id, artboard_at, boxes, BoardBox, NewBoard};
use fl_doc::rig_tool::Ptr;
use serde_json::Value;

use super::Boards;
use crate::app::snap::{add_lines, no_targets, snap_box, snap_point, Rect, SnapLine, SnapTarget, SnapTargets};

type Pt = (f64, f64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
}

impl Handle {
    /// The side that stays put while this one is dragged.
    pub fn opposite(self) -> &'static str {
        match self {
            Handle::N => "s",
            Handle::S => "n",
            Handle::E => "w",
            Handle::W => "e",
            Handle::NE => "sw",
            Handle::NW => "se",
            Handle::SE => "nw",
            Handle::SW => "ne",
        }
    }

    pub fn cursor(self) -> egui::CursorIcon {
        match self {
            Handle::N | Handle::S => egui::CursorIcon::ResizeVertical,
            Handle::E | Handle::W => egui::CursorIcon::ResizeHorizontal,
            Handle::NE | Handle::SW => egui::CursorIcon::ResizeNeSw,
            Handle::NW | Handle::SE => egui::CursorIcon::ResizeNwSe,
        }
    }

    fn has(self, side: char) -> bool {
        let n = format!("{self:?}").to_lowercase();
        n.contains(side)
    }
}

/// Screen points a drag must go before it counts.
const DRAG_PX: f64 = 4.0;

/// How far a snap reaches, in screen points.
const SNAP_PX: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box4 {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl From<&BoardBox> for Box4 {
    fn from(b: &BoardBox) -> Box4 {
        Box4 { x: b.x, y: b.y, w: b.w, h: b.h }
    }
}

#[derive(Clone, Debug)]
enum Drag {
    Move { id: String, start: Pt, from: Pt, key: String },
    Resize { id: String, handle: Handle, start: Pt, bx: Box4, now: Box4 },
    New { start: Pt, now: Pt },
}

#[derive(Default)]
pub struct BoardTool {
    drag: Option<Drag>,
    pub hover: Option<(String, Option<Handle>)>,
    /// The lines that just snapped, on the pasteboard.
    pub lines: Vec<SnapLine>,
    clock: u64,
}

/// The smallest art pixel on the open artboard (1 when there's no pixel art): sizes and moves snap to it.
pub fn art_step(doc: &Value) -> f64 {
    let mut px: f64 = 0.0;
    for l in fl_doc::jv::list(doc, "layers") {
        if matches!(fl_doc::jv::s(l, "kind"), Some("pixel" | "tilemap")) {
            px = px.max(fl_doc::jv::f(l, "pixelSize"));
        }
    }
    if px > 0.0 { px } else { 1.0 }
}

fn snap_to(v: f64, step: f64) -> f64 {
    fl_geom::js::round(v / step) * step
}

fn handle_points(b: &Box4) -> [(Handle, Pt); 8] {
    let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    [
        (Handle::NW, (b.x, b.y)),
        (Handle::N, (cx, b.y)),
        (Handle::NE, (b.x + b.w, b.y)),
        (Handle::E, (b.x + b.w, cy)),
        (Handle::SE, (b.x + b.w, b.y + b.h)),
        (Handle::S, (cx, b.y + b.h)),
        (Handle::SW, (b.x, b.y + b.h)),
        (Handle::W, (b.x, cy)),
    ]
}

/// `hitTest`: what's under a pasteboard point: the open artboard's handle first, then any artboard.
pub fn hit_test(doc: &Value, p: Pt, zoom: f64) -> Option<(String, Option<Handle>)> {
    let r = 7.0 / zoom;
    let open = active_id(doc);
    let act: Box4 = (&boxes(doc).into_iter().find(|b| b.id == open)?).into();
    for (h, at) in handle_points(&act) {
        if (p.0 - at.0).abs() <= r && (p.1 - at.1).abs() <= r {
            return Some((open, Some(h)));
        }
    }
    artboard_at(doc, p.0, p.1).map(|id| (id, None))
}

/// `resizedBox`: the box a resize drag makes: the dragged side follows the pointer, the other stays, never smaller than a step.
pub fn resized_box(b: &Box4, h: Handle, dx: f64, dy: f64, step: f64, pull: &mut dyn FnMut(f64, char) -> Option<f64>) -> Box4 {
    let (mut x0, mut y0, mut x1, mut y1) = (b.x, b.y, b.x + b.w, b.y + b.h);
    let mut at = |v: f64, axis: char| pull(v, axis).unwrap_or_else(|| snap_to(v, step));
    if h.has('w') {
        x0 = (x1 - step).min(at(b.x + dx, 'x'));
    }
    if h.has('e') {
        x1 = (x0 + step).max(at(b.x + b.w + dx, 'x'));
    }
    if h.has('n') {
        y0 = (y1 - step).min(at(b.y + dy, 'y'));
    }
    if h.has('s') {
        y1 = (y0 + step).max(at(b.y + b.h + dy, 'y'));
    }
    Box4 { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

fn targets(doc: &Value, id: Option<&str>, bypass: bool) -> Option<SnapTargets> {
    let others: Vec<BoardBox> = boxes(doc).into_iter().filter(|b| Some(b.id.as_str()) != id).collect();
    if bypass || others.is_empty() {
        return None;
    }
    let mut t = no_targets();
    for b in &others {
        add_lines(&mut t, SnapTarget::Artboards, &[b.x, b.x + b.w / 2.0, b.x + b.w], &[b.y, b.y + b.h / 2.0, b.y + b.h]);
    }
    Some(t)
}

impl BoardTool {
    /// A pointer position on the pasteboard (the tool gets them in the open artboard's own space).
    fn on_board(doc: &Value, p: &Ptr) -> Pt {
        let a = active_artboard(doc);
        (p.x + fl_doc::jv::f(&a, "x"), p.y + fl_doc::jv::f(&a, "y"))
    }

    pub fn down(&mut self, p: &Ptr, b: &Boards, zoom: f64) {
        let doc = b.store.borrow().doc().clone();
        if !fl_doc::jv::list(&doc, "editing").is_empty() {
            return;
        }
        let at = Self::on_board(&doc, p);
        let Some((id, handle)) = hit_test(&doc, at, zoom) else {
            let q = targets(&doc, None, p.modifier).map_or(at, |t| snap_point(at, &t, SNAP_PX / zoom).0);
            self.drag = Some(Drag::New { start: q, now: q });
            return;
        };
        if let Some(h) = handle {
            let bx: Box4 = (&boxes(&doc).into_iter().find(|x| x.id == id).unwrap()).into();
            self.drag = Some(Drag::Resize { id, handle: h, start: at, bx, now: bx });
            return;
        }
        let mut id = id;
        if p.alt {
            id = b.with(|o| o.duplicate(Some(&id))).unwrap_or(id);
        }
        if id != active_id(b.store.borrow().doc()) {
            b.with(|o| o.go_to(&id));
        }
        let doc = b.store.borrow().doc().clone();
        let bx = boxes(&doc).into_iter().find(|x| x.id == id).unwrap();
        self.clock += 1;
        self.drag = Some(Drag::Move { key: format!("ab-move-{id}-{}", self.clock), id, start: at, from: (bx.x, bx.y) });
    }

    pub fn moved(&mut self, p: &Ptr, b: &Boards, zoom: f64) {
        let Some(drag) = self.drag.clone() else { return };
        let doc = b.store.borrow().doc().clone();
        let at = Self::on_board(&doc, p);
        let step = art_step(&doc);
        let tol = SNAP_PX / zoom;
        let t = targets(&doc, if let Drag::New { .. } = drag { None } else { drag_id(&drag) }, p.modifier);
        if t.is_none() {
            self.lines.clear();
        }
        match drag {
            Drag::New { start, .. } => {
                let now = match &t {
                    Some(t) => {
                        let (q, lines) = snap_point(at, t, tol);
                        self.lines = lines;
                        q
                    }
                    None => at,
                };
                self.drag = Some(Drag::New { start, now });
            }
            Drag::Resize { id, handle, start, bx, .. } => {
                let mut lines: Vec<SnapLine> = Vec::new();
                let mut pull = |v: f64, axis: char| -> Option<f64> {
                    let t = t.as_ref()?;
                    let list = if axis == 'x' { &t.x } else { &t.y };
                    let hit = list.iter().copied().filter(|l| (l - v).abs() <= tol).min_by(|a, c| (a - v).abs().partial_cmp(&(c - v).abs()).unwrap());
                    if let Some(h) = hit {
                        lines.push(SnapLine { axis: if axis == 'x' { crate::app::snap::Axis::X } else { crate::app::snap::Axis::Y }, at: h, kind: Some(SnapTarget::Artboards) });
                    }
                    hit
                };
                let now = resized_box(&bx, handle, at.0 - start.0, at.1 - start.1, step, &mut pull);
                if t.is_some() {
                    self.lines = lines;
                }
                self.drag = Some(Drag::Resize { id, handle, start, bx, now });
            }
            Drag::Move { id, start, from, key } => {
                let (mut dx, mut dy) = (at.0 - start.0, at.1 - start.1);
                if dx.hypot(dy) * zoom < DRAG_PX {
                    return;
                }
                if p.shift {
                    if dx.abs() > dy.abs() {
                        dy = 0.0;
                    } else {
                        dx = 0.0;
                    }
                }
                // Its edges and middle pull onto the other artboards' (when that is on), else it keeps to whole art pixels.
                let here = boxes(&doc).into_iter().find(|x| x.id == id);
                let s = match (&t, &here) {
                    (Some(t), Some(h)) => Some(snap_box(&Rect { x: from.0, y: from.1, w: h.w, h: h.h }, dx, dy, t, tol)),
                    _ => None,
                };
                let hit_x = s.as_ref().is_some_and(|s| s.2.iter().any(|l| l.axis == crate::app::snap::Axis::X));
                let hit_y = s.as_ref().is_some_and(|s| s.2.iter().any(|l| l.axis == crate::app::snap::Axis::Y));
                let nx = if hit_x { from.0 + s.as_ref().unwrap().0 } else { snap_to(from.0 + dx, step) };
                let ny = if hit_y { from.1 + s.as_ref().unwrap().1 } else { snap_to(from.1 + dy, step) };
                b.with(|o| o.move_to(&id, nx, ny, Some(key.clone())));
                if t.is_some() {
                    self.lines = s.map(|s| s.2).unwrap_or_default();
                }
            }
        }
    }

    pub fn up(&mut self, p: &Ptr, b: &Boards, zoom: f64) {
        let Some(d) = self.drag.take() else { return };
        let doc = b.store.borrow().doc().clone();
        let step = art_step(&doc);
        self.lines.clear();
        match d {
            Drag::New { start, .. } => {
                let q = Self::on_board(&doc, p);
                let q = targets(&doc, None, p.modifier).map_or(q, |t| snap_point(q, &t, SNAP_PX / zoom).0);
                let (x0, y0) = (snap_to(start.0.min(q.0), step), snap_to(start.1.min(q.1), step));
                let (w, h) = (snap_to((q.0 - start.0).abs(), step), snap_to((q.1 - start.1).abs(), step));
                if w.min(h) * zoom < DRAG_PX * 2.0 || w < step || h < step {
                    return;
                }
                b.with(|o| o.new_artboard(&NewBoard { x: Some(x0), y: Some(y0), width: Some(w), height: Some(h), ..Default::default() }, true));
                b.reveal();
            }
            Drag::Resize { id, handle, bx, now, .. } => {
                if now == bx {
                    return;
                }
                let kinds = &b.kinds;
                if b.with(|o| o.resize(&id, now.w, now.h, handle.opposite(), Some((now.x, now.y)), kinds)).is_none() {
                    b.say("This artboard has pixel art, and resizing those comes with the pixel work. Its size is the same for now.");
                }
            }
            Drag::Move { .. } => {}
        }
    }

    pub fn hover_to(&mut self, p: &Ptr, b: &Boards, zoom: f64) {
        let st = b.store.borrow();
        let doc = st.doc();
        if !fl_doc::jv::list(doc, "editing").is_empty() {
            return;
        }
        self.hover = hit_test(doc, Self::on_board(doc, p), zoom);
    }

    pub fn cancel(&mut self) {
        self.drag = None;
        self.lines.clear();
    }

    /// What a drag will make, on the pasteboard: a new board or a resized one.
    pub fn ghost(&self) -> Option<Box4> {
        match &self.drag {
            Some(Drag::Resize { now, .. }) => Some(*now),
            Some(Drag::New { start, now }) => Some(Box4 { x: start.0.min(now.0), y: start.1.min(now.1), w: (start.0 - now.0).abs(), h: (start.1 - now.1).abs() }),
            _ => None,
        }
    }

    pub fn cursor(&self) -> egui::CursorIcon {
        match &self.hover {
            Some((_, Some(h))) => h.cursor(),
            Some(_) => egui::CursorIcon::Move,
            None => egui::CursorIcon::Crosshair,
        }
    }
}

fn drag_id(d: &Drag) -> Option<&str> {
    match d {
        Drag::Move { id, .. } | Drag::Resize { id, .. } => Some(id),
        Drag::New { .. } => None,
    }
}

#[allow(dead_code)]
fn _unused() {
    let _ = boards::FIRST_ID;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resize_moves_only_the_dragged_side_and_keeps_to_the_step() {
        let b = Box4 { x: 0.0, y: 0.0, w: 100.0, h: 80.0 };
        let mut none = |_: f64, _: char| None;
        let r = resized_box(&b, Handle::SE, 13.0, 9.0, 4.0, &mut none);
        assert_eq!((r.x, r.y, r.w, r.h), (0.0, 0.0, 112.0, 88.0));
        let r = resized_box(&b, Handle::W, 200.0, 0.0, 4.0, &mut none);
        assert_eq!((r.x, r.w), (96.0, 4.0));
        let mut pull = |v: f64, axis: char| (axis == 'x' && (v - 120.0).abs() < 8.0).then_some(120.0);
        let r = resized_box(&b, Handle::E, 15.0, 0.0, 1.0, &mut pull);
        assert_eq!(r.w, 120.0);
    }

    #[test]
    fn the_open_boards_handles_come_before_any_board() {
        let doc = serde_json::json!({"width": 100, "height": 100, "layers": [], "artboards": [{"id": "a", "name": "A", "x": 0, "y": 0}, {"id": "b", "name": "B", "x": 200, "y": 0, "content": {"width": 100, "height": 100}}], "activeArtboard": "a"});
        assert_eq!(hit_test(&doc, (100.0, 50.0), 1.0), Some(("a".into(), Some(Handle::E))));
        assert_eq!(hit_test(&doc, (250.0, 50.0), 1.0), Some(("b".into(), None)));
        assert_eq!(hit_test(&doc, (150.0, 50.0), 1.0), None);
    }
}
