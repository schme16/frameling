//! Turns a sound file's bytes into samples (the job `decodeAudioData` does for today's), with symphonia: WAV, MP3, OGG Vorbis, FLAC, AAC
//! and M4A, WebM. Like the browser it hands back every sound at one rate (48000), so lip sync listens to what today's does.

use std::sync::OnceLock;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// Every decoded sound is at this rate, as the browser's own decoding does.
pub const DECODE_RATE: u32 = 48000;

/// Every decoder symphonia has, and Opus from its own small crate (put last, so a decoder symphonia gains for it later wins).
fn codecs() -> &'static CodecRegistry {
    static R: OnceLock<CodecRegistry> = OnceLock::new();
    R.get_or_init(|| {
        let mut r = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut r);
        r.register_audio_decoder_at_tier::<symphonia_opus::OpusDecoder>(Tier::Fallback);
        r
    })
}

/// A sound, one list of samples per channel (-1 to 1).
#[derive(Clone, Debug)]
pub struct Decoded {
    pub rate: u32,
    pub channels: Vec<Vec<f32>>,
}

impl Decoded {
    pub fn frames(&self) -> usize {
        self.channels.iter().map(Vec::len).max().unwrap_or(0)
    }

    pub fn duration(&self) -> f64 {
        self.frames() as f64 / self.rate.max(1) as f64
    }

    /// The channels folded into one (the average), for listening to.
    pub fn mono(&self) -> Vec<f32> {
        if self.channels.len() == 1 {
            return self.channels[0].clone();
        }
        let mut out = vec![0.0f32; self.frames()];
        let k = self.channels.len() as f64;
        for c in &self.channels {
            for (i, v) in c.iter().enumerate() {
                out[i] = (out[i] as f64 + *v as f64 / k) as f32;
            }
        }
        out
    }
}

/// Reads a sound file. `hint` is a file name or media type to help tell what it is (optional: the bytes are looked at too).
pub fn decode(bytes: Vec<u8>, hint: Option<&str>) -> Result<Decoded, String> {
    let (rate, channels) = decode_native(bytes, hint)?;
    if channels.is_empty() || channels.iter().all(Vec::is_empty) {
        return Err("There was no sound in that file.".to_string());
    }
    if rate == DECODE_RATE {
        return Ok(Decoded { rate, channels });
    }
    Ok(Decoded { rate: DECODE_RATE, channels: channels.iter().map(|c| resample(c, rate, DECODE_RATE)).collect() })
}

/// The samples at the file's own rate.
pub fn decode_native(bytes: Vec<u8>, hint: Option<&str>) -> Result<(u32, Vec<Vec<f32>>), String> {
    let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut h = Hint::new();
    if let Some(t) = hint {
        let ext = t.rsplit(['.', '/']).next().unwrap_or("");
        match ext {
            "mpeg" | "mp3" => h.with_extension("mp3"),
            "ogg" | "oga" | "opus" => h.with_extension("ogg"),
            "mp4" | "m4a" | "x-m4a" => h.with_extension("m4a"),
            "wav" | "x-wav" | "wave" => h.with_extension("wav"),
            "aac" | "flac" | "webm" => h.with_extension(ext),
            _ => &mut h,
        };
    }
    let mut format = symphonia::default::get_probe().probe(&h, mss, FormatOptions::default(), MetadataOptions::default()).map_err(|e| e.to_string())?;
    let track = format.default_track(TrackType::Audio).ok_or("There is no sound in that file.")?;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("That kind of sound can't be read here.")?;
    let mut decoder = codecs().make_audio_decoder(params, &AudioDecoderOptions::default()).map_err(|e| e.to_string())?;
    let track_id = track.id;
    let mut channels: Vec<Vec<f32>> = Vec::new();
    let mut rate = 0u32;
    let mut planes: Vec<Vec<f32>> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(Error::ResetRequired) => break,
            Err(e) => {
                if channels.is_empty() {
                    return Err(e.to_string());
                }
                break;
            }
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                if rate == 0 {
                    rate = buf.spec().rate();
                    channels = vec![Vec::new(); buf.spec().channels().count()];
                }
                buf.copy_to_vecs_planar::<f32>(&mut planes);
                for (c, p) in planes.iter().enumerate() {
                    if c < channels.len() {
                        channels[c].extend_from_slice(p);
                    }
                }
            }
            Err(Error::DecodeError(_)) | Err(Error::IoError(_)) => continue,
            Err(e) => {
                if channels.is_empty() {
                    return Err(e.to_string());
                }
                break;
            }
        }
    }
    if rate == 0 {
        return Err("That file couldn't be read as a sound.".to_string());
    }
    Ok((rate, channels))
}

/// Changes the rate of one channel with a windowed-sinc filter (a low-pass at the lower of the two rates, so nothing folds back).
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = to as f64 / from as f64;
    let out_len = (input.len() as f64 * ratio).round() as usize;
    // The filter's cut-off, as a fraction of the input rate; narrower when going down.
    let cut = ratio.min(1.0);
    const HALF: i64 = 16;
    let width = HALF as f64 / cut;
    let mut out = vec![0.0f32; out_len];
    for (i, slot) in out.iter_mut().enumerate() {
        let x = i as f64 / ratio;
        let first = (x - width).ceil() as i64;
        let last = (x + width).floor() as i64;
        let mut acc = 0.0f64;
        let mut norm = 0.0f64;
        for k in first..=last {
            let d = (k as f64 - x) * cut;
            let sinc = if d.abs() < 1e-12 { 1.0 } else { (std::f64::consts::PI * d).sin() / (std::f64::consts::PI * d) };
            // A Hann window across the filter's width.
            let w = 0.5 + 0.5 * (std::f64::consts::PI * (k as f64 - x) / width).cos();
            let c = sinc * w * cut;
            norm += c;
            if k >= 0 && (k as usize) < input.len() {
                acc += c * input[k as usize] as f64;
            }
        }
        *slot = (acc / norm) as f32;
    }
    out
}
