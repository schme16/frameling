//! Quill's sprite sheet and the maths of which frame shows when (`src/ui/mascot/timing.ts`). Plain functions, no window, so they can be
//! held to today's answers (`goldens/mascot/timing.json`).

#![allow(dead_code)]

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct SheetFrame {
    pub x: f64,
    pub y: f64,
    pub ms: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SheetAnim {
    pub frames: Vec<SheetFrame>,
    pub looping: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub frame_w: f64,
    pub frame_h: f64,
    /// In the order the sheet lists them, so the first one is a fair last resort.
    pub anims: Vec<(String, SheetAnim)>,
}

impl Sheet {
    pub fn anim(&self, name: &str) -> Option<&SheetAnim> {
        self.anims.iter().find(|(n, _)| n == name).map(|(_, a)| a)
    }
}

/// The clips the app asks a mascot for, by name: every mascot's sheet must have all of them.
pub const CLIPS: [&str; 13] = ["idle", "wave", "talk", "point", "cheer", "think", "draw", "sleep", "oops", "sad", "wave-sad", "dazed", "wake"];
/// Clips a mascot may have but doesn't have to (the pet ones).
pub const EXTRA_CLIPS: [&str; 5] = ["eat", "nuzzle", "hop", "deep-sleep", "holding"];

/// What to play instead when a mascot hasn't drawn an extra clip.
fn extra_fallback(name: &str) -> Option<&'static str> {
    Some(match name {
        "eat" => "talk",
        "nuzzle" => "idle",
        "hop" => "cheer",
        "deep-sleep" => "sleep",
        "holding" => "draw",
        _ => return None,
    })
}

/// The clip to actually play: the one asked for, or its fallback when this mascot hasn't drawn it.
pub fn clip_or(sheet: &Sheet, name: &str) -> String {
    if sheet.anim(name).is_some() {
        return name.to_string();
    }
    extra_fallback(name).unwrap_or("idle").to_string()
}

const LOOPING_CLIPS: [&str; 2] = ["idle", "sleep"];
const LOOPING_EXTRA_CLIPS: [&str; 4] = ["deep-sleep", "nuzzle", "eat", "holding"];

/// What is wrong with a sheet as a mascot, in plain words. Empty means it keeps the contract.
pub fn sheet_problems(sheet: &Sheet) -> Vec<String> {
    let mut out = Vec::new();
    for c in CLIPS {
        if sheet.anim(c).is_none() {
            out.push(format!("no \"{c}\" clip"));
        }
    }
    for c in LOOPING_CLIPS {
        if sheet.anim(c).is_some_and(|a| !a.looping) {
            out.push(format!("\"{c}\" must loop"));
        }
    }
    for c in LOOPING_EXTRA_CLIPS {
        if sheet.anim(c).is_some_and(|a| !a.looping) {
            out.push(format!("\"{c}\" must loop"));
        }
    }
    out
}

/// One step of a little performance: play `anim`, for `hold` ms if given (else once through, or forever if it loops).
#[derive(Clone, Debug, PartialEq)]
pub struct Beat {
    pub anim: String,
    pub hold: Option<f64>,
}

impl Beat {
    pub fn new(anim: &str) -> Beat {
        Beat { anim: anim.into(), hold: None }
    }
    pub fn held(anim: &str, ms: f64) -> Beat {
        Beat { anim: anim.into(), hold: Some(ms) }
    }
}

/// What to play: beats in order. The last beat stays on.
pub type Script = Vec<Beat>;

fn num(v: Option<&Value>, min: f64) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|n| n.is_finite() && *n >= min)
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// Checks a `mascot.json`. Anything broken (a frame with no time, a missing size) gives None, and Quill just isn't drawn.
pub fn parse_sheet(raw: &Value) -> Option<Sheet> {
    let r = raw.as_object()?;
    let frame_w = num(r.get("frameW"), 1.0)?;
    let frame_h = num(r.get("frameH"), 1.0)?;
    let anims_raw = r.get("anims")?.as_object()?;
    let mut anims = Vec::new();
    for (name, a) in anims_raw {
        let Some(list) = a.get("frames").and_then(Value::as_array).filter(|l| !l.is_empty()) else { continue };
        let mut frames = Vec::new();
        for f in list {
            let (Some(x), Some(y), Some(ms)) = (num(f.get("x"), 0.0), num(f.get("y"), 0.0), num(f.get("ms"), 1.0)) else { break };
            frames.push(SheetFrame { x, y, ms });
        }
        if frames.len() == list.len() {
            anims.push((name.clone(), SheetAnim { frames, looping: truthy(a.get("loop")) }));
        }
    }
    if anims.is_empty() {
        return None;
    }
    Some(Sheet { frame_w, frame_h, anims })
}

pub fn total_ms(a: &SheetAnim) -> f64 {
    a.frames.iter().map(|f| f.ms).sum()
}

