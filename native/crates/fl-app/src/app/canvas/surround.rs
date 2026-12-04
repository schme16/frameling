//! The faint pattern some themes scatter round the page (`.cv-surround` in `src/canvas/canvas.css`): camo shards, strawberry seeds,
//! sock stripes and paw prints. Preferences > Textures turns it off. Which theme has which is `SURROUNDS` in
//! `src/ui/themes/builtIn.ts`; a copy of a theme keeps it (`basedOn`).
//!
//! In the CSS each layer is a flat colour cut out by a tiled picture. Here each layer is one fill of every shape in every tile that
//! shows, with the tiles' shapes read from `assets/surround.json` (made by `scripts/native/surround-extract.cjs` from the CSS, so the
//! two stay the same). A shape that runs off its tile has a twin on the far side, so the tiles are simply drawn side by side.

use super::backdrop::{colour, mix};
use fl_render::scene::{Op, Paint};
use kurbo::{Affine, BezPath, Ellipse, Shape, Stroke, StrokeOpts};
use serde_json::Value;
use std::sync::OnceLock;
use vello::peniko::Fill;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Camo,
    Seeds,
    Socks,
}

/// Which pattern a theme shows round the page, if any: the built-ins that have one, and copies of them.
pub fn kind_for(theme_id: &str, based_on: Option<&str>) -> Option<Kind> {
    let by = |id: &str| match id {
        "glacier-grid" | "ice-camo" => Some(Kind::Camo),
        "strawberry" | "strawberry-night" => Some(Kind::Seeds),
        "puppy-socks" | "kitty-socks" => Some(Kind::Socks),
        _ => None,
    };
    by(theme_id).or_else(|| based_on.and_then(by))
}

/// The theme colours a pattern is mixed from (0 to 255 sRGB).
#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub canvas_bg: [u8; 3],
    pub accent: [u8; 3],
    pub text: [u8; 3],
    pub chosen_bg: [u8; 3],
    pub rose: [u8; 3],
    pub sky: [u8; 3],
    pub light: bool,
}

/// A pattern with its colours worked out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surround {
    pub kind: Kind,
    pub canvas_bg: [u8; 3],
    /// The first and second layer of shapes.
    pub a: [u8; 3],
    pub b: [u8; 3],
    /// Sock stripes: blue, pink and white.
    pub stripes: [[u8; 3]; 3],
    /// A hair of outline round the shapes (the seeds on a light theme).
    pub edge: Option<[u8; 3]>,
}

impl Surround {
    pub fn new(kind: Kind, t: &Tokens) -> Surround {
        let bg = t.canvas_bg;
        let mut s = Surround { kind, canvas_bg: bg, a: bg, b: bg, stripes: [bg; 3], edge: None };
        match kind {
            Kind::Camo => {
                s.a = mix(t.accent, bg, 0.05);
                s.b = mix(t.text, bg, 0.035);
            }
            Kind::Seeds => {
                // The seed's ink: mostly the cream text on a dark theme, so the seeds read as pale flecks; on a light one the yellow,
                // deepened with the berry accent and laid on nearly solid with a hair of outline.
                let (ink, pa, pb) = if t.light { (mix(t.chosen_bg, t.accent, 0.78), 0.84, 0.70) } else { (mix(t.chosen_bg, t.text, 0.25), 0.42, 0.32) };
                s.a = mix(ink, bg, pa);
                s.b = mix(ink, bg, pb);
                if t.light {
                    s.edge = Some(t.accent);
                }
            }
            Kind::Socks => {
                s.a = mix(t.chosen_bg, bg, 0.22);
                s.stripes = [mix(t.sky, bg, 0.07), mix(t.rose, bg, 0.07), mix(t.text, bg, 0.03)];
            }
        }
        s
    }
}

struct Tile {
    w: f64,
    h: f64,
    at: (f64, f64),
    /// Every shape of the tile, each with its place already in the matrix.
    shapes: Vec<(Affine, BezPath)>,
}

