//! Soft paint (`src/soft/maths.ts`, `src/soft/stroke.ts`): how a soft edge falls off, how passes build up to a flow, how a pixel's
//! coverage turns into a colour, and how a smooth edge becomes a crisp one by dithering. Then the strokes: `SoftStroke` (airbrush,
//! soft brush, soft eraser, highlighter) and `SmudgeStroke`.

use crate::{byte, clamp01, js_round};
use fl_dab::soft::{mirror_centres, paint_over, threshold, EdgeMode, Mirror, MIN_SMOOTH_EDGE};
use fl_dab::stroke::{MirrorLines, Surface};
use fl_geom::js::hypot;
use std::collections::HashMap;

pub use fl_dab::soft::mix_towards;

/// The five soft tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoftKind {
    Airbrush,
    SoftBrush,
    SoftEraser,
    Highlighter,
    Smudge,
}

pub const SOFT_KINDS: [SoftKind; 5] = [SoftKind::Airbrush, SoftKind::SoftBrush, SoftKind::SoftEraser, SoftKind::Highlighter, SoftKind::Smudge];

/// How each tool lays its paint on a pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    Over,
    Erase,
    Multiply,
    Smudge,
}

impl SoftKind {
    pub fn id(self) -> &'static str {
        match self {
            SoftKind::Airbrush => "airbrush",
            SoftKind::SoftBrush => "soft-brush",
            SoftKind::SoftEraser => "soft-eraser",
            SoftKind::Highlighter => "highlighter",
            SoftKind::Smudge => "smudge",
        }
    }
    pub fn of(id: &str) -> Option<SoftKind> {
        SOFT_KINDS.iter().copied().find(|k| k.id() == id)
    }
    pub fn label(self) -> &'static str {
        match self {
            SoftKind::Airbrush => "Airbrush",
            SoftKind::SoftBrush => "Soft brush",
            SoftKind::SoftEraser => "Soft eraser",
            SoftKind::Highlighter => "Highlighter",
            SoftKind::Smudge => "Smudge",
        }
    }
    pub fn blend(self) -> Blend {
        match self {
            SoftKind::Airbrush | SoftKind::SoftBrush => Blend::Over,
            SoftKind::SoftEraser => Blend::Erase,
            SoftKind::Highlighter => Blend::Multiply,
            SoftKind::Smudge => Blend::Smudge,
        }
    }
}

