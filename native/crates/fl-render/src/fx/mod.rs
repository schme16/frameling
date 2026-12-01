//! Effects (`src/effects/`): what a layer, folder or shape does to its own picture before it is laid on the others. Soften, glow,
//! shadow, colour adjust, outline, pixelate, film grain, wave, colour fringe, dark corners, motion blur and paper tooth.
//!
//! The scene builder wraps a thing's ops in `Op::PushFx` and says what to do to the picture they make ([`Chain`]). The back ends
//! cut the scene into passes there (`passes.rs`): what is inside is drawn to a picture of the whole view, the chain is run on it,
//! and the result is laid on as a picture. [`cpu`] runs a chain on bytes (tests, exports); `gpu` runs the same chain on the card
//! with compute shaders (`fx.wgsl`). Both work on premultiplied colour and take the same numbers, so they agree to a level or two.
//!
//! Every number in a [`Step`] is in view pixels already: the builder turns the document-pixel settings with the view's scale
//! (`scale`), puts the stage's corner where it is on the view (`origin`) and keeps the stage's size (`stage`), the way
//! `composite.ts` does. Settings that need none of that (a hue turn) are kept as they are.

pub mod cpu;
pub mod gpu;

use fl_doc::effects::{n, Active};
use serde_json::{Map, Value};

/// The effects that are done pixel by pixel from a handful of numbers, as `kernels.ts` keeps them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KernelKind {
    Grain,
    Wave,
    Fringe,
    Vignette,
    MotionBlur,
}

/// Most samples a motion blur takes along its line.
pub const MOTION_MAX_SAMPLES: usize = 64;

/// The numbers a pixel-by-pixel effect draws with (`KernelParams`): four small groups the same for every kind, so the card needs
/// one way to take them. Meanings by kind, as `kernelParams` in kernels.ts documents them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KernelParams {
    pub kind: KernelKind,
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 2],
    /// The grain pattern.
    pub i: i32,
    /// Motion blur samples.
    pub n: u32,
}

/// One effect, in view pixels.
#[derive(Clone, Debug)]
pub enum Step {
    /// Gaussian blur of the whole picture.
    Blur { sigma: f32 },
    /// A blurred, tinted copy under the picture; `strength` over 1 stacks it. `rgba` is straight, 0 to 1.
    Glow { sigma: f32, rgba: [f32; 4], strength: f32 },
    /// A blurred, tinted copy of the shape, moved by (`dx`, `dy`), under the picture. `rgba`'s alpha is the strength.
    Shadow { sigma: f32, dx: f32, dy: f32, rgba: [f32; 4] },
    /// Hue turn (degrees), colourfulness, brightness and contrast (1 is as it was).
    Adjust { hue: f32, saturation: f32, brightness: f32, contrast: f32 },
    /// A solid line round the picture: copies stamped at `offsets`, tinted, with the picture on top.
    Outline { offsets: Vec<[f32; 2]>, rgba: [f32; 4] },
    /// Squares of `cell` pixels whose first corner is at (`ox`, `oy`) (in -cell..0).
    Pixelate { cell: f32, ox: f32, oy: f32 },
    Kernel(KernelParams),
    /// Paper tooth on the whole picture (done on the CPU: a card with a chain that has one reads the picture back).
    Tooth { values: Value, scale: f64, origin: (f64, f64) },
}

/// The effects of one layer, folder or shape, first to last.
#[derive(Clone, Debug, Default)]
pub struct Chain {
    pub steps: Vec<Step>,
}

/// What a chain is drawn through: how big a document pixel is on the view, where the stage's top left is, and the stage's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub scale: f64,
    pub origin: (f64, f64),
    pub stage: (f64, f64),
    /// Inside a symbol with a look, whose layers are composed in the symbol's own space and then turned and grown with each copy: the
    /// linear part of the matrix that takes the symbol's space to the view, `[a, b, c, d]`, so a shadow's offset and an effect's angle
    /// turn with the copy. None on the stage (effects work in view pixels, whatever the camera does).
    pub lin: Option<[f64; 4]>,
}

impl Frame {
    /// A vector of document pixels (a shadow's offset) in view pixels.
    fn vec(&self, x: f64, y: f64) -> (f64, f64) {
        match self.lin {
            Some([a, b, c, d]) => (a * x + c * y, b * x + d * y),
            None => (x * self.scale, y * self.scale),
        }
    }

