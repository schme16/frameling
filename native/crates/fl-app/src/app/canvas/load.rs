//! Opening a file: the reading and unzipping happen on a worker thread, so the window keeps turning while a big file comes in
//! (Barro's lesson 1). The command line gives a path; the Open dialog gives one too.

use fl_format::load::Loaded;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};

/// What a worker finished with.
pub enum Opened {
    /// The file, read and repaired.
    File { path: PathBuf, loaded: Box<Loaded>, ms: f64 },
    /// It would not open: the path and what to tell the person, in plain words.
    Failed { path: PathBuf, message: String },
    /// The Open dialog was closed without picking anything.
    Cancelled,
}

/// A worker reading a file (or showing the Open dialog and then reading what is picked).
pub struct Opening {
    rx: Receiver<Opened>,
    /// The file being read, once there is one (the dialog has no file yet).
    pub path: Option<PathBuf>,
}

impl Opening {
    /// Reads `path` on a worker. `wake` is called when it finishes, so the window draws a frame to take the result.
    pub fn file(path: PathBuf, wake: impl Fn() + Send + 'static) -> Opening {
        let (tx, rx) = channel();
        let shown = path.clone();
        std::thread::Builder::new()
            .name("open file".into())
            .spawn(move || {
                let _ = tx.send(read(path));
                wake();
            })
            .expect("a thread to open the file");
        Opening { rx, path: Some(shown) }
    }

    /// Shows the Open dialog on a worker, then reads what is picked.
    pub fn dialog(start_in: Option<PathBuf>, wake: impl Fn() + Send + 'static) -> Opening {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("open dialog".into())
            .spawn(move || {
                let mut d = crate::app::files::picker::Picker::new().set_title("Open a drawing").add_filter("Frameling drawings", &["frameling"]).add_filter("All files", &["*"]);
                if let Some(dir) = start_in {
                    d = d.set_directory(dir);
                }
                let _ = tx.send(match d.pick_file() {
                    Some(path) => read(path),
                    None => Opened::Cancelled,
                });
                wake();
            })
            .expect("a thread for the Open dialog");
        Opening { rx, path: None }
    }

    /// The result, once it is there.
    pub fn poll(&self) -> Option<Opened> {
        match self.rx.try_recv() {
            Ok(o) => Some(o),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Opened::Cancelled),
        }
    }
}

fn read(path: PathBuf) -> Opened {
    let t0 = std::time::Instant::now();
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => return Opened::Failed { message: format!("Frameling could not read that file ({e})."), path },
    };
    match fl_format::load::load_file_packed(&bytes) {
        Ok(loaded) => Opened::File { path, loaded: Box::new(loaded), ms: t0.elapsed().as_secs_f64() * 1000.0 },
        Err(problem) => Opened::Failed { message: problem.to_string(), path },
    }
}
