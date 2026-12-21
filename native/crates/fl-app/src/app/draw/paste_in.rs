//! Pasting from the rest of the computer, and across kinds of layer (`src/clipboard` in the old app): a picture another app put on the
//! clipboard lands as pixels on a pixel layer and as a picture (a symbol of pixels) on a vector layer; shapes pasted on a pixel layer
//! become pixels, and pixels pasted on a vector layer become a picture. The fitting and the words are pure, so they run in tests.

use std::cell::RefCell;
use std::sync::Arc;

use fl_doc::jv::{f_or, list, s};
use fl_doc::store::UiPatch;
use fl_doc::tl::convert::{picture_symbol, PictureSymbol, Raster};
use serde_json::{json, Value};

use super::clip::ToolCmd;
use super::{Cx, Draw};
use crate::app::draw::edit::EditOpts;
use crate::app::draw::pending::Then;

/// The choice asked the first time a picture is bigger than where it is going.
pub const BIG_PICTURE: &str = "clipboard.bigPicture";

/// What was copied last in Frameling, so Paste knows which of its two clipboards is the newer one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copied {
    Shapes,
    Pixels,
}

/// What a paste on this kind of layer should paste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteUse {
    Shapes,
    Pixels,
    Nothing,
}

/// `decidePaste`, for Frameling's own copies: the newest thing copied, whichever kind it was, else whatever there is.
pub fn decide(last: Option<Copied>, have_shapes: bool, have_pixels: bool) -> PasteUse {
    match last {
        Some(Copied::Shapes) if have_shapes => PasteUse::Shapes,
        Some(Copied::Pixels) if have_pixels => PasteUse::Pixels,
        _ if have_shapes => PasteUse::Shapes,
        _ if have_pixels => PasteUse::Pixels,
        _ => PasteUse::Nothing,
    }
}

thread_local! {
    /// A picture from another app that Ctrl+V brought in, waiting for the Paste command to take it.
    static OUTSIDE: RefCell<Option<Arc<egui::ColorImage>>> = const { RefCell::new(None) };
}

/// The shell hands over a picture from another app (or None, to forget one: Frameling's own copy is newer).
pub fn offer_outside(img: Option<Arc<egui::ColorImage>>) {
    OUTSIDE.with(|o| *o.borrow_mut() = img);
}

/// A picture from another app is waiting to be pasted.
pub fn outside_waiting() -> bool {
    OUTSIDE.with(|o| o.borrow().is_some())
}

fn take_outside() -> Option<Arc<egui::ColorImage>> {
    OUTSIDE.with(|o| o.borrow_mut().take())
}

/// Where a picture goes on a grid, and what happened to its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fit {
    pub width: usize,
    pub height: usize,
    /// Its top left corner on the grid (negative when the edge is cut off).
    pub x: i64,
    pub y: i64,
    pub shrunk: bool,
    pub cropped: bool,
}

/// `fitPicture`: a picture of `w` x `h` in the middle of a `gw` x `gh` grid. One that fits keeps its size (a picture is never made
/// bigger); one that doesn't is shrunk to fit, keeping its shape, or, with `crop`, kept at its size with what hangs over cut off.
pub fn fit_picture(w: usize, h: usize, gw: usize, gh: usize, crop: bool) -> Fit {
    let big = w > gw || h > gh;
    let mid = |a: usize, b: usize| (a as i64 - b as i64).div_euclid(2);
    if !big || crop {
        return Fit { width: w, height: h, x: mid(gw, w), y: mid(gh, h), shrunk: false, cropped: big };
    }
    let k = (gw as f64 / w as f64).min(gh as f64 / h as f64);
    let width = ((w as f64 * k).round() as usize).clamp(1, gw.max(1));
    let height = ((h as f64 * k).round() as usize).clamp(1, gh.max(1));
    Fit { width, height, x: mid(gw, width), y: mid(gh, height), shrunk: true, cropped: false }
}

