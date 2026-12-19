//! A pixel edit in progress (`src/tools/pixelSession.ts`): the tiles of the drawing the edit has reached (`dab::session`), and the rules
//! every painted pixel goes through: mirror drawing, the palette lock, and staying inside the selection.

use super::settings::PixelOpts;
use crate::app::draw::dab::{block_of, pixel_grid, session::{Placed, Session}};
use crate::app::draw::edit::{active_drawing_plain, auto_held_at_frame};
use fl_doc::jv::{f_or, s};
use fl_doc::store::Store;
use fl_pixel::ink::{make_mirror, mirror_points, Ink, Mirror, Rgba};
use fl_pixel::mask::{mix_pixel, Mask};
use fl_pixel::palette::Palette;
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

pub struct PixelEdit {
    pub session: Rc<RefCell<Session>>,
    pub width: usize,
    pub height: usize,
    pub pixel_size: f64,
    pub mirror: Mirror,
    /// The blob the edit started from, so a finished block can say what it grew from.
    pub from: Option<String>,
    /// The palette, when the layer keeps to it.
    palette: Option<Palette>,
    /// Painting stays inside this (the pixel selection), when there is one on this grid.
    clip: Option<Mask>,
}

/// The palette the document uses (its own, or the first starter palette when it has none yet).
pub fn doc_palette(doc: &Value) -> Palette {
    doc.get("palette").and_then(Palette::from_json).unwrap_or_else(fl_pixel::palette::starter_palette)
}

impl PixelEdit {
    /// `adds`: the edit paints new pixels (a plain colour), so a held frame starts a new drawing.
    pub fn new(store: &Store, layer: &Value, opts: &PixelOpts, mask: Option<&Mask>, adds: bool) -> PixelEdit {
        let ui = store.ui();
        let doc = store.doc();
        let grid = pixel_grid(doc, layer);
        let fresh = adds && auto_held_at_frame(layer, ui.frame);
        let drawing = active_drawing_plain(doc, ui.active_layer_id.as_deref(), ui.frame);
        Self::build(doc, &store.blobs, layer, drawing, grid, fresh, opts, mask)
    }

    /// An edit on the drawing a stroke's part lands on, on a board that is not the open one (`across.rs`): its own grid, no selection. It
    /// starts from a blank page when the part makes a new drawing over an automatic hold.
    pub fn on_board(store: &Store, target: &crate::app::draw::across::Target, opts: &PixelOpts) -> PixelEdit {
        let doc = store.doc();
        let drawing = fl_format::packed::drawing_plain(doc, &target.drawing_id);
        Self::build(doc, &store.blobs, &target.layer, drawing, target.grid, target.blank, opts, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn build(doc: &Value, blobs: &fl_format::load::Blobs, layer: &Value, drawing: Option<&Value>, (w, h): (usize, usize), fresh: bool, opts: &PixelOpts, mask: Option<&Mask>) -> PixelEdit {
        let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
        let (block, from) = block_of(drawing, blobs, fresh);
        let mut session = Session::new(w, h, ps, block);
        session.replace_mode(drawing.and_then(|d| s(d, "id")).unwrap_or("").to_string());
        let palette = fl_doc::jv::has(layer, "paletteLock").then(|| doc_palette(doc));
        let clip = mask.filter(|m| m.width == w && m.height == h).cloned();
        PixelEdit { session: Rc::new(RefCell::new(session)), width: w, height: h, pixel_size: ps, mirror: make_mirror(opts.symmetry, w, h, opts.axis_x, opts.axis_y), palette, clip, from }
    }

    /// Turns an ink into one that snaps to the palette, when the layer has its palette lock on.
    pub fn lock(&self, ink: Ink) -> Ink {
        match &self.palette {
            Some(p) => Ink::locked(ink, p),
            None => ink,
        }
    }

    pub fn changed(&self) -> bool {
        self.session.borrow().changed
    }

    /// The pixel as it was when the edit began.
    pub fn base(&self, x: i64, y: i64) -> Rgba {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return [0; 4];
        }
        self.session.borrow().base_at(x as usize, y as usize)
    }

    /// Is this pixel on the grid and inside the selection (when there is one)? A tool that moves pixels about only reads and writes these.
    pub fn allows(&self, x: i64, y: i64) -> bool {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return false;
        }
        match &self.clip {
            Some(m) => {
                let at = y as usize * self.width + x as usize;
                m.soft.as_ref().map_or(m.bits[at] != 0, |soft| soft[at] != 0)
            }
            None => true,
        }
    }

    /// The pixel as it is now, with what this edit has painted so far.
    pub fn now(&self, x: i64, y: i64) -> Rgba {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return [0; 4];
        }
        self.session.borrow().now_at(x as usize, y as usize)
    }

    /// Paints one pixel (replacing what was there), inside the selection.
    pub fn set(&mut self, x: i64, y: i64, mut c: Rgba) {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return;
        }
        let (ux, uy) = (x as usize, y as usize);
        if let Some(m) = &self.clip {
            let at = uy * self.width + ux;
            if let Some(soft) = &m.soft {
                let k = soft[at];
                if k == 0 {
                    return;
                }
                if k < 255 {
                    // A feathered edge: the new colour goes in part way, mixed with what was there.
                    c = mix_pixel(self.session.borrow().base_at(ux, uy), c, k);
                }
            } else if m.bits[at] == 0 {
                return;
            }
        }
        self.session.borrow_mut().put(ux, uy, c, None);
    }

    /// Paints one pixel (and its mirror images) with an ink. The ink sees the pixel as it was before the edit.
    pub fn paint(&mut self, x: i64, y: i64, ink: &mut Ink) {
        for (px, py) in mirror_points(&self.mirror, x, y) {
            if px < 0 || py < 0 || px >= self.width as i64 || py >= self.height as i64 {
                continue;
            }
            let base = self.base(px, py);
            if let Some(c) = ink.colour(px, py, base) {
                self.set(px, py, c);
            }
        }
    }

    /// Puts one pixel (and its mirror images) back to how it was before the edit.
    pub fn restore(&mut self, x: i64, y: i64) {
        for (px, py) in mirror_points(&self.mirror, x, y) {
            if px < 0 || py < 0 || px >= self.width as i64 || py >= self.height as i64 {
                continue;
            }
            let b = self.base(px, py);
            self.set(px, py, b);
        }
    }

    /// Puts everything back to how it was when the edit began (for rubber-band shapes).
    pub fn reset(&mut self) {
        self.session.borrow_mut().reset();
    }

    /// The finished block, to write into the drawing.
    pub fn finish(&self) -> Placed {
        self.session.borrow_mut().finish()
    }
}
