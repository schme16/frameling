//! Ruler maths: which ticks to draw and what to call them, for a stretch of the page at a zoom, in the chosen unit
//! (`src/canvas/rulerTicks.ts`), and the units themselves (`src/core/units.ts`). Pure. Held to `goldens/canvas/ruler.json.gz`
//! (`test/native/rulers.gen.test.ts`).

/// How thick the rulers are, in points.
pub const RULER: f64 = 20.0;
/// Numbered ticks are at least this far apart on screen.
const MAJOR_MIN_PX: f64 = 56.0;
/// Small ticks are at least this far apart on screen.
const MINOR_MIN_PX: f64 = 5.0;

pub const DEFAULT_DPI: f64 = 96.0;

/// The units a size can be shown in: the word that is saved, what it's called, and the decimal places shown.
pub const UNITS: [(&str, &str, i32); 5] = [("px", "Pixels", 0), ("mm", "Millimetres", 1), ("cm", "Centimetres", 2), ("in", "Inches", 2), ("pt", "Points", 1)];

fn per_inch(unit: &str) -> f64 {
    match unit {
        "mm" => 25.4,
        "cm" => 2.54,
        "in" => 1.0,
        "pt" => 72.0,
        _ => 0.0,
    }
}

fn places(unit: &str) -> i32 {
    UNITS.iter().find(|u| u.0 == unit).map_or(0, |u| u.2)
}

/// JavaScript's `Math.round`: halves go up.
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// A sensible DPI: a number in range, else the default.
pub fn clean_dpi(dpi: f64) -> f64 {
    if dpi.is_finite() && (1.0..=10000.0).contains(&dpi) { dpi } else { DEFAULT_DPI }
}

/// Pixels to the unit.
pub fn px_to(px: f64, unit: &str, dpi: f64) -> f64 {
    if unit == "px" { px } else { (px / clean_dpi(dpi)) * per_inch(unit) }
}

/// The unit to pixels (not rounded).
pub fn to_px(value: f64, unit: &str, dpi: f64) -> f64 {
    if unit == "px" { value } else { (value / per_inch(unit)) * clean_dpi(dpi) }
}

/// Rounds to the places the unit shows.
pub fn round_in(value: f64, unit: &str) -> f64 {
    let f = 10f64.powi(places(unit));
    js_round(value * f) / f
}

/// A number the way the interface shows it: no trailing zeros ("12.5", not "12.50").
pub fn show_number(value: f64, unit: &str) -> String {
    let v = round_in(value, unit);
    if v == 0.0 { "0".into() } else { format!("{v}") }
}

/// The smallest of 1, 2, 5, 10, 20, 50... (or 0.1, 0.2, 0.5...) that is at least `min`.
pub fn nice_step(min: f64) -> f64 {
    if !(min > 0.0) || !min.is_finite() {
        return 1.0;
    }
    let p = 10f64.powf(min.log10().floor());
    for m in [1.0, 2.0, 5.0, 10.0] {
        if m * p >= min - 1e-12 {
            return m * p;
        }
    }
    10.0 * p
}

/// How many small steps between numbered ticks, as many as fit (10, 5, 4, 2 or none).
pub fn subdivisions(major: f64, screen_per_unit: f64) -> i64 {
    let mant = js_round(major / 10f64.powf((major.log10() + 1e-9).floor())) as i64;
    let options: &[i64] = match mant {
        2 => &[4, 2],
        5 => &[5],
        _ => &[10, 5, 2],
    };
    for &n in options {
        if (major / n as f64) * screen_per_unit >= MINOR_MIN_PX {
            return n;
        }
    }
    1
}

#[derive(Debug, Default, PartialEq)]
pub struct Ticks {
    /// Numbered ticks: where (page pixels) and what they say.
    pub major: Vec<(f64, String)>,
    /// Small ticks, in page pixels, with whether it is the one halfway between numbers (drawn a little longer).
    pub minor: Vec<(f64, bool)>,
}