/// `shrinkPixels`: the picture made smaller by averaging every source pixel under each new one (see-through counts as less colour, not
/// as black). Straight-alpha RGBA in and out.
pub fn shrink_pixels(src: &[u8], w: usize, h: usize, tw: usize, th: usize) -> Vec<u8> {
    if tw == w && th == h {
        return src.to_vec();
    }
    let mut out = vec![0u8; tw * th * 4];
    let (sx, sy) = (w as f64 / tw as f64, h as f64 / th as f64);
    for y in 0..th {
        let (y0, y1) = (y as f64 * sy, (y + 1) as f64 * sy);
        for x in 0..tw {
            let (x0, x1) = (x as f64 * sx, (x + 1) as f64 * sx);
            let (mut r, mut g, mut b, mut a, mut wt) = (0.0, 0.0, 0.0, 0.0, 0.0);
            let mut yy = y0.floor() as usize;
            while (yy as f64) < y1 && yy < h {
                let wy = y1.min(yy as f64 + 1.0) - y0.max(yy as f64);
                let mut xx = x0.floor() as usize;
                while (xx as f64) < x1 && xx < w {
                    let k = (x1.min(xx as f64 + 1.0) - x0.max(xx as f64)) * wy;
                    let i = (yy * w + xx) * 4;
                    let al = src[i + 3] as f64 * k;
                    r += src[i] as f64 * al;
                    g += src[i + 1] as f64 * al;
                    b += src[i + 2] as f64 * al;
                    a += al;
                    wt += k;
                    xx += 1;
                }
                yy += 1;
            }
            let o = (y * tw + x) * 4;
            if a > 0.0 {
                out[o] = (r / a).round() as u8;
                out[o + 1] = (g / a).round() as u8;
                out[o + 2] = (b / a).round() as u8;
            }
            out[o + 3] = if wt > 0.0 { (a / wt).round() as u8 } else { 0 };
        }
    }
    out
}

/// `placeOnGrid`: the picture laid on an empty `gw` x `gh` grid as `fit` says, shrunk first when it needs to be, cut at the edge.
pub fn place_on_grid(src: &[u8], w: usize, h: usize, gw: usize, gh: usize, fit: &Fit) -> Vec<u8> {
    let shrunk;
    let (px, pw, ph) = if fit.shrunk {
        shrunk = shrink_pixels(src, w, h, fit.width, fit.height);
        (&shrunk[..], fit.width, fit.height)
    } else {
        (src, w, h)
    };
    let mut out = vec![0u8; gw * gh * 4];
    for y in 0..ph {
        let gy = y as i64 + fit.y;
        if gy < 0 || gy >= gh as i64 {
            continue;
        }
        for x in 0..pw {
            let gx = x as i64 + fit.x;
            if gx < 0 || gx >= gw as i64 {
                continue;
            }
            let (i, o) = ((y * pw + x) * 4, (gy as usize * gw + gx as usize) * 4);
            out[o..o + 4].copy_from_slice(&px[i..i + 4]);
        }
    }
    out
}

/// `sayPicture`: plain words for what a pasted picture did to its size and where it went.
pub fn say_picture(from: (usize, usize), fit: &Fit, into_pixels: bool, recoloured: usize) -> String {
    let mut parts = vec![if fit.shrunk {
        format!("Pasted a {} x {} picture, shrunk to {} x {} to fit the {}", from.0, from.1, fit.width, fit.height, if into_pixels { "layer" } else { "page" })
    } else if fit.cropped {
        format!("Pasted a {} x {} picture at full size, so its edges are cut off where it hangs over", from.0, from.1)
    } else {
        format!("Pasted a {} x {} picture at its own size, in the middle", from.0, from.1)
    }];
    if !into_pixels {
        parts[0].push_str(". It is a picture of pixels: you can move, turn and resize it");
    }
    if recoloured > 0 {
        parts.push("its colours were matched to your palette, since this layer's palette is locked".into());
    }
    format!("{}.", parts.join(", "))
}

/// `sayShapesToPixels`: what a paste of shapes onto a pixel layer converted.
pub fn say_shapes_to_pixels(count: usize, pixel_size: f64, locked: bool, off_page: bool) -> String {
    let what = if count == 1 { "shape".to_string() } else { format!("{count} shapes") };
    let mut parts = vec![format!("Pasted {what} as pixels: lines are no longer smooth curves, and edges are hard")];
    parts.push(if pixel_size > 1.0 { format!("each pixel here is {0} x {0} of the page", pixel_size) } else { "each pixel is one pixel of the page".into() });
    if locked {
        parts.push("colours were matched to the palette, since this layer's palette is locked".into());
    }
    if off_page {
        parts.push("anything past the page edge was left out".into());
    }
    format!("{}.", parts.join("; "))
}

