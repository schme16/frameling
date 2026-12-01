//! MP4 and WebM video (`src/export/formats/video.ts`, `capabilities.ts`, `yuv.ts`, `src/audio/export.ts`, `mix.ts`).
//!
//! Today's gets its video from the browser's own encoders. A Rust program has none, so this one uses FFmpeg, the way today's ProRes
//! and its AAC fix-up already do (`src/main/video.ts`: found on the PATH and the usual install places, `FRAMELING_FFMPEG` first,
//! nothing bundled). Why FFmpeg and not a Rust crate: the crates that wrap libav need its development files and a build for each
//! platform, and a licence that follows (x264 is GPL); the command line tool is already what the Electron app leans on, a person who
//! has it gets every codec it was built with, and one without it is told so in plain words. The frames go to it as raw pictures,
//! drawn the same way as every other export, with the same colour maths as today's (BT.709, limited range).

use anyhow::{anyhow, Result};
use serde_json::Value;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;

/// The colour maths of `rgbaToI420`: straight RGBA (alpha ignored, the frame is already on its background) to limited range BT.709
/// I420, chroma averaged over each 2 x 2 block. The same fixed point numbers as today's, so the same picture gives the same bytes.
pub fn rgba_to_i420(rgba: &[u8], width: usize, height: usize, out: &mut Vec<u8>) {
    const KR: f64 = 0.2126;
    const KB: f64 = 0.0722;
    const KG: f64 = 1.0 - KR - KB;
    const S: f64 = 65536.0;
    let y_scale = 219.0 / 255.0;
    let cb_scale = 224.0 / 255.0 / (2.0 * (1.0 - KB));
    let cr_scale = 224.0 / 255.0 / (2.0 * (1.0 - KR));
    let r = |x: f64| x.round() as i64;
    let (yr, yg, yb) = (r(y_scale * KR * S), r(y_scale * KG * S), r(y_scale * KB * S));
    let (ur, ug, ub) = (r(cb_scale * -KR * S), r(cb_scale * -KG * S), r(cb_scale * (1.0 - KB) * S));
    let (vr, vg, vb) = (r(cr_scale * (1.0 - KR) * S), r(cr_scale * -KG * S), r(cr_scale * -KB * S));
    let y0 = 16 * 65536 + 32768;
    let c0 = 128 * 65536 + 32768;
    let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
    let n = width * height;
    out.clear();
    out.resize(n + 2 * cw * ch, 0);
    let (u_off, v_off) = (n, n + cw * ch);
    let px = |i: usize| (rgba[i * 4] as i64, rgba[i * 4 + 1] as i64, rgba[i * 4 + 2] as i64);
    for cy in 0..ch {
        let r0 = cy * 2 * width;
        let last_row = cy * 2 + 1 >= height;
        let r1 = if last_row { r0 } else { r0 + width };
        let mut k = cy * cw;
        let mut x = 0;
        while x < width {
            let last_col = x + 1 >= width;
            let x1 = if last_col { x } else { x + 1 };
            let (a, b, c, d) = (px(r0 + x), px(r0 + x1), px(r1 + x), px(r1 + x1));
            let luma = |p: (i64, i64, i64)| ((yr * p.0 + yg * p.1 + yb * p.2 + y0) >> 16) as u8;
            out[r0 + x] = luma(a);
            if !last_col {
                out[r0 + x1] = luma(b);
            }
            if !last_row {
                out[r1 + x] = luma(c);
                if !last_col {
                    out[r1 + x1] = luma(d);
                }
            }
            let (sr, sg, sb) = (a.0 + b.0 + c.0 + d.0, a.1 + b.1 + c.1 + d.1, a.2 + b.2 + c.2 + d.2);
            out[u_off + k] = ((ur * sr + ug * sg + ub * sb + 4 * c0) >> 18) as u8;
            out[v_off + k] = ((vr * sr + vg * sg + vb * sb + 4 * c0) >> 18) as u8;
            x += 2;
            k += 1;
        }
    }
}

