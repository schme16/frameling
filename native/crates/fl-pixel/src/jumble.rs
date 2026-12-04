//! The Jumble tool (Aseprite's jumble): brush over pixels and they are shuffled about inside the brush. Nothing is made or lost, the
//! same colours just end up in different places. Pure, with a seeded generator so a stroke can be repeated exactly.

use crate::px::{brush_offsets, BrushShape};
use crate::raster::{px, Px};
use crate::spray::Seeded;

pub type Rgba = [u8; 4];

/// The most a Jumble brush goes across, in art pixels.
pub const MAX_SIZE: f64 = 48.0;
/// What a fresh Jumble starts with.
pub const DEFAULT_SIZE: f64 = 8.0;
pub const DEFAULT_STRENGTH: f64 = 60.0;

/// The pixels under a round brush `size` across, centred on (cx, cy).
pub fn jumble_cells(cx: i64, cy: i64, size: f64) -> Vec<Px> {
    brush_offsets(size.clamp(1.0, MAX_SIZE), BrushShape::Round).into_iter().map(|o| px(cx + o.x, cy + o.y)).collect()
}

/// How many of `count` pixels move at `strength` (0 to 100): none at 0, all at 100, and never just one (one pixel has nowhere to go).
pub fn movers(count: usize, strength: f64) -> usize {
    let s = strength.clamp(0.0, 100.0);
    if s <= 0.0 || count < 2 {
        return 0;
    }
    (((count as f64) * s / 100.0).round() as usize).clamp(2, count)
}

/// The colours after a jumble: `movers` of the pixels are picked at random and their colours dealt out among them again, so every
/// one that moves takes another one's place (a single loop, so none stays where it was). The rest are left alone. The same colours
/// come out as went in.
pub fn jumble(colours: &[Rgba], strength: f64, rng: &mut Seeded) -> Vec<Rgba> {
    let mut out = colours.to_vec();
    let n = movers(colours.len(), strength);
    if n < 2 {
        return out;
    }
    // Pick n places without repeats (a partial shuffle of all the places).
    let mut places: Vec<usize> = (0..colours.len()).collect();
    for i in 0..n {
        let j = i + ((rng.next() * (places.len() - i) as f64) as usize).min(places.len() - i - 1);
        places.swap(i, j);
    }
    let at = &places[..n];
    // Sattolo's shuffle of 0..n: one single loop, so no place keeps its own colour.
    let mut perm: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        let j = ((rng.next() * i as f64) as usize).min(i - 1);
        perm.swap(i, j);
    }
    for k in 0..n {
        out[at[k]] = colours[at[perm[k]]];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spray::seeded;

    fn ramp(n: usize) -> Vec<Rgba> {
        (0..n).map(|i| [i as u8, 0, 255 - i as u8, 255]).collect()
    }

    fn sorted(mut v: Vec<Rgba>) -> Vec<Rgba> {
        v.sort();
        v
    }

    #[test]
    fn the_same_colours_come_out_as_went_in() {
        let c = ramp(40);
        for strength in [10.0, 50.0, 100.0] {
            let out = jumble(&c, strength, &mut seeded(7));
            assert_eq!(sorted(out), sorted(c.clone()), "strength {strength}");
        }
    }

    #[test]
    fn no_strength_changes_nothing_and_full_strength_moves_every_one() {
        let c = ramp(30);
        assert_eq!(jumble(&c, 0.0, &mut seeded(3)), c);
        let all = jumble(&c, 100.0, &mut seeded(3));
        assert!(all.iter().zip(&c).all(|(a, b)| a != b), "every pixel took another one's place");
    }

    #[test]
    fn more_strength_moves_more_pixels() {
        let c = ramp(100);
        let moved = |s: f64| jumble(&c, s, &mut seeded(11)).iter().zip(&c).filter(|(a, b)| a != b).count();
        assert_eq!(moved(25.0), 25);
        assert_eq!(moved(50.0), 50);
        assert_eq!(moved(100.0), 100);
    }

    #[test]
    fn the_same_seed_gives_the_same_jumble_and_another_seed_another() {
        let c = ramp(60);
        assert_eq!(jumble(&c, 70.0, &mut seeded(5)), jumble(&c, 70.0, &mut seeded(5)));
        assert_ne!(jumble(&c, 70.0, &mut seeded(5)), jumble(&c, 70.0, &mut seeded(6)));
    }

    #[test]
    fn one_pixel_or_none_has_nowhere_to_go() {
        assert!(jumble(&[], 100.0, &mut seeded(1)).is_empty());
        let one = ramp(1);
        assert_eq!(jumble(&one, 100.0, &mut seeded(1)), one);
        assert_eq!(movers(1, 100.0), 0);
        assert_eq!(movers(10, 1.0), 2);
    }

    #[test]
    fn the_brush_is_round_and_stays_in_size() {
        let cells = jumble_cells(10, 10, 5.0);
        assert!(cells.len() > 12 && cells.len() < 25, "a round brush five across covers about twenty pixels, not a square: {}", cells.len());
        assert!(cells.iter().all(|c| (c.x - 10).abs() <= 3 && (c.y - 10).abs() <= 3));
        assert_eq!(jumble_cells(0, 0, 1.0).len(), 1);
        assert!(jumble_cells(0, 0, 500.0).len() <= (MAX_SIZE as usize + 1).pow(2));
    }
}
