//! The small value languages inside an SVG (`src/import/svg/values.ts`): colours, lengths and transforms.

use fl_geom::js::{clamp, round};
use regex::Regex;
use std::sync::OnceLock;

fn rx(cell: &'static OnceLock<Regex>, p: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(p).unwrap())
}

const NAMES: &str = "aliceblue f0f8ff,antiquewhite faebd7,aqua 00ffff,aquamarine 7fffd4,azure f0ffff,beige f5f5dc,bisque ffe4c4,black 000000,blanchedalmond ffebcd,blue 0000ff,blueviolet 8a2be2,brown a52a2a,burlywood deb887,cadetblue 5f9ea0,chartreuse 7fff00,chocolate d2691e,coral ff7f50,cornflowerblue 6495ed,cornsilk fff8dc,crimson dc143c,cyan 00ffff,darkblue 00008b,darkcyan 008b8b,darkgoldenrod b8860b,darkgray a9a9a9,darkgreen 006400,darkgrey a9a9a9,darkkhaki bdb76b,darkmagenta 8b008b,darkolivegreen 556b2f,darkorange ff8c00,darkorchid 9932cc,darkred 8b0000,darksalmon e9967a,darkseagreen 8fbc8f,darkslateblue 483d8b,darkslategray 2f4f4f,darkslategrey 2f4f4f,darkturquoise 00ced1,darkviolet 9400d3,deeppink ff1493,deepskyblue 00bfff,dimgray 696969,dimgrey 696969,dodgerblue 1e90ff,firebrick b22222,floralwhite fffaf0,forestgreen 228b22,fuchsia ff00ff,gainsboro dcdcdc,ghostwhite f8f8ff,gold ffd700,goldenrod daa520,gray 808080,green 008000,greenyellow adff2f,grey 808080,honeydew f0fff0,hotpink ff69b4,indianred cd5c5c,indigo 4b0082,ivory fffff0,khaki f0e68c,lavender e6e6fa,lavenderblush fff0f5,lawngreen 7cfc00,lemonchiffon fffacd,lightblue add8e6,lightcoral f08080,lightcyan e0ffff,lightgoldenrodyellow fafad2,lightgray d3d3d3,lightgreen 90ee90,lightgrey d3d3d3,lightpink ffb6c1,lightsalmon ffa07a,lightseagreen 20b2aa,lightskyblue 87cefa,lightslategray 778899,lightslategrey 778899,lightsteelblue b0c4de,lightyellow ffffe0,lime 00ff00,limegreen 32cd32,linen faf0e6,magenta ff00ff,maroon 800000,mediumaquamarine 66cdaa,mediumblue 0000cd,mediumorchid ba55d3,mediumpurple 9370db,mediumseagreen 3cb371,mediumslateblue 7b68ee,mediumspringgreen 00fa9a,mediumturquoise 48d1cc,mediumvioletred c71585,midnightblue 191970,mintcream f5fffa,mistyrose ffe4e1,moccasin ffe4b5,navajowhite ffdead,navy 000080,oldlace fdf5e6,olive 808000,olivedrab 6b8e23,orange ffa500,orangered ff4500,orchid da70d6,palegoldenrod eee8aa,palegreen 98fb98,paleturquoise afeeee,palevioletred db7093,papayawhip ffefd5,peachpuff ffdab9,peru cd853f,pink ffc0cb,plum dda0dd,powderblue b0e0e6,purple 800080,rebeccapurple 663399,red ff0000,rosybrown bc8f8f,royalblue 4169e1,saddlebrown 8b4513,salmon fa8072,sandybrown f4a460,seagreen 2e8b57,seashell fff5ee,sienna a0522d,silver c0c0c0,skyblue 87ceeb,slateblue 6a5acd,slategray 708090,slategrey 708090,snow fffafa,springgreen 00ff7f,steelblue 4682b4,tan d2b48c,teal 008080,thistle d8bfd8,tomato ff6347,turquoise 40e0d0,violet ee82ee,wheat f5deb3,white ffffff,whitesmoke f5f5f5,yellow ffff00,yellowgreen 9acd32";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

/// JavaScript's `parseFloat`: the number at the start of the text, NaN when there is none.
pub fn parse_float(s: &str) -> f64 {
    static R: OnceLock<Regex> = OnceLock::new();
    let t = s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if let Some(m) = rx(&R, r"^[+-]?(?:Infinity|(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)").find(t) {
        let m = m.as_str();
        return match m.trim_start_matches(['+', '-']) {
            "Infinity" => if m.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY },
            _ => m.parse().unwrap_or(f64::NAN),
        };
    }
    f64::NAN
}

