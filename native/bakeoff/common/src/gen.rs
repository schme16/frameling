//! The scenes. Everything is deterministic, so every engine and the Chromium page draw the same thing.

use crate::*;

pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn lin(p0: [f32; 2], p1: [f32; 2], stops: &[(f32, Rgba)]) -> Paint {
    Paint::Linear { p0, p1, stops: stops.iter().map(|&(t, c)| Stop { t, c }).collect() }
}
fn rad(c: [f32; 2], r: f32, stops: &[(f32, Rgba)]) -> Paint {
    Paint::Radial { c, r, stops: stops.iter().map(|&(t, c)| Stop { t, c }).collect() }
}

fn scene(name: &str, title: &str, w: u32, h: u32, bg: Rgba, ops: Vec<Op>) -> Scene {
    Scene { name: name.into(), title: title.into(), w, h, bg, images: vec![], ops }
}

/// A freehand outline like perfect-freehand's: a wandering centre line with a pressure width, the left side out
/// and the right side back, as one closed polygon of a few hundred points.
pub fn freehand_outline(rng: &mut Rng, x: f64, y: f64, steps: usize, step: f64, width: f64) -> Vec<(f64, f64)> {
    let mut ang = rng.range(0.0, std::f64::consts::TAU);
    let (mut cx, mut cy) = (x, y);
    let mut left = Vec::with_capacity(steps);
    let mut right = Vec::with_capacity(steps);
    let mut turn = 0.0;
    let ph = rng.range(0.0, 6.0);
    for i in 0..steps {
        turn = turn * 0.9 + rng.range(-0.12, 0.12);
        ang += turn;
        cx += ang.cos() * step;
        cy += ang.sin() * step;
        let t = i as f64 / (steps - 1) as f64;
        let taper = (std::f64::consts::PI * t).sin().powf(0.6);
        let wd = 0.5 * width * (0.25 + 0.75 * taper) * (0.85 + 0.15 * (i as f64 * 0.21 + ph).sin());
        let nx = -ang.sin();
        let ny = ang.cos();
        left.push((r2(cx + nx * wd), r2(cy + ny * wd)));
        right.push((r2(cx - nx * wd), r2(cy - ny * wd)));
    }
    right.reverse();
    left.extend(right);
    left
}

pub fn star(cx: f64, cy: f64, r: f64, points: usize, skip: usize) -> Vec<(f64, f64)> {
    (0..points)
        .map(|i| {
            let a = -std::f64::consts::FRAC_PI_2 + (i * skip) as f64 * std::f64::consts::TAU / points as f64;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

// ---- images ----

pub fn sprite_img() -> Img {
    const MAP: [&str; 16] = [
        "................",
        "....KKKKKKKK....",
        "...KGGGGGGGGK...",
        "..KGGWWGGWWGGK..",
        "..KGWKWGGWKWGK..",
        "..KGWWWGGWWWGK..",
        "..KGGGGGGGGGGK..",
        "..KGGGGKKGGGGK..",
        "..KGRGGGGGGRGK..",
        "..KGGRRRRRRGGK..",
        "...KGGGGGGGGK...",
        "....KKKKKKKK....",
        "...KBB.KK.BBK...",
        "..KBBBK.KKBBBK..",
        "..KKKKK..KKKKK..",
        "................",
    ];
    let mut rgba = vec![0u8; 16 * 16 * 4];
    for (y, row) in MAP.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            let c = match ch {
                'K' => [24, 20, 40, 255],
                'G' => [96, 200, 120, 255],
                'W' => [250, 250, 250, 255],
                'R' => [230, 80, 100, 255],
                'B' => [80, 120, 230, 255],
                _ => [0, 0, 0, 0],
            };
            rgba[(y * 16 + x) * 4..][..4].copy_from_slice(&c);
        }
    }
    Img { w: 16, h: 16, rgba }
}

/// A zone plate: fine detail that aliases badly when shrunk without proper filtering.
pub fn zoneplate_img(n: u32) -> Img {
    let mut rgba = vec![255u8; (n * n * 4) as usize];
    let c = n as f64 / 2.0;
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x as f64 - c, y as f64 - c);
            let v = 0.5 + 0.5 * (0.0023 * (dx * dx + dy * dy)).cos();
            let g = (v * 255.0).round() as u8;
            let i = ((y * n + x) * 4) as usize;
            rgba[i] = g;
            rgba[i + 1] = (g as f64 * 0.8 + 30.0) as u8;
            rgba[i + 2] = 255 - g / 2;
        }
    }
    Img { w: n, h: n, rgba }
}

