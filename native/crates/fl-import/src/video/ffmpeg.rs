//! Reading a video's pictures with the FFmpeg on this computer (the one the export uses). The video is probed for what it holds, and the
//! pictures come out as raw RGBA at the size asked for, one stretch at a time.

use super::plan::VideoFacts;
use crate::common::{Problem, Res};
use fl_export::video::ffmpeg;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

const NEEDS_FFMPEG: &str = "Video needs FFmpeg, a free video tool. Install it from ffmpeg.org, then bring the video in again.";

fn cannot_read(name: &str) -> Problem {
    Problem(format!("Frameling couldn't read \"{name}\". It may be damaged, or in a kind of video this computer can't play. Converting it to an MP4 first usually works."))
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `00:01:05.04` as seconds.
fn clock(s: &str) -> f64 {
    let mut total = 0.0;
    for p in s.trim().split(':') {
        total = total * 60.0 + p.trim().parse::<f64>().unwrap_or(0.0);
    }
    total
}

/// What the video holds, from what FFmpeg says about it.
pub fn parse_probe(name: &str, text: &str) -> Res<VideoFacts> {
    let mut f = VideoFacts { name: name.to_string(), ..Default::default() };
    let mut has_video = false;
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("Duration:") {
            f.duration = rest.split(',').next().map(|d| if d.trim() == "N/A" { 0.0 } else { clock(d) }).unwrap_or(0.0);
        } else if l.starts_with("Stream #") && l.contains(": Video:") && !has_video && !l.contains("attached pic") {
            has_video = true;
            let after = l.split(": Video:").nth(1).unwrap_or("");
            f.codec = after.split_whitespace().next().map(|c| c.trim_end_matches(',').to_string());
            // The size is the first "1280x720" among the comma-separated parts.
            for part in after.split(',') {
                let w = part.trim().split_whitespace().next().unwrap_or("");
                if let Some((a, b)) = w.split_once('x') {
                    if let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) {
                        if a > 0 && b > 0 {
                            f.width = a;
                            f.height = b;
                            break;
                        }
                    }
                }
            }
            for part in after.split(',') {
                let p = part.trim();
                if let Some(v) = p.strip_suffix(" fps") {
                    f.fps = v.trim().parse().unwrap_or(0.0);
                }
            }
        } else if l.starts_with("Stream #") && l.contains(": Audio:") {
            f.has_sound = true;
        }
    }
    if !has_video || f.width == 0 || f.height == 0 {
        return Err(Problem(format!("There is no picture in \"{name}\": it has sound only, or something Frameling doesn't know as a video.")));
    }
    Ok(f)
}

/// Opens a video: what it holds, or why it can't be read.
pub fn probe(path: &Path) -> Res<VideoFacts> {
    let Some(ff) = ffmpeg() else { return Err(Problem::new(NEEDS_FFMPEG)) };
    let name = file_name(path);
    let out = Command::new(&ff.bin).args(["-hide_banner", "-nostdin", "-i"]).arg(path).stdin(Stdio::null()).output().map_err(|_| cannot_read(&name))?;
    // With no output file FFmpeg ends with an error; what it printed about the input is what is wanted.
    let text = String::from_utf8_lossy(&out.stderr).to_string();
    if text.contains("Invalid data found") || text.contains("No such file") || !text.contains("Input #0") {
        return Err(cannot_read(&name));
    }
    parse_probe(&name, &text)
}

/// The pictures at `start + i / rate`, `count` of them, each `w` x `h` as RGBA. Stops early (and returns what it has) when `cancel` is set.
pub fn frames(path: &Path, start: f64, length: f64, rate: f64, count: usize, w: usize, h: usize, cancel: &AtomicBool, mut progress: impl FnMut(usize)) -> Res<Vec<Vec<u8>>> {
    let Some(ff) = ffmpeg() else { return Err(Problem::new(NEEDS_FFMPEG)) };
    let name = file_name(path);
    let mut child = Command::new(&ff.bin)
        .args(["-v", "error", "-nostdin", "-ss", &format!("{start:.3}"), "-i"])
        .arg(path)
        .args(["-t", &format!("{:.3}", length + 1.0 / rate), "-an", "-sn", "-vf", &format!("fps={rate},scale={w}:{h}:flags=bilinear"), "-frames:v", &count.to_string(), "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| cannot_read(&name))?;
    let mut out = child.stdout.take().unwrap();
    let size = w * h * 4;
    let mut all = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            break;
        }
        let mut buf = vec![0u8; size];
        let mut got = 0;
        while got < size {
            match out.read(&mut buf[got..]) {
                Ok(0) | Err(_) => break,
                Ok(n) => got += n,
            }
        }
        if got < size {
            break;
        }
        all.push(buf);
        progress(all.len());
    }
    let _ = child.wait();
    Ok(all)
}

/// One picture at a moment, for the scrub bar.
pub fn frame_at(path: &Path, t: f64, w: usize, h: usize) -> Option<Vec<u8>> {
    let ff = ffmpeg()?;
    let out = Command::new(&ff.bin)
        .args(["-v", "error", "-nostdin", "-ss", &format!("{t:.3}"), "-i"])
        .arg(path)
        .args(["-an", "-sn", "-frames:v", "1", "-vf", &format!("scale={w}:{h}:flags=bilinear"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    (out.stdout.len() == w * h * 4).then_some(out.stdout)
}
