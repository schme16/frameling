//! Paper (`src/dry/paper.ts`): each paper is a 256 pixel square of heights (0 a pit, 255 a peak) that repeats across the page,
//! spread evenly over 0 to 255 so the share of pixels a stroke reaches at a given pressure is the same on every paper.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub const TILE: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaperKind {
    Smooth,
    Fine,
    Medium,
    Laid,
    Rough,
}

pub const PAPERS: [(&str, PaperKind); 5] = [("smooth", PaperKind::Smooth), ("fine", PaperKind::Fine), ("medium", PaperKind::Medium), ("laid", PaperKind::Laid), ("rough", PaperKind::Rough)];

impl PaperKind {
    pub fn parse(v: Option<&serde_json::Value>) -> Option<PaperKind> {
        let s = v?.as_str()?;
        PAPERS.iter().find(|(n, _)| *n == s).map(|(_, k)| *k)
    }
    pub fn name(self) -> &'static str {
        PAPERS.iter().find(|(_, k)| *k == self).unwrap().0
    }
}

/// A whole number from three, the same every time (a small integer hash).
fn hash(a: i32, b: i32, c: i32) -> f64 {
    let mut h = a.wrapping_mul(374761393).wrapping_add(b.wrapping_mul(668265263)).wrapping_add(c.wrapping_mul(2147483647));
    h = (h ^ ((h as u32) >> 13) as i32).wrapping_mul(1274126177);
    h ^= ((h as u32) >> 16) as i32;
    (h as u32) as f64 / 4294967296.0
}

fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// Value noise on a lattice `scale` pixels apart, wrapping at the tile edge.
fn noise(x: f64, y: f64, scale: f64, seed: i32) -> f64 {
    let cells = TILE as f64 / scale;
    let (gx, gy) = (x / scale, y / scale);
    let (ix, iy) = (gx.floor(), gy.floor());
    let (fx, fy) = (smooth(gx - ix), smooth(gy - iy));
    let at = |i: f64, j: f64| hash((((i % cells) + cells) % cells) as i32, (((j % cells) + cells) % cells) as i32, seed);
    let a = at(ix, iy);
    let b = at(ix + 1.0, iy);
    let c = at(ix, iy + 1.0);
    let d = at(ix + 1.0, iy + 1.0);
    a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy
}

fn raw(kind: PaperKind, x: f64, y: f64) -> f64 {
    match kind {
        PaperKind::Smooth => 0.3 * noise(x, y, 1.0, 1) + 0.5 * noise(x, y, 2.0, 2) + 0.2 * noise(x, y, 4.0, 3),
        PaperKind::Fine => 0.25 * noise(x, y, 1.0, 4) + 0.4 * noise(x, y, 2.0, 5) + 0.35 * noise(x, y, 4.0, 6),
        PaperKind::Medium => 0.25 * noise(x, y, 1.0, 7) + 0.4 * noise(x, y, 2.0, 8) + 0.25 * noise(x, y, 4.0, 9) + 0.1 * noise(x, y, 16.0, 10),
        PaperKind::Laid => {
            let u = x + 3.2 * (noise(x, y, 8.0, 20) - 0.5);
            let v = y + 3.2 * (noise(x, y, 8.0, 21) - 0.5);
            let pi = std::f64::consts::PI;
            let col = (0.5 + 0.5 * libm::cos((u * pi) / 2.0)) * (0.45 + 0.55 * hash((u / 4.0).floor() as i32, 0, 11));
            let row = (0.5 + 0.5 * libm::cos((v * pi) / 2.0)) * (0.45 + 0.55 * hash(0, (v / 4.0).floor() as i32, 12));
            0.3 * (col + row) + 0.12 * noise(x, y, 1.0, 13) + 0.28 * noise(x, y, 2.0, 14) + 0.2 * noise(x, y, 4.0, 22) + 0.1 * noise(x, y, 16.0, 15)
        }
        PaperKind::Rough => 0.1 * noise(x, y, 1.0, 16) + 0.2 * noise(x, y, 2.0, 17) + 0.35 * noise(x, y, 4.0, 18) + 0.35 * noise(x, y, 8.0, 19),
    }
}

/// The tile for a paper: a height per pixel, 0 (a pit) to 255 (a peak). Made once, then kept.
pub fn paper_tile(kind: PaperKind) -> Arc<Vec<u8>> {
    static TILES: OnceLock<Mutex<HashMap<PaperKind, Arc<Vec<u8>>>>> = OnceLock::new();
    let map = TILES.get_or_init(Default::default);
    if let Some(t) = map.lock().unwrap().get(&kind) {
        return t.clone();
    }
    let n = TILE * TILE;
    let mut vals = vec![0f32; n];
    for y in 0..TILE {
        for x in 0..TILE {
            vals[y * TILE + x] = raw(kind, x as f64, y as f64) as f32;
        }
    }
    // Rank each pixel, so the heights are evenly spread (a stable sort, as the TypeScript's is).
    let mut order: Vec<u32> = (0..n as u32).collect();
    order.sort_by(|a, b| vals[*a as usize].partial_cmp(&vals[*b as usize]).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = vec![0u8; n];
    for (r, i) in order.iter().enumerate() {
        out[*i as usize] = crate::js_round((r as f64 / (n - 1) as f64) * 255.0) as u8;
    }
    let out = Arc::new(out);
    map.lock().unwrap().insert(kind, out.clone());
    out
}
