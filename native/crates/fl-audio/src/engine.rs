//! Playback: a `Mixer` behind a lock, and something pulling from it. The something is the computer's own speakers (through cpal), or,
//! for a machine with none (and for tests and pictures), a clock that pulls at the speed real speakers would and throws the sound away
//! (`null`) or writes it to a WAV file (`file:<path>`). `FRAMELING_AUDIO` picks: unset means the speakers when there are some.

use crate::mixer::{Group, Mixer, VoiceSpec};
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Where the sound goes.
#[derive(Clone, Debug, PartialEq)]
pub enum SinkKind {
    /// The default output device, or nothing when the machine has none.
    Auto,
    /// Pulled at real speed and thrown away.
    Null,
    /// Pulled at real speed and written to a WAV file (16 bit stereo, 48000).
    File(PathBuf),
}

impl SinkKind {
    /// Reads `FRAMELING_AUDIO`.
    pub fn from_env() -> SinkKind {
        match std::env::var("FRAMELING_AUDIO") {
            Ok(v) if v == "null" || v == "off" => SinkKind::Null,
            Ok(v) if v.starts_with("file:") => SinkKind::File(PathBuf::from(&v[5..])),
            _ => SinkKind::Auto,
        }
    }
}

/// Which sink is really in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Running {
    Device(String),
    Null,
    File,
    /// No device and nothing asked for: the clock still runs, so playing and scrubbing behave the same.
    NoDevice,
}

struct Shared {
    mixer: Mutex<Mixer>,
    stop: AtomicBool,
}

