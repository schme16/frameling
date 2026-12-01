//! Frame rates across artboards (`src/artboards/rates.ts`). Each plays at its own (`content.fps`; the open one's is the
//! document's), so a film shot at 24 and a game sprite at 12 can live in one file.

use serde_json::Value;

use super::{artboards_of, content_of};
use crate::jv::{f, has, s_or_empty};
use crate::tl::MAX_FPS;

/// `readRate`: a frame rate read from a file: a whole number from 1 up, or the fallback when it is missing or nonsense.
pub fn read_rate(v: Option<&Value>, fallback: f64) -> f64 {
    match v.and_then(Value::as_f64) {
        Some(x) if x.is_finite() && x >= 1.0 => MAX_FPS.min(fl_geom::js::round(x)),
        _ => fallback,
    }
}

/// `rateOf`: an artboard's frame rate, open or not. Frames on boards play every board at the document's rate.
pub fn rate_of(doc: &Value, id: &str) -> f64 {
    if has(doc, "sharedLayers") {
        return f(doc, "fps");
    }
    content_of(doc, id).and_then(|c| c.get("fps").and_then(Value::as_f64)).unwrap_or_else(|| f(doc, "fps"))
}

/// One artboard's speed.
#[derive(Clone, Debug, PartialEq)]
pub struct Rate {
    pub id: String,
    pub name: String,
    pub fps: f64,
}

/// `ratesOf`: every artboard's rate, in list order.
pub fn rates_of(doc: &Value) -> Vec<Rate> {
    artboards_of(doc).iter().map(|a| Rate { id: s_or_empty(a, "id").to_string(), name: s_or_empty(a, "name").to_string(), fps: rate_of(doc, s_or_empty(a, "id")) }).collect()
}

/// `mixedRates`: true when the artboards do not all play at the same rate.
pub fn mixed_rates(doc: &Value) -> bool {
    let l = rates_of(doc);
    l.iter().any(|r| r.fps != l[0].fps)
}

/// A shot of a film: how many frames it has and how fast they play.
#[derive(Clone, Copy, Debug)]
pub struct Timed {
    pub length: f64,
    pub fps: f64,
}

/// `secondsAt`: seconds from the start of the film to the start of frame `frame` (counted across every shot).
pub fn seconds_at(shots: &[Timed], frame: f64) -> f64 {
    let mut left = frame.max(0.0);
    let mut t = 0.0;
    for s in shots {
        let here = left.min(s.length);
        t += here / s.fps;
        left -= here;
        if left <= 0.0 {
            break;
        }
    }
    t
}

/// `frameAtSeconds`: the frame (counted across every shot) showing `seconds` into the film. Past the end gives the length.
pub fn frame_at_seconds(shots: &[Timed], seconds: f64) -> f64 {
    let mut left = seconds.max(0.0);
    let mut frame = 0.0;
    for s in shots {
        let span = s.length / s.fps;
        if left < span {
            return frame + (s.length - 1.0).min((left * s.fps + 1e-9).floor());
        }
        left -= span;
        frame += s.length;
    }
    frame
}

/// `filmSeconds`: how long the whole film takes, in seconds.
pub fn film_seconds(shots: &[Timed]) -> f64 {
    shots.iter().map(|s| s.length / s.fps).sum()
}

/// `rateWords`: "12 fps", or "12 to 24 fps" when the rates differ.
pub fn rate_words(rates: &[f64]) -> String {
    let lo = rates.iter().cloned().fold(f64::INFINITY, f64::min);
    let hi = rates.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    if lo == hi { format!("{lo} fps") } else { format!("{lo} to {hi} fps") }
}
