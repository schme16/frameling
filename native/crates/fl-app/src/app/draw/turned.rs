//! The Select box for items that sit turned or slanted by a transform of their own (text, particles, symbols): the box lies along the item's
//! own sides, with the four corner handles and the turn knob on that box, instead of the upright box round the whole turned item. Pure
//! maths on top of the Transform tool's frame, so dragging a corner of a turned box stretches along the item's own axes and a turn lands the
//! same way in both tools.

use super::handles::{Handle, HANDLE_GRAB};
use super::transform::maths::{self, frame_turned, Frame, Handle as BoxHandle};
use fl_doc::edit_ops::Rect;
use fl_doc::shape_geom::turned_selection_box;
use fl_doc::shape_kinds::{ShapeBox, ShapeKinds};
use fl_geom::matrix::Matrix;
use serde_json::Value;

type Pt = (f64, f64);

/// A selection's box at the items' own angle: `local` is the box before their turn, and `base` carries it onto the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turned {
    pub local: ShapeBox,
    pub base: Matrix,
}

impl Turned {
    /// The turned box for these shapes, when every one has a turn of its own and they are all turned alike (and turned at all). None otherwise:
    /// the upright box is then the right one.
    pub fn of<'a>(doc: &Value, kinds: &ShapeKinds, shapes: impl IntoIterator<Item = &'a Value>) -> Option<Turned> {
        turned_selection_box(doc, kinds, shapes).map(|(local, base)| Turned { local, base })
    }

    /// The same box as the Transform tool's frame, with nothing changed yet.
    pub fn frame(&self) -> Frame {
        frame_turned(Rect { x: self.local.x, y: self.local.y, w: self.local.w, h: self.local.h }, self.base)
    }

    /// The four corners on the page, clockwise from the item's own top left.
    pub fn corners(&self) -> [Pt; 4] {
        maths::corners(&self.frame())
    }

    /// The four corner handles (Nw, Ne, Se, Sw) are the corners; the turn knob and the top of its stem sit out past the top side.
    pub fn knob(&self, zoom: f64) -> (Pt, Pt) {
        maths::rotate_knob(&self.frame(), zoom)
    }

    /// Which handle a page point is on, if any (the turn knob first).
    pub fn hit(&self, x: f64, y: f64, zoom: f64) -> Option<Handle> {
        let grab = HANDLE_GRAB / zoom;
        let near = |p: Pt| (p.0 - x).hypot(p.1 - y) <= grab;
        if near(self.knob(zoom).1) {
            return Some(Handle::Rotate);
        }
        let q = self.corners();
        [Handle::Nw, Handle::Ne, Handle::Se, Handle::Sw].into_iter().zip(q).find(|(_, p)| near(*p)).map(|(h, _)| h)
    }

    /// The angle to remember when a turn begins at a page point.
    pub fn start_angle(&self, p: Pt) -> f64 {
        maths::angle_from_pivot(&self.frame(), p)
    }

    /// The matrix to put on the items when a corner is dragged to `p`: a stretch along the item's own sides, the opposite corner staying put
    /// (the middle with `alt`). `shift` keeps the proportions.
    pub fn scale(&self, handle: Handle, p: Pt, shift: bool, alt: bool) -> Matrix {
        let h = match handle {
            Handle::Nw => BoxHandle::Nw,
            Handle::Ne => BoxHandle::Ne,
            Handle::Se => BoxHandle::Se,
            Handle::Sw => BoxHandle::Sw,
            Handle::Rotate => return fl_geom::matrix::IDENTITY,
        };
        let f = self.frame();
        maths::stretch_box(&f, h, p, shift, alt)
    }

    /// The matrix to put on the items when the turn knob is dragged to `p` from `start` (`start_angle`). With `snap` the item's own angle
    /// lands on whole steps.
    pub fn turn(&self, start: f64, p: Pt, snap: bool) -> Matrix {
        maths::turn_box(&self.frame(), start, p, snap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_geom::matrix::{apply, multiply};
    use fl_doc::symbols::transform_matrix;
    use serde_json::json;

    fn near(a: Pt, b: Pt) -> bool {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
    }

    fn item(rotation: f64, skew: f64) -> Turned {
        let m = transform_matrix(&json!({"x": 300.0, "y": 200.0, "rotation": rotation, "skew": skew, "scaleX": 1.0, "scaleY": 1.0}), (0.0, 0.0));
        let (local, base) = fl_doc::shape_geom::common_turn(&[(ShapeBox { x: 0.0, y: -20.0, w: 120.0, h: 40.0 }, m)]).expect("turned");
        Turned { local, base }
    }

    #[test]
    fn a_turned_boxs_corners_are_the_items_own_corners_turned() {
        let t = item(30.0, 0.0);
        let q = t.corners();
        let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        // The top left is at the item's own origin plus (0, -20) turned, the top right 120 along its own x.
        assert!(near(q[0], (300.0 + 20.0 * s, 200.0 - 20.0 * c)));
        assert!(near(q[1], (q[0].0 + 120.0 * c, q[0].1 + 120.0 * s)));
        // Its sides are 120 and 40 long, not the upright box round the lot.
        assert!(((q[1].0 - q[0].0).hypot(q[1].1 - q[0].1) - 120.0).abs() < 1e-6);
        assert!(((q[2].0 - q[1].0).hypot(q[2].1 - q[1].1) - 40.0).abs() < 1e-6);
    }

    #[test]
    fn the_frame_has_the_items_angle_and_its_own_size() {
        let t = item(30.0, 0.0);
        let r = maths::readout(&t.frame());
        assert!((r.turn - 30.0).abs() < 0.01 && (r.w - 120.0).abs() < 0.01 && (r.h - 40.0).abs() < 0.01, "{r:?}");
    }

    #[test]
    fn a_skewed_item_keeps_its_skew() {
        let t = item(0.0, 20.0);
        let q = t.corners();
        // The side that is skewed along x does not run level.
        assert!((q[1].1 - q[0].1).abs() < 1e-9);
        assert!((q[3].0 - q[0].0).abs() > 1.0, "the left side leans: {q:?}");
        assert!((maths::readout(&t.frame()).slant - 20.0).abs() < 0.01);
    }

    #[test]
    fn dragging_a_turned_corner_stretches_along_the_items_own_axes() {
        let t = item(30.0, 0.0);
        let q = t.corners();
        // Pull the bottom right corner a further 60 along the item's own x: the width goes from 120 to 180, the height is as it was.
        let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let to = (q[2].0 + 60.0 * c, q[2].1 + 60.0 * s);
        let m = t.scale(Handle::Se, to, false, false);
        // The top left stays where it was.
        assert!(near(apply(&m, q[0].0, q[0].1), q[0]));
        // The bottom right lands where it was dragged to.
        assert!(near(apply(&m, q[2].0, q[2].1), to));
        // The item's own x direction stays at 30 degrees and the height is unchanged.
        let top_right = apply(&m, q[1].0, q[1].1);
        assert!(near(top_right, (q[0].0 + 180.0 * c, q[0].1 + 180.0 * s)));
        let bottom_left = apply(&m, q[3].0, q[3].1);
        assert!(near(bottom_left, q[3]));
    }

    #[test]
    fn shift_keeps_the_proportions_of_a_turned_box() {
        let t = item(30.0, 0.0);
        let q = t.corners();
        let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let to = (q[2].0 + 120.0 * c, q[2].1 + 120.0 * s);
        let m = t.scale(Handle::Se, to, true, false);
        let (tr, bl) = (apply(&m, q[1].0, q[1].1), apply(&m, q[3].0, q[3].1));
        assert!(((tr.0 - q[0].0).hypot(tr.1 - q[0].1) - 240.0).abs() < 1e-6);
        assert!(((bl.0 - q[0].0).hypot(bl.1 - q[0].1) - 80.0).abs() < 1e-6);
    }

    #[test]
    fn turning_from_the_knob_turns_about_the_middle_and_snaps_the_items_own_angle() {
        let t = item(23.0, 0.0);
        let f = t.frame();
        let centre = maths::pivot_point(&f);
        let start = t.start_angle((centre.0 + 100.0, centre.1));
        // A quarter turn of the pointer about the middle, with snapping: the item ends on a whole step, not 23 + 90.
        let m = t.turn(start, (centre.0, centre.1 + 100.0), true);
        assert!((maths::box_angle(&multiply(&m, &t.base)).to_degrees() - 120.0).abs() < 1e-6);
        // Without snapping it is the pointer's turn exactly, about the middle.
        let m = t.turn(start, (centre.0, centre.1 + 100.0), false);
        assert!((maths::box_angle(&multiply(&m, &t.base)).to_degrees() - 113.0).abs() < 1e-6);
        assert!(near(apply(&m, centre.0, centre.1), centre));
    }

    #[test]
    fn the_knob_and_corners_are_grabbed_on_the_turned_box_not_the_upright_one() {
        let t = item(45.0, 0.0);
        let q = t.corners();
        assert_eq!(t.hit(q[2].0, q[2].1, 1.0), Some(Handle::Se));
        assert_eq!(t.hit(q[0].0, q[0].1, 1.0), Some(Handle::Nw));
        let knob = t.knob(1.0).1;
        assert_eq!(t.hit(knob.0, knob.1, 1.0), Some(Handle::Rotate));
        // The upright box's top left corner is nowhere near a handle of the turned one.
        let xs = q.iter().map(|p| p.0).fold(f64::MAX, f64::min);
        let ys = q.iter().map(|p| p.1).fold(f64::MAX, f64::min);
        assert_eq!(t.hit(xs, ys, 1.0), None);
    }
}
