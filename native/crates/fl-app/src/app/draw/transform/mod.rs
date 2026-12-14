//! Transform [Q] (`src/transform/tool.ts`): a box round what is selected, with handles to move, turn, stretch, squash and slant it, on shapes,
//! symbols and selected pixels alike.
//!
//! - Drag the middle to move. Drag a corner to stretch (Shift keeps the proportions, Alt works from the pivot).
//! - Drag the middle of a side to squash one way. Hold Ctrl (Cmd) as you drag it to slant instead.
//! - Drag the round knob to turn (Shift snaps to 15 degrees). Drag the little cross to move the pivot it turns round.
//! - Enter, or clicking away, applies it. Escape puts it all back. The whole session is one undo step.
//!
//! The maths is in `maths.rs`, the preview and landing in `session.rs`, the box on screen in `paint.rs`, the commands in `cmds.rs`. The document is not
//! touched until you apply.

pub mod cmds;
pub mod maths;
pub mod paint;
pub mod session;
#[cfg(test)]
mod tests;

use super::edit::active_layer;
use super::select::{vector_drawing, Cursor, HIT_TOL};
use super::{Cx, Draw};
use fl_doc::jv::{list, s};
use fl_doc::store::UiPatch;
use fl_pen::stream::ToolPointer;
use maths::{angle_from_pivot, corners, hit_box, move_box, move_pivot, skew_box, stretch_box, turn_box, BoxHit, Frame, Handle, Pt};

pub use cmds::{register, Info, PutBackFirst, XCmd};
pub use session::Xform;

/// A drag shorter than this (screen pixels) is still a click.
const DRAG_PX: f64 = 3.0;

/// The choice for which key turns a side's drag into a slant.
pub const SKEW_CHOICE: &str = "transform.skewKey";
/// The choice for how turned pixels are picked again.
pub const RESAMPLE_CHOICE: &str = "transform.resample";

/// One press on the box.
pub(super) struct Drag {
    hit: BoxHit,
    f0: Frame,
    start: Pt,
    start_angle: f64,
    moved: bool,
}

/// What the tool says when it can't work here, and what applying said when it couldn't be exact.
pub const PICK_LAYER: &str = "Transform works on vector and pixel layers. Pick one in the timeline first.";
pub const PICK_PIXELS: &str = "Select some pixels first (the Select tool), then transform them.";
pub const PICK_SHAPE: &str = "Click a shape to transform it. To pick several, use Select first, or hold Shift and click each.";
pub const NOT_EXACT: &str = "Pixels were picked again to fit, so this is not exactly what you had. Ctrl+Z puts them back.";
pub const PUT_BACK: &str = "Put back as it was.";

impl Draw {
    fn xf_skew_key_is_shift(&self, cx: &Cx) -> bool {
        cx.choices.current_choice(SKEW_CHOICE).as_deref() == Some("shift")
    }

    /// Whether the keys held ask for a slant when dragging an edge.
    fn xf_wants_skew(&self, e: &ToolPointer, cx: &Cx) -> bool {
        if self.xf_skew_key_is_shift(cx) {
            e.shift
        } else {
            e.modifier
        }
    }

    pub(in crate::app::draw) fn xf_pressed(&self) -> bool {
        self.xf.drag.is_some()
    }

    /// Applies what is open (a click away, Enter, another tool).
    pub(super) fn xf_land(&mut self, cx: &mut Cx) -> bool {
        self.xf.says = false;
        let r = self.xf_commit(cx);
        if r.lossy {
            self.hints.push(NOT_EXACT.into());
        }
        r.ok
    }

