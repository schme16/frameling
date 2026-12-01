//! What is behind and around the picture: the canvas colour, the page's shadow, and the soft checkerboard that shows through a
//! page with no background colour (`.cv-root`, `.cv-stage` and `.cv-checker` in `src/canvas/canvas.css`).
//!
//! All of it is plain ops in the window's device pixels, drawn by the same Vello pass as the picture, so the window is one opaque
//! texture and egui only has to show it.

use fl_render::scene::{Op, Paint};
use kurbo::{Affine, BezPath, Rect, RoundedRect, Shape};
use vello::peniko::color::{AlphaColor, Srgb};
use vello::peniko::Fill;

/// The theme colours the canvas area uses, as 0 to 255 sRGB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasColours {
    /// `--canvas-bg`: round the page.
    pub canvas_bg: [u8; 3],
    /// `--raised`: what a board without a background shows (under its faint checkerboard).
    pub raised: [u8; 3],
    /// The two checkerboard colours: the page's `--text` mixed 9% and 4% into `--raised`.
    pub check_a: [u8; 3],
    pub check_b: [u8; 3],
    /// `--stage-shadow`: the shadow's colour and its strength (0 to 1).
    pub shadow: [u8; 3],
    pub shadow_alpha: f64,
    /// The pattern the theme scatters round the page (Preferences > Textures), if it has one and they are on.
    pub surround: Option<super::surround::Surround>,
}

impl CanvasColours {
    /// The colours from the theme tokens (`canvas-bg`, `raised` and `text`), and whether the theme is dark (a dark theme's shadow is
    /// black and strong, a light one's is the text colour and faint, as `stage-shadow` makes it).
    pub fn from_tokens(canvas_bg: [u8; 3], raised: [u8; 3], text: [u8; 3], dark: bool) -> CanvasColours {
        CanvasColours { canvas_bg, raised, check_a: mix(text, raised, 0.09), check_b: mix(text, raised, 0.04), shadow: if dark { [0, 0, 0] } else { text }, shadow_alpha: if dark { 0.45 } else { 0.18 }, surround: None }
    }
}

impl Default for CanvasColours {
    /// Midnight Sketchbook, the theme Frameling starts in.
    fn default() -> Self {
        CanvasColours::from_tokens([0x12, 0x10, 0x19], [0x32, 0x2d, 0x43], [0xf4, 0xef, 0xe6], true)
    }
}

/// CSS `color-mix(in srgb, a p%, b)`: `p` of `a` and the rest `b`, rounded to whole numbers.
pub fn mix(a: [u8; 3], b: [u8; 3], p: f64) -> [u8; 3] {
    let m = |x: u8, y: u8| (x as f64 * p + y as f64 * (1.0 - p)).round() as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
}

pub fn colour([r, g, b]: [u8; 3], alpha: f64) -> AlphaColor<Srgb> {
    AlphaColor::new([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, alpha.clamp(0.0, 1.0) as f32])
}

/// A closed polygon through points, taken through a matrix.
pub fn polygon(pts: &[(f64, f64)], m: &Affine) -> BezPath {
    let mut p = BezPath::new();
    for (k, &(x, y)) in pts.iter().enumerate() {
        let q = *m * kurbo::Point::new(x, y);
        if k == 0 { p.move_to(q) } else { p.line_to(q) }
    }
    p.close_path();
    p
}

/// A rectangle (x, y, w, h) as a path through a matrix.
pub fn rect_path(x: f64, y: f64, w: f64, h: f64, m: &Affine) -> BezPath {
    polygon(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], m)
}

/// The shadow as bands: `(how far out the band reaches past the shadow's edge, in CSS pixels, its alpha)`, furthest first. Each band
/// is drawn over the last, so together they make the soft falloff of a blurred box (`0 6px 30px`: the blur is 30 pixels, a Gaussian
/// of half that). The strength at a distance is `alpha * (1 - Phi(d / sigma))`, the bands' own alphas are worked out so the layers
/// add up to exactly that.
pub fn shadow_bands(alpha: f64, blur: f64) -> Vec<(f64, f64)> {
    let sigma = blur / 2.0;
    let bands = 24usize;
    let (from, to) = (-sigma * 0.6, sigma * 3.0);
    let step = (to - from) / bands as f64;
    // The target strength at the middle of each band, inside out.
    let target = |d: f64| alpha * (1.0 - normal_cdf(d / sigma));
    let mut out = Vec::with_capacity(bands);
    let mut covered_outside = 0.0f64;
    for k in (0..bands).rev() {
        let reach = from + step * (k as f64 + 1.0);
        let t = target(reach - step / 2.0).max(covered_outside);
        // 1 - t = (1 - covered_outside) * (1 - a)
        let a = if covered_outside >= 1.0 { 0.0 } else { 1.0 - (1.0 - t) / (1.0 - covered_outside) };
        out.push((reach, a.clamp(0.0, 1.0)));
        covered_outside = t;
    }
    out
}