fn data() -> &'static [(String, Vec<Tile>)] {
    static D: OnceLock<Vec<(String, Vec<Tile>)>> = OnceLock::new();
    D.get_or_init(|| {
        let v: Value = serde_json::from_str(include_str!("../../../assets/surround.json")).expect("surround.json reads");
        let f = |v: &Value| v.as_f64().unwrap_or(0.0);
        v.as_object().unwrap().iter().map(|(name, p)| {
            let tiles = p["layers"].as_array().unwrap().iter().map(|l| {
                let shapes = l["shapes"].as_array().unwrap().iter().map(|s| {
                    let m: Vec<f64> = s["m"].as_array().unwrap().iter().map(f).collect();
                    let path = match s["d"].as_str() {
                        Some(d) => BezPath::from_svg(d).expect("a shape's path reads"),
                        None => {
                            let e: Vec<f64> = s["e"].as_array().unwrap().iter().map(f).collect();
                            Ellipse::new((e[0], e[1]), (e[2], e[3]), 0.0).to_path(0.05)
                        }
                    };
                    (Affine::new([m[0], m[1], m[2], m[3], m[4], m[5]]), path)
                }).collect();
                Tile { w: f(&l["w"]), h: f(&l["h"]), at: (f(&l["at"][0]), f(&l["at"][1])), shapes }
            }).collect();
            (name.clone(), tiles)
        }).collect()
    })
}

fn tiles_of(kind: Kind) -> &'static [Tile] {
    let name = match kind {
        Kind::Camo => "camo",
        Kind::Seeds => "seeds",
        Kind::Socks => "socks",
    };
    &data().iter().find(|(n, _)| n == name).expect("the pattern is in surround.json").1
}

/// The shapes of one layer over a window of `window` device pixels at `dpr`, as one path.
fn layer_path(t: &Tile, window: (f64, f64), dpr: f64) -> BezPath {
    let (cw, ch) = (window.0 / dpr, window.1 / dpr);
    let mut out = BezPath::new();
    // Tiles near enough to the window to show some of a shape (a shape reaches at most about 20 px past its tile).
    let (i0, i1) = ((((-20.0 - t.at.0) / t.w).floor()) as i64, (((cw + 20.0 - t.at.0) / t.w).ceil()) as i64);
    let (j0, j1) = ((((-20.0 - t.at.1) / t.h).floor()) as i64, (((ch + 20.0 - t.at.1) / t.h).ceil()) as i64);
    for j in j0..j1 {
        for i in i0..i1 {
            let place = Affine::scale(dpr) * Affine::translate((t.at.0 + i as f64 * t.w, t.at.1 + j as f64 * t.h));
            for (m, p) in &t.shapes {
                out.extend((place * *m * p.clone()).elements().iter().copied());
            }
        }
    }
    out
}

/// Sock stripes: soft bands slanting across the window, in the same rhythm as the CSS `repeating-linear-gradient(-35deg, ...)`
/// (blue 0 to 22 px, pink 34 to 56, white 68 to 90, pink 102 to 124, then again every 136 px; the gaps show the canvas colour).
fn stripe_ops(s: &Surround, window: (f64, f64), dpr: f64) -> Vec<Op> {
    let (w, h) = (window.0 / dpr, window.1 / dpr);
    let a = (-35.0f64).to_radians();
    let dir = (a.sin(), -a.cos());
    let len = (w * a.sin()).abs() + (h * a.cos()).abs();
    let start = (w / 2.0 - dir.0 * len / 2.0, h / 2.0 - dir.1 * len / 2.0);
    let perp = (-dir.1, dir.0);
    let big = w.hypot(h);
    let bands: [(f64, f64, usize); 4] = [(0.0, 22.0, 0), (34.0, 56.0, 1), (68.0, 90.0, 2), (102.0, 124.0, 1)];
    let mut by_colour: [BezPath; 3] = Default::default();
    let mut base = 0.0;
    while base < len {
        for (t0, t1, c) in bands {
            let (a0, a1) = (base + t0, base + t1);
            if a0 > len {
                continue;
            }
            let at = |t: f64, side: f64| ((start.0 + dir.0 * t + perp.0 * side * big) * dpr, (start.1 + dir.1 * t + perp.1 * side * big) * dpr);
            let pts = [at(a0, -1.0), at(a1, -1.0), at(a1, 1.0), at(a0, 1.0)];
            let p = &mut by_colour[c];
            for (k, (x, y)) in pts.into_iter().enumerate() {
                if k == 0 { p.move_to((x, y)) } else { p.line_to((x, y)) }
            }
            p.close_path();
        }
        base += 136.0;
    }
    by_colour.into_iter().enumerate().map(|(i, p)| Op::Fill { path: p.into(), rule: Fill::NonZero, paint: Paint::Solid(colour(s.stripes[i], 1.0)) }).collect()
}

