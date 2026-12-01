//! The maths behind the Edit menu's placing commands, kept pure: units for showing sizes (`src/core/units.ts`), Align and Space out
//! (`src/select/align.ts`), the Position and size boxes (`src/select/numbers.ts`) and the page's size and anchor (`src/canvas/resize.ts`).
//! Each takes plain numbers and gives back plain numbers or a matrix, so the app only has to land them as one undo step.

use fl_geom::matrix::{about, rotate_about, scale_about, translate, Matrix};

// ---------------------------------------------------------------- units

/// The units sizes can be shown in, with the places each one shows (`core/units.ts`).
pub const UNITS: [(&str, &str, u32); 5] = [("px", "Pixels", 0), ("mm", "Millimetres", 1), ("cm", "Centimetres", 2), ("in", "Inches", 2), ("pt", "Points", 1)];

pub const DEFAULT_DPI: f64 = 96.0;
pub const MIN_DPI: f64 = 1.0;
pub const MAX_DPI: f64 = 10000.0;

pub fn is_unit(u: &str) -> bool {
    UNITS.iter().any(|x| x.0 == u)
}

/// How many places a unit shows (pixels when the word is not a unit).
pub fn unit_places(u: &str) -> u32 {
    UNITS.iter().find(|x| x.0 == u).map_or(0, |x| x.2)
}

/// What a unit is called in the UI.
pub fn unit_label(u: &str) -> &'static str {
    UNITS.iter().find(|x| x.0 == u).map_or("Pixels", |x| x.1)
}

/// A sensible DPI: a number in range, else the default.
pub fn clean_dpi(dpi: Option<f64>) -> f64 {
    match dpi {
        Some(d) if d.is_finite() && (MIN_DPI..=MAX_DPI).contains(&d) => d,
        _ => DEFAULT_DPI,
    }
}

fn per_inch(u: &str) -> f64 {
    match u {
        "mm" => 25.4,
        "cm" => 2.54,
        "in" => 1.0,
        "pt" => 72.0,
        _ => 0.0,
    }
}

/// Pixels to the unit.
pub fn px_to(px: f64, unit: &str, dpi: f64) -> f64 {
    if !is_unit(unit) || unit == "px" {
        return px;
    }
    px / clean_dpi(Some(dpi)) * per_inch(unit)
}

/// The unit to pixels (not rounded: round when it becomes a document size).
pub fn to_px(value: f64, unit: &str, dpi: f64) -> f64 {
    if !is_unit(unit) || unit == "px" {
        return value;
    }
    value / per_inch(unit) * clean_dpi(Some(dpi))
}

/// JavaScript's `Math.round`: halves go up, so -2.5 gives -2.
pub fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// Rounds to the places the unit shows.
pub fn round_in(value: f64, unit: &str) -> f64 {
    let f = 10f64.powi(unit_places(unit) as i32);
    js_round(value * f) / f
}

/// A number the way a person reads it: no trailing zeros ("12.5", not "12.50"), and no ".0".
pub fn plain_number(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{v}");
    s
}

/// A number the way the UI shows it in a unit.
pub fn show_number(value: f64, unit: &str) -> String {
    plain_number(round_in(value, unit))
}

/// "338.7 mm" for a length in pixels.
pub fn format_length(px: f64, unit: &str, dpi: f64) -> String {
    format!("{} {unit}", show_number(px_to(px, unit, dpi), unit))
}

/// "1280 x 720 px" or "338.7 x 190.5 mm".
pub fn format_size(w: f64, h: f64, unit: &str, dpi: f64) -> String {
    format!("{} x {} {unit}", show_number(px_to(w, unit, dpi), unit), show_number(px_to(h, unit, dpi), unit))
}

// ---------------------------------------------------------------- align and space out

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignKind {
    Left,
    Centre,
    Right,
    Top,
    Middle,
    Bottom,
}

impl AlignKind {
    pub const ALL: [AlignKind; 6] = [AlignKind::Left, AlignKind::Centre, AlignKind::Right, AlignKind::Top, AlignKind::Middle, AlignKind::Bottom];

    pub fn of(word: &str) -> Option<AlignKind> {
        Some(match word {
            "left" => AlignKind::Left,
            "centre" => AlignKind::Centre,
            "right" => AlignKind::Right,
            "top" => AlignKind::Top,
            "middle" => AlignKind::Middle,
            "bottom" => AlignKind::Bottom,
            _ => return None,
        })
    }