/// A bright test picture for the mesh warp: checks, rings and a gradient.
pub fn art_img(n: u32) -> Img {
    let mut rgba = vec![255u8; (n * n * 4) as usize];
    for y in 0..n {
        for x in 0..n {
            let fx = x as f64 / n as f64;
            let fy = y as f64 / n as f64;
            let chk = ((x / (n / 8)) + (y / (n / 8))) % 2 == 0;
            let (dx, dy) = (fx - 0.5, fy - 0.5);
            let d = (dx * dx + dy * dy).sqrt();
            let ring = ((d * 22.0).sin() * 0.5 + 0.5) > 0.82;
            let mut c = if chk { [250.0, 196.0, 80.0] } else { [60.0, 90.0, 190.0] };
            c[0] += (fx * 30.0) - 10.0;
            c[2] += (fy * 40.0) - 20.0;
            if ring {
                c = [20.0, 20.0, 30.0];
            }
            let i = ((y * n + x) * 4) as usize;
            rgba[i] = c[0].clamp(0.0, 255.0) as u8;
            rgba[i + 1] = c[1].clamp(0.0, 255.0) as u8;
            rgba[i + 2] = c[2].clamp(0.0, 255.0) as u8;
        }
    }
    Img { w: n, h: n, rgba }
}

// ---- quality scenes ----

/// Abutting fills sharing an edge, at fractional positions.
pub fn seams() -> Scene {
    let mut ops = vec![];
    let dark = solid(hex(0x203060, 1.0));
    // Left: a 7x5 grid of separate rectangles sharing edges at 31.37 px steps, each its own fill.
    let (cw, ch) = (31.37, 27.61);
    for j in 0..5 {
        for i in 0..7 {
            let x = 10.0 + i as f64 * cw;
            let y = 10.0 + j as f64 * ch;
            ops.push(fill(Path::new().rect(x, y, cw, ch), dark.clone()));
        }
    }
    // Middle: the same grid but every cell is one path (one fill), so there is nothing to conflate.
    let mut one = Path::new();
    for j in 0..5 {
        for i in 0..7 {
            one = one.rect(250.0 + i as f64 * cw, 10.0 + j as f64 * ch, cw, ch);
        }
    }
    ops.push(fill(one, dark.clone()));
    // Bottom left: a square cut in two triangles along a diagonal (the classic mesh seam), off the pixel grid.
    for k in 0..4 {
        let ox = 12.3 + k as f64 * 70.7;
        let oy = 170.4;
        let s = 61.3;
        ops.push(fill(Path::new().poly(&[(ox, oy), (ox + s, oy), (ox, oy + s)]), dark.clone()));
        ops.push(fill(Path::new().poly(&[(ox + s, oy), (ox + s, oy + s), (ox, oy + s)]), dark.clone()));
    }
    // Bottom right: a rotated fan of 12 wedges around a point, sharing radial edges.
    for k in 0..12 {
        let a0 = k as f64 * std::f64::consts::TAU / 12.0 + 0.1;
        let a1 = (k + 1) as f64 * std::f64::consts::TAU / 12.0 + 0.1;
        let (cx, cy, r) = (370.37, 200.41, 45.0);
        ops.push(fill(
            Path::new().poly(&[(cx, cy), (cx + r * a0.cos(), cy + r * a0.sin()), (cx + r * a1.cos(), cy + r * a1.sin())]),
            dark.clone(),
        ));
    }
    scene("seams", "Abutting fills sharing an edge (left: separate fills; middle: one path; below: triangles and a wedge fan)", 480, 260, hex(0xf4f0e8, 1.0), ops)
}

fn stroke_path(rng: &mut Rng, x: f64, y: f64, steps: usize, step: f64, width: f64) -> Path {
    Path::new().smooth_closed(&freehand_outline(rng, x, y, steps, step, width))
}

pub fn freehand() -> Scene {
    let mut rng = Rng::new(7);
    let mut ops = vec![];
    let cols = [0xe0457b, 0x2b8cbe, 0xf2b134, 0x4cb782, 0x6a3d9a, 0x1b1b2f];
    for i in 0..160 {
        let x = rng.range(40.0, 440.0);
        let y = rng.range(40.0, 280.0);
        let wd = rng.range(3.0, 16.0);
        let p = stroke_path(&mut rng, x, y, 110, 2.6, wd);
        let c = hex(cols[i % cols.len()], rng.range(0.25, 0.7) as f32);
        ops.push(fill(p, solid(c)));
    }
    scene("freehand", "160 translucent freehand outlines (a few hundred points each), drawn over each other", 480, 320, hex(0xfffdf6, 1.0), ops)
}