/// JavaScript's `parseInt(s, 10)`.
pub fn parse_int(s: &str) -> f64 {
    static R: OnceLock<Regex> = OnceLock::new();
    let t = s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    match rx(&R, r"^[+-]?\d+").find(t) {
        Some(m) => m.as_str().parse().unwrap_or(f64::NAN),
        None => f64::NAN,
    }
}

fn hex2(n: f64) -> String {
    let v = round(clamp(n, 0.0, 255.0));
    if v.is_nan() { "NaN".into() } else { format!("{:02x}", v as u32) }
}

/// `#rrggbb`, or `#rrggbbaa` when it is not fully opaque.
pub fn to_hex(c: Rgba) -> String {
    format!("#{}{}{}{}", hex2(c.r), hex2(c.g), hex2(c.b), if c.a < 1.0 { hex2(c.a * 255.0) } else { String::new() })
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> [f64; 3] {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let k = |n: f64| (n + h / 30.0) % 12.0;
    let a = s * l.min(1.0 - l);
    let f = |n: f64| l - a * (-1.0f64).max((k(n) - 3.0).min((9.0 - k(n)).min(1.0)));
    [f(0.0) * 255.0, f(8.0) * 255.0, f(4.0) * 255.0]
}

fn name_hex(v: &str) -> Option<&'static str> {
    NAMES.split(',').find_map(|p| {
        let (n, h) = p.split_once(' ')?;
        (n == v).then_some(h)
    })
}

/// A CSS colour as red, green, blue and alpha, or None when it isn't one this reader knows (including "none").
pub fn parse_color(input: &str) -> Option<Rgba> {
    static FN: OnceLock<Regex> = OnceLock::new();
    static SPLIT: OnceLock<Regex> = OnceLock::new();
    let v = input.trim().to_lowercase();
    if v.is_empty() || v == "none" {
        return None;
    }
    if v == "transparent" {
        return Some(Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 });
    }
    if let Some(h) = v.strip_prefix('#') {
        if h.is_empty() || !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let h: String = if h.len() == 3 || h.len() == 4 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
        if h.len() != 6 && h.len() != 8 {
            return None;
        }
        let p = |a: usize, b: usize| u8::from_str_radix(&h[a..b], 16).unwrap() as f64;
        return Some(Rgba { r: p(0, 2), g: p(2, 4), b: p(4, 6), a: if h.len() == 8 { p(6, 8) / 255.0 } else { 1.0 } });
    }
    if let Some(c) = rx(&FN, r"^(rgba?|hsla?)\(\s*([^)]*)\)$").captures(&v) {
        let parts: Vec<&str> = rx(&SPLIT, r"[\s,/]+").split(&c[2]).filter(|p| !p.is_empty()).collect();
        if parts.len() < 3 {
            return None;
        }
        let pct = |p: &str, full: f64| if p.ends_with('%') { parse_float(p) / 100.0 * full } else { parse_float(p) };
        let alpha = if parts.len() < 4 { 1.0 } else { clamp(pct(parts[3], 1.0), 0.0, 1.0) };
        let alpha = if alpha.is_nan() { 1.0 } else { alpha };
        if c[1].starts_with("rgb") {
            let rgb: Vec<f64> = parts[..3].iter().map(|p| clamp(pct(p, 255.0), 0.0, 255.0)).collect();
            if rgb.iter().any(|x| x.is_nan()) {
                return None;
            }
            return Some(Rgba { r: rgb[0], g: rgb[1], b: rgb[2], a: alpha });
        }
        let h = parse_float(parts[0]);
        let s = clamp(parse_float(parts[1]) / 100.0, 0.0, 1.0);
        let l = clamp(parse_float(parts[2]) / 100.0, 0.0, 1.0);
        if h.is_nan() || s.is_nan() || l.is_nan() {
            return None;
        }
        let [r, g, b] = hsl_to_rgb(h, s, l);
        return Some(Rgba { r, g, b, a: alpha });
    }
    let named = name_hex(&v)?;
    let p = |a: usize, b: usize| u8::from_str_radix(&named[a..b], 16).unwrap() as f64;
    Some(Rgba { r: p(0, 2), g: p(2, 4), b: p(4, 6), a: 1.0 })
}

// ---------------------------------------------------------------- numbers and lengths

