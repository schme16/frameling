//! The sounds of a range of frames mixed into one stereo track (`renderMix` in `src/audio/mix.ts`), for tests and for anything that
//! wants the sound as one piece: each sound cut to its part, laid where it goes, at its loudness, and the lot turned down a little
//! when it adds up past full scale, so it doesn't crackle.

use crate::clips::{plan_mix, MixPart};
use crate::decode::Decoded;
use crate::engine::OUTPUT_RATE;
use crate::mixer::{Group, Mixer, VoiceSpec};
use serde_json::Value;
use std::sync::Arc;

/// Interleaved stereo at 48000, `count` frames of the animation long. None when there is nothing to hear. `sound_of(i)` gives the
/// decoded sound of clip `i`.
pub fn render_mix(clips: &[Value], fps: f64, start: f64, count: f64, sound_of: &dyn Fn(usize) -> Option<Arc<Decoded>>) -> Option<Vec<f32>> {
    let parts: Vec<MixPart> = plan_mix(clips, fps, start, count, &|i, _| sound_of(i).map(|d| d.duration()).unwrap_or(0.0));
    if parts.is_empty() {
        return None;
    }
    let frames = ((count / fps) * OUTPUT_RATE as f64).ceil().max(1.0) as usize;
    let mut m = Mixer::new(OUTPUT_RATE);
    let specs: Vec<VoiceSpec> = parts.iter().filter_map(|p| sound_of(p.index).map(|s| VoiceSpec { sound: s, delay: p.when, offset: p.offset, gain: p.gain, length: Some(p.length) })).collect();
    m.start(Group::Main, &specs);
    let mut out = vec![0.0f32; frames * 2];
    let mut at = 0;
    while at < frames {
        let n = 4800.min(frames - at);
        m.render(&mut out[at * 2..(at + n) * 2], n);
        at += n;
    }
    let peak = out.iter().fold(0.0f32, |a, v| a.max(v.abs()));
    if peak > 1.0 {
        out.iter_mut().for_each(|v| *v /= peak);
    }
    Some(out)
}