    /// An angle (degrees) of a direction in document space as the view sees it.
    fn angle(&self, deg: f64) -> f64 {
        match self.lin {
            Some(_) => {
                let t = deg.to_radians();
                let (x, y) = self.vec(t.cos(), t.sin());
                y.atan2(x).to_degrees()
            }
            None => deg,
        }
    }
}

impl Chain {
    /// The chain for effects worked out at a frame (`fl_doc::effects::active_effects`); None when none of them draws anything.
    pub fn new(active: &[Active], fr: &Frame) -> Option<Chain> {
        let steps: Vec<Step> = active.iter().filter_map(|a| step(a, fr)).collect();
        (!steps.is_empty()).then_some(Chain { steps })
    }

    pub fn has_tooth(&self) -> bool {
        self.steps.iter().any(|s| matches!(s, Step::Tooth { .. }))
    }
}

/// The straight colour (0 to 1) of a hex string, with its own alpha; black when it does not read.
fn colour(v: &Map<String, Value>, key: &str, alpha: f64) -> [f32; 4] {
    let c = v.get(key).and_then(Value::as_str).and_then(fl_doc::colour::parse_hex).unwrap_or([0, 0, 0, 255]);
    [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, (c[3] as f64 / 255.0 * alpha) as f32]
}

fn num(v: &Map<String, Value>, k: &str) -> f64 {
    let x = n(v, k);
    if x.is_nan() { 0.0 } else { x }
}

/// `outlineOffsets`: the offsets an outline stamps the picture at, rings out to `r` view pixels, close enough that no gaps show.
pub fn outline_offsets(r: f64) -> Vec<[f32; 2]> {
    outline_offsets_f64(r).into_iter().map(|o| [o[0] as f32, o[1] as f32]).collect()
}

/// The same in 64 bits, for an SVG that writes them down.
pub fn outline_offsets_f64(r: f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    if r <= 0.0 {
        return out;
    }
    let rings: Vec<f64> = if r > 6.0 {
        vec![r, r * 0.66, r * 0.33]
    } else if r > 2.5 {
        vec![r, r * 0.5]
    } else {
        vec![r]
    };
    for ring in rings {
        let count = ((std::f64::consts::TAU * ring) / 1.6).ceil().clamp(8.0, 40.0) as usize;
        for i in 0..count {
            let a = i as f64 / count as f64 * std::f64::consts::TAU;
            out.push([a.cos() * ring, a.sin() * ring]);
        }
    }
    out
}

fn step(a: &Active, fr: &Frame) -> Option<Step> {
    let v = &a.v;
    let sc = fr.scale;
    Some(match a.kind.as_str() {
        "blur" => Step::Blur { sigma: (num(v, "radius") * sc) as f32 },
        "glow" => Step::Glow { sigma: (num(v, "size") * sc / 2.0) as f32, rgba: colour(v, "color", 1.0), strength: num(v, "strength") as f32 },
        // Chromium's canvas drop-shadow takes the softness as the blur's sigma itself (measured), unlike the glow's size / 2.
        "shadow" => {
            let (dx, dy) = fr.vec(num(v, "x"), num(v, "y"));
            Step::Shadow { sigma: (num(v, "softness") * sc) as f32, dx: dx as f32, dy: dy as f32, rgba: colour(v, "color", num(v, "opacity")) }
        }
        "adjust" => Step::Adjust { hue: num(v, "hue") as f32, saturation: (num(v, "saturation") / 100.0) as f32, brightness: (num(v, "brightness") / 100.0) as f32, contrast: (num(v, "contrast") / 100.0) as f32 },
        "outline" => Step::Outline { offsets: outline_offsets(num(v, "width") * sc), rgba: colour(v, "color", 1.0) },
        "pixelate" => {
            let cell = num(v, "size") * sc;
            if cell <= 1.0 {
                return None;
            }
            // Squares start at the stage's corner.
            let o = |x: f64| ((x % cell) + cell) % cell - cell;
            Step::Pixelate { cell: cell as f32, ox: o(fr.origin.0) as f32, oy: o(fr.origin.1) as f32 }
        }
        "grain" | "wave" | "fringe" | "vignette" | "motionblur" => Step::Kernel(kernel_params(&a.kind, v, fr)),
        "tooth" => Step::Tooth { values: Value::Object(v.clone()), scale: sc, origin: fr.origin },
        _ => return None,
    })
}

fn f4(a: [f64; 4]) -> [f32; 4] {
    a.map(|x| x as f32)
}

