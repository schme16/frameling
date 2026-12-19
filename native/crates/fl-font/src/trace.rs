//! The outline of a letter made of square pixels: every edge straight and on the grid, nothing rounded, so the shape filled in again is the
//! same pixels. Pixels that only touch at a corner become shapes of their own, which font programs fill without surprises.

use crate::glyphs::Glyph;
use std::collections::HashMap;

/// Closed loops of corners in art pixels, y down. Ink is on the right of the way they run, so seen on screen an outside edge goes clockwise and
/// a hole the other way, as a TrueType font wants. No corner lies on a straight run.
pub fn outlines(g: &Glyph) -> Vec<Vec<(i32, i32)>> {
    // Every edge between ink and no ink, by where it starts: at most two start at one corner.
    let mut from: HashMap<(i32, i32), Vec<(i32, i32)>> = HashMap::new();
    let mut starts: Vec<(i32, i32)> = Vec::new();
    for y in 0..g.h as i32 {
        for x in 0..g.w as i32 {
            if !g.at(x, y) {
                continue;
            }
            for (open, a, d) in [(!g.at(x, y - 1), (x, y), (1, 0)), (!g.at(x + 1, y), (x + 1, y), (0, 1)), (!g.at(x, y + 1), (x + 1, y + 1), (-1, 0)), (!g.at(x - 1, y), (x, y + 1), (0, -1))] {
                if open {
                    from.entry(a).or_default().push(d);
                    starts.push(a);
                }
            }
        }
    }
    let mut out = Vec::new();
    for s in starts {
        let Some(first) = from.get_mut(&s).and_then(|v| v.pop()) else { continue };
        let (mut at, mut d) = ((s.0 + first.0, s.1 + first.1), first);
        let mut pts = vec![s];
        while at != s {
            let left = from.get_mut(&at).expect("an edge leads on from every corner");
            // Where two pixels touch at a corner, the turn to the right stays with the pixel this edge belongs to.
            let right = (-d.1, d.0);
            let i = left.iter().position(|n| *n == right).unwrap_or(0);
            let next = left.swap_remove(i);
            if next != d {
                pts.push(at);
            }
            d = next;
            at = (at.0 + d.0, at.1 + d.1);
        }
        // The corner it began at counts only if it is one.
        if d == first {
            pts.remove(0);
        }
        out.push(pts);
    }
    out
}

/// How many times the loops go round a point (nought is outside).
pub fn winding(loops: &[Vec<(i32, i32)>], x: f64, y: f64) -> i32 {
    let mut n = 0;
    for l in loops {
        for (i, a) in l.iter().enumerate() {
            let b = l[(i + 1) % l.len()];
            if a.0 == b.0 && (a.0 as f64) > x && (a.1.min(b.1) as f64) < y && (a.1.max(b.1) as f64) > y {
                n += (b.1 - a.1).signum();
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(g: &Glyph) -> Vec<Vec<(i32, i32)>> {
        let o = outlines(g);
        for y in 0..g.h as i32 {
            for x in 0..g.w as i32 {
                assert_eq!(winding(&o, x as f64 + 0.5, y as f64 + 0.5), g.at(x, y) as i32, "{x},{y}");
            }
        }
        o
    }

    #[test]
    fn a_ring_is_an_outside_and_a_hole() {
        let o = same(&Glyph::from_rows(&["####", "#..#", "####"]));
        assert_eq!(o.iter().map(Vec::len).collect::<Vec<_>>(), [4, 4]);
        assert_eq!(o[0][0], (0, 0));
    }

    #[test]
    fn pixels_that_touch_at_a_corner_are_two_shapes() {
        assert_eq!(same(&Glyph::from_rows(&["#.", ".#"])).len(), 2);
        assert_eq!(same(&Glyph::from_rows(&[".#", "#."])).len(), 2);
    }

    #[test]
    fn any_scatter_of_pixels_fills_in_the_same_again() {
        let mut seed = 7u32;
        for _ in 0..200 {
            let mut g = Glyph::from_rows(&["........."; 11]);
            for p in g.ink.iter_mut() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *p = seed >> 30 > 1;
            }
            same(&g);
        }
    }
}
