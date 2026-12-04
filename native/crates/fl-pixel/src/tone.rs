//! Curves and Levels: the maths (`src/tone/maths.ts`). Both are a table of 256 numbers (what each brightness from 0 to 255 becomes), one per
//! colour, so applying them to a picture is a lookup per pixel. Held to `goldens/pixelrest/tone.json.gz`.
//!
//! Levels says three things: the darkest the picture goes, the lightest, and the midtones (a gamma: above 1 brightens the middle, below 1
//! darkens it). Curves is a line you bend: brightness in along the bottom, brightness out up the side, through points you drag.

/// One point on a curve: x is the brightness going in, y the brightness coming out, both 0 to 255.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CPoint {
    pub x: f64,
    pub y: f64,
}

/// A curve: points from left to right, always starting at x = 0 and ending at x = 255.
pub type Curve = Vec<CPoint>;

pub const MAX_POINTS: usize = 16;
/// No two points closer than this across.
pub const MIN_GAP: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Channel {
    All,
    R,
    G,
    B,
}

pub const CHANNELS: [Channel; 4] = [Channel::All, Channel::R, Channel::G, Channel::B];

impl Channel {
    pub fn index(self) -> usize {
        self as usize
    }
    pub fn word(self) -> &'static str {
        match self {
            Channel::All => "All colours",
            Channel::R => "Red",
            Channel::G => "Green",
            Channel::B => "Blue",
        }
    }
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo { lo } else if v > hi { hi } else { v }
}

/// JavaScript's `Math.round`: halves go up.
fn jr(v: f64) -> f64 {
    (v + 0.5).floor()
}

pub fn straight_curve() -> Curve {
    vec![CPoint { x: 0.0, y: 0.0 }, CPoint { x: 255.0, y: 255.0 }]
}

/// A curve read from points: sorted, held to 0..255, with the two ends in place and points kept apart.
pub fn clean_curve(raw: &[(f64, f64)]) -> Curve {
    let mut pts: Vec<CPoint> = raw.iter().filter(|(x, y)| x.is_finite() && y.is_finite()).map(|(x, y)| CPoint { x: jr(clamp(*x, 0.0, 255.0)), y: jr(clamp(*y, 0.0, 255.0)) }).collect();
    pts.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    let first = pts.iter().find(|p| p.x == 0.0).copied();
    let last = pts.iter().rev().find(|p| p.x == 255.0).copied();
    let mut out = vec![CPoint { x: 0.0, y: first.map_or(0.0, |p| p.y) }];
    for p in pts.iter().filter(|p| p.x > 0.0 && p.x < 255.0) {
        let prev = out[out.len() - 1];
        if p.x - prev.x >= MIN_GAP && 255.0 - p.x >= MIN_GAP && out.len() < MAX_POINTS - 1 {
            out.push(*p);
        }
    }
    out.push(CPoint { x: 255.0, y: last.map_or(255.0, |p| p.y) });
    out
}

/// What a curve makes of brightness `x` (0 to 255): a smooth line through the points that never overshoots between two of them
/// (a monotone cubic, Fritsch and Carlson).
pub fn eval_curve(c: &[CPoint], x: f64) -> f64 {
    let n = c.len();
    if n == 0 {
        return clamp(x, 0.0, 255.0);
    }
    if n == 1 || x <= c[0].x {
        return c[0].y;
    }
    if x >= c[n - 1].x {
        return c[n - 1].y;
    }
    let m = slopes(c);
    let mut i = 0;
    while i < n - 2 && x > c[i + 1].x {
        i += 1;
    }
    let h = c[i + 1].x - c[i].x;
    let t = (x - c[i].x) / h;
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * c[i].y + (t3 - 2.0 * t2 + t) * h * m[i] + (-2.0 * t3 + 3.0 * t2) * c[i + 1].y + (t3 - t2) * h * m[i + 1]
}

fn sign(v: f64) -> f64 {
    if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 }
}

fn slopes(c: &[CPoint]) -> Vec<f64> {
    let n = c.len();
    let h: Vec<f64> = (0..n - 1).map(|i| c[i + 1].x - c[i].x).collect();
    let d: Vec<f64> = (0..n - 1).map(|i| (c[i + 1].y - c[i].y) / h[i]).collect();
    let mut m = vec![0.0; n];
    if n == 2 {
        m[0] = d[0];
        m[1] = d[0];
        return m;
    }
    for i in 1..n - 1 {
        if d[i - 1] * d[i] <= 0.0 {
            m[i] = 0.0;
        } else {
            let w1 = 2.0 * h[i] + h[i - 1];
            let w2 = h[i] + 2.0 * h[i - 1];
            m[i] = (w1 + w2) / (w1 / d[i - 1] + w2 / d[i]);
        }
    }
    m[0] = end_slope(h[0], h[1], d[0], d[1]);
    m[n - 1] = end_slope(h[n - 2], h[n - 3], d[n - 2], d[n - 3]);
    m
}