pub fn hairlines() -> Scene {
    let mut ops = vec![];
    let ink = solid(hex(0x101018, 1.0));
    let widths = [0.1f32, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0];
    // Strokes: a fan of lines at several angles, one width per row.
    for (r, &w) in widths.iter().enumerate() {
        let y = 14.0 + r as f64 * 16.0;
        ops.push(stroke(Path::new().m(10.0, y + 0.5).l(190.0, y + 0.5), w, ink.clone(), IDENT));
        ops.push(stroke(Path::new().m(200.0, y).l(380.0, y + 9.37), w, ink.clone(), IDENT));
    }
    // The same as thin filled quads (how a stroke outline becomes a hairline), tilted.
    for (r, &w) in widths.iter().enumerate() {
        let y = 140.0 + r as f64 * 13.0;
        let w = w as f64;
        ops.push(fill(Path::new().poly(&[(10.0, y), (190.0, y + 5.1), (190.0, y + 5.1 + w), (10.0, y + w)]), ink.clone()));
    }
    // Thin curves, a spiral at 0.5 px.
    let mut sp = Path::new().m(300.0, 190.0);
    let mut a = 0.0f64;
    while a < 6.0 * std::f64::consts::TAU {
        a += 0.15;
        let r = 2.0 + a * 1.9;
        sp = sp.l(300.0 + r * a.cos(), 190.0 + r * a.sin());
    }
    ops.push(stroke(sp, 0.5, ink.clone(), IDENT));
    // Sub-pixel curve with a cubic.
    ops.push(stroke(Path::new().m(220.0, 120.0).cu(250.0, 90.0, 330.0, 150.0, 380.0, 110.0), 0.3, ink.clone(), IDENT));
    scene("hairlines", "Hairlines and sub-pixel widths: strokes (top), thin filled quads (left below), a 0.5 px spiral", 400, 250, hex(0xffffff, 1.0), ops)
}

/// A circle polygon of `n` points, as lines (what outline code gives), wobbling a bit so it needs detail.
fn wobble_ring(cx: f64, cy: f64, r: f64, wd: f64, n: usize) -> Path {
    let mut outer = vec![];
    let mut inner = vec![];
    for i in 0..n {
        let a = i as f64 * std::f64::consts::TAU / n as f64;
        let rr = r + 0.15 * r * (a * 5.0).sin() * 0.2;
        outer.push((cx + (rr + wd / 2.0) * a.cos(), cy + (rr + wd / 2.0) * a.sin()));
        inner.push((cx + (rr - wd / 2.0) * a.cos(), cy + (rr - wd / 2.0) * a.sin()));
    }
    inner.reverse();
    Path::new().poly(&outer).poly(&inner)
}

pub fn precision() -> Scene {
    let mut ops = vec![];
    let ink = solid(hex(0x16162a, 1.0));
    let red = solid(hex(0xd03050, 1.0));
    // Panel 1: 64x zoom into a thin ring (0.05 wide, radius 2.6 world units) and a thin cubic curve.
    let z = 64.0;
    let mut g = vec![];
    // ring: width 0.05 around a circle built from cubics, as an even-odd pair of circles
    let ring = Path::new().circle(2.9, 3.0, 2.6).circle(2.9, 3.0, 2.55);
    g.push(Op::Fill { path: ring, rule: Rule::Evenodd, paint: ink.clone(), alpha: 1.0, blend: Blend::SourceOver, xf: IDENT });
    g.push(Op::Stroke { path: Path::new().m(0.4, 3.6).cu(1.2, 1.2, 2.6, 4.9, 4.1, 1.0), width: 0.04, cap: Cap::Round, join: Join::Round, miter: 4.0, paint: red.clone(), alpha: 1.0, blend: Blend::SourceOver, xf: IDENT });
    ops.push(Op::Group { ops: g, alpha: 1.0, blend: Blend::SourceOver, clip: Some((Path::new().rect(0.3, 0.3, 3.75, 3.75), Rule::Nonzero)), xf: mul(&translate(-0.3 * z, -0.3 * z), &scale(z, z)) });
    // Far from the origin: the same small shapes at offsets 1e5, 1e6 and 1e7, the view translating them back.
    for (k, off) in [1e5f64, 1e6, 1e7].iter().enumerate() {
        let ox = 250.0 + k as f64 * 78.0;
        let xf = translate(ox - off, 20.0 - off);
        let mut g = vec![];
        let ring = wobble_ring(off + 30.0, off + 30.0, 24.0, 1.3, 64);
        g.push(Op::Fill { path: ring, rule: Rule::Nonzero, paint: ink.clone(), alpha: 1.0, blend: Blend::SourceOver, xf: IDENT });
        let s = Path::new().poly(&star(off + 30.0, off + 100.0, 22.0, 5, 2).iter().map(|&(x, y)| (x, y)).collect::<Vec<_>>());
        g.push(Op::Fill { path: s, rule: Rule::Evenodd, paint: red.clone(), alpha: 1.0, blend: Blend::SourceOver, xf: IDENT });
        g.push(Op::Stroke { path: Path::new().m(off + 5.0, off + 150.0).l(off + 55.0, off + 154.3), width: 0.5, cap: Cap::Butt, join: Join::Miter, miter: 4.0, paint: ink.clone(), alpha: 1.0, blend: Blend::SourceOver, xf: IDENT });
        g.push(Op::Fill { path: Path::new().rect(off + 5.0, off + 170.0, 50.0, 0.4), rule: Rule::Nonzero, paint: ink.clone(), alpha: 1.0, blend: Blend::SourceOver, xf: IDENT });
        ops.push(Op::Group { ops: g, alpha: 1.0, blend: Blend::SourceOver, clip: None, xf });
    }
    scene("precision", "Precision: a thin ring and curve at 64x zoom (left); one shape at offsets 1e5, 1e6, 1e7 from the origin", 500, 250, hex(0xffffff, 1.0), ops)
}

