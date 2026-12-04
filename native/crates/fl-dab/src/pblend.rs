//! Procreate's blend modes on a single number (0 to 1): how a brush's grain and a dual brush's second stroke combine with the paint's
//! amount. `base` is the paint amount so far, `blend` is the grain or the second stroke. The numbers are Procreate's (0 Normal, 1
//! Multiply ... 10 Color Burn ... 28 Linear Height); the formulas are the usual ones for those names.
//! The modes that work on colour (Color, Luminosity, Hue, Saturation) have nothing to do on one number, so they act as Normal.

/// The modes that need more than `blend_channel`: the Height pair rise above the grain instead of combining with it.
pub const HEIGHT: i64 = 27;
pub const LINEAR_HEIGHT: i64 = 28;

fn color_burn(b: f64, s: f64) -> f64 {
    if b >= 1.0 {
        1.0
    } else if s <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - b) / s).min(1.0)
    }
}

fn color_dodge(b: f64, s: f64) -> f64 {
    if b <= 0.0 {
        0.0
    } else if s >= 1.0 {
        1.0
    } else {
        (b / (1.0 - s)).min(1.0)
    }
}

fn hard_light(b: f64, s: f64) -> f64 {
    if s <= 0.5 { 2.0 * b * s } else { 1.0 - 2.0 * (1.0 - b) * (1.0 - s) }
}

fn soft_light(b: f64, s: f64) -> f64 {
    if s <= 0.5 {
        b - (1.0 - 2.0 * s) * b * (1.0 - b)
    } else {
        let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
        b + (2.0 * s - 1.0) * (d - b)
    }
}

/// `base` and `blend` in 0 to 1, the result clamped to 0 to 1.
pub fn blend_channel(mode: i64, base: f64, blend: f64) -> f64 {
    let (b, s) = (base.clamp(0.0, 1.0), blend.clamp(0.0, 1.0));
    let v = match mode {
        1 => b * s,
        2 => b + s - b * s,
        3 => b + s,
        4 | 24 => b.max(s),
        5 => b + s - 2.0 * b * s,
        6 => (b - s).abs(),
        7 => b - s,
        8 => b + s - 1.0,
        9 => color_dodge(b, s),
        10 => color_burn(b, s),
        11 => hard_light(s, b),
        12 => hard_light(b, s),
        17 => soft_light(b, s),
        18 => b,
        19 | 25 => b.min(s),
        20 => {
            if b + s >= 1.0 { 1.0 } else { 0.0 }
        }
        21 => {
            if s <= 0.5 { color_burn(b, 2.0 * s) } else { color_dodge(b, 2.0 * (s - 0.5)) }
        }
        22 => b + 2.0 * s - 1.0,
        23 => {
            if s < 0.5 { b.min(2.0 * s) } else { b.max(2.0 * (s - 0.5)) }
        }
        26 => {
            if s <= 0.0 { 1.0 } else { b / s }
        }
        // Normal, and the colour modes (13 to 16), which act as Normal on one number.
        0 | 13..=16 => s,
        // Height modes are not a plain blend: they never get here from the grain, and as a dual brush they thin by the second stroke.
        _ => b * s,
    };
    v.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_burn_keeps_solid_and_eats_faint_paint_where_the_second_stroke_is_thin() {
        assert_eq!(blend_channel(10, 1.0, 0.0), 1.0);
        assert_eq!(blend_channel(10, 0.5, 0.0), 0.0);
        assert_eq!(blend_channel(10, 0.5, 1.0), 0.5);
        assert!((blend_channel(10, 0.8, 0.5) - 0.6).abs() < 1e-12);
        assert_eq!(blend_channel(10, 0.2, 0.5), 0.0);
    }

    #[test]
    fn the_plain_modes() {
        assert_eq!(blend_channel(0, 0.3, 0.7), 0.7);
        assert!((blend_channel(1, 0.5, 0.5) - 0.25).abs() < 1e-12);
        assert!((blend_channel(2, 0.5, 0.5) - 0.75).abs() < 1e-12);
        assert_eq!(blend_channel(3, 0.7, 0.7), 1.0);
        assert!((blend_channel(7, 0.7, 0.2) - 0.5).abs() < 1e-12);
        assert_eq!(blend_channel(7, 0.2, 0.7), 0.0);
        assert!((blend_channel(8, 0.7, 0.6) - 0.3).abs() < 1e-12);
        assert_eq!(blend_channel(20, 0.5, 0.5), 1.0);
        assert_eq!(blend_channel(20, 0.4, 0.5), 0.0);
        assert!((blend_channel(26, 0.2, 0.5) - 0.4).abs() < 1e-12);
        assert!((blend_channel(22, 0.5, 0.75) - 1.0).abs() < 1e-12);
        assert_eq!(blend_channel(13, 0.4, 0.9), 0.9);
    }
}
