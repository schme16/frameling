//! Dry media (`src/dry/maths.ts`, `src/dry/paper.ts`, `src/dry/stroke.ts`): how much pigment a pixel takes from a stroke, given how hard
//! it was pressed and how high that bit of paper stands. Light pressure reaches only the high points, so a light stroke is specks;
//! hard pressure fills the pits in too. Then the stroke itself (`DryStroke`).

use crate::soft::{dab_step, each_dab_pixel, hold_at, wrap_to, Pt, Setup, Strengths, Walker};
use crate::{clamp01, to_i32};
use fl_dab::paper::{paper_tile, PaperKind, TILE};
use fl_dab::soft::{mirror_centres, paint_over, EdgeMode, Mirror, MIN_SMOOTH_EDGE};
use fl_dab::stroke::Surface;
use fl_geom::js::hypot;
use std::sync::Arc;

/// A paper, as the options show it.
#[derive(Clone, Copy, Debug)]
pub struct PaperInfo {
    pub id: PaperKind,
    pub label: &'static str,
    pub hint: &'static str,
    /// How much of the bumpiness a stroke feels, 0 (none) to 1 (all of it).
    pub tooth: f64,
}

pub const PAPERS: [PaperInfo; 5] = [
    PaperInfo { id: PaperKind::Smooth, label: "Smooth", hint: "Hot-press and card: a gentle, even grain, so marks are soft and fill in fast.", tooth: 0.55 },
    PaperInfo { id: PaperKind::Fine, label: "Fine", hint: "Sketch paper: a small, busy grain.", tooth: 0.8 },
    PaperInfo { id: PaperKind::Medium, label: "Medium", hint: "Cold-press paper: a rounded, mottled tooth.", tooth: 1.0 },
    PaperInfo { id: PaperKind::Laid, label: "Laid", hint: "Ingres and charcoal paper: a woven criss-cross, the look of a drawing by Seurat.", tooth: 1.0 },
    PaperInfo { id: PaperKind::Rough, label: "Rough", hint: "Watercolour paper: big bumps, so light strokes break into specks.", tooth: 1.0 },
];

/// `paperInfo`: medium when the kind is not found (it always is).
pub fn paper_info(k: PaperKind) -> PaperInfo {
    PAPERS.iter().copied().find(|p| p.id == k).unwrap_or(PAPERS[2])
}

/// The height of the paper under pixel (x, y) of the page, 0 to 1.
pub fn paper_height(kind: PaperKind, x: i64, y: i64) -> f64 {
    let t = paper_tile(kind);
    let (tx, ty) = (x.rem_euclid(TILE as i64) as usize, y.rem_euclid(TILE as i64) as usize);
    t[ty * TILE + tx] as f64 / 255.0
}

/// The nine dry media.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DryId {
    VineCharcoal,
    CompressedCharcoal,
    Chalk,
    SoftPastel,
    OilPastel,
    Crayon,
    SketchPencil,
    SoftPencil,
    ColourPencil,
}

#[derive(Clone, Copy, Debug)]
pub struct Medium {
    pub id: DryId,
    pub name: &'static str,
    pub label: &'static str,
    /// One plain line for the options panel.
    pub hint: &'static str,
    /// Width in pixels, how firm the edge is (0 to 1) and how hard you press (0.05 to 1), until you change them.
    pub size: f64,
    pub hardness: f64,
    pub press: f64,
    /// How much the paper's bumps decide where pigment lands: 1 all of it, 0 none (a flat fill).
    pub tooth: f64,
    /// How gradually a pixel goes from bare to covered.
    pub soft: f64,
    /// The most of a pixel one pass can cover.
    pub ceiling: f64,
    /// How much pigment already there helps the next pass take hold in the pits.
    pub lift: f64,
    /// How much the stick's own bumps streak the mark along the way you drag, 0 to 1.
    pub streak: f64,
}

