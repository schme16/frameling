//! Sound while the animation plays or you scrub (`src/audio/engine.ts`, the part that decides). It listens to the document and the
//! playhead instead of being wired into playback: when playing turns on it starts every unmuted sound from the playhead, when it turns
//! off it stops them, and when the playhead lands somewhere the sound clock doesn't expect (a loop wrapping round, a jump, the picture
//! running slow) it starts them again from the new frame. Moving the playhead while paused plays a short snippet.

use crate::clips::{plan_voices, VoicePlan};
use crate::mixer::Group;
use serde_json::Value;

/// What the follower is told each turn.
pub struct Tick<'a> {
    pub clips: &'a [Value],
    pub fps: f64,
    pub frame: f64,
    pub playing: bool,
    /// The document changed since last turn (a whole new one, or an edit).
    pub doc_changed: bool,
    /// Inside a symbol, where the scene's sound isn't played.
    pub editing: bool,
    /// The "hear the sound while you drag" choice.
    pub scrub_on: bool,
    /// The sound clock now, in seconds.
    pub now: f64,
    /// How long each clip's sound is, once decoded (0 until then).
    pub duration_of: &'a dyn Fn(usize, &Value) -> f64,
}

/// What to do to the output.
#[derive(Debug, PartialEq)]
pub enum Act {
    Stop(Group),
    /// Start these (a snippet has a length in seconds).
    Start { group: Group, plans: Vec<VoicePlan>, snippet: Option<f64> },
}

#[derive(Default)]
pub struct Follower {
    last_frame: Option<f64>,
    was_playing: bool,
    /// While playing: the frame the sound clock started on, and the clock time it started at.
    clock: Option<(f64, f64)>,
    voices_on: bool,
}

impl Follower {
    pub fn new() -> Follower {
        Follower::default()
    }

    /// Forget the playhead (a new document is in): the next turn is not a scrub.
    pub fn reset(&mut self, frame: f64) {
        self.last_frame = Some(frame);
    }

    pub fn step(&mut self, t: &Tick) -> Vec<Act> {
        let mut acts = Vec::new();
        let frame_moved = self.last_frame.is_some_and(|f| f != t.frame);
        let playing_changed = t.playing != self.was_playing;
        self.last_frame = Some(t.frame);
        self.was_playing = t.playing;

        let has_sound = !t.clips.is_empty() && !t.editing;
        if !has_sound {
            if self.voices_on || self.clock.is_some() {
                self.stop_all(&mut acts);
            }
            return acts;
        }
        if t.playing {
            if playing_changed || self.clock.is_none() {
                self.stop_all(&mut acts);
                acts.push(Act::Stop(Group::Snippet));
                self.start(&mut acts, t, None);
                self.clock = Some((t.frame, t.now));
            } else if let Some((from, at)) = self.clock {
                // The sound has its own clock: if the picture is somewhere else, say after a loop, follow the picture.
                let expected = from + (t.now - at) * t.fps;
                if (t.frame + 0.5 - expected).abs() > 3.0f64.max(t.fps * 0.12) {
                    self.stop_all(&mut acts);
                    self.start(&mut acts, t, None);
                    self.clock = Some((t.frame, t.now));
                }
            }
            return acts;
        }
        if playing_changed {
            self.stop_all(&mut acts);
            return acts;
        }
        // Paused: moving the playhead plays a snippet (not when the whole document changed under it, like opening a file).
        if frame_moved && !t.doc_changed && t.scrub_on {
            acts.push(Act::Stop(Group::Snippet));
            self.start(&mut acts, t, Some(0.1f64.max(1.5 / t.fps)));
        }
        acts
    }

    fn stop_all(&mut self, acts: &mut Vec<Act>) {
        acts.push(Act::Stop(Group::Main));
        self.voices_on = false;
        self.clock = None;
    }

