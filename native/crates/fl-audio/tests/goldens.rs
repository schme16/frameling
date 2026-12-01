//! The sound maths and actions held to what today's TypeScript does (`test/native/audio.gen.test.ts` writes `native/goldens/audio/`).

use fl_audio::clips::*;
use fl_audio::ops;
use fl_audio::peaks::*;
use fl_doc::store::Store;
use serde_json::{json, Value};
use std::io::Read;

fn golden(name: &str) -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/audio").join(name);
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn f(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap(),
        Value::String(s) if s == "Infinity" => f64::INFINITY,
        Value::String(s) if s == "NaN" => f64::NAN,
        other => panic!("not a number: {other}"),
    }
}

fn opt(v: &Value) -> Option<f64> {
    if v.is_null() { None } else { Some(f(v)) }
}

fn close(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() <= 1e-9 * (1.0 + b.abs()), "{what}: {a} vs {b}");
}

fn nums(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(f).collect()
}

fn unit_list(group: &str) -> Vec<Value> {
    golden("units.json.gz")["units"].as_array().unwrap().iter().filter(|u| u["group"] == group).cloned().collect()
}

#[test]
fn clip_maths_matches() {
    let fps_of = |a: &Value| f(&a["fps"]);
    let mut n = 0;
    for u in unit_list("clips") {
        let a = &u["args"];
        match u["fn"].as_str().unwrap() {
            "clipFrames" => close(clip_frames(opt(&a["duration"]), fps_of(a)), f(&u["ret"]), "clipFrames"),
            "clipEnd" => close(clip_end(&json!({"start": a["start"], "duration": a["duration"]}), fps_of(a)), f(&u["ret"]), "clipEnd"),
            "clipOffset" => close(clip_offset(f(&a["start"]), f(&a["frame"]), fps_of(a)), f(&u["ret"]), "clipOffset"),
            "clipGain" => {
                let mut c = a.clone();
                // NaN comes through the file as text; it is not a number there, so it is missing.
                if c.get("volume").is_some_and(|v| v == "NaN") {
                    c.as_object_mut().unwrap().remove("volume");
                }
                close(clip_gain(&c), f(&u["ret"]), &format!("clipGain {a}"));
            }
            "audibleClips" => {
                let clips: Vec<Value> = a["clips"].as_array().unwrap().clone();
                let ids: Vec<&str> = audible(&clips).iter().map(|c| c["id"].as_str().unwrap()).collect();
                assert_eq!(json!(ids), u["ret"]);
            }
            "mimeFor" => assert_eq!(mime_for(a["name"].as_str().unwrap(), a["type"].as_str().unwrap()), u["ret"].as_str().unwrap(), "{a}"),
            "soundName" => assert_eq!(sound_name(a["name"].as_str().unwrap()), u["ret"].as_str().unwrap(), "{a}"),
            other => panic!("{other}"),
        }
        n += 1;
    }
    assert!(n > 30, "{n}");
}

#[test]
fn peaks_match() {
    for u in unit_list("peaks") {
        let a = &u["args"];
        match u["fn"].as_str().unwrap() {
            "computePeaks" => {
                let chans: Vec<Vec<f64>> = a["channels"].as_array().unwrap().iter().map(nums).collect();
                let refs: Vec<&[f64]> = chans.iter().map(Vec::as_slice).collect();
                let got = compute_peaks(&refs, f(&a["rate"]), f(&a["per"]));
                let want: Vec<u8> = nums(&u["ret"]).iter().map(|x| *x as u8).collect();
                assert_eq!(got, want);
            }
            "displayGain" => {
                let p: Vec<u8> = nums(&a["peaks"]).iter().map(|x| *x as u8).collect();
                close(display_gain(&p), f(&u["ret"]), "displayGain");
            }
            "columnPeaks" => {
                let p: Vec<u8> = nums(&a["peaks"]).iter().map(|x| *x as u8).collect();
                let got = column_peaks(&p, f(&a["t0"]), f(&a["secPerPx"]), f(&a["width"]) as usize, f(&a["perSecond"]));
                let want = nums(&u["ret"]);
                assert_eq!(got.len(), want.len());
                for (g, w) in got.iter().zip(&want) {
                    assert!((*g as f64 - w).abs() < 1e-6);
                }
            }
            other => panic!("{other}"),
        }
    }
}