macro_rules! m {
    ($id:ident, $name:expr, $label:expr, $hint:expr, $size:expr, $hard:expr, $press:expr, $tooth:expr, $soft:expr, $ceil:expr, $lift:expr, $streak:expr) => {
        Medium { id: DryId::$id, name: $name, label: $label, hint: $hint, size: $size, hardness: $hard, press: $press, tooth: $tooth, soft: $soft, ceiling: $ceil, lift: $lift, streak: $streak }
    };
}

pub const MEDIA: [Medium; 9] = [
    m!(VineCharcoal, "vine-charcoal", "Vine charcoal", "Light, dusty and never quite black. The paper shows through even when you press hard.", 26.0, 0.15, 0.7, 1.0, 0.5, 0.88, 0.3, 0.5),
    m!(CompressedCharcoal, "compressed-charcoal", "Compressed charcoal", "Dense and dark. Goes to a rich black when you press, with the grain showing in the lighter tones.", 20.0, 0.3, 0.8, 1.0, 0.42, 0.98, 0.5, 0.35),
    m!(Chalk, "chalk", "Chalk", "Dry and matte, with a crumbly edge. Try it in a pale colour on dark paper.", 18.0, 0.45, 0.7, 1.0, 0.1, 0.95, 0.25, 0.4),
    m!(SoftPastel, "soft-pastel", "Soft pastel", "Rich colour that fills the grain quickly and builds up as you go over it.", 26.0, 0.55, 0.85, 0.9, 0.28, 1.0, 0.7, 0.25),
    m!(OilPastel, "oil-pastel", "Oil pastel", "Waxy and heavy. It covers the paper almost solid, with only a little tooth showing.", 18.0, 0.7, 0.9, 0.7, 0.35, 1.0, 0.85, 0.12),
    m!(Crayon, "crayon", "Crayon", "Wax that skips the pits in the paper in sharp little flecks, and fills in slowly.", 12.0, 0.8, 0.7, 0.95, 0.07, 1.0, 0.12, 0.3),
    m!(SketchPencil, "sketch-pencil", "Sketch pencil", "A hard grey line with a light touch of grain. Press for darker.", 3.0, 0.9, 0.7, 0.55, 0.3, 0.9, 0.2, 0.08),
    m!(SoftPencil, "soft-pencil", "Soft pencil (6B)", "A broad, dark pencil that smudges easily and shows the paper.", 6.0, 0.7, 0.75, 0.7, 0.3, 0.95, 0.4, 0.15),
    m!(ColourPencil, "colour-pencil", "Colour pencil", "A fine tip that lays colour thinly, so you go over it again to build it up.", 4.0, 0.9, 0.6, 0.6, 0.3, 0.85, 0.18, 0.08),
];

pub fn medium_info(id: DryId) -> Medium {
    MEDIA.iter().copied().find(|m| m.id == id).unwrap_or(MEDIA[0])
}

pub fn medium_of(name: &str) -> Option<Medium> {
    MEDIA.iter().copied().find(|m| m.name == name)
}

fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// How deep the paper is at a pixel, 0 (a peak, takes pigment first) to 1 (a pit, takes it last).
pub fn pit_depth(height: f64, paper_tooth: f64, medium_tooth: f64) -> f64 {
    let t = clamp01(paper_tooth * medium_tooth);
    0.5 + (1.0 - height - 0.5) * t
}

/// What `deposit` needs of a medium.
#[derive(Clone, Copy, Debug)]
pub struct Soft {
    pub soft: f64,
    pub ceiling: f64,
    pub lift: f64,
}

impl From<&Medium> for Soft {
    fn from(m: &Medium) -> Soft {
        Soft { soft: m.soft, ceiling: m.ceiling, lift: m.lift }
    }
}

/// How much of this pixel the pigment covers, 0 to 1. `reach` is how far the stick gets into the paper here, `depth` how deep the pit
/// is, `have` how much pigment is already on this pixel (it builds the paper up, so a second pass takes hold where the first only
/// touched the peaks).
pub fn deposit(reach: f64, depth: f64, have: f64, m: &Soft) -> f64 {
    if reach <= 0.0 {
        return 0.0;
    }
    let d = depth - m.lift * 0.5 * clamp01(have);
    let x = (reach - d) / m.soft;
    if x <= -1.0 {
        return 0.0;
    }
    m.ceiling * if x >= 1.0 { 1.0 } else { smooth(0.5 + 0.5 * x) }
}