pub fn gradients() -> Scene {
    let mut ops = vec![];
    // Very shallow dark ramp: shows banding and dithering.
    ops.push(fill(Path::new().rect(0.0, 0.0, 480.0, 40.0), lin([0.0, 0.0], [480.0, 0.0], &[(0.0, hex(0x10161e, 1.0)), (1.0, hex(0x1c2634, 1.0))])));
    ops.push(fill(Path::new().rect(0.0, 40.0, 480.0, 40.0), lin([0.0, 0.0], [480.0, 0.0], &[(0.0, hex(0xe8ecf0, 1.0)), (1.0, hex(0xffffff, 1.0))])));
    // A slow sky colour ramp.
    ops.push(fill(Path::new().rect(0.0, 80.0, 480.0, 50.0), lin([0.0, 0.0], [0.0, 130.0], &[(0.0, hex(0x1d2b64, 1.0)), (1.0, hex(0xf8cdda, 1.0))])));
    // Multi stop.
    ops.push(fill(Path::new().rect(0.0, 130.0, 480.0, 30.0), lin([0.0, 0.0], [480.0, 0.0], &[(0.0, hex(0xff0000, 1.0)), (0.2, hex(0xffff00, 1.0)), (0.4, hex(0x00ff00, 1.0)), (0.6, hex(0x00ffff, 1.0)), (0.8, hex(0x0000ff, 1.0)), (1.0, hex(0xff00ff, 1.0))])));
    // Fade to transparent over a coloured band: shows premultiplied against straight interpolation.
    ops.push(fill(Path::new().rect(0.0, 160.0, 480.0, 40.0), solid(hex(0x203050, 1.0))));
    ops.push(fill(Path::new().rect(0.0, 160.0, 240.0, 40.0), lin([0.0, 0.0], [240.0, 0.0], &[(0.0, hex(0xff4040, 1.0)), (1.0, [0.0, 0.0, 0.0, 0.0])])));
    ops.push(fill(Path::new().rect(240.0, 160.0, 240.0, 40.0), lin([240.0, 0.0], [480.0, 0.0], &[(0.0, hex(0xffffff, 1.0)), (1.0, [1.0, 1.0, 1.0, 0.0])])));
    // Radials.
    ops.push(fill(Path::new().rect(0.0, 200.0, 160.0, 100.0), rad([80.0, 250.0], 80.0, &[(0.0, hex(0xffffff, 1.0)), (0.5, hex(0x4090ff, 1.0)), (1.0, hex(0x081028, 1.0))])));
    ops.push(fill(Path::new().rect(160.0, 200.0, 160.0, 100.0), solid(hex(0x181820, 1.0))));
    ops.push(fill(Path::new().rect(160.0, 200.0, 160.0, 100.0), rad([240.0, 250.0], 70.0, &[(0.0, hex(0xffe080, 1.0)), (1.0, hex(0xffe080, 0.0))])));
    ops.push(fill(Path::new().rect(320.0, 200.0, 160.0, 100.0), rad([400.0, 250.0], 90.0, &[(0.0, hex(0x404040, 1.0)), (1.0, hex(0x484848, 1.0))])));
    scene("gradients", "Gradients: shallow ramps (banding), multi-stop, fade to transparent, radials", 480, 300, hex(0x000000, 1.0), ops)
}