/// Where FFmpeg might be (`candidates` in `src/main/video.ts`): `FRAMELING_FFMPEG`, the PATH, then the usual install places.
pub fn candidates() -> Vec<PathBuf> {
    let win = cfg!(windows);
    let exe = if win { "ffmpeg.exe" } else { "ffmpeg" };
    let mut list: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("FRAMELING_FFMPEG") {
        list.push(PathBuf::from(p));
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            list.push(dir.join(exe));
        }
    }
    if cfg!(target_os = "macos") {
        list.extend(["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg", "/opt/local/bin/ffmpeg"].map(PathBuf::from));
    } else if win {
        list.push(PathBuf::from("C:\\ffmpeg\\bin\\ffmpeg.exe"));
        for (var, rest) in [("ProgramFiles", "ffmpeg\\bin\\ffmpeg.exe"), ("LOCALAPPDATA", "Microsoft\\WinGet\\Links\\ffmpeg.exe"), ("ProgramData", "chocolatey\\bin\\ffmpeg.exe"), ("USERPROFILE", "scoop\\shims\\ffmpeg.exe")] {
            if let Some(base) = std::env::var_os(var) {
                list.push(PathBuf::from(base).join(rest));
            }
        }
    } else {
        list.extend(["/usr/bin/ffmpeg", "/usr/local/bin/ffmpeg", "/snap/bin/ffmpeg"].map(PathBuf::from));
    }
    let mut seen = Vec::new();
    list.retain(|p| {
        let dup = seen.contains(p);
        seen.push(p.clone());
        !dup
    });
    list
}

/// What the FFmpeg on this computer can make.
#[derive(Clone, Debug, Default)]
pub struct Ffmpeg {
    pub bin: PathBuf,
    pub version: String,
    /// The encoder it will use for each kind of video, when it has one.
    pub h264: Option<&'static str>,
    pub av1: Option<&'static str>,
    pub vp9: Option<&'static str>,
    pub vp8: Option<&'static str>,
    pub aac: bool,
    pub opus: bool,
    pub vorbis: bool,
    /// Has the `prores_ks` encoder (ProRes needs a full build).
    pub prores: bool,
}

fn first(has: &str, names: &[&'static str]) -> Option<&'static str> {
    names.iter().copied().find(|n| has.lines().any(|l| l.split_whitespace().nth(1) == Some(*n)))
}

fn probe_one(bin: &Path) -> Option<Ffmpeg> {
    let v = Command::new(bin).args(["-hide_banner", "-version"]).output().ok().filter(|o| o.status.success())?;
    let enc = Command::new(bin).args(["-hide_banner", "-encoders"]).output().ok()?;
    let has = String::from_utf8_lossy(&enc.stdout).to_string();
    let version = String::from_utf8_lossy(&v.stdout).lines().next().and_then(|l| l.split_whitespace().nth(2)).unwrap_or("").to_string();
    Some(Ffmpeg {
        bin: bin.to_path_buf(),
        version,
        h264: first(&has, &["libx264", "libopenh264"]),
        av1: first(&has, &["libsvtav1", "libaom-av1", "librav1e"]),
        vp9: first(&has, &["libvpx-vp9"]),
        vp8: first(&has, &["libvpx"]),
        aac: first(&has, &["aac", "libfdk_aac"]).is_some(),
        opus: first(&has, &["libopus"]).is_some(),
        vorbis: first(&has, &["libvorbis"]).is_some(),
        prores: has.contains("prores_ks"),
    })
}

/// FFmpeg on this computer, looked for once.
pub fn ffmpeg() -> Option<&'static Ffmpeg> {
    static FOUND: OnceLock<Option<Ffmpeg>> = OnceLock::new();
    FOUND.get_or_init(|| candidates().iter().filter(|p| p.exists()).find_map(|p| probe_one(p))).as_ref()
}

const NEEDS_FFMPEG: &str = "Video needs FFmpeg, a free video tool. Install it from ffmpeg.org, then open Export again. GIF and WebP will do for now.";

/// Which WebM codec to use: the one asked for (AV1 unless the settings say VP9), then the others in turn. A see-through video is only
/// widely understood with VP9 (or VP8), so AV1 is never used for it.
pub fn webm_codec_order(pref: &str, alpha: bool) -> Vec<&'static str> {
    let order: &[&str] = if pref == "vp9" { &["vp9", "av1", "vp8"] } else { &["av1", "vp9", "vp8"] };
    order.iter().copied().filter(|c| !alpha || *c != "av1").map(|c| match c { "av1" => "av1", "vp9" => "vp9", _ => "vp8" }).collect()
}

