//! The scene description every engine in the bake-off draws, and the harness around it.
//!
//! A scene is a list of ops in Canvas2D terms (fill, stroke, image, layer group) so each engine is given exactly the
//! same drawing, and the Chromium reference page reads the same JSON.

pub mod gen;
pub mod harness;

use serde::{Deserialize, Serialize};

/// Canvas2D matrix: x' = a x + c y + e, y' = b x + d y + f.
pub type Xf = [f64; 6];
pub const IDENT: Xf = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `m1` after `m2` (m2 is applied to the point first), the same as ctx.transform on top of the current matrix.
pub fn mul(m1: &Xf, m2: &Xf) -> Xf {
    [
        m1[0] * m2[0] + m1[2] * m2[1],
        m1[1] * m2[0] + m1[3] * m2[1],
        m1[0] * m2[2] + m1[2] * m2[3],
        m1[1] * m2[2] + m1[3] * m2[3],
        m1[0] * m2[4] + m1[2] * m2[5] + m1[4],
        m1[1] * m2[4] + m1[3] * m2[5] + m1[5],
    ]
}

pub fn translate(x: f64, y: f64) -> Xf {
    [1.0, 0.0, 0.0, 1.0, x, y]
}
pub fn scale(sx: f64, sy: f64) -> Xf {
    [sx, 0.0, 0.0, sy, 0.0, 0.0]
}
pub fn rotate(a: f64) -> Xf {
    let (s, c) = a.sin_cos();
    [c, s, -s, c, 0.0, 0.0]
}

/// Straight (not premultiplied) sRGB colour, 0 to 1.
pub type Rgba = [f32; 4];

pub fn hex(h: u32, a: f32) -> Rgba {
    [((h >> 16) & 255) as f32 / 255.0, ((h >> 8) & 255) as f32 / 255.0, (h & 255) as f32 / 255.0, a]
}

/// Path commands as one char each (M L Q C Z) and a flat list of numbers.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Path {
    pub c: String,
    pub p: Vec<f64>,
}

