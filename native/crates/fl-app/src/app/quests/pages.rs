//! The page each quest starts on (`ensure...Page` in `src/quests/actions.ts`, and the `prepare` of each quest): the open one when it will do (a blank
//! page of the right kind), otherwise a fresh one. The scenes the quests build (the arm, the lantern, the valley, the animated pages) are today's own,
//! written down by the TypeScript (`goldens/quests/scenes.json.gz`).

use super::checks::inked_boards;
use super::predicates::{Doc, has_pixel_layer};
use super::runtime::{blank_vector, is_pixel_doc};
use super::types::QuestDef;
use crate::app::files::b64;
use crate::app::files::new_doc::{PRESETS, doc_from_preset};
use fl_doc::doc::layers;
use fl_format::load::{Blobs, blob_value};
use serde_json::Value;
use std::io::Read;
use std::sync::OnceLock;

static SCENES: &[u8] = include_bytes!("../../../../../goldens/quests/scenes.json.gz");

fn scenes() -> &'static Value {
    static S: OnceLock<Value> = OnceLock::new();
    S.get_or_init(|| {
        let mut text = String::new();
        flate2::read::GzDecoder::new(SCENES).read_to_string(&mut text).expect("the scenes unzip");
        serde_json::from_str(&text).expect("the scenes read")
    })
}

/// Swaps every `{"$bytes": base64}` for a blob, keeping the bytes under the drawing's own key.
pub fn take_bytes(v: &mut Value, drawing: Option<&str>, blobs: &mut Blobs) {
    match v {
        Value::Object(m) => {
            if m.len() == 1 && m.contains_key("$bytes") {
                let bytes = m["$bytes"].as_str().and_then(b64::decode).unwrap_or_default();
                let key = format!("drawing:{}", drawing.unwrap_or("unknown"));
                blobs.insert(key.clone(), bytes);
                *v = blob_value(&key);
                return;
            }
            let id = m.get("id").and_then(Value::as_str).map(str::to_string);
            for (_, x) in m.iter_mut() {
                take_bytes(x, id.as_deref().or(drawing), blobs);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| take_bytes(x, drawing, blobs)),
        _ => {}
    }
}

/// A scene as a new document, with its own id.
pub fn scene(name: &str) -> Option<(Value, Blobs)> {
    let mut doc = scenes().get(name)?.clone();
    let mut blobs = Blobs::new();
    take_bytes(&mut doc, None, &mut blobs);
    doc["id"] = Value::String(fl_doc::doc::uid("d"));
    Some((doc, blobs))
}

fn preset(id: &str) -> Value {
    doc_from_preset(PRESETS.iter().find(|p| p.id == id).unwrap_or(&PRESETS[0]))
}

fn no_cels(d: &Value) -> bool {
    !layers(d).iter().any(|l| l.get("cels").and_then(Value::as_array).is_some_and(|c| !c.is_empty()))
}

fn named(d: &Value, n: &str) -> bool {
    layers(d).iter().any(|l| l.get("name").and_then(Value::as_str) == Some(n))
}

fn make(name: &str) -> Option<(Value, Blobs, String)> {
    scene(name).map(|(d, b)| (d, b, "page for this quest".into()))
}

fn plain(id: &str) -> Option<(Value, Blobs, String)> {
    Some((preset(id), Blobs::new(), "page for this quest".into()))
}

/// The way's page: the open one when it is that way and has nothing drawn yet.
fn way_page(doc: Doc, way: &str, scene_name: &str) -> Option<(Value, Blobs, String)> {
    let same = doc.v.get("sprite").and_then(|s| s.get("way")).and_then(Value::as_str) == Some(way);
    if is_pixel_doc(doc.v) && same && inked_boards(doc) == 0 { None } else { make(scene_name) }
}

/// The page this quest wants, or None when the open one will do.
pub fn page_for(q: &QuestDef, doc: &Value, blobs: &Blobs) -> Option<(Value, Blobs, String)> {
    let d = Doc { v: doc, blobs };
    let animated = fl_export::plan::is_animated(doc);
    let frame = 0.0;
    match q.id.as_str() {
        "first-animation" | "first-tween" | "particle-party" | "say-it-with-text" => (!(blank_vector(d, frame) && animated)).then(|| make("doodle-animated")).flatten(),
        "fill-it-in" => (!blank_vector(d, frame)).then(|| plain("doodle")).flatten(),
        "pixel-pal" => (!(has_pixel_layer(doc) && no_cels(doc) && animated)).then(|| make("tiny-sprite-animated")).flatten(),
        "shade-and-shine" => (!(has_pixel_layer(doc) && no_cels(doc))).then(|| plain("tiny-sprite")).flatten(),
        "tiles" => {
            let no_tiles = doc.get("tileset").and_then(|t| t.get("tiles")).and_then(Value::as_array).is_none_or(Vec::is_empty);
            (!(has_pixel_layer(doc) && no_cels(doc) && no_tiles)).then(|| plain("game-sprite")).flatten()
        }
        "bones-and-pose" => (!(named(doc, "Forearm") && named(doc, "Upper arm"))).then(|| make("arm")).flatten(),
        "make-it-glow" => (!(named(doc, "Lantern") && named(doc, "Light"))).then(|| make("lantern")).flatten(),
        "camera-move" => {
            let valley = ["Far hills", "Near hills", "Ground"].iter().all(|n| named(doc, n));
            let camera = layers(doc).iter().any(|l| l.get("kind").and_then(Value::as_str) == Some("camera"));
            (!(valley && !camera)).then(|| make("valley")).flatten()
        }
        "one-tiny-picture" => way_page(d, "picture", "way-picture"),
        "board-by-board" => way_page(d, "boards", "way-boards"),
        "cast-on-a-sheet" => way_page(d, "sheet", "way-sheet"),
        _ => None,
    }
}