    /// "Align left", for the undo step's name.
    pub fn label(self) -> &'static str {
        match self {
            AlignKind::Left => "Align left",
            AlignKind::Centre => "Align centre",
            AlignKind::Right => "Align right",
            AlignKind::Top => "Align top",
            AlignKind::Middle => "Align middle",
            AlignKind::Bottom => "Align bottom",
        }
    }

    /// "left edges", for "Already lined up on the left edges."
    pub fn words(self) -> &'static str {
        match self {
            AlignKind::Left => "left edges",
            AlignKind::Centre => "centres",
            AlignKind::Right => "right edges",
            AlignKind::Top => "tops",
            AlignKind::Middle => "middles",
            AlignKind::Bottom => "bottoms",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignTo {
    Selection,
    Page,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Across,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shift {
    pub dx: f64,
    pub dy: f64,
}

/// A shape's id and the box round it.
#[derive(Clone, Debug, PartialEq)]
pub struct Boxed {
    pub id: String,
    pub bbox: Rect,
}

const EPS: f64 = 1e-6;

fn near(v: f64) -> bool {
    v.abs() < EPS
}

/// The box round all of them, or None when there is nothing.
pub fn union_box(boxes: &[Boxed]) -> Option<Rect> {
    if boxes.is_empty() {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for b in boxes {
        x0 = x0.min(b.bbox.x);
        y0 = y0.min(b.bbox.y);
        x1 = x1.max(b.bbox.x + b.bbox.w);
        y1 = y1.max(b.bbox.y + b.bbox.h);
    }
    Some(Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
}

/// What the shapes line up to: what the person asked for, except that one shape alone can only line up to the page.
pub fn align_target(count: usize, wanted: AlignTo) -> AlignTo {
    if count < 2 {
        AlignTo::Page
    } else {
        wanted
    }
}

/// Shifts that put each box on `kind` of the target. A shape already there is left out.
pub fn align_shifts(boxes: &[Boxed], kind: AlignKind, target: Rect) -> Vec<(String, Shift)> {
    let mut out = Vec::new();
    for Boxed { id, bbox: b } in boxes {
        let (mut dx, mut dy) = (0.0, 0.0);
        match kind {
            AlignKind::Left => dx = target.x - b.x,
            AlignKind::Centre => dx = target.x + target.w / 2.0 - (b.x + b.w / 2.0),
            AlignKind::Right => dx = target.x + target.w - (b.x + b.w),
            AlignKind::Top => dy = target.y - b.y,
            AlignKind::Middle => dy = target.y + target.h / 2.0 - (b.y + b.h / 2.0),
            AlignKind::Bottom => dy = target.y + target.h - (b.y + b.h),
        }
        if !near(dx) || !near(dy) {
            out.push((id.clone(), Shift { dx: if near(dx) { 0.0 } else { dx }, dy: if near(dy) { 0.0 } else { dy } }));
        }
    }
    out
}

/// The fewest shapes that can be spread out: with two there is one gap, and nothing to even up.
pub const MIN_SPREAD: usize = 3;

/// Shifts that make the gaps between neighbours equal, going across or down. Without `gap` the first and the last stay where they are
/// and the ones between share out what room is left; with `gap` the first stays and each one after it sits exactly that far from the
/// one before. Gaps are measured edge to edge.
pub fn spread_shifts(boxes: &[Boxed], axis: Axis, gap: Option<f64>) -> Vec<(String, Shift)> {
    let mut out = Vec::new();
    if boxes.len() < MIN_SPREAD {
        return out;
    }
    let across = axis == Axis::Across;
    let near0 = |b: &Rect| if across { b.x } else { b.y };
    let size = |b: &Rect| if across { b.w } else { b.h };
    let mut order: Vec<&Boxed> = boxes.iter().collect();
    // A stable sort, as JavaScript's: ties keep the order they came in.
    order.sort_by(|a, b| {
        near0(&a.bbox).partial_cmp(&near0(&b.bbox)).unwrap_or(std::cmp::Ordering::Equal).then_with(|| (near0(&a.bbox) + size(&a.bbox) / 2.0).partial_cmp(&(near0(&b.bbox) + size(&b.bbox) / 2.0)).unwrap_or(std::cmp::Ordering::Equal))
    });
    let start = near0(&order[0].bbox);
    let g = match gap {
        Some(g) if g.is_finite() => g,
        _ => {
            let end = order.iter().map(|o| near0(&o.bbox) + size(&o.bbox)).fold(f64::NEG_INFINITY, f64::max);
            let total: f64 = order.iter().map(|o| size(&o.bbox)).sum();
            (end - start - total) / (order.len() as f64 - 1.0)
        }
    };
    let mut at = start;
    for o in order {
        let d = at - near0(&o.bbox);
        if !near(d) {
            out.push((o.id.clone(), if across { Shift { dx: d, dy: 0.0 } } else { Shift { dx: 0.0, dy: d } }));
        }
        at += size(&o.bbox) + g;
    }
    out
}

/// The gaps between neighbours now, in order, for saying "the gaps are already even".
pub fn gaps_of(boxes: &[Boxed], axis: Axis) -> Vec<f64> {
    let across = axis == Axis::Across;
    let near0 = |b: &Rect| if across { b.x } else { b.y };
    let size = |b: &Rect| if across { b.w } else { b.h };
    let mut order: Vec<&Boxed> = boxes.iter().collect();
    order.sort_by(|a, b| near0(&a.bbox).partial_cmp(&near0(&b.bbox)).unwrap_or(std::cmp::Ordering::Equal));
    (1..order.len()).map(|i| near0(&order[i].bbox) - (near0(&order[i - 1].bbox) + size(&order[i - 1].bbox))).collect()
}

// ---------------------------------------------------------------- position and size boxes

/// The smallest size typed in: smaller than this is a typing slip, not a size.
pub const MIN_SIZE: f64 = 0.01;
/// Past this a slant goes off to infinity.
pub const MAX_SLANT: f64 = 85.0;

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < EPS
}

/// Moves the box so its left and top are where they were typed.
pub fn move_box_to(b: Rect, x: Option<f64>, y: Option<f64>) -> Option<Matrix> {
    let dx = x.filter(|v| v.is_finite()).map_or(0.0, |x| x - b.x);
    let dy = y.filter(|v| v.is_finite()).map_or(0.0, |y| y - b.y);
    if same(dx, 0.0) && same(dy, 0.0) {
        None
    } else {
        Some(translate(dx, dy))
    }
}

/// Sizes the box from its top left corner. Give the width, the height, or both. With `keep` the one not given follows so the shape keeps
/// its proportions (and when both are given, the width leads). None for a size that is not a size, or a box with nothing to stretch.
pub fn size_box_to(b: Rect, w: Option<f64>, h: Option<f64>, keep: bool) -> Option<Matrix> {
    let ok_w = w.is_some_and(|w| w.is_finite() && w >= MIN_SIZE) && b.w > EPS;
    let ok_h = h.is_some_and(|h| h.is_finite() && h >= MIN_SIZE) && b.h > EPS;
    if !ok_w && !ok_h {
        return None;
    }
    let mut sx = if ok_w { w.unwrap() / b.w } else { 1.0 };
    let mut sy = if ok_h { h.unwrap() / b.h } else { 1.0 };
    if keep {
        if ok_w {
            sy = sx;
        } else if ok_h {
            sx = sy;
        }
    }
    if same(sx, 1.0) && same(sy, 1.0) {
        return None;
    }
    Some(scale_about(sx, sy, b.x, b.y))
}

/// Turns the box by some degrees (clockwise) about its middle, or about `pivot`.
pub fn turn_box_by(b: Rect, degrees: f64, pivot: Option<(f64, f64)>) -> Option<Matrix> {
    if !degrees.is_finite() || same(degrees % 360.0, 0.0) {
        return None;
    }
    let c = pivot.unwrap_or((b.x + b.w / 2.0, b.y + b.h / 2.0));
    Some(rotate_about(degrees.to_radians(), c.0, c.1))
}

/// Slants the box sideways by some degrees about its middle, or about `pivot` (the top goes left and the bottom right for a positive
/// number). `across: false` slants up and down instead: the right side goes down.
pub fn slant_box_by(b: Rect, degrees: f64, pivot: Option<(f64, f64)>, across: bool) -> Option<Matrix> {
    if !degrees.is_finite() || same(degrees, 0.0) {
        return None;
    }
    let k = (degrees.clamp(-MAX_SLANT, MAX_SLANT).to_radians()).tan();
    let c = pivot.unwrap_or((b.x + b.w / 2.0, b.y + b.h / 2.0));
    Some(about(&if across { [1.0, 0.0, k, 1.0, 0.0, 0.0] } else { [1.0, k, 0.0, 1.0, 0.0, 0.0] }, c.0, c.1))
}

// ---------------------------------------------------------------- the page's size

pub const MIN_PAGE: f64 = 1.0;
pub const MAX_PAGE: f64 = 16384.0;

/// The nine places the old page can sit in the new one.
pub const ANCHORS: [&str; 9] = ["nw", "n", "ne", "w", "c", "e", "sw", "s", "se"];

/// How far (page pixels) the old page's top left moves inside the new one.
pub fn anchor_offset(old_w: f64, old_h: f64, new_w: f64, new_h: f64, anchor: &str) -> (f64, f64) {
    let fx = if anchor.ends_with('w') { 0.0 } else if anchor.ends_with('e') { 1.0 } else { 0.5 };
    let fy = if anchor.starts_with('n') { 0.0 } else if anchor.starts_with('s') { 1.0 } else { 0.5 };
    (js_round((new_w - old_w) * fx), js_round((new_h - old_h) * fy))
}

/// A page size in whole pixels, kept between 1 and 16384.
pub fn clamp_size(v: f64) -> f64 {
    MIN_PAGE.max(MAX_PAGE.min(js_round(if v.is_finite() { v } else { MIN_PAGE })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(id: &str, x: f64, y: f64, w: f64, h: f64) -> Boxed {
        Boxed { id: id.into(), bbox: Rect { x, y, w, h } }
    }

    #[test]
    fn units_round_trip_and_read_plainly() {
        assert_eq!(show_number(px_to(96.0, "in", 96.0), "in"), "1");
        assert_eq!(format_size(1280.0, 720.0, "mm", 96.0), "338.7 x 190.5 mm");
        assert_eq!(format_length(100.0, "px", 96.0), "100 px");
        assert!((to_px(25.4, "mm", 96.0) - 96.0).abs() < 1e-9);
        assert_eq!(js_round(-2.5), -2.0);
    }

    #[test]
    fn one_shape_lines_up_to_the_page_and_two_to_each_other() {
        assert_eq!(align_target(1, AlignTo::Selection), AlignTo::Page);
        assert_eq!(align_target(2, AlignTo::Selection), AlignTo::Selection);
        let boxes = [b("a", 10.0, 0.0, 20.0, 10.0), b("b", 50.0, 5.0, 10.0, 10.0)];
        let target = union_box(&boxes).unwrap();
        let s = align_shifts(&boxes, AlignKind::Left, target);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].0, "b");
        assert_eq!(s[0].1.dx, -40.0);
    }

    #[test]
    fn spreading_shares_the_room_and_leaves_the_outer_two() {
        let boxes = [b("a", 0.0, 0.0, 10.0, 10.0), b("b", 12.0, 0.0, 10.0, 10.0), b("c", 90.0, 0.0, 10.0, 10.0)];
        let s = spread_shifts(&boxes, Axis::Across, None);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].0, "b");
        assert!((s[0].1.dx - 33.0).abs() < 1e-9);
        assert!(spread_shifts(&boxes[..2], Axis::Across, None).is_empty());
    }

    #[test]
    fn the_boxes_make_matrices_only_when_something_changes() {
        let r = Rect { x: 10.0, y: 20.0, w: 100.0, h: 50.0 };
        assert!(move_box_to(r, Some(10.0), None).is_none());
        assert_eq!(move_box_to(r, Some(15.0), Some(20.0)), Some(translate(5.0, 0.0)));
        assert!(size_box_to(r, Some(100.0), None, true).is_none());
        let m = size_box_to(r, Some(200.0), None, true).unwrap();
        assert!((m[0] - 2.0).abs() < 1e-12 && (m[3] - 2.0).abs() < 1e-12);
        assert!(turn_box_by(r, 360.0, None).is_none());
        assert!(slant_box_by(r, 0.0, None, true).is_none());
    }

    #[test]
    fn page_sizes_stay_whole_and_in_range() {
        assert_eq!(clamp_size(0.0), 1.0);
        assert_eq!(clamp_size(99999.0), 16384.0);
        assert_eq!(clamp_size(f64::NAN), 1.0);
        assert_eq!(anchor_offset(100.0, 100.0, 200.0, 200.0, "c"), (50.0, 50.0));
        assert_eq!(anchor_offset(100.0, 100.0, 200.0, 200.0, "se"), (100.0, 100.0));
        assert_eq!(anchor_offset(100.0, 100.0, 200.0, 200.0, "nw"), (0.0, 0.0));
    }
}
