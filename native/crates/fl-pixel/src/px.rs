//! Pixel drawing maths: pixel perfect corners, brush footprints, sizes through the camera (`src/canvas/pixels.ts`). Pure.

use crate::raster::{px, Px};
use fl_pen::js_round;

/// True when b sits in the elbow of an L between a and c.
pub fn is_elbow(a: Px, b: Px, c: Px) -> bool {
    (a.x - c.x).abs() == 1 && (a.y - c.y).abs() == 1 && (b.x == a.x || b.x == c.x) && (b.y == a.y || b.y == c.y)
}

/// Feeds pixels one at a time and drops the elbow of an L-shaped step, which keeps a hand-drawn pixel line one pixel thick.
/// An elbow is only dropped once the next pixel shows it was a step in a staircase (the line carries on the way it went before the
/// turn). A real corner, where the line turns and keeps going, or where the stroke ends or doubles back, keeps its corner pixel.
#[derive(Default, Debug, Clone)]
pub struct PixelPerfect {
    pub kept: Vec<Px>,
    /// The last elbow seen, waiting on the next pixel to say whether it is a step or a corner.
    elbow: bool,
}

impl PixelPerfect {
    pub fn new() -> PixelPerfect {
        PixelPerfect::default()
    }

    /// Adds a pixel; returns the one it just dropped, if any, so a live drawing can take it back off.
    pub fn add(&mut self, p: Px) -> Option<Px> {
        if self.kept.last() == Some(&p) {
            return None;
        }
        self.kept.push(p);
        let mut dropped = None;
        if std::mem::take(&mut self.elbow) {
            // kept ends a, b (the elbow), c, p.
            let n = self.kept.len();
            let (a, b, c) = (self.kept[n - 4], self.kept[n - 3], self.kept[n - 2]);
            let along = (b.x - a.x) * (p.x - c.x) + (b.y - a.y) * (p.y - c.y);
            if along > 0 {
                dropped = Some(self.kept.remove(n - 3));
            }
        }
        let n = self.kept.len();
        self.elbow = n >= 3 && is_elbow(self.kept[n - 3], self.kept[n - 2], self.kept[n - 1]);
        dropped
    }
}

/// A whole list of connected pixels with the elbows removed.
pub fn pixel_perfect(points: &[Px]) -> Vec<Px> {
    let mut pp = PixelPerfect::new();
    for p in points {
        pp.add(*p);
    }
    pp.kept
}

/// A line between two pixels, as the pixels to paint. With `perfect` the elbows are removed.
pub fn pixel_line(x0: i64, y0: i64, x1: i64, y1: i64, perfect: bool) -> Vec<Px> {
    let line = crate::raster::bresenham(x0, y0, x1, y1);
    if perfect { pixel_perfect(&line) } else { line }
}

/// A pixel brush size through a camera: whole pixels, halves up, never under one.
pub fn pixel_size_through_camera(size: f64, factor: f64) -> i64 {
    let n = 1.0f64.max(js_round(size)) as i64;
    if !(factor > 0.0) || factor == 1.0 {
        return n;
    }
    1.max(js_round(n as f64 * factor) as i64)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BrushShape {
    #[default]
    Square,
    Round,
}

impl BrushShape {
    pub fn of(id: &str) -> BrushShape {
        if id == "round" { BrushShape::Round } else { BrushShape::Square }
    }

    pub fn id(self) -> &'static str {
        match self {
            BrushShape::Square => "square",
            BrushShape::Round => "round",
        }
    }
}

/// One row of a brush footprint: pixels `x0` to `x1` in row `y`, as offsets from the centre pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub y: i64,
    pub x0: i64,
    pub x1: i64,
}

/// The pixels a brush covers around its centre pixel, a row at a time. Even sizes lean up and left.
pub fn brush_spans(size: f64, shape: BrushShape) -> Vec<Span> {
    let n = 1.0f64.max(js_round(size)) as i64;
    let lo = -((n - 1) / 2);
    let c = (n - 1) as f64 / 2.0;
    let r2 = (n as f64 / 2.0) * (n as f64 / 2.0) - 0.5;
    let round = shape == BrushShape::Round && n > 2;
    (0..n)
        .map(|j| {
            let (mut i0, mut i1) = (0i64, n - 1);
            if round {
                let dj = (j as f64 - c) * (j as f64 - c);
                let inside = |i: i64| (i as f64 - c) * (i as f64 - c) + dj <= r2;
                let d = (r2 - dj).max(0.0).sqrt();
                i0 = 0.max((c - d).ceil() as i64);
                i1 = (n - 1).min((c + d).floor() as i64);
                while i0 > 0 && inside(i0 - 1) {
                    i0 -= 1;
                }
                while i0 <= i1 && !inside(i0) {
                    i0 += 1;
                }
                while i1 < n - 1 && inside(i1 + 1) {
                    i1 += 1;
                }
                while i1 >= i0 && !inside(i1) {
                    i1 -= 1;
                }
            }
            Span { y: lo + j, x0: lo + i0, x1: lo + i1 }
        })
        .collect()
}

/// Which way an even sized brush sits round the pointer's pixel. A brush of 2 has no middle pixel, so the pointer's pixel is one of its
/// four: the lower right one in Aseprite and Piskel (the brush reaches up and left), the upper left one in Frameling until now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EvenAnchor {
    UpperLeft,
    #[default]
    LowerRight,
}

impl EvenAnchor {
    pub fn id(self) -> &'static str {
        match self {
            EvenAnchor::UpperLeft => "upper-left",
            EvenAnchor::LowerRight => "lower-right",
        }
    }
    pub fn of(id: &str) -> Option<EvenAnchor> {
        match id {
            "upper-left" => Some(EvenAnchor::UpperLeft),
            "lower-right" => Some(EvenAnchor::LowerRight),
            _ => None,
        }
    }
}

/// `brush_spans` with the even size placed as `anchor` says. Odd sizes are centred either way, and so is a brush of 1.
pub fn brush_spans_at(size: f64, shape: BrushShape, anchor: EvenAnchor) -> Vec<Span> {
    let mut spans = brush_spans(size, shape);
    let n = 1.0f64.max(js_round(size)) as i64;
    if anchor == EvenAnchor::LowerRight && n % 2 == 0 {
        for sp in &mut spans {
            sp.y -= 1;
            sp.x0 -= 1;
            sp.x1 -= 1;
        }
    }
    spans
}

/// The pixels a brush covers around its centre pixel, as offsets.
pub fn brush_offsets(size: f64, shape: BrushShape) -> Vec<Px> {
    let mut out = Vec::new();
    for s in brush_spans(size, shape) {
        for x in s.x0..=s.x1 {
            out.push(px(x, s.y));
        }
    }
    out
}

/// Document position to the art pixel it falls in.
pub fn doc_to_pixel(x: f64, y: f64, pixel_size: f64) -> Px {
    px((x / pixel_size).floor() as i64, (y / pixel_size).floor() as i64)
}

/// The zoom presets of keys 1 to 6, as Aseprite has them, in percent of an art pixel (`ART_ZOOM_PRESETS`, `src/pixel/units.ts`).
pub const ART_ZOOM_PRESETS: [u32; 6] = [100, 200, 400, 800, 1600, 3200];

/// The zoom that shows each art pixel `percent` percent as big (`zoomForArtPercent`).
pub fn zoom_for_art_percent(percent: f64, pixel: f64) -> f64 {
    percent / 100.0 / pixel.max(1.0)
}
