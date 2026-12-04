//! Waveform peaks (`src/audio/peaks.ts`): one small number per slice of time, worked out once per sound and reused for every zoom level.

/// Slices per second. Fine enough for the biggest zoom, small enough that a minute is 24 thousand numbers.
pub const PEAKS_PER_SECOND: f64 = 400.0;

/// JavaScript's Math.round: halves go up.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// Loudest sample in each slice (all channels together), 0 to 255 for 0 to full scale.
pub fn compute_peaks<T: Copy + Into<f64>>(channels: &[&[T]], sample_rate: f64, per_second: f64) -> Vec<u8> {
    let n = channels.iter().map(|c| c.len()).max().unwrap_or(0);
    let per = (sample_rate / per_second).max(1.0);
    let count = (n as f64 / per).ceil() as usize;
    let mut out = vec![0u8; count];
    for ch in channels {
        for (i, slot) in out.iter_mut().enumerate() {
            let a = (i as f64 * per).floor() as usize;
            let b = ch.len().min(((i + 1) as f64 * per).floor() as usize);
            let mut m = 0.0f64;
            for k in a..b {
                let v: f64 = ch[k].into();
                let v = v.abs();
                if v > m {
                    m = v;
                }
            }
            let q = js_round(m * 255.0).min(255.0) as u8;
            if q > *slot {
                *slot = q;
            }
        }
    }
    out
}

/// Boils the peaks down to one value per screen column for the part from `t0` seconds on, `sec_per_px` seconds per column. Each
/// column takes the loudest slice it covers. Returns values from 0 to 1.
pub fn column_peaks(peaks: &[u8], t0: f64, sec_per_px: f64, width: usize, per_second: f64) -> Vec<f32> {
    let mut out = vec![0.0f32; width];
    for (x, slot) in out.iter_mut().enumerate() {
        let a = ((t0 + x as f64 * sec_per_px) * per_second).floor().max(0.0) as usize;
        let b = (((t0 + (x + 1) as f64 * sec_per_px) * per_second).ceil().max((a + 1) as f64)) as usize;
        let mut m = 0u8;
        let mut i = a;
        while i < b && i < peaks.len() {
            if peaks[i] > m {
                m = peaks[i];
            }
            i += 1;
        }
        *slot = (m as f64 / 255.0) as f32;
    }
    out
}

/// How much to boost the drawing so a quiet recording still shows (never shrinks, never more than 4 times).
pub fn display_gain(peaks: &[u8]) -> f64 {
    let m = peaks.iter().copied().max().unwrap_or(0);
    if m == 0 { 1.0 } else { 4.0f64.min(1.0f64.max(230.0 / m as f64)) }
}
