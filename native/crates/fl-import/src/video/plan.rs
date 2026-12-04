//! Opening a video as frames to trace over: what a request makes (how many pictures, how big, which frame each lands on) and the words
//! for what was found and what was left out (`src/import/video/plan.ts`). Plain functions with no video in sight.

use crate::common::{plural_n, round};

pub const VIDEO_EXTS: [&str; 5] = ["mp4", "m4v", "mov", "webm", "mkv"];
/// The most pictures one go brings in.
pub const MAX_VIDEO_FRAMES: usize = 1000;
/// The longest side a picture is made at, by default and at most.
pub const DEFAULT_SIDE: f64 = 1280.0;
pub const MAX_SIDE: f64 = 2560.0;

pub fn is_video_name(path: &str) -> bool {
    let l = path.to_lowercase();
    VIDEO_EXTS.iter().any(|e| l.ends_with(&format!(".{e}")))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoAs {
    Reference,
    Pixel,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VideoFacts {
    pub name: String,
    /// Seconds.
    pub duration: f64,
    pub width: usize,
    pub height: usize,
    /// The video's own pictures a second, when it could be told (0 = unknown).
    pub fps: f64,
    pub has_sound: bool,
    /// The kind of picture track, when known ("avc", "vp9").
    pub codec: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoRequest {
    /// Seconds from the start of the video.
    pub start: f64,
    pub end: f64,
    /// Pictures a second.
    pub rate: f64,
    /// Longest side of each picture, in pixels.
    pub side: f64,
    pub kind: VideoAs,
}

/// `Math.round(x * 10) / 10` as JS prints it.
fn tenth(x: f64) -> f64 {
    round(x * 10.0) / 10.0
}

fn num(x: f64) -> String {
    fl_format::load::js::num_str(x)
}

/// Seconds as a person says them: "2.4 seconds", "1 minute 5 seconds".
pub fn seconds_text(s: f64) -> String {
    if s < 60.0 {
        let t = tenth(s);
        return format!("{} {}", num(t), if t == 1.0 { "second" } else { "seconds" });
    }
    let m = (s / 60.0).floor() as usize;
    format!("{} {} seconds", plural_n(m, "minute"), num(round(s - m as f64 * 60.0)))
}

/// How many pictures a stretch makes at a rate (at least one, and never more than the limit).
pub fn frame_count(start: f64, end: f64, rate: f64) -> usize {
    if !(end > start) || !(rate > 0.0) {
        return 0;
    }
    (round((end - start) * rate).min(MAX_VIDEO_FRAMES as f64)).max(1.0) as usize
}

/// How many pictures the stretch would make with no limit (for saying some were left out).
pub fn frame_count_uncapped(start: f64, end: f64, rate: f64) -> usize {
    if !(end > start) || !(rate > 0.0) { 0 } else { round((end - start) * rate).max(1.0) as usize }
}

/// The moments to take a picture at, in seconds from the start of the video.
pub fn frame_times(start: f64, end: f64, rate: f64) -> Vec<f64> {
    (0..frame_count(start, end, rate)).map(|i| end.min(start + i as f64 / rate)).collect()
}

/// The size each picture is made at: the video's own, or shrunk to fit `side` (never bigger than the video, never under 1).
pub fn frame_size(w: usize, h: usize, side: f64) -> (usize, usize) {
    let k = (side / (w.max(h).max(1)) as f64).min(1.0);
    (round(w as f64 * k).max(1.0) as usize, round(h as f64 * k).max(1.0) as usize)
}

/// The frame of the animation each picture lands on: the animation runs at `doc_fps`, and a picture's moment is `time` seconds into the
/// stretch that began at `start`.
pub fn landing_frames(times: &[f64], start: f64, doc_fps: f64, first: usize) -> Vec<usize> {
    times.iter().map(|t| (first as f64 + round((t - start) * doc_fps)).max(0.0) as usize).collect()
}

/// How many frames the last picture holds, so the clip fills its stretch.
pub fn last_hold(rate: f64, doc_fps: f64) -> usize {
    round(doc_fps / rate).max(1.0) as usize
}

/// About how much room the pictures take: a reference keeps JPEGs in the file, pixel frames keep every colour in memory.
pub fn estimate_bytes(count: usize, width: usize, height: usize, kind: VideoAs) -> f64 {
    (count * width * height) as f64 * if kind == VideoAs::Pixel { 4.0 } else { 0.3 }
}

pub fn mb(bytes: f64) -> String {
    let g = 1024f64.powi(3);
    if bytes >= g { format!("{:.1} GB", bytes / g) } else { format!("{} MB", round(bytes / 1048576.0).max(1.0)) }
}

/// A warning when the pictures would be a lot to hold, or None.
pub fn size_warning(count: usize, width: usize, height: usize, kind: VideoAs) -> Option<String> {
    let bytes = estimate_bytes(count, width, height, kind);
    let limit = if kind == VideoAs::Pixel { 600.0 * 1048576.0 } else { 250.0 * 1048576.0 };
    if bytes < limit {
        return None;
    }
    Some(if kind == VideoAs::Pixel {
        format!("That is about {} of pictures to hold, which may make Frameling slow. Fewer pictures a second, a shorter stretch or a smaller size would help.", mb(bytes))
    } else {
        format!("That adds about {} to your file. Fewer pictures a second, a shorter stretch or a smaller size would keep it light.", mb(bytes))
    })
}

pub struct Found {
    pub found: String,
    pub left: Vec<String>,
    pub notes: Vec<String>,
}

/// The words for what the video holds and what the request makes, said before anything happens.
pub fn found_summary(v: &VideoFacts, r: &VideoRequest) -> Found {
    let count = frame_count(r.start, r.end, r.rate);
    let size = frame_size(v.width, v.height, r.side);
    let found = format!(
        "{} of video, {} x {}{}. That stretch makes {} of {} x {}.",
        seconds_text(v.duration),
        v.width,
        v.height,
        if v.fps != 0.0 { format!(", {} pictures a second", num(tenth(v.fps))) } else { String::new() },
        plural_n(count, "picture"),
        size.0,
        size.1
    );
    let mut left = Vec::new();
    if v.has_sound {
        left.push("The sound. Only the pictures come in; to use the sound, add the video's file in [Sound](help:sound).".to_string());
    }
    let over = frame_count_uncapped(r.start, r.end, r.rate) as i64 - count as i64;
    if over > 0 {
        left.push(format!("{} past the limit of {MAX_VIDEO_FRAMES}. Pick a shorter stretch or fewer pictures a second to get them.", plural_n(over as usize, "picture")));
    }
    let mut notes = Vec::new();
    if v.fps != 0.0 && r.rate > v.fps + 0.01 {
        notes.push(format!("The video only has {} pictures a second, so some pictures will repeat.", num(tenth(v.fps))));
    }
    if v.width > size.0 {
        notes.push(format!("The pictures are made smaller than the video ({} x {}) to keep them light.", v.width, v.height));
    }
    if let Some(w) = size_warning(count, size.0, size.1, r.kind) {
        notes.push(w);
    }
    Found { found, left, notes }
}

pub struct Report {
    pub headline: String,
    pub left: Vec<String>,
    pub info: Vec<String>,
}

/// What came in, for the toast and the list behind it.
pub fn video_report(name: &str, count: usize, r: &VideoRequest, size: (usize, usize), left: &[String], notes: &[String], place: &str) -> Report {
    let what = if r.kind == VideoAs::Reference { format!("{} on a reference layer", plural_n(count, "picture")) } else { format!("{} of {} x {}", plural_n(count, "frame"), size.0, size.1) };
    Report { headline: format!("{place} \"{name}\": {what}, from {} to {}.", seconds_text(r.start), seconds_text(r.end)), left: left.to_vec(), info: notes.to_vec() }
}

fn fin(x: f64, d: f64) -> f64 {
    if x.is_finite() { x } else { d }
}

/// Clamps a request to the video: start inside it, an end after the start, a sensible rate and size.
pub fn tidy_request(r: &VideoRequest, duration: f64) -> VideoRequest {
    let d = duration.max(0.0);
    let start = fin(r.start, 0.0).max(0.0).min((d - 0.01).max(0.0));
    let end = d.min((start + 0.01).max(fin(r.end, d)));
    let rate = 120f64.min(1f64.max(fin(r.rate, 12.0)));
    let side = MAX_SIDE.min(16f64.max(round(fin(r.side, DEFAULT_SIDE))));
    VideoRequest { start, end, rate, side, kind: r.kind }
}
