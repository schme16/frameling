//! Guessing mouth shapes from a recording (`src/lipsync/analysis.ts`). No cloud: it listens in 10 ms steps (loudness, spectrum shape,
//! vowel resonances, how voiced it is, and how those move), a tiny classifier turns each step into odds for each mouth, the odds are
//! pooled into animation frames, and a smoothing pass keeps the mouth from flickering. It is a starting point you can fix by hand,
//! not a speech recogniser.

use crate::align::{align_line, blend_aligned};
use crate::chart::Mouth;
use crate::classify::classify_steps;
use crate::dsp::{measure_steps, step_count, step_rows, HopFeatures, HOP};
use crate::text::{line_mouths, Expected};

/// What can be changed about the guess.
#[derive(Clone, Debug, Default)]
pub struct MouthOptions {
    /// The fewest frames a mouth stays before changing (default 2). Lips-closed beats are allowed to be shorter.
    pub min_hold: Option<f64>,
    /// Frames to look further ahead: the mouth leads the sound by this many frames (default 0).
    pub lead: Option<f64>,
    /// What is said, typed in. Lines the sounds up with the words, which fixes many wrong guesses.
    pub text: Option<String>,
    /// The sounds of the typed words, already worked out (`words::expected_from_text`); used instead of `text` when given.
    pub expected: Option<Vec<Expected>>,
    /// Settings for the pooling and smoothing steps.
    pub tune: Tuning,
}

#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    /// How much more a lip-closing frame counts when pooling the steps in a frame (a short closure is easy to lose).
    pub mbp_boost: f64,
    pub fv_boost: f64,
    /// The cost of changing mouth between frames, in log-odds. Higher is steadier.
    pub switch_cost: f64,
    /// How far to trust the typed line over the sound, 0 to 1 (only when a line is given).
    pub text_weight: f64,
}

impl Default for Tuning {
    fn default() -> Tuning {
        DEFAULT_TUNING
    }
}

pub const DEFAULT_TUNING: Tuning = Tuning { mbp_boost: 2.0, fv_boost: 1.2, switch_cost: 0.8, text_weight: 0.4 };

/// Below this loudness (dB, mean square; about 0.00016 rms) a step is silence.
const SILENT_DB: f64 = -76.0;

/// Turns runs shorter than `min` frames into part of a neighbour, so nothing flickers.
pub fn hold_at_least(mouths: &[Mouth], min: f64, exempt: Mouth) -> Vec<Mouth> {
    let mut out = mouths.to_vec();
    if min <= 1.0 || out.len() < 2 {
        return out;
    }
    for _pass in 0..8 {
        let mut changed = false;
        let mut i = 0;
        while i < out.len() {
            let mut j = i;
            while j + 1 < out.len() && out[j + 1] == out[i] {
                j += 1;
            }
            let len = (j - i + 1) as f64;
            if len < min && out[i] != exempt {
                let prev = if i > 0 { Some(out[i - 1]) } else { None };
                let next = if j + 1 < out.len() { Some(out[j + 1]) } else { None };
                let to = match (prev, next) {
                    (Some(p), Some(n)) => {
                        // Prefer a neighbour that is not rest (the mouth should open early rather than late), then the longer one.
                        let len_of = |at: usize, dir: i64| -> i64 {
                            let mut k = at as i64;
                            while k + dir >= 0 && ((k + dir) as usize) < out.len() && out[(k + dir) as usize] == out[at] {
                                k += dir;
                            }
                            (k - at as i64).abs() + 1
                        };
                        if p == Mouth::Rest && n != Mouth::Rest {
                            Some(n)
                        } else if n == Mouth::Rest && p != Mouth::Rest {
                            Some(p)
                        } else if len_of(j + 1, 1) > len_of(i - 1, -1) {
                            Some(n)
                        } else {
                            Some(p)
                        }
                    }
                    (p, n) => p.or(n),
                };
                if let Some(to) = to {
                    if to != out[i] {
                        for k in i..=j {
                            out[k] = to;
                        }
                        changed = true;
                    }
                }
            }
            i = j + 1;
        }
        if !changed {
            break;
        }
    }
    out
}