fn end_slope(h0: f64, h1: f64, d0: f64, d1: f64) -> f64 {
    let mut m = ((2.0 * h0 + h1) * d0 - h0 * d1) / (h0 + h1);
    if sign(m) != sign(d0) {
        m = 0.0;
    } else if sign(d0) != sign(d1) && m.abs() > 3.0 * d0.abs() {
        m = 3.0 * d0;
    }
    m
}

/// The table for a curve: what each of the 256 brightnesses becomes.
pub fn curve_lut(c: &[CPoint]) -> [u8; 256] {
    let mut lut = [0u8; 256];
    for (i, v) in lut.iter_mut().enumerate() {
        *v = jr(clamp(eval_curve(c, i as f64), 0.0, 255.0)) as u8;
    }
    lut
}

/// The index of the point within `reach` of (x, y), or None.
pub fn point_near(c: &[CPoint], x: f64, y: f64, reach: f64) -> Option<usize> {
    let mut best = None;
    let mut best_d = reach * reach;
    for (i, p) in c.iter().enumerate() {
        let d = (p.x - x).powi(2) + (p.y - y).powi(2);
        if d <= best_d {
            best = Some(i);
            best_d = d;
        }
    }
    best
}

/// A point put on the curve at (x, y). Returns the new curve and the index of the new point (the old one when one is already there, None when the curve is full).
pub fn add_point(c: &[CPoint], x: f64, y: f64) -> (Curve, Option<usize>) {
    let (px, py) = (jr(clamp(x, 0.0, 255.0)), jr(clamp(y, 0.0, 255.0)));
    if let Some(near) = c.iter().position(|p| (p.x - px).abs() < MIN_GAP) {
        return (c.to_vec(), Some(near));
    }
    if c.len() >= MAX_POINTS {
        return (c.to_vec(), None);
    }
    let mut next = c.to_vec();
    next.push(CPoint { x: px, y: py });
    next.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    let at = next.iter().position(|p| p.x == px);
    (next, at)
}

/// Moves point `i`. The two ends stay at x = 0 and x = 255 and only go up and down; the others stay between their neighbours.
pub fn move_point(c: &[CPoint], i: usize, x: f64, y: f64) -> Curve {
    if i >= c.len() {
        return c.to_vec();
    }
    let last = c.len() - 1;
    let ny = jr(clamp(y, 0.0, 255.0));
    let nx = if i == 0 { 0.0 } else if i == last { 255.0 } else { jr(clamp(x, c[i - 1].x + MIN_GAP, c[i + 1].x - MIN_GAP)) };
    let mut out = c.to_vec();
    out[i] = CPoint { x: nx, y: ny };
    out
}

/// A point taken away. The two ends cannot be.
pub fn remove_point(c: &[CPoint], i: usize) -> Curve {
    if i == 0 || i + 1 >= c.len() {
        return c.to_vec();
    }
    c.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, p)| *p).collect()
}

pub fn is_straight(c: &[CPoint]) -> bool {
    c.len() == 2 && c[0].y == 0.0 && c[1].y == 255.0
}

/// Ready made curves, by the plain word for what they do: id, label, hint, points.
pub fn curve_presets() -> Vec<(&'static str, &'static str, &'static str, Curve)> {
    let c = |p: &[(f64, f64)]| p.iter().map(|(x, y)| CPoint { x: *x, y: *y }).collect::<Curve>();
    vec![
        ("lighter", "Lighter", "Lifts the middle of the picture, so it looks brighter without blowing out the lightest parts.", c(&[(0.0, 0.0), (128.0, 164.0), (255.0, 255.0)])),
        ("darker", "Darker", "Pulls the middle down, so the picture looks deeper without crushing the darkest parts.", c(&[(0.0, 0.0), (128.0, 94.0), (255.0, 255.0)])),
        ("contrast", "More contrast", "An S shape: darks get darker and lights get lighter. The usual way to rescue a flat, washed out picture.", c(&[(0.0, 0.0), (64.0, 44.0), (192.0, 214.0), (255.0, 255.0)])),
        ("flatter", "Less contrast", "A backwards S: darks lift and lights ease off, so a harsh picture calms down.", c(&[(0.0, 0.0), (64.0, 82.0), (192.0, 174.0), (255.0, 255.0)])),
        ("invert", "Flip it", "Light becomes dark and dark becomes light, like a photo negative.", c(&[(0.0, 255.0), (255.0, 0.0)])),
    ]
}