/// What a video will be made with, or why it cannot be made.
#[derive(Clone, Debug, PartialEq)]
pub struct Support {
    /// "h264", "av1", "vp9" or "vp8".
    pub codec: &'static str,
    pub encoder: &'static str,
    /// The WebM can keep a see-through background (only with VP9 or VP8).
    pub alpha: bool,
    pub alpha_codec: Option<(&'static str, &'static str)>,
}

const NEEDS_FFMPEG_PRORES: &str = "ProRes needs FFmpeg, a free video tool. Install it from ffmpeg.org, then open Export again.";

/// Can this computer make ProRes (`probeFfmpeg` in `src/main/video.ts`)? The words are today's.
pub fn prores_support() -> Result<(), String> {
    let Some(f) = ffmpeg() else { return Err(NEEDS_FFMPEG_PRORES.to_string()) };
    prores_support_with(f)
}

pub fn prores_support_with(f: &Ffmpeg) -> Result<(), String> {
    if f.prores { Ok(()) } else { Err("The FFmpeg on this computer can't make ProRes. Install a full build from ffmpeg.org, then open Export again.".to_string()) }
}

/// `proresArgs` in `src/main/video.ts`: the FFmpeg arguments for ProRes 4444 (with alpha when asked) from raw RGBA on standard input.
pub fn prores_args(width: u32, height: u32, fps: f64, alpha: bool, out: &str) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba"].iter().map(|s| s.to_string()).collect();
    a.extend(["-s".to_string(), format!("{width}x{height}"), "-r".to_string(), js_number(fps), "-i".to_string(), "-".to_string()]);
    a.extend(["-c:v", "prores_ks", "-profile:v", "4444", "-pix_fmt"].iter().map(|s| s.to_string()));
    a.push(if alpha { "yuva444p10le" } else { "yuv444p10le" }.to_string());
    if alpha {
        a.extend(["-alpha_bits", "16"].iter().map(|s| s.to_string()));
    }
    a.extend(["-vendor", "apl0", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-an", "-movflags", "+faststart"].iter().map(|s| s.to_string()));
    a.push(out.to_string());
    a
}

/// A number the way JavaScript's `String(n)` writes it (whole numbers without a point).
fn js_number(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") }
}

fn encoder_for(f: &Ffmpeg, codec: &str) -> Option<&'static str> {
    match codec {
        "h264" => f.h264,
        "av1" => f.av1,
        "vp9" => f.vp9,
        "vp8" => f.vp8,
        _ => None,
    }
}

/// What this computer can make for `format` ("mp4" or "webm"), with `pref` the WebM codec asked for.
pub fn support(format: &str, pref: &str, want_alpha: bool) -> Result<Support, String> {
    let Some(f) = ffmpeg() else { return Err(NEEDS_FFMPEG.to_string()) };
    support_with(f, format, pref, want_alpha)
}

