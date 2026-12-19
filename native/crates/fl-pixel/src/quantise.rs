//! Picking the colours that stand for a picture (`src/pixel/quantise.ts`). Pure functions on pixels.
//!
//! Two stages. A `Histogram` counts the picture's solid colours (exactly while there are few, in 5-bit bins with their true average colour once
//! there are many). Then `pick_colours` takes the colours: all of them when there are no more than the limit, else variance-driven box cutting
//! followed by a few rounds of k-means, so a small limit still gives colours that look like the picture's own.

use fl_pen::js_round;
use std::collections::HashMap;

pub struct ColourTable {
    /// Packed 0xRRGGBB of each colour (a bin's average colour when the picture had too many to count exactly).
    pub keys: Vec<u32>,
    /// How many pixels each colour stands for.
    pub weights: Vec<f64>,
    /// True when every distinct colour of the picture is in the table as it is.
    pub exact: bool,
    /// Solid pixels counted.
    pub solid: u64,
}

/// Exact counting stops at this many distinct colours; past it the colours are grouped into bins.
pub const EXACT_LIMIT: usize = 1 << 16;
const BIN_BITS: usize = 5;
const BINS: usize = 1 << (BIN_BITS * 3);
/// Alpha under this is see-through and skipped.
const SOLID: u8 = 128;

struct Bins {
    r: Vec<f64>,
    g: Vec<f64>,
    b: Vec<f64>,
    n: Vec<f64>,
}

#[derive(Default)]
pub struct Histogram {
    counts: HashMap<u32, u32>,
    bins: Option<Bins>,
    solid: u64,
}