/// The sound output. Cheap to hold; dropping it stops the stream.
pub struct Engine {
    shared: Arc<Shared>,
    pub running: Running,
    // Kept alive so the stream goes on.
    _stream: Option<StreamHolder>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// cpal's stream isn't `Send` on every platform; the engine only keeps it alive.
struct StreamHolder(#[allow(dead_code)] cpal::Stream);

pub const OUTPUT_RATE: u32 = 48000;

impl Engine {
    pub fn start(kind: SinkKind) -> Engine {
        match kind {
            SinkKind::Auto => match open_device() {
                Ok((stream, shared, name)) => Engine { shared, running: Running::Device(name), _stream: Some(StreamHolder(stream)), thread: None },
                Err(why) => {
                    log::info!("No sound device ({why}); playing to nowhere.");
                    Engine::pulled(None, Running::NoDevice)
                }
            },
            SinkKind::Null => Engine::pulled(None, Running::Null),
            SinkKind::File(p) => Engine::pulled(Some(p), Running::File),
        }
    }

    fn pulled(file: Option<PathBuf>, running: Running) -> Engine {
        let shared = Arc::new(Shared { mixer: Mutex::new(Mixer::new(OUTPUT_RATE)), stop: AtomicBool::new(false) });
        let s2 = shared.clone();
        let thread = std::thread::Builder::new().name("frameling-sound".into()).spawn(move || pull(s2, file)).ok();
        Engine { shared, running, _stream: None, thread }
    }

    /// Seconds of sound the output has taken so far (the sound's own clock).
    pub fn clock(&self) -> f64 {
        self.shared.mixer.lock().map(|m| m.clock()).unwrap_or(0.0)
    }

    pub fn start_voices(&self, group: Group, specs: &[VoiceSpec]) {
        if let Ok(mut m) = self.shared.mixer.lock() {
            m.start(group, specs);
        }
        self.note("start", group);
    }

    pub fn stop(&self, group: Group) {
        if let Ok(mut m) = self.shared.mixer.lock() {
            m.stop(group);
        }
    }

    pub fn voice_count(&self) -> usize {
        self.shared.mixer.lock().map(|m| m.voice_count()).unwrap_or(0)
    }

    pub fn count_in(&self, g: Group) -> usize {
        self.shared.mixer.lock().map(|m| m.count_in(g)).unwrap_or(0)
    }

    /// For the pictures: a line saying when (by the sound's clock and by the wall clock) a voice was started.
    fn note(&self, what: &str, group: Group) {
        if let Ok(path) = std::env::var("FRAMELING_AUDIO_LOG") {
            let unix_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
            let clock = self.clock();
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = writeln!(f, "{what} {group:?} unix_ms={unix_ms} clock={clock:.4}");
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The pulling thread of the null and file sinks: 10 ms at a time, at the pace of the wall clock.
fn pull(shared: Arc<Shared>, file: Option<PathBuf>) {
    let started = std::time::Instant::now();
    let mut wav = file.and_then(|p| Wav::create(&p, OUTPUT_RATE).ok());
    if let Some(w) = wav.as_mut() {
        let unix_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let _ = std::fs::write(w.path.with_extension("start.txt"), format!("{unix_ms}\n"));
    }
    let block = (OUTPUT_RATE / 100) as usize;
    let mut buf = vec![0.0f32; block * 2];
    let mut made: u64 = 0;
    let mut since_flush = 0u32;
    while !shared.stop.load(Ordering::SeqCst) {
        let due = (started.elapsed().as_secs_f64() * OUTPUT_RATE as f64) as u64;
        if made + block as u64 > due {
            std::thread::sleep(std::time::Duration::from_millis(2));
            continue;
        }
        if let Ok(mut m) = shared.mixer.lock() {
            m.render(&mut buf, block);
        }
        made += block as u64;
        if let Some(w) = wav.as_mut() {
            let _ = w.write(&buf);
            since_flush += 1;
            if since_flush >= 50 {
                since_flush = 0;
                let _ = w.finish_header();
            }
        }
    }
    if let Some(w) = wav.as_mut() {
        let _ = w.finish_header();
    }
}

/// A 16 bit stereo WAV file written as it goes, with its header kept true so a file left by a killed run still plays.
struct Wav {
    f: std::fs::File,
    path: PathBuf,
    data_bytes: u32,
    rate: u32,
}

impl Wav {
    fn create(path: &std::path::Path, rate: u32) -> std::io::Result<Wav> {
        let f = std::fs::File::create(path)?;
        let mut w = Wav { f, path: path.to_path_buf(), data_bytes: 0, rate };
        w.finish_header()?;
        w.f.seek(SeekFrom::End(0))?;
        Ok(w)
    }

    fn write(&mut self, samples: &[f32]) -> std::io::Result<()> {
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for s in samples {
            bytes.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
        self.f.write_all(&bytes)?;
        self.data_bytes += bytes.len() as u32;
        Ok(())
    }

    fn finish_header(&mut self) -> std::io::Result<()> {
        let pos = self.f.stream_position()?;
        self.f.seek(SeekFrom::Start(0))?;
        let mut h = Vec::with_capacity(44);
        h.extend_from_slice(b"RIFF");
        h.extend_from_slice(&(36 + self.data_bytes).to_le_bytes());
        h.extend_from_slice(b"WAVEfmt ");
        h.extend_from_slice(&16u32.to_le_bytes());
        h.extend_from_slice(&1u16.to_le_bytes());
        h.extend_from_slice(&2u16.to_le_bytes());
        h.extend_from_slice(&self.rate.to_le_bytes());
        h.extend_from_slice(&(self.rate * 4).to_le_bytes());
        h.extend_from_slice(&4u16.to_le_bytes());
        h.extend_from_slice(&16u16.to_le_bytes());
        h.extend_from_slice(b"data");
        h.extend_from_slice(&self.data_bytes.to_le_bytes());
        self.f.write_all(&h)?;
        self.f.seek(SeekFrom::Start(pos.max(44)))?;
        Ok(())
    }
}

// ---------------------------------------------------------------- the speakers

fn open_device() -> Result<(cpal::Stream, Arc<Shared>, String), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("no output device")?;
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let rate = supported.sample_rate();
    let channels = supported.channels() as usize;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let shared = Arc::new(Shared { mixer: Mutex::new(Mixer::new(rate)), stop: AtomicBool::new(false) });
    let name = device.description().map(|d| d.to_string()).unwrap_or_else(|_| "the speakers".to_string());
    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(&device, config, shared.clone(), channels),
        cpal::SampleFormat::I16 => build::<i16>(&device, config, shared.clone(), channels),
        cpal::SampleFormat::U16 => build::<u16>(&device, config, shared.clone(), channels),
        cpal::SampleFormat::I32 => build::<i32>(&device, config, shared.clone(), channels),
        other => Err(format!("sample format {other:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, shared, name))
}

fn build<T>(device: &cpal::Device, config: cpal::StreamConfig, shared: Arc<Shared>, channels: usize) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    use cpal::traits::DeviceTrait;
    let mut scratch: Vec<f32> = Vec::new();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                let frames = data.len() / channels.max(1);
                scratch.resize(frames * 2, 0.0);
                if let Ok(mut m) = shared.mixer.lock() {
                    m.render(&mut scratch, frames);
                } else {
                    scratch.iter_mut().for_each(|s| *s = 0.0);
                }
                for (f, frame) in data.chunks_mut(channels.max(1)).enumerate() {
                    let (l, r) = (scratch[f * 2], scratch[f * 2 + 1]);
                    for (c, out) in frame.iter_mut().enumerate() {
                        let v = match (channels, c) {
                            (1, _) => (l + r) * 0.5,
                            (_, 0) => l,
                            (_, 1) => r,
                            _ => 0.0,
                        };
                        *out = T::from_sample(v.clamp(-1.0, 1.0));
                    }
                }
            },
            |e| log::warn!("Sound output: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}
