//! The listening part of lip sync (`src/lipsync/dsp.ts`): slices a recording into 10 ms steps and measures each one (loudness, how the
//! energy is spread across the spectrum, the vowel resonances found with linear prediction, how voiced it is), then adds how those
//! numbers move around it. Plain functions, no audio device.

use std::f64::consts::PI;

/// In-place radix-2 FFT. `re` and `im` must be a power of two long.
pub fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = (-2.0 * PI) / len as f64;
        let (wr, wi) = (ang.cos(), ang.sin());
        let mut i = 0;
        while i < n {
            let (mut cr, mut ci) = (1.0f64, 0.0f64);
            for k in 0..len / 2 {
                let a = i + k;
                let b = a + len / 2;
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
            i += len;
        }
        len <<= 1;
    }
}

/// Linear prediction by Levinson-Durbin from autocorrelation `r` (length order + 1). Returns a[0..=order] with a[0] = 1, or None if flat.
pub fn levinson(r: &[f64], order: usize) -> Option<Vec<f64>> {
    if !(r[0] > 0.0) {
        return None;
    }
    let mut a = vec![0.0; order + 1];
    let mut tmp = vec![0.0; order + 1];
    a[0] = 1.0;
    let mut err = r[0];
    for i in 1..=order {
        let mut acc = r[i];
        for j in 1..i {
            acc += a[j] * r[i - j];
        }
        let k = -acc / err;
        for j in 1..i {
            tmp[j] = a[j] + k * a[i - j];
        }
        a[1..i].copy_from_slice(&tmp[1..i]);
        a[i] = k;
        err *= 1.0 - k * k;
        if !(err > 1e-12 * r[0]) {
            break;
        }
    }
    Some(a)
}

/// The step between measurements, in seconds.
pub const HOP: f64 = 0.01;
const WINDOW: f64 = 0.03;
/// Number of log-spaced bands that describe the spectrum's shape.
pub const BANDS: usize = 12;
const LPC_BINS: usize = 128;
const LPC_TOP: f64 = 5500.0;
const LPC_ORDER: usize = 12;

fn band_edges() -> [f64; BANDS + 1] {
    let mut e = [0.0; BANDS + 1];
    let (lo, hi) = (80.0f64, 7600.0f64);
    for (i, v) in e.iter_mut().enumerate() {
        *v = lo * (hi / lo).powf(i as f64 / BANDS as f64);
    }
    e
}

/// What is measured at one step.
#[derive(Clone, Debug)]
pub struct HopFeatures {
    /// Loudness in dB (mean square).
    pub level: f64,
    /// Spectrum shape: energy in each band in dB, minus the average of the bands.
    pub bands: [f64; BANDS],
    /// Spectral centroid, log2 of Hz.
    pub centroid: f64,
    /// Vowel resonances from linear prediction, in Hz (a guess is filled in when none is found).
    pub f1: f64,
    pub f2: f64,
    pub f3: f64,
    /// How regular the sound is at voice pitches: 0 (noise) to 1 (a clean tone).
    pub voicing: f64,
}

pub const DB_FLOOR: f64 = -100.0;
fn db(x: f64) -> f64 {
    if x > 1e-10 { 10.0 * x.log10() } else { DB_FLOOR }
}

