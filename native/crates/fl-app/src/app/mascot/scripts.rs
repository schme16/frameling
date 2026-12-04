//! Little performances for the places Quill appears (`src/ui/mascot/scripts.ts`).

#![allow(dead_code)]

use super::lines::lines;
use super::timing::Beat;

/// How long Quill talks for a line: about as long as it takes to read, within reason.
pub fn talk_for(text: &str) -> f64 {
    // JavaScript counts a string in UTF-16 units.
    let n = text.encode_utf16().count() as f64;
    (n * 40.0).max(1200.0).min(4500.0).round()
}

/// What goes into a quest step's script.
#[derive(Clone, Copy, Debug, Default)]
pub struct StepOpts {
    pub cheer: bool,
    pub pointing: bool,
    pub hint: bool,
}

/// A quest step: a quick cheer if the last step was just done, talk while the words appear, point while the ring shows what to do, then
/// idle. A hint (nothing has happened for a while) gets a point at the ring again.
pub fn step_script(say: &str, o: StepOpts) -> Vec<Beat> {
    if o.hint {
        return if o.pointing { vec![Beat::held("point", 2400.0), Beat::new("idle")] } else { vec![Beat::held("think", 2400.0), Beat::new("idle")] };
    }
    let mut beats = Vec::new();
    if o.cheer {
        beats.push(Beat::held("cheer", 1100.0));
    }
    beats.push(Beat::held("talk", talk_for(say)));
    if o.pointing {
        beats.push(Beat::held("point", 2400.0));
    }
    beats.push(Beat::new("idle"));
    beats
}

/// How long Quill is sad before his goodbye wave: the onboarding one, and the shorter one from Preferences.
pub const SAD_HOLD_LONG: f64 = 4200.0;
pub const SAD_HOLD_SHORT: f64 = 2400.0;

/// What Quill says when he's switched off.
pub fn goodbye_short() -> String {
    lines("goodbye.short", &[]).into_iter().next().unwrap_or_default()
}

pub fn goodbye_long() -> Vec<String> {
    lines("goodbye.long", &[])
}

/// What Quill says when he's switched back on.
pub fn welcome_back() -> String {
    lines("welcomeBack", &[]).into_iter().next().unwrap_or_default()
}

/// Quill being switched off: sad for a moment (droopy quills, a tear), then a brave little goodbye wave.
pub fn goodbye_script(short: bool) -> Vec<Beat> {
    vec![Beat::held("sad", if short { SAD_HOLD_SHORT } else { SAD_HOLD_LONG }), Beat::new("wave-sad")]
}

/// Quill switched back on: a happy cheer, then idle.
pub fn welcome_back_script() -> Vec<Beat> {
    vec![Beat::new("cheer"), Beat::new("cheer"), Beat::new("idle")]
}

/// Just one clip, which plays through and stays on its last frame (an idle one loops).
pub fn one(anim: &str) -> Vec<Beat> {
    super::timing::to_beats_named(anim, None)
}

/// A clip held for a time, then idle (`[{ anim, hold }, { anim: 'idle' }]`).
pub fn held_then_idle(anim: &str, ms: f64) -> Vec<Beat> {
    vec![Beat::held(anim, ms), Beat::new("idle")]
}