/// Picks one mouth per frame from per-frame odds, by the best path through the frames where every change of mouth costs `switch_cost`
/// and no mouth stays for fewer than `min_hold` frames (the `free` mouth may be shorter: a lip closure is brief).
pub fn smooth_path(odds: &[[f32; 10]], switch_cost: f64, min_hold: f64, free: i64) -> Vec<usize> {
    let n = odds.len();
    if n == 0 {
        return Vec::new();
    }
    let k = 10usize;
    let hold = (js_round(min_hold)).max(1.0) as usize;
    // State (c, r): mouth c, having been on for r frames (r stops counting at `hold`).
    let s_len = k * hold;
    let at = |c: usize, r: usize| c * hold + (r - 1);
    let mut score = vec![f64::NEG_INFINITY; s_len];
    for c in 0..k {
        score[at(c, 1)] = (odds[0][c] as f64 + 1e-6).ln();
    }
    let mut from: Vec<Vec<i16>> = Vec::with_capacity(n);
    let settled = |c: usize| if c as i64 == free { 1 } else { hold };
    for i in 1..n {
        let mut next = vec![f64::NEG_INFINITY; s_len];
        let mut back = vec![0i16; s_len];
        // The best settled state of each mouth is where a change can start from.
        let (mut best_a, mut best_b): (i64, i64) = (-1, -1);
        for c in 0..k {
            for r in settled(c)..=hold {
                let st = at(c, r) as i64;
                if best_a < 0 || score[st as usize] > score[best_a as usize] {
                    best_b = best_a;
                    best_a = st;
                } else if best_b < 0 || score[st as usize] > score[best_b as usize] {
                    best_b = st;
                }
            }
        }
        let mouth_of = |st: i64| (st as usize) / hold;
        for c in 0..k {
            let e = (odds[i][c] as f64 + 1e-6).ln();
            // A new run starts from the best settled state of a different mouth.
            let origin = if best_a >= 0 && mouth_of(best_a) != c { best_a } else { best_b };
            if origin >= 0 && mouth_of(origin) != c && score[origin as usize] > f64::NEG_INFINITY {
                next[at(c, 1)] = score[origin as usize] - switch_cost + e;
                back[at(c, 1)] = origin as i16;
            }
            // A run goes on: one frame longer, and once at the cap it stays there.
            for r in 2..=hold {
                let mut bv = score[at(c, r - 1)];
                let mut bs = at(c, r - 1);
                if r == hold && score[at(c, r)] > bv {
                    bv = score[at(c, r)];
                    bs = at(c, r);
                }
                if bv > f64::NEG_INFINITY {
                    next[at(c, r)] = bv + e;
                    back[at(c, r)] = bs as i16;
                }
            }
            if hold == 1 && score[at(c, 1)] > f64::NEG_INFINITY && score[at(c, 1)] + e > next[at(c, 1)] {
                next[at(c, 1)] = score[at(c, 1)] + e;
                back[at(c, 1)] = at(c, 1) as i16;
            }
        }
        score = next;
        from.push(back);
    }
    let mut end = 0usize;
    for st in 1..s_len {
        if score[st] > score[end] {
            end = st;
        }
    }
    let mut path = vec![0usize; n];
    for i in (0..n).rev() {
        path[i] = end / hold;
        if i > 0 {
            end = from[i - 1][end] as usize;
        }
    }
    path
}

fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// Pools the per-step odds into per-frame odds: the average over the steps whose middle falls inside the frame.
pub fn pool_steps(steps: &[[f32; 10]], fps: f64, frames: usize, mbp_boost: f64, fv_boost: f64) -> Vec<[f32; 10]> {
    let mut mult = [1.0f64; 10];
    mult[Mouth::Mbp.index()] = mbp_boost;
    mult[Mouth::Fv.index()] = fv_boost;
    let mut out = Vec::with_capacity(frames);
    for i in 0..frames {
        let a = ((i as f64 / fps) / HOP - 0.5).ceil();
        let b = (((i as f64 + 1.0) / fps) / HOP - 0.5).ceil() - 1.0;
        let mut row = [0.0f32; 10];
        let mut cnt = 0usize;
        let lo = a.max(0.0) as i64;
        let hi = ((steps.len() as f64 - 1.0).min(a.max(b))) as i64;
        let mut h = lo;
        while h <= hi {
            for c in 0..10 {
                row[c] = (row[c] as f64 + steps[h as usize][c] as f64) as f32;
            }
            cnt += 1;
            h += 1;
        }
        if cnt == 0 {
            row[Mouth::Rest.index()] = 1.0;
        } else {
            let mut sum = 0.0f64;
            for c in 0..10 {
                let v = (row[c] as f64 / cnt as f64) * mult[c];
                sum += v;
                row[c] = v as f32;
            }
            for c in 0..10 {
                row[c] = (row[c] as f64 / sum) as f32;
            }
        }
        out.push(row);
    }
    out
}