    pub(super) fn xf_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.xf.says = false;
        self.xf.drag = None;
        let (li, _) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        let kind = li.and_then(|i| s(&list(cx.store.doc(), "layers")[i], "kind").map(String::from));
        let Some(kind) = kind.filter(|k| k == "vector" || k == "pixel") else {
            self.hints.push(PICK_LAYER.into());
            return;
        };
        let f = self.xf_current_frame(cx.store);
        let hit = f.and_then(|f| hit_box(&f, e.x, e.y, cx.zoom));
        if let (Some(_), Some(hit)) = (f, hit) {
            if let Some(why) = self.xf_why_not(cx.store) {
                self.hints.push(why);
                return;
            }
            let Some(f0) = self.xf_begin(cx) else { return };
            let start_angle = if hit == BoxHit::Rotate { angle_from_pivot(&f0, (e.x, e.y)) } else { 0.0 };
            self.xf.drag = Some(Drag { hit, f0, start: (e.x, e.y), start_angle, moved: false });
            return;
        }
        // Away from the box: what is open lands first, then the click works as it does anywhere.
        if self.xf_dirty() {
            self.xf_land(cx);
        } else {
            self.xf_cancel();
        }
        self.live_changed = true;
        if kind == "pixel" {
            if !e.shift {
                self.set_pixel_selection(None, cx);
            }
            if f.is_none() {
                self.hints.push(PICK_PIXELS.into());
            }
            return;
        }
        let Some(d) = vector_drawing(cx.store).map(|d| d.into_owned()) else { return };
        let hit_shape = self.top_hit(cx.store, &d, e.x, e.y, HIT_TOL / cx.zoom);
        let Some(hi) = hit_shape else {
            if !e.shift {
                super::select::set_selection(cx.store, Vec::new());
            }
            if f.is_none() {
                self.hints.push(PICK_SHAPE.into());
            }
            return;
        };
        let shapes = list(&d, "shapes");
        let hid = s(&shapes[hi], "id").unwrap_or("").to_string();
        let mut ids: Vec<String> = if e.shift { cx.store.ui().selection.clone() } else { Vec::new() };
        let family = super::pick::with_groups(shapes, std::slice::from_ref(&hid));
        let had = ids.contains(&hid);
        for id in family {
            if e.shift && had {
                ids.retain(|x| *x != id);
            } else if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let ordered: Vec<String> = shapes.iter().filter_map(|v| s(v, "id")).filter(|id| ids.iter().any(|x| x == id)).map(String::from).collect();
        cx.store.set_ui(UiPatch { selection: Some(ordered), ..Default::default() });
        // A click on a shape also picks it up, so one press moves it.
        if !(e.shift && had) {
            if let Some(f0) = self.xf_begin(cx) {
                self.xf.drag = Some(Drag { hit: BoxHit::Move, f0, start: (e.x, e.y), start_angle: 0.0, moved: false });
            }
        }
    }

    pub(super) fn xf_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(d) = self.xf.drag.as_mut() else { return };
        if self.xf.s.is_none() {
            return;
        }
        if !d.moved {
            if (e.x - d.start.0).hypot(e.y - d.start.1) * cx.zoom < DRAG_PX {
                return;
            }
            d.moved = true;
        }
        let (hit, f0, start, start_angle) = (d.hit, d.f0, d.start, d.start_angle);
        let cur = self.xf.s.as_ref().expect("checked").f;
        let pixel = self.xf.s.as_ref().is_some_and(|s| s.is_pixel());
        let size = self.xf.s.as_ref().map_or(1.0, |s| s.pixel_size());
        let skewing = self.xf_wants_skew(e, cx);
        let shift_key = self.xf_skew_key_is_shift(cx);
        match hit {
            BoxHit::Move => {
                let (mut dx, mut dy) = (e.x - start.0, e.y - start.1);
                if e.shift {
                    if dx.abs() > dy.abs() {
                        dy = 0.0;
                    } else {
                        dx = 0.0;
                    }
                }
                if pixel {
                    // Pixels move by whole pixels of the art, so a move never picks them again.
                    dx = js_round(dx / size) * size;
                    dy = js_round(dy / size) * size;
                } else {
                    let (lock_x, lock_y) = (e.shift && dx == 0.0, e.shift && dy == 0.0);
                    let q = corners(&f0);
                    let (x0, x1) = q.iter().fold((f64::MAX, f64::MIN), |(a, z), p| (a.min(p.0), z.max(p.0)));
                    let (y0, y1) = q.iter().fold((f64::MAX, f64::MIN), |(a, z), p| (a.min(p.1), z.max(p.1)));
                    let bounds = fl_doc::shape_kinds::ShapeBox { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
                    let sc = self.snap_cx(cx.store);
                    let ((sdx, sdy), _) = crate::app::snap::snap_move(&sc, Some(bounds), dx, dy, cx.zoom, e.modifier);
                    dx = if lock_x { 0.0 } else { sdx };
                    dy = if lock_y { 0.0 } else { sdy };
                }
                self.xf_set_frame(move_box(&f0, dx, dy), cur.pivot, Some("Move"));
            }
            BoxHit::Rotate => self.xf_set_frame(turn_box(&f0, start_angle, (e.x, e.y), e.shift), cur.pivot, Some("Turn")),
            BoxHit::Pivot => {
                let p = move_pivot(&f0, (e.x, e.y), cx.zoom, !e.alt);
                self.xf_set_frame(cur.m, p, None);
            }
            h => {
                let Some(handle) = h.handle() else { return };
                let edge = !handle.is_corner();
                if edge && skewing {
                    let snap = !shift_key && e.shift;
                    self.xf_set_frame(skew_box(&f0, handle, start, (e.x, e.y), e.alt, snap), cur.pivot, Some("Slant"));
                } else {
                    // Corners and sides pull on guides and the page, like Select does.
                    let p = if pixel {
                        (e.x, e.y)
                    } else {
                        let sc = self.snap_cx(cx.store);
                        crate::app::snap::snap_pt(&sc, (e.x, e.y), cx.zoom, e.modifier, true, None).0
                    };
                    let shift = if edge && shift_key { false } else { e.shift };
                    self.xf_set_frame(stretch_box(&f0, handle, p, shift, e.alt), cur.pivot, Some("Resize"));
                }
            }
        }
    }