/// Measures one slice of a recording. `seg` is the window, already cut out.
pub fn hop_features(seg: &[f32], sample_rate: f64) -> Option<HopFeatures> {
    let len = seg.len();
    if len < 32 {
        return None;
    }
    let mut ms = 0.0f64;
    for &v in seg {
        let v = v as f64;
        ms += v * v;
    }
    ms /= len as f64;
    let level = db(ms);
    let mut n = 64usize;
    while n < len {
        n <<= 1;
    }
    let mut re = vec![0.0f64; n];
    let mut im = vec![0.0f64; n];
    for i in 0..len {
        re[i] = seg[i] as f64 * (0.5 - 0.5 * ((2.0 * PI * i as f64) / (len as f64 - 1.0)).cos());
    }
    fft(&mut re, &mut im);
    let half = n / 2;
    let mut power = vec![0.0f64; half + 1];
    for k in 0..=half {
        power[k] = re[k] * re[k] + im[k] * im[k];
    }
    let hz = sample_rate / n as f64;
    let nyq = sample_rate / 2.0;
    let sum_bins = |a: f64, b: f64| -> f64 {
        let from = (a / hz).ceil().max(1.0) as usize;
        let to = ((b / hz).floor().min(half as f64 - 1.0)).max(-1.0);
        let mut s = 0.0;
        if to < 0.0 {
            return s;
        }
        let to = to as usize;
        let mut k = from;
        while k <= to {
            s += power[k];
            k += 1;
        }
        s
    };
    let edges = band_edges();
    let mut band_db = [0.0f64; BANDS];
    let (mut total, mut wsum) = (0.0f64, 0.0f64);
    for b in 0..BANDS {
        let e = if edges[b] < nyq { sum_bins(edges[b], edges[b + 1].min(nyq)) } else { 0.0 };
        total += e;
        wsum += e * (edges[b] * edges[b + 1]).sqrt();
        band_db[b] = db(e / n as f64 / n as f64);
    }
    let mean = band_db.iter().sum::<f64>() / BANDS as f64;
    let mut bands = [0.0f64; BANDS];
    for b in 0..BANDS {
        bands[b] = (band_db[b] - mean).clamp(-40.0, 40.0);
    }
    let centroid = if total > 0.0 { (wsum / total).log2() } else { 9.0 };

    // Spectral envelope by linear prediction on the band-limited, pre-emphasised power spectrum.
    let top = LPC_TOP.min(nyq * 0.98);
    let bw = top / LPC_BINS as f64;
    let mut ac = vec![0.0f64; 2 * LPC_BINS];
    let mut ac_im = vec![0.0f64; 2 * LPC_BINS];
    for j in 0..LPC_BINS {
        let f0 = j as f64 * bw;
        let f1 = f0 + bw;
        let k0 = ((f0 / hz).floor().max(0.0)) as usize;
        let k1 = (((f1 / hz).ceil() - 1.0).min(half as f64)).max(k0 as f64) as usize;
        let mut p = 0.0;
        for k in k0..=k1 {
            p += power[k];
        }
        p /= (k1 - k0 + 1) as f64;
        let w = (PI * (j as f64 + 0.5) * bw) / nyq;
        p *= 1.9409 - 1.94 * w.cos();
        ac[j] = p;
        ac[2 * LPC_BINS - 1 - j] = p;
    }
    fft(&mut ac, &mut ac_im);
    let mut r = [0.0f64; LPC_ORDER + 1];
    for i in 0..=LPC_ORDER {
        r[i] = ac[i] * (1.0 - 0.0004 * (i * i) as f64);
    }
    r[0] *= 1.0001;
    let (mut f1, mut f2, mut f3) = (0.0f64, 0.0f64, 0.0f64);
    if let Some(lpc) = levinson(&r, LPC_ORDER) {
        let mut pr = vec![0.0f64; 2 * LPC_BINS];
        let mut pi = vec![0.0f64; 2 * LPC_BINS];
        pr[..=LPC_ORDER].copy_from_slice(&lpc[..=LPC_ORDER]);
        fft(&mut pr, &mut pi);
        let mut env = vec![0.0f64; LPC_BINS + 1];
        for j in 0..=LPC_BINS {
            env[j] = 1.0 / (pr[j] * pr[j] + pi[j] * pi[j] + 1e-12);
        }
        let mut peaks: Vec<f64> = Vec::new();
        let bin_hz = top / LPC_BINS as f64;
        for j in 2..LPC_BINS - 1 {
            if env[j] > env[j - 1] && env[j] >= env[j + 1] {
                // Parabolic refinement of the peak position.
                let a = env[j - 1].ln();
                let b = env[j].ln();
                let c = env[j + 1].ln();
                let d = a - 2.0 * b + c;
                let off = if d < 0.0 { (0.5 * (a - c)) / d } else { 0.0 };
                peaks.push((j as f64 + off) * bin_hz);
            }
        }
        let in_range: Vec<f64> = peaks.into_iter().filter(|f| *f >= 180.0).collect();
        f1 = in_range.iter().copied().find(|f| *f < 1200.0).unwrap_or(0.0);
        f2 = in_range.iter().copied().find(|f| *f > f1 + 200.0).unwrap_or(0.0);
        f3 = in_range.iter().copied().find(|f| *f > f2 + 300.0).unwrap_or(0.0);
    }

    // Voicing: the strongest regular repeat at voice pitches in the low part of the spectrum.
    let voicing = {
        let low_top = 1000.0f64.min(nyq);
        let k_top = (half as f64).min((low_top / hz).floor()) as usize;
        let mut cr = vec![0.0f64; n];
        let mut ci = vec![0.0f64; n];
        for k in 1..=k_top {
            cr[k] = power[k];
            cr[n - k] = power[k];
        }
        fft(&mut cr, &mut ci);
        let lag_min = 2.0f64.max((sample_rate / 400.0).floor()) as usize;
        let lag_max = ((n / 2 - 1) as f64).min((sample_rate / 70.0).ceil()) as usize;
        let mut best = 0.0f64;
        for lag in lag_min..=lag_max {
            if cr[lag] > best {
                best = cr[lag];
            }
        }
        if cr[0] > 0.0 { (best / cr[0]).clamp(0.0, 1.0) } else { 0.0 }
    };
    // `f1 || 500` in JavaScript: zero (not found) takes the guess.
    let or = |v: f64, d: f64| if v == 0.0 { d } else { v };
    Some(HopFeatures { level, bands, centroid, f1: or(f1, 500.0), f2: or(f2, 1500.0), f3: or(f3, 2600.0), voicing })
}

