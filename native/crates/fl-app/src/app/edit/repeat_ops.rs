//! The numbers of a repeat as the Repeat commands and the Repeat panel change them (`src/repeat/ops.ts`, `RepeatControls.tsx`). A repeat is
//! plain JSON on the shape (`{kind: "grid", cols, rows, dx, dy}`, `{kind: "ring", count, cx, cy, sweep?, turn?}` or
//! `{kind: "mirror", x, y, angle?, point?}`), so these take one and give the changed one, leaving the document to the caller.

use super::cmds::RepeatEdit;
use fl_geom::repeat::{clean_repeat, repeat_count, MAX_REPEAT, RING_FULL};
use serde_json::{json, Value};

/// The room left between copies in a new grid.
const GAP: f64 = 12.0;

/// JavaScript's `Math.round`: halves go up.
fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// A repeat to start from: sensible for the box it goes round, so the first thing seen already looks like something.
pub fn starting_repeat(kind: &str, box_w: f64, box_h: f64, page: (f64, f64), upright: bool) -> Value {
    let mid = (page.0 / 2.0, page.1 / 2.0);
    match kind {
        "grid" => json!({"kind": "grid", "cols": 3, "rows": 3, "dx": round(box_w + GAP), "dy": round(box_h + GAP)}),
        "ring" => {
            let mut r = json!({"kind": "ring", "count": 8, "cx": round(mid.0), "cy": round(mid.1)});
            if upright {
                r["turn"] = json!(false);
            }
            r
        }
        _ => json!({"kind": "mirror", "x": round(mid.0), "y": round(mid.1)}),
    }
}

/// Without the key, as `const { key: _gone, ...rest }` does.
fn without(mut r: Value, key: &str) -> Value {
    if let Some(o) = r.as_object_mut() {
        o.remove(key);
    }
    r
}

/// The repeat after one change. `bbox` is the box round the picked shapes (left, top, width, height) and `page` the page's size.
pub fn apply_edit(r: &Value, e: &RepeatEdit, bbox: Option<(f64, f64, f64, f64)>, page: (f64, f64), upright: bool) -> Value {
    let kind = r.get("kind").and_then(Value::as_str).unwrap_or("");
    let mut out = r.clone();
    match e {
        RepeatEdit::Num { key, value } => {
            let whole = matches!(*key, "cols" | "rows" | "count");
            out[*key] = json!(if whole { round(*value) } else { *value });
        }
        RepeatEdit::Sweep(v) => {
            out = without(out, "sweep");
            if *v != RING_FULL {
                out["sweep"] = json!(v);
            }
        }
        RepeatEdit::Turn(on) => {
            out = without(out, "turn");
            if !on {
                out["turn"] = json!(false);
            }
        }
        RepeatEdit::Angle(v) => {
            let a = ((v % 180.0) + 180.0) % 180.0;
            out = without(out, "angle");
            if a != 90.0 {
                out["angle"] = json!(a);
            }
        }
        RepeatEdit::Point(on) => {
            out = without(out, "point");
            if *on {
                out["point"] = json!(true);
            }
        }
        RepeatEdit::Centre { x, y } => match kind {
            "ring" => {
                out["cx"] = json!(x);
                out["cy"] = json!(y);
            }
            "mirror" => {
                out["x"] = json!(x);
                out["y"] = json!(y);
            }
            _ => {}
        },
        RepeatEdit::EdgeToEdge => {
            if let (Some(b), "grid") = (bbox, kind) {
                out["dx"] = json!(round(b.2));
                out["dy"] = json!(round(b.3));
            }
        }
        RepeatEdit::Drag { id, to, from, steps, .. } => return super::repeat_tool::dragged(r, *id, *to, *from, *steps),
        RepeatEdit::SwitchTo(to) => {
            if kind != to {
                if let Some(b) = bbox {
                    return starting_repeat(to, b.2, b.3, page, upright);
                }
            }
        }
    }
    out
}

/// "Repeated 8 more times, as a ring." (`repeatWords.made`)
pub fn made_words(kind: &str, r: &Value) -> String {
    if kind == "mirror" {
        return "Repeated as a mirror image. Drag the line to move it.".into();
    }
    let n = clean_repeat(r).map_or(1.0, |r| repeat_count(&r));
    format!("Repeated {} more {}, as {}.", n - 1.0, if n == 2.0 { "time" } else { "times" }, if kind == "grid" { "rows and columns" } else { "a ring" })
}