pub fn blends() -> Scene {
    let mut ops = vec![];
    let rainbow = [(0.0, hex(0xff0000, 1.0)), (0.17, hex(0xffff00, 1.0)), (0.33, hex(0x00ff00, 1.0)), (0.5, hex(0x00ffff, 1.0)), (0.67, hex(0x0000ff, 1.0)), (0.83, hex(0xff00ff, 1.0)), (1.0, hex(0xff0000, 1.0))];
    for (k, b) in Blend::SEPARABLE_AND_NON.iter().enumerate() {
        let (cx, cy) = ((k % 4) as f64 * 120.0, (k / 4) as f64 * 90.0);
        ops.push(fill(Path::new().rect(cx, cy, 120.0, 45.0), lin([cx as f32, 0.0], [cx as f32 + 120.0, 0.0], &rainbow)));
        ops.push(fill(Path::new().rect(cx, cy + 45.0, 120.0, 45.0), lin([cx as f32, 0.0], [cx as f32 + 120.0, 0.0], &[(0.0, hex(0x000000, 1.0)), (1.0, hex(0xffffff, 1.0))])));
        let blob = Path::new().circle(cx + 60.0, cy + 45.0, 36.0);
        ops.push(Op::Fill {
            path: blob,
            rule: Rule::Nonzero,
            paint: lin([cx as f32 + 24.0, cy as f32 + 9.0], [cx as f32 + 96.0, cy as f32 + 81.0], &[(0.0, hex(0xff8a00, 0.92)), (1.0, hex(0x0a8ad0, 0.92))]),
            alpha: 1.0,
            blend: *b,
            xf: IDENT,
        });
    }
    scene("blends", "All 16 blend modes (normal, multiply, screen, overlay / darken, lighten, dodge, burn / hard, soft, difference, exclusion / hue, saturation, colour, luminosity)", 480, 360, hex(0xffffff, 1.0), ops)
}

pub fn compose() -> Scene {
    let mut ops = vec![];
    for (k, b) in Blend::PORTER_DUFF.iter().enumerate() {
        let (cx, cy) = ((k % 3) as f64 * 120.0, (k / 3) as f64 * 100.0);
        let mut g = vec![];
        g.push(fill(Path::new().rect(cx + 10.0, cy + 10.0, 70.0, 70.0), solid(hex(0x2f6fd0, 1.0))));
        g.push(Op::Fill { path: Path::new().circle(cx + 70.0, cy + 60.0, 32.0), rule: Rule::Nonzero, paint: solid(hex(0xf06030, 0.85)), alpha: 1.0, blend: *b, xf: IDENT });
        ops.push(Op::Group { ops: g, alpha: 1.0, blend: Blend::SourceOver, clip: None, xf: IDENT });
    }
    scene("compose", "Compositing ops inside a layer: destination-out, destination-in, source-atop / destination-over, xor, lighter", 360, 200, hex(0xf0f0f0, 1.0), ops)
}

pub fn layers() -> Scene {
    let mut ops = vec![];
    ops.push(fill(Path::new().rect(0.0, 0.0, 360.0, 300.0), lin([0.0, 0.0], [360.0, 300.0], &[(0.0, hex(0xfff2c0, 1.0)), (1.0, hex(0xa0d0ff, 1.0))])));
    let circ = |x: f64, y: f64, r: f64, c: u32| fill(Path::new().circle(x, y, r), solid(hex(c, 1.0)));
    // A: multiply at 0.8, with a nested screen layer at 0.6 inside.
    let inner = Op::Group {
        ops: vec![circ(100.0, 110.0, 40.0, 0x2040ff), circ(130.0, 110.0, 40.0, 0x20c040)],
        alpha: 0.6,
        blend: Blend::Screen,
        clip: None,
        xf: IDENT,
    };
    ops.push(Op::Group { ops: vec![circ(70.0, 80.0, 50.0, 0xe03030), circ(110.0, 70.0, 45.0, 0xf0d020), inner], alpha: 0.8, blend: Blend::Multiply, clip: None, xf: IDENT });
    // B: difference layer.
    ops.push(Op::Group { ops: vec![circ(270.0, 80.0, 55.0, 0xffffff), circ(310.0, 110.0, 30.0, 0xff8000)], alpha: 1.0, blend: Blend::Difference, clip: None, xf: IDENT });
    // C: a group at 0.5 (overlap hidden) beside the same circles with per-shape alpha 0.5 (overlap shows).
    ops.push(Op::Group { ops: vec![circ(70.0, 230.0, 40.0, 0x802080), circ(105.0, 230.0, 40.0, 0x802080)], alpha: 0.5, blend: Blend::SourceOver, clip: None, xf: IDENT });
    let a = |x: f64| Op::Fill { path: Path::new().circle(x, 230.0, 40.0), rule: Rule::Nonzero, paint: solid(hex(0x802080, 1.0)), alpha: 0.5, blend: Blend::SourceOver, xf: IDENT };
    ops.push(a(220.0));
    ops.push(a(255.0));
    // D: a layer with a clip (rotated square) and a layer in a layer in a layer.
    let d3 = Op::Group { ops: vec![circ(320.0, 250.0, 22.0, 0xff3060)], alpha: 0.7, blend: Blend::Overlay, clip: None, xf: IDENT };
    let d2 = Op::Group { ops: vec![circ(310.0, 235.0, 30.0, 0x30a0ff), d3], alpha: 0.9, blend: Blend::HardLight, clip: None, xf: IDENT };
    ops.push(Op::Group { ops: vec![d2], alpha: 0.85, blend: Blend::SourceOver, clip: None, xf: IDENT });
    scene("layers", "Nested layers with opacity and blend: multiply over screen, difference, isolated 0.5 vs per-shape 0.5, three deep", 360, 300, hex(0xffffff, 1.0), ops)
}

