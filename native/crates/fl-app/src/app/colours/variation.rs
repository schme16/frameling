//! Recolouring the variation that is open (`recolourOpenVariation` and `variationColours` in `src/artboards/`): every colour the variation
//! shows, each swapped on every frame and only in this variation. The change is kept as the variation's colourway (one line in its
//! Differences per colour, with a Reset); the original and the other variations keep theirs. Held to today's by
//! `goldens/exportcmds/recolour-variation.json.gz` (`test/native/exportcmds.gen.test.ts`).

use fl_format::load::{Blobs, js::Obj};
use fl_format::variations::{alias_id, changes_of, changes_value, pixels_of, plain_hex, recolour_drawing, rgb_key, split_alias, tidy_changes, Change};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// The open variation: the open artboard when it follows another.
fn open_variation(doc: &Value) -> Option<Value> {
    let o = doc.as_object()?;
    let id = fl_format::variations::active_id(o)?;
    o.get("artboards")?.as_array()?.iter().find(|a| a.get("id").and_then(Value::as_str) == Some(id.as_str()) && a.get("variationOf").is_some_and(|v| !v.is_null())).cloned()
}

/// True when the artboard that is open is a variation of another.
#[cfg(test)]
pub fn editing(doc: &Value) -> bool {
    open_variation(doc).is_some()
}

/// The colours of a drawing, as `#rrggbb` by colour key, in the order they are met.
struct Seen {
    order: Vec<(i64, String)>,
    keys: HashSet<i64>,
}

impl Seen {
    fn new() -> Seen {
        Seen { order: vec![], keys: HashSet::new() }
    }

    fn note(&mut self, c: &str) {
        let k = rgb_key(c);
        if k >= 0 && self.keys.insert(k) {
            self.order.push((k, plain_hex(c).unwrap_or_default()));
        }
    }

    fn note_key(&mut self, k: i64) {
        if self.keys.insert(k) {
            self.order.push((k, format!("#{k:06x}")));
        }
    }
}

/// `drawingColours`: the colours a drawing is made of (pixels that show, and the colours of vector shapes, gradients included).
fn drawing_colours(d: &Value, blobs: &Blobs, into: &mut Seen) {
    match d.get("kind").and_then(Value::as_str) {
        Some("vector") => {
            for s in d.get("shapes").and_then(Value::as_array).into_iter().flatten() {
                for c in fl_pixel::recolour::shape_colours(s) {
                    into.note(&c);
                }
            }
        }
        Some("pixel") => {
            let Some(o) = d.as_object() else { return };
            let Some(px) = pixels_of(o, blobs) else { return };
            let mut last = -1i64;
            for p in px.chunks_exact(4) {
                if p[3] == 0 {
                    continue;
                }
                let k = ((p[0] as i64) << 16) | ((p[1] as i64) << 8) | p[2] as i64;
                if k == last {
                    continue;
                }
                last = k;
                into.note_key(k);
            }
        }
        _ => {}
    }
}

/// The drawings the open variation's layers use (by id), in the order the cels first name them.
fn used_ids(doc: &Value) -> Vec<String> {
    let mut seen = HashSet::new();
    doc.get("layers").and_then(Value::as_array).into_iter().flatten().flat_map(|l| l.get("cels").and_then(Value::as_array).into_iter().flatten()).filter_map(|c| c.get("drawingId").and_then(Value::as_str)).filter(|id| seen.insert(id.to_string())).map(str::to_string).collect()
}

/// The colours the open variation shows in its drawings, in the order they are met.
pub fn colours(doc: &Value, blobs: &Blobs, limit: usize) -> Vec<String> {
    let used: HashSet<String> = used_ids(doc).into_iter().collect();
    let mut seen = Seen::new();
    if let Some(ds) = doc.get("drawings").and_then(Value::as_object) {
        for (id, d) in ds {
            if used.contains(id) {
                drawing_colours(&fl_format::packed::resolve(d), blobs, &mut seen);
            }
        }
    }
    seen.order.into_iter().map(|(_, c)| c).take(limit).collect()
}

