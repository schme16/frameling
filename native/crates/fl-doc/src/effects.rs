//! The effect catalogue and the maths of animated effect values (`src/effects/model.ts`): what each effect is called, what
//! settings it has, how a setting changes between keys, and which effects do nothing. Pure: plain values in, plain values out.
//! The renderer (`fl-render`) and the Effects panel both read it.

use serde_json::{Map, Value};

use crate::jv::{f_or, list, s};

/// One setting of an effect.
#[derive(Clone, Copy, Debug)]
pub struct Param {
    pub key: &'static str,
    /// Plain words first.
    pub label: &'static str,
    /// A colour (never animated); the rest are numbers.
    pub colour: bool,
    pub default: f64,
    pub default_colour: &'static str,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    /// Shown after the number ("px", "%", "deg").
    pub unit: &'static str,
}

const fn num(key: &'static str, label: &'static str, default: f64, min: f64, max: f64, step: f64, unit: &'static str) -> Param {
    Param { key, label, colour: false, default, default_colour: "", min, max, step, unit }
}

const fn col(key: &'static str, label: &'static str, default: &'static str) -> Param {
    Param { key, label, colour: true, default: 0.0, default_colour: default, min: 0.0, max: 0.0, step: 0.0, unit: "" }
}

/// An effect: its name and its settings.
#[derive(Clone, Copy, Debug)]
pub struct Info {
    pub kind: &'static str,
    /// Plain words first.
    pub label: &'static str,
    /// The name other apps use.
    pub term: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
    pub params: &'static [Param],
}

