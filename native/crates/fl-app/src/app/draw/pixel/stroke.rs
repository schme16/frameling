//! Painting and erasing on a pixel layer: hard pixels, a brush footprint, the "pixel perfect" corner clean-up, and Shift+click straight
//! lines from the last pixel (`src/tools/pixelStroke.ts`). Used by the pencil, the eraser, shading and the dither brush.

use super::edit::PixelEdit;
use fl_pixel::ink::{Ink, Rgba};
use fl_pixel::px::{brush_spans_at, doc_to_pixel, BrushShape, EvenAnchor, PixelPerfect, Span};
use fl_pixel::raster::{bresenham, Px};
use fl_pen::js_round;
use std::collections::HashMap;

/// The biggest a typed brush size goes (`TYPED_MAX`).
pub const TYPED_MAX: f64 = 100_000.0;

pub struct PixelStroke {
    pub edit: PixelEdit,
    base_size: f64,
    shape: BrushShape,
    anchor: EvenAnchor,
    ink: Ink,
    size: f64,
    spans: Vec<Span>,
    spans_by_size: HashMap<i64, Vec<Span>>,
    perfect: Option<PixelPerfect>,
    counts: HashMap<(i64, i64), i32>,
    pub last: Option<Px>,
    line_from: Option<Px>,
    /// The footprint just laid, so the next one only paints what it adds.
    dabbed: Option<(Px, Vec<Span>)>,
}

impl PixelStroke {
    /// `ink` is how painted pixels get their colour (shading, dither); without one the stroke paints plain `color`.
    pub fn new(edit: PixelEdit, color: Rgba, size: f64, shape: BrushShape, perfect: bool, ink: Option<Ink>) -> PixelStroke {
        let anchor = EvenAnchor::UpperLeft;
        let spans = brush_spans_at(size, shape, anchor);
        let has_ink = ink.is_some();
        let ink = edit.lock(ink.unwrap_or(Ink::solid(color)));
        let mut spans_by_size = HashMap::new();
        spans_by_size.insert(js_round(size).max(1.0) as i64, spans.clone());
        PixelStroke {
            edit,
            base_size: size,
            shape,
            anchor,
            ink,
            size,
            spans,
            spans_by_size,
            // The corner clean-up only means something for a one pixel line.
            perfect: (perfect && size == 1.0 && (color[3] > 0 || has_ink)).then(PixelPerfect::new),
            counts: HashMap::new(),
            last: None,
            line_from: None,
            dabbed: None,
        }
    }

    /// Sits an even sized brush round the pointer's pixel as `anchor` says (the new stroke starts upper left, as today's does).
    pub fn anchored(mut self, anchor: EvenAnchor) -> PixelStroke {
        self.anchor = anchor;
        self.spans = brush_spans_at(self.size, self.shape, anchor);
        self.spans_by_size.clear();
        self.spans_by_size.insert(js_round(self.size).max(1.0) as i64, self.spans.clone());
        self
    }

    /// Makes the brush `factor` times the size it started with from now on (pen pressure or tilt), never under one pixel.
    pub fn scale(&mut self, factor: f64) {
        if self.perfect.is_some() || factor == 1.0 {
            return;
        }
        let n = TYPED_MAX.min(1.0f64.max(js_round(self.base_size * factor)));
        if n == self.size {
            return;
        }
        self.size = n;
        let (shape, anchor, spans) = (self.shape, self.anchor, &mut self.spans_by_size);
        self.spans = spans.entry(n as i64).or_insert_with(|| brush_spans_at(n, shape, anchor)).clone();
    }

    /// Where in the grid a document position lands.
    pub fn cell(&self, x: f64, y: f64) -> Px {
        doc_to_pixel(x, y, self.edit.pixel_size)
    }

    /// Starts freehand at a pixel.
    pub fn begin(&mut self, p: Px) {
        self.paint_pixel(p);
        self.last = Some(p);
    }

    /// Starts a straight line from the last pixel to this one (Shift+click). Further moves stretch the line.
    pub fn begin_line(&mut self, from: Px, to: Px) {
        self.line_from = Some(from);
        self.move_to(to);
    }

    pub fn move_to(&mut self, p: Px) {
        if let Some(from) = self.line_from {
            self.edit.reset();
            self.dabbed = None;
            for q in bresenham(from.x, from.y, p.x, p.y) {
                self.dab(q);
            }
            self.last = Some(p);
            return;
        }
        let Some(last) = self.last else { return self.begin(p) };
        if last == p {
            return;
        }
        let line = bresenham(last.x, last.y, p.x, p.y);
        for q in line.into_iter().skip(1) {
            self.paint_pixel(q);
        }
        self.last = Some(p);
    }

    fn key(&self, p: Px) -> (i64, i64) {
        (p.x, p.y)
    }

    /// One dab of the brush at a pixel; a smear only paints what the last dab did not already cover.
    fn dab(&mut self, p: Px) {
        let spans = self.spans.clone();
        let after = self.dabbed.take();
        self.stamp_spans(p, &spans, after.as_ref().map(|(a, s)| (*a, s.as_slice())));
        self.dabbed = Some((p, spans));
    }

    fn stamp_spans(&mut self, p: Px, spans: &[Span], after: Option<(Px, &[Span])>) {
        let (w, h) = (self.edit.width as i64, self.edit.height as i64);
        let mirrored = self.edit.mirror.mode != fl_pixel::ink::Symmetry::Off;
        let (bx0, bx1, by0, by1) = if mirrored { (-w, 2 * w, -h, 2 * h) } else { (0, w - 1, 0, h - 1) };
        let olo = after.and_then(|(_, s)| s.first()).map(|s| s.y).unwrap_or(0);
        for s in spans {
            let y = p.y + s.y;
            if y < by0 || y > by1 {
                continue;
            }
            let (x0, x1) = (bx0.max(p.x + s.x0), bx1.min(p.x + s.x1));
            if x1 < x0 {
                continue;
            }
            let k = after.map(|(a, _)| y - a.y - olo).unwrap_or(-1);
            match after {
                Some((a, asp)) if k >= 0 && (k as usize) < asp.len() => {
                    let o = asp[k as usize];
                    let (a0, a1) = (a.x + o.x0, a.x + o.x1);
                    if x1 < a0 || x0 > a1 {
                        self.row(y, x0, x1);
                    } else {
                        self.row(y, x0, (a0 - 1).min(x1));
                        self.row(y, x0.max(a1 + 1), x1);
                    }
                }
                _ => self.row(y, x0, x1),
            }
        }
    }

    fn row(&mut self, y: i64, x0: i64, x1: i64) {
        for x in x0..=x1 {
            self.edit.paint(x, y, &mut self.ink);
        }
    }

    fn paint_pixel(&mut self, p: Px) {
        let Some(perfect) = self.perfect.as_mut() else { return self.dab(p) };
        *self.counts.entry((p.x, p.y)).or_insert(0) += 1;
        self.edit.paint(p.x, p.y, &mut self.ink);
        if let Some(dropped) = perfect.add(p) {
            let k = self.key(dropped);
            let n = self.counts.get(&k).copied().unwrap_or(1) - 1;
            self.counts.insert(k, n);
            // Take the pixel back off, unless the line crossed itself there and still needs it.
            if n <= 0 {
                self.edit.restore(dropped.x, dropped.y);
            }
        }
    }

    /// The edit, and where the stroke ended (for Shift+click lines).
    pub fn into_parts(self) -> (PixelEdit, Option<Px>) {
        (self.edit, self.last)
    }
}
