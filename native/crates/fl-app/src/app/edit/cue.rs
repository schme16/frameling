//! The soft little sounds (`src/ui/sounds/synth.ts`), made from a few notes each, and a way to play one. The first one used is the soft bonk
//! when Undo has nothing left to take back. The notes are today's, so the samples are the same numbers (held to `native/goldens/geom/editops`).
//! The computer's own player does the playing (`paplay` or `aplay` on Linux, `afplay` on a Mac, PowerShell on Windows), so no sound library
//! is needed; with none of them there is simply no sound.

// The other cues wait for the parts that use them (a finished export, a refused action); the table is whole so they match today's.
#![allow(dead_code)]

use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cue {
    Step,
    Celebrate,
    Exported,
    Refused,
    Goodbye,
    NothingToUndo,
    Tick,
    // Quill's room (`more6/pet`): small soft sounds made the same way. Only native has them.
    PetPurr,
    PetHop,
    PetCrunch,
    PetToyBounce,
    PetChirp,
    PetRally,
}

struct Note {
    at: f64,
    hz: f64,
    dur: f64,
    gain: f64,
    noise: bool,
    bend: Option<f64>,
    /// A wobble in how loud it is, in times a second (a purr). 0 for none.
    trem: f64,
}

const fn n(at: f64, hz: f64, dur: f64, gain: f64) -> Note {
    Note { at, hz, dur, gain, noise: false, bend: None, trem: 0.0 }
}

const C5: f64 = 523.25;
const D5: f64 = 587.33;
const E5: f64 = 659.25;
const G5: f64 = 783.99;
const A5: f64 = 880.0;
const C6: f64 = 1046.5;
const E6: f64 = 1318.51;
const G6: f64 = 1567.98;
const A3: f64 = 220.0;
const D4: f64 = 293.66;
const G4: f64 = 392.0;
const A4: f64 = 440.0;

impl Cue {
    /// The sounds today's app has, held to its goldens.
    pub const ALL: [Cue; 7] = [Cue::Step, Cue::Celebrate, Cue::Exported, Cue::Refused, Cue::Goodbye, Cue::NothingToUndo, Cue::Tick];
    /// The sounds of Quill's room.
    pub const PET: [Cue; 6] = [Cue::PetPurr, Cue::PetHop, Cue::PetCrunch, Cue::PetToyBounce, Cue::PetChirp, Cue::PetRally];