// ---------------------------------------------------------------- levels

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Levels {
    /// Anything this dark or darker becomes black. 0 to 253.
    pub black: f64,
    /// Anything this light or lighter becomes white. 2 to 255.
    pub white: f64,
    /// The midtones: 1 leaves them be, above 1 brightens them, below 1 darkens them.
    pub gamma: f64,
}

pub const GAMMA_RANGE: (f64, f64) = (0.1, 9.99);

pub fn neutral_levels() -> Levels {
    Levels { black: 0.0, white: 255.0, gamma: 1.0 }
}

pub fn clean_levels(black: f64, white: f64, gamma: f64) -> Levels {
    let num = |v: f64, lo: f64, hi: f64, d: f64| if v.is_finite() { clamp(v, lo, hi) } else { d };
    let mut b = jr(num(black, 0.0, 253.0, 0.0));
    let mut w = jr(num(white, 2.0, 255.0, 255.0));
    if w - b < 2.0 {
        b = b.min(253.0);
        w = b + 2.0;
    }
    Levels { black: b, white: w, gamma: jr(num(gamma, GAMMA_RANGE.0, GAMMA_RANGE.1, 1.0) * 100.0) / 100.0 }
}

/// Moves the darkest point, never past the lightest.
pub fn with_black(l: Levels, black: f64) -> Levels {
    clean_levels(black.min(l.white - 2.0), l.white, l.gamma)
}
/// Moves the lightest point, never below the darkest.
pub fn with_white(l: Levels, white: f64) -> Levels {
    clean_levels(l.black, white.max(l.black + 2.0), l.gamma)
}
pub fn with_gamma(l: Levels, gamma: f64) -> Levels {
    clean_levels(l.black, l.white, gamma)
}

/// What levels make of brightness `x`: stretch black..white to the full range, then bend the middle by the gamma.
pub fn levels_of(l: Levels, x: f64) -> f64 {
    let t = clamp((x - l.black) / (l.white - l.black), 0.0, 1.0);
    255.0 * t.powf(1.0 / l.gamma)
}

pub fn levels_lut(l: Levels) -> [u8; 256] {
    let mut lut = [0u8; 256];
    for (i, v) in lut.iter_mut().enumerate() {
        *v = jr(clamp(levels_of(l, i as f64), 0.0, 255.0)) as u8;
    }
    lut
}

pub fn is_neutral_levels(l: Levels) -> bool {
    l.black == 0.0 && l.white == 255.0 && (l.gamma - 1.0).abs() < 1e-9
}

/// Where the midtone handle sits across the black to white range: the brightness that comes out as half grey.
pub fn gamma_handle_at(l: Levels) -> f64 {
    l.black + (l.white - l.black) * 0.5f64.powf(l.gamma)
}

/// The gamma that puts the midtone handle at brightness `x`.
pub fn gamma_from_handle(l: Levels, x: f64) -> f64 {
    let t = clamp((x - l.black) / (l.white - l.black), 0.02, 0.98);
    clamp(t.ln() / 0.5f64.ln(), GAMMA_RANGE.0, GAMMA_RANGE.1)
}

// ---------------------------------------------------------------- the two together

/// Everything Curves and Levels say about a picture: levels and a curve for all the colours together, and for each colour on its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Tone {
    pub levels: [Levels; 4],
    pub curves: [Curve; 4],
}

pub fn neutral_tone() -> Tone {
    Tone { levels: [neutral_levels(); 4], curves: [straight_curve(), straight_curve(), straight_curve(), straight_curve()] }
}

pub fn is_neutral_tone(t: &Tone) -> bool {
    CHANNELS.iter().all(|c| is_neutral_levels(t.levels[c.index()]) && is_straight(&t.curves[c.index()]))
}

/// Which of the two have been changed: for naming the undo step.
pub fn what_changed(t: &Tone) -> (bool, bool) {
    (CHANNELS.iter().any(|c| !is_neutral_levels(t.levels[c.index()])), CHANNELS.iter().any(|c| !is_straight(&t.curves[c.index()])))
}