/// How much of the brush reaches a pixel `dist` away from its middle, 0 to 1. Full strength out to `hardness` of the radius, then a
/// smooth fall (an S curve) to nothing at the edge. `min_edge` is the narrowest fall allowed, in pixels.
pub fn falloff(dist: f64, radius: f64, hardness: f64, min_edge: f64) -> f64 {
    if radius <= 0.0 {
        return 0.0;
    }
    let h = clamp01(hardness);
    let w = f64::max((1.0 - h) * radius, min_edge);
    if w <= 0.0 {
        return if dist < radius { 1.0 } else { 0.0 };
    }
    let inner = radius - w;
    if dist >= radius {
        return 0.0;
    }
    let t = (dist - inner) / w;
    if t <= 0.0 {
        return 1.0;
    }
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// The distance between dabs for a brush of this width: a tenth of it, and never under half a pixel.
pub fn dab_step(diameter: f64) -> f64 {
    f64::max(0.5, f64::max(0.5, diameter) * 0.1)
}

/// Adds a strength to what the stroke has put on a pixel, so holding still builds up and never passes 1.
pub fn build_up(have: f64, add: f64) -> f64 {
    have + add * (1.0 - have)
}

/// A pixel keeps the strongest dab that touched it.
pub fn hold_at(have: f64, add: f64) -> f64 {
    if add > have { add } else { have }
}

/// Turns a smooth coverage into all or nothing for this pixel.
pub fn crispen(cov: f64, x: i64, y: i64) -> f64 {
    if cov > threshold(x, y) { 1.0 } else { 0.0 }
}

/// The pixel with `cov` of its see-through taken away (the soft eraser). A pixel nearly gone is gone.
pub fn erase_out(base: &[u8; 4], cov: f64, out: &mut [u8; 4]) {
    let a = base[3] as f64 * (1.0 - clamp01(cov));
    if a < 0.5 {
        *out = [0; 4];
        return;
    }
    out[0] = base[0];
    out[1] = base[1];
    out[2] = base[2];
    out[3] = byte(a);
}

/// The highlighter: `color` multiplied into what is there. On empty pixels it lays the colour down as it is.
pub fn multiply_over(base: &[u8; 4], color: &[u8; 4], cov: f64, out: &mut [u8; 4]) {
    let sa = clamp01(cov) * (color[3] as f64 / 255.0);
    let ba = base[3] as f64 / 255.0;
    let ra = sa + ba * (1.0 - sa);
    if ra <= 0.0 {
        *out = [0; 4];
        return;
    }
    for k in 0..3 {
        let cb = base[k] as f64;
        let cs = color[k] as f64;
        let mixed = (1.0 - ba) * cs + (ba * cs * cb) / 255.0;
        out[k] = byte((1.0 - sa / ra) * cb + (sa / ra) * mixed);
    }
    out[3] = byte(ra * 255.0);
}

/// One pixel's new colour for a tool, from the pixel as it was before the stroke and how much of the stroke reached it. False when
/// nothing changes there.
pub fn soft_color(kind: SoftKind, base: &[u8; 4], color: &[u8; 4], cov: f64, out: &mut [u8; 4]) -> bool {
    if cov <= 0.0 {
        return false;
    }
    match kind.blend() {
        Blend::Erase => {
            if base[3] == 0 {
                return false;
            }
            erase_out(base, cov, out);
        }
        Blend::Multiply => multiply_over(base, color, cov, out),
        _ => paint_over(base, &[color[0] as f64, color[1] as f64, color[2] as f64, color[3] as f64], cov, out),
    }
    true
}

/// Mixes pixel `a` toward `b` by `t`, the way light mixes (see-through pixels count for less).
pub fn mix_pixels(a: &[u8; 4], b: &[u8; 4], t: f64, out: &mut [u8; 4]) {
    let k = clamp01(t);
    let wa = (a[3] as f64 / 255.0) * (1.0 - k);
    let wb = (b[3] as f64 / 255.0) * k;
    let w = wa + wb;
    if w <= 0.0 {
        *out = [0; 4];
        return;
    }
    for c in 0..3 {
        out[c] = byte((a[c] as f64 * wa + b[c] as f64 * wb) / w);
    }
    out[3] = byte(w * 255.0);
}

/// Crisp mixing: the pixel is `a` or `b` whole, never a blend.
pub fn pick_pixel(a: &[u8; 4], b: &[u8; 4], t: f64, x: i64, y: i64, out: &mut [u8; 4]) {
    *out = if crispen(t, x, y) != 0.0 { *b } else { *a };
}

/// What decides how a soft edge is made (`edgeFor`): a palette-locked layer is always crisp, and Pixel perfect with the remembered
/// answer "crisp" is too. The second is why: `Some("locked")` or `Some("perfect")`.
pub fn edge_for(locked: bool, pixel_perfect: bool, crisp_answer: bool) -> (EdgeMode, Option<&'static str>) {
    if locked {
        return (EdgeMode::Crisp, Some("locked"));
    }
    if pixel_perfect && crisp_answer {
        return (EdgeMode::Crisp, Some("perfect"));
    }
    (EdgeMode::Smooth, None)
}

/// Every pixel a dab can reach, with its coverage. `emit` is called only for pixels with some.
pub fn each_dab_pixel(cx: f64, cy: f64, diameter: f64, hardness: f64, min_edge: f64, mut emit: impl FnMut(i64, i64, f64)) {
    let r = f64::max(0.5, diameter / 2.0);
    let x0 = (cx - r - 1.0).floor() as i64;
    let x1 = (cx + r + 1.0).ceil() as i64;
    let y0 = (cy - r - 1.0).floor() as i64;
    let y1 = (cy + r + 1.0).ceil() as i64;
    for y in y0..=y1 {
        let dy = y as f64 + 0.5 - cy;
        for x in x0..=x1 {
            let dx = x as f64 + 0.5 - cx;
            let c = falloff((dx * dx + dy * dy).sqrt(), r, hardness, min_edge);
            if c > 0.0 {
                emit(x, y, c);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

/// Walks a pointer's path in even steps, so the dabs are the same distance apart however fast the hand moves.
#[derive(Default, Clone, Debug)]
pub struct Walker {
    last: Option<Pt>,
    owed: f64,
}

impl Walker {
    /// The points to put a dab at to get from the last point to `to` (the first call gives `to` itself).
    pub fn to(&mut self, to: Pt, step: f64) -> Vec<Pt> {
        let from = self.last;
        self.last = Some(to);
        let Some(from) = from else { return vec![to] };
        let mut out = Vec::new();
        let dx = to.x - from.x;
        let dy = to.y - from.y;
        let len = hypot(dx, dy);
        if len == 0.0 {
            return out;
        }
        let mut d = step - self.owed;
        while d <= len {
            out.push(Pt { x: from.x + (dx * d) / len, y: from.y + (dy * d) / len });
            d += step;
        }
        self.owed = len - (d - step);
        out
    }

    pub fn at(&self) -> Option<Pt> {
        self.last
    }
}

/// How a pixel from a palette-locked layer is snapped to a colour of the palette.
pub type Snap = Box<dyn Fn(&mut [u8; 4])>;

/// `colorDistance` ("redmean"), cheap and much better than plain RGB for picking the nearest colour.
fn colour_distance(r1: i32, g1: i32, b1: i32, r2: i32, g2: i32, b2: i32) -> i32 {
    let rm = (r1 + r2) >> 1;
    let (dr, dg, db) = (r1 - r2, g1 - g2, b1 - b2);
    (((512 + rm) * dr * dr) >> 8) + 4 * dg * dg + (((767 - rm) * db * db) >> 8)
}

/// The index of the palette colour nearest to r, g, b (the first on a tie), `None` for an empty palette.
pub fn nearest_index(rgb: &[[u8; 3]], r: u8, g: u8, b: u8) -> Option<usize> {
    let mut best = None;
    let mut best_d = i32::MAX;
    for (i, c) in rgb.iter().enumerate() {
        let d = colour_distance(r as i32, g as i32, b as i32, c[0] as i32, c[1] as i32, c[2] as i32);
        if d < best_d {
            best_d = d;
            best = Some(i);
        }
    }
    best
}

/// `palettePicker`: a pixel becomes the palette colour nearest to it (with that colour's own see-through). `colours` are the palette's
/// colours as r, g, b, a.
pub fn palette_picker(colours: &[[u8; 4]]) -> Option<Snap> {
    if colours.is_empty() {
        return None;
    }
    let rgb: Vec<[u8; 3]> = colours.iter().map(|c| [c[0], c[1], c[2]]).collect();
    let solid: Vec<u8> = colours.iter().map(|c| c[3]).collect();
    let cache = std::cell::RefCell::new(HashMap::<u32, usize>::new());
    Some(Box::new(move |c: &mut [u8; 4]| {
        if c[3] == 0 {
            return;
        }
        let key = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32;
        let n = *cache.borrow_mut().entry(key).or_insert_with(|| nearest_index(&rgb, c[0], c[1], c[2]).unwrap_or(0));
        c[0] = rgb[n][0];
        c[1] = rgb[n][1];
        c[2] = rgb[n][2];
        c[3] = solid[n];
    }))
}

#[derive(Clone, Copy, Debug)]
pub struct SoftParams {
    pub kind: SoftKind,
    pub color: [u8; 4],
    pub hardness: f64,
    pub edge: EdgeMode,
}

/// What a stroke is on: the picture, its mirror lines and whether tile mode wraps it.
pub struct Setup {
    pub mirror: Option<MirrorLines>,
    /// Tile mode: whatever goes off one edge comes back on the other.
    pub wrap: bool,
    pub snap: Option<Snap>,
}

impl Default for Setup {
    fn default() -> Setup {
        Setup { mirror: None, wrap: false, snap: None }
    }
}

pub(crate) fn wrap_to(v: i64, n: usize) -> i64 {
    let n = n as i64;
    ((v % n) + n) % n
}

/// The strength each pixel has had in a stroke, in square blocks made on first touch (so a stroke over a huge picture costs what it
/// touches).
pub(crate) struct Strengths {
    across: usize,
    tiles: Vec<Option<Box<[f64]>>>,
}

const TS: usize = 64;

impl Strengths {
    pub(crate) fn new(w: usize, h: usize) -> Strengths {
        let across = w.div_ceil(TS);
        Strengths { across, tiles: vec![None; across * h.div_ceil(TS)] }
    }
    pub(crate) fn get(&self, x: usize, y: usize) -> f64 {
        match &self.tiles[(y / TS) * self.across + x / TS] {
            Some(t) => t[(y % TS) * TS + x % TS],
            None => 0.0,
        }
    }
    pub(crate) fn set(&mut self, x: usize, y: usize, v: f64) {
        let t = self.tiles[(y / TS) * self.across + x / TS].get_or_insert_with(|| vec![0.0; TS * TS].into_boxed_slice());
        t[(y % TS) * TS + x % TS] = v;
    }
}

/// A soft stroke on a pixel layer. A stroke lays dabs along the pointer's path; each dab says how much of the brush reaches each
/// pixel, and the stroke keeps the strongest of them per pixel. Every pixel is worked out from the picture as it was before the
/// stroke, so a pixel is never painted twice over.
pub struct SoftStroke<S: Surface> {
    surface: S,
    p: SoftParams,
    setup: Setup,
    acc: Strengths,
    walk: Walker,
    w: usize,
    h: usize,
}

impl<S: Surface> SoftStroke<S> {
    pub fn new(surface: S, p: SoftParams, setup: Setup) -> SoftStroke<S> {
        let (w, h) = (surface.width(), surface.height());
        SoftStroke { acc: Strengths::new(w, h), surface, p, setup, walk: Walker::default(), w, h }
    }

    pub fn surface(&self) -> &S {
        &self.surface
    }

    pub fn into_surface(self) -> S {
        self.surface
    }

    /// Puts the stroke's strength on a pixel and repaints it.
    fn touch(&mut self, mut x: i64, mut y: i64, v: f64, hold: bool) {
        if self.setup.wrap {
            x = wrap_to(x, self.w);
            y = wrap_to(y, self.h);
        } else if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return;
        }
        let (ux, uy) = (x as usize, y as usize);
        let have = self.acc.get(ux, uy);
        let next = if hold { build_up(have, v) } else { hold_at(have, v) };
        if next <= have {
            return;
        }
        self.acc.set(ux, uy, next);
        let cov = if self.p.edge == EdgeMode::Crisp { crispen(next, x, y) } else { next };
        let mut b = [0u8; 4];
        self.surface.read(ux, uy, &mut b);
        let mut o = [0u8; 4];
        if !soft_color(self.p.kind, &b, &self.p.color, cov, &mut o) {
            return;
        }
        let snapped = self.setup.snap.is_some();
        if let Some(snap) = &self.setup.snap {
            snap(&mut o);
        }
        // Paint that went over says so, so a live picture can show the stroke over the old picture (the eraser and smudge changed what
        // was there, and a snapped colour is not the colour that went on).
        let c = self.p.color;
        let paint = [c[0] as f64, c[1] as f64, c[2] as f64, c[3] as f64];
        let over = !snapped && matches!(self.p.kind.blend(), Blend::Over | Blend::Multiply);
        self.surface.write_paint(ux, uy, o, over.then_some((&paint, cov)));
    }

    fn dab(&mut self, at: Pt, diameter: f64, strength: f64, hold: bool) {
        let (mode, ax2, ay2) = self.setup.mirror.map(|m| (m.mode, m.ax2, m.ay2)).unwrap_or((Mirror::Off, 0.0, 0.0));
        let min_edge = if self.p.edge == EdgeMode::Smooth { MIN_SMOOTH_EDGE } else { 0.0 };
        let hardness = self.p.hardness;
        for (cx, cy) in mirror_centres(mode, ax2, ay2, at.x, at.y) {
            let mut hits = Vec::new();
            each_dab_pixel(cx, cy, diameter, hardness, min_edge, |x, y, cov| hits.push((x, y, cov)));
            for (x, y, cov) in hits {
                self.touch(x, y, f64::min(1.0, cov * strength), hold);
            }
        }
    }

    /// Moves the brush to `to` (art pixels, fractions allowed), laying dabs on the way. `strength` is the flow with the pen's pressure on it.
    pub fn move_to(&mut self, to: Pt, diameter: f64, strength: f64) {
        for at in self.walk.to(to, dab_step(diameter)) {
            self.dab(at, diameter, strength, false);
        }
    }

    /// Holding still: a little more paint where the brush is (the airbrush).
    pub fn hold(&mut self, diameter: f64, strength: f64) {
        if let Some(at) = self.walk.at() {
            self.dab(at, diameter, strength * 0.35, true);
        }
    }
}

/// Smudge: picks up the colour under the brush where you press, and drags it along, leaving it behind as it fades.
pub struct SmudgeStroke<S: Surface> {
    surface: S,
    p: SoftParams,
    walk: Walker,
    carry: Option<Vec<u8>>,
    /// The patch of carried colour is made once, big enough for the biggest the brush gets.
    n: usize,
}

impl<S: Surface> SmudgeStroke<S> {
    pub fn new(surface: S, p: SoftParams, max_diameter: f64) -> SmudgeStroke<S> {
        let n = ((f64::max(0.5, max_diameter) / 2.0).ceil() as usize) * 2 + 3;
        SmudgeStroke { surface, p, walk: Walker::default(), carry: None, n }
    }

    pub fn surface(&self) -> &S {
        &self.surface
    }

    pub fn into_surface(self) -> S {
        self.surface
    }

    fn dab(&mut self, at: Pt, diameter: f64, strength: f64) {
        let r = f64::max(0.5, diameter / 2.0);
        let n = self.n;
        let half = ((n - 1) / 2) as i64;
        let cx = js_round(at.x) as i64;
        let cy = js_round(at.y) as i64;
        let first = self.carry.is_none();
        let carry = self.carry.get_or_insert_with(|| vec![0u8; n * n * 4]);
        let pickup = 1.0 - strength;
        let crisp = self.p.edge == EdgeMode::Crisp;
        let reach = i64::min(half, r.ceil() as i64 + 1);
        let (w, h) = (self.surface.width() as i64, self.surface.height() as i64);
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let (x, y) = (cx + dx, cy + dy);
                if x < 0 || y < 0 || x >= w || y >= h {
                    continue;
                }
                let cov = falloff(hypot(dx as f64, dy as f64), r, self.p.hardness, 0.0);
                if cov <= 0.0 {
                    continue;
                }
                let i = (((dy + half) as usize) * n + (dx + half) as usize) * 4;
                let mut now = [0u8; 4];
                self.surface.now(x as usize, y as usize, &mut now);
                if first {
                    carry[i..i + 4].copy_from_slice(&now);
                    continue;
                }
                let c = [carry[i], carry[i + 1], carry[i + 2], carry[i + 3]];
                let mut m = [0u8; 4];
                if crisp {
                    pick_pixel(&now, &c, cov * strength, x, y, &mut m);
                } else {
                    mix_pixels(&now, &c, cov * strength, &mut m);
                }
                self.surface.write(x as usize, y as usize, m);
                // What is carried fades toward what the brush is passing over.
                if crisp {
                    pick_pixel(&c, &now, pickup * cov, x, y, &mut m);
                } else {
                    mix_pixels(&c, &now, pickup * cov, &mut m);
                }
                carry[i..i + 4].copy_from_slice(&m);
            }
        }
    }

    pub fn move_to(&mut self, to: Pt, diameter: f64, strength: f64) {
        for at in self.walk.to(to, f64::max(1.0, dab_step(diameter))) {
            self.dab(at, diameter, f64::min(0.95, strength));
        }
    }
}