fn bin_of(k: u32) -> usize {
    let (r, g, b) = ((k >> 16) & 255, (k >> 8) & 255, k & 255);
    (((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3)) as usize
}

impl Histogram {
    pub fn new() -> Histogram {
        Histogram::default()
    }

    /// Counts the solid pixels of `pixels` (RGBA, alpha under 128 is see-through and skipped).
    pub fn add(&mut self, pixels: &[u8]) {
        for c in pixels.chunks_exact(4) {
            if c[3] < SOLID {
                continue;
            }
            let k = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32;
            self.solid += 1;
            if let Some(b) = self.bins.as_mut() {
                let at = bin_of(k);
                b.r[at] += c[0] as f64;
                b.g[at] += c[1] as f64;
                b.b[at] += c[2] as f64;
                b.n[at] += 1.0;
                continue;
            }
            let fresh = !self.counts.contains_key(&k);
            *self.counts.entry(k).or_insert(0) += 1;
            if fresh && self.counts.len() > EXACT_LIMIT {
                self.to_bins();
            }
        }
    }

    fn to_bins(&mut self) {
        let mut b = Bins { r: vec![0.0; BINS], g: vec![0.0; BINS], b: vec![0.0; BINS], n: vec![0.0; BINS] };
        for (&k, &c) in &self.counts {
            let (r, g, bl) = (((k >> 16) & 255) as f64, ((k >> 8) & 255) as f64, (k & 255) as f64);
            let at = bin_of(k);
            let c = c as f64;
            b.r[at] += r * c;
            b.g[at] += g * c;
            b.b[at] += bl * c;
            b.n[at] += c;
        }
        self.counts = HashMap::new();
        self.bins = Some(b);
    }

    /// The colours counted so far. Most used first (then by colour), so the result never depends on the order of counting.
    pub fn table(&self) -> ColourTable {
        let mut rows: Vec<(u32, f64)> = Vec::new();
        if let Some(b) = &self.bins {
            for i in 0..BINS {
                let w = b.n[i];
                if w != 0.0 {
                    let q = |v: f64| js_round(v / w) as u32;
                    rows.push(((q(b.r[i]) << 16) | (q(b.g[i]) << 8) | q(b.b[i]), w));
                }
            }
        } else {
            rows.extend(self.counts.iter().map(|(&k, &c)| (k, c as f64)));
        }
        rows.sort_by(|a, c| c.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then(a.0.cmp(&c.0)));
        ColourTable { keys: rows.iter().map(|r| r.0).collect(), weights: rows.iter().map(|r| r.1).collect(), exact: self.bins.is_none(), solid: self.solid }
    }
}

/// A table straight from pixels, in one go.
pub fn table_of(pixels: &[u8]) -> ColourTable {
    let mut h = Histogram::new();
    h.add(pixels);
    h.table()
}

// How much a step in each channel is felt: green most, blue least.
const WR: f64 = 3.0;
const WG: f64 = 4.0;
const WB: f64 = 2.0;

struct Bx {
    lo: usize,
    hi: usize,
    /// Weighted squared error of the colours in the box around their mean, the thing a cut tries to lower.
    sse: f64,
    /// The channel (0 R, 1 G, 2 B) with the most spread.
    channel: usize,
}

fn chan(k: u32, c: usize) -> u32 {
    (k >> (16 - c * 8)) & 255
}

/// Takes at most `max` colours for the table, as packed 0xRRGGBB.
pub fn pick_colours(table: &ColourTable, max: usize) -> Vec<u32> {
    let n = table.keys.len();
    let limit = max.max(1);
    if n <= limit {
        return table.keys.clone();
    }
    let (keys, weights) = (&table.keys, &table.weights);
    let mut order: Vec<usize> = (0..n).collect();
    let measure = |order: &[usize], lo: usize, hi: usize| -> Bx {
        let mut w = 0.0;
        let (mut sum, mut sq) = ([0.0f64; 3], [0.0f64; 3]);
        for &o in &order[lo..hi] {
            let (k, c) = (keys[o], weights[o]);
            w += c;
            for ch in 0..3 {
                let v = chan(k, ch) as f64;
                sum[ch] += v * c;
                sq[ch] += v * v * c;
            }
        }
        let weight = [WR, WG, WB];
        let spread: Vec<f64> = (0..3).map(|ch| (sq[ch] - (sum[ch] * sum[ch]) / w) * weight[ch]).collect();
        let mut channel = 0;
        if spread[1] > spread[channel] {
            channel = 1;
        }
        if spread[2] > spread[channel] {
            channel = 2;
        }
        Bx { lo, hi, sse: spread[0] + spread[1] + spread[2], channel }
    };
    let mut boxes: Vec<Bx> = vec![measure(&order, 0, n)];
    while boxes.len() < limit {
        let mut pick: Option<usize> = None;
        let mut worst = 0.0;
        for (i, b) in boxes.iter().enumerate() {
            if b.hi - b.lo < 2 || b.sse <= worst {
                continue;
            }
            worst = b.sse;
            pick = Some(i);
        }
        let Some(pick) = pick else { break };
        let (lo, hi, c) = (boxes[pick].lo, boxes[pick].hi, boxes[pick].channel);
        order[lo..hi].sort_by(|&x, &y| chan(keys[x], c).cmp(&chan(keys[y], c)).then(x.cmp(&y)));
        // Cut where half the pixels are on each side, so busy colours get more boxes.
        let total: f64 = order[lo..hi].iter().map(|&o| weights[o]).sum();
        let mut acc = 0.0;
        let mut cut = lo + 1;
        for i in lo..hi - 1 {
            acc += weights[order[i]];
            cut = i + 1;
            if acc >= total / 2.0 {
                break;
            }
        }
        let (a, b) = (measure(&order, lo, cut), measure(&order, cut, hi));
        boxes.splice(pick..pick + 1, [a, b]);
    }
    // The centres: each box's average colour.
    let (mut cr, mut cg, mut cb) = (Vec::new(), Vec::new(), Vec::new());
    for b in &boxes {
        let (mut w, mut r, mut g, mut bl) = (0.0, 0.0, 0.0, 0.0);
        for &o in &order[b.lo..b.hi] {
            let (k, c) = (keys[o], weights[o]);
            w += c;
            r += chan(k, 0) as f64 * c;
            g += chan(k, 1) as f64 * c;
            bl += chan(k, 2) as f64 * c;
        }
        cr.push(r / w);
        cg.push(g / w);
        cb.push(bl / w);
    }
    // A few rounds of k-means over the table: every colour goes to its nearest centre, and the centres move to the middle of theirs.
    let k = cr.len();
    for _ in 0..4 {
        let (mut sr, mut sg, mut sb, mut sw) = (vec![0.0; k], vec![0.0; k], vec![0.0; k], vec![0.0; k]);
        for i in 0..n {
            let key = keys[i];
            let (r, g, b) = (((key >> 16) & 255) as f64, ((key >> 8) & 255) as f64, (key & 255) as f64);
            let mut best = 0;
            let mut bd = f64::INFINITY;
            for j in 0..k {
                let (dr, dg, db) = (r - cr[j], g - cg[j], b - cb[j]);
                let d = WR * dr * dr + WG * dg * dg + WB * db * db;
                if d < bd {
                    bd = d;
                    best = j;
                }
            }
            let w = weights[i];
            sr[best] += r * w;
            sg[best] += g * w;
            sb[best] += b * w;
            sw[best] += w;
        }
        for j in 0..k {
            if sw[j] == 0.0 {
                continue;
            }
            cr[j] = sr[j] / sw[j];
            cg[j] = sg[j] / sw[j];
            cb[j] = sb[j] / sw[j];
        }
    }
    // Round to whole colours, drop doubles, most used first.
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for j in 0..k {
        let key = ((js_round(cr[j]) as u32) << 16) | ((js_round(cg[j]) as u32) << 8) | js_round(cb[j]) as u32;
        if seen.insert(key) {
            out.push(key);
        }
    }
    out
}

/// The smallest and largest limit a person can ask for (a palette holds 256).
pub const MIN_COLOURS: usize = 2;
pub const MAX_COLOURS: usize = 256;
pub const DEFAULT_COLOURS: usize = 32;

/// A limit typed in by a person, made a whole number in range.
pub fn clamp_colours(v: f64, fallback: usize) -> usize {
    let n = v.floor();
    if n.is_finite() { (n.max(MIN_COLOURS as f64).min(MAX_COLOURS as f64)) as usize } else { fallback }
}

// Bit crushing: fewer colours in a picture, with the see-through kept as it is.

/// The one colour of a picture crushed down to a single colour: black, so it reads as a silhouette.
pub const ONE_COLOUR: u32 = 0x000000;

/// The colours that stand for a picture crushed to `k`. One is black; more are the best `k` of the picture's own colours.
pub fn crush_palette(table: &ColourTable, k: usize) -> Vec<u32> {
    if k <= 1 {
        vec![ONE_COLOUR]
    } else {
        pick_colours(table, k)
    }
}

/// How many different solid colours the pictures hold between them.
pub fn distinct_colours(pictures: &[&[u8]]) -> usize {
    let mut h = Histogram::new();
    for p in pictures {
        h.add(p);
    }
    h.table().keys.len()
}

/// Paints every visible pixel in the palette colour nearest to it. Alpha is never touched, and fully clear pixels are skipped.
pub fn remap_to_palette(pixels: &mut [u8], palette: &[u32]) {
    if palette.is_empty() {
        return;
    }
    let mut seen: HashMap<u32, u32> = HashMap::new();
    for c in pixels.chunks_exact_mut(4) {
        if c[3] == 0 {
            continue;
        }
        let key = ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32;
        let to = *seen.entry(key).or_insert_with(|| {
            let (r, g, b) = (c[0] as f64, c[1] as f64, c[2] as f64);
            let mut best = palette[0];
            let mut bd = f64::INFINITY;
            for &p in palette {
                let (dr, dg, db) = (r - ((p >> 16) & 255) as f64, g - ((p >> 8) & 255) as f64, b - (p & 255) as f64);
                let d = WR * dr * dr + WG * dg * dg + WB * db * db;
                if d < bd {
                    bd = d;
                    best = p;
                }
            }
            best
        });
        c[0] = (to >> 16) as u8;
        c[1] = (to >> 8) as u8;
        c[2] = to as u8;
    }
}

/// Crushes the pictures to at most `k` colours, all sharing one set of colours so an animation does not shimmer. `None`, or a `k` that is
/// at least the colours there are, leaves them exactly as they are. Returns how many colours the pictures had before.
pub fn crush_pictures(pictures: &mut [&mut [u8]], k: Option<usize>) -> usize {
    let mut h = Histogram::new();
    for p in pictures.iter() {
        h.add(p);
    }
    let table = h.table();
    let all = table.keys.len();
    let Some(k) = k else { return all };
    if k >= all || all == 0 {
        return all;
    }
    let palette = crush_palette(&table, k.max(1));
    for p in pictures.iter_mut() {
        remap_to_palette(p, &palette);
    }
    all
}

#[cfg(test)]
mod crush_tests {
    use super::*;

    /// A picture of `n` well-apart colours, one pixel each, plus a see-through pixel and a half see-through one.
    fn picture(n: usize) -> Vec<u8> {
        let mut px = Vec::new();
        for i in 0..n {
            let (r, g, b) = (((i * 53) % 256) as u8, ((i * 97 + 40) % 256) as u8, ((i * 29 + 7) % 256) as u8);
            px.extend([r, g, b, 255]);
        }
        px.extend([9, 9, 9, 0]);
        px.extend([200, 10, 10, 90]);
        px
    }

    fn solid_colours(px: &[u8]) -> std::collections::HashSet<u32> {
        px.chunks_exact(4).filter(|c| c[3] == 255).map(|c| ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32).collect()
    }

    #[test]
    fn all_leaves_every_pixel_alone() {
        let mut px = picture(20);
        let before = px.clone();
        let all = crush_pictures(&mut [&mut px[..]], None);
        assert_eq!(px, before);
        assert_eq!(all, distinct_colours(&[&before[..]]));
        crush_pictures(&mut [&mut px[..]], Some(all));
        assert_eq!(px, before, "asking for as many as there are changes nothing");
        crush_pictures(&mut [&mut px[..]], Some(all + 50));
        assert_eq!(px, before);
    }

    #[test]
    fn n_colours_in_k_out() {
        for k in [2usize, 3, 5, 8] {
            let mut px = picture(24);
            crush_pictures(&mut [&mut px[..]], Some(k));
            assert_eq!(solid_colours(&px).len(), k, "{k} colours asked for");
        }
    }

    #[test]
    fn one_colour_is_black_and_the_rest_is_see_through() {
        let mut px = picture(10);
        crush_pictures(&mut [&mut px[..]], Some(1));
        let colours = solid_colours(&px);
        assert_eq!(colours.len(), 1);
        assert!(colours.contains(&ONE_COLOUR));
    }

    #[test]
    fn alpha_is_kept() {
        let mut px = picture(10);
        let alphas: Vec<u8> = px.chunks_exact(4).map(|c| c[3]).collect();
        for k in [1usize, 2, 4] {
            let mut p = px.clone();
            crush_pictures(&mut [&mut p[..]], Some(k));
            assert_eq!(p.chunks_exact(4).map(|c| c[3]).collect::<Vec<_>>(), alphas);
            assert_eq!(&p[p.len() - 8..p.len() - 4], &[9, 9, 9, 0], "a clear pixel is untouched");
        }
        px.clear();
        assert_eq!(crush_pictures(&mut [&mut px[..]], Some(1)), 0, "an empty picture is fine");
    }

    #[test]
    fn pictures_share_one_set_of_colours() {
        let mut a = picture(12);
        let mut b: Vec<u8> = picture(12).chunks_exact(4).rev().flat_map(|c| c.to_vec()).collect();
        crush_pictures(&mut [&mut a[..], &mut b[..]], Some(4));
        let both: std::collections::HashSet<u32> = solid_colours(&a).union(&solid_colours(&b)).copied().collect();
        assert_eq!(both.len(), 4);
    }

    #[test]
    fn two_colours_of_a_dark_and_light_picture_are_dark_and_light() {
        let mut px = Vec::new();
        for i in 0..10u8 {
            px.extend([i, i, i, 255]);
            px.extend([245 + i % 10, 245 + i % 10, 245 + i % 10, 255]);
        }
        crush_pictures(&mut [&mut px[..]], Some(2));
        let c = solid_colours(&px);
        assert_eq!(c.len(), 2);
        assert!(c.iter().any(|&k| (k & 255) < 16) && c.iter().any(|&k| (k & 255) > 240));
    }
}
