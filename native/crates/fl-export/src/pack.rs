//! Packs rectangles of different sizes onto one sheet as tightly as it can (`src/export/pack.ts`): the "maximal rectangles"
//! method, placing each one where it leaves the shortest gap. Pure maths, no pictures.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, PartialEq)]
pub struct Packed {
    /// Top left of each rectangle, in the order they were given.
    pub positions: Vec<At>,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Free {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

pub fn next_pow2(n: u32) -> u32 {
    let mut p = 1u32;
    while p < n {
        p *= 2;
    }
    p
}

/// Places every rectangle inside a bin of the given size, or None when they don't all fit.
pub fn pack_into(items: &[Size], bin_w: u32, bin_h: u32) -> Option<Vec<At>> {
    let mut free = vec![Free { x: 0, y: 0, w: bin_w, h: bin_h }];
    let mut out = vec![At { x: 0, y: 0 }; items.len()];
    // Big ones first: they are the hardest to fit later.
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| {
        let (ia, ib) = (items[a], items[b]);
        ib.w.max(ib.h).cmp(&ia.w.max(ia.h)).then((ib.w as u64 * ib.h as u64).cmp(&(ia.w as u64 * ia.h as u64))).then(a.cmp(&b))
    });
    for i in order {
        let Size { w, h } = items[i];
        let mut best: Option<Free> = None;
        let (mut best_short, mut best_long) = (u32::MAX, u32::MAX);
        for f in &free {
            if f.w < w || f.h < h {
                continue;
            }
            let (dw, dh) = (f.w - w, f.h - h);
            let (short, long) = (dw.min(dh), dw.max(dh));
            let better = short < best_short
                || (short == best_short && long < best_long)
                || (short == best_short && long == best_long && best.is_some_and(|b| f.y < b.y || (f.y == b.y && f.x < b.x)));
            if better {
                best = Some(*f);
                best_short = short;
                best_long = long;
            }
        }
        let best = best?;
        let placed = Free { x: best.x, y: best.y, w, h };
        out[i] = At { x: placed.x, y: placed.y };
        // Every free area the new one overlaps splits into up to four smaller ones around it.
        let mut next: Vec<Free> = Vec::new();
        for f in &free {
            if placed.x >= f.x + f.w || placed.x + w <= f.x || placed.y >= f.y + f.h || placed.y + h <= f.y {
                next.push(*f);
                continue;
            }
            if placed.x > f.x {
                next.push(Free { x: f.x, y: f.y, w: placed.x - f.x, h: f.h });
            }
            if placed.x + w < f.x + f.w {
                next.push(Free { x: placed.x + w, y: f.y, w: f.x + f.w - placed.x - w, h: f.h });
            }
            if placed.y > f.y {
                next.push(Free { x: f.x, y: f.y, w: f.w, h: placed.y - f.y });
            }
            if placed.y + h < f.y + f.h {
                next.push(Free { x: f.x, y: placed.y + h, w: f.w, h: f.y + f.h - placed.y - h });
            }
        }
        // Drop areas that sit wholly inside another.
        free = next
            .iter()
            .enumerate()
            .filter(|(ai, a)| !next.iter().enumerate().any(|(bi, b)| bi != *ai && a.x >= b.x && a.y >= b.y && a.x + a.w <= b.x + b.w && a.y + a.h <= b.y + b.h && (bi < *ai || a != &b)))
            .map(|(_, a)| *a)
            .collect();
    }
    Some(out)
}

const MAX_RECTS_ITEMS: usize = 160;

/// Rows of rectangles, tallest first, each row as tall as its tallest. None when they don't fit.
pub fn pack_shelves(items: &[Size], bin_w: u32, bin_h: u32) -> Option<Vec<At>> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by(|&a, &b| items[b].h.cmp(&items[a].h).then(items[b].w.cmp(&items[a].w)).then(a.cmp(&b)));
    let mut out = vec![At { x: 0, y: 0 }; items.len()];
    let (mut x, mut y, mut row_h) = (0u32, 0u32, 0u32);
    for i in order {
        let Size { w, h } = items[i];
        if w > bin_w {
            return None;
        }
        if x + w > bin_w {
            y += row_h;
            x = 0;
            row_h = 0;
        }
        if y + h > bin_h {
            return None;
        }
        out[i] = At { x, y };
        x += w;
        row_h = row_h.max(h);
    }
    Some(out)
}

