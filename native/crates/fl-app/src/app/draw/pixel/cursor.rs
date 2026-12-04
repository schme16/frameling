//! What the pixel tools show under the pointer (`drawPixelFootprint` in `src/tools/cursors.ts`, `src/dab/cursor.ts`): the art pixels a
//! stroke would paint, outlined, or for a big or picture tip an outline of the tip. Drawn by `marks.rs`.

use super::Draw;
use fl_dab::path::sampler_for;
use fl_dab::spec::{DabBrush, TipShape};
use fl_doc::jv::{f_or, s};
use fl_doc::store::Store;
use fl_pixel::px::{brush_spans_at, doc_to_pixel};

/// Past this many rows a footprint is one smooth outline, not a square for each pixel.
const GRID_ROWS: usize = 24;
/// Past this width the pixel brush's tip is drawn as one outline, not a square per pixel.
pub const GRID_MAX: f64 = 24.0;

/// What to draw: whole art pixels (in document pixels, each `size` across), or a turned outline.
pub enum Footprint {
    Cells { cells: Vec<(f64, f64)>, size: f64, fill: Option<String> },
    Outline { at: (f64, f64), rx: f64, ry: f64, angle: f64, square: bool },
}

impl Draw {
    /// Where the mirror lines stand on a pixel layer, in document pixels: the line down (x), the line across (y), and the page's size.
    pub fn pixel_mirror_lines(&self, store: &Store) -> Option<(Option<f64>, Option<f64>, f64, f64)> {
        use fl_pixel::ink::Symmetry;
        let o = &self.px.opts;
        if o.symmetry == Symmetry::Off {
            return None;
        }
        let (li, _) = super::super::edit::active_layer(store.doc(), store.ui().active_layer_id.as_deref());
        let layer = fl_doc::jv::list(store.doc(), "layers").get(li?)?;
        if s(layer, "kind") != Some("pixel") {
            return None;
        }
        let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
        let (gw, gh) = super::super::dab::pixel_grid(store.doc(), layer);
        let x = matches!(o.symmetry, Symmetry::H | Symmetry::Both).then(|| o.axis_x.unwrap_or(gw as f64 / 2.0) * ps);
        let y = matches!(o.symmetry, Symmetry::V | Symmetry::Both).then(|| o.axis_y.unwrap_or(gh as f64 / 2.0) * ps);
        Some((x, y, gw as f64 * ps, gh as f64 * ps))
    }

    /// Where the pencil's tip goes: the middle of the art pixel under the pointer, so the tip sits on the pixel that is about to be painted
    /// (in document pixels). None when the picked layer is not a pixel layer.
    pub fn pencil_tip(&self, store: &Store) -> Option<(f64, f64)> {
        let (hx, hy) = self.hover?;
        let (li, _) = super::super::edit::active_layer(store.doc(), store.ui().active_layer_id.as_deref());
        let layer = fl_doc::jv::list(store.doc(), "layers").get(li?)?;
        if s(layer, "kind") != Some("pixel") {
            return None;
        }
        let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
        let at = doc_to_pixel(hx, hy, ps);
        Some(((at.x as f64 + 0.5) * ps, (at.y as f64 + 0.5) * ps))
    }

    /// The footprint of the pixel tool in hand at the pointer, or none (not on a pixel layer, or not a pixel tool).
    pub fn pixel_cursor(&self, store: &Store, tool: &str) -> Option<Footprint> {
        let (hx, hy) = self.hover?;
        let (li, _) = super::super::edit::active_layer(store.doc(), store.ui().active_layer_id.as_deref());
        let layer = fl_doc::jv::list(store.doc(), "layers").get(li?)?;
        if s(layer, "kind") != Some("pixel") {
            return None;
        }
        let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
        let o = &self.px.opts;
        let at = doc_to_pixel(hx, hy, ps);
        let size = |n: f64| fl_pixel::px::pixel_size_through_camera(n, o.view_factor) as f64;
        let colour = Some(store.ui().color.clone());
        let cells = |n: f64, fill: Option<String>| {
            let spans = brush_spans_at(n, o.brush_shape, o.even_anchor);
            let mut out = Vec::new();
            for sp in &spans {
                for x in sp.x0..=sp.x1 {
                    out.push(((at.x + x) as f64 * ps, (at.y + sp.y) as f64 * ps));
                }
            }
            Footprint::Cells { cells: out, size: ps, fill }
        };
        match tool {
            "pencil" => Some(cells(size(o.brush_size), colour)),
            "eraser" => Some(cells(size(o.eraser_size), None)),
            "shade" => Some(cells(size(o.brush_size), None)),
            "dither" => Some(cells(size(o.dither_size), colour)),
            "spray" => Some(cells(size(o.spray_size).max(1.0), None)),
            "jumble" => Some(cells(size(o.jumble_size).max(1.0), None)),
            "rect" | "ellipse" | "line" | "fill" | "gradient" => Some(cells(1.0, None)),
            "pixel-brush" | "brush" => Some(dab_footprint(&self.dab.brush, (hx, hy), ps)),
            "clone-stamp" => Some(dab_footprint(&self.dab.clone.settings.brush(), (hx, hy), ps)),
            "blur-brush" => Some(dab_footprint(&self.dab.blur.brush(), (hx, hy), ps)),
            "sharpen-brush" => Some(dab_footprint(&self.dab.sharpen.brush(), (hx, hy), ps)),
            _ => None,
        }
    }
}

/// The pixel brush's cursor: the real shape of its tip, turned and flattened as set (`drawDabCursor`).
fn dab_footprint(b: &DabBrush, at: (f64, f64), ps: f64) -> Footprint {
    let size = b.size;
    let angle = b.angle.to_radians();
    if size <= GRID_MAX && b.tip != TipShape::Picture {
        let (cx, cy) = (at.0 / ps, at.1 / ps);
        let mut sm = sampler_for(b, size, angle, true);
        let mx = if b.aliased { fl_dab::spec::snap_axis(cx, sm.across_x) } else { cx };
        let my = if b.aliased { fl_dab::spec::snap_axis(cy, sm.across_y) } else { cy };
        let r = sm.reach.ceil() as i64 + 1;
        let mut cells = Vec::new();
        for y in (my - r as f64).floor() as i64..=(my + r as f64).ceil() as i64 {
            for x in (mx - r as f64).floor() as i64..=(mx + r as f64).ceil() as i64 {
                if sm.cov(x as f64 + 0.5 - mx, y as f64 + 0.5 - my) > 0.0 {
                    cells.push((x as f64 * ps, y as f64 * ps));
                }
            }
        }
        return Footprint::Cells { cells, size: ps, fill: None };
    }
    let r = size * ps / 2.0;
    let rho = b.roundness;
    match b.tip {
        TipShape::Square => Footprint::Outline { at, rx: r, ry: r * rho, angle, square: true },
        TipShape::Picture => match &b.picture {
            Some(p) => {
                let k = size * ps / p.w.max(p.h) as f64;
                Footprint::Outline { at, rx: p.w as f64 * k / 2.0, ry: p.h as f64 * k * rho / 2.0, angle, square: true }
            }
            None => Footprint::Outline { at, rx: r, ry: r, angle, square: false },
        },
        TipShape::Round => Footprint::Outline { at, rx: r, ry: (1.5f64).max(r * rho), angle, square: false },
    }
}

#[allow(dead_code)]
const _ROWS: usize = GRID_ROWS;