/// The number of numbers `step_rows` gives for each step.
pub const FEATURE_COUNT: usize = 1 + 1 + BANDS + 1 + 3 + 1 + 6 + 2 + 2 + 2;
const DELTAS: [i64; 6] = [-6, -4, -2, 2, 4, 6];

fn silent() -> HopFeatures {
    HopFeatures { level: DB_FLOOR, bands: [0.0; BANDS], centroid: 9.0, f1: 500.0, f2: 1500.0, f3: 2600.0, voicing: 0.0 }
}

/// How many 10 ms steps a recording has.
pub fn step_count(length: usize, sample_rate: f64) -> usize {
    (length as f64 / (HOP * sample_rate)).ceil().max(0.0) as usize
}

/// JavaScript's Math.round: halves go up.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// Measures steps `from` up to (not including) `to`.
pub fn measure_steps(samples: &[f32], sample_rate: f64, from: usize, to: usize) -> Vec<HopFeatures> {
    let win = js_round(WINDOW * sample_rate) as i64;
    let hop_samples = HOP * sample_rate;
    let mut out = Vec::with_capacity(to.saturating_sub(from));
    for h in from..to {
        let centre = js_round((h as f64 + 0.5) * hop_samples) as i64;
        let a = (centre - (win >> 1)).max(0);
        let b = (samples.len() as i64).min(a + win);
        let f = if centre >= samples.len() as i64 || b < a { None } else { hop_features(&samples[a as usize..b as usize], sample_rate) };
        out.push(f.unwrap_or_else(silent));
    }
    out
}

/// Same as `measure_steps` for the whole recording at once, then `step_rows`.
pub fn step_features(samples: &[f32], sample_rate: f64) -> Vec<Vec<f32>> {
    step_rows(&measure_steps(samples, sample_rate, 0, step_count(samples.len(), sample_rate)))
}

/// One row of numbers for every step, ready for the classifier: the step's own measurements, how it compares with the loudest and
/// quietest parts of the whole recording, and how loudness, voicing and brightness move around it (the dips that mean lips closing).
pub fn step_rows(feats: &[HopFeatures]) -> Vec<Vec<f32>> {
    let mut levels: Vec<f64> = feats.iter().map(|f| f.level).filter(|v| *v > DB_FLOOR).collect();
    levels.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    let pick = |q: f64| -> f64 {
        if levels.is_empty() {
            DB_FLOOR
        } else {
            levels[(levels.len() - 1).min((q * levels.len() as f64).floor() as usize)]
        }
    };
    let loud = pick(0.95);
    let quiet = pick(0.05).min(loud - 3.0);
    let last = feats.len() as i64 - 1;
    let at = |i: i64| &feats[i.clamp(0, last.max(0)) as usize];
    let mut out = Vec::with_capacity(feats.len());
    for h in 0..feats.len() {
        let hi = h as i64;
        let f = &feats[h];
        let mut row: Vec<f64> = Vec::with_capacity(FEATURE_COUNT);
        row.push((f.level - loud).max(-60.0) / 20.0);
        row.push((f.level - quiet).clamp(0.0, 60.0) / 20.0);
        for b in f.bands {
            row.push(b / 10.0);
        }
        row.push((f.centroid - 9.0) / 1.5);
        row.push((f.f1 / 500.0).log2());
        row.push((f.f2 / 1500.0).log2());
        row.push((f.f3 / 2600.0).log2());
        row.push(f.voicing);
        for d in DELTAS {
            row.push((at(hi + d).level - f.level).clamp(-60.0, 60.0) / 20.0);
        }
        row.push(at(hi - 3).voicing);
        row.push(at(hi + 3).voicing);
        row.push((at(hi - 3).centroid - f.centroid) / 1.5);
        row.push((at(hi + 3).centroid - f.centroid) / 1.5);
        // The loudest of the sound just before and just after: a dip between two loud parts is a closure.
        let (mut before, mut after) = (DB_FLOOR, DB_FLOOR);
        for k in 3..=10 {
            before = before.max(at(hi - k).level);
            after = after.max(at(hi + k).level);
        }
        row.push((before.min(after) - f.level).clamp(0.0, 60.0) / 20.0);
        row.push((before.max(after) - f.level).clamp(0.0, 60.0) / 20.0);
        out.push(row.into_iter().map(|v| v as f32).collect());
    }
    out
}
