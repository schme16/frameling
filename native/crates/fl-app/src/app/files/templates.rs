//! The example drawings on the New drawing screen (`src/templates`). Today's TypeScript makes each one with steady ids and writes
//! it down (`data/templates/templates.json.gz`); this reads that list, so the cards, their words and the drawings they start are
//! today's own. A drawing started from a card gets a new id of its own, so two drawings never share one.

use super::b64;
use fl_doc::doc::uid;
use fl_format::load::Blobs;
use serde_json::Value;
use std::io::Read;
use std::sync::OnceLock;

static GOLDEN: &[u8] = include_bytes!("../../../../../data/templates/templates.json.gz");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Vector,
    Pixel,
}

/// One card.
pub struct Template {
    #[cfg_attr(not(test), allow(dead_code))]
    pub id: String,
    pub name: String,
    pub blurb: String,
    pub kind: Kind,
    /// Words for searching and the little chips on the card.
    pub tags: Vec<String>,
    /// The frame that makes the best picture.
    pub thumbnail: f64,
    /// Nothing drawn yet: shown as a size to start from, not as a picture card.
    pub blank: bool,
    /// "1280 x 720", "32 x 32 pixels", "20 x 12 tiles".
    pub size: String,
    pub fps: f64,
    pub aspect: f64,
    doc: Value,
}

impl Template {
    /// A new drawing from this card: the document, and its pixels as blobs.
    pub fn make(&self) -> (Value, Blobs) {
        let mut doc = self.doc.clone();
        let mut blobs = Blobs::new();
        take_bytes(&mut doc, None, &mut blobs);
        doc["id"] = Value::String(uid("d"));
        (doc, blobs)
    }
}

/// Swaps every `{"$bytes": base64}` for a blob placeholder, keeping the bytes in `blobs` under the drawing's own key.
fn take_bytes(v: &mut Value, drawing: Option<&str>, blobs: &mut Blobs) {
    match v {
        Value::Object(m) => {
            if m.len() == 1 && m.contains_key("$bytes") {
                let bytes = m["$bytes"].as_str().and_then(b64::decode).unwrap_or_default();
                let key = format!("drawing:{}", drawing.unwrap_or("unknown"));
                blobs.insert(key.clone(), bytes);
                *v = fl_format::load::blob_value(&key);
                return;
            }
            let id = m.get("id").and_then(Value::as_str).map(str::to_string);
            let is_drawing = m.contains_key("kind") && m.contains_key("pixels");
            for x in m.values_mut() {
                take_bytes(x, if is_drawing { id.as_deref() } else { drawing }, blobs);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| take_bytes(x, drawing, blobs)),
        _ => {}
    }
}

fn read() -> Vec<Template> {
    let mut text = String::new();
    if flate2::read::GzDecoder::new(GOLDEN).read_to_string(&mut text).is_err() {
        return Vec::new();
    }
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&text) else { return Vec::new() };
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    list.into_iter()
        .map(|t| Template {
            id: s(&t, "id"),
            name: s(&t, "name"),
            blurb: s(&t, "blurb"),
            kind: if t["kind"] == "pixel" { Kind::Pixel } else { Kind::Vector },
            tags: t["tags"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            thumbnail: t["thumbnail"].as_f64().unwrap_or(0.0),
            blank: t["blank"].as_bool().unwrap_or(false),
            size: s(&t, "size"),
            fps: t["fps"].as_f64().unwrap_or(0.0),
            aspect: t["aspect"].as_f64().unwrap_or(1.0),
            doc: t["doc"].clone(),
        })
        .collect()
}

/// Every example, made once.
pub fn all() -> &'static [Template] {
    static ALL: OnceLock<Vec<Template>> = OnceLock::new();
    ALL.get_or_init(read)
}

/// The tags shown on a card: the first few, then how many more (`tagChips` in `src/ui/exampleCards.ts`).
pub fn chips(tags: &[String]) -> (Vec<&str>, Vec<&str>) {
    let shown: Vec<&str> = tags.iter().take(3).map(String::as_str).collect();
    let more: Vec<&str> = tags.iter().skip(3).map(String::as_str).collect();
    (shown, more)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_examples_are_there_and_make_drawings() {
        let all = all();
        assert_eq!(all.len(), 21);
        assert_eq!(all.iter().filter(|t| t.blank).count(), 3);
        let hero = all.iter().find(|t| t.id == "hero-sprites").unwrap();
        assert_eq!((hero.kind, hero.size.as_str()), (Kind::Pixel, "32 x 32 pixels"));
        let (doc, blobs) = hero.make();
        assert_eq!(doc["format"], "frameling");
        assert!(!blobs.is_empty(), "a pixel example brings its pixels");
        // Every pixel placeholder has its bytes.
        for d in doc["drawings"].as_object().unwrap().values().filter(|d| d["kind"] == "pixel") {
            let key = fl_doc::doc::blob_key(&d["pixels"]).unwrap();
            assert!(blobs.contains_key(key), "{key}");
        }
        // Two drawings from one card do not share an id.
        assert_ne!(hero.make().0["id"], hero.make().0["id"]);
    }

    #[test]
    fn every_example_saves_and_opens_again() {
        for t in all() {
            let (doc, blobs) = t.make();
            let bytes = fl_format::save::save_file(&doc, &blobs, "test", "2026-12-01T00:00:00.000Z", &Default::default()).unwrap_or_else(|e| panic!("{} would not save: {}", t.id, e.message));
            let back = fl_format::load::load_file(&bytes).unwrap_or_else(|e| panic!("{} would not open again: {}", t.id, e.message));
            assert_eq!(back.doc["name"], doc["name"], "{}", t.id);
        }
    }
}