    pub fn id(self) -> &'static str {
        match self {
            Cue::Step => "step",
            Cue::Celebrate => "celebrate",
            Cue::Exported => "exported",
            Cue::Refused => "refused",
            Cue::Goodbye => "goodbye",
            Cue::NothingToUndo => "nothingToUndo",
            Cue::Tick => "tick",
            Cue::PetPurr => "petPurr",
            Cue::PetHop => "petHop",
            Cue::PetCrunch => "petCrunch",
            Cue::PetToyBounce => "petToyBounce",
            Cue::PetChirp => "petChirp",
            Cue::PetRally => "petRally",
        }
    }

    /// The shortest gap between two of these, in ms, so a held key or a burst of errors doesn't turn into a buzz.
    pub fn gap_ms(self) -> f64 {
        match self {
            Cue::Step => 250.0,
            Cue::Celebrate => 1500.0,
            Cue::Exported => 600.0,
            Cue::Refused => 400.0,
            Cue::Goodbye => 2000.0,
            Cue::NothingToUndo => 300.0,
            Cue::Tick => 70.0,
            Cue::PetPurr => 600.0,
            Cue::PetHop => 300.0,
            Cue::PetCrunch => 500.0,
            Cue::PetToyBounce => 120.0,
            Cue::PetChirp => 800.0,
            Cue::PetRally => 150.0,
        }
    }

    /// Just for fun (not telling you anything): left out when the computer asks for less going on.
    pub fn decorative(self) -> bool {
        self == Cue::Tick || self.is_pet()
    }

    /// One of Quill's room's sounds.
    pub fn is_pet(self) -> bool {
        Cue::PET.contains(&self)
    }

    fn notes(self) -> Vec<Note> {
        match self {
            Cue::Step => vec![n(0.0, E5, 0.22, 0.45), n(0.07, A5, 0.4, 0.4)],
            Cue::Celebrate => vec![n(0.0, C5, 0.4, 0.4), n(0.09, E5, 0.4, 0.4), n(0.18, G5, 0.45, 0.4), n(0.27, C6, 0.9, 0.42), n(0.38, E6, 0.6, 0.14), n(0.46, G6, 0.6, 0.1)],
            Cue::Exported => vec![n(0.0, G4, 0.3, 0.4), n(0.11, D5, 0.75, 0.4), n(0.11, G5, 0.75, 0.18)],
            Cue::Refused => vec![Note { bend: Some(0.94), ..n(0.0, D4, 0.16, 0.45) }, Note { bend: Some(0.94), ..n(0.1, A3, 0.26, 0.45) }],
            Cue::Goodbye => vec![n(0.0, E5, 0.45, 0.35), n(0.32, C5, 0.45, 0.35), Note { bend: Some(0.97), ..n(0.64, A4, 1.2, 0.38) }],
            Cue::NothingToUndo => vec![Note { bend: Some(0.7), ..n(0.0, 330.0, 0.12, 0.5) }],
            Cue::Tick => vec![Note { noise: true, ..n(0.0, 0.0, 0.03, 0.2) }, n(0.0, 2400.0, 0.025, 0.04)],
            // A soft warm hum in two low tones, wobbling the way a purr does.
            Cue::PetPurr => vec![Note { trem: 26.0, ..n(0.0, 164.81, 0.5, 0.36) }, Note { trem: 24.0, ..n(0.2, 196.0, 0.55, 0.32) }],
            // A tiny pop going up.
            Cue::PetHop => vec![Note { bend: Some(1.5), ..n(0.0, 330.0, 0.11, 0.5) }, Note { bend: Some(1.5), ..n(0.0, 660.0, 0.07, 0.14) }],
            // Three small dry nibbles, each a flick of paper with a little body under it.
            Cue::PetCrunch => (0..3)
                .flat_map(|i| {
                    let at = [0.0, 0.1, 0.21][i];
                    [Note { noise: true, ..n(at, 0.0, 0.045, 0.5) }, n(at, 150.0, 0.035, 0.16)]
                })
                .collect(),
            // A soft woody pop.
            Cue::PetToyBounce => vec![Note { bend: Some(0.7), ..n(0.0, 420.0, 0.08, 0.55) }, n(0.0, 900.0, 0.04, 0.12)],
            // Two bright notes, the second a step up.
            Cue::PetChirp => vec![Note { bend: Some(1.18), ..n(0.0, 1760.0, 0.07, 0.34) }, Note { bend: Some(1.1), ..n(0.1, 2093.0, 0.1, 0.3) }],
            // A bell note. Which one is up to how long the rally is: the pitch is set when it plays (`rally_pitch`).
            Cue::PetRally => vec![n(0.0, C5, 0.55, 0.5), n(0.0, C6, 0.45, 0.11)],
        }
    }

    /// How long a cue lasts, in seconds.
    pub fn seconds(self) -> f64 {
        self.notes().iter().map(|x| x.at + x.dur).fold(0.0, f64::max)
    }
}

/// The pitch for a rally of this many hits, as a multiple of the cue's own note: a step up the pentatonic scale for each, from C to the
/// C two octaves up, then round again from the bottom, so a long rally climbs and starts over and never squeaks.
pub fn rally_pitch(rally: u32) -> f64 {
    // Semitones above C of a major pentatonic: C D E G A, across two octaves.
    const STEPS: [f64; 10] = [0.0, 2.0, 4.0, 7.0, 9.0, 12.0, 14.0, 16.0, 19.0, 21.0];
    let i = (rally.max(1) as usize - 1) % STEPS.len();
    2f64.powf(STEPS[i] / 12.0)
}

/// The cue as mono samples between -1 and 1. The same numbers every time (the noise is seeded), and the same as today's.
pub fn synth(cue: Cue, rate: f64) -> Vec<f32> {
    synth_pitched(cue, rate, 1.0)
}

