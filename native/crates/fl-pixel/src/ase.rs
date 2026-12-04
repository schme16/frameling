//! Adobe swatch files (.ase, "Adobe Swatch Exchange"), read into a palette (`src/pixel/ase-swatches.ts`). Colours in RGB, CMYK, LAB or Gray become
//! sRGB hex; groups become ramps (sections) of the palette with their names, and each colour keeps its name. Pure bytes in, a palette out.
//!
//! Layout (big-endian): "ASEF", version u16 x2, block count u32, then blocks of type u16 and length u32. A colour block holds a name (u16 length in
//! characters, UTF-16, ending in a zero), a four letter model, that model's floats, and a u16 kind. Type 0xC001 starts a group (with a name) and
//! 0xC002 ends it. Not the Aseprite sprite format, which also often ends in .ase.

use crate::palette::Palette;
use crate::palette::MAX_PALETTE;
use fl_pen::js_round;
use std::collections::BTreeMap;

/// True when the bytes start like an Adobe swatch file.
pub fn is_adobe_swatches(b: &[u8]) -> bool {
    b.len() >= 12 && &b[0..4] == b"ASEF"
}

pub struct SwatchResult {
    pub palette: Palette,
    /// Colours in the file, before the palette's limit.
    pub total: usize,
    /// How many were left out because the palette holds 256.
    pub cut: usize,
    /// Colours in a model this reader does not know.
    pub skipped: usize,
    /// Groups that came across as ramps.
    pub groups: usize,
}

fn clamp01(v: f64) -> f64 {
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
}

fn hex2(v: f64) -> String {
    format!("{:02x}", js_round(clamp01(v) * 255.0) as u8)
}

fn to_hex(r: f64, g: f64, b: f64) -> String {
    format!("#{}{}{}", hex2(r), hex2(g), hex2(b))
}

/// sRGB gamma on a linear channel (0 to 1).
fn gamma(c: f64) -> f64 {
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// CIE LAB (D50, L 0 to 100) to sRGB 0..1, through XYZ and a Bradford step to D65.
pub fn lab_to_rgb(l: f64, a: f64, b: f64) -> [f64; 3] {
    let fy = (l + 16.0) / 116.0;
    let fx = fy + a / 500.0;
    let fz = fy - b / 200.0;
    let e = 216.0 / 24389.0;
    let k = 24389.0 / 27.0;
    let f3 = |t: f64| if t * t * t > e { t * t * t } else { (116.0 * t - 16.0) / k };
    let xx = 0.9642 * f3(fx);
    let yy = if l > k * e { ((l + 16.0) / 116.0).powi(3) } else { l / k };
    let zz = 0.8249 * f3(fz);
    let x = 0.9555766 * xx - 0.0230393 * yy + 0.0631636 * zz;
    let y = -0.0282895 * xx + 1.0099416 * yy + 0.0210077 * zz;
    let z = 0.0122982 * xx - 0.020483 * yy + 1.3299098 * zz;
    let r = 3.2404542 * x - 1.5371385 * y - 0.4985314 * z;
    let g = -0.969266 * x + 1.8760108 * y + 0.041556 * z;
    let bl = 0.0556434 * x - 0.2040259 * y + 1.0572252 * z;
    [gamma(clamp01(r)), gamma(clamp01(g)), gamma(clamp01(bl))]
}

/// CMYK (each 0 to 1) to sRGB 0..1 by the plain formula, with no printer profile.
pub fn cmyk_to_rgb(c: f64, m: f64, y: f64, k: f64) -> [f64; 3] {
    let kk = 1.0 - clamp01(k);
    [(1.0 - clamp01(c)) * kk, (1.0 - clamp01(m)) * kk, (1.0 - clamp01(y)) * kk]
}

fn u16_at(b: &[u8], p: usize) -> u16 {
    u16::from_be_bytes([b[p], b[p + 1]])
}

fn u32_at(b: &[u8], p: usize) -> u32 {
    u32::from_be_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]])
}

/// Reads the swatch file. The error is words for a person.
pub fn parse_adobe_swatches(bytes: &[u8], fallback_name: &str) -> Result<SwatchResult, String> {
    if !is_adobe_swatches(bytes) {
        return Err("That file isn't an Adobe swatch file.".into());
    }
    let count = u32_at(bytes, 8) as usize;
    let mut colors: Vec<String> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut starts: Vec<usize> = Vec::new();
    let mut ramp_names: BTreeMap<usize, String> = BTreeMap::new();
    let (mut skipped, mut total, mut groups) = (0, 0, 0);
    let mut pending: Option<String> = None;
    let mut at = 12usize;
    let text = |p: usize, chars: usize| -> String {
        let mut units = Vec::new();
        let mut i = 0;
        while i < chars && p + i * 2 + 1 < bytes.len() {
            let u = u16_at(bytes, p + i * 2);
            if u != 0 {
                units.push(u);
            }
            i += 1;
        }
        String::from_utf16_lossy(&units).trim().to_string()
    };
    let mut n = 0;
    while n < count && at + 6 <= bytes.len() {
        n += 1;
        let (kind, len) = (u16_at(bytes, at), u32_at(bytes, at + 2) as usize);
        let body = at + 6;
        let end = bytes.len().min(body.saturating_add(len));
        at = end;
        if kind == 0xc001 || kind == 0x0001 {
            if body + 2 > end {
                continue;
            }
            let chars = u16_at(bytes, body) as usize;
            let name = text(body + 2, chars);
            let after = body + 2 + chars * 2;
            if kind == 0xc001 {
                pending = Some(name);
                continue;
            }
            if after + 4 > end {
                continue;
            }
            let model = String::from_utf8_lossy(&bytes[after..after + 4]).trim().to_uppercase();
            let f = |i: usize| if after + 4 + i * 4 + 4 <= end { f32::from_be_bytes([bytes[after + 4 + i * 4], bytes[after + 5 + i * 4], bytes[after + 6 + i * 4], bytes[after + 7 + i * 4]]) as f64 } else { 0.0 };
            let rgb = match model.as_str() {
                "RGB" => Some([f(0), f(1), f(2)]),
                "CMYK" => Some(cmyk_to_rgb(f(0), f(1), f(2), f(3))),
                "LAB" => Some(lab_to_rgb(f(0) * 100.0, f(1), f(2))),
                "GRAY" => Some([f(0), f(0), f(0)]),
                _ => None,
            };
            total += 1;
            let Some(rgb) = rgb else {
                skipped += 1;
                continue;
            };
            if colors.len() >= MAX_PALETTE {
                continue;
            }
            if let Some(g) = pending.take() {
                // The first colour of a group starts its ramp. A file that starts with a group needs no ramp for index 0.
                if !colors.is_empty() {
                    starts.push(colors.len());
                }
                if !g.is_empty() {
                    ramp_names.insert(colors.len(), g);
                }
                groups += 1;
            }
            colors.push(to_hex(rgb[0], rgb[1], rgb[2]));
            names.push(name);
        } else if kind == 0xc002 {
            pending = None;
        }
    }
    if colors.is_empty() {
        return Err("No colours were found in that swatch file.".into());
    }
    let mut palette = Palette { name: fallback_name.to_string(), colors: colors.clone(), ..Default::default() };
    if !starts.is_empty() {
        palette.ramps = starts;
    }
    if names.iter().any(|n| !n.is_empty()) {
        palette.names = Some(names);
    }
    palette.ramp_names = ramp_names;
    Ok(SwatchResult { total, cut: total.saturating_sub(skipped).saturating_sub(colors.len()), skipped, groups, palette })
}
