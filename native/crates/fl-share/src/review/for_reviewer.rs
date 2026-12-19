//! What of the sharer's drawing a reviewer is sent (`src/review/forReviewer.ts`). A whitelist: every field of the document is named
//! below and has to be answered, so a field added to the format later does not reach a reviewer until somebody decides it should. The
//! reviewer gets what the picture paints and nothing more: no notes or marks of the sharer's own, no sound, no reference pictures, no
//! export settings, no plugin data, no history.
//!
//! The patch filter is the same list applied to a change.

use fl_format::patch::Patch;
use serde_json::{Map, Value};

/// The fields of a document a reviewer gets. Everything else is withheld (and a field not named here is withheld too).
pub const SENT: &[&str] = &[
    "format", "version", "id", "name", "lineage", "width", "height", "fps", "dpi", "length", "animated", "background", "layers", "drawings", "clips", "tileset", "palette", "folders",
    "symbols", "editing", "inOut", "artboards", "activeArtboard", "sharedLayers",
];

/// The fields that are the sharer's own (the painter does not read them), listed so a test can see every field has an answer.
pub const WITHHELD: &[&str] = &["boardFolders", "markers", "swatches", "flow", "audio", "pictures", "guides", "notes", "marks", "selections", "perspective", "sprite", "tileOverwrite", "tileSlots", "ext", "exports", "history"];

/// The drawing as a reviewer gets it.
pub fn for_reviewer(doc: &Value) -> Value {
    let Some(o) = doc.as_object() else { return doc.clone() };
    let mut out = Map::new();
    for (k, v) in o {
        if SENT.contains(&k.as_str()) {
            out.insert(k.clone(), v.clone());
        }
    }
    Value::Object(out)
}

/// The patches of a change that a reviewer may have. None when a patch replaces the whole document (send the drawing again).
pub fn reviewer_patches(patches: &[Patch]) -> Option<Vec<Patch>> {
    let mut out = Vec::new();
    for p in patches {
        let first = p.path.first()?;
        if SENT.contains(&first.as_key().as_str()) {
            out.push(p.clone());
        }
    }
    Some(out)
}

/// A patch as it goes down the link (`{op, path, value}`, the way immer writes one).
pub fn patch_to_value(p: &Patch) -> Value {
    p.to_value()
}

/// Patches read off the link. None for anything that is not a list of patches (the reviewer then asks for the whole drawing).
pub fn patches_from_value(v: &Value) -> Option<Vec<Patch>> {
    use fl_format::patch::{Op, Seg};
    let list = v.as_array()?;
    if list.len() > 100_000 {
        return None;
    }
    let mut out = Vec::with_capacity(list.len());
    for p in list {
        let op = match p.get("op")?.as_str()? {
            "add" => Op::Add,
            "remove" => Op::Remove,
            "replace" => Op::Replace,
            _ => return None,
        };
        let path = p.get("path")?.as_array()?.iter().map(|s| s.as_i64().map(Seg::Index).or_else(|| s.as_str().map(|k| Seg::Key(k.to_string())))).collect::<Option<Vec<_>>>()?;
        out.push(Patch { op, path, value: p.get("value").cloned() });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn patches_survive_the_link_and_a_reviewer_gets_only_what_it_may() {
        let v = json!([{"op": "replace", "path": ["layers", 0, "name"], "value": "Lines"}, {"op": "remove", "path": ["drawings", "d1"]}]);
        let p = patches_from_value(&v).unwrap();
        assert_eq!(Value::Array(p.iter().map(patch_to_value).collect()), v);
        assert!(patches_from_value(&json!([{"op": "move", "path": []}])).is_none());
        assert!(patches_from_value(&json!({"op": "add"})).is_none());
        // Notes and marks of the sharer's own never go; a change that rewrites everything sends the whole drawing again.
        let mixed = patches_from_value(&json!([{"op": "add", "path": ["notes", 0], "value": 1}, {"op": "replace", "path": ["name"], "value": "x"}])).unwrap();
        assert_eq!(reviewer_patches(&mixed).unwrap().len(), 1);
        assert!(reviewer_patches(&patches_from_value(&json!([{"op": "replace", "path": [], "value": {}}])).unwrap()).is_none());
    }
}