/// The same with every note's pitch scaled (the noise has none), for a toy that bounces higher the softer it lands. 1 is as written.
pub fn synth_pitched(cue: Cue, rate: f64, pitch: f64) -> Vec<f32> {
    let pitch = if pitch.is_finite() { pitch.clamp(0.4, 4.0) } else { 1.0 };
    let mut out = vec![0f32; ((cue.seconds() + 0.02) * rate).ceil() as usize];
    let mut seed: u32 = 0x2f6b1a3d;
    let mut rand = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed as f64 / 4294967296.0 - 0.5
    };
    for mut note in cue.notes() {
        if !note.noise {
            note.hz *= pitch;
        }
        let start = (note.at * rate).round() as usize;
        let len = (note.dur * rate).round() as usize;
        let attack = ((if note.noise { 0.001 } else { 0.006 }) * rate).round().max(1.0);
        // Down by 60 dB over the note: soft, like a struck bell or a wooden block.
        let k = 1000f64.ln() / len as f64;
        let (mut phase, mut prev) = (0f64, 0f64);
        for i in 0..len {
            if start + i >= out.len() {
                break;
            }
            let mut env = (if (i as f64) < attack { i as f64 / attack } else { 1.0 }) * (-k * i as f64).exp();
            if note.trem > 0.0 {
                env *= 0.62 + 0.38 * (2.0 * std::f64::consts::PI * note.trem * i as f64 / rate).cos();
            }
            let v = if note.noise {
                // White noise through a crude high-pass: a dry paper click.
                let r = rand();
                let v = r - prev;
                prev = r;
                v
            } else {
                let hz = match note.bend {
                    Some(b) => note.hz * (1.0 + (b - 1.0) * (i as f64 / len as f64)),
                    None => note.hz,
                };
                phase += 2.0 * std::f64::consts::PI * hz / rate;
                // A little of the octave above gives it a rounder, bell-like body without getting bright.
                phase.sin() + 0.12 * (2.0 * phase).sin() * (-k * i as f64 * 2.0).exp()
            };
            out[start + i] = (out[start + i] as f64 + v * env * note.gain) as f32;
        }
    }
    // Short fade at the very end so nothing clicks off.
    let tail = out.len().min((0.01 * rate).round() as usize);
    for i in 0..tail {
        let at = out.len() - 1 - i;
        out[at] = (out[at] as f64 * (i as f64 / tail as f64)) as f32;
    }
    for v in out.iter_mut() {
        *v = v.clamp(-1.0, 1.0);
    }
    out
}