pub fn fillrules() -> Scene {
    let mut ops = vec![];
    let c1 = solid(hex(0x2a6f97, 1.0));
    let c2 = solid(hex(0xc2410c, 1.0));
    let mk = |rule: Rule, p: Path, paint: &Paint, xf: Xf| Op::Fill { path: p, rule, paint: paint.clone(), alpha: 1.0, blend: Blend::SourceOver, xf };
    for (k, rule) in [Rule::Nonzero, Rule::Evenodd].iter().enumerate() {
        let ox = 10.0 + k as f64 * 200.0;
        ops.push(mk(*rule, Path::new().poly(&star(ox + 45.0, 55.0, 42.0, 5, 2)), &c1, IDENT));
        // Nested squares drawn the same way round.
        ops.push(mk(*rule, Path::new().rect(ox + 100.0, 12.0, 80.0, 80.0).rect(ox + 115.0, 27.0, 50.0, 50.0), &c2, IDENT));
        // Nested squares, the inner one the opposite way round: a hole in both rules.
        ops.push(mk(*rule, Path::new().rect(ox + 5.0, 110.0, 80.0, 80.0).rect_rev(ox + 20.0, 125.0, 50.0, 50.0), &c1, IDENT));
        // A circle with a circular hole plus a smaller island in the hole, same direction.
        ops.push(mk(*rule, Path::new().circle(ox + 140.0, 150.0, 40.0).circle(ox + 140.0, 150.0, 28.0).circle(ox + 140.0, 150.0, 14.0), &c2, IDENT));
    }
    scene("fillrules", "Nonzero (left) and even-odd (right): star, nested squares, nested circles", 410, 200, hex(0xf8f8f8, 1.0), ops)
}

pub fn images() -> Scene {
    let mut s = scene("images", "Images: 16 px sprite at 8x (nearest and smooth), a zone plate shrunk, a rotated sprite, a translucent one", 480, 330, hex(0xdde3ea, 1.0), vec![]);
    s.images = vec![sprite_img(), zoneplate_img(512)];
    let im = |img: usize, xf: Xf, smooth: bool, alpha: f32| Op::Image { img, xf, smooth, alpha, blend: Blend::SourceOver, clip: None, clip_xf: IDENT };
    s.ops.push(im(0, mul(&translate(10.0, 10.0), &scale(8.0, 8.0)), false, 1.0));
    s.ops.push(im(0, mul(&translate(150.0, 10.0), &scale(8.0, 8.0)), true, 1.0));
    s.ops.push(im(1, mul(&translate(290.0, 10.0), &scale(0.25, 0.25)), true, 1.0));
    s.ops.push(im(1, mul(&translate(290.0, 150.0), &scale(0.0976, 0.0976)), true, 1.0));
    s.ops.push(im(0, mul(&translate(80.0, 250.0), &mul(&rotate(0.5236), &scale(5.37, 5.37))), false, 1.0));
    s.ops.push(im(0, mul(&translate(230.0, 200.0), &mul(&rotate(-0.3), &scale(3.3, 3.3))), true, 1.0));
    s.ops.push(im(0, mul(&translate(380.0, 230.0), &scale(5.0, 5.0)), false, 0.5));
    // Small downscale of the sprite itself (smooth), 16 -> 7.3 px.
    s.ops.push(im(0, mul(&translate(450.0, 20.0), &scale(0.4563, 0.4563)), true, 1.0));
    s
}