impl Path {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn m(mut self, x: f64, y: f64) -> Self {
        self.c.push('M');
        self.p.extend([x, y]);
        self
    }
    pub fn l(mut self, x: f64, y: f64) -> Self {
        self.c.push('L');
        self.p.extend([x, y]);
        self
    }
    pub fn q(mut self, cx: f64, cy: f64, x: f64, y: f64) -> Self {
        self.c.push('Q');
        self.p.extend([cx, cy, x, y]);
        self
    }
    pub fn cu(mut self, c1x: f64, c1y: f64, c2x: f64, c2y: f64, x: f64, y: f64) -> Self {
        self.c.push('C');
        self.p.extend([c1x, c1y, c2x, c2y, x, y]);
        self
    }
    pub fn z(mut self) -> Self {
        self.c.push('Z');
        self
    }
    pub fn rect(self, x: f64, y: f64, w: f64, h: f64) -> Self {
        self.m(x, y).l(x + w, y).l(x + w, y + h).l(x, y + h).z()
    }
    /// Counter-clockwise or clockwise rectangle, to build holes under the nonzero rule.
    pub fn rect_rev(self, x: f64, y: f64, w: f64, h: f64) -> Self {
        self.m(x, y).l(x, y + h).l(x + w, y + h).l(x + w, y).z()
    }
    pub fn circle(self, cx: f64, cy: f64, r: f64) -> Self {
        let k = 0.5522847498 * r;
        self.m(cx + r, cy)
            .cu(cx + r, cy + k, cx + k, cy + r, cx, cy + r)
            .cu(cx - k, cy + r, cx - r, cy + k, cx - r, cy)
            .cu(cx - r, cy - k, cx - k, cy - r, cx, cy - r)
            .cu(cx + k, cy - r, cx + r, cy - k, cx + r, cy)
            .z()
    }
    pub fn circle_rev(self, cx: f64, cy: f64, r: f64) -> Self {
        let k = 0.5522847498 * r;
        self.m(cx + r, cy)
            .cu(cx + r, cy - k, cx + k, cy - r, cx, cy - r)
            .cu(cx - k, cy - r, cx - r, cy - k, cx - r, cy)
            .cu(cx - r, cy + k, cx - k, cy + r, cx, cy + r)
            .cu(cx + k, cy + r, cx + r, cy + k, cx + r, cy)
            .z()
    }
    pub fn poly(mut self, pts: &[(f64, f64)]) -> Self {
        for (i, &(x, y)) in pts.iter().enumerate() {
            self = if i == 0 { self.m(x, y) } else { self.l(x, y) };
        }
        self.z()
    }
    /// Closed smooth curve through the points: quadratic through midpoints, the way `outlinePath` does in render.ts.
    pub fn smooth_closed(mut self, pts: &[(f64, f64)]) -> Self {
        let n = pts.len();
        if n < 4 {
            return self.poly(pts);
        }
        self = self.m(pts[0].0, pts[0].1);
        for i in 0..n {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            self = self.q(a.0, a.1, (a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        }
        self.z()
    }
    pub fn append(mut self, o: &Path) -> Self {
        self.c.push_str(&o.c);
        self.p.extend_from_slice(&o.p);
        self
    }
    /// Segment count, for reports.
    pub fn segs(&self) -> usize {
        self.c.chars().filter(|c| *c != 'Z').count()
    }
}

/// A path command, decoded.
#[derive(Clone, Copy, Debug)]
pub enum Seg {
    M(f64, f64),
    L(f64, f64),
    Q(f64, f64, f64, f64),
    C(f64, f64, f64, f64, f64, f64),
    Z,
}

impl Path {
    pub fn segments(&self) -> Vec<Seg> {
        let mut out = Vec::with_capacity(self.c.len());
        let mut i = 0;
        let p = &self.p;
        for ch in self.c.chars() {
            match ch {
                'M' => {
                    out.push(Seg::M(p[i], p[i + 1]));
                    i += 2;
                }
                'L' => {
                    out.push(Seg::L(p[i], p[i + 1]));
                    i += 2;
                }
                'Q' => {
                    out.push(Seg::Q(p[i], p[i + 1], p[i + 2], p[i + 3]));
                    i += 4;
                }
                'C' => {
                    out.push(Seg::C(p[i], p[i + 1], p[i + 2], p[i + 3], p[i + 4], p[i + 5]));
                    i += 6;
                }
                _ => out.push(Seg::Z),
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rule {
    Nonzero,
    Evenodd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cap {
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Join {
    Miter,
    Round,
    Bevel,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stop {
    pub t: f32,
    pub c: Rgba,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "lowercase")]
pub enum Paint {
    Solid { c: Rgba },
    Linear { p0: [f32; 2], p1: [f32; 2], stops: Vec<Stop> },
    /// Start circle of radius 0 at `c`, end circle radius `r` at `c`.
    Radial { c: [f32; 2], r: f32, stops: Vec<Stop> },
}

pub fn solid(c: Rgba) -> Paint {
    Paint::Solid { c }
}

/// The names Canvas2D's globalCompositeOperation uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Blend {
    #[serde(rename = "source-over")]
    SourceOver,
    #[serde(rename = "multiply")]
    Multiply,
    #[serde(rename = "screen")]
    Screen,
    #[serde(rename = "overlay")]
    Overlay,
    #[serde(rename = "darken")]
    Darken,
    #[serde(rename = "lighten")]
    Lighten,
    #[serde(rename = "color-dodge")]
    ColorDodge,
    #[serde(rename = "color-burn")]
    ColorBurn,
    #[serde(rename = "hard-light")]
    HardLight,
    #[serde(rename = "soft-light")]
    SoftLight,
    #[serde(rename = "difference")]
    Difference,
    #[serde(rename = "exclusion")]
    Exclusion,
    #[serde(rename = "hue")]
    Hue,
    #[serde(rename = "saturation")]
    Saturation,
    #[serde(rename = "color")]
    Color,
    #[serde(rename = "luminosity")]
    Luminosity,
    #[serde(rename = "destination-out")]
    DestinationOut,
    #[serde(rename = "destination-in")]
    DestinationIn,
    #[serde(rename = "source-atop")]
    SourceAtop,
    #[serde(rename = "destination-over")]
    DestinationOver,
    #[serde(rename = "xor")]
    Xor,
    #[serde(rename = "lighter")]
    Lighter,
}

impl Blend {
    pub const SEPARABLE_AND_NON: [Blend; 16] = [
        Blend::SourceOver,
        Blend::Multiply,
        Blend::Screen,
        Blend::Overlay,
        Blend::Darken,
        Blend::Lighten,
        Blend::ColorDodge,
        Blend::ColorBurn,
        Blend::HardLight,
        Blend::SoftLight,
        Blend::Difference,
        Blend::Exclusion,
        Blend::Hue,
        Blend::Saturation,
        Blend::Color,
        Blend::Luminosity,
    ];
    pub const PORTER_DUFF: [Blend; 6] =
        [Blend::DestinationOut, Blend::DestinationIn, Blend::SourceAtop, Blend::DestinationOver, Blend::Xor, Blend::Lighter];
    pub fn name(self) -> String {
        serde_json::to_value(self).unwrap().as_str().unwrap().to_string()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Op {
    Fill { path: Path, rule: Rule, paint: Paint, alpha: f32, blend: Blend, xf: Xf },
    Stroke { path: Path, width: f32, cap: Cap, join: Join, miter: f32, paint: Paint, alpha: f32, blend: Blend, xf: Xf },
    /// The whole image drawn at `xf` (image pixel units to canvas), optionally clipped to a path (in the same space as `xf` maps to).
    Image { img: usize, xf: Xf, smooth: bool, alpha: f32, blend: Blend, clip: Option<(Path, Rule)>, clip_xf: Xf },
    /// A layer: children drawn on their own, then laid on what's below with alpha, blend and an optional clip.
    Group { ops: Vec<Op>, alpha: f32, blend: Blend, clip: Option<(Path, Rule)>, xf: Xf },
}

pub fn fill(path: Path, paint: Paint) -> Op {
    Op::Fill { path, rule: Rule::Nonzero, paint, alpha: 1.0, blend: Blend::SourceOver, xf: IDENT }
}
pub fn fill_xf(path: Path, paint: Paint, xf: Xf) -> Op {
    Op::Fill { path, rule: Rule::Nonzero, paint, alpha: 1.0, blend: Blend::SourceOver, xf }
}
pub fn stroke(path: Path, width: f32, paint: Paint, xf: Xf) -> Op {
    Op::Stroke { path, width, cap: Cap::Butt, join: Join::Miter, miter: 10.0, paint, alpha: 1.0, blend: Blend::SourceOver, xf }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Img {
    pub w: u32,
    pub h: u32,
    /// Straight RGBA8, row by row, base64 in JSON.
    #[serde(with = "b64")]
    pub rgba: Vec<u8>,
}

mod b64 {
    use base64::Engine;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &Vec<u8>, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&base64::engine::general_purpose::STANDARD.encode(v))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let s = String::deserialize(d)?;
        base64::engine::general_purpose::STANDARD.decode(s).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    pub title: String,
    pub w: u32,
    pub h: u32,
    pub bg: Rgba,
    pub images: Vec<Img>,
    pub ops: Vec<Op>,
}

/// Straight RGBA8 pixels read back from an engine.
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// What an engine has to offer to the harness.
pub trait Engine {
    fn name(&self) -> String;
    /// Which adapter or backend it really got, for the report.
    fn info(&self) -> String;
    /// Draw the scene with `view` on top of every op's own transform, read the pixels back.
    fn render(&mut self, scene: &Scene, view: &Xf) -> Result<Pixels, String>;
    /// Draw the scene and wait until it is really finished (GPU: the queue is idle), no readback.
    fn render_wait(&mut self, scene: &Scene, view: &Xf) -> Result<(), String>;
    /// Incremental case: keep the finished picture of `base`.
    fn incr_prepare(&mut self, _base: &Scene, _view: &Xf) -> Result<(), String> {
        Err("no incremental path".into())
    }
    /// Incremental case: lay one more op on the kept picture and wait until done.
    fn incr_add(&mut self, _scene: &Scene, _op: &Op, _view: &Xf) -> Result<(), String> {
        Err("no incremental path".into())
    }
    /// Pan case for an engine that can keep what it built (an encoded scene, a recorded picture): the first call builds it,
    /// later calls only move the view. Engines with no such thing say so.
    fn render_wait_retained(&mut self, _scene: &Scene, _view: &Xf) -> Result<(), String> {
        Err("no retained path".into())
    }
    /// Things the engine could not do in the last render (a blend mode it lacks, say), then cleared.
    fn take_notes(&mut self) -> Vec<String> {
        Vec::new()
    }
}

/// Collects the CPU build time and the GPU submit-and-wait time of each frame, for a one line summary.
#[derive(Default)]
pub struct Split {
    pub build: Vec<f64>,
    pub gpu: Vec<f64>,
}
impl Split {
    pub fn summary(&mut self) -> Vec<String> {
        if self.build.is_empty() {
            return vec![];
        }
        let (b, _, _, _) = harness::stats(&mut self.build);
        let (g, _, _, _) = harness::stats(&mut self.gpu);
        self.build.clear();
        self.gpu.clear();
        vec![format!("scene build median {b:.2} ms, render + wait median {g:.2} ms")]
    }
}
