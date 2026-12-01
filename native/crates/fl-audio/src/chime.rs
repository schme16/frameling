//! The chimes the timers ring (the Timers panel): small bells made from a few sine waves that fade away, so there is nothing to
//! ship and nothing to decode. Gentle on purpose: a round ending should be noticed, not startle anyone.

use crate::decode::Decoded;

/// Which chime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chime {
    /// A focus round is over: two notes going up, time for a break.
    RoundDone,
    /// A break is over: two notes coming down, back to it.
    BreakDone,
    /// A countdown reached nothing: three notes.
    TimeUp,
    /// A split was taken: one short tick.
    Split,
}

pub const RATE: u32 = 48000;

/// One struck bell: its pitch with two overtones, a quick soft start and a long fade.
fn bell(out: &mut [f32], from: usize, hz: f64, seconds: f64, gain: f64) {
    let n = ((seconds * RATE as f64) as usize).min(out.len().saturating_sub(from));
    for i in 0..n {
        let t = i as f64 / RATE as f64;
        let attack = (t / 0.006).min(1.0);
        let fade = (-t * 5.5 / seconds).exp() * (1.0 - t / seconds).max(0.0);
        let tone = (std::f64::consts::TAU * hz * t).sin() + 0.35 * (std::f64::consts::TAU * hz * 2.0 * t).sin() * (-t * 9.0).exp() + 0.15 * (std::f64::consts::TAU * hz * 3.01 * t).sin() * (-t * 14.0).exp();
        out[from + i] += (tone * attack * fade * gain) as f32;
    }
}

/// The notes of a chime: when each starts (seconds), its pitch and how long it rings.
fn notes(kind: Chime) -> Vec<(f64, f64, f64)> {
    match kind {
        Chime::RoundDone => vec![(0.0, 659.25, 1.4), (0.22, 880.0, 1.8)],
        Chime::BreakDone => vec![(0.0, 880.0, 1.2), (0.22, 659.25, 1.6)],
        Chime::TimeUp => vec![(0.0, 784.0, 1.1), (0.2, 784.0, 1.1), (0.4, 1046.5, 1.9)],
        Chime::Split => vec![(0.0, 1318.5, 0.28)],
    }
}

/// The chime as a sound, in stereo, ready for the mixer. `gain` is 0 to 1.
pub fn chime(kind: Chime, gain: f64) -> Decoded {
    let list = notes(kind);
    let total = list.iter().map(|(at, _, len)| at + len).fold(0.0, f64::max);
    let mut mono = vec![0.0f32; (total * RATE as f64) as usize + 1];
    for (at, hz, len) in &list {
        bell(&mut mono, (at * RATE as f64) as usize, *hz, *len, 0.42 * gain.clamp(0.0, 1.0));
    }
    // A bell is never louder than the speakers can take, even when notes ring over each other.
    for s in mono.iter_mut() {
        *s = s.clamp(-0.95, 0.95);
    }
    Decoded { rate: RATE, channels: vec![mono.clone(), mono] }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Chime; 4] = [Chime::RoundDone, Chime::BreakDone, Chime::TimeUp, Chime::Split];

    #[test]
    fn every_chime_rings_and_fades_to_nothing() {
        for k in ALL {
            let d = chime(k, 1.0);
            assert_eq!(d.channels.len(), 2);
            let peak = d.channels[0].iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(peak > 0.1 && peak <= 0.95, "{k:?} peaks at {peak}");
            let tail = d.channels[0][d.frames() - 50..].iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(tail < 0.01, "{k:?} still rings at its end: {tail}");
        }
    }

    #[test]
    fn a_split_is_a_short_tick_and_a_time_up_is_longer_than_a_round() {
        assert!(chime(Chime::Split, 1.0).duration() < 0.5);
        assert!(chime(Chime::TimeUp, 1.0).duration() > chime(Chime::Split, 1.0).duration() * 3.0);
        assert!(chime(Chime::RoundDone, 1.0).duration() < 3.0);
    }

    #[test]
    fn the_volume_scales_it_and_nothing_means_silence() {
        let loud = chime(Chime::RoundDone, 1.0);
        let soft = chime(Chime::RoundDone, 0.25);
        let peak = |d: &Decoded| d.channels[0].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak(&soft) < peak(&loud) * 0.5);
        assert_eq!(peak(&chime(Chime::RoundDone, 0.0)), 0.0);
    }

    #[test]
    fn going_up_and_going_down_are_different_sounds() {
        assert_ne!(chime(Chime::RoundDone, 1.0).channels[0], chime(Chime::BreakDone, 1.0).channels[0]);
    }
}