/// Every effect, in the order the menus list them (`EFFECTS`).
pub static EFFECTS: &[Info] = &[
    Info {
        kind: "blur",
        label: "Soften",
        term: "Blur",
        description: "Makes the layer soft and out of focus. Good for backgrounds, speed and depth.",
        icon: "fx-blur",
        params: &[num("radius", "How soft", 4.0, 0.0, 60.0, 0.5, "px")],
    },
    Info {
        kind: "glow",
        label: "Glow",
        term: "Outer glow",
        description: "A soft light around the drawing. Good for magic, lamps and neon.",
        icon: "fx-halo",
        params: &[col("color", "Colour", "#ffd76a"), num("size", "Size", 12.0, 0.0, 80.0, 0.5, "px"), num("strength", "Strength", 1.0, 0.0, 3.0, 0.05, "")],
    },
    Info {
        kind: "shadow",
        label: "Shadow",
        term: "Drop shadow",
        description: "A shadow behind the drawing, as if it floats above the page.",
        icon: "fx-shadow",
        params: &[
            col("color", "Colour", "#000000"),
            num("opacity", "Strength", 0.45, 0.0, 1.0, 0.01, ""),
            num("x", "Across", 6.0, -100.0, 100.0, 0.5, "px"),
            num("y", "Down", 6.0, -100.0, 100.0, 0.5, "px"),
            num("softness", "Softness", 6.0, 0.0, 60.0, 0.5, "px"),
        ],
    },
    Info {
        kind: "adjust",
        label: "Colour adjust",
        term: "Hue / saturation / brightness / contrast",
        description: "Shift the colours, make them stronger or greyer, lighter or darker.",
        icon: "fx-adjust",
        params: &[
            num("hue", "Shift colour", 0.0, -180.0, 180.0, 1.0, "\u{b0}"),
            num("saturation", "Colourfulness", 100.0, 0.0, 300.0, 1.0, "%"),
            num("brightness", "Brightness", 100.0, 0.0, 300.0, 1.0, "%"),
            num("contrast", "Contrast", 100.0, 0.0, 300.0, 1.0, "%"),
        ],
    },
    Info {
        kind: "outline",
        label: "Outline",
        term: "Stroke",
        description: "A solid line all the way around the drawing. Good for stickers, game sprites and readability.",
        icon: "fx-outline",
        params: &[col("color", "Colour", "#1d1b26"), num("width", "Thickness", 3.0, 0.0, 40.0, 0.5, "px")],
    },
    Info {
        kind: "pixelate",
        label: "Pixelate",
        term: "Mosaic",
        description: "Turns the layer into big squares, like a censored photo or a retro game.",
        icon: "fx-pixelate",
        params: &[num("size", "Square size", 8.0, 1.0, 64.0, 1.0, "px")],
    },
    Info {
        kind: "grain",
        label: "Film grain",
        term: "Grain / noise",
        description: "Fine speckle over the drawing, like old film or a printed poster. Good for mood and for taking the digital shine off.",
        icon: "fx-grain",
        params: &[
            num("amount", "Strength", 20.0, 0.0, 100.0, 1.0, "%"),
            num("size", "Speck size", 1.5, 1.0, 12.0, 0.5, "px"),
            num("colour", "Colourful", 0.0, 0.0, 100.0, 1.0, "%"),
            num("change", "New speckle every (frames)", 1.0, 0.0, 12.0, 1.0, ""),
            num("seed", "Pattern", 0.0, 0.0, 999.0, 1.0, ""),
        ],
    },
    Info {
        kind: "wave",
        label: "Wave",
        term: "Ripple / heat shimmer",
        description: "Bends the layer in waves, like heat over a road, water, or a dream sequence starting. Move the waves to make them flow.",
        icon: "fx-wave",
        params: &[
            num("amount", "How far it bends", 6.0, 0.0, 80.0, 0.5, "px"),
            num("length", "Distance between waves", 60.0, 4.0, 500.0, 1.0, "px"),
            num("phase", "Move the waves", 0.0, 0.0, 360.0, 1.0, "\u{b0}"),
            num("angle", "Turn", 0.0, -180.0, 180.0, 1.0, "\u{b0}"),
            num("ripple", "Rippling (up and down too)", 35.0, 0.0, 100.0, 1.0, "%"),
        ],
    },
    Info {
        kind: "fringe",
        label: "Colour fringe",
        term: "Chromatic aberration / RGB split",
        description: "Splits the red and blue away from the green, like a cheap lens or a glitching screen.",
        icon: "fx-fringe",
        params: &[num("distance", "How far apart", 4.0, 0.0, 60.0, 0.5, "px"), num("angle", "Direction", 0.0, -180.0, 180.0, 1.0, "\u{b0}")],
    },
    Info {
        kind: "vignette",
        label: "Dark corners",
        term: "Vignette",
        description: "Darkens (or tints) the edges of the picture so the eye settles in the middle. It is measured from the stage, so it frames the whole picture.",
        icon: "fx-vignette",
        params: &[
            num("amount", "Strength", 45.0, 0.0, 100.0, 1.0, "%"),
            num("size", "Clear middle", 65.0, 0.0, 100.0, 1.0, "%"),
            num("softness", "Softness", 60.0, 0.0, 100.0, 1.0, "%"),
            col("color", "Colour", "#000000"),
        ],
    },
    Info {
        kind: "motionblur",
        label: "Motion blur",
        term: "Directional blur",
        description: "Smears the layer in one direction, so a fast move looks fast. Match the direction to the way it moves.",
        icon: "fx-motion",
        params: &[
            num("length", "How long the smear is", 16.0, 0.0, 150.0, 0.5, "px"),
            num("angle", "Direction", 0.0, -180.0, 180.0, 1.0, "\u{b0}"),
            num("trail", "Trail behind (not both ways)", 0.0, 0.0, 100.0, 1.0, "%"),
        ],
    },
    Info {
        kind: "tooth",
        label: "Paper tooth",
        term: "Dry brush texture / paper grain",
        description: "Makes the drawing catch on a sheet of paper, the way chalk and charcoal do: light pressure leaves only specks, hard pressure fills the dips. On a brush line it follows how hard the line was pressed.",
        icon: "fx-tooth",
        params: &[
            num("press", "How hard it is pressed", 80.0, 5.0, 100.0, 1.0, "%"),
            num("tooth", "How much the paper shows", 100.0, 0.0, 100.0, 1.0, "%"),
            num("edge", "Firm edge", 30.0, 0.0, 100.0, 1.0, "%"),
            num("soft", "Soft grain", 42.0, 3.0, 100.0, 1.0, "%"),
            num("cover", "Most it covers", 98.0, 5.0, 100.0, 1.0, "%"),
            num("streak", "Streaks along the line", 35.0, 0.0, 100.0, 1.0, "%"),
            num("paper", "Paper (0 smooth, 1 fine, 2 medium, 3 laid, 4 rough)", 2.0, 0.0, 4.0, 1.0, ""),
            num("grain", "Grain size", 1.0, 0.25, 8.0, 0.05, "x"),
            num("seed", "Which stick", 0.0, 0.0, 999.0, 1.0, ""),
        ],
    },
];