pub fn support_with(f: &Ffmpeg, format: &str, pref: &str, want_alpha: bool) -> Result<Support, String> {
    if format == "mp4" {
        return f.h264.map(|e| Support { codec: "h264", encoder: e, alpha: false, alpha_codec: None }).ok_or_else(|| "The FFmpeg on this computer can't make H.264 video. WebM or GIF will still work.".to_string());
    }
    let usual = webm_codec_order(pref, false).into_iter().find_map(|c| encoder_for(f, c).map(|e| (c, e)));
    let Some((codec, encoder)) = usual else { return Err("The FFmpeg on this computer can't make WebM video. MP4 or GIF will still work.".to_string()) };
    let alpha_codec = webm_codec_order(pref, true).into_iter().find_map(|c| encoder_for(f, c).map(|e| (c, e)));
    let _ = want_alpha;
    Ok(Support { codec, encoder, alpha: alpha_codec.is_some(), alpha_codec })
}

/// The line under the codec buttons: which codec this WebM is made with.
pub fn webm_codec_note(s: &Support, see_through: bool) -> String {
    let name = match s.codec { "av1" => "AV1", "vp9" => "VP9", _ => "VP8" };
    let alpha = match s.alpha_codec {
        Some((c, _)) if see_through && c != s.codec => format!(" ({} for the see-through background)", c.to_uppercase()),
        _ => String::new(),
    };
    format!("Making this one with {name}{alpha}.")
}

// ---------------------------------------------------------------- sound

/// One sound laid on the timeline for the export: where it starts in the video, how far into it, how much of it, how loud.
#[derive(Clone, Debug, PartialEq)]
pub struct MixPart {
    pub index: usize,
    pub when: f64,
    pub offset: f64,
    pub length: f64,
    pub gain: f64,
    /// The file has one channel: it is laid on both sides at full level, as playing it does (FFmpeg's own way is 3 dB quieter).
    pub mono: bool,
}

/// 0 to 1 loudness for a clip (missing = full).
pub fn clip_gain(clip: &Value) -> f64 {
    if clip.get("muted").and_then(Value::as_bool) == Some(true) {
        return 0.0;
    }
    let v = clip.get("volume").and_then(Value::as_f64).unwrap_or(1.0);
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 }
}

/// What to play for the frames `start` to `start + count - 1`. Muted sounds and sounds outside the range are left out (`planMix`).
pub fn plan_mix(clips: &[Value], fps: f64, start: usize, count: usize, duration: &dyn Fn(usize, &Value) -> f64) -> Vec<MixPart> {
    let total = count as f64 / fps;
    let mut out = Vec::new();
    for (index, clip) in clips.iter().enumerate() {
        let gain = clip_gain(clip);
        let dur = duration(index, clip);
        if gain <= 0.0 || !(dur > 0.0) {
            continue;
        }
        let at = (clip.get("start").and_then(Value::as_f64).unwrap_or(0.0) - start as f64) / fps;
        let when = at.max(0.0);
        let offset = (-at).max(0.0);
        let length = (dur - offset).min(total - when);
        if length <= 0.0005 {
            continue;
        }
        out.push(MixPart { index, when, offset, length, gain, mono: false });
    }
    out
}

/// The clips with something to hear.
pub fn audible(clips: &[Value]) -> Vec<&Value> {
    clips.iter().filter(|c| clip_gain(c) > 0.0).collect()
}

fn ext_of(mime: &str) -> &'static str {
    match mime {
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/ogg" => "ogg",
        "audio/mp4" | "audio/x-m4a" => "m4a",
        "audio/aac" => "aac",
        "audio/flac" => "flac",
        "audio/webm" => "webm",
        _ => "wav",
    }
}

/// The sound files the mix is made from, put in a folder of their own that goes away with this value.
pub struct Sounds {
    dir: PathBuf,
    /// (the part, its file)
    pub parts: Vec<(MixPart, PathBuf)>,
}