/// The three tables (red, green, blue). For each colour: the levels of all colours together, then that colour's own levels, then the curve of
/// all colours together, then that colour's own curve.
pub fn tone_luts(t: &Tone) -> [[u8; 256]; 3] {
    let lv_all = levels_lut(t.levels[0]);
    let cv_all = curve_lut(&t.curves[0]);
    let mut out = [[0u8; 256]; 3];
    for (k, ch) in [Channel::R, Channel::G, Channel::B].iter().enumerate() {
        let lv = levels_lut(t.levels[ch.index()]);
        let cv = curve_lut(&t.curves[ch.index()]);
        for i in 0..256 {
            out[k][i] = cv[cv_all[lv[lv_all[i] as usize] as usize] as usize];
        }
    }
    out
}

/// A new picture with the tables applied to every pixel that has something in it. See-through pixels stay as they are.
pub fn apply_luts(pixels: &[u8], luts: &[[u8; 256]; 3]) -> Vec<u8> {
    let mut out = pixels.to_vec();
    for px in out.chunks_exact_mut(4) {
        if px[3] == 0 {
            continue;
        }
        px[0] = luts[0][px[0] as usize];
        px[1] = luts[1][px[1] as usize];
        px[2] = luts[2][px[2] as usize];
    }
    out
}

// ---------------------------------------------------------------- the histogram

/// How many pixels there are of each brightness, for all together (the light the eye sees), red, green and blue. Pixels with nothing in them are
/// left out; `keep` (one flag per pixel) limits it to a selection.
pub fn histograms(pixels: &[u8], keep: Option<&[u8]>) -> [[u32; 256]; 4] {
    let mut h = [[0u32; 256]; 4];
    for (p, px) in pixels.chunks_exact(4).enumerate() {
        if px[3] == 0 || keep.is_some_and(|k| k.get(p).copied().unwrap_or(0) == 0) {
            continue;
        }
        let (r, g, b) = (px[0] as usize, px[1] as usize, px[2] as usize);
        h[1][r] += 1;
        h[2][g] += 1;
        h[3][b] += 1;
        let l = jr(0.2126 * r as f64 + 0.7152 * g as f64 + 0.0722 * b as f64) as usize;
        h[0][l.min(255)] += 1;
    }
    h
}

/// The black and white points that stretch a picture to use its whole range, ignoring the very few lightest and darkest pixels.
pub fn auto_points(hist: &[u32; 256], clip: f64) -> Option<(f64, f64)> {
    let total: u64 = hist.iter().map(|v| *v as u64).sum();
    if total == 0 {
        return None;
    }
    let limit = total as f64 * clip;
    let mut black = 0usize;
    let mut sum = 0.0;
    while black < 255 {
        sum += hist[black] as f64;
        if sum > limit {
            break;
        }
        black += 1;
    }
    let mut white = 255usize;
    sum = 0.0;
    while white > 0 {
        sum += hist[white] as f64;
        if sum > limit {
            break;
        }
        white -= 1;
    }
    if (white as i64) - (black as i64) < 2 {
        return None;
    }
    Some((black as f64, white as f64))
}