/// A stroke's pigment at a pixel for one medium on one paper.
pub fn pigment_at(m: &Medium, paper: PaperKind, height: f64, reach: f64, have: f64) -> f64 {
    deposit(reach, pit_depth(height, paper_info(paper).tooth, m.tooth), have, &Soft::from(m))
}

/// A smooth bump pattern across the stick: 0 to 1, the same at the same distance from the stroke's middle line.
pub fn streak_at(across: f64, seed: i32) -> f64 {
    let a = across / 1.6;
    let b = across / 4.5 + 7.3;
    let n = |t: f64, k: f64| -> f64 {
        let i = t.floor();
        let f = t - i;
        let h = |j: f64| -> f64 {
            let mut x = to_i32(j + k * 977.0).wrapping_mul(374761393).wrapping_add(seed.wrapping_mul(668265263));
            x = (x ^ ((x as u32) >> 13) as i32).wrapping_mul(1274126177);
            ((x ^ ((x as u32) >> 16) as i32) as u32) as f64 / 4294967296.0
        };
        let u = f * f * (3.0 - 2.0 * f);
        h(i) * (1.0 - u) + h(i + 1.0) * u
    };
    0.6 * n(a, 1.0) + 0.4 * n(b, 2.0)
}

#[derive(Clone, Copy, Debug)]
pub struct DryParams {
    pub medium: Medium,
    pub paper: PaperKind,
    pub color: [u8; 4],
    pub hardness: f64,
    pub edge: EdgeMode,
    /// Which stick the streaks come from. Left out, each stroke picks its own; a picture of a brush fixes it so it never changes.
    pub seed: Option<i32>,
    /// How many art pixels one pixel of the paper covers: 1 is the usual grain, more is bigger bumps (`grain_scale`).
    pub grain: f64,
}

/// How much a stick's grain is scaled at this width (`grainScale`): 1 at `at`, the width it was set at, so a brush looks the same at its
/// own size, and growing and shrinking with the width from there, within a quarter and four times.
pub fn grain_scale(size: f64, at: Option<f64>) -> f64 {
    match at {
        Some(a) if a > 0.0 && size > 0.0 => (size / a).clamp(0.25, 4.0),
        _ => 1.0,
    }
}

/// A dry media stroke on a pixel layer. The stroke keeps the deepest reach per pixel, and each pixel then takes pigment from that
/// reach and the paper's height there.
pub struct DryStroke<S: Surface> {
    surface: S,
    p: DryParams,
    setup: Setup,
    reach: Strengths,
    walk: Walker,
    w: usize,
    h: usize,
    tile: Arc<Vec<u8>>,
    tooth: f64,
    /// The way the stick is being dragged (a unit step) and where the last dab was, so the stick's streaks run along the stroke.
    dir_x: f64,
    dir_y: f64,
    prev: Option<Pt>,
    seed: i32,
}

/// A seed from the clock, for a stroke that was not given one (`Math.random() * 1e9 | 0`).
fn random_seed() -> i32 {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as u64 ^ d.as_secs().wrapping_mul(0x9E3779B97F4A7C15)).unwrap_or(1);
    ((t.wrapping_mul(0x2545F4914F6CDD1D) >> 33) % 1_000_000_000) as i32
}

impl<S: Surface> DryStroke<S> {
    pub fn new(surface: S, p: DryParams, setup: Setup) -> DryStroke<S> {
        let (w, h) = (surface.width(), surface.height());
        DryStroke {
            reach: Strengths::new(w, h),
            surface,
            setup,
            walk: Walker::default(),
            w,
            h,
            tile: paper_tile(p.paper),
            tooth: paper_info(p.paper).tooth,
            dir_x: 1.0,
            dir_y: 0.0,
            prev: None,
            seed: p.seed.unwrap_or_else(random_seed),
            p,
        }
    }

    pub fn surface(&self) -> &S {
        &self.surface
    }

    pub fn into_surface(self) -> S {
        self.surface
    }