/// `sayPixelsToPicture`: what a paste of pixels onto a vector layer did.
pub fn say_pixels_to_picture(w: usize, h: usize) -> String {
    format!("Pasted the pixels as a picture ({w} x {h} pixels): it stays pixels, so it won't turn into shapes, but you can move, turn and resize it. Double-click it to keep drawing in pixels.")
}

/// Straight-alpha RGBA bytes of an egui picture (its pixels are kept premultiplied).
fn straight(img: &egui::ColorImage) -> Vec<u8> {
    img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect()
}

/// The kind of the layer drawn on: "vector", "pixel" or another.
fn layer_kind(cx: &Cx) -> Option<String> {
    let (li, _) = super::active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
    li.and_then(|i| s(&list(cx.store.doc(), "layers")[i], "kind").map(String::from))
}

impl Draw {
    /// Paste, when a picture from another app is waiting: true when it took the command.
    pub(super) fn paste_outside_first(&mut self, cx: &mut Cx) -> bool {
        let Some(img) = take_outside() else { return false };
        let kind = layer_kind(cx);
        if !matches!(kind.as_deref(), Some("vector" | "pixel")) {
            self.says.push("Pasting a picture needs a vector or pixel layer. Pick one in the Layers panel first.".into());
            return true;
        }
        let (gw, gh) = self.outside_grid(cx);
        let big = img.size[0] > gw || img.size[1] > gh;
        self.outside = Some(img);
        let q = self.cmds.clone();
        let undo_q = self.cmds.clone();
        let undo: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(move || undo_q.borrow_mut().push(ToolCmd::UndoPastePicture));
        let opts = fl_doc::choices::AskOpts { matters: Some(big), gently: Some(fl_doc::choices::Gently::Undo(Some(undo))) };
        let asked = cx.choices.with_choice(BIG_PICTURE, move |v| q.borrow_mut().push(ToolCmd::PastePicture { crop: v == "crop" }), &opts);
        if asked.is_err() {
            self.cmds.borrow_mut().push(ToolCmd::PastePicture { crop: false });
        }
        // Answered already (it fits, or the answer is remembered): it lands now rather than a frame later.
        let now = {
            let mut q = self.cmds.borrow_mut();
            match q.iter().rposition(|c| matches!(c, ToolCmd::PastePicture { .. })) {
                Some(i) => Some(q.remove(i)),
                None => None,
            }
        };
        if let Some(ToolCmd::PastePicture { crop }) = now {
            self.paste_picture_now(crop, cx);
        }
        true
    }

    /// The grid a picture lands on: the pixel layer's, or the page's at one pixel to a page unit.
    fn outside_grid(&self, cx: &Cx) -> (usize, usize) {
        let doc = cx.store.doc();
        match fl_doc::doc::find_layer(doc, cx.store.ui().active_layer_id.as_deref()).filter(|l| s(l, "kind") == Some("pixel")) {
            Some(l) => grid_of(doc, l),
            None => ((f_or(doc, "width", 1.0).round() as usize).max(1), (f_or(doc, "height", 1.0).round() as usize).max(1)),
        }
    }