/// The effect of a kind (`effectInfo`).
pub fn info(kind: &str) -> Option<&'static Info> {
    EFFECTS.iter().find(|e| e.kind == kind)
}

pub fn is_effect_kind(kind: &str) -> bool {
    info(kind).is_some()
}

/// The settings a new effect starts with (`defaultValues`).
pub fn default_values(kind: &str) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(i) = info(kind) {
        for p in i.params {
            out.insert(p.key.to_string(), if p.colour { Value::String(p.default_colour.to_string()) } else { crate::jv::num(p.default) });
        }
    }
    out
}

/// A setting held to its range (`clampParam`); a number that is not one is the default.
pub fn clamp_param(p: &Param, v: f64) -> f64 {
    if !v.is_finite() {
        return p.default;
    }
    v.clamp(p.min, p.max)
}

// ---------------------------------------------------------------- animated values

/// One animated number at a frame, from the keys that set it (`valueAt`): even between two keys, held before the first and
/// after the last.
pub fn value_at(keys: &[Value], name: &str, frame: f64) -> Option<f64> {
    let mut prev: Option<(f64, f64)> = None;
    for k in keys {
        let Some(v) = k.get("values").and_then(|v| v.get(name)).and_then(Value::as_f64) else { continue };
        let kf = f_or(k, "frame", 0.0);
        if kf == frame {
            return Some(v);
        }
        if kf > frame {
            return Some(match prev {
                None => v,
                Some((pf, pv)) => pv + (v - pv) * ((frame - pf) / (kf - pf)),
            });
        }
        prev = Some((kf, v));
    }
    prev.map(|p| p.1)
}

/// An effect's settings at a frame (`valuesAt`): its defaults, its own values, then every animated number.
pub fn values_at(e: &Value, frame: f64) -> Map<String, Value> {
    let kind = s(e, "kind").unwrap_or("");
    let mut out = default_values(kind);
    if let Some(Value::Object(v)) = e.get("values") {
        for (k, x) in v {
            out.insert(k.clone(), x.clone());
        }
    }
    let keys = list(e, "keys");
    if keys.is_empty() {
        return out;
    }
    let mut names: Vec<&str> = Vec::new();
    for k in keys {
        if let Some(Value::Object(v)) = k.get("values") {
            for n in v.keys() {
                if !names.contains(&n.as_str()) {
                    names.push(n);
                }
            }
        }
    }
    for n in names {
        if let Some(v) = value_at(keys, n, frame) {
            out.insert(n.to_string(), crate::jv::num(v));
        }
    }
    out
}

pub fn is_animated(e: &Value) -> bool {
    !list(e, "keys").is_empty()
}

/// A setting as a number (what `Number(v[k])` gives: a missing or odd one is NaN, which the callers treat as nothing).
pub fn n(v: &Map<String, Value>, key: &str) -> f64 {
    match v.get(key) {
        Some(Value::Number(x)) => x.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(t)) => t.trim().parse().unwrap_or(f64::NAN),
        Some(Value::Bool(b)) => f64::from(*b),
        Some(Value::Null) => 0.0,
        _ => f64::NAN,
    }
}

/// True when the settings leave the picture as it was (a 0 px blur), so the work can be skipped (`isNoop`).
pub fn is_noop(kind: &str, v: &Map<String, Value>) -> bool {
    let g = |k: &str| n(v, k);
    match kind {
        "blur" => g("radius").is_nan() || g("radius") <= 0.0,
        "glow" => !(g("strength") > 0.0),
        "shadow" => !(g("opacity") > 0.0),
        "adjust" => g("hue") == 0.0 && g("saturation") == 100.0 && g("brightness") == 100.0 && g("contrast") == 100.0,
        "outline" => !(g("width") > 0.0),
        "pixelate" => !(g("size") > 1.0),
        "grain" | "wave" | "vignette" => !(g("amount") > 0.0),
        "fringe" => !(g("distance") > 0.0),
        "motionblur" => !(g("length") > 0.0),
        _ => false,
    }
}

/// Which speckle pattern grain shows at a frame (`grainPattern`): the pattern number, moved on every `change` frames (0 = it
/// never moves). Worked out here, not stored, so a frame's picture depends only on the frame and the settings.
pub fn grain_pattern(seed: f64, change: f64, frame: f64) -> i32 {
    let ch = js_round(change);
    let step = if ch > 0.0 { (frame.max(0.0) / ch).floor() } else { 0.0 };
    ((js_round(seed) * 1009.0 + step) as i64) as i32
}

