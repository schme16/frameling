//! What each golden case is held to when drawn by Vello. cases.json holds first guesses in four tiers; these are tuned to what
//! vello_cpu draws, in tiers (exact, gentle edges, edges, blends, and a few cases with their own), so a regression shows and a real difference cannot hide.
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
    "folder-nested",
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
        // A layer clipped to a circle-ish base, or a mask with a circle-ish drawing: the edges are curves (as in the edge tier)
        // and the clipped or masked art has square corners that land on the same pixels, so only the curve's edge differs, by
        // up to 25 of 255 here (half a pixel of Skia's rough curve cutting). Nothing may reach 64, and the mean stays small.
        "blend-clip-to-below" | "blend-mask-show" | "blend-mask-hide" => Limits { tol: Tolerance { max_channel: 32, max_share: 0.0 }, max_mean: 0.5 },
        // The 20 layer blend modes are drawn over flat colour bands and a ramp whose edges sit on the pixel grid, so the only
        // difference is rounding: Skia's 8-bit blend arithmetic against ours, a level or two on most pixels (5 at the worst, in
        // Colour burn, which divides by a small number). The tier is the gap between "rounding" (4 at its widest in the exact
        // tier) and the first real error, a wrong mode or a wrong share of alpha, which is dozens of levels.
        m if m.starts_with("blend-") => Limits { tol: Tolerance { max_channel: 8, max_share: 0.0 }, max_mean: 0.5 },
        // Effects (`fx`). The soft ones: Skia's blur is three box blurs where ours is a true gaussian (the card's way, halved first for a wide
        // one), so a soft edge differs by a few levels everywhere it is soft: 9 to 16 of 255 at the worst, about 1.5 on average over a
        // picture that is mostly edge. Nothing near a real error (a radius that is off by a pixel is 30 or more).
        "fx-blur" | "fx-blur-wide" | "fx-blur-scale-2" | "fx-glow" | "fx-glow-strong" | "fx-mask-soft" | "fx-animated-blur-f4" | "fx-animated-blur-f8" | "fx-folder" => Limits { tol: Tolerance { max_channel: 24, max_share: 0.0 }, max_mean: 2.0 },
        // Pixelate: Skia shrinks the picture with a mip chain and a bilinear filter, which spreads a square's colour into its neighbours a
        // little (a faint column beside an edge). Ours does the same (the picture halved to nearly the square's size, then a bilinear look
        // at each square's middle), so it is within 9 of 255 on the 10 px squares and 2 on average (it was 27 and 7 with the plain average of
        // each square). A grid that was a pixel out or a square that was the wrong one is far more. Squares that do not land on whole pixels
        // (7 px at scale 1.5) also put single rows and columns on the other side of a boundary, a few hundred pixels of 28,000.
        "fx-pixelate" => Limits { tol: Tolerance { max_channel: 12, max_share: 0.0 }, max_mean: 3.0 },
        "fx-pixelate-odd" => Limits { tol: Tolerance { max_channel: 200, max_share: 0.03 }, max_mean: 5.0 },
        // Effects inside a symbol: today's renderer composes the symbol in its own space at a scale it rounds up to a quarter step, runs the
        // effects there, then lays that picture on turned and grown (resampled, so everything is a little softer, and an outline or a shadow on a
        // turned copy lands half a pixel differently). Ours runs them on the view with the copy's turn put into the shadow's offset and the
        // effects' angles. 58 of 255 at the worst on a turned, grown copy, on edges only; 1.4 on average.
        "fx-symbol" => Limits { tol: Tolerance { max_channel: 64, max_share: 0.01 }, max_mean: 2.0 },
        // Paper tooth on a layer: the paper decides what each pixel keeps from the picture's own see-through, so a pixel on a shape's edge,
        // where the edge's see-through differs by a third of the range, keeps a different share of its colour (up to 90 of 255 on a dozen pixels).
        "fx-tooth-layer" => Limits { tol: Tolerance { max_channel: 100, max_share: 0.002 }, max_mean: 1.0 },
        // The rest of the effects share the maths of the page's own kernels, so what differs is the edge of the shapes under them (a third
        // of the range, as in the edge tier) and, in Colour adjust and Dark corners, a level of rounding.
        n if n.starts_with("fx-") => Limits { tol: Tolerance { max_channel: 32, max_share: 0.0005 }, max_mean: 1.0 },
        // Particles: many small shapes, so a lot of edge, but each is a plain fill, a thin line or a soft puff, so the difference is only the edge
        // smoothing (Skia's against ours): up to 24 of 255 on a twinkle, 185 on thin snowflake lines (a one pixel line is all edge), a level or
        // two on a soft puff. Each case is held a little above what it measures, so a particle a quarter pixel out, or the wrong size or
        // colour, shows. The pictures with soft puffs have a mean of about a half because every puff's rim is long and faint.
        "particles-looks-f4" => Limits { tol: Tolerance { max_channel: 80, max_share: 0.0005 }, max_mean: 0.7 },
        "particles-looks-f10" => Limits { tol: Tolerance { max_channel: 72, max_share: 0.0005 }, max_mean: 0.8 },
        "particles-looks-f18" => Limits { tol: Tolerance { max_channel: 100, max_share: 0.001 }, max_mean: 0.6 },
        "particles-sparkle-f2" => Limits { tol: Tolerance { max_channel: 32, max_share: 0.0 }, max_mean: 0.25 },
        "particles-sparkle-f8" => Limits { tol: Tolerance { max_channel: 16, max_share: 0.0 }, max_mean: 0.04 },
        "particles-smoke-f0" | "particles-smoke-f12" => Limits { tol: Tolerance { max_channel: 16, max_share: 0.0 }, max_mean: 0.8 },
        "particles-rain-f0" | "particles-rain-f6" => Limits { tol: Tolerance { max_channel: 24, max_share: 0.0 }, max_mean: 0.12 },
        "particles-snow-f0" | "particles-snow-f12" => Limits { tol: Tolerance { max_channel: 200, max_share: 0.002 }, max_mean: 1.0 },
        "particles-confetti-f3" | "particles-confetti-f12" => Limits { tol: Tolerance { max_channel: 64, max_share: 0.0 }, max_mean: 0.3 },
        "particles-dust-f0" | "particles-dust-f12" => Limits { tol: Tolerance { max_channel: 8, max_share: 0.0 }, max_mean: 0.01 },
        "particles-transform-f3" => Limits { tol: Tolerance { max_channel: 16, max_share: 0.0 }, max_mean: 0.05 },
        "particles-transform-f9" => Limits { tol: Tolerance { max_channel: 16, max_share: 0.0 }, max_mean: 0.06 },
        "particles-transform-f20" => Limits { tol: Tolerance { max_channel: 12, max_share: 0.0 }, max_mean: 0.02 },
        "particles-symbol-f3" => Limits { tol: Tolerance { max_channel: 32, max_share: 0.0 }, max_mean: 0.08 },
        "particles-symbol-f9" => Limits { tol: Tolerance { max_channel: 32, max_share: 0.0 }, max_mean: 0.1 },
        "particles-showcase-f14" => Limits { tol: Tolerance { max_channel: 80, max_share: 0.0005 }, max_mean: 0.6 },
        "particles-quiet-f3" | "particles-quiet-f9" => Limits { tol: Tolerance { max_channel: 8, max_share: 0.0 }, max_mean: 0.02 },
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