    /// The waiting picture, now that it is known whether a big one is shrunk or cut.
    pub(super) fn paste_picture_now(&mut self, crop: bool, cx: &mut Cx) {
        let Some(img) = self.outside.clone() else { return };
        let (w, h) = (img.size[0], img.size[1]);
        let (gw, gh) = self.outside_grid(cx);
        let fit = fit_picture(w, h, gw, gh, crop);
        let mut px = place_on_grid(&straight(&img), w, h, gw, gh, &fit);
        if layer_kind(cx).as_deref() == Some("pixel") {
            let locked = fl_doc::doc::find_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref()).is_some_and(|l| fl_doc::jv::truthy(l.get("paletteLock")));
            let mut recoloured = 0;
            if locked {
                let raster = crate::app::timeline::edit::convert::CpuRaster::new(&cx.store.blobs);
                (px, recoloured) = raster.to_palette(cx.store.doc(), px);
            }
            if !self.float_new_pixels(px, "Paste picture", cx) {
                return self.says.push("Nothing of that picture shows on this layer.".into());
            }
            self.says.push(say_picture((w, h), &fit, true, recoloured));
        } else {
            if !self.place_picture(cx, &px, gw, gh, 1.0, "Paste picture") {
                return self.says.push("Nothing of that picture shows on this page.".into());
            }
            self.says.push(say_picture((w, h), &fit, false, 0));
        }
    }

    /// Takes back the picture just pasted, so the other answer to the big picture question can be tried.
    pub(super) fn undo_paste_picture(&mut self, cx: &mut Cx) {
        if self.px.float.as_ref().is_some_and(|f| f.label() == "Paste picture") {
            self.cancel_floating();
        } else if cx.store.undo_label() == Some("Paste picture") {
            cx.store.undo();
        }
    }

    /// Pixels the size of the layer's grid, lifted and ready to drag, with the Select tool for pixels in hand.
    fn float_new_pixels(&mut self, px: Vec<u8>, label: &str, cx: &mut Cx) -> bool {
        let Some((w, h)) = fl_doc::doc::find_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref()).map(|l| grid_of(cx.store.doc(), l)) else { return false };
        if px.len() != w * h * 4 {
            return false;
        }
        let mask = fl_pixel::mask::mask_from_alpha(&px, w, h);
        if fl_pixel::mask::mask_empty(Some(&mask)) {
            return false;
        }
        if !cx.store.ui().tool.starts_with("pixel-select") {
            cx.store.set_ui(UiPatch { tool: Some("pixel-select".into()), ..Default::default() });
        }
        self.float_pixels(px, mask, label, cx)
    }

    /// `placePicture`: a picture of pixels (a whole `gw` x `gh` grid) put on the active vector drawing as a symbol of pixels you can move,
    /// turn and resize, picked, with the Select tool in hand.
    fn place_picture(&mut self, cx: &mut Cx, px: &[u8], gw: usize, gh: usize, pixel_size: f64, label: &str) -> bool {
        let name = fl_doc::symbols::free_symbol_name(cx.store.doc(), "Picture");
        let Some(PictureSymbol { symbol_id, symbol, drawing, instance, blob }) = picture_symbol(px, gw, gh, pixel_size, &name, false) else { return false };
        blob.apply(&mut cx.store.blobs);
        let inst_id = s(&instance, "id").unwrap_or("").to_string();
        let drawing_id = s(&drawing, "id").unwrap_or("").to_string();
        self.edit(cx, label, EditOpts { adds: true, ..Default::default() }, Then::Pasted(vec![inst_id]), move |d, t| {
            d.put_key(&fl_doc::path!["drawings"], &drawing_id, Some(drawing));
            if !d.doc().get("symbols").is_some_and(Value::is_object) {
                d.set(&[], "symbols", json!({}));
            }
            d.put_key(&fl_doc::path!["symbols"], &symbol_id, Some(symbol));
            d.append(&fl_doc::path!["drawings", &t.drawing_id, "shapes"], instance);
        });
        if cx.store.undo_label() != Some(label) {
            return true;
        }
        cx.store.set_ui(UiPatch { tool: Some("select".into()), ..Default::default() });
        true
    }

    /// Shapes copied in Frameling, pasted on a pixel layer: drawn as hard-edged pixels where they were on the page, lifted.
    pub(super) fn paste_shapes_as_pixels(&mut self, cx: &mut Cx) -> bool {
        let shapes = self.clip.shapes.clone();
        if shapes.is_empty() {
            return false;
        }
        let doc = cx.store.doc();
        let Some(layer) = fl_doc::doc::find_layer(doc, cx.store.ui().active_layer_id.as_deref()).filter(|l| s(l, "kind") == Some("pixel")).cloned() else { return false };
        let (gw, gh) = grid_of(doc, &layer);
        let ps = f_or(&layer, "pixelSize", 1.0);
        let locked = fl_doc::jv::truthy(layer.get("paletteLock"));
        let raster = crate::app::timeline::edit::convert::CpuRaster::new(&cx.store.blobs);
        let drawn = raster.draw(doc, &shapes, gw, gh, ps);
        let (hard, _) = fl_doc::tl::pixels::harden_edges(&drawn, 128);
        let px = if locked { raster.to_palette(doc, hard).0 } else { hard };
        let off_page = fl_doc::shape_geom::shapes_bounds(doc, &self.kinds, &shapes).is_some_and(|b| {
            let (w, h) = (gw as f64 * ps, gh as f64 * ps);
            b.x < -0.5 || b.y < -0.5 || b.x + b.w > w + 0.5 || b.y + b.h > h + 0.5
        });
        if !self.float_new_pixels(px, "Paste shapes as pixels", cx) {
            self.says.push("What you copied is off the edge of the page, so none of it landed on this layer.".into());
            return true;
        }
        self.says.push(say_shapes_to_pixels(shapes.len(), ps, locked, off_page));
        true
    }

    /// Pixels copied in Frameling, pasted on a vector layer: a picture of them, where they were copied from.
    pub(super) fn paste_pixels_as_picture(&mut self, cx: &mut Cx) -> bool {
        let Some(c) = self.px.clip.clone() else { return false };
        let t = fl_doc::tl::pixels::trim(&c.pixels, c.width, c.height, 0, 0);
        if !self.place_picture(cx, &c.pixels, c.width, c.height, c.pixel_size, "Paste pixels as a picture") {
            self.says.push("There were no pixels in what you copied.".into());
            return true;
        }
        self.says.push(say_pixels_to_picture(t.width, t.height));
        true
    }
}