    fn start(&mut self, acts: &mut Vec<Act>, t: &Tick, snippet: Option<f64>) {
        let plans = plan_voices(t.clips, t.fps, t.frame, t.duration_of);
        if snippet.is_none() {
            self.voices_on = !plans.is_empty();
        }
        if !plans.is_empty() {
            acts.push(Act::Start { group: if snippet.is_some() { Group::Snippet } else { Group::Main }, plans, snippet });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn clip(start: f64) -> Value {
        json!({"id": "a", "name": "a", "start": start, "duration": 2, "mime": "audio/wav"})
    }

    fn tick<'a>(clips: &'a [Value], frame: f64, playing: bool, now: f64, dur: &'a dyn Fn(usize, &Value) -> f64) -> Tick<'a> {
        Tick { clips, fps: 24.0, frame, playing, doc_changed: false, editing: false, scrub_on: true, now, duration_of: dur }
    }

    fn starts(acts: &[Act]) -> Vec<(&Group, &Vec<VoicePlan>, &Option<f64>)> {
        acts.iter().filter_map(|a| if let Act::Start { group, plans, snippet } = a { Some((group, plans, snippet)) } else { None }).collect()
    }

    #[test]
    fn playing_starts_from_the_playhead_and_stopping_stops() {
        let dur = |_: usize, _: &Value| 2.0;
        let clips = vec![clip(0.0)];
        let mut f = Follower::new();
        f.reset(12.0);
        let acts = f.step(&tick(&clips, 12.0, true, 0.0, &dur));
        let s = starts(&acts);
        assert_eq!(s.len(), 1);
        assert_eq!(*s[0].0, Group::Main);
        assert!((s[0].1[0].offset - 0.5).abs() < 1e-9);
        assert!(s[0].2.is_none());
        let acts = f.step(&tick(&clips, 12.0, false, 0.1, &dur));
        assert!(acts.contains(&Act::Stop(Group::Main)));
    }

    #[test]
    fn starts_again_when_the_playhead_jumps_away_from_the_sound_clock() {
        let dur = |_: usize, _: &Value| 2.0;
        let clips = vec![clip(0.0)];
        let mut f = Follower::new();
        f.reset(40.0);
        assert_eq!(starts(&f.step(&tick(&clips, 40.0, true, 0.0, &dur))).len(), 1);
        // 0.5 s on the sound clock is 12 frames, so the picture should be on 52. Following normally does nothing.
        assert!(starts(&f.step(&tick(&clips, 52.0, true, 0.5, &dur))).is_empty());
        // A loop puts the picture back at the start: the sound follows.
        let acts = f.step(&tick(&clips, 0.0, true, 0.5, &dur));
        let s = starts(&acts);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].1[0].offset, 0.0);
    }

    #[test]
    fn scrubbing_plays_a_short_snippet_if_it_is_on() {
        let dur = |_: usize, _: &Value| 2.0;
        let clips = vec![clip(0.0)];
        let mut f = Follower::new();
        f.reset(0.0);
        let acts = f.step(&tick(&clips, 24.0, false, 0.0, &dur));
        let s = starts(&acts);
        assert_eq!(s.len(), 1);
        assert_eq!(*s[0].0, Group::Snippet);
        assert!((s[0].1[0].offset - 1.0).abs() < 1e-9);
        let len = s[0].2.unwrap();
        assert!(len > 0.0 && len < 0.5);
    }

    #[test]
    fn keeps_quiet_when_scrubbing_is_off_muted_or_the_document_changed() {
        let dur = |_: usize, _: &Value| 2.0;
        let clips = vec![clip(0.0)];
        let mut f = Follower::new();
        f.reset(0.0);
        let mut t = tick(&clips, 10.0, false, 0.0, &dur);
        t.scrub_on = false;
        assert!(starts(&f.step(&t)).is_empty());
        let muted = vec![json!({"id": "a", "start": 0, "duration": 2, "muted": true})];
        assert!(starts(&f.step(&tick(&muted, 11.0, false, 0.0, &dur))).is_empty());
        let mut t = tick(&clips, 12.0, false, 0.0, &dur);
        t.doc_changed = true;
        assert!(starts(&f.step(&t)).is_empty());
    }

    #[test]
    fn waits_for_a_sound_that_starts_later() {
        let dur = |_: usize, _: &Value| 2.0;
        let clips = vec![clip(24.0)];
        let mut f = Follower::new();
        f.reset(0.0);
        let acts = f.step(&tick(&clips, 0.0, true, 0.0, &dur));
        let s = starts(&acts);
        assert!((s[0].1[0].delay - 1.0).abs() < 1e-9);
        assert_eq!(s[0].1[0].offset, 0.0);
    }

    #[test]
    fn nothing_plays_inside_a_symbol_or_without_sound() {
        let dur = |_: usize, _: &Value| 2.0;
        let clips = vec![clip(0.0)];
        let mut f = Follower::new();
        f.reset(0.0);
        let mut t = tick(&clips, 0.0, true, 0.0, &dur);
        t.editing = true;
        assert!(starts(&f.step(&t)).is_empty());
        let none: Vec<Value> = vec![];
        assert!(starts(&f.step(&tick(&none, 0.0, true, 0.0, &dur))).is_empty());
    }
}
