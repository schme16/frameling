//! The Gradient tool on a pixel layer (`src/pixel/gradient-tool.ts`). Drag across the picture: the colours run from where you press to where you
//! let go (or, on a radial gradient, from the middle out to the edge), stepping through your palette with a dither so the steps melt into each
//! other. It paints inside the selection when there is one, otherwise the whole canvas, and keeps to the palette on a palette-locked layer.
//! Colour A is the colour at the start and colour B the colour at the end. The sums are `fl_pixel::gradient`.

use super::edit::{doc_palette, PixelEdit};
use super::{Gesture, BAD_COLOUR};
use crate::app::draw::{Cx, Draw};
use fl_doc::colour::parse_hex;
use fl_doc::jv::f_or;
use fl_pen::js_round;
use fl_pen::stream::ToolPointer;
use fl_pixel::gradient::{GradientColours, GradientLine, GradientShape, GradientSpec};
use fl_pixel::ink::{Ink, Mirror};
use fl_pixel::mask::{mask_bounds, Mask};
use serde_json::Value;

/// Shorter than this on screen is a click, not a drag.
pub const MIN_DRAG_PX: f64 = 4.0;
/// Above this many pixels the picture is only updated when you let go, so a drag on a huge canvas stays smooth.
pub const LIVE_LIMIT: usize = 600 * 600;

pub const NO_BACK: &str = "A gradient runs from colour A to colour B, and B is set to none. Pick a colour B first.";
pub const CLICKED: &str = "Drag across the picture to set where the gradient starts and ends.";
pub const NOTHING: &str = "Nothing changed. The gradient had nowhere to go: try without \"Only painted pixels\", or select somewhere first.";

/// Where a drag is: the start, the end it is at now, and whether it has gone far enough to count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub start: (f64, f64),
    pub end: (f64, f64),
    pub moved: bool,
}

/// `constrain45`: the end of a drag held to the nearest 45 degree step from its start.
pub fn constrain45(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let step = std::f64::consts::PI / 4.0;
    let a = js_round(dy.atan2(dx) / step) * step;
    let len = dx.hypot(dy) * (dy.atan2(dx) - a).cos();
    (from.0 + a.cos() * len, from.1 + a.sin() * len)
}

/// What a drag from `start` to `end` (document pixels) paints.
#[allow(clippy::too_many_arguments)]
pub fn gradient_spec(opts: &super::settings::PixelOpts, doc: &Value, painted_only: bool, pixel_size: f64, start: (f64, f64), end: (f64, f64), from: [u8; 4], to: [u8; 4]) -> GradientSpec {
    GradientSpec {
        shape: GradientShape::of(&opts.gradient_shape),
        line: GradientLine { x0: start.0 / pixel_size, y0: start.1 / pixel_size, x1: end.0 / pixel_size, y1: end.1 / pixel_size },
        from,
        to,
        colours: GradientColours::of(&opts.gradient_colours),
        dither: opts.gradient_dither,
        palette: doc_palette(doc).colors,
        painted_only,
        keep_under: opts.gradient_keep_under,
    }
}

/// Paints a gradient into an edit, over the selection's box when there is a selection, else the whole grid.
pub fn paint_gradient(edit: &mut PixelEdit, spec: GradientSpec, sel: Option<&Mask>) {
    let boxed = sel.filter(|m| m.width == edit.width && m.height == edit.height).and_then(mask_bounds);
    let (x0, y0, x1, y1) = match boxed {
        Some(b) => (b.x0, b.y0, b.x1, b.y1),
        None => (0, 0, edit.width as i64 - 1, edit.height as i64 - 1),
    };
    let mut ink = edit.lock(Ink::gradient(spec));
    for y in y0..=y1 {
        for x in x0..=x1 {
            edit.paint(x, y, &mut ink);
        }
    }
}