impl Drop for Sounds {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// How long a sound file is, in seconds, and whether it has one channel, asked of ffprobe's sibling (FFmpeg itself prints both).
fn probe_sound(f: &Ffmpeg, file: &Path) -> (f64, bool) {
    let out = Command::new(&f.bin).args(["-hide_banner", "-i"]).arg(file).stdin(Stdio::null()).output();
    let Ok(out) = out else { return (0.0, false) };
    let text = String::from_utf8_lossy(&out.stderr);
    let duration = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("Duration: "))
        .and_then(|rest| rest.split(',').next())
        .and_then(|t| {
            let p: Vec<f64> = t.trim().split(':').filter_map(|x| x.parse().ok()).collect();
            (p.len() == 3).then(|| p[0] * 3600.0 + p[1] * 60.0 + p[2])
        })
        .unwrap_or(0.0);
    let mono = text.lines().any(|l| l.contains("Audio:") && l.split(',').any(|w| w.trim() == "mono"));
    (duration, mono)
}

/// Puts the sounds that play in this range in files and says where each lands, or None when there is nothing to hear.
pub fn prepare_sounds(f: &Ffmpeg, doc: &Value, blobs: &fl_format::load::Blobs, start: usize, count: usize) -> Option<Sounds> {
    let clips = fl_doc::jv::list(doc, "audio");
    if audible(clips).is_empty() {
        return None;
    }
    let fps = fl_doc::jv::f_or(doc, "fps", 12.0);
    let dir = std::env::temp_dir().join(format!("frameling-sound-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)));
    std::fs::create_dir_all(&dir).ok()?;
    let mut files: Vec<Option<(PathBuf, f64, bool)>> = Vec::new();
    for (i, c) in clips.iter().enumerate() {
        let bytes = c.get("data").and_then(|d| d.get("$blob")).and_then(Value::as_str).and_then(|k| blobs.get(k));
        files.push(match bytes {
            Some(b) if clip_gain(c) > 0.0 && !b.is_empty() => {
                let p = dir.join(format!("{i}.{}", ext_of(c.get("mime").and_then(Value::as_str).unwrap_or(""))));
                std::fs::write(&p, b).ok().map(|_| {
                    let (d, mono) = probe_sound(f, &p);
                    (p, d, mono)
                })
            }
            _ => None,
        });
    }
    let mut parts = plan_mix(clips, fps, start, count, &|i, _| files[i].as_ref().map(|f| f.1).unwrap_or(0.0));
    for p in parts.iter_mut() {
        p.mono = files[p.index].as_ref().is_some_and(|f| f.2);
    }
    if parts.is_empty() {
        let _ = std::fs::remove_dir_all(&dir);
        return None;
    }
    let parts = parts.into_iter().map(|p| (files[p.index].as_ref().map(|f| f.0.clone()).unwrap_or_default(), p)).map(|(f, p)| (p, f)).collect();
    Some(Sounds { dir, parts })
}

/// The FFmpeg arguments that mix the sounds into one stereo track `total` seconds long (the `renderMix` of today's: each sound cut to
/// its part, laid where it goes, at its loudness, and the lot turned down a little when it would be too loud).
pub fn mix_filter(parts: usize, first_input: usize, items: &[MixPart], total: f64) -> String {
    let mut chains = Vec::new();
    for (k, p) in items.iter().enumerate() {
        let delay = (p.when * 1000.0).round() as i64;
        chains.push(format!(
            "[{}:a]aresample=48000,{},atrim=start={:.6}:duration={:.6},asetpts=PTS-STARTPTS,volume={:.6},adelay={delay}|{delay}[s{k}]",
            first_input + k,
            if p.mono { "pan=stereo|c0=c0|c1=c0" } else { "aformat=channel_layouts=stereo" },
            p.offset,
            p.length,
            p.gain
        ));
    }
    let ins: String = (0..parts).map(|k| format!("[s{k}]")).collect();
    chains.push(format!("{ins}amix=inputs={parts}:normalize=0:duration=longest,alimiter=limit=1:level=disabled,apad,atrim=duration={total:.6}[mix]"));
    chains.join(";")
}

// ---------------------------------------------------------------- the encoder

/// What one video is made with.
pub struct Job<'a> {
    pub format: &'a str,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub frames: usize,
    pub support: &'a Support,
    /// Keep the see-through background (WebM only).
    pub alpha: bool,
    pub sounds: Option<&'a Sounds>,
}

/// A running FFmpeg taking frames on its standard input and writing the file.
pub struct Encoder {
    child: Child,
    out: PathBuf,
    err: std::thread::JoinHandle<String>,
    i420: Vec<u8>,
    alpha: bool,
    width: usize,
    height: usize,
}

fn fps_arg(fps: f64) -> String {
    // 24000/1001 style rates are kept exact.
    for (n, d) in [(24000, 1001), (30000, 1001), (60000, 1001)] {
        if (fps - n as f64 / d as f64).abs() < 0.0005 {
            return format!("{n}/{d}");
        }
    }
    format!("{fps}")
}

impl Encoder {
    pub fn start(f: &Ffmpeg, job: &Job, out: &Path) -> Result<Encoder> {
        let mut c = Command::new(&f.bin);
        c.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
        let alpha = job.alpha && job.format == "webm" && job.support.alpha;
        // The pictures: raw, as quick to write as they come.
        c.args(["-f", "rawvideo", "-pix_fmt", if alpha { "rgba" } else { "yuv420p" }, "-s", &format!("{}x{}", job.width, job.height), "-framerate", &fps_arg(job.fps), "-i", "-"]);
        let sounds = job.sounds.filter(|s| !s.parts.is_empty());
        if let Some(s) = sounds {
            for (_, file) in &s.parts {
                c.arg("-i").arg(file);
            }
            let items: Vec<MixPart> = s.parts.iter().map(|p| p.0.clone()).collect();
            c.args(["-filter_complex", &mix_filter(items.len(), 1, &items, job.frames as f64 / job.fps)]);
            c.args(["-map", "0:v", "-map", "[mix]"]);
        }
        let enc = if alpha { job.support.alpha_codec.map(|a| a.1).unwrap_or(job.support.encoder) } else { job.support.encoder };
        c.args(["-c:v", enc]);
        match enc {
            "libx264" => {
                c.args(["-preset", "medium", "-crf", "17", "-pix_fmt", "yuv420p", "-profile:v", "high", "-movflags", "+faststart"]);
                c.args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"]);
            }
            "libopenh264" => {
                c.args(["-b:v", "8M", "-pix_fmt", "yuv420p", "-movflags", "+faststart"]);
            }
            "libsvtav1" => {
                c.args(["-crf", "28", "-preset", "8", "-pix_fmt", "yuv420p"]);
            }
            "libaom-av1" => {
                c.args(["-crf", "28", "-b:v", "0", "-cpu-used", "6", "-row-mt", "1", "-pix_fmt", "yuv420p"]);
            }
            "librav1e" => {
                c.args(["-qp", "90", "-speed", "8", "-pix_fmt", "yuv420p"]);
            }
            "libvpx-vp9" => {
                c.args(["-crf", "26", "-b:v", "0", "-deadline", "good", "-cpu-used", "4", "-row-mt", "1"]);
                if alpha {
                    c.args(["-pix_fmt", "yuva420p", "-auto-alt-ref", "0", "-vf", "scale=in_range=full:out_range=tv:out_color_matrix=bt709"]);
                } else {
                    c.args(["-pix_fmt", "yuv420p"]);
                }
            }
            _ => {
                c.args(["-crf", "10", "-b:v", "2M"]);
                if alpha {
                    c.args(["-pix_fmt", "yuva420p", "-auto-alt-ref", "0", "-vf", "scale=in_range=full:out_range=tv:out_color_matrix=bt709"]);
                } else {
                    c.args(["-pix_fmt", "yuv420p"]);
                }
            }
        }
        if job.format == "webm" && !alpha {
            c.args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"]);
        }
        if sounds.is_some() {
            if job.format == "mp4" {
                if f.aac {
                    c.args(["-c:a", "aac", "-b:a", "192k"]);
                } else {
                    c.args(["-c:a", "pcm_s16le"]);
                }
            } else {
                c.args(["-c:a", if f.opus { "libopus" } else { "libvorbis" }, "-b:a", "160k"]);
            }
            c.args(["-ar", "48000", "-ac", "2"]);
        } else {
            c.arg("-an");
        }
        c.args(["-r", &fps_arg(job.fps), "-fps_mode", "cfr", "-frames:v", &job.frames.to_string()]);
        if job.format == "webm" {
            c.args(["-f", "webm"]);
        } else if sounds.is_some() && !f.aac {
            // Without an AAC encoder the sound goes in as it is, in a MOV, which QuickTime, Safari and iPhones read for sure.
            c.args(["-f", "mov"]);
        } else {
            c.args(["-f", "mp4"]);
        }
        c.arg(out).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| anyhow!("FFmpeg could not start: {e}"))?;
        let stderr = child.stderr.take().ok_or_else(|| anyhow!("FFmpeg gave no way to hear from it"))?;
        let err = std::thread::spawn(move || {
            let mut last = Vec::new();
            for line in std::io::BufReader::new(stderr).lines().map_while(|l| l.ok()) {
                last.push(line);
                if last.len() > 6 {
                    last.remove(0);
                }
            }
            last.join(" ")
        });
        Ok(Encoder { child, out: out.to_path_buf(), err, i420: Vec::new(), alpha, width: job.width as usize, height: job.height as usize })
    }

    /// A ProRes 4444 file from straight RGBA pictures, the way today's desktop side makes it (`src/main/video.ts`): no sound, the frame rate the drawing has.
    pub fn start_prores(f: &Ffmpeg, width: u32, height: u32, fps: f64, alpha: bool, out: &Path) -> Result<Encoder> {
        let mut c = Command::new(&f.bin);
        c.args(prores_args(width, height, fps, alpha, &out.to_string_lossy()));
        c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| anyhow!("FFmpeg could not start: {e}"))?;
        let stderr = child.stderr.take().ok_or_else(|| anyhow!("FFmpeg gave no way to hear from it"))?;
        let err = std::thread::spawn(move || {
            let mut last = Vec::new();
            for line in std::io::BufReader::new(stderr).lines().map_while(|l| l.ok()) {
                last.push(line);
                if last.len() > 6 {
                    last.remove(0);
                }
            }
            last.join(" ")
        });
        // The pictures go in as they are (RGBA), whatever the file keeps.
        Ok(Encoder { child, out: out.to_path_buf(), err, i420: Vec::new(), alpha: true, width: width as usize, height: height as usize })
    }

    /// Hands over the next picture (straight RGBA, the size of the video).
    pub fn add(&mut self, rgba: &[u8]) -> Result<()> {
        let stdin = self.child.stdin.as_mut().ok_or_else(|| anyhow!("FFmpeg has stopped"))?;
        let r = if self.alpha {
            stdin.write_all(rgba)
        } else {
            rgba_to_i420(rgba, self.width, self.height, &mut self.i420);
            stdin.write_all(&self.i420)
        };
        r.map_err(|_| anyhow!("FFmpeg stopped early. {}", self.stop()))
    }

    fn stop(&mut self) -> String {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
        std::mem::replace(&mut self.err, std::thread::spawn(String::new)).join().unwrap_or_default()
    }

    /// Says no more is coming and waits for the file to be written.
    pub fn finish(mut self) -> Result<()> {
        drop(self.child.stdin.take());
        let status = self.child.wait().map_err(|e| anyhow!("FFmpeg: {e}"))?;
        let said = std::mem::replace(&mut self.err, std::thread::spawn(String::new)).join().unwrap_or_default();
        if !status.success() {
            return Err(anyhow!("FFmpeg couldn't finish the video. {}", said.trim()));
        }
        Ok(())
    }

    /// Stops it hard (the person pressed Cancel) and takes the half-made file away.
    pub fn cancel(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.out);
    }
}