/// Ticks for the page from `from` to `to` (page pixels) at `zoom` (screen pixels per page pixel).
pub fn ruler_ticks(from: f64, to: f64, zoom: f64, unit: &str, dpi: f64) -> Ticks {
    let px_per_unit = to_px(1.0, unit, dpi);
    let screen_per_unit = zoom * px_per_unit;
    let major = nice_step(MAJOR_MIN_PX / screen_per_unit);
    let n = subdivisions(major, screen_per_unit);
    let minor_step = major / n as f64;
    let u0 = px_to(from.min(to), unit, dpi);
    let u1 = px_to(from.max(to), unit, dpi);
    let places = ((-(major.log10() + 1e-9).floor()) as i64).max(0) as usize;
    let mut out = Ticks::default();
    let i0 = (u0 / minor_step).floor() as i64;
    let i1 = (u1 / minor_step).ceil() as i64;
    // A cap keeps a silly zoom from making millions of ticks.
    if i1 - i0 > 5000 {
        return out;
    }
    for i in i0..=i1 {
        let v = i as f64 * minor_step;
        let at = to_px(v, unit, dpi);
        if i % n == 0 {
            out.major.push((at, format_tick(v, places)));
        } else {
            out.minor.push((at, n % 2 == 0 && i % n == n / 2));
        }
    }
    out
}

fn format_tick(v: f64, places: usize) -> String {
    let s = format!("{v:.places$}");
    // "-0", "-0.0" and so on are just 0 (a plain "0.0" stays as it is).
    if s.starts_with('-') && s[1..].chars().all(|c| c == '0' || c == '.') { "0".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn golden() -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/canvas/ruler.json.gz");
        let mut text = String::new();
        std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&std::fs::read(path).unwrap()[..]), &mut text).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    /// A number the golden wrote, or the word for one JSON cannot hold.
    fn num(v: &Value) -> f64 {
        match v {
            Value::String(s) => match s.as_str() {
                "NaN" => f64::NAN,
                "Infinity" => f64::INFINITY,
                "-Infinity" => f64::NEG_INFINITY,
                o => panic!("{o}"),
            },
            v => v.as_f64().unwrap(),
        }
    }

    fn close(a: f64, b: f64) -> bool {
        a == b || (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
    }

    #[test]
    fn units_are_todays() {
        for c in golden()["conv"].as_array().unwrap() {
            let (unit, dpi, v) = (c["unit"].as_str().unwrap(), num(&c["dpi"]), num(&c["v"]));
            assert_eq!(clean_dpi(dpi), num(&c["clean"]));
            assert!(close(px_to(v, unit, dpi), num(&c["pxTo"])), "{c}");
            assert!(close(to_px(v, unit, dpi), num(&c["toPx"])), "{c}");
            assert_eq!(round_in(v, unit), num(&c["round"]), "{c}");
            assert_eq!(show_number(v, unit), c["show"].as_str().unwrap(), "{c}");
        }
    }

    #[test]
    fn steps_and_subdivisions_are_todays() {
        let g = golden();
        for c in g["nice"].as_array().unwrap() {
            assert!(close(nice_step(num(&c["min"])), num(&c["out"])), "{c}");
        }
        for c in g["subs"].as_array().unwrap() {
            assert_eq!(subdivisions(num(&c["major"]), num(&c["spu"])), c["out"].as_i64().unwrap(), "{c}");
        }
    }

    #[test]
    fn ticks_are_todays() {
        let g = golden();
        let mut nonempty = 0;
        for c in g["ticks"].as_array().unwrap() {
            let t = ruler_ticks(num(&c["from"]), num(&c["to"]), num(&c["zoom"]), c["unit"].as_str().unwrap(), num(&c["dpi"]));
            let (major, minor) = (c["out"]["major"].as_array().unwrap(), c["out"]["minor"].as_array().unwrap());
            let what = format!("from {} to {} zoom {} {} dpi {}", c["from"], c["to"], c["zoom"], c["unit"], c["dpi"]);
            assert_eq!(t.major.len(), major.len(), "{what}");
            assert_eq!(t.minor.len(), minor.len(), "{what}");
            for (a, b) in t.major.iter().zip(major) {
                assert!(close(a.0, num(&b["at"])), "{what}");
                assert_eq!(a.1, b["label"].as_str().unwrap(), "{what}");
            }
            for (a, b) in t.minor.iter().zip(minor) {
                assert!(close(a.0, num(&b["at"])), "{what}");
                assert_eq!(a.1, b["half"].as_bool().unwrap(), "{what}");
            }
            nonempty += (!major.is_empty()) as usize;
        }
        assert!(nonempty > 200);
    }
}
