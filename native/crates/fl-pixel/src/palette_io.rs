//! Palette files in and out: GIMP `.gpl`, plain `.hex` (one RRGGBB per line) and JASC `.pal` (`src/pixel/palette-io.ts`). Pure text.

use crate::palette::{luma, Palette, MAX_PALETTE};
use fl_pen::js_round;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Gpl,
    Hex,
    Pal,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Gpl => "gpl",
            Format::Hex => "hex",
            Format::Pal => "pal",
        }
    }
}

fn hex2(n: f64) -> String {
    format!("{:02x}", js_round(n).clamp(0.0, 255.0) as u8)
}

fn rgb_hex(r: f64, g: f64, b: f64) -> String {
    format!("#{}{}{}", hex2(r), hex2(g), hex2(b))
}

fn rgb_of(c: &str) -> [u8; 3] {
    let t = c.replacen('#', "", 1);
    let part = |a: usize, b: usize| t.get(a..b).and_then(|s| u8::from_str_radix(s.trim_start_matches('+'), 16).ok()).unwrap_or(0);
    [part(0, 2), part(2, 4), part(4, 6)]
}

/// The three whole numbers a line starts with (`^(\d+)\s+(\d+)\s+(\d+)`).
fn three(line: &str) -> Option<[f64; 3]> {
    let mut rest = line;
    let mut out = [0.0; 3];
    for (i, o) in out.iter_mut().enumerate() {
        let n = rest.chars().take_while(|c| c.is_ascii_digit()).count();
        if n == 0 {
            return None;
        }
        *o = rest[..n].parse().ok()?;
        rest = &rest[n..];
        if i < 2 {
            let w = rest.chars().take_while(|c| c.is_whitespace()).map(char::len_utf8).sum::<usize>();
            if w == 0 {
                return None;
            }
            rest = &rest[w..];
        }
    }
    Some(out)
}

fn finish(name: &str, mut colors: Vec<String>) -> Result<Palette, String> {
    if colors.is_empty() {
        return Err("No colours were found in that file.".into());
    }
    colors.truncate(MAX_PALETTE);
    Ok(Palette { name: name.into(), colors, ..Default::default() })
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l))
}

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.is_char_boundary(prefix.len()) && s[..prefix.len()].eq_ignore_ascii_case(prefix)
}

pub fn parse_gpl(text: &str, fallback: &str) -> Result<Palette, String> {
    let all: Vec<&str> = lines(text).collect();
    if !starts_with_ci(all.first().map(|l| l.trim()).unwrap_or(""), "GIMP Palette") {
        return Err("That file doesn't start like a GIMP palette.".into());
    }
    let mut name = fallback.to_string();
    let mut colors = Vec::new();
    for raw in &all[1..] {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if starts_with_ci(line, "Name:") {
            let rest = line[5..].trim();
            if !rest.is_empty() {
                name = rest.to_string();
                continue;
            }
        }
        if line.starts_with('#') || starts_with_ci(line, "Columns:") {
            continue;
        }
        if let Some([r, g, b]) = three(line) {
            colors.push(rgb_hex(r, g, b));
        }
    }
    finish(&name, colors)
}

pub fn parse_hex_list(text: &str, fallback: &str) -> Result<Palette, String> {
    let mut colors = Vec::new();
    for raw in lines(text) {
        let t = raw.trim();
        let t = t.strip_prefix('#').unwrap_or(t);
        let ok = |s: &str| s.chars().all(|c| c.is_ascii_hexdigit());
        if (t.len() == 6 || t.len() == 8) && ok(t) {
            colors.push(format!("#{}", t[..6].to_lowercase()));
        }
    }
    finish(fallback, colors)
}

pub fn parse_jasc_pal(text: &str, fallback: &str) -> Result<Palette, String> {
    let all: Vec<&str> = lines(text).map(str::trim).collect();
    if all.first().copied() != Some("JASC-PAL") {
        return Err("That .pal file isn't a JASC palette. Only JASC .pal files can be read.".into());
    }
    let count: Option<usize> = all.get(2).and_then(|l| {
        let n = l.trim_start_matches(|c: char| c == '+').chars().take_while(|c| c.is_ascii_digit()).collect::<String>();
        n.parse().ok()
    });
    let mut colors = Vec::new();
    for line in all.iter().skip(3) {
        if let Some([r, g, b]) = three(line) {
            colors.push(rgb_hex(r, g, b));
        }
        if count.is_some_and(|c| colors.len() >= c) {
            break;
        }
    }
    finish(fallback, colors)
}

