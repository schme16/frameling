//! Rectangles, ellipses and lines on a pixel layer: clean pixels, not anti-aliased outlines (`src/pixel/tools.ts`, `makePixelShape`).

use super::edit::PixelEdit;
use fl_doc::colour::parse_hex;
use fl_pixel::ink::Ink;
use fl_pixel::raster::{drag_box, snap_clean_line, Px};
use fl_pixel::thick::{plot_thick_ellipse, plot_thick_line, plot_thick_rect, Thickness};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelShapeKind {
    Rect,
    Ellipse,
    Line,
}

/// What colours a shape is made with: the fill inside, the stroke round the edge, and the line's own.
pub struct ShapeColours {
    pub fill: Option<String>,
    pub stroke: Option<String>,
    pub line: String,
}

/// Paints a pixel shape between two cells into an edit (after a reset, so it can be called on every move). Rectangles and ellipses take the
/// fill colour inside and the stroke colour round the edge (either can be none); a line always uses the stroke colour. Shift squares the
/// box, or snaps a line to a clean pixel slope when `angles` is on. Alt grows it from the first cell. `thick` stamps the pixel brush along
/// the outline (the fill is untouched).
pub fn paint_pixel_shape(edit: &mut PixelEdit, kind: PixelShapeKind, a: Px, b: Px, shift: bool, alt: bool, angles: bool, colours: &ShapeColours, thick: Option<Thickness>) {
    edit.reset();
    if kind == PixelShapeKind::Line {
        let Some(c) = parse_hex(&colours.line) else { return };
        let mut ink = edit.lock(Ink::solid(c));
        let mut end = b;
        let mut start = a;
        if shift && angles {
            end = snap_clean_line(a, b);
        }
        if alt {
            start = fl_pixel::raster::px(2 * a.x - end.x, 2 * a.y - end.y);
        }
        plot_thick_line(start.x, start.y, end.x, end.y, thick, &mut |x, y| edit.paint(x, y, &mut ink));
        return;
    }
    let (p, q) = drag_box(a, b, shift, alt);
    let fill = colours.fill.as_deref().and_then(parse_hex);
    let stroke = colours.stroke.as_deref().and_then(parse_hex);
    let mut fi = fill.map(|c| edit.lock(Ink::solid(c)));
    let mut si = stroke.map(|c| edit.lock(Ink::solid(c)));
    // With no outline the fill covers the whole shape, edge included.
    let have_edge = si.is_some() || fi.is_some();
    if !have_edge {
        return;
    }
    // Thickness is for the outline only: a shape with no outline keeps the one pixel edge of its fill.
    let t = if si.is_some() { thick } else { None };
    // The edge and the fill paint through one edit; each plot gets its own ink.
    let cell = std::cell::RefCell::new(edit);
    let mut edge_ink = si.take().or_else(|| fi.clone()).expect("an edge ink");
    let mut paint_edge = |x: i64, y: i64| cell.borrow_mut().paint(x, y, &mut edge_ink);
    let mut paint_fill = |x: i64, y: i64| {
        if let Some(f) = fi.as_mut() {
            cell.borrow_mut().paint(x, y, f)
        }
    };
    let fill_fn: Option<&mut dyn FnMut(i64, i64)> = if fill.is_some() { Some(&mut paint_fill) } else { None };
    match kind {
        PixelShapeKind::Rect => plot_thick_rect(p.x, p.y, q.x, q.y, t, &mut paint_edge, fill_fn),
        _ => plot_thick_ellipse(p.x, p.y, q.x, q.y, t, &mut paint_edge, fill_fn),
    }
}
