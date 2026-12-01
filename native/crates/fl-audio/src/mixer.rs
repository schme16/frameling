//! The mixing part of playback, with no device in it: voices that start after a wait, play from a place in a sound, fade in and out so
//! stops and scrubbing don't click, and add up into one stereo stream. The device (or a file, or nothing) pulls from it a block at a
//! time, so the same code is tested without any speakers.

use crate::decode::Decoded;
use std::sync::Arc;

/// Which set a voice belongs to: the sound of playing, or a short snippet while scrubbing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Main,
    Snippet,
}

/// What to start.
#[derive(Clone)]
pub struct VoiceSpec {
    pub sound: Arc<Decoded>,
    /// Seconds from now until it starts.
    pub delay: f64,
    /// Seconds into the sound to start from.
    pub offset: f64,
    /// 0 to 1.
    pub gain: f64,
    /// Seconds of it to play (None = to the end). A snippet fades in and out inside this.
    pub length: Option<f64>,
}

struct Voice {
    sound: Arc<Decoded>,
    group: Group,
    /// Position in the sound, in the sound's own frames.
    pos: f64,
    /// Output frames still to wait before it starts.
    wait: f64,
    gain: f32,
    /// Frames of the sound (in its own rate) at which it ends.
    end: f64,
    /// Output frames played so far, for the fade in.
    played: u64,
    fade_in: u64,
    /// Fade out when this many output frames of the sound are left (snippets), 0 for none.
    fade_out_at: f64,
    /// A stop in progress: output frames left of the fade, and how many it started with.
    stopping: Option<(u64, u64)>,
}

/// The sum of the voices.
pub struct Mixer {
    rate: f64,
    voices: Vec<Voice>,
    /// Output frames produced so far: the sound's own clock.
    pub clock_frames: u64,
}

/// The fade at the start of a snippet and at the end of any stop, in seconds.
const FADE_IN: f64 = 0.006;
const FADE_OUT: f64 = 0.012;

impl Mixer {
    pub fn new(output_rate: u32) -> Mixer {
        Mixer { rate: output_rate as f64, voices: Vec::new(), clock_frames: 0 }
    }

    pub fn rate(&self) -> u32 {
        self.rate as u32
    }

    /// Seconds of sound produced so far.
    pub fn clock(&self) -> f64 {
        self.clock_frames as f64 / self.rate
    }

    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }

    pub fn count_in(&self, g: Group) -> usize {
        self.voices.iter().filter(|v| v.group == g).count()
    }

    /// Starts voices in a group (the ones already in it carry on).
    pub fn start(&mut self, group: Group, specs: &[VoiceSpec]) {
        for s in specs {
            let src_rate = s.sound.rate as f64;
            let total = s.sound.frames() as f64;
            let mut end = total;
            let snippet = group == Group::Snippet;
            if let Some(len) = s.length {
                end = end.min((s.offset + len) * src_rate);
            }
            if s.offset * src_rate >= end {
                continue;
            }
            let len_out = (end - s.offset * src_rate) / src_rate * self.rate;
            self.voices.push(Voice {
                sound: s.sound.clone(),
                group,
                pos: s.offset * src_rate,
                wait: (s.delay * self.rate).max(0.0),
                gain: s.gain.clamp(0.0, 1.0) as f32,
                end,
                played: 0,
                fade_in: if snippet { (FADE_IN * self.rate) as u64 } else { 0 },
                fade_out_at: if snippet { (FADE_OUT * self.rate).min(len_out) } else { 0.0 },
                stopping: None,
            });
        }
    }

    /// Fades a group out and drops it.
    pub fn stop(&mut self, group: Group) {
        let fade = (FADE_OUT * self.rate).max(1.0) as u64;
        for v in self.voices.iter_mut().filter(|v| v.group == group && v.stopping.is_none()) {
            if v.wait > 0.0 {
                // It never started: nothing to fade.
                v.stopping = Some((0, 1));
            } else {
                v.stopping = Some((fade, fade));
            }
        }
    }

    /// Adds `frames` output frames to `out` (interleaved stereo, which must hold `frames * 2` numbers).
    pub fn render(&mut self, out: &mut [f32], frames: usize) {
        for s in out.iter_mut().take(frames * 2) {
            *s = 0.0;
        }
        for v in self.voices.iter_mut() {
            let step = v.sound.rate as f64 / self.rate;
            let nch = v.sound.channels.len();
            let len = v.sound.frames();
            for f in 0..frames {
                if v.wait >= 1.0 {
                    v.wait -= 1.0;
                    continue;
                }
                if v.pos >= v.end {
                    break;
                }
                // The envelope: fade in, fade out near the end of a snippet, and the fade of a stop.
                let mut e = v.gain;
                if v.fade_in > 0 && v.played < v.fade_in {
                    e *= v.played as f32 / v.fade_in as f32;
                }
                if v.fade_out_at > 0.0 {
                    let left = (v.end - v.pos) / step;
                    if left < v.fade_out_at {
                        e *= (left / v.fade_out_at) as f32;
                    }
                }
                if let Some((left, total)) = v.stopping.as_mut() {
                    if *left == 0 {
                        v.pos = v.end;
                        break;
                    }
                    e *= *left as f32 / *total as f32;
                    *left -= 1;
                }
                let i = v.pos.floor() as usize;
                let t = (v.pos - i as f64) as f32;
                let at = |c: usize, k: usize| -> f32 { v.sound.channels[c].get(k.min(len.saturating_sub(1))).copied().unwrap_or(0.0) };
                let (l, r) = if nch == 1 {
                    let x = at(0, i) * (1.0 - t) + at(0, i + 1) * t;
                    (x, x)
                } else {
                    (at(0, i) * (1.0 - t) + at(0, i + 1) * t, at(1, i) * (1.0 - t) + at(1, i + 1) * t)
                };
                out[f * 2] += l * e;
                out[f * 2 + 1] += r * e;
                v.pos += step;
                v.played += 1;
            }
            // Wait is carried in output frames; whatever is left of this block's frames was spent waiting.
        }
        self.clock_frames += frames as u64;
        self.voices.retain(|v| v.pos < v.end && !matches!(v.stopping, Some((0, _))));
    }
}
