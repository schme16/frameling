//! Tipped lines as the plain shapes they are drawn and exported as (the work is in `tip_shapes`). A port of the pure parts
//! of `src/core/tips.ts`; the per-line cache is the caller's job. The line's outline comes in as a function.

use crate::tip_shapes::{OutlineFn, tip_shapes};
use fl_format::types::{Shape, StrokeShape};

/// A line with Paper tooth switched on is drawn as pigment on paper straight from its points, so it is not swapped for shapes.
pub fn on_paper(s: &StrokeShape) -> bool {
    s.effects.as_ref().is_some_and(|e| e.iter().any(|e| e.kind.as_str() == "tooth" && e.on != Some(false)))
}

/// A tipped line with an effect of its own (a matte finish, a blur) stays one line, so the effect runs on the whole of it;
/// drawing it swaps in its shapes inside the effect.
pub fn keeps_line(s: &StrokeShape) -> bool {
    on_paper(s) || s.effects.as_ref().is_some_and(|e| e.iter().any(|e| e.on != Some(false)))
}

/// The shapes a line with a tip is made of, or `None` for a plain line (or one with too little to draw).
pub fn stroke_parts(s: &StrokeShape, outline_of: OutlineFn) -> Option<Vec<Shape>> {
    if s.brush.tip.is_none() {
        return None;
    }
    tip_shapes(s, outline_of)
}

/// The shapes of a vector drawing with every tipped line swapped for its shapes. `None` when there are no tipped lines
/// to swap (the drawing stays as it is).
pub fn with_tips(shapes: &[Shape], outline_of: OutlineFn) -> Option<Vec<Shape>> {
    let swaps = |s: &Shape| matches!(s, Shape::Stroke(l) if l.brush.tip.is_some() && !keeps_line(l));
    if !shapes.iter().any(swaps) {
        return None;
    }
    let mut out = Vec::new();
    for s in shapes {
        let parts = match s {
            Shape::Stroke(l) if swaps(s) => stroke_parts(l, outline_of),
            _ => None,
        };
        match parts {
            Some(p) => out.extend(p),
            None => out.push(s.clone()),
        }
    }
    Some(out)
}