/// A pixel layer's grid, in art pixels.
fn grid_of(doc: &Value, layer: &Value) -> (usize, usize) {
    let (w, h) = fl_doc::tl::frame_clip::pixel_grid(doc, layer);
    (w.max(0.0) as usize, h.max(0.0) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_that_fits_keeps_its_size_in_the_middle() {
        let f = fit_picture(10, 6, 32, 32, false);
        assert_eq!(f, Fit { width: 10, height: 6, x: 11, y: 13, shrunk: false, cropped: false });
    }

    #[test]
    fn a_big_picture_shrinks_keeping_its_shape_or_is_cut_at_full_size() {
        let f = fit_picture(200, 100, 50, 50, false);
        assert_eq!((f.width, f.height, f.x, f.y, f.shrunk), (50, 25, 0, 12, true));
        let c = fit_picture(200, 100, 50, 50, true);
        assert_eq!((c.width, c.height, c.x, c.y, c.cropped), (200, 100, -75, -25, true));
    }

    #[test]
    fn shrinking_averages_and_see_through_is_less_colour_not_black() {
        // Red beside clear, two pixels to one: half see-through red.
        let src = [255, 0, 0, 255, 0, 0, 0, 0];
        assert_eq!(shrink_pixels(&src, 2, 1, 1, 1), vec![255, 0, 0, 128]);
    }

    #[test]
    fn a_picture_is_laid_on_the_grid_and_cut_at_its_edge() {
        let src: Vec<u8> = (0..4).flat_map(|i| [i * 10, 0, 0, 255]).collect();
        let fit = Fit { width: 2, height: 2, x: -1, y: 0, shrunk: false, cropped: true };
        let g = place_on_grid(&src, 2, 2, 2, 2, &fit);
        assert_eq!(&g[0..4], &[10, 0, 0, 255]);
        assert_eq!(&g[4..8], &[0, 0, 0, 0]);
        assert_eq!(&g[8..12], &[30, 0, 0, 255]);
    }

    #[test]
    fn paste_uses_the_newest_copy_whichever_kind() {
        assert_eq!(decide(Some(Copied::Pixels), true, true), PasteUse::Pixels);
        assert_eq!(decide(Some(Copied::Shapes), true, true), PasteUse::Shapes);
        assert_eq!(decide(Some(Copied::Shapes), false, true), PasteUse::Pixels);
        assert_eq!(decide(None, false, false), PasteUse::Nothing);
    }

    #[test]
    fn the_words_say_what_changed() {
        let f = fit_picture(200, 100, 50, 50, false);
        assert_eq!(say_picture((200, 100), &f, true, 0), "Pasted a 200 x 100 picture, shrunk to 50 x 25 to fit the layer.");
        assert!(say_shapes_to_pixels(2, 4.0, true, false).contains("each pixel here is 4 x 4 of the page; colours were matched"));
        assert!(!say_pixels_to_picture(3, 4).contains('\u{2014}'));
    }
}
