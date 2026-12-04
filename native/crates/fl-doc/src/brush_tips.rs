//! Tips and sticks as the picker lists them, and what picking one does (`src/brushes/dryTip.ts` is the same rules for the Electron app).
//!
//! A chalk or charcoal tip with a stick (`tip.dry`) is one thing: a dry line on paper, with the stick as its choice. The two kinds
//! only differ in the numbers they start with, so the picker lists one "Dry tip" and the nine sticks, and a stick of any kind works on
//! either. Nothing about how a saved brush is kept changes: `kind` stays `chalk` or `charcoal`, `dry` stays the stick.
//!
//! Leaving a tip and coming back to it gives it back as you had it (its stick, grain and paper), not as it first comes. That is the
//! memory here: one tip per family, kept by whoever picks the tips.

use serde_json::{Map, Value};

/// The tip kinds that draw as a stick on paper.
pub fn is_dry_kind(kind: &str) -> bool {
    kind == "chalk" || kind == "charcoal"
}

/// The family a tip kind is remembered under: both dry kinds are one, every other kind is its own.
pub fn family(kind: &str) -> &str {
    if is_dry_kind(kind) {
        "dry"
    } else {
        kind
    }
}

/// The tip a brush has, if it has one (a plain line has none).
pub fn tip_of(brush: &Value) -> Option<&Value> {
    brush.get("tip").filter(|t| t.is_object())
}

fn kind_of(tip: &Value) -> Option<&str> {
    tip.get("kind")?.as_str()
}

/// What the tips you have left behind looked like, one for each family.
pub type Memory = Map<String, Value>;

/// Keeps a tip you are about to leave, so picking that kind again gives it back. Without a tip (a plain line) there is nothing to keep.
pub fn remember(mem: &mut Memory, tip: Option<&Value>) {
    let Some(tip) = tip.filter(|t| t.is_object()) else { return };
    let Some(kind) = kind_of(tip) else { return };
    mem.insert(family(kind).to_string(), tip.clone());
}

/// The tip a row of that kind gives: the one you last had of that family (as the kind that was asked for), or else the one that kind
/// first comes with. `usual` is that first tip and `kind` the kind of the row.
pub fn recall(mem: &Memory, kind: &str, usual: &Value) -> Value {
    match mem.get(family(kind)) {
        Some(kept) if kind_of(kept).is_some_and(|k| family(k) == family(kind)) => {
            let mut tip = kept.clone();
            tip["kind"] = Value::String(kind.to_string());
            tip
        }
        _ => usual.clone(),
    }
}

/// The tip with its stick set. The grain and amount stay; the stick's own streak and a paper of its own do too, because the paper is
/// the sheet's and the streak is a tweak, not part of the stick. Anything but a dry tip comes back as it was.
pub fn with_stick(tip: &Value, stick: &str) -> Value {
    let mut out = tip.clone();
    if !kind_of(tip).is_some_and(is_dry_kind) {
        return out;
    }
    if let Some(o) = out.as_object_mut() {
        o.insert("dry".into(), Value::String(stick.to_string()));
        // The new stick has its own streak, so the old stick's is dropped.
        o.shift_remove("streak");
    }
    out
}

/// The brush with another tip, or none (a plain line).
pub fn with_tip(brush: &Value, tip: Option<Value>) -> Value {
    let mut out = brush.clone();
    if let Some(o) = out.as_object_mut() {
        match tip {
            Some(t) => {
                o.insert("tip".into(), t);
            }
            None => {
                o.shift_remove("tip");
            }
        }
    }
    out
}

/// A stick tip keeps its grain in proportion to the brush size it was picked at: set it once, when it has none yet.
pub fn with_grain_at(tip: &Value, size: Option<f64>) -> Value {
    let mut out = tip.clone();
    if tip.get("dry").is_none_or(Value::is_null) || tip.get("grainAt").is_some_and(|g| !g.is_null()) {
        return out;
    }
    if let (Some(o), Some(s)) = (out.as_object_mut(), size) {
        o.insert("grainAt".into(), serde_json::json!(s));
    }
    out
}

/// The name a stick has in the list of sticks: "Chalk stick", "Soft pastel stick". The stick's own name alone is also the name of a
/// brush (Sketch pencil, Soft pastel, Colour pencil), so the picker and search would show two of everything.
pub fn stick_row_name(label: &str) -> String {
    format!("{label} stick")
}