    fn touch(&mut self, mut x: i64, mut y: i64, v: f64) {
        if self.setup.wrap {
            x = wrap_to(x, self.w);
            y = wrap_to(y, self.h);
        } else if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return;
        }
        let (ux, uy) = (x as usize, y as usize);
        let have = self.reach.get(ux, uy);
        let next = hold_at(have, v);
        if next <= have {
            return;
        }
        self.reach.set(ux, uy, next);
        let mut b = [0u8; 4];
        self.surface.read(ux, uy, &mut b);
        let g = self.p.grain;
        let (tx, ty) = if g == 1.0 { (x, y) } else { ((x as f64 / g).floor() as i64, (y as f64 / g).floor() as i64) };
        let height = self.tile[(ty.rem_euclid(TILE as i64) as usize) * TILE + tx.rem_euclid(TILE as i64) as usize] as f64 / 255.0;
        let m = &self.p.medium;
        let mut a = deposit(next, pit_depth(height, self.tooth, m.tooth), b[3] as f64 / 255.0, &Soft::from(m));
        if self.p.edge == EdgeMode::Crisp {
            a = if a >= 0.5 * m.ceiling { 1.0 } else { 0.0 };
        }
        if a <= 0.0 {
            return;
        }
        let mut o = [0u8; 4];
        let c = self.p.color;
        paint_over(&b, &[c[0] as f64, c[1] as f64, c[2] as f64, c[3] as f64], a, &mut o);
        let snapped = self.setup.snap.is_some();
        if let Some(snap) = &self.setup.snap {
            snap(&mut o);
        }
        let paint = [c[0] as f64, c[1] as f64, c[2] as f64, c[3] as f64];
        self.surface.write_paint(ux, uy, o, (!snapped).then_some((&paint, a)));
    }

    fn dab(&mut self, at: Pt, diameter: f64, strength: f64) {
        let (mode, ax2, ay2) = self.setup.mirror.map(|m| (m.mode, m.ax2, m.ay2)).unwrap_or((Mirror::Off, 0.0, 0.0));
        let min_edge = if self.p.edge == EdgeMode::Smooth { MIN_SMOOTH_EDGE } else { 0.0 };
        let streak = self.p.medium.streak;
        let (dir_x, dir_y, seed) = (self.dir_x, self.dir_y, self.seed);
        for (cx, cy) in mirror_centres(mode, ax2, ay2, at.x, at.y) {
            let mut hits = Vec::new();
            each_dab_pixel(cx, cy, diameter, self.p.hardness, min_edge, |x, y, cov| hits.push((x, y, cov)));
            for (x, y, cov) in hits {
                // How far this pixel is to the side of the stroke's middle line decides how much of the stick's bumps it feels.
                let across = (y as f64 + 0.5 - cy) * dir_x - (x as f64 + 0.5 - cx) * dir_y;
                let bumpy = if streak > 0.0 { 1.0 - streak * streak_at(across, seed) } else { 1.0 };
                self.touch(x, y, f64::min(1.0, cov * strength * bumpy));
            }
        }
    }

    /// Moves the stick to `to` (art pixels, fractions allowed), laying dabs on the way. `strength` is how hard you press, 0 to 1.
    pub fn move_to(&mut self, to: Pt, diameter: f64, strength: f64) {
        for at in self.walk.to(to, dab_step(diameter)) {
            if let Some(prev) = self.prev {
                let (dx, dy) = (at.x - prev.x, at.y - prev.y);
                let len = hypot(dx, dy);
                if len > 1e-6 {
                    // Turn toward the new heading a little at a time, so a corner does not make the streaks jump.
                    let k = 0.35;
                    self.dir_x += (dx / len - self.dir_x) * k;
                    self.dir_y += (dy / len - self.dir_y) * k;
                    let n = match hypot(self.dir_x, self.dir_y) {
                        n if n == 0.0 || n.is_nan() => 1.0,
                        n => n,
                    };
                    self.dir_x /= n;
                    self.dir_y /= n;
                }
            }
            self.prev = Some(at);
            self.dab(at, diameter, strength);
        }
    }
}
