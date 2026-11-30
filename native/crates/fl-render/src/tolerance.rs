//! What each golden case is held to when drawn by Vello. cases.json holds first guesses in four tiers; these are tuned to what
//! vello_cpu draws, in four tiers (exact, gentle edges, edges, and two cases with their own), so a regression shows and a real difference cannot hide.
//!
//! Why there is a tier that allows any difference at all: the goldens are Skia's anti-aliasing and Skia's curve cutting, which
//! are not exact. Against an 8x supersampled picture of the same document, Canvas2D's curved edges are off by 0.2 to 0.7 of 255 on
//! average (and by up to 60 on single pixels where a curve is cut coarsely), and Vello, with curves cut finely by the builder, by
//! 0.03 to 0.15. So an edge pixel can differ from the golden by a third of its range without anything being wrong; a *shifted*
//! edge (half a pixel or more) shows as many pixels beyond 64, which is what the share limit catches.

use crate::golden::{Case, Tolerance};

/// A case's limits: the per-pixel and share limit of [`Tolerance`], and a ceiling on the mean difference over the picture.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub tol: Tolerance,
    pub max_mean: f64,
}

/// Cases with no curved or slanted edges to anti-alias (flat colours, gradients, whole-layer opacity, straight edges on the pixel
/// grid): they match to within the rounding of 8-bit colour (gradient dither, a layer's opacity applied once).
const EXACT: &[&str] = &[
    "path-evenodd-holes",
    "path-opposite-winding",
    "stroke-flat-caps",
    "gradient-",
    "layer-",
    "cel-offset",
    "blend-normal",
    "folder-opacity",
    "folder-hidden",
    "symbol-play-modes-f1",
    "tween-classic-f0",
    "tween-classic-f6",
    "tween-cel-offset-f2",
    "repeat-grid",
    "repeat-ring-fan",
    "background-colour",
    "background-off",
    "scale-2-gradient",
    "scale-2-layer-opacity",
    "pixel-",
    "tilemap-",
];

/// Cases with short, nearly straight or small edges, where the difference from Skia stays under a tenth of the range.
const GENTLE: &[&str] = &[
    "fill-shape",
    "fill-shape-hole",
    "linestyle-dash",
    "linestyle-caps",
    "linestyle-joins",
    "linestyle-arrows",
    "linestyle-widths",
    "tip-stamp-star",
    "tip-nib",
    "tip-watercolour",
    "tween-classic-",
    "tween-linear-path-",
    "tween-shape-",
    "repeat-mirror-point",
    "background-transparent",
];

/// The limits for a case.
pub fn limits_for(c: &Case) -> Limits {
    let n = c.name.as_str();
    if EXACT.iter().any(|e| n == *e || (e.ends_with('-') && n.starts_with(e))) {
        return Limits { tol: Tolerance { max_channel: 4, max_share: 0.0 }, max_mean: 1.0 };
    }
    if GENTLE.iter().any(|e| n == *e || (e.ends_with('-') && n.starts_with(e))) {
        return Limits { tol: Tolerance { max_channel: 32, max_share: 0.0005 }, max_mean: 0.5 };
    }
    match n {
        // Skia measures the length of a curve roughly, so dashes round a circle drift by up to half a pixel by the far side.
        "linestyle-closed-dash" => Limits { tol: Tolerance { max_channel: 112, max_share: 0.001 }, max_mean: 1.2 },
        // Thousands of hairs: a lot of edge.
        "tip-bristle" => Limits { tol: Tolerance { max_channel: 64, max_share: 0.003 }, max_mean: 1.5 },
        _ => Limits { tol: Tolerance { max_channel: 64, max_share: 0.003 }, max_mean: 1.0 },
    }
}

/// The per-pixel tolerance for a case (see [`limits_for`]).
pub fn tolerance_for(c: &Case) -> Tolerance {
    limits_for(c).tol
}