    pub(super) fn xf_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let drag = self.xf.drag.as_ref().map(|d| (d.moved, d.hit));
        match drag {
            Some((false, hit)) if self.xf.s.is_some() && !self.xf_dirty() => {
                // A click that went nowhere: nothing was changed, so nothing stays open.
                if hit != BoxHit::Pivot {
                    self.xf_cancel();
                }
            }
            Some((true, _)) => self.xf_move(e, cx),
            _ => {}
        }
        self.xf.drag = None;
        self.live_changed = true;
    }

    pub(super) fn xf_cancel_drag(&mut self) {
        self.xf.drag = None;
        self.xf_cancel();
        self.live_changed = true;
    }

    /// The arrow keys nudge the box (a pixel, ten with Shift; on pixels, a whole art pixel), so a nudge joins the session. False when the keys
    /// are not this tool's to take.
    pub(super) fn xf_nudge(&mut self, dx: f64, dy: f64, cx: &mut Cx) -> bool {
        if self.xf_why_not(cx.store).is_some() {
            return false;
        }
        let Some(f) = self.xf_begin(cx) else { return false };
        let size = self.xf.s.as_ref().map_or(1.0, |s| s.pixel_size());
        self.xf_set_frame(move_box(&f, dx * size, dy * size), f.pivot, Some("Move"));
        true
    }

    /// Enter applies when something is open. False when it was not this tool's to take.
    pub(super) fn xf_enter(&mut self, cx: &mut Cx) -> bool {
        if !self.xf_dirty() {
            return false;
        }
        self.xf_land(cx);
        true
    }

    /// Escape puts everything back when something is open.
    pub(super) fn xf_escape(&mut self) -> bool {
        if !self.xf_dirty() {
            return false;
        }
        self.xf_cancel();
        self.hints.push(PUT_BACK.into());
        true
    }

    /// The pointer over the canvas with nothing pressed: which arrow it gets.
    pub(super) fn xf_hover(&mut self, e: &ToolPointer, cx: &mut Cx) -> Cursor {
        let Some(f) = self.xf_current_frame(cx.store) else {
            let on = vector_drawing(cx.store).map(|d| d.into_owned()).and_then(|d| self.top_hit(cx.store, &d, e.x, e.y, HIT_TOL / cx.zoom)).is_some();
            return if on { Cursor::Move } else { Cursor::Default };
        };
        match hit_box(&f, e.x, e.y, cx.zoom) {
            None => Cursor::Default,
            Some(BoxHit::Rotate) => Cursor::Grab,
            Some(BoxHit::Pivot) => Cursor::Crosshair,
            Some(BoxHit::Move) => Cursor::Move,
            Some(h) => {
                let skewing = h.handle().is_some_and(|x| !x.is_corner()) && self.xf_wants_skew(e, cx);
                arrow_for(&f, h.handle().expect("a handle"), skewing)
            }
        }
    }
}

/// `Math.round`: halves go up.
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// Which two-headed arrow a handle gets, from the way it points on screen (a turned box turns its arrows).
pub fn arrow_for(f: &Frame, h: Handle, skewing: bool) -> Cursor {
    let r = &f.r0;
    let centre = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let c = fl_geom::matrix::apply(&f.m, centre.0, centre.1);
    let at = match h {
        Handle::Nw => (r.x, r.y),
        Handle::N => (r.x + r.w / 2.0, r.y),
        Handle::Ne => (r.x + r.w, r.y),
        Handle::E => (r.x + r.w, r.y + r.h / 2.0),
        Handle::Se => (r.x + r.w, r.y + r.h),
        Handle::S => (r.x + r.w / 2.0, r.y + r.h),
        Handle::Sw => (r.x, r.y + r.h),
        Handle::W => (r.x, r.y + r.h / 2.0),
    };
    let p = fl_geom::matrix::apply(&f.m, at.0, at.1);
    let mut a = (p.1 - c.1).atan2(p.0 - c.0);
    // A slant moves along the side, so its arrow points that way, a quarter turn from the squash arrow.
    if skewing {
        a += std::f64::consts::FRAC_PI_2;
    }
    let deg = (a.to_degrees() + 360.0).rem_euclid(180.0);
    if !(22.5..157.5).contains(&deg) {
        Cursor::ResizeEw
    } else if deg < 67.5 {
        Cursor::ResizeNwse
    } else if deg < 112.5 {
        Cursor::ResizeNs
    } else {
        Cursor::ResizeNesw
    }
}
