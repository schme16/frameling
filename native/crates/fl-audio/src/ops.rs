//! Sound actions on the document (`src/audio/ops.ts`), each one undo step: bring a sound in, move it, change its volume, mute it,
//! take it out. The bytes live in the store's blobs; the clip in `doc.audio` names them.

use fl_doc::path;
use fl_doc::store::{Store, UpdateOpts};
use fl_doc::tl::edit::ensure_length;
use fl_doc::tl::MAX_LENGTH;
use serde_json::{json, Value};

/// The blob key a sound's bytes are kept under.
pub fn blob_key(clip_id: &str) -> String {
    format!("audio:{clip_id}")
}

/// The clip at `index`, by its id.
pub fn find_clip<'a>(doc: &'a Value, id: &str) -> Option<(usize, &'a Value)> {
    doc.get("audio")?.as_array()?.iter().enumerate().find(|(_, c)| c.get("id").and_then(Value::as_str) == Some(id))
}

fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// Whether a sound that runs past the last frame needs the animation to grow (and the question of whether to grow it is open).
pub fn runs_long(doc: &Value, start: f64, duration: f64) -> Option<f64> {
    let fps = doc.get("fps").and_then(Value::as_f64).unwrap_or(12.0);
    let end = start + crate::clips::clip_frames(Some(duration), fps);
    let length = doc.get("length").and_then(Value::as_f64).unwrap_or(1.0);
    (end > length && end <= MAX_LENGTH).then_some(end)
}

/// Adds a sound whose bytes have been read (`duration` is its length in seconds): one undo step. `extend` makes the animation as
/// long as the sound when it runs past the end. Returns the new clip's id.
pub fn add_sound(store: &mut Store, bytes: Vec<u8>, name: &str, mime: &str, start: f64, duration: f64, extend: bool) -> String {
    let id = fl_doc::doc::uid("au");
    let key = blob_key(&id);
    store.blobs.insert(key.clone(), bytes);
    let clip = json!({"id": id, "name": crate::clips::sound_name(name), "start": fl_doc::jv::num(start), "data": {"$blob": key}, "mime": mime, "duration": fl_doc::jv::num(duration)});
    let label = format!("Add sound \"{}\"", clip["name"].as_str().unwrap_or("Sound"));
    let end = start + crate::clips::clip_frames(Some(duration), store.doc().get("fps").and_then(Value::as_f64).unwrap_or(12.0));
    store.update(
        &label,
        |d| {
            if d.doc().get("audio").is_some_and(|a| a.is_array()) {
                d.append(&path!["audio"], clip);
            } else {
                d.put_key(&[], "audio", Some(Value::Array(vec![clip])));
            }
            if extend {
                ensure_length(d, end);
            }
        },
        UpdateOpts::default(),
    );
    id
}

fn edit(store: &mut Store, label: &str, id: &str, coalesce: Option<String>, f: impl FnOnce(&mut Value)) {
    let Some((i, _)) = find_clip(store.doc(), id).map(|(i, c)| (i, c.clone())) else { return };
    store.update(
        label,
        |d| {
            if let Some(c) = d.at(&path!["audio", i]) {
                f(c);
            }
        },
        UpdateOpts { coalesce, ..Default::default() },
    );
}

pub fn move_clip(store: &mut Store, id: &str, start: f64) {
    edit(store, "Move sound", id, Some(format!("audio-move-{id}")), |c| c["start"] = fl_doc::jv::num(js_round(start)));
}

pub fn set_volume(store: &mut Store, id: &str, volume: f64) {
    let v = volume.clamp(0.0, 1.0);
    edit(store, "Sound volume", id, Some(format!("audio-volume-{id}")), |c| {
        if v >= 1.0 {
            c.as_object_mut().map(|o| o.shift_remove("volume"));
        } else {
            c["volume"] = fl_doc::jv::num(v);
        }
    });
}

pub fn set_muted(store: &mut Store, id: &str, muted: bool) {
    edit(store, if muted { "Mute sound" } else { "Unmute sound" }, id, None, |c| {
        if muted {
            c["muted"] = Value::Bool(true);
        } else {
            c.as_object_mut().map(|o| o.shift_remove("muted"));
        }
    });
}

pub fn rename_clip(store: &mut Store, id: &str, name: &str) {
    let trimmed = fl_format::load::js::trim(name).to_string();
    edit(store, "Rename sound", id, None, |c| {
        if !trimmed.is_empty() {
            c["name"] = Value::String(trimmed);
        }
    });
}

pub fn remove_clip(store: &mut Store, id: &str) {
    store.update(
        "Remove sound",
        |d| {
            let Some(list) = d.doc().get("audio").and_then(Value::as_array) else { return };
            let kept: Vec<Value> = list.iter().filter(|c| c.get("id").and_then(Value::as_str) != Some(id)).cloned().collect();
            d.put_key(&[], "audio", if kept.is_empty() { None } else { Some(Value::Array(kept)) });
        },
        UpdateOpts::default(),
    );
}

/// The sound to work on when there are several: the one picked in the timeline, else the first.
pub fn picked_clip<'a>(doc: &'a Value, picked: Option<&str>) -> Option<&'a Value> {
    let audio = doc.get("audio")?.as_array()?;
    audio.iter().find(|c| c.get("id").and_then(Value::as_str) == picked).or_else(|| audio.first())
}