/// The pattern as ops over the canvas colour, in the window's device pixels. Nothing else is drawn under it but the canvas colour.
pub fn surround_ops(s: &Surround, window: (f64, f64), dpr: f64) -> Vec<Op> {
    let mut ops = Vec::new();
    if s.kind == Kind::Socks {
        ops.extend(stripe_ops(s, window, dpr));
    }
    let layers = tiles_of(s.kind);
    let paths: Vec<BezPath> = layers.iter().map(|t| layer_path(t, window, dpr)).collect();
    // A hair of outline round the shapes, under them (the CSS lays a faint drop shadow round the lot).
    if let Some(edge) = s.edge {
        for p in &paths {
            let outline = kurbo::stroke(p.iter(), &Stroke::new(1.1 * dpr), &StrokeOpts::default(), 0.1);
            ops.push(Op::Fill { path: outline.into(), rule: Fill::NonZero, paint: Paint::Solid(colour(edge, 0.55)) });
        }
    }
    for (k, p) in paths.into_iter().enumerate() {
        let c = if k == 0 { s.a } else { s.b };
        ops.push(Op::Fill { path: p.into(), rule: Fill::NonZero, paint: Paint::Solid(colour(c, 1.0)) });
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(light: bool) -> Tokens {
        Tokens { canvas_bg: [0x20, 0x10, 0x18], accent: [0xff, 0x5a, 0x7a], text: [0xf4, 0xef, 0xe6], chosen_bg: [0xff, 0xc8, 0x40], rose: [0xf0, 0x90, 0xa0], sky: [0x90, 0xc0, 0xf0], light }
    }

    #[test]
    fn the_tiles_hold_every_shape_the_css_has() {
        let n = |k| tiles_of(k).iter().map(|t| t.shapes.len()).collect::<Vec<_>>();
        assert_eq!(n(Kind::Camo), vec![22, 19]);
        assert_eq!(n(Kind::Seeds), vec![26, 16]);
        assert_eq!(n(Kind::Socks), vec![25]);
    }

    #[test]
    fn built_in_themes_and_their_copies_pick_their_pattern() {
        assert_eq!(kind_for("strawberry", None), Some(Kind::Seeds));
        assert_eq!(kind_for("my-1", Some("ice-camo")), Some(Kind::Camo));
        assert_eq!(kind_for("kitty-socks", None), Some(Kind::Socks));
        assert_eq!(kind_for("moonlit-pond", None), None);
        assert_eq!(kind_for("my-2", Some("moonlit-pond")), None);
    }

    #[test]
    fn colours_are_the_mixes_the_css_makes() {
        // Camo: accent 5% and text 3.5% into the canvas colour.
        let c = Surround::new(Kind::Camo, &toks(false));
        assert_eq!(c.a, mix([0xff, 0x5a, 0x7a], [0x20, 0x10, 0x18], 0.05));
        assert_eq!(c.b, mix([0xf4, 0xef, 0xe6], [0x20, 0x10, 0x18], 0.035));
        // Seeds on a light theme are laid on nearly solid with a hair of outline; on a dark one they are faint and have none.
        let dark = Surround::new(Kind::Seeds, &toks(false));
        let light = Surround::new(Kind::Seeds, &toks(true));
        assert!(dark.edge.is_none() && light.edge.is_some());
        let lum = |c: [u8; 3]| c[0] as u32 + c[1] as u32 + c[2] as u32;
        assert!(lum(light.a) > lum(light.b), "the first seed layer is the stronger");
    }

    #[test]
    fn the_pattern_fills_the_window_and_stays_in_it() {
        for kind in [Kind::Camo, Kind::Seeds, Kind::Socks] {
            let s = Surround::new(kind, &toks(true));
            let ops = surround_ops(&s, (1600.0, 900.0), 1.0);
            assert!(ops.len() >= 2);
            for op in &ops {
                let Op::Fill { path, .. } = op else { panic!() };
                let b = path.bounding_box();
                assert!(b.x1 > 0.0 && b.y1 > 0.0, "{kind:?} {b:?}");
                if kind != Kind::Socks {
                    assert!(b.x0 > -300.0 && b.y0 > -300.0 && b.x1 < 1900.0 && b.y1 < 1200.0, "{kind:?} {b:?}");
                }
            }
        }
    }
}