/// The anim actually used for a name: idle turns into sleep when Quill is bored, and anything missing falls back.
pub fn resolve_anim(sheet: &Sheet, name: &str, sleepy: bool) -> String {
    if name == "idle" && sleepy && sheet.anim("sleep").is_some() {
        return "sleep".into();
    }
    if sheet.anim(name).is_some() {
        return name.into();
    }
    let near = clip_or(sheet, name);
    if sheet.anim(&near).is_some() {
        return near;
    }
    if sheet.anim("idle").is_some() {
        return "idle".into();
    }
    sheet.anims[0].0.clone()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameAt {
    pub index: usize,
    /// ms until the frame changes. Infinity when it never will.
    pub next: f64,
    pub done: bool,
}

fn frame_in(a: &SheetAnim, local: f64) -> (usize, f64) {
    let mut acc = 0.0;
    for (i, f) in a.frames.iter().enumerate() {
        acc += f.ms;
        if local < acc {
            return (i, acc - local);
        }
    }
    (a.frames.len() - 1, f64::INFINITY)
}

/// Which frame of `anim` shows `t` ms after it started. A loop wraps round; a one-shot stops on its last frame. With `hold` the anim
/// counts as done at that time instead.
pub fn frame_at(anim: &SheetAnim, t: f64, hold: Option<f64>) -> FrameAt {
    let total = total_ms(anim);
    let end = hold.unwrap_or(if anim.looping { f64::INFINITY } else { total });
    if t >= end {
        let index = if anim.looping { frame_in(anim, t % total).0 } else { anim.frames.len() - 1 };
        return FrameAt { index, next: f64::INFINITY, done: true };
    }
    let local = if anim.looping { t.max(0.0) % total } else { t.max(0.0) };
    let (index, next) = if local >= total { (anim.frames.len() - 1, f64::INFINITY) } else { frame_in(anim, local) };
    let next = if anim.frames.len() == 1 && anim.looping { f64::INFINITY } else { next };
    FrameAt { index, next: next.min(end - t), done: false }
}

/// The beats for a script, with what to settle into after them.
pub fn to_beats(script: &[Beat], then: Option<&str>) -> Vec<Beat> {
    let mut beats: Vec<Beat> = if script.is_empty() { vec![Beat::new("idle")] } else { script.to_vec() };
    if let Some(t) = then {
        beats.push(Beat::new(t));
    }
    beats
}

/// One anim name, then what to settle into.
pub fn to_beats_named(anim: &str, then: Option<&str>) -> Vec<Beat> {
    to_beats(&[Beat::new(anim)], then)
}

/// The waking-up transition (a stir, a yawn, a stretch) then idle, or None when there is no wake art or motion is off.
pub fn wake_beats(sheet: &Sheet, still: bool) -> Option<Vec<Beat>> {
    (sheet.anim("wake").is_some() && !still).then(|| vec![Beat::new("wake"), Beat::new("idle")])
}

/// What to play when `next` replaces `prev`. Coming out of an explicit sleep into plain idle, he wakes up first instead of snapping.
pub fn with_wake(sheet: &Sheet, prev: &[Beat], next: &[Beat], still: bool) -> Vec<Beat> {
    let was = prev.last().map(|b| b.anim.as_str());
    if was != Some("sleep") || next.first().map(|b| b.anim.as_str()) != Some("idle") {
        return next.to_vec();
    }
    match wake_beats(sheet, still) {
        Some(w) => std::iter::once(w[0].clone()).chain(next.iter().cloned()).collect(),
        None => next.to_vec(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    /// The sheet anim showing (after resolving).
    pub anim: String,
    pub frame: SheetFrame,
    /// ms until something changes.
    pub next: f64,
    /// Which beat is playing.
    pub beat: usize,
    /// True once the last beat has finished.
    pub done: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PoseOptions {
    pub sleepy: bool,
    /// Less motion: every anim shows its first frame and stays there, though beats still move on.
    pub still: bool,
}

/// Where a script is `t` ms after it started.
pub fn pose_at(sheet: &Sheet, beats: &[Beat], t: f64, o: PoseOptions) -> Pose {
    let mut start = 0.0;
    for (b, beat) in beats.iter().enumerate() {
        let last = b == beats.len() - 1;
        let name = resolve_anim(sheet, &beat.anim, o.sleepy && last);
        let anim = sheet.anim(&name).expect("a resolved clip is on the sheet");
        // A beat with something after it plays once through even if the anim loops.
        let hold = beat.hold.or(if last { None } else { Some(total_ms(anim)) });
        let f = frame_at(anim, t - start, hold);
        if !f.done || last {
            if o.still {
                let end = hold.unwrap_or(if anim.looping { f64::INFINITY } else { total_ms(anim) });
                let next = if f.done { f64::INFINITY } else { (start + end - t).max(0.0) };
                return Pose { anim: name, frame: anim.frames[0].clone(), next, beat: b, done: f.done };
            }
            return Pose { anim: name, frame: anim.frames[f.index].clone(), next: f.next, beat: b, done: f.done };
        }
        start += hold.unwrap_or(0.0);
    }
    let name = resolve_anim(sheet, "idle", false);
    let a = sheet.anim(&name).expect("idle resolves");
    Pose { anim: "idle".into(), frame: a.frames[0].clone(), next: f64::INFINITY, beat: beats.len().saturating_sub(1), done: true }
}

/// The scale for a wanted size: whole numbers from one frame's width up, so the pixels stay crisp; smoothly smaller below.
pub fn scale_for(frame_w: f64, size: f64) -> f64 {
    if size >= frame_w { (size / frame_w).floor().max(1.0) } else { (size / frame_w).max(0.25) }
}
