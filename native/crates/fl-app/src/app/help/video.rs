//! Plays a help clip. The clips are H.264 MP4s (today's are made with libx264), and FFmpeg is the decoder, the same FFmpeg the export
//! uses (`FRAMELING_FFMPEG`, the PATH, the usual install places). It runs as a separate program that writes the pictures as raw RGBA
//! to a pipe, paced in real time (`-re`) and looping by itself (`-stream_loop -1`), so there is no decoder inside Frameling, nothing
//! to link, and no H.264 licence in the program (the reasoning is the export's: `fl-export/src/video.rs`). A computer without FFmpeg
//! shows the clip's still picture and says so.
//!
//! One thread reads the pictures and keeps the newest one; the screen takes it when it draws. Dropping the player stops the thread
//! and FFmpeg with it. Pause stops FFmpeg and holds the picture; play starts the clip again from its beginning.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// FFmpeg is being found and started.
    Starting,
    Playing,
    Paused,
    /// No FFmpeg on this computer.
    NoFfmpeg,
    /// It started and stopped, or the file could not be read.
    Failed(String),
}

struct Shared {
    state: State,
    /// The newest picture, and how many have come (the screen draws a picture it has not seen).
    frame: Option<Vec<u8>>,
    seq: u64,
}

pub struct Player {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    file: PathBuf,
    size: (usize, usize),
    ctx: egui::Context,
    seen: u64,
}

/// The first FFmpeg that exists (not probed for encoders: decoding needs nothing special).
pub fn find_ffmpeg() -> Option<PathBuf> {
    fl_export::video::candidates().into_iter().find(|p| p.exists())
}

impl Player {
    /// Starts playing `file` (a clip) at `size` pixels. The pictures are scaled to it, so a clip a pixel off its still is not a problem.
    pub fn start(ctx: &egui::Context, file: PathBuf, size: (usize, usize)) -> Player {
        let mut p = Player { shared: Arc::new(Mutex::new(Shared { state: State::Starting, frame: None, seq: 0 })), stop: Arc::new(AtomicBool::new(false)), file, size, ctx: ctx.clone(), seen: 0 };
        p.spawn();
        p
    }

    fn spawn(&mut self) {
        self.stop = Arc::new(AtomicBool::new(false));
        {
            let mut s = self.shared.lock().unwrap();
            s.state = State::Starting;
        }
        let (shared, stop, file, size, ctx) = (self.shared.clone(), self.stop.clone(), self.file.clone(), self.size, self.ctx.clone());
        std::thread::spawn(move || run(shared, stop, file, size, ctx));
    }

    pub fn state(&self) -> State {
        self.shared.lock().unwrap().state.clone()
    }

    pub fn is_playing(&self) -> bool {
        matches!(self.state(), State::Starting | State::Playing)
    }

    /// Holds the picture on screen and stops FFmpeg.
    pub fn pause(&mut self) {
        if !self.is_playing() {
            return;
        }
        self.stop.store(true, Ordering::SeqCst);
        self.shared.lock().unwrap().state = State::Paused;
    }

    /// Plays from the start.
    pub fn play(&mut self) {
        if self.state() == State::Paused {
            self.spawn();
        }
    }

    pub fn toggle(&mut self) {
        if self.is_playing() { self.pause() } else { self.play() }
    }

    /// The newest picture if it is one the screen has not drawn yet (straight RGBA, `size` pixels).
    pub fn take_frame(&mut self) -> Option<egui::ColorImage> {
        let s = self.shared.lock().unwrap();
        if s.seq == self.seen {
            return None;
        }
        self.seen = s.seq;
        s.frame.as_ref().map(|f| egui::ColorImage::from_rgba_unmultiplied([self.size.0, self.size.1], f))
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn run(shared: Arc<Mutex<Shared>>, stop: Arc<AtomicBool>, file: PathBuf, size: (usize, usize), ctx: egui::Context) {
    let set = |s: State| {
        if !stop.load(Ordering::SeqCst) {
            shared.lock().unwrap().state = s;
        }
        ctx.request_repaint();
    };
    let Some(bin) = find_ffmpeg() else { return set(State::NoFfmpeg) };
    let (w, h) = size;
    let mut cmd = Command::new(&bin);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-re", "-stream_loop", "-1", "-i"])
        .arg(&file)
        .args(["-an", "-vf", &format!("scale={w}:{h}"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // No black console window flashing up on Windows.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child: Child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return set(State::Failed(format!("FFmpeg would not start: {e}"))),
    };
    let mut out = child.stdout.take().expect("piped");
    let mut buf = vec![0u8; w * h * 4];
    let mut got_any = false;
    while !stop.load(Ordering::SeqCst) {
        if out.read_exact(&mut buf).is_err() {
            if !got_any && !stop.load(Ordering::SeqCst) {
                set(State::Failed("The clip would not play.".to_string()));
            }
            break;
        }
        got_any = true;
        {
            let mut s = shared.lock().unwrap();
            if stop.load(Ordering::SeqCst) {
                break;
            }
            s.state = State::Playing;
            match s.frame.as_mut() {
                Some(f) => f.copy_from_slice(&buf),
                None => s.frame = Some(buf.clone()),
            }
            s.seq += 1;
        }
        ctx.request_repaint();
    }
    let _ = child.kill();
    let _ = child.wait();
    // The still stays; nothing else to say.
    std::thread::sleep(Duration::from_millis(1));
}
