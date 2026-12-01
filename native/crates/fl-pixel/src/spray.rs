//! The Spray: a sprinkle of Paint pixels around the pointer (`src/pixel/spray.ts`). Pure.

use crate::raster::{px, Px};

/// The chance a cell of the spray gets a pixel each time the pointer moves a cell.
pub const SPRAY_DENSITY: f64 = 0.12;

/// A small seeded generator (xorshift32), so a spray can be repeated exactly.
pub struct Seeded(u32);

pub fn seeded(seed: u32) -> Seeded {
    Seeded(if seed == 0 { 1 } else { seed })
}

impl Seeded {
    /// 0 up to (not including) 1.
    pub fn next(&mut self) -> f64 {
        let mut s = self.0;
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        self.0 = s;
        s as f64 / 4294967296.0
    }
}

/// Cells inside a disc of `radius` art pixels round (cx, cy), each kept with chance `density`.
pub fn spray_cells(cx: i64, cy: i64, radius: f64, density: f64, rng: &mut Seeded) -> Vec<Px> {
    let r = radius.max(0.5);
    let lim = r.ceil() as i64;
    let mut out = Vec::new();
    for dy in -lim..=lim {
        for dx in -lim..=lim {
            if (dx * dx + dy * dy) as f64 > r * r {
                continue;
            }
            if rng.next() < density {
                out.push(px(cx + dx, cy + dy));
            }
        }
    }
    out
}
