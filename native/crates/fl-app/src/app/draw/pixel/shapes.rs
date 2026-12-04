//! Rectangles, ellipses and lines on a pixel layer: clean pixels, not anti-aliased outlines (`src/pixel/tools.ts`, `makePixelShape`).

use super::edit::PixelEdit;
use fl_doc::colour::parse_hex;
use fl_pixel::ink::Ink;
use fl_format::types::SubPath;
use fl_geom::bezier::V;
use fl_geom::hit::flatten_sub_path;
use fl_geom::perspective_plane::{choose_plane, plane_map, project_sub_path, projected_ellipse, Box2, PlaneChoice};
use fl_pixel::raster::{covered_cells, drag_box, edge_ring, snap_clean_line, Pt, Px};
use fl_pixel::thick::{plot_thick_ellipse, plot_thick_line, plot_thick_rect, Thickness};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelShapeKind {
    Rect,
    Ellipse,
    Line,
}

/// The vanishing points and the plane a rectangle or ellipse follows (`PixelPerspective`).
#[derive(Clone, Debug)]
pub struct PixelPerspective {
    pub vps: Vec<(f64, f64)>,
    pub plane: PlaneChoice,
}

/// The shape a cell-to-cell drag makes on a perspective plane, in page pixels, or None to stay flat (no vanishing points, "Flat" chosen, or the
/// drag crosses a vanishing point). `p` is the start cell and `q` the far one, as `drag_box` gives them; the shape covers both whole cells, so a
/// one-cell drag is still a one-cell shape (`perspectivePixelOutline`).
pub fn perspective_pixel_outline(ellipse: bool, p: Px, q: Px, pixel_size: f64, persp: &PixelPerspective) -> Option<SubPath> {
    let (fwd_x, fwd_y) = (q.x >= p.x, q.y >= p.y);
    let a = V { x: (if fwd_x { p.x } else { p.x + 1 }) as f64 * pixel_size, y: (if fwd_y { p.y } else { p.y + 1 }) as f64 * pixel_size };
    let b = V { x: (if fwd_x { q.x + 1 } else { q.x }) as f64 * pixel_size, y: (if fwd_y { q.y + 1 } else { q.y }) as f64 * pixel_size };
    let bx = Box2 { x: a.x.min(b.x), y: a.y.min(b.y), w: (b.x - a.x).abs(), h: (b.y - a.y).abs() };
    let vps: Vec<V> = persp.vps.iter().map(|v| V { x: v.0, y: v.1 }).collect();
    let plane = choose_plane(persp.plane, &vps, bx)?;
    let (_, map) = plane_map(a, b, &plane)?;
    if ellipse {
        return projected_ellipse(bx, &map);
    }
    let flat = fl_geom::bezier::sub_path(vec![fl_geom::bezier::path_point(bx.x, bx.y), fl_geom::bezier::path_point(bx.x + bx.w, bx.y), fl_geom::bezier::path_point(bx.x + bx.w, bx.y + bx.h), fl_geom::bezier::path_point(bx.x, bx.y + bx.h)], true);
    project_sub_path(&flat, &map)
}

/// The cells a shape on a perspective plane covers, and the ring of them as thick as the brush: the cells whose middle is inside the projected
/// outline, so it covers exactly the quad (or ellipse) and never more (`paintPerspectiveShape`).
pub fn perspective_cells(outline: &SubPath, pixel_size: f64, ring_depth: i64) -> (Vec<Px>, Vec<Px>) {
    let flat = flatten_sub_path(outline);
    let pts: Vec<Pt> = flat.chunks(2).filter(|c| c.len() == 2).map(|c| Pt { x: c[0] / pixel_size, y: c[1] / pixel_size }).collect();
    let mut cells = covered_cells(&pts);
    // A shape too small to hold a cell's middle still leaves its one cell.
    if cells.is_empty() && !pts.is_empty() {
        let n = pts.len() as f64;
        cells = vec![fl_pixel::raster::px((pts.iter().map(|q| q.x).sum::<f64>() / n).floor() as i64, (pts.iter().map(|q| q.y).sum::<f64>() / n).floor() as i64)];
    }
    let ring = edge_ring(&cells, ring_depth.max(1));
    (cells, ring)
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
#[allow(clippy::too_many_arguments)]
pub fn paint_pixel_shape(edit: &mut PixelEdit, kind: PixelShapeKind, a: Px, b: Px, shift: bool, alt: bool, angles: bool, colours: &ShapeColours, thick: Option<Thickness>, persp: Option<&PixelPerspective>) {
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
    // With perspective guides showing, it follows the plane it is drawn on, rasterised as crisply as a flat one.
    if let Some(outline) = persp.and_then(|pp| perspective_pixel_outline(kind == PixelShapeKind::Ellipse, p, q, edit.pixel_size, pp)) {
        let fill = colours.fill.as_deref().and_then(parse_hex);
        let stroke = colours.stroke.as_deref().and_then(parse_hex);
        let mut fi = fill.map(|c| edit.lock(Ink::solid(c)));
        let mut si = stroke.map(|c| edit.lock(Ink::solid(c)));
        if fi.is_none() && si.is_none() {
            return;
        }
        let (cells, ring) = perspective_cells(&outline, edit.pixel_size, thick.map_or(1, |t| t.size as i64));
        if let Some(f) = fi.as_mut() {
            for c in &cells {
                edit.paint(c.x, c.y, f);
            }
        }
        // With no stroke the fill covers the whole shape.
        if let Some(sk) = si.as_mut() {
            for c in &ring {
                edit.paint(c.x, c.y, sk);
            }
        }
        return;
    }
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

#[cfg(test)]
mod perspective_tests {
    use super::*;
    use fl_pixel::raster::px;

    fn persp(plane: PlaneChoice) -> PixelPerspective {
        PixelPerspective { vps: vec![(100.0, 20.0)], plane }
    }

    #[test]
    fn no_guides_or_flat_stays_a_plain_pixel_shape() {
        assert!(perspective_pixel_outline(false, px(2, 10), px(8, 14), 4.0, &PixelPerspective { vps: vec![], plane: PlaneChoice::Auto }).is_none());
        assert!(perspective_pixel_outline(false, px(2, 10), px(8, 14), 4.0, &persp(PlaneChoice::Flat)).is_none());
    }

    #[test]
    fn a_floor_box_covers_cells_that_narrow_towards_the_point_and_stay_inside_it() {
        // Cells 4 page pixels wide; the point is above (y 20), so a box below it is a floor.
        let outline = perspective_pixel_outline(false, px(2, 10), px(30, 20), 4.0, &persp(PlaneChoice::Auto)).expect("on a plane");
        let (cells, ring) = perspective_cells(&outline, 4.0, 1);
        assert!(!cells.is_empty() && ring.len() < cells.len());
        // The far edge (top) is the narrower one.
        let width_at = |y: i64| cells.iter().filter(|c| c.y == y).count();
        let (top, bottom) = (cells.iter().map(|c| c.y).min().unwrap(), cells.iter().map(|c| c.y).max().unwrap());
        assert!(width_at(top) < width_at(bottom), "{} !< {}", width_at(top), width_at(bottom));
    }

    #[test]
    fn a_one_cell_drag_is_still_one_cell() {
        let outline = perspective_pixel_outline(true, px(5, 12), px(5, 12), 4.0, &persp(PlaneChoice::Floor)).expect("on a plane");
        let (cells, _) = perspective_cells(&outline, 4.0, 1);
        assert!(!cells.is_empty());
    }
}