/// Tries a range of sheet widths and keeps the one with the smallest area (squarer wins a tie). With `pot`, both sides are
/// powers of two. None when nothing fits inside `max_side`.
pub fn pack_sheet(items: &[Size], pot: bool, max_side: u32) -> Option<Packed> {
    if items.is_empty() {
        return Some(Packed { positions: Vec::new(), width: 1, height: 1 });
    }
    let max_w = items.iter().map(|s| s.w).max()?;
    let max_h = items.iter().map(|s| s.h).max()?;
    if max_w > max_side || max_h > max_side {
        return None;
    }
    let area: u64 = items.iter().map(|s| s.w as u64 * s.h as u64).sum();
    let sum_w: u64 = items.iter().map(|s| s.w as u64).sum();
    let mut widths: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    if pot {
        let mut w = next_pow2(max_w);
        while w <= max_side {
            widths.insert(w);
            w *= 2;
        }
    } else {
        let hi = (max_side as u64).min(sum_w) as f64;
        let lo = max_w as f64;
        // A spread of widths around the square root of the area, plus a single row.
        let tries = if items.len() > 400 { 8 } else { 28 };
        let centre = lo.max((area as f64).sqrt().ceil());
        for k in 0..=tries {
            let t = k as f64 / tries as f64;
            let v = (lo + (hi.min(centre * 2.0) - lo) * t + 0.5).floor();
            widths.insert(hi.min(lo.max(v)) as u32);
        }
        widths.insert(hi as u32);
        widths.insert(hi.min(centre) as u32);
    }
    let mut best: Option<Packed> = None;
    let mut best_score = f64::INFINITY;
    for w in widths {
        let pos = if items.len() > MAX_RECTS_ITEMS { pack_shelves(items, w, max_side) } else { pack_into(items, w, max_side) };
        let Some(pos) = pos else { continue };
        let (mut used_w, mut used_h) = (0, 0);
        for (p, it) in pos.iter().zip(items) {
            used_w = used_w.max(p.x + it.w);
            used_h = used_h.max(p.y + it.h);
        }
        let (ww, hh) = if pot { (next_pow2(used_w), next_pow2(used_h)) } else { (used_w, used_h) };
        if ww > max_side || hh > max_side {
            continue;
        }
        // Smallest area, nudged towards square so a sheet never comes out as a thin strip.
        let score = ww as f64 * hh as f64 * (1.0 + 0.15 * (ww.max(hh) as f64 / ww.min(hh) as f64 - 1.0));
        if score < best_score {
            best_score = score;
            best = Some(Packed { positions: pos, width: ww, height: hh });
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_never_overlap_and_stay_in_the_sheet() {
        let items: Vec<Size> = (0..20).map(|i| Size { w: 8 + (i * 7) % 23, h: 5 + (i * 11) % 19 }).collect();
        let p = pack_sheet(&items, false, 512).unwrap();
        for (i, a) in p.positions.iter().enumerate() {
            assert!(a.x + items[i].w <= p.width && a.y + items[i].h <= p.height);
            for (j, b) in p.positions.iter().enumerate().skip(i + 1) {
                let apart = a.x + items[i].w <= b.x || b.x + items[j].w <= a.x || a.y + items[i].h <= b.y || b.y + items[j].h <= a.y;
                assert!(apart, "{i} and {j} overlap");
            }
        }
    }

    #[test]
    fn a_power_of_two_sheet_has_power_of_two_sides() {
        let items = vec![Size { w: 20, h: 20 }; 5];
        let p = pack_sheet(&items, true, 256).unwrap();
        assert!(p.width.is_power_of_two() && p.height.is_power_of_two());
    }

    #[test]
    fn nothing_fits_when_one_is_too_big() {
        assert!(pack_sheet(&[Size { w: 300, h: 10 }], false, 256).is_none());
    }
}