/// `kernelParams`: the numbers an effect draws with, in view pixels, rounded to 32 bits so the CPU and the card start from equal values.
fn kernel_params(kind: &str, v: &Map<String, Value>, fr: &Frame) -> KernelParams {
    let sc = fr.scale;
    let rad = std::f64::consts::PI / 180.0;
    let mut p = KernelParams { kind: KernelKind::MotionBlur, a: [0.0; 4], b: [0.0; 4], c: [0.0; 2], i: 0, n: 0 };
    let (sx, sy) = fr.origin;
    match kind {
        "grain" => {
            p.kind = KernelKind::Grain;
            p.a = f4([num(v, "amount") / 100.0 * 0.5, (num(v, "size") * sc).max(1.0), sx, sy]);
            p.b = f4([(num(v, "colour") / 100.0).clamp(0.0, 1.0), 0.0, 0.0, 0.0]);
            p.i = fl_doc::effects::js_round(num(v, "pattern")) as i32;
        }
        "wave" => {
            p.kind = KernelKind::Wave;
            let t = fr.angle(num(v, "angle")) * rad;
            let dir = [t.cos(), t.sin()];
            p.a = f4([num(v, "amount") * sc, std::f64::consts::TAU / (num(v, "length") * sc).max(1.0), num(v, "phase") * rad, num(v, "ripple") / 100.0]);
            p.b = f4([dir[0], dir[1], -dir[1], dir[0]]);
            p.c = [sx as f32, sy as f32];
        }
        "fringe" => {
            p.kind = KernelKind::Fringe;
            let t = fr.angle(num(v, "angle")) * rad;
            let d = num(v, "distance") * sc;
            p.a = f4([t.cos() * d, t.sin() * d, 0.0, 0.0]);
        }
        "vignette" => {
            p.kind = KernelKind::Vignette;
            let c = v.get("color").and_then(Value::as_str).and_then(fl_doc::colour::parse_hex).unwrap_or([0, 0, 0, 255]);
            let (sw, sh) = (fr.stage.0 * sc, fr.stage.1 * sc);
            p.a = f4([sx + sw / 2.0, sy + sh / 2.0, (sw / 2.0).max(1.0), (sh / 2.0).max(1.0)]);
            p.b = f4([c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0, (num(v, "amount") / 100.0).clamp(0.0, 1.0)]);
            let mid = (num(v, "size") / 100.0).clamp(0.0, 1.0);
            let half = ((num(v, "softness") / 100.0).clamp(0.0, 1.0) * 0.5).max(0.0005);
            p.c = [(mid - half) as f32, (mid + half) as f32];
        }
        _ => {
            p.kind = KernelKind::MotionBlur;
            let t = fr.angle(num(v, "angle")) * rad;
            let len = num(v, "length") * sc;
            let trail = (num(v, "trail") / 100.0).clamp(0.0, 1.0);
            p.a = f4([t.cos(), t.sin(), -len / 2.0 + trail * len / 2.0, len / 2.0 + trail * len / 2.0]);
            p.n = ((len.ceil() + 1.0).clamp(2.0, MOTION_MAX_SAMPLES as f64)) as u32;
        }
    }
    p
}

/// How far (in view pixels) a step can put colour beyond where the picture had any, so the CPU only works on the part that matters.
/// None when it can fill the whole picture (dark corners).
pub fn reach(step: &Step) -> Option<f32> {
    Some(match step {
        Step::Blur { sigma } => sigma * 3.0 + 4.0,
        Step::Glow { sigma, .. } => sigma * 3.0 + 4.0,
        Step::Shadow { sigma, dx, dy, .. } => sigma * 3.0 + dx.abs().max(dy.abs()) + 4.0,
        Step::Adjust { .. } => 0.0,
        Step::Outline { offsets, .. } => offsets.iter().fold(0.0f32, |m, o| m.max(o[0].abs()).max(o[1].abs())) + 2.0,
        Step::Pixelate { cell, .. } => cell * 2.0 + 2.0,
        Step::Kernel(k) => match k.kind {
            KernelKind::Grain => 0.0,
            KernelKind::Wave => k.a[0] * (1.0 + k.a[3]) + 2.0,
            KernelKind::Fringe => k.a[0].abs().max(k.a[1].abs()) + 2.0,
            KernelKind::Vignette => return None,
            KernelKind::MotionBlur => k.a[2].abs().max(k.a[3].abs()) + 2.0,
        },
        Step::Tooth { .. } => 0.0,
    })
}
