//! Lines that draw themselves, kept as one line with a moving trim in the formats that have one: Lottie's trim path and the moving
//! SVG's stroke-dashoffset (`src/export/trimNative.ts`).

use crate::lottie::{js, same, set};
use fl_doc::jv::{list, num, truthy};
use fl_format::types::Trim;
use fl_geom::trim::{same_trim, trim_active, trim_windows};
use serde_json::Value;

pub struct NativeTrim {
    /// The line with its trim taken off.
    pub base: Value,
    /// The trim on each frame (None = the whole line).
    pub trims: Vec<Option<Trim>>,
}

pub struct NativeOptions {
    /// The format can dash the same line while it trims (Lottie), or not (SVG uses the dashes for the trim).
    pub dash: bool,
    /// The format's trim also cuts a fill (Lottie), so a filled shape can't use it.
    pub no_fill: bool,
    /// The format wraps an open line's slide round (Lottie), so a slid open line can't use it.
    pub no_open_slide: bool,
}

fn trim_of(sh: &Value) -> Option<Trim> {
    sh.get("stroke").and_then(|st| st.get("trim")).filter(|t| t.is_object()).and_then(|t| serde_json::from_value(t.clone()).ok())
}

fn del(v: &mut Value, key: &str) {
    if let Value::Object(m) = v {
        m.shift_remove(key);
    }
}

/// Whether one path shape across the frames of a run is the same line with only its trim changing, and if so the line once (trim
/// off) with the trim of each frame.
pub fn native_trim(shapes: &[&Value], opts: NativeOptions) -> Option<NativeTrim> {
    let first = shapes.first()?;
    let ty = first.get("type").and_then(Value::as_str);
    let usable = |sp: Option<&Value>| sp.is_some_and(|sp| list(sp, "points").len() >= 2);
    if ty != Some("path") || !first.get("stroke").is_some_and(|v| v.is_object()) || list(first, "paths").len() != 1 || !usable(list(first, "paths").first()) {
        return None;
    }
    let p0 = &list(first, "paths")[0];
    let closed = truthy(p0.get("closed")) && list(p0, "points").len() > 2;
    let rest = |sh: &Value| {
        let mut v = (*sh).clone();
        set(&mut v, "id", num(0.0));
        set(&mut v, "paths", num(0.0));
        let mut st = sh["stroke"].clone();
        del(&mut st, "trim");
        set(&mut v, "stroke", st);
        js(&v)
    };
    let want = rest(first);
    let mut trims = Vec::new();
    for sh in shapes {
        if sh.get("type").and_then(Value::as_str) != Some("path") || !sh.get("stroke").is_some_and(|v| v.is_object()) || !same(&sh["paths"], &first["paths"]) || rest(sh) != want {
            return None;
        }
        trims.push(trim_of(sh));
    }
    let st = &first["stroke"];
    if truthy(st.get("arrowStart")) || truthy(st.get("arrowEnd")) || !list(st, "widths").is_empty() {
        return None;
    }
    if !opts.dash && !list(st, "dash").is_empty() {
        return None;
    }
    if opts.no_fill && (truthy(first.get("fill")) || truthy(first.get("fillGradient"))) {
        return None;
    }
    if !trims.iter().any(|t| trim_active(t.as_ref())) || trims.iter().all(|t| same_trim(t.as_ref(), trims[0].as_ref())) {
        return None;
    }
    if opts.no_open_slide && !closed && trims.iter().any(|t| t.as_ref().is_some_and(|t| t.offset.abs() > 1e-9)) {
        return None;
    }
    let mut base = (*first).clone();
    let mut plain = st.clone();
    del(&mut plain, "trim");
    set(&mut base, "stroke", plain);
    Some(NativeTrim { base, trims })
}

/// The window of a trim on one line as a start and a length, in fractions, or None when nothing shows. A wrapped loop window is one
/// piece that runs on past the end.
pub fn trim_span(t: Option<&Trim>, closed: bool) -> Option<(f64, f64)> {
    if !trim_active(t) {
        return Some((0.0, 1.0));
    }
    let w = trim_windows(t.unwrap(), closed);
    match w.len() {
        0 => None,
        2 => Some((w[0].0, 1.0 - w[0].0 + w[1].1)),
        _ => Some((w[0].0, w[0].1 - w[0].0)),
    }
}

pub fn trim_shows(t: Option<&Trim>, closed: bool) -> bool {
    trim_span(t, closed).is_some()
}
