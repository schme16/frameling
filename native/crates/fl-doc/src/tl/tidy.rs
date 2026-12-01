//! `src/timeline/tidyEnd.ts` and `src/timeline/inout.ts`: where the animation really ends, and the play range.

use serde_json::Value;

use super::*;
use crate::draft::Draft;
use crate::jv::{f, list};
use crate::path;

/// `inOutRange`: the in and out range, kept inside the animation, or None when there isn't one (or it no longer fits).
pub fn in_out_range(doc: &Value) -> Option<(f64, f64)> {
    let io = doc.get("inOut").filter(|v| v.is_object())?;
    let last = 0f64.max(f(doc, "length") - 1.0);
    let (a, b) = (f(io, "start"), f(io, "end"));
    let start = 0f64.max(last.min(a.min(b)));
    let end = 0f64.max(last.min(a.max(b)));
    // Covering everything is the same as no range at all.
    if start == 0.0 && end == last {
        return None;
    }
    Some((start, end))
}

/// `shiftInOut`: moves the play range when whole-animation frames go in or out at `frame` (delta +1 inserted, -1 removed). Before
/// the range it slides along; inside it the range grows or shrinks.
pub fn shift_in_out(d: &mut Draft, frame: f64, delta: f64) {
    let Some(io) = d.doc().get("inOut").filter(|v| v.is_object()).cloned() else { return };
    if delta == 0.0 {
        return;
    }
    let s = f(&io, "start").min(f(&io, "end"));
    let e = f(&io, "start").max(f(&io, "end"));
    if frame > e {
        return;
    }
    let next = if frame < s {
        crate::jv::obj(vec![("start", crate::jv::num(0f64.max(s + delta))), ("end", crate::jv::num(0f64.max(e + delta)))])
    } else {
        crate::jv::obj(vec![("start", crate::jv::num(s)), ("end", crate::jv::num(s.max(e + delta)))])
    };
    d.put_key(&[], "inOut", Some(next));
}

/// `withEnd`: the range after setting one end at `frame`. Setting the start past the end (or the end before the start) moves the
/// other end along with it, so the range is never back to front. None means no range (it covers everything).
pub fn with_end(cur: Option<(f64, f64)>, length: f64, end_in: bool, frame: f64) -> Option<(f64, f64)> {
    let last = 0f64.max(length - 1.0);
    let fr = 0f64.max(last.min(edit::jround(frame)));
    let mut start = cur.map_or(0.0, |c| c.0);
    let mut stop = cur.map_or(last, |c| c.1);
    if end_in {
        start = fr;
        if stop < fr {
            stop = last;
        }
    } else {
        stop = fr;
        if start > fr {
            start = 0.0;
        }
    }
    if start == 0.0 && stop == last {
        return None;
    }
    Some((start, stop))
}

/// `furthest`: the furthest frame anything reaches, stopping as soon as it reaches `stop_at`.
fn furthest(doc: &Value, stop_at: f64) -> f64 {
    let mut n = 1.0;
    if n >= stop_at {
        return n;
    }
    for layer in list(doc, "layers") {
        for c in cels_of(layer).iter().rev() {
            let e = end_of(c);
            if e > n {
                n = e;
                if n >= stop_at {
                    return n;
                }
            }
        }
        for fx in list(layer, "effects") {
            for k in list(fx, "keys") {
                if f(k, "frame") + 1.0 > n {
                    n = f(k, "frame") + 1.0;
                    if n >= stop_at {
                        return n;
                    }
                }
            }
        }
    }
    for m in list(doc, "markers") {
        if f(m, "frame") + 1.0 > n {
            n = f(m, "frame") + 1.0;
            if n >= stop_at {
                return n;
            }
        }
    }
    for c in list(doc, "clips") {
        let e = f(c, "start").max(f(c, "end")) + 1.0;
        if e > n {
            n = e;
            if n >= stop_at {
                return n;
            }
        }
    }
    for a in list(doc, "audio") {
        if f(a, "start") + 1.0 > n {
            n = f(a, "start") + 1.0;
            if n >= stop_at {
                return n;
            }
        }
    }
    if let Some((_, e)) = in_out_range(doc) {
        if e + 1.0 > n {
            n = e + 1.0;
        }
    }
    n
}

/// `fitLength`: the shortest the animation can be without losing or moving anything. Never longer than the animation is now.
pub fn fit_length(doc: &Value) -> f64 {
    let len = f(doc, "length");
    furthest(doc, len).min(len)
}

/// `endCameIn`: did the end of the animation come in past `was`?
pub fn end_came_in(doc: &Value, was: f64) -> bool {
    f(doc, "length") < was || furthest(doc, was) < was
}

/// `emptyTail`: how many empty frames hang off the end.
pub fn empty_tail(doc: &Value) -> f64 {
    0f64.max(f(doc, "length") - fit_length(doc))
}

/// `tidyEnd`: takes the empty frames off the end. False when there were none.
pub fn tidy_end(d: &mut Draft) -> bool {
    let n = fit_length(d.doc());
    if n >= doc_length(d) {
        return false;
    }
    d.put_key(&[], "length", Some(crate::jv::num(n)));
    true
}

#[allow(dead_code)]
fn _unused(_: &Draft) {
    let _ = path![];
}