#[test]
fn what_plays_and_what_is_mixed_match() {
    let by_id = |clips: &Value, id: &str| clips.as_array().unwrap().iter().position(|c| c["id"] == id).unwrap();
    for u in unit_list("voices") {
        let a = &u["args"];
        let clips = a["clips"].as_array().unwrap().clone();
        let dur = |_: usize, c: &Value| c.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
        let got = plan_voices(&clips, f(&a["fps"]), f(&a["frame"]), &dur);
        let want = u["ret"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{a}");
        for (g, w) in got.iter().zip(want) {
            assert_eq!(by_id(&a["clips"], w["id"].as_str().unwrap()), g.index);
            close(g.delay, f(&w["delay"]), "delay");
            close(g.offset, f(&w["offset"]), "offset");
        }
    }
    for u in unit_list("mix") {
        let a = &u["args"];
        match u["fn"].as_str().unwrap() {
            "planMix" => {
                let clips = a["clips"].as_array().unwrap().clone();
                let dur = |_: usize, c: &Value| c.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
                let got = plan_mix(&clips, f(&a["fps"]), f(&a["start"]), f(&a["count"]), &dur);
                let want = u["ret"].as_array().unwrap();
                assert_eq!(got.len(), want.len(), "{a}");
                for (g, w) in got.iter().zip(want) {
                    assert_eq!(by_id(&a["clips"], w["id"].as_str().unwrap()), g.index);
                    close(g.when, f(&w["when"]), "when");
                    close(g.offset, f(&w["offset"]), "offset");
                    close(g.length, f(&w["length"]), "length");
                    close(g.gain, f(&w["gain"]), "gain");
                }
            }
            "frameSlice" => {
                let (x, y) = frame_slice(f(&a["i"]), f(&a["count"]), f(&a["fps"]), f(&a["rate"]), f(&a["total"]));
                assert_eq!(vec![x, y], nums(&u["ret"]), "{a}");
            }
            other => panic!("{other}"),
        }
    }
}

fn snap(s: &Store) -> Value {
    let audio: Vec<Value> = s
        .doc()
        .get("audio")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .map(|c| {
                    let mut c = c.clone();
                    let key = c["data"]["$blob"].as_str().unwrap().to_string();
                    let bytes = s.blobs.get(&key).unwrap();
                    c["data"] = json!({"bytes": bytes.len(), "fnv": fnv(bytes)});
                    c
                })
                .collect()
        })
        .unwrap_or_default();
    json!({
        "audio": audio, "length": s.doc()["length"], "hasAudio": s.doc().get("audio").is_some(),
        "undo": s.undo_label(), "redo": s.redo_label(), "can": [s.can_undo(), s.can_redo()]
    })
}

