//! `colour_use` counts what the slow, plain way counts: opaque pixels only, exact matches only, each palette colour once.

use fl_pixel::palette::{colour_use, exact_index};
use std::collections::HashMap;

/// The first version, kept as the answer to hold the quick one to.
fn plain(pixels: &[u8], rgb: &[u8]) -> Vec<u32> {
    let mut counts = vec![0u32; rgb.len() / 3];
    let mut seen: HashMap<u32, i64> = HashMap::new();
    for i in (0..pixels.len()).step_by(4) {
        if pixels[i + 3] == 0 {
            continue;
        }
        let k = ((pixels[i] as u32) << 16) | ((pixels[i + 1] as u32) << 8) | pixels[i + 2] as u32;
        let idx = *seen.entry(k).or_insert_with(|| exact_index(rgb, pixels[i], pixels[i + 1], pixels[i + 2]));
        if idx >= 0 {
            counts[idx as usize] += 1;
        }
    }
    counts
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn counts_match_the_plain_way_on_runs_noise_and_clear_pixels() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let palette: Vec<u8> = (0..16u32).flat_map(|k| [(k * 15) as u8, (k * 7 + 3) as u8, (255 - k * 11) as u8]).collect();
    for round in 0..6 {
        let mut px = Vec::new();
        for _ in 0..4000 {
            // A run of one colour (a palette one, a near miss, or clear), as drawn pictures have.
            let run = 1 + (rng.next() % 40) as usize;
            let pick = rng.next() % 6;
            let c: [u8; 4] = match pick {
                0..=2 => {
                    let k = (rng.next() % 16) as usize;
                    [palette[k * 3], palette[k * 3 + 1], palette[k * 3 + 2], 255]
                }
                3 => [palette[0].wrapping_add(1), palette[1], palette[2], 255],
                4 => [1, 2, 3, 0],
                _ => [(rng.next() & 255) as u8, (rng.next() & 255) as u8, (rng.next() & 255) as u8, 1 + (rng.next() % 255) as u8],
            };
            for _ in 0..run {
                px.extend_from_slice(&c);
            }
        }
        assert_eq!(colour_use(&px, &palette), plain(&px, &palette), "round {round}");
    }
    assert_eq!(colour_use(&[], &palette), vec![0; 16]);
    assert_eq!(colour_use(&[10, 20, 30, 255], &[]), Vec::<u32>::new());
}
