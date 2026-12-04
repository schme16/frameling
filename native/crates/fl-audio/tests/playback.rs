//! Reading real files, mixing, and the output, with no speakers: a null clock and a WAV file stand in for them.

use fl_audio::bank::{Bank, State};
use fl_audio::decode::{decode, DECODE_RATE};
use fl_audio::engine::{Engine, SinkKind};
use fl_audio::mixer::{Group, Mixer, VoiceSpec};
use fl_audio::render::render_mix;
use serde_json::json;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn wav() -> Vec<u8> {
    std::fs::read(repo().join("native/fixtures/lipsync/moon-slt.wav")).unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fl-audio-tests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn have_ffmpeg() -> bool {
    Command::new("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn convert(to: &str, extra: &[&str]) -> Vec<u8> {
    let out = scratch(&format!("moon.{to}"));
    let src = repo().join("native/fixtures/lipsync/moon-slt.wav");
    let ok = Command::new("ffmpeg").args(["-y", "-loglevel", "error", "-i"]).arg(&src).args(extra).arg(&out).status().unwrap().success();
    assert!(ok, "ffmpeg could not make {to}");
    std::fs::read(out).unwrap()
}

#[test]
fn a_wav_is_read_exactly_and_comes_back_at_48000() {
    let d = decode(wav(), Some("audio/wav")).unwrap();
    assert_eq!(d.rate, DECODE_RATE);
    assert_eq!(d.channels.len(), 1);
    // 30880 samples at 16000 Hz: 1.93 seconds, so 92640 at 48000.
    assert!((d.duration() - 30880.0 / 16000.0).abs() < 1e-3, "{}", d.duration());
}

#[test]
fn the_kinds_of_file_that_open_here_all_open() {
    if !have_ffmpeg() {
        eprintln!("no ffmpeg, skipping");
        return;
    }
    let want = 30880.0 / 16000.0;
    for (to, extra, hint) in [
        ("mp3", vec!["-c:a", "libmp3lame", "-b:a", "128k"], "audio/mpeg"),
        ("ogg", vec!["-c:a", "libvorbis"], "audio/ogg"),
        ("flac", vec!["-c:a", "flac"], "audio/flac"),
        ("m4a", vec!["-c:a", "aac"], "audio/mp4"),
        ("aac", vec!["-c:a", "aac"], "audio/aac"),
        ("wav", vec!["-ar", "44100", "-ac", "2"], "audio/wav"),
        ("webm", vec!["-c:a", "libvorbis"], "audio/webm"),
        ("opus", vec!["-c:a", "libopus", "-b:a", "48k"], "audio/ogg"),
        ("webm", vec!["-c:a", "libopus"], "audio/webm"),
    ] {
        let bytes = convert(to, &extra);
        let d = decode(bytes.clone(), Some(hint)).unwrap_or_else(|e| panic!("{to}: {e}"));
        assert_eq!(d.rate, DECODE_RATE, "{to}");
        // Compressed files carry a little padding at the ends.
        assert!((d.duration() - want).abs() < 0.12, "{to}: {} vs {want}", d.duration());
        // And the bytes alone are enough to know what a file is.
        let d2 = decode(bytes, None).unwrap_or_else(|e| panic!("{to} without a hint: {e}"));
        assert!((d2.duration() - d.duration()).abs() < 1e-6, "{to}");
        // And it has the sound in it: the speech peaks at about 0.44.
        let peak = d.channels.iter().flatten().fold(0.0f32, |a, v| a.max(v.abs()));
        assert!(peak > 0.25 && peak < 0.8, "{to}: peak {peak}");
        eprintln!("{to}: {} channels, {:.3} s, peak {peak:.2}", d.channels.len(), d.duration());
    }
}

#[test]
fn what_is_not_a_sound_says_so() {
    assert!(decode(b"this is a text file, not a sound at all".to_vec(), Some("audio/wav")).is_err());
    assert!(decode(Vec::new(), None).is_err());
    let mut cut = wav();
    cut.truncate(1000);
    // A cut-off file still gives what it has.
    assert!(decode(cut, Some("audio/wav")).is_ok());
}

#[test]
fn the_bank_reads_a_sound_once_and_draws_its_peaks() {
    let bank = Bank::new(|| {});
    let bytes = Arc::new(wav());
    match bank.request_now("audio:x", bytes.clone(), "audio/wav") {
        State::Ready(s) => {
            assert!(s.duration > 1.9 && s.duration < 2.0);
            assert_eq!(s.peaks.len(), (s.duration * 400.0).ceil() as usize);
            assert!(s.peaks.iter().any(|p| *p > 20));
        }
        _ => panic!("not ready"),
    }
    let v = bank.version();
    bank.request("audio:x", bytes, "audio/wav");
    assert_eq!(bank.version(), v, "asking again reads nothing");
    assert!(matches!(bank.request_now("audio:bad", Arc::new(vec![1, 2, 3]), "audio/wav"), State::Failed(_)));
}

fn tone(rate: u32, secs: f64, hz: f64) -> Arc<fl_audio::decode::Decoded> {
    let n = (rate as f64 * secs) as usize;
    let ch: Vec<f32> = (0..n).map(|i| (i as f64 / rate as f64 * hz * std::f64::consts::TAU).sin() as f32 * 0.5).collect();
    Arc::new(fl_audio::decode::Decoded { rate, channels: vec![ch] })
}

fn render(m: &mut Mixer, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; frames * 2];
    m.render(&mut out, frames);
    out
}

fn first_loud(out: &[f32]) -> Option<usize> {
    out.chunks(2).position(|f| f[0].abs() > 0.01)
}

#[test]
fn voices_wait_start_in_the_right_place_and_end() {
    let mut m = Mixer::new(48000);
    let s = tone(48000, 1.0, 440.0);
    m.start(Group::Main, &[VoiceSpec { sound: s.clone(), delay: 0.25, offset: 0.0, gain: 1.0, length: None }]);
    let a = render(&mut m, 24000);
    let at = first_loud(&a).unwrap();
    assert!((at as i64 - 12000).abs() < 100, "{at}");
    // Mono is the same in both ears.
    assert!(a.chunks(2).all(|f| f[0] == f[1]));
    // It ends by itself after its second.
    let b = render(&mut m, 48000);
    assert!(b.chunks(2).skip(36200).all(|f| f[0] == 0.0));
    assert_eq!(m.voice_count(), 0);
}

#[test]
fn a_stop_fades_instead_of_clicking() {
    let mut m = Mixer::new(48000);
    m.start(Group::Main, &[VoiceSpec { sound: tone(48000, 2.0, 100.0), delay: 0.0, offset: 0.0, gain: 1.0, length: None }]);
    render(&mut m, 4800);
    m.stop(Group::Main);
    let out = render(&mut m, 2400);
    // Within about 12 ms it is silent, and no step in it is bigger than a sine's own.
    assert!(out.chunks(2).skip(700).all(|f| f[0] == 0.0));
    let biggest = out.chunks(2).map(|f| f[0]).collect::<Vec<_>>().windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(biggest < 0.02, "{biggest}");
    assert_eq!(m.voice_count(), 0);
}

#[test]
fn a_snippet_is_short_and_fades_both_ends() {
    let mut m = Mixer::new(48000);
    m.start(Group::Snippet, &[VoiceSpec { sound: tone(48000, 2.0, 200.0), delay: 0.0, offset: 0.5, gain: 1.0, length: Some(0.1) }]);
    let out = render(&mut m, 9600);
    let loud = out.chunks(2).enumerate().filter(|(_, f)| f[0].abs() > 0.001).map(|(i, _)| i).collect::<Vec<_>>();
    assert!(*loud.last().unwrap() < 4900 && *loud.last().unwrap() > 4500, "{:?}", loud.last());
    assert!(out[0].abs() < 0.01);
    assert!(out[(*loud.last().unwrap() - 2) * 2].abs() < 0.05);
}

#[test]
fn a_sound_at_another_rate_plays_at_the_right_speed() {
    let mut m = Mixer::new(44100);
    m.start(Group::Main, &[VoiceSpec { sound: tone(48000, 1.0, 440.0), delay: 0.0, offset: 0.5, gain: 1.0, length: None }]);
    let out = render(&mut m, 44100);
    // Half a second is left, which is 22050 frames at 44100.
    let last = out.chunks(2).rposition(|f| f[0].abs() > 0.01).unwrap();
    assert!((last as i64 - 22050).abs() < 200, "{last}");
}

#[test]
fn the_mix_matches_what_the_video_export_mixes() {
    if !have_ffmpeg() {
        return;
    }
    // Two sounds: one from the start, one a half second in at half the volume, over 2 seconds at 24 fps.
    let d = decode(wav(), Some("audio/wav")).unwrap();
    let sound = Arc::new(d);
    let clips = vec![json!({"id": "a", "start": 0, "duration": sound.duration()}), json!({"id": "b", "start": 12, "volume": 0.5, "duration": sound.duration()})];
    let mine = render_mix(&clips, 24.0, 0.0, 48.0, &|_| Some(sound.clone())).unwrap();
    // The export's own mix, by FFmpeg, from the same plan.
    let src = repo().join("native/fixtures/lipsync/moon-slt.wav");
    let item = |index, when, gain| fl_export::video::MixPart { index, when, offset: 0.0, length: 2.0, gain, mono: true };
    let filter = format!("{}", fl_export::video::mix_filter(2, 0, &[item(0, 0.0, 1.0), item(1, 0.5, 0.5)], 2.0));
    let out = scratch("export-mix.raw");
    let ok = Command::new("ffmpeg").args(["-y", "-loglevel", "error", "-i"]).arg(&src).arg("-i").arg(&src).args(["-filter_complex", &filter, "-map", "[mix]", "-f", "f32le", "-ar", "48000", "-ac", "2"]).arg(&out).status().unwrap().success();
    assert!(ok);
    let raw = std::fs::read(&out).unwrap();
    let theirs: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    assert_eq!(theirs.len(), mine.len(), "same length of sound");
    // Loudness over each tenth of a second agrees within a few percent (the two resample a little differently).
    let rms = |v: &[f32]| (v.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>() / v.len().max(1) as f64).sqrt();
    let win = 9600;
    let mut worst = 0.0f64;
    for k in 0..(mine.len() / win) {
        let (a, b) = (rms(&mine[k * win..(k + 1) * win]), rms(&theirs[k * win..(k + 1) * win]));
        worst = worst.max((a - b).abs() / (b + 0.01));
    }
    eprintln!("worst relative loudness difference: {worst:.4}");
    assert!(worst < 0.06, "{worst}");
}

#[test]
fn the_file_sink_writes_what_was_played() {
    let path = scratch("sink.wav");
    let e = Engine::start(SinkKind::File(path.clone()));
    let s = tone(48000, 0.5, 440.0);
    e.start_voices(Group::Main, &[VoiceSpec { sound: s, delay: 0.1, offset: 0.0, gain: 1.0, length: None }]);
    assert_eq!(e.count_in(Group::Main), 1);
    std::thread::sleep(std::time::Duration::from_millis(900));
    let clock = e.clock();
    assert!(clock > 0.6 && clock < 1.3, "the clock runs at real speed: {clock}");
    drop(e);
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[0..4], b"RIFF");
    let d = decode(bytes, Some("audio/wav")).unwrap();
    assert_eq!(d.channels.len(), 2);
    let l = &d.channels[0];
    let first = l.iter().position(|x| x.abs() > 0.05).unwrap();
    assert!((first as f64 / 48000.0 - 0.1).abs() < 0.02, "starts a tenth of a second in: {first}");
    assert!(l.iter().filter(|x| x.abs() > 0.05).count() > 10000);
}

#[test]
fn the_null_sink_keeps_time_without_making_a_sound() {
    let e = Engine::start(SinkKind::Null);
    e.start_voices(Group::Main, &[VoiceSpec { sound: tone(48000, 0.2, 440.0), delay: 0.0, offset: 0.0, gain: 1.0, length: None }]);
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(e.clock() > 0.3);
    assert_eq!(e.voice_count(), 0, "it played out");
}