/// From the measurements of every step to one mouth per frame: classify, line up the typed line, pool, smooth.
pub fn mouths_from_steps(feats: &[HopFeatures], fps: f64, frames: usize, opts: &MouthOptions) -> Vec<Mouth> {
    let min_hold = opts.min_hold.unwrap_or(2.0);
    let lead = js_round(opts.lead.unwrap_or(0.0)).max(0.0) as usize;
    let tune = opts.tune;
    let mut odds = classify_steps(&step_rows(feats));
    // Nothing but a whisper of sound is rest, however quiet the rest of the recording is.
    for (t, p) in odds.iter_mut().enumerate() {
        if feats[t].level < SILENT_DB {
            let mut r = [0.0f32; 10];
            r[Mouth::Rest.index()] = 1.0;
            *p = r;
        }
    }
    let expected: Vec<Expected> = match (&opts.expected, &opts.text) {
        (Some(e), _) => e.clone(),
        (None, Some(t)) if !t.is_empty() => line_mouths(t),
        _ => Vec::new(),
    };
    if !expected.is_empty() {
        if let Some(aligned) = align_line(&odds, &expected) {
            odds = blend_aligned(&odds, &aligned, tune.text_weight);
        }
    }
    let pooled = pool_steps(&odds, fps, frames, tune.mbp_boost, tune.fv_boost);
    let mouths: Vec<Mouth> = smooth_path(&pooled, tune.switch_cost, min_hold, Mouth::Mbp.index() as i64).into_iter().map(|c| crate::chart::MOUTHS[c]).collect();
    let mut out = hold_at_least(&mouths, min_hold, Mouth::Mbp);
    if lead > 0 {
        let pad = lead.min(out.len());
        out = out.split_off(lead.min(out.len()));
        out.extend(std::iter::repeat_n(Mouth::Rest, pad));
    }
    out
}

/// One mouth shape for each of `frames` frames, from a mono recording. Frame `i` covers the sound from `i / fps` to `(i + 1) / fps`
/// seconds. Silence is rest, closed lips are M B P, hissy sounds are F V or etc, voiced sounds are a vowel (A, E, O, U) or L.
pub fn guess_mouths(samples: &[f32], sample_rate: f64, fps: f64, frames: usize, opts: &MouthOptions) -> Vec<Mouth> {
    mouths_from_steps(&measure_steps(samples, sample_rate, 0, step_count(samples.len(), sample_rate)), fps, frames, opts)
}

/// Like `guess_mouths`, but reports how far along it is (0 to 1) as it listens, so a long sound can show a bar.
pub fn guess_mouths_with(samples: &[f32], sample_rate: f64, fps: f64, frames: usize, opts: &MouthOptions, mut progress: impl FnMut(f64)) -> Vec<Mouth> {
    let total = step_count(samples.len(), sample_rate);
    let mut feats: Vec<HopFeatures> = Vec::with_capacity(total);
    let chunk = 200;
    let mut from = 0;
    while from < total {
        feats.extend(measure_steps(samples, sample_rate, from, (from + chunk).min(total)));
        from += chunk;
        progress(((from) as f64 / total as f64).min(1.0));
    }
    mouths_from_steps(&feats, fps, frames, opts)
}

/// Folds channels into one (the average), for analysis.
pub fn to_mono(channels: &[Vec<f32>]) -> Vec<f32> {
    if channels.len() == 1 {
        return channels[0].clone();
    }
    let n = channels.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = vec![0.0f32; n];
    for c in channels {
        for (i, v) in c.iter().enumerate() {
            out[i] = (out[i] as f64 + *v as f64 / channels.len() as f64) as f32;
        }
    }
    out
}