fn fnv(bytes: &[u8]) -> String {
    let mut h: u32 = 0x811c9dc5;
    for b in bytes {
        h ^= *b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    format!("{h:08x}")
}

#[test]
fn sound_actions_match_through_the_store() {
    for sc in golden("ops.json.gz").as_array().unwrap() {
        let name = sc["name"].as_str().unwrap();
        let counter = std::rc::Rc::new(std::cell::Cell::new(0u32));
        let c2 = counter.clone();
        fl_doc::doc::set_uid_source(Some(Box::new(move |p| {
            c2.set(c2.get() + 1);
            format!("{p}#{}", c2.get())
        })));
        let mut doc = json!({"format": "frameling", "version": 5, "id": "d_x", "name": "Sound", "width": 1280, "height": 720, "fps": 24, "length": sc["length"], "background": "#ffffff", "layers": [], "drawings": {}, "clips": [], "markers": [], "swatches": []});
        doc["length"] = sc["length"].clone();
        let mut s = Store::new(doc);
        counter.set(0);
        let mut extend_when_long = true;
        for (i, step) in sc["steps"].as_array().unwrap().iter().enumerate() {
            let clip_id = |s: &Store| s.doc()["audio"][step["index"].as_u64().unwrap_or(0) as usize]["id"].as_str().unwrap_or("").to_string();
            let cid = clip_id(&s);
            match step["do"].as_str().unwrap() {
                "choice" => extend_when_long = step["value"] == "extend",
                "add" => {
                    let bytes: Vec<u8> = (0..step["bytes"].as_u64().unwrap()).map(|i| ((i * 31 + step["seed"].as_u64().unwrap()) & 255) as u8).collect();
                    let start = step.get("start").and_then(Value::as_f64).unwrap_or(0.0);
                    let duration = step["duration"].as_f64().unwrap();
                    let extend = ops::runs_long(s.doc(), start, duration).is_some() && extend_when_long;
                    let id = ops::add_sound(&mut s, bytes, step["name"].as_str().unwrap(), step["mime"].as_str().unwrap(), start, duration, extend);
                    assert_eq!(id, step["ret"]["id"].as_str().unwrap(), "{name} step {i}");
                }
                "move" => ops::move_clip(&mut s, &cid, step["start"].as_f64().unwrap()),
                "volume" => ops::set_volume(&mut s, &cid, step["volume"].as_f64().unwrap()),
                "mute" => ops::set_muted(&mut s, &cid, step["muted"].as_bool().unwrap()),
                "rename" => ops::rename_clip(&mut s, &cid, step["name"].as_str().unwrap()),
                "remove" => ops::remove_clip(&mut s, &cid),
                "undo" => s.undo(),
                "redo" => s.redo(),
                other => panic!("{other}"),
            }
            assert_eq!(snap(&s), step["after"], "{name} step {i} ({})", step["do"]);
        }
        fl_doc::doc::set_uid_source(None);
    }
}

#[test]
fn sounds_in_a_file_load_and_save_the_way_todays_do() {
    use fl_format::load::load_file;
    use fl_format::save::{save_file, SaveOptions};
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/audio");
    let bytes = std::fs::read(dir.join("small-sound.frameling")).unwrap();
    let want: Value = serde_json::from_slice(&std::fs::read(dir.join("small-sound.loaded.json")).unwrap()).unwrap();
    let summary = |doc: &Value, blobs: &fl_format::load::Blobs| -> Value {
        let clips: Vec<Value> = doc["audio"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                let mut c = c.clone();
                let b = blobs.get(c["data"]["$blob"].as_str().unwrap()).unwrap();
                c["data"] = json!({"bytes": b.len(), "fnv": fnv(b)});
                c
            })
            .collect();
        json!({ "audio": clips })
    };
    let loaded = load_file(&bytes).unwrap();
    assert_eq!(summary(&loaded.doc, &loaded.blobs), want);
    // Saved again, the sounds are in the file under the names today's writer gives them, and read back the same.
    let saved = save_file(&loaded.doc, &loaded.blobs, "tests", "2026-12-01T00:00:00.000Z", &SaveOptions::default()).unwrap();
    let again = load_file(&saved).unwrap();
    assert_eq!(summary(&again.doc, &again.blobs), want);
    let names: Vec<String> = zip::ZipArchive::new(std::io::Cursor::new(&saved)).unwrap().file_names().filter_map(|n| n.ok().map(|s| s.to_string())).collect();
    assert!(names.contains(&"audio/au1.wav".to_string()) && names.contains(&"audio/au2.mp3".to_string()), "{names:?}");
    // A sound added in the app (its bytes in the store) is saved the same way.
    let mut s = Store::new(loaded.doc.clone());
    s.blobs = loaded.blobs.clone();
    let id = ops::add_sound(&mut s, vec![9, 8, 7, 6], "new voice.ogg", "audio/ogg", 0.0, 0.25, false);
    let saved = save_file(s.doc(), &s.blobs, "tests", "2026-12-01T00:00:00.000Z", &SaveOptions::default()).unwrap();
    let back = load_file(&saved).unwrap();
    let clip = back.doc["audio"].as_array().unwrap().iter().find(|c| c["id"] == id.as_str()).unwrap();
    assert_eq!(clip["name"], "new voice");
    assert_eq!(back.blobs.get(clip["data"]["$blob"].as_str().unwrap()).unwrap(), &vec![9u8, 8, 7, 6]);
}