impl Draw {
    /// The colours the gradient runs between (A, then B), or a friendly reason there are not two.
    fn gradient_colours(&self, cx: &Cx) -> Result<([u8; 4], [u8; 4]), &'static str> {
        let ui = cx.store.ui();
        let from = parse_hex(&ui.color).ok_or(BAD_COLOUR)?;
        let to = ui.fill_color.as_deref().filter(|c| !c.is_empty()).and_then(parse_hex).ok_or(NO_BACK)?;
        Ok((from, to))
    }

    fn painted_only(&self, cx: &Cx) -> bool {
        cx.choices.current_choice("pixelGradient.where").as_deref() == Some("painted")
    }

    /// A fresh edit with mirror drawing off (a gradient is not mirrored).
    fn gradient_edit(&self, cx: &Cx, layer: &Value) -> PixelEdit {
        let mut edit = PixelEdit::new(cx.store, layer, &self.px.opts, self.px.selection().as_ref(), true);
        edit.mirror = Mirror::default();
        edit
    }

    pub(super) fn gradient_down(&mut self, layer: &Value, e: &ToolPointer, cx: &mut Cx) {
        let colours = match self.gradient_colours(cx) {
            Ok(c) => c,
            Err(why) => return self.hints.push(why.into()),
        };
        let edit = Box::new(self.gradient_edit(cx, layer));
        let big = edit.width * edit.height > LIVE_LIMIT;
        let pixel_size = f_or(layer, "pixelSize", 1.0).max(1.0);
        let drag = Drag { start: (e.x, e.y), end: (e.x, e.y), moved: false };
        let _ = colours;
        self.px.gesture = Some(Gesture::Gradient { edit, drag, big, pixel_size });
    }

    pub(super) fn gradient_move(&mut self, e: &ToolPointer, cx: &Cx) {
        let angles = crate::app::snap::angle_steps(&self.snap_cx(cx.store));
        let Some(Gesture::Gradient { drag, .. }) = self.px.gesture.as_mut() else { return };
        if !drag.moved && (e.x - drag.start.0).hypot(e.y - drag.start.1) * cx.zoom < MIN_DRAG_PX {
            return;
        }
        drag.moved = true;
        drag.end = end_for(e, drag, angles);
        self.gradient_preview(cx);
    }

    /// Shows the gradient as it would land now (a small canvas only; a big one waits for the pen to lift).
    fn gradient_preview(&mut self, cx: &Cx) {
        let Ok((from, to)) = self.gradient_colours(cx) else { return };
        let painted = self.painted_only(cx);
        let sel = self.px.selection();
        let opts = self.px.opts.clone();
        let Some(Gesture::Gradient { edit, drag, big, pixel_size }) = self.px.gesture.as_mut() else { return };
        if *big {
            return;
        }
        edit.reset();
        let spec = gradient_spec(&opts, cx.store.doc(), painted, *pixel_size, drag.start, drag.end, from, to);
        paint_gradient(edit, spec, sel.as_ref());
    }

    /// The pen lifts: lands the gradient as one undo step called "Gradient".
    pub(super) fn gradient_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(Gesture::Gradient { mut drag, pixel_size, .. }) = self.px.gesture.take() else { return };
        if !drag.moved && (e.x - drag.start.0).hypot(e.y - drag.start.1) * cx.zoom < MIN_DRAG_PX {
            return self.hints.push(CLICKED.into());
        }
        drag.end = end_for(e, &drag, crate::app::snap::angle_steps(&self.snap_cx(cx.store)));
        let (from, to) = match self.gradient_colours(cx) {
            Ok(c) => c,
            Err(why) => return self.hints.push(why.into()),
        };
        let (li, _) = crate::app::draw::edit::active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        let Some(li) = li else { return };
        let layer = fl_doc::jv::list(cx.store.doc(), "layers")[li].clone();
        let mut edit = self.gradient_edit(cx, &layer);
        let spec = gradient_spec(&self.px.opts, cx.store.doc(), self.painted_only(cx), pixel_size, drag.start, drag.end, from, to);
        paint_gradient(&mut edit, spec, self.px.selection().as_ref());
        if !edit.changed() {
            return self.hints.push(NOTHING.into());
        }
        let from = edit.from.clone();
        let placed = edit.finish();
        self.commit_block(cx, "Gradient", placed, true, from);
    }

    /// The line the gradient is being dragged along, for the canvas to draw over the picture: start, end and the shape.
    pub fn gradient_marks(&self) -> Option<(Drag, GradientShape)> {
        match self.px.gesture.as_ref() {
            Some(Gesture::Gradient { drag, .. }) if drag.moved => Some((*drag, GradientShape::of(&self.px.opts.gradient_shape))),
            _ => None,
        }
    }
}

fn end_for(e: &ToolPointer, d: &Drag, angles: bool) -> (f64, f64) {
    if e.shift && angles { constrain45(d.start, (e.x, e.y)) } else { (e.x, e.y) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constrain_holds_to_forty_five_degree_steps() {
        let (x, y) = constrain45((0.0, 0.0), (10.0, 1.0));
        assert!((x - 10.0).abs() < 1e-9 && y.abs() < 1e-9, "nearly flat goes flat");
        let (x, y) = constrain45((5.0, 5.0), (9.0, 10.0));
        assert!(((x - 5.0) - (y - 5.0)).abs() < 1e-9);
    }
}