/// Reads a palette file by its name's ending.
pub fn parse_palette_file(file_name: &str, text: &str) -> Result<Palette, String> {
    let tail = file_name.rsplit(['\\', '/']).next().unwrap_or(file_name);
    let base = match tail.rfind('.') {
        Some(i) if i > 0 || tail.len() > 1 => &tail[..i],
        _ => tail,
    };
    let base = if base.is_empty() { "Palette" } else { base };
    let ext = file_name.rfind('.').map(|i| file_name[i + 1..].to_lowercase()).filter(|e| !e.contains('.') && !e.is_empty());
    match ext.as_deref() {
        Some("gpl") => return parse_gpl(text, base),
        Some("pal") => return parse_jasc_pal(text, base),
        Some("hex" | "txt") => return parse_hex_list(text, base),
        _ => {}
    }
    let t = text.trim();
    if starts_with_ci(t, "GIMP Palette") {
        return parse_gpl(text, base);
    }
    if t.starts_with("JASC-PAL") {
        return parse_jasc_pal(text, base);
    }
    parse_hex_list(text, base)
}

pub fn to_gpl(p: &Palette) -> String {
    let mut out = vec!["GIMP Palette".to_string(), format!("Name: {}", p.name), format!("Columns: {}", 16.min(1.max(p.colors.len()))), "#".to_string()];
    for c in &p.colors {
        let [r, g, b] = rgb_of(c);
        out.push(format!("{r:>3} {g:>3} {b:>3}\t{}", c.get(1..7).unwrap_or("")));
    }
    out.push(String::new());
    out.join("\n")
}

pub fn to_hex_list(p: &Palette) -> String {
    p.colors.iter().map(|c| c.get(1..7).unwrap_or("").to_lowercase()).collect::<Vec<_>>().join("\n") + "\n"
}

pub fn to_jasc_pal(p: &Palette) -> String {
    let mut out = vec!["JASC-PAL".to_string(), "0100".to_string(), p.colors.len().to_string()];
    for c in &p.colors {
        let [r, g, b] = rgb_of(c);
        out.push(format!("{r} {g} {b}"));
    }
    out.push(String::new());
    out.join("\r\n")
}

pub fn write_palette(p: &Palette, f: Format) -> String {
    match f {
        Format::Gpl => to_gpl(p),
        Format::Pal => to_jasc_pal(p),
        Format::Hex => to_hex_list(p),
    }
}

/// Groups colours by hue (greys first), dark to light within a group, so similar colours sit together.
pub fn sort_for_ramps(keys: &[u32]) -> Vec<u32> {
    let mut info: Vec<(i64, f64, u32)> = keys
        .iter()
        .map(|&k| {
            let (r, g, b) = (((k >> 16) & 255) as f64, ((k >> 8) & 255) as f64, (k & 255) as f64);
            let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
            let mut h = 0.0;
            if mx != mn {
                h = if mx == r { ((g - b) / (mx - mn) + 6.0) % 6.0 } else if mx == g { (b - r) / (mx - mn) + 2.0 } else { (r - g) / (mx - mn) + 4.0 };
            }
            let grey = mx - mn < 24.0;
            (if grey { -1 } else { (((h * 60.0 + 15.0) % 360.0) / 30.0).floor() as i64 }, luma(r, g, b), k)
        })
        .collect();
    info.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)));
    info.into_iter().map(|i| i.2).collect()
}

/// A palette from packed 0xRRGGBB colours, grouped by hue and dark to light so similar colours sit together (`paletteOfKeys`).
pub fn palette_of_keys(keys: &[u32], name: &str) -> Palette {
    let colors = sort_for_ramps(keys).into_iter().map(|k| format!("#{:02x}{:02x}{:02x}", (k >> 16) & 255, (k >> 8) & 255, k & 255)).collect();
    Palette { name: name.to_string(), colors, ..Default::default() }
}

/// The colours of an image as a palette, at most `max`. A picture with no more distinct colours than that keeps them as they are; with more,
/// `pick_colours` picks `max` colours that stand for the picture (`paletteFromPixels`).
pub fn palette_from_pixels(pixels: &[u8], name: &str, max: usize) -> Result<Palette, String> {
    let table = crate::quantise::table_of(pixels);
    if table.keys.is_empty() {
        return Err("That picture has no solid colours to take.".into());
    }
    Ok(palette_of_keys(&crate::quantise::pick_colours(&table, max), name))
}