/// `Math.round`: halves go up.
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// An effect that does something at a frame, with its settings worked out.
#[derive(Clone, Debug)]
pub struct Active {
    pub kind: String,
    pub v: Map<String, Value>,
}

/// The effects that change what's drawn at this frame, with their settings resolved (`activeEffects`). `keys` is whether the
/// effects' animation counts (a shape's effects are never animated).
pub fn active_effects(effects: &[Value], frame: f64, keys: bool) -> Vec<Active> {
    let mut out = Vec::new();
    for e in effects {
        if e.get("on") == Some(&Value::Bool(false)) {
            continue;
        }
        let Some(kind) = s(e, "kind").filter(|k| is_effect_kind(k)) else { continue };
        let mut v = if keys {
            values_at(e, frame)
        } else {
            let mut plain = e.clone();
            if let Some(o) = plain.as_object_mut() {
                o.remove("keys");
            }
            values_at(&plain, frame)
        };
        if is_noop(kind, &v) {
            continue;
        }
        if kind == "grain" {
            let p = grain_pattern(n(&v, "seed"), n(&v, "change"), frame);
            v.insert("pattern".into(), Value::from(p));
        }
        out.push(Active { kind: kind.to_string(), v });
    }
    out
}

/// A layer or folder's effects at a frame.
pub fn active_of(look: &Value, frame: f64) -> Vec<Active> {
    active_effects(list(look, "effects"), frame, true)
}

/// Sets a key's values, adding the key in frame order (`withKey`, a new list).
pub fn with_key(keys: &[Value], frame: f64, values: &Map<String, Value>) -> Vec<Value> {
    let mut list: Vec<Value> = keys.to_vec();
    match list.iter_mut().find(|k| f_or(k, "frame", f64::NAN) == frame) {
        Some(at) => {
            let slot = at.as_object_mut().and_then(|o| o.entry("values").or_insert_with(|| Value::Object(Map::new())).as_object_mut());
            if let Some(slot) = slot {
                for (k, v) in values {
                    slot.insert(k.clone(), v.clone());
                }
            }
        }
        None => list.push(serde_json::json!({"frame": crate::jv::num(frame), "values": values})),
    }
    list.sort_by(|a, b| f_or(a, "frame", 0.0).partial_cmp(&f_or(b, "frame", 0.0)).unwrap_or(std::cmp::Ordering::Equal));
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_blend_evenly_and_hold() {
        let e = json!({"id": "a", "kind": "blur", "values": {"radius": 4}, "keys": [{"frame": 2, "values": {"radius": 2}}, {"frame": 6, "values": {"radius": 10}}]});
        assert_eq!(values_at(&e, 0.0)["radius"], json!(2));
        assert_eq!(values_at(&e, 4.0)["radius"], json!(6));
        assert_eq!(values_at(&e, 6.0)["radius"], json!(10));
        assert_eq!(values_at(&e, 99.0)["radius"], json!(10));
    }

    #[test]
    fn noops_are_left_out_and_grain_gets_a_pattern() {
        let list = vec![
            json!({"id": "a", "kind": "blur", "values": {"radius": 0}}),
            json!({"id": "b", "kind": "glow", "on": false}),
            json!({"id": "c", "kind": "grain", "values": {"seed": 2, "change": 2}}),
            json!({"id": "d", "kind": "nonsense"}),
        ];
        let a = active_effects(&list, 5.0, true);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].kind, "grain");
        assert_eq!(a[0].v["pattern"], json!(2 * 1009 + 2));
    }

    #[test]
    fn a_shapes_effects_ignore_their_keys() {
        let list = vec![json!({"id": "a", "kind": "blur", "values": {"radius": 4}, "keys": [{"frame": 0, "values": {"radius": 20}}]})];
        assert_eq!(active_effects(&list, 3.0, true)[0].v["radius"], json!(20));
        assert_eq!(active_effects(&list, 3.0, false)[0].v["radius"], json!(4));
    }

    #[test]
    fn with_key_keeps_frame_order() {
        let mut vals = Map::new();
        vals.insert("radius".into(), json!(3));
        let k = with_key(&[json!({"frame": 4, "values": {"radius": 1}})], 1.0, &vals);
        assert_eq!(k[0]["frame"], json!(1));
        let k = with_key(&k, 4.0, &vals);
        assert_eq!(k[1]["values"]["radius"], json!(3));
    }
}