/// The standard normal's cumulative distribution (Abramowitz and Stegun 7.1.26, good to 1.5e-7).
fn normal_cdf(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.3275911 * (x.abs() / std::f64::consts::SQRT_2));
    let poly = t * (0.254829592 + t * (-0.284496736 + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
    let erf = 1.0 - poly * (-(x * x) / 2.0).exp();
    if x >= 0.0 { 0.5 * (1.0 + erf) } else { 0.5 * (1.0 - erf) }
}

/// The ops behind the picture: the canvas colour over the whole window, then the page's shadow, then the page's own backing (so a
/// page with a see-through background shows the canvas colour, as the shadow is only outside the page).
///
/// `page` is the page's rectangle in the turn box's device pixels, `to_view` takes the box to the window, `window` is the window's
/// size in device pixels and `dpr` the screen scaling (the shadow's offset and blur are CSS pixels).
pub fn backdrop_ops(c: &CanvasColours, page: Rect, to_view: &Affine, window: (f64, f64), dpr: f64) -> Vec<Op> {
    let mut ops = Vec::new();
    let fill = |path: BezPath, paint: AlphaColor<Srgb>| Op::Fill { path: path.into(), rule: Fill::NonZero, paint: Paint::Solid(paint) };
    ops.push(fill(Rect::new(0.0, 0.0, window.0, window.1).to_path(0.1), colour(c.canvas_bg, 1.0)));
    if let Some(s) = &c.surround {
        ops.extend(super::surround::surround_ops(s, window, dpr));
    }
    let shifted = page + kurbo::Vec2::new(0.0, 6.0 * dpr);
    for (reach, a) in shadow_bands(c.shadow_alpha, 30.0) {
        if a <= 0.0 {
            continue;
        }
        let e = reach * dpr;
        let r = Rect::new(shifted.x0 - e, shifted.y0 - e, shifted.x1 + e, shifted.y1 + e);
        // Past the edge a blurred box is round at the corners; inside it, square.
        let path = if e > 0.5 { RoundedRect::from_rect(r, e).to_path(0.1) } else { r.to_path(0.1) };
        ops.push(fill(*to_view * path, colour(c.shadow, a)));
    }
    ops.push(fill(*to_view * page.to_path(0.1), colour(c.canvas_bg, 1.0)));
    ops
}

/// The checkerboard over the page: `check_b` all over, and `check_a` on two of the four quarters of each 16 pixel tile (top right and
/// bottom left), tiles starting at the page's top left. Only the part that shows in the window is made.
pub fn checker_ops(c: &CanvasColours, page: Rect, to_view: &Affine, window: (f64, f64), dpr: f64) -> Vec<Op> {
    let mut ops = vec![Op::Fill { path: (*to_view * page.to_path(0.1)).into(), rule: Fill::NonZero, paint: Paint::Solid(colour(c.check_b, 1.0)) }];
    // The part of the page the window shows, in the box.
    let back = to_view.inverse();
    let corners = [(0.0, 0.0), (window.0, 0.0), (window.0, window.1), (0.0, window.1)].map(|(x, y)| back * kurbo::Point::new(x, y));
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in corners {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    let (x0, y0, x1, y1) = (x0.max(page.x0), y0.max(page.y0), x1.min(page.x1), y1.min(page.y1));
    if x1 <= x0 || y1 <= y0 {
        return ops;
    }
    let tile = 16.0 * dpr;
    let half = tile / 2.0;
    let (i0, i1) = (((x0 - page.x0) / tile).floor() as i64, ((x1 - page.x0) / tile).ceil() as i64);
    let (j0, j1) = (((y0 - page.y0) / tile).floor() as i64, ((y1 - page.y0) / tile).ceil() as i64);
    let mut path = BezPath::new();
    let mut square = |x: f64, y: f64| {
        // Cut to what shows, so the squares at the edge don't spill off the page.
        let (ax, ay, bx, by) = (x.max(page.x0), y.max(page.y0), (x + half).min(page.x1), (y + half).min(page.y1));
        if bx > ax && by > ay {
            for (k, (px, py)) in [(ax, ay), (bx, ay), (bx, by), (ax, by)].into_iter().enumerate() {
                let q = *to_view * kurbo::Point::new(px, py);
                if k == 0 { path.move_to(q) } else { path.line_to(q) }
            }
            path.close_path();
        }
    };
    for j in j0..j1 {
        for i in i0..i1 {
            let (tx, ty) = (page.x0 + i as f64 * tile, page.y0 + j as f64 * tile);
            square(tx + half, ty);
            square(tx, ty + half);
        }
    }
    ops.push(Op::Fill { path: path.into(), rule: Fill::NonZero, paint: Paint::Solid(colour(c.check_a, 1.0)) });
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checker_colours_are_the_mix_the_css_makes() {
        let c = CanvasColours::default();
        // 9% of #f4efe6 into #322d43
        assert_eq!(c.check_a, [67, 62, 82]);
        assert_eq!(c.check_b, [58, 53, 74]);
    }

    #[test]
    fn the_shadow_falls_off_and_adds_up() {
        let bands = shadow_bands(0.45, 30.0);
        assert_eq!(bands.len(), 24);
        // furthest first, getting wider inwards as stronger
        assert!(bands.windows(2).all(|w| w[0].0 > w[1].0));
        // the layers add up to the strength at the innermost band: about 0.45 * (1 - Phi(-0.6 sigma / sigma))
        let kept: f64 = bands.iter().fold(1.0, |k, (_, a)| k * (1.0 - a));
        let total = 1.0 - kept;
        assert!((total - 0.45 * normal_cdf(0.6 + 0.0)).abs() < 0.05, "{total}");
        assert!(bands.iter().all(|(_, a)| (0.0..=1.0).contains(a)));
    }

    #[test]
    fn the_checker_covers_only_the_page() {
        let page = Rect::new(100.0, 50.0, 300.0, 250.0);
        let ops = checker_ops(&CanvasColours::default(), page, &Affine::IDENTITY, (1000.0, 800.0), 1.0);
        assert_eq!(ops.len(), 2);
        let Op::Fill { path, .. } = &ops[1] else { panic!() };
        let b = path.bounding_box();
        assert!(b.x0 >= 100.0 && b.y0 >= 50.0 && b.x1 <= 300.0 && b.y1 <= 250.0, "{b:?}");
    }
}