/// The default share left out at each end for auto levels.
pub const AUTO_CLIP: f64 = 0.005;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::io::Read;

    fn golden() -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelrest/tone.json.gz");
        let mut s = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).expect("the golden is there")).read_to_string(&mut s).unwrap();
        serde_json::from_str(&s).unwrap()
    }

    fn curve_of(v: &Value) -> Curve {
        v.as_array().unwrap().iter().map(|p| CPoint { x: p["x"].as_f64().unwrap(), y: p["y"].as_f64().unwrap() }).collect()
    }

    fn lut_of(v: &Value) -> Vec<u8> {
        v.as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as u8).collect()
    }

    fn levels_of_json(v: &Value) -> Levels {
        Levels { black: v["black"].as_f64().unwrap(), white: v["white"].as_f64().unwrap(), gamma: v["gamma"].as_f64().unwrap() }
    }

    #[test]
    fn curves_are_read_and_tabled_as_today_does() {
        let g = golden();
        for c in g["cleaned"].as_array().unwrap() {
            let raw: Vec<(f64, f64)> = c["raw"].as_array().map(|a| a.iter().filter_map(|p| Some((p["x"].as_f64()?, p["y"].as_f64()?))).collect()).unwrap_or_default();
            let want = curve_of(&c["curve"]);
            // A point with a word for a number is dropped by the filter, as in today's read.
            assert_eq!(clean_curve(&raw), want, "{}", c["raw"]);
        }
        for c in g["luts"].as_array().unwrap() {
            assert_eq!(curve_lut(&curve_of(&c["curve"])).to_vec(), lut_of(&c["lut"]), "{}", c["curve"]);
        }
    }

    #[test]
    fn levels_are_tabled_and_the_midtone_handle_goes_both_ways() {
        let g = golden();
        for l in g["levels"].as_array().unwrap() {
            let lv = clean_levels(l["raw"]["black"].as_f64().unwrap(), l["raw"]["white"].as_f64().unwrap(), l["raw"]["gamma"].as_f64().unwrap());
            assert_eq!(lv, levels_of_json(&l["levels"]));
            assert_eq!(levels_lut(lv).to_vec(), lut_of(&l["lut"]));
            assert!((gamma_handle_at(lv) - l["handle"].as_f64().unwrap()).abs() < 1e-9);
            assert!((gamma_from_handle(lv, 90.0) - l["back"].as_f64().unwrap()).abs() < 1e-9);
        }
    }

    #[test]
    fn dragging_points_on_a_curve_is_as_today() {
        let g = golden();
        let e = &g["edits"];
        let (c, i) = add_point(&straight_curve(), 100.0, 140.0);
        assert_eq!(c, curve_of(&e["add"]["curve"]));
        assert_eq!(i.map(|i| i as i64), e["add"]["index"].as_i64());
        let (c2, i2) = add_point(&c, 101.0, 10.0);
        assert_eq!((c2, i2.map(|i| i as i64)), (curve_of(&e["addNear"]["curve"]), e["addNear"]["index"].as_i64()));
        assert_eq!(move_point(&c, 1, 3.0, 300.0), curve_of(&e["move"]));
        assert_eq!(move_point(&straight_curve(), 0, 50.0, 40.0), curve_of(&e["moveEnd"]));
        assert_eq!(remove_point(&c, 1), curve_of(&e["remove"]));
        assert_eq!(remove_point(&straight_curve(), 0), curve_of(&e["removeEnd"]));
        assert_eq!(point_near(&c, 104.0, 138.0, 8.0).map(|i| i as i64), e["near"].as_i64());
    }

    #[test]
    fn a_whole_tone_makes_the_same_tables_and_the_same_picture() {
        let g = golden();
        let t = &g["tone"]["tone"];
        let mut tone = neutral_tone();
        for (k, ch) in ["all", "r", "g", "b"].iter().enumerate() {
            tone.levels[k] = levels_of_json(&t["levels"][ch]);
            tone.curves[k] = curve_of(&t["curves"][ch]);
        }
        let luts = tone_luts(&tone);
        for k in 0..3 {
            assert_eq!(luts[k].to_vec(), lut_of(&g["tone"]["luts"][k]), "table {k}");
        }
        let px = lut_of(&g["tone"]["px"]);
        assert_eq!(apply_luts(&px, &luts), lut_of(&g["tone"]["applied"]));
        assert!(!is_neutral_tone(&tone));
        assert!(is_neutral_tone(&neutral_tone()));
    }

    #[test]
    fn the_histogram_and_the_auto_points_are_as_today() {
        let g = golden();
        let px = lut_of(&g["tone"]["px"]);
        let h = histograms(&px, None);
        for (k, key) in ["all", "r", "g", "b"].iter().enumerate() {
            let want: Vec<u32> = g["hist"][key].as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as u32).collect();
            assert_eq!(h[k].to_vec(), want, "{key}");
        }
        let keep = lut_of(&g["hist"]["keep"]);
        let kept = histograms(&px, Some(&keep));
        let want: Vec<u32> = g["hist"]["kept"].as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as u32).collect();
        assert_eq!(kept[0].to_vec(), want);
        let pair = |v: &Value| if v.is_null() { None } else { Some((v["black"].as_f64().unwrap(), v["white"].as_f64().unwrap())) };
        assert_eq!(auto_points(&h[0], AUTO_CLIP), pair(&g["auto"]["real"]));
        assert_eq!(auto_points(&[0; 256], AUTO_CLIP), pair(&g["auto"]["none"]));
        let mut flat = [0u32; 256];
        flat[100] = 1;
        flat[101] = 1;
        assert_eq!(auto_points(&flat, AUTO_CLIP), None);
    }
}
