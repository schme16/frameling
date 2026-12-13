//! Lasso fill: draw a loop on a pixel layer and the inside fills with Paint. The loop is the selection lasso's own gesture
//! (`select.rs`), so it draws the same line while you drag; letting go fills instead of selecting.

use super::fill::place_on_grid;
use crate::app::draw::dab::pixel_grid;
use super::edit::doc_palette;
use crate::app::draw::edit::{active_drawing_plain, active_layer};
use crate::app::draw::pixel::select::Gesture;
use crate::app::draw::{Cx, Draw};
use fl_doc::colour::parse_hex;
use fl_doc::jv::{f_or, list, s};
use fl_pen::stream::ToolPointer;
use fl_pixel::ink::snap_to_palette;
use fl_pixel::mask::{polygon_mask, Mask, SelectOp};

pub const TOOL: &str = "lasso-fill";
pub const NOT_PIXEL: &str = "Lasso fill paints on pixel layers. Pick one in the timeline first.";
pub const NO_PAINT: &str = "Pick a Paint colour first: lasso fill fills with it.";
pub const TOO_SMALL: &str = "Draw a bigger loop: lasso fill fills what's inside it.";

/// The picture with every pixel inside `inside` painted `colour` (and, with a selection, only where that is too).
pub fn fill_inside(base: &[u8], inside: &Mask, within: Option<&Mask>, colour: [u8; 4]) -> Vec<u8> {
    let mut out = base.to_vec();
    for (i, &b) in inside.bits.iter().enumerate() {
        if b != 0 && within.is_none_or(|m| m.bits.get(i).copied().unwrap_or(0) != 0) {
            out[i * 4..i * 4 + 4].copy_from_slice(&colour);
        }
    }
    out
}

impl Draw {
    pub(in crate::app::draw) fn lasso_fill_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let (li, problem) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        let Some(li) = li else {
            return match problem {
                Some(p) => self.say(p),
                None => self.hints.push(NOT_PIXEL.into()),
            };
        };
        let layer = &list(cx.store.doc(), "layers")[li];
        if s(layer, "kind") != Some("pixel") {
            return self.hints.push(NOT_PIXEL.into());
        }
        let size = f_or(layer, "pixelSize", 1.0).max(1.0);
        if self.px.is_floating() {
            self.drop_floating(cx);
        }
        self.live_changed = true;
        self.px.fill_loop = true;
        self.px.sg = Some(Gesture::Lasso { op: SelectOp::Replace, pts: vec![(e.x, e.y)], cur: (e.x, e.y), size, open: false, mag: None });
    }

    /// Fills the loop just closed. `pts` are in pixels of the layer's grid.
    pub(in crate::app::draw) fn lasso_fill_finish(&mut self, pts: &[(f64, f64)], cx: &mut Cx) {
        let (li, _) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        let Some(li) = li else { return };
        let layer = list(cx.store.doc(), "layers")[li].clone();
        let (gw, gh) = pixel_grid(cx.store.doc(), &layer);
        let inside = polygon_mask(gw, gh, pts);
        if pts.len() < 3 || !inside.bits.iter().any(|&b| b != 0) {
            return self.hints.push(TOO_SMALL.into());
        }
        let ui = cx.store.ui().clone();
        let Some(rgba) = Some(ui.color.as_str()).filter(|c| !c.is_empty()).and_then(parse_hex) else { return self.hints.push(NO_PAINT.into()) };
        let colour = if fl_doc::jv::has(&layer, "paletteLock") { snap_to_palette(rgba, &doc_palette(cx.store.doc())) } else { rgba };
        let base = match active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("pixel")) {
            Some(d) => place_on_grid(&super::block_placed(d, &cx.store.blobs), gw, gh),
            None => vec![0u8; gw * gh * 4],
        };
        let within = self.px.mask_for(gw, gh);
        let filled = fill_inside(&base, &inside, within.as_ref(), colour);
        if filled == base {
            return;
        }
        let placed = crate::app::draw::dab::session::trim_pixels(filled, gw, gh, 0, 0);
        self.commit_block(cx, "Lasso fill", placed, false, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(w: usize, h: usize, on: &[usize]) -> Mask {
        let mut bits = vec![0u8; w * h];
        for &i in on {
            bits[i] = 1;
        }
        Mask { width: w, height: h, bits, soft: None }
    }

    #[test]
    fn the_inside_of_the_loop_takes_the_paint_and_the_rest_stays() {
        let base = vec![9u8; 3 * 4];
        let out = fill_inside(&base, &mask(3, 1, &[1]), None, [1, 2, 3, 255]);
        assert_eq!(out, vec![9, 9, 9, 9, 1, 2, 3, 255, 9, 9, 9, 9]);
    }

    #[test]
    fn with_a_selection_only_the_part_inside_both_fills() {
        let base = vec![0u8; 3 * 4];
        let out = fill_inside(&base, &mask(3, 1, &[0, 1, 2]), Some(&mask(3, 1, &[2])), [5, 5, 5, 255]);
        assert_eq!(&out[..8], &[0; 8]);
        assert_eq!(&out[8..], &[5, 5, 5, 255]);
    }

    #[test]
    fn a_square_loop_fills_its_middle() {
        let m = polygon_mask(6, 6, &[(1.0, 1.0), (5.0, 1.0), (5.0, 5.0), (1.0, 5.0)]);
        assert_eq!(m.bits[3 * 6 + 3], 1);
        assert_eq!(m.bits[0], 0);
    }
}