/// A 16-bit mono WAV of some samples, quieter or louder by `volume` (0 to 1) as the sounds are.
pub fn wav(samples: &[f32], rate: u32, volume: f64) -> Vec<u8> {
    let gain = volume.clamp(0.0, 1.0) * 0.5;
    let mut b = Vec::with_capacity(44 + samples.len() * 2);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + samples.len() as u32 * 2).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(samples.len() as u32 * 2).to_le_bytes());
    for s in samples {
        b.extend_from_slice(&(((*s as f64 * gain).clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    b
}

/// Says whether a cue may play now: each cue keeps its own gap, and two different cues never land within 60 ms of each other.
#[derive(Default)]
pub struct Limiter {
    last: Vec<(Cue, f64)>,
    last_any: Option<f64>,
}

impl Limiter {
    pub fn allow(&mut self, cue: Cue, now_ms: f64) -> bool {
        if self.last.iter().any(|(c, t)| *c == cue && now_ms - t < cue.gap_ms()) || self.last_any.is_some_and(|t| now_ms - t < 60.0) {
            return false;
        }
        self.last.retain(|(c, _)| *c != cue);
        self.last.push((cue, now_ms));
        self.last_any = Some(now_ms);
        true
    }
}

struct Player {
    started: Instant,
    limiter: Limiter,
}

static PLAYER: Mutex<Option<Player>> = Mutex::new(None);

/// Plays a cue now, on a thread of its own, unless it is too soon after the last one. `volume` is the Sounds volume (0 to 1).
pub fn play(cue: Cue, volume: f64) {
    play_pitched(cue, volume, 1.0);
}


/// Where a sound goes when `FRAMELING_CUE_DIR` is set: a file in that folder named for the moment it played and which it was, and no sound
/// out of the computer. For clips and checks, so a recording on a hidden screen can have its sounds put back in, and so nothing is heard.
fn cue_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("FRAMELING_CUE_DIR").filter(|v| !v.is_empty()).map(std::path::PathBuf::from)
}

/// Writes a sound into a folder instead of playing it, named for the moment (milliseconds since 1970) and which sound.
fn keep(dir: &std::path::Path, cue: Cue, volume: f64, pitch: f64) {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(format!("{at}-{}.wav", cue.id())), wav(&synth_pitched(cue, 48000.0, pitch), 48000, volume));
}

/// The same at another pitch (1 is as written). Says whether it was let out: false when it came too soon after the last of its kind.
pub fn play_pitched(cue: Cue, volume: f64, pitch: f64) -> bool {
    let mut g = PLAYER.lock().unwrap_or_else(|e| e.into_inner());
    let p = g.get_or_insert_with(|| Player { started: Instant::now(), limiter: Limiter::default() });
    let now = p.started.elapsed().as_secs_f64() * 1000.0;
    if !p.limiter.allow(cue, now) {
        return false;
    }
    drop(g);
    if let Some(dir) = cue_dir() {
        keep(&dir, cue, volume, pitch);
        return true;
    }
    std::thread::spawn(move || {
        let bytes = wav(&synth_pitched(cue, 48000.0, pitch), 48000, volume);
        let path = std::env::temp_dir().join(format!("frameling-{}-{}.wav", cue.id(), std::process::id()));
        if std::fs::write(&path, bytes).is_err() {
            return;
        }
        let tries: Vec<(&str, Vec<String>)> = if cfg!(target_os = "macos") {
            vec![("afplay", vec![path.display().to_string()])]
        } else if cfg!(target_os = "windows") {
            vec![("powershell", vec!["-NoProfile".into(), "-Command".into(), format!("(New-Object Media.SoundPlayer '{}').PlaySync()", path.display())])]
        } else {
            vec![("paplay", vec![path.display().to_string()]), ("aplay", vec!["-q".into(), path.display().to_string()])]
        };
        for (cmd, args) in tries {
            if let Ok(mut c) = std::process::Command::new(cmd).args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
                let _ = c.wait();
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
        let _ = std::fs::remove_file(&path);
    });
    true
}

/// Whether one of Quill's sounds is allowed now: Sounds is on in Preferences, he is allowed to make them (the `quill.sounds` setting), and
/// Reduce motion is off, since they are only for fun. Everything else about when is the room's to say.
pub fn pet_allowed(app_sounds: bool, quill_sounds: bool, reduced: bool) -> bool {
    app_sounds && quill_sounds && !reduced
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn the_samples_are_todays() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/geom/editops/cues.json.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        for c in v["cases"].as_array().unwrap() {
            let cue = Cue::ALL.iter().copied().find(|x| x.id() == c["cue"]).unwrap();
            assert_eq!(cue.gap_ms(), c["gap"].as_f64().unwrap());
            assert_eq!(cue.decorative(), c["decorative"].as_bool().unwrap());
            assert!((cue.seconds() - c["seconds"].as_f64().unwrap()).abs() < 1e-12, "{} seconds", cue.id());
            let s = synth(cue, 48000.0);
            assert_eq!(s.len() as u64, c["length"].as_u64().unwrap(), "{} length", cue.id());
            for (j, want) in c["samples"].as_array().unwrap().iter().enumerate() {
                let (got, want) = (s[j * 16] as f64, want.as_f64().unwrap());
                assert!((got - want).abs() < 2e-4, "{} sample {}: got {got}, want {want}", cue.id(), j * 16);
            }
        }
    }

    #[test]
    fn a_held_key_does_not_turn_into_a_buzz() {
        let mut l = Limiter::default();
        assert!(l.allow(Cue::NothingToUndo, 0.0));
        assert!(!l.allow(Cue::NothingToUndo, 200.0));
        assert!(!l.allow(Cue::Refused, 30.0));
        assert!(l.allow(Cue::Refused, 100.0));
        assert!(l.allow(Cue::NothingToUndo, 400.0));
    }

    #[test]
    fn the_wav_is_a_header_and_two_bytes_a_sample() {
        let w = wav(&[0.0, 1.0, -1.0], 48000, 1.0);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(w.len(), 44 + 6);
        assert_eq!(i16::from_le_bytes([w[46], w[47]]), 16384);
    }

    #[test]
    fn quills_sounds_stay_in_range_have_no_nan_and_are_short_and_soft() {
        for cue in Cue::PET {
            for pitch in [0.4, 0.8, 1.0, 1.7, 4.0, 99.0, f64::NAN, f64::INFINITY, -3.0] {
                let s = synth_pitched(cue, 48000.0, pitch);
                assert!(!s.is_empty());
                assert!(s.iter().all(|v| v.is_finite() && (-1.0..=1.0).contains(v)), "{} at {pitch}", cue.id());
                // Soft: nowhere near the top, and they end in silence so nothing clicks.
                let peak = s.iter().fold(0f32, |m, v| m.max(v.abs()));
                assert!(peak > 0.02 && peak < 0.7, "{} peak {peak}", cue.id());
                assert!(s.last().is_some_and(|v| v.abs() < 1e-3));
            }
            assert!(cue.seconds() < 1.0, "{} is short", cue.id());
            assert!(cue.decorative() && cue.is_pet());
        }
    }

    #[test]
    fn the_old_sounds_are_not_his_and_do_not_move() {
        for cue in Cue::ALL {
            assert!(!cue.is_pet());
            assert_eq!(synth(cue, 48000.0), synth_pitched(cue, 48000.0, 1.0));
        }
        assert!(Cue::Tick.decorative() && !Cue::Step.decorative());
        // Every id is its own.
        let ids: std::collections::BTreeSet<&str> = Cue::ALL.iter().chain(Cue::PET.iter()).map(|c| c.id()).collect();
        assert_eq!(ids.len(), 13);
    }

    #[test]
    fn his_gaps_are_the_ones_asked_for_and_a_burst_of_bounces_does_not_buzz() {
        let gaps: Vec<f64> = Cue::PET.iter().map(|c| c.gap_ms()).collect();
        assert_eq!(gaps, vec![600.0, 300.0, 500.0, 120.0, 800.0, 150.0]);
        let mut l = Limiter::default();
        let mut played = 0;
        for i in 0..40 {
            if l.allow(Cue::PetToyBounce, i as f64 * 30.0) {
                played += 1;
            }
        }
        assert!((9..=11).contains(&played), "{played}");
    }

    #[test]
    fn a_rally_climbs_the_pentatonic_scale_and_starts_over() {
        let hz: Vec<f64> = (1..=11).map(|n| 523.25 * rally_pitch(n)).collect();
        assert!((hz[0] - 523.25).abs() < 1e-9);
        assert!(hz[..10].windows(2).all(|w| w[1] > w[0]), "climbs: {hz:?}");
        // The fifth step is the A above middle C's octave: 9 semitones.
        assert!((rally_pitch(5) - 2f64.powf(9.0 / 12.0)).abs() < 1e-9);
        assert_eq!(hz[10], hz[0]);
        assert_eq!(rally_pitch(0), 1.0);
        assert!(rally_pitch(u32::MAX).is_finite());
        // The top of it is still a pleasant note, not a squeak.
        assert!(hz[9] < 1900.0);
    }

    #[test]
    fn his_sounds_obey_the_switches() {
        assert!(pet_allowed(true, true, false));
        assert!(!pet_allowed(false, true, false), "Sounds off in Preferences");
        assert!(!pet_allowed(true, false, false), "he is set to be quiet");
        assert!(!pet_allowed(true, true, true), "Reduce motion is on");
    }

    #[test]
    fn they_can_be_written_to_a_folder_for_a_clip_and_make_no_sound() {
        let dir = std::env::temp_dir().join(format!("frameling-cue-test-{}", std::process::id()));
        keep(&dir, Cue::PetChirp, 1.0, 1.0);
        let files: Vec<_> = std::fs::read_dir(&dir).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(files.iter().any(|f| f.ends_with("-petChirp.wav")), "{files:?}");
    }
}