/// A length in user units. Plain numbers and px as they are, print units at 96 to the inch; `em` and `ex` against the font size, and
/// percentages against `of`. None when there is nothing to read.
pub fn parse_length(v: Option<&str>, of: f64, font_size: f64) -> Option<f64> {
    static R: OnceLock<Regex> = OnceLock::new();
    let v = v?;
    let m = rx(&R, r"(?i)^\s*([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)\s*([a-z%]*)\s*$").captures(v)?;
    let n = parse_float(&m[1]);
    let u = m[2].to_lowercase();
    Some(match u.as_str() {
        "" => n,
        "%" => n / 100.0 * of,
        "em" => n * font_size,
        "ex" => n * font_size * 0.5,
        "rem" => n * 16.0,
        "px" => n,
        "pt" => n * (96.0 / 72.0),
        "pc" => n * 16.0,
        "mm" => n * (96.0 / 25.4),
        "cm" => n * (96.0 / 2.54),
        "in" => n * 96.0,
        "q" => n * (96.0 / 101.6),
        _ => return None,
    })
}

/// A list of plain numbers separated by spaces and commas.
pub fn parse_numbers(v: Option<&str>) -> Vec<f64> {
    static R: OnceLock<Regex> = OnceLock::new();
    match v {
        None | Some("") => Vec::new(),
        Some(v) => rx(&R, r"(?i)[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?").find_iter(v).map(|m| parse_float(m.as_str())).collect(),
    }
}

// ---------------------------------------------------------------- transforms

/// [a, b, c, d, e, f]: x' = a x + c y + e, y' = b x + d y + f (the same as SVG's matrix()).
pub type Matrix = [f64; 6];

pub const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `m1` applied after `m2` (m1 * m2).
pub fn mul(m1: Matrix, m2: Matrix) -> Matrix {
    [
        m1[0] * m2[0] + m1[2] * m2[1],
        m1[1] * m2[0] + m1[3] * m2[1],
        m1[0] * m2[2] + m1[2] * m2[3],
        m1[1] * m2[2] + m1[3] * m2[3],
        m1[0] * m2[4] + m1[2] * m2[5] + m1[4],
        m1[1] * m2[4] + m1[3] * m2[5] + m1[5],
    ]
}

pub fn apply(m: Matrix, x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// How much the matrix scales lengths on average (the square root of its area change).
pub fn mean_scale(m: Matrix) -> f64 {
    (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
}

/// A transform attribute ("translate(10 20) rotate(45)"). None when it can't be read.
pub fn parse_transform(v: Option<&str>) -> Option<Matrix> {
    static R: OnceLock<Regex> = OnceLock::new();
    let Some(v) = v else { return Some(IDENTITY) };
    if v.trim().is_empty() {
        return Some(IDENTITY);
    }
    let mut m = IDENTITY;
    let (mut seen, mut last) = (0, 0usize);
    let junk = |s: &str| s.chars().any(|c| !(c.is_whitespace() || c == ','));
    for t in rx(&R, r"([a-zA-Z]+)\s*\(([^)]*)\)").captures_iter(v) {
        let whole = t.get(0).unwrap();
        if junk(&v[last..whole.start()]) {
            return None;
        }
        last = whole.end();
        seen += 1;
        let a = parse_numbers(Some(&t[2]));
        let get = |i: usize| a.get(i).copied();
        let n: Matrix = match &t[1] {
            "matrix" => {
                if a.len() != 6 {
                    return None;
                }
                [a[0], a[1], a[2], a[3], a[4], a[5]]
            }
            "translate" => {
                if a.is_empty() {
                    return None;
                }
                [1.0, 0.0, 0.0, 1.0, a[0], get(1).unwrap_or(0.0)]
            }
            "scale" => {
                if a.is_empty() {
                    return None;
                }
                [a[0], 0.0, 0.0, get(1).unwrap_or(a[0]), 0.0, 0.0]
            }
            "rotate" => {
                if a.is_empty() {
                    return None;
                }
                let r = (a[0] * std::f64::consts::PI) / 180.0;
                let (c, s) = (r.cos(), r.sin());
                let mut n = [c, s, -s, c, 0.0, 0.0];
                if a.len() >= 3 {
                    n = mul(mul([1.0, 0.0, 0.0, 1.0, a[1], a[2]], n), [1.0, 0.0, 0.0, 1.0, -a[1], -a[2]]);
                }
                n
            }
            "skewX" => {
                if a.is_empty() {
                    return None;
                }
                [1.0, 0.0, ((a[0] * std::f64::consts::PI) / 180.0).tan(), 1.0, 0.0, 0.0]
            }
            "skewY" => {
                if a.is_empty() {
                    return None;
                }
                [1.0, ((a[0] * std::f64::consts::PI) / 180.0).tan(), 0.0, 1.0, 0.0, 0.0]
            }
            _ => return None,
        };
        m = mul(m, n);
    }
    if seen == 0 || junk(&v[last..]) {
        return None;
    }
    m.iter().all(|x| x.is_finite()).then_some(m)
}