/// What a recolour changes: the artboards (with the variation's new colourway) and the variation's own drawings that now show other colours.
pub struct Recoloured {
    pub artboards: Value,
    pub drawings: Vec<(String, Value)>,
    /// New pixels, by the key the drawings name.
    pub blobs: Vec<(String, Vec<u8>)>,
}

impl Recoloured {
    /// The document with it put on.
    pub fn onto(&self, doc: &Value) -> Value {
        let mut d = doc.clone();
        if let Some(o) = d.as_object_mut() {
            o.insert("artboards".into(), self.artboards.clone());
            if let Some(ds) = o.get_mut("drawings").and_then(Value::as_object_mut) {
                for (id, v) in &self.drawings {
                    ds.insert(id.clone(), v.clone());
                }
            }
        }
        d
    }
}

/// `recolourOpenVariation`: swaps colours as the open variation shows them. `blob_key` names a new pixel array. None when the open artboard
/// is not a variation. Anything not a colour, or that changes nothing, is left out.
pub fn recolour_open_variation(doc: &Value, blobs: &Blobs, swaps: &[Change], blob_key: &dyn Fn(&str) -> String) -> Option<Recoloured> {
    let a = open_variation(doc)?;
    let vid = a.get("id").and_then(Value::as_str)?.to_string();
    let mut now: Vec<(i64, String)> = Vec::new();
    for (from, to) in swaps {
        let (f, t) = (rgb_key(from), plain_hex(to));
        if let (true, Some(t)) = (f >= 0, t) {
            now.retain(|(k, _)| *k != f);
            now.push((f, t));
        }
    }
    let boards = doc.get("artboards").cloned().unwrap_or(Value::Null);
    if now.is_empty() {
        return Some(Recoloured { artboards: boards, drawings: vec![], blobs: vec![] });
    }
    let now_map: HashMap<i64, String> = now.iter().cloned().collect();
    let mine: Vec<Change> = now.iter().map(|(k, to)| (format!("#{k:06x}"), to.clone())).collect();
    // The original's colours the variation's keys show, and what its colourway makes of each now.
    let have_list = {
        let ch = changes_of(a.get("overrides").and_then(|o| o.get("palette")));
        if ch.is_empty() {
            match a.get("overrides").and_then(|o| o.get("palette")).and_then(|p| p.get("legacy")) {
                Some(l) => doc.as_object().map(|o| fl_format::variations::migrate_legacy(o, l)).unwrap_or_default(),
                None => ch,
            }
        } else {
            ch
        }
    };
    let mut have: Vec<(i64, Change)> = have_list.iter().map(|c| (rgb_key(&c.0), c.clone())).collect();
    let used: Vec<String> = {
        let mut seen = HashSet::new();
        used_ids(doc).iter().filter_map(|id| split_alias(id).filter(|(_, v)| *v == vid).map(|(o, _)| o.to_string())).filter(|o| seen.insert(o.clone())).collect()
    };
    let drawings = doc.get("drawings");
    let mut orig = Seen::new();
    for id in &used {
        if let Some(d) = drawings.and_then(|d| d.get(id)) {
            drawing_colours(&fl_format::packed::resolve(d), blobs, &mut orig);
        }
    }
    for (k, hexv) in &orig.order {
        let shows = have.iter().find(|(hk, _)| hk == k).map(|(_, c)| c.1.clone()).unwrap_or_else(|| hexv.clone());
        if let Some(to) = now_map.get(&rgb_key(&shows)) {
            let from = have.iter().find(|(hk, _)| hk == k).map(|(_, c)| c.0.clone()).unwrap_or_else(|| hexv.clone());
            match have.iter_mut().find(|(hk, _)| hk == k) {
                Some(slot) => slot.1 = (from, to.clone()),
                None => have.push((*k, (from, to.clone()))),
            }
        }
    }
    let next: Vec<Change> = tidy_changes(&have.iter().map(|(_, c)| c.clone()).collect::<Vec<_>>());
    let mut artboards = boards.clone();
    if let Some(list) = artboards.as_array_mut() {
        if let Some(t) = list.iter_mut().find(|b| b.get("id").and_then(Value::as_str) == Some(vid.as_str())) {
            let mut ov: Obj = t.get("overrides").and_then(Value::as_object).cloned().unwrap_or_default();
            if next.is_empty() {
                ov.shift_remove("palette");
            } else {
                let mut p = Obj::new();
                p.insert("changes".into(), changes_value(&next));
                ov.insert("palette".into(), Value::Object(p));
            }
            if let Some(o) = t.as_object_mut() {
                o.insert("overrides".into(), Value::Object(ov));
            }
        }
    }
    // The stage's own drawings change the same way.
    let mut out = Recoloured { artboards, drawings: vec![], blobs: vec![] };
    let mut scratch: Blobs = blobs.clone();
    for id in &used {
        let alias = alias_id(id, &vid);
        let Some(cur) = drawings.and_then(|d| d.get(&alias)).and_then(Value::as_object) else { continue };
        let key = blob_key(&alias);
        if let Some(d) = recolour_drawing(cur, &mine, &mut scratch, Some(&key)) {
            if let Some(bytes) = scratch.get(&key) {
                out.blobs.push((key.clone(), bytes.clone()));
            }
            out.drawings.push((alias, Value::Object(d)));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn golden() -> Value {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/exportcmds/recolour-variation.json.gz");
        let mut s = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut s).unwrap();
        serde_json::from_str(&s).unwrap()
    }

    fn only(doc: &Value) -> Value {
        serde_json::json!({"artboards": doc["artboards"], "drawings": doc["drawings"]})
    }

    #[test]
    fn recolouring_the_open_variation_is_todays() {
        use fl_doc::store::{Store, UpdateOpts};
        let g = golden();
        let blobs = Blobs::default();
        // Through a store with the variations' settler on, as in the app: the settler is what notes a shape the recolour left different from
        // the original's (the golden has that for the one drawn in capitals).
        let mut st = Store::new(g["start"].clone());
        fl_doc::variations::install(&mut st);
        assert!(editing(st.doc()));
        assert_eq!(colours(st.doc(), &blobs, 40), g["startColours"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect::<Vec<_>>());
        for (i, step) in g["steps"].as_array().unwrap().iter().enumerate() {
            let swaps: Vec<Change> = step["swaps"].as_array().unwrap().iter().map(|s| (s["from"].as_str().unwrap().to_string(), s["to"].as_str().unwrap().to_string())).collect();
            let r = recolour_open_variation(st.doc(), &blobs, &swaps, &|a| format!("{a}:new")).unwrap();
            st.update("Recolour this variation", |d| {
                d.put_key(&[], "artboards", Some(r.artboards.clone()));
                for (id, dr) in &r.drawings {
                    d.put_key(&[fl_format::patch::Seg::from("drawings")], id, Some(dr.clone()));
                }
            }, UpdateOpts::default());
            assert_eq!(only(st.doc()), serde_json::json!({"artboards": step["artboards"], "drawings": step["drawings"]}), "step {i}");
            assert_eq!(colours(st.doc(), &blobs, 40), step["colours"].as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect::<Vec<_>>(), "colours after step {i}");
        }
    }

    #[test]
    fn a_plain_artboard_is_not_a_variation() {
        let g = golden();
        let mut doc = g["start"].clone();
        doc["activeArtboard"] = "bd1".into();
        // The golden's open board is the variation; the original is not one, so there is nothing to recolour.
        let blobs = Blobs::default();
        let plain = serde_json::json!({"artboards": [{"id": "a"}, {"id": "b"}], "activeArtboard": "a", "layers": []});
        assert!(!editing(&plain));
        assert!(recolour_open_variation(&plain, &blobs, &[("#ff0000".into(), "#0000ff".into())], &|a| a.into()).is_none());
        let _ = doc;
    }
}