fn affine_of(s: &[f64; 6], t: &[f64; 6]) -> Option<Xf> {
    let (x0, y0, x1, y1, x2, y2) = (s[0], s[1], s[2], s[3], s[4], s[5]);
    let det = x0 * (y1 - y2) + x1 * (y2 - y0) + x2 * (y0 - y1);
    if det.abs() < 1e-9 {
        return None;
    }
    let solve = |v0: f64, v1: f64, v2: f64| {
        let a = (v0 * (y1 - y2) + v1 * (y2 - y0) + v2 * (y0 - y1)) / det;
        let c = (x0 * (v1 - v2) + x1 * (v2 - v0) + x2 * (v0 - v1)) / det;
        let e = (x0 * (y1 * v2 - y2 * v1) + x1 * (y2 * v0 - y0 * v2) + x2 * (y0 * v1 - y1 * v0)) / det;
        (a, c, e)
    };
    let (a, c, e) = solve(t[0], t[2], t[4]);
    let (b, d, f) = solve(t[1], t[3], t[5]);
    Some([a, b, c, d, e, f])
}

/// A textured triangle-mesh warp, drawn the way drawMeshed does: per triangle, clip to the triangle grown a little,
/// then the whole picture under that triangle's affine. `zoom` is the camera scale, which sets how much it grows.
fn mesh_ops(zoom: f64, n: usize, tex: f64, origin: (f64, f64), amp: f64, out: &mut Vec<Op>) {
    let mut src = vec![];
    let mut dst = vec![];
    for j in 0..=n {
        for i in 0..=n {
            let (u, v) = (i as f64 / n as f64 * tex, j as f64 / n as f64 * tex);
            src.push((u, v));
            let dx = amp * (v / tex * 6.0 + 0.5).sin() + 0.12 * (v - tex / 2.0);
            let dy = amp * (u / tex * 5.0).cos() * 0.8 - 0.1 * (u - tex / 2.0);
            dst.push((u + dx, v + dy));
        }
    }
    let grow = 0.6 / zoom;
    let view = mul(&translate(origin.0, origin.1), &scale(zoom, zoom));
    for j in 0..n {
        for i in 0..n {
            let a = j * (n + 1) + i;
            let (b, c, d) = (a + 1, a + n + 1, a + n + 2);
            for tri in [[a, b, c], [b, d, c]] {
                let s: [f64; 6] = [src[tri[0]].0, src[tri[0]].1, src[tri[1]].0, src[tri[1]].1, src[tri[2]].0, src[tri[2]].1];
                let t: [f64; 6] = [dst[tri[0]].0, dst[tri[0]].1, dst[tri[1]].0, dst[tri[1]].1, dst[tri[2]].0, dst[tri[2]].1];
                let Some(am) = affine_of(&s, &t) else { continue };
                let cx = (t[0] + t[2] + t[4]) / 3.0;
                let cy = (t[1] + t[3] + t[5]) / 3.0;
                let mut cp = Path::new();
                for k in 0..3 {
                    let (dx, dy) = (t[k * 2] - cx, t[k * 2 + 1] - cy);
                    let len = (dx * dx + dy * dy).sqrt().max(1e-9);
                    let (px, py) = (t[k * 2] + dx / len * grow, t[k * 2 + 1] + dy / len * grow);
                    cp = if k == 0 { cp.m(px, py) } else { cp.l(px, py) };
                }
                cp = cp.z();
                // The texture is 256 px wide for `tex` units: one unit per texel.
                out.push(Op::Image { img: 0, xf: mul(&view, &am), smooth: true, alpha: 1.0, blend: Blend::SourceOver, clip: Some((cp, Rule::Nonzero)), clip_xf: view });
            }
        }
    }
}

pub fn mesh() -> Scene {
    let mut s = scene("mesh", "Textured triangle mesh warp (drawMeshed): 1x on the left, the same warp at 3x zoom on the right", 520, 300, hex(0xf2efe6, 1.0), vec![]);
    s.images = vec![art_img(256)];
    mesh_ops(1.0, 8, 256.0, (14.0, 24.0), 12.0, &mut s.ops);
    mesh_ops(3.0, 3, 64.0, (270.0, 30.0), 3.0, &mut s.ops);
    // The 3x texture is the same 256 px picture shown over 64 units: scale it down inside the affine.
    for op in s.ops.iter_mut().skip(128 + 0) {
        if let Op::Image { xf, .. } = op {
            *xf = mul(xf, &scale(0.25, 0.25));
        }
    }
    s
}

