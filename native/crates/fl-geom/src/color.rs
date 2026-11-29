//! The small corner of `src/ui/themes/color.ts` that geometry needs: reading `#rgb` and `#rrggbb`, and mixing two colours.

/// `[r, g, b]` in 0 to 255.
pub type Rgb = [f64; 3];

/// `#rgb` or `#rrggbb` (the leading # is needed) to [r, g, b], or `None` when it isn't one.
pub fn parse_hex(s: &str) -> Option<Rgb> {
    let s = s.trim();
    let h = s.strip_prefix('#')?;
    if !(h.len() == 3 || h.len() == 6) || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let full: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_owned() };
    let byte = |i: usize| u8::from_str_radix(&full[i..i + 2], 16).unwrap() as f64;
    Some([byte(0), byte(2), byte(4)])
}

fn clamp01(n: f64) -> f64 {
    crate::js::min(1.0, crate::js::max(0.0, n))
}

/// `#rrggbb` from numbers (each rounded and held to 0 to 255).
pub fn to_hex(c: Rgb) -> String {
    let p = |n: f64| {
        let v = crate::js::round(crate::js::min(255.0, crate::js::max(0.0, n)));
        format!("{:02x}", if v.is_nan() { 0 } else { v as u32 })
    };
    format!("#{}{}{}", p(c[0]), p(c[1]), p(c[2]))
}

/// `share` of `a` (0 to 1) mixed with the rest of `b`, like CSS color-mix in srgb.
pub fn mix(a: &str, b: &str, share: f64) -> String {
    let x = parse_hex(a).unwrap_or([0.0; 3]);
    let y = parse_hex(b).unwrap_or([0.0; 3]);
    let t = clamp01(share);
    to_hex([x[0] * t + y[0] * (1.0 - t), x[1] * t + y[1] * (1.0 - t), x[2] * t + y[2] * (1.0 - t)])
}