/// The id of a stick's row, and the stick an id means (None for anything that is not a stick row).
pub fn stick_row_id(stick: &str) -> String {
    format!("stick:{stick}")
}

pub fn stick_of_row(id: &str) -> Option<&str> {
    id.strip_prefix("stick:").filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dry(kind: &str, stick: &str) -> Value {
        json!({"kind": kind, "amount": 0.5, "grain": 1.0, "dry": stick})
    }

    #[test]
    fn leaving_a_dry_tip_and_coming_back_gives_it_back_as_it_was() {
        let mut mem = Memory::new();
        let mut mine = dry("chalk", "sketch-pencil");
        mine["grain"] = json!(2.0);
        mine["paper"] = json!("rough");
        remember(&mut mem, Some(&mine));
        // Went to a plain line, which has no tip to keep.
        remember(&mut mem, None);
        assert_eq!(recall(&mem, "chalk", &dry("chalk", "chalk")), mine);
        // Charcoal and chalk are one family: either row gives the same kept tip back, as the kind that was asked for.
        let mut as_charcoal = mine.clone();
        as_charcoal["kind"] = json!("charcoal");
        assert_eq!(recall(&mem, "charcoal", &dry("charcoal", "compressed-charcoal")), as_charcoal);
    }

    #[test]
    fn a_kind_never_had_comes_with_its_usual_tip() {
        let mut mem = Memory::new();
        remember(&mut mem, Some(&dry("chalk", "crayon")));
        let nib = json!({"kind": "nib", "roundness": 0.4});
        assert_eq!(recall(&mem, "nib", &nib), nib);
        let stamp = json!({"kind": "stamp", "shape": "leaf"});
        remember(&mut mem, Some(&stamp));
        assert_eq!(recall(&mem, "stamp", &json!({"kind": "stamp", "shape": "dot"})), stamp);
    }

    #[test]
    fn the_same_family_keeps_one_tip_and_the_latest_wins() {
        let mut mem = Memory::new();
        remember(&mut mem, Some(&dry("chalk", "crayon")));
        remember(&mut mem, Some(&dry("charcoal", "vine-charcoal")));
        assert_eq!(recall(&mem, "chalk", &dry("chalk", "chalk"))["dry"], "vine-charcoal");
        assert_eq!(mem.len(), 1);
    }

    #[test]
    fn a_stick_swaps_the_stick_and_keeps_the_grain_amount_and_paper() {
        let mut t = dry("charcoal", "compressed-charcoal");
        t["grain"] = json!(1.8);
        t["paper"] = json!("laid");
        t["streak"] = json!(0.9);
        let out = with_stick(&t, "colour-pencil");
        assert_eq!(out["dry"], "colour-pencil");
        assert_eq!(out["grain"], 1.8);
        assert_eq!(out["amount"], 0.5);
        assert_eq!(out["paper"], "laid");
        assert!(out.get("streak").is_none(), "the old stick's streak goes with it");
        // The kind stays what it was: a saved brush is not rewritten by looking at it.
        assert_eq!(out["kind"], "charcoal");
    }

    #[test]
    fn a_stick_on_a_tip_that_is_not_dry_does_nothing() {
        let nib = json!({"kind": "nib"});
        assert_eq!(with_stick(&nib, "chalk"), nib);
    }

    #[test]
    fn grain_at_is_set_once() {
        let t = dry("chalk", "chalk");
        assert_eq!(with_grain_at(&t, Some(30.0))["grainAt"], 30.0);
        let mut set = t.clone();
        set["grainAt"] = json!(10.0);
        assert_eq!(with_grain_at(&set, Some(30.0))["grainAt"], 10.0);
        let nib = json!({"kind": "nib"});
        assert!(with_grain_at(&nib, Some(30.0)).get("grainAt").is_none());
    }

    #[test]
    fn stick_names_do_not_collide_with_brush_names() {
        assert_eq!(stick_row_name("Sketch pencil"), "Sketch pencil stick");
        assert_eq!(stick_of_row(&stick_row_id("soft-pastel")), Some("soft-pastel"));
        assert_eq!(stick_of_row("tip:chalk"), None);
    }

    #[test]
    fn with_tip_sets_and_removes() {
        let b = json!({"size": 8, "tip": {"kind": "nib"}});
        assert!(with_tip(&b, None).get("tip").is_none());
        assert_eq!(with_tip(&b, Some(dry("chalk", "chalk")))["tip"]["dry"], "chalk");
    }
}