pub const NOTHING_PICKED: &str = "Pick a shape on a vector layer first, then repeat it.";
pub const MERGED: &str = "This layer is set to Merge drawing, which joins shapes together. Switch it to Keep separate first, so the shapes stay shapes a repeat can copy.";
/// What the panel says when a grid would make more than the limit.
pub fn held_words() -> String {
    format!("That is the most copies one repeat makes ({} shapes in all), so it stops there.", MAX_REPEAT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_grid_leaves_a_gap_and_a_ring_starts_at_the_page_middle() {
        let g = starting_repeat("grid", 40.0, 30.5, (1280.0, 720.0), false);
        assert_eq!(g, json!({"kind": "grid", "cols": 3, "rows": 3, "dx": 52.0, "dy": 43.0}));
        let r = starting_repeat("ring", 0.0, 0.0, (1280.0, 721.0), true);
        assert_eq!(r, json!({"kind": "ring", "count": 8, "cx": 640.0, "cy": 361.0, "turn": false}));
        assert_eq!(starting_repeat("mirror", 0.0, 0.0, (100.0, 50.0), false), json!({"kind": "mirror", "x": 50.0, "y": 25.0}));
    }

    #[test]
    fn changes_keep_the_file_form_small() {
        let ring = json!({"kind": "ring", "count": 8, "cx": 1.0, "cy": 2.0, "sweep": 90.0});
        assert!(apply_edit(&ring, &RepeatEdit::Sweep(360.0), None, (1.0, 1.0), false).get("sweep").is_none());
        assert_eq!(apply_edit(&ring, &RepeatEdit::Turn(false), None, (1.0, 1.0), false)["turn"], json!(false));
        assert!(apply_edit(&json!({"kind": "ring", "count": 3, "cx": 0, "cy": 0, "turn": false}), &RepeatEdit::Turn(true), None, (1.0, 1.0), false).get("turn").is_none());
        let m = json!({"kind": "mirror", "x": 5.0, "y": 6.0});
        assert!(apply_edit(&m, &RepeatEdit::Angle(270.0), None, (1.0, 1.0), false).get("angle").is_none());
        assert_eq!(apply_edit(&m, &RepeatEdit::Angle(-45.0), None, (1.0, 1.0), false)["angle"], json!(135.0));
        assert_eq!(apply_edit(&m, &RepeatEdit::Point(true), None, (1.0, 1.0), false)["point"], json!(true));
        let g = json!({"kind": "grid", "cols": 3, "rows": 3, "dx": 1.0, "dy": 1.0});
        assert_eq!(apply_edit(&g, &RepeatEdit::Num { key: "cols", value: 4.6 }, None, (1.0, 1.0), false)["cols"], json!(5.0));
        assert_eq!(apply_edit(&g, &RepeatEdit::EdgeToEdge, Some((0.0, 0.0, 20.4, 10.6)), (1.0, 1.0), false)["dy"], json!(11.0));
    }

    #[test]
    fn switching_starts_from_sensible_numbers_and_the_same_kind_stays() {
        let g = json!({"kind": "grid", "cols": 5, "rows": 2, "dx": 9.0, "dy": 9.0});
        assert_eq!(apply_edit(&g, &RepeatEdit::SwitchTo("grid".into()), Some((0.0, 0.0, 10.0, 10.0)), (100.0, 100.0), false), g);
        assert_eq!(apply_edit(&g, &RepeatEdit::SwitchTo("mirror".into()), Some((0.0, 0.0, 10.0, 10.0)), (100.0, 100.0), false)["kind"], json!("mirror"));
    }

    #[test]
    fn the_words_count_the_copies_not_the_original() {
        let g = json!({"kind": "grid", "cols": 3, "rows": 3, "dx": 1.0, "dy": 1.0});
        assert_eq!(made_words("grid", &g), "Repeated 8 more times, as rows and columns.");
        assert_eq!(made_words("mirror", &json!({})), "Repeated as a mirror image. Drag the line to move it.");
    }
}