pub fn clipping() -> Scene {
    let mut ops = vec![];
    let stripes = |x: f64, y: f64, w: f64, h: f64| {
        let mut v = vec![fill(Path::new().rect(x, y, w, h), lin([x as f32, y as f32], [(x + w) as f32, (y + h) as f32], &[(0.0, hex(0xff7e5f, 1.0)), (1.0, hex(0x6a82fb, 1.0))]))];
        for k in 0..14 {
            v.push(fill(Path::new().rect(x + k as f64 * 13.3, y, 4.4, h), solid(hex(0xffffff, 0.55))));
        }
        v
    };
    // Circle clip with an AA edge.
    ops.push(Op::Group { ops: stripes(10.0, 10.0, 170.0, 170.0), alpha: 1.0, blend: Blend::SourceOver, clip: Some((Path::new().circle(95.3, 95.3, 80.0), Rule::Nonzero)), xf: IDENT });
    // A star clip, even-odd, rotated.
    ops.push(Op::Group { ops: stripes(190.0, 10.0, 170.0, 170.0), alpha: 1.0, blend: Blend::SourceOver, clip: Some((Path::new().poly(&star(0.0, 0.0, 85.0, 5, 2)), Rule::Evenodd)), xf: mul(&translate(275.0, 98.0), &rotate(0.2)) });
    // Nested clips: a rotated square inside a circle, the inner layer clipped again.
    let inner = Op::Group { ops: stripes(-100.0, -100.0, 200.0, 200.0), alpha: 1.0, blend: Blend::SourceOver, clip: Some((Path::new().rect(-45.0, -45.0, 90.0, 90.0), Rule::Nonzero)), xf: rotate(0.5) };
    ops.push(Op::Group { ops: vec![fill(Path::new().rect(0.0, 190.0, 400.0, 110.0), solid(hex(0x303848, 1.0))), inner], alpha: 1.0, blend: Blend::SourceOver, clip: Some((Path::new().circle(0.0, 0.0, 70.0), Rule::Nonzero)), xf: translate(95.0, 245.0) });
    // Clip with a translucent group and an image through a clip.
    ops.push(Op::Group { ops: stripes(190.0, 190.0, 200.0, 100.0), alpha: 0.6, blend: Blend::SourceOver, clip: Some((Path::new().rect(200.5, 200.5, 120.0, 80.0).circle(380.0, 240.0, 22.0), Rule::Evenodd)), xf: IDENT });
    ops.push(Op::Image { img: 0, xf: mul(&translate(325.0, 205.0), &scale(4.0, 4.0)), smooth: false, alpha: 1.0, blend: Blend::SourceOver, clip: Some((Path::new().circle(357.0, 237.0, 26.0), Rule::Nonzero)), clip_xf: IDENT });
    let mut s = scene("clipping", "Clipping: AA circle, rotated even-odd star, nested clips in a layer, translucent layer, image through a clip", 400, 300, hex(0xf6f6f6, 1.0), ops);
    s.images = vec![sprite_img()];
    s
}

pub fn quality_scenes() -> Vec<Scene> {
    vec![seams(), freehand(), hairlines(), precision(), gradients(), blends(), compose(), layers(), fillrules(), images(), mesh(), clipping()]
}

// ---- the stress scene ----

pub const STRESS_W: u32 = 3840;
pub const STRESS_H: u32 = 2160;

fn one_stress_stroke(rng: &mut Rng) -> Op {
    let cols = [0xe0457b, 0x2b8cbe, 0xf2b134, 0x4cb782, 0x6a3d9a, 0x1b1b2f, 0xd9480f, 0x0b7285];
    let x = rng.range(-100.0, STRESS_W as f64 + 100.0);
    let y = rng.range(-100.0, STRESS_H as f64 + 100.0);
    let steps = 80 + (rng.next() % 140) as usize;
    let step = rng.range(2.0, 7.0);
    let width = rng.range(2.0, 22.0);
    let outline = freehand_outline(rng, x, y, steps, step, width);
    let c = hex(cols[(rng.next() % cols.len() as u64) as usize], rng.range(0.3, 0.9) as f32);
    fill(Path::new().smooth_closed(&outline), solid(c))
}

/// n strokes at 4K. The (n)th extra stroke for the "one more stroke" case comes from `stress_extra`.
pub fn stress(n: usize) -> Scene {
    let mut rng = Rng::new(42);
    let mut ops = Vec::with_capacity(n);
    for _ in 0..n {
        ops.push(one_stress_stroke(&mut rng));
    }
    scene("stress", &format!("{n} strokes on a 4K canvas"), STRESS_W, STRESS_H, hex(0xfffdf6, 1.0), ops)
}

pub fn stress_extra() -> Op {
    let mut rng = Rng::new(9001);
    one_stress_stroke(&mut rng)
}

/// A scene with a few hundred strokes at the size the video frames use, for a quick look.
pub fn stress_points(s: &Scene) -> usize {
    s.ops.iter().map(|o| if let Op::Fill { path, .. } = o { path.segs() } else { 0 }).sum()
}
