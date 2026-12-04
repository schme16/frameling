//! Plain maths for sound clips on the timeline (`src/audio/clips.ts`): where they start and end in frames, and where the playhead is
//! inside them. A clip is the document's own JSON (`doc.audio[i]`).

use serde_json::Value;

fn num(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(Value::as_f64)
}

/// How many frames a clip covers (at least 1). Unknown length counts as one frame until it is decoded.
pub fn clip_frames(duration: Option<f64>, fps: f64) -> f64 {
    ((duration.unwrap_or(0.0) * fps - 1e-9).ceil()).max(1.0)
}

/// The frame after the clip's last one.
pub fn clip_end(clip: &Value, fps: f64) -> f64 {
    num(clip, "start").unwrap_or(0.0) + clip_frames(num(clip, "duration"), fps)
}

/// Seconds into the clip that a frame sits at (negative when the clip has not started yet).
pub fn clip_offset(start: f64, frame: f64, fps: f64) -> f64 {
    (frame - start) / fps
}

/// 0 to 1 loudness for a clip (missing = full).
pub fn clip_gain(clip: &Value) -> f64 {
    if clip.get("muted").and_then(Value::as_bool) == Some(true) {
        return 0.0;
    }
    let v = num(clip, "volume").unwrap_or(1.0);
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 }
}

/// The unmuted clips with something to hear.
pub fn audible(clips: &[Value]) -> Vec<&Value> {
    clips.iter().filter(|c| clip_gain(c) > 0.0).collect()
}

/// The media type for a picked file: what was said, or a guess from the name.
pub fn mime_for(name: &str, ty: &str) -> String {
    if ty.starts_with("audio/") {
        return ty.to_string();
    }
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "wav" => "audio/wav",
        "mp3" => "audio/mpeg",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "webm" | "weba" => "audio/webm",
        _ => "audio/wav",
    }
    .to_string()
}

/// "interview.final.mp3" -> "interview.final".
pub fn sound_name(file_name: &str) -> String {
    // The last dot and what follows, when what follows has no dot or slash.
    let cut = match file_name.rfind('.') {
        Some(i) if i + 1 < file_name.len() && !file_name[i + 1..].contains(['.', '/', '\\']) => &file_name[..i],
        _ => file_name,
    };
    if cut.is_empty() { "Sound".to_string() } else { cut.to_string() }
}

/// The file kinds the picker offers.
pub const SOUND_EXTENSIONS: [&str; 9] = ["wav", "mp3", "ogg", "oga", "m4a", "aac", "flac", "opus", "webm"];

/// The file extension for a media type (what a saved file calls it, and a decoder is hinted with).
pub fn ext_of(mime: &str) -> &'static str {
    match mime {
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/ogg" => "ogg",
        "audio/mp4" | "audio/x-m4a" => "m4a",
        "audio/aac" => "aac",
        "audio/flac" => "flac",
        "audio/webm" => "webm",
        _ => "wav",
    }
}

/// A sound that plays from a frame on: which clip, how long to wait before it starts, and how far into it to start.
#[derive(Clone, Debug, PartialEq)]
pub struct VoicePlan {
    pub index: usize,
    /// Seconds from now until it starts (the sound begins later in the animation than the playhead).
    pub delay: f64,
    /// Seconds into the sound to start from.
    pub offset: f64,
}

/// Which sounds to start for a playhead on `frame`, and where in each. Sounds already over are left out.
pub fn plan_voices(clips: &[Value], fps: f64, frame: f64, duration_of: &dyn Fn(usize, &Value) -> f64) -> Vec<VoicePlan> {
    let mut out = Vec::new();
    for (index, clip) in clips.iter().enumerate() {
        if clip_gain(clip) <= 0.0 {
            continue;
        }
        let pos = clip_offset(num(clip, "start").unwrap_or(0.0), frame, fps);
        let dur = duration_of(index, clip);
        if !(dur > 0.0) || pos >= dur {
            continue;
        }
        out.push(VoicePlan { index, delay: (-pos).max(0.0), offset: pos.max(0.0) });
    }
    out
}

/// One sound laid on a render of a range of frames: when it starts, how far into it, how much of it, how loud.
#[derive(Clone, Debug, PartialEq)]
pub struct MixPart {
    pub index: usize,
    pub when: f64,
    pub offset: f64,
    pub length: f64,
    pub gain: f64,
}

/// What to play, for the frames `start` to `start + count - 1`. Muted sounds and sounds outside the range are left out.
pub fn plan_mix(clips: &[Value], fps: f64, start: f64, count: f64, duration_of: &dyn Fn(usize, &Value) -> f64) -> Vec<MixPart> {
    let total = count / fps;
    let mut out = Vec::new();
    for (index, clip) in clips.iter().enumerate() {
        let gain = clip_gain(clip);
        let dur = duration_of(index, clip);
        if gain <= 0.0 || !(dur > 0.0) {
            continue;
        }
        let at = (num(clip, "start").unwrap_or(0.0) - start) / fps;
        let when = at.max(0.0);
        let offset = (-at).max(0.0);
        let length = (dur - offset).min(total - when);
        if length <= 0.0005 {
            continue;
        }
        out.push(MixPart { index, when, offset, length, gain });
    }
    out
}

/// The sample range of frame `i` in a mix `total` samples long, at `fps`: the last frame takes whatever is left.
pub fn frame_slice(i: f64, count: f64, fps: f64, rate: f64, total: f64) -> (f64, f64) {
    let a = total.min(((i / fps) * rate).floor());
    let b = if i >= count - 1.0 { total } else { total.min((((i + 1.0) / fps) * rate).floor()) };
    (a, b)
}
