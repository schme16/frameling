//! A dotLottie file (`.lottie`, `src/export/dotlottie.ts`): the Lottie animation and its pictures in one small zip, the way the dotLottie
//! players take it. Format 2 (the current one) keeps `manifest.json` (version "2"), `a/<id>.json`, `i/<file>` and `s/<id>.json` (a state
//! machine that holds the loop setting); format 1 (older players) keeps `animations/<id>.json` and `images/<file>`.

use crate::lottie::{js, Json};
use crate::lottie_build::base64_decode;
use serde_json::{json, Value};
use std::io::Write;

#[derive(Clone, Debug)]
pub struct DotLottieOptions {
    /// Written into the manifest.
    pub generator: String,
    /// Should it play again when it ends?
    pub r#loop: bool,
    /// The layout: 2 (the current spec) or 1 (older players).
    pub version: u8,
}

impl Default for DotLottieOptions {
    fn default() -> Self {
        DotLottieOptions { generator: "Frameling".into(), r#loop: true, version: 2 }
    }
}

struct Layout {
    animations: &'static str,
    images: &'static str,
    url: &'static str,
}

fn layout(version: u8) -> Layout {
    if version == 1 { Layout { animations: "animations/", images: "images/", url: "/images/" } } else { Layout { animations: "a/", images: "i/", url: "/i/" } }
}

/// A name that is safe as a file name and as the animation's id.
pub fn dot_lottie_id(name: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in name.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    let id: String = out.chars().take(40).collect();
    let id = id.trim_matches('-').to_string();
    if id.is_empty() { "animation".into() } else { id }
}

fn media_of(p: &str) -> Option<(&'static str, &str)> {
    for (kind, ext) in [("png", "png"), ("webp", "webp"), ("jpeg", "jpg"), ("gif", "gif")] {
        let prefix = format!("data:image/{kind};base64,");
        if let Some(rest) = p.strip_prefix(&prefix) {
            return Some((ext, rest));
        }
    }
    None
}

/// Takes the pictures out of the animation (they sit inside it as data addresses) and into the pictures folder. Pictures that are the
/// same are stored once.
pub fn split_pictures(data: &Json, version: u8) -> (Json, Vec<(String, Vec<u8>)>) {
    let mut images: Vec<(String, Vec<u8>)> = Vec::new();
    let mut names: Vec<(String, String)> = Vec::new();
    let lay = layout(version);
    let assets: Vec<Json> = data.get("assets").and_then(Value::as_array).map_or(vec![], |a| a.clone()).into_iter().map(|a| {
        let Some(p) = a.get("p").and_then(Value::as_str) else { return a };
        let Some((ext, b64)) = media_of(p) else { return a };
        let file = match names.iter().find(|n| n.0 == p) {
            Some(n) => n.1.clone(),
            None => {
                let file = format!("image_{}.{ext}", names.len());
                names.push((p.to_string(), file.clone()));
                images.push((file.clone(), base64_decode(b64)));
                file
            }
        };
        let mut out = serde_json::Map::new();
        for (k, v) in a.as_object().unwrap() {
            if !matches!(k.as_str(), "p" | "u" | "e") {
                out.insert(k.clone(), v.clone());
            }
        }
        out.insert("u".into(), json!(lay.url));
        out.insert("p".into(), json!(file));
        out.insert("e".into(), json!(0));
        Value::Object(out)
    }).collect();
    let mut animation = data.clone();
    if let Value::Object(m) = &mut animation {
        m.insert("assets".into(), Value::Array(assets));
    }
    (animation, images)
}

/// The smallest dotLottie state machine (format 2, in `s/`): one state that plays the animation straight away and repeats or not.
pub fn play_machine(animation: &str, looping: bool) -> Json {
    json!({"initial": "Play", "states": [{"type": "PlaybackState", "name": "Play", "animation": animation, "loop": looping, "autoplay": true, "mode": "Forward", "speed": 1, "transitions": []}]})
}

/// The zip: manifest first, then the animation, then the pictures (already compressed, so stored as they are).
pub fn dot_lottie_bytes(data: &Json, opts: &DotLottieOptions) -> Vec<u8> {
    let version = if opts.version == 1 { 1 } else { 2 };
    let lay = layout(version);
    let id = dot_lottie_id(data.get("nm").and_then(Value::as_str).unwrap_or(""));
    let (animation, images) = split_pictures(data, version);
    let machine = if opts.r#loop { "loop" } else { "once" };
    let manifest = if version == 1 {
        json!({"version": "1.0", "generator": opts.generator, "animations": [{"id": id, "autoplay": true, "loop": opts.r#loop, "speed": 1, "direction": 1, "playMode": "normal"}]})
    } else {
        json!({"version": "2", "generator": opts.generator, "initial": {"animation": id, "stateMachine": machine}, "animations": [{"id": id}], "stateMachines": [{"id": machine}]})
    };
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let deflated = |level: i64| zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(level));
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let mut put = |name: &str, bytes: &[u8], o: zip::write::SimpleFileOptions| {
            let _ = z.start_file(name, o);
            let _ = z.write_all(bytes);
        };
        put("manifest.json", js(&manifest).as_bytes(), deflated(6));
        put(&format!("{}{id}.json", lay.animations), js(&animation).as_bytes(), deflated(9));
        if version == 2 {
            put(&format!("s/{machine}.json"), js(&play_machine(&id, opts.r#loop)).as_bytes(), deflated(9));
        }
        for (name, bytes) in &images {
            put(&format!("{}{name}", lay.images), bytes, stored);
        }
        let _ = z.finish();
    }
    buf.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_safe_names() {
        assert_eq!(dot_lottie_id("Hero: run/jump!"), "hero-run-jump");
        assert_eq!(dot_lottie_id("***"), "animation");
    }

    #[test]
    fn pictures_leave_the_animation_and_are_stored_once() {
        let data = json!({"nm": "A", "assets": [{"id": "i0", "w": 1, "h": 1, "u": "", "p": "data:image/png;base64,AAEC", "e": 1}, {"id": "i1", "w": 1, "h": 1, "u": "", "p": "data:image/png;base64,AAEC", "e": 1}, {"id": "c", "layers": []}]});
        let (a, imgs) = split_pictures(&data, 2);
        assert_eq!(imgs.len(), 1);
        assert_eq!(imgs[0].1, vec![0, 1, 2]);
        assert_eq!(a["assets"][1]["p"], "image_0.png");
        assert_eq!(a["assets"][1]["u"], "/i/");
    }
}