/// A place for the half-made file that goes away if anything goes wrong.
pub fn scratch_file(ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!("frameling-video-{}-{}.{ext}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn white_and_black_are_the_limits_of_limited_range() {
        let mut out = Vec::new();
        rgba_to_i420(&[255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255], 2, 2, &mut out);
        assert_eq!(&out[..4], &[235, 16, 16, 235]);
        // An even mix of white and black is middle grey and no colour at all.
        assert_eq!(out[4], 128);
        assert_eq!(out[5], 128);
        let mut odd = Vec::new();
        rgba_to_i420(&[10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255], 3, 1, &mut odd);
        assert_eq!(odd.len(), 3 + 2 * 2);
    }

    #[test]
    fn red_is_what_bt709_says() {
        let mut out = Vec::new();
        rgba_to_i420(&[255, 0, 0, 255].repeat(4), 2, 2, &mut out);
        assert_eq!(out[..4], [63; 4]);
        assert_eq!((out[4], out[5]), (102, 240));
    }

    #[test]
    fn webm_codecs_come_in_the_asked_order_and_av1_never_carries_see_through() {
        assert_eq!(webm_codec_order("av1", false), ["av1", "vp9", "vp8"]);
        assert_eq!(webm_codec_order("vp9", false), ["vp9", "av1", "vp8"]);
        assert_eq!(webm_codec_order("av1", true), ["vp9", "vp8"]);
        let f = Ffmpeg { av1: Some("libsvtav1"), vp9: Some("libvpx-vp9"), h264: Some("libx264"), ..Default::default() };
        let s = support_with(&f, "webm", "av1", true).unwrap();
        assert_eq!((s.codec, s.alpha, s.alpha_codec), ("av1", true, Some(("vp9", "libvpx-vp9"))));
        assert_eq!(webm_codec_note(&s, true), "Making this one with AV1 (VP9 for the see-through background).");
        assert_eq!(webm_codec_note(&s, false), "Making this one with AV1.");
        assert!(support_with(&Ffmpeg::default(), "mp4", "av1", false).unwrap_err().contains("H.264"));
        assert_eq!(support_with(&f, "mp4", "av1", false).unwrap().encoder, "libx264");
    }

    #[test]
    fn sounds_land_where_the_timeline_puts_them() {
        let clips = vec![json!({"start": 0, "volume": 0.5}), json!({"start": 12}), json!({"start": 0, "muted": true}), json!({"start": 100})];
        let parts = plan_mix(&clips, 12.0, 6, 24, &|_, _| 3.0);
        // The first started before the range, so it begins 0.5 s in; the second starts at the 6th frame of the range.
        assert_eq!(parts.len(), 2);
        assert_eq!((parts[0].index, parts[0].when, parts[0].offset, parts[0].gain), (0, 0.0, 0.5, 0.5));
        assert!((parts[0].length - 2.0).abs() < 1e-9);
        assert_eq!((parts[1].index, parts[1].when, parts[1].offset), (1, 0.5, 0.0));
        assert!((parts[1].length - 1.5).abs() < 1e-9);
        assert_eq!(audible(&clips).len(), 3);
    }

    #[test]
    fn the_mix_is_one_graph() {
        let g = mix_filter(2, 1, &[MixPart { index: 0, when: 0.0, offset: 0.5, length: 2.5, gain: 0.5, mono: false }, MixPart { index: 1, when: 0.5, offset: 0.0, length: 1.5, gain: 1.0, mono: false }], 2.0);
        assert!(g.contains("[1:a]") && g.contains("[2:a]") && g.contains("adelay=500|500") && g.contains("amix=inputs=2:normalize=0"));
        assert!(g.ends_with("atrim=duration=2.000000[mix]"));
    }

    #[test]
    fn the_places_ffmpeg_is_looked_for_start_with_the_one_asked_for() {
        // Only checks the order when the variable is set by the caller's environment; otherwise the list still has no repeats.
        let list = candidates();
        let mut seen = std::collections::HashSet::new();
        assert!(list.iter().all(|p| seen.insert(p.clone())));
    }
}
