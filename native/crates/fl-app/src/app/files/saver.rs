//! The worker that writes: saving, sending a copy, the autosave and putting work aside, all off the window's thread. The window
//! thread only makes the copy (`snapshot.rs`, a slice a frame); everything slow happens here: the picture for the file's
//! little preview, squeezing the zip, the Save dialog, and the write itself, through a temporary name and a rename so the old
//! file is whole until the new one is. Checked with `cargo test -p fl-app saver`.

use super::disk::write_atomic;
use super::names::{default_file_name, path_key, with_frameling};
use super::recovery::{Autosaves, AutosaveMeta};
use super::snapshot::Snapshot;
use fl_doc::doc::uid;
use fl_format::history::HistorySource;
use fl_format::save::{SaveOptions, SaveReport, save_file_report};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// What the worker is to do with the copy.
pub enum Purpose {
    /// Save, or Save as. `path` is where it goes; None asks with the Save dialog.
    Save { path: Option<PathBuf>, suggested: String, start_dir: PathBuf, old_path: Option<String> },
    /// Send a copy: a new file with its own id, the drawing left alone. `avoid` is the open drawing's own file, which a copy
    /// must not replace.
    Copy { suggested: String, start_dir: PathBuf, avoid: Option<String>, doc: Value },
    /// Send a copy when the question about undo steps is still to ask: both sizes are made first, so the question can say them. The
    /// worker hands the copy back with the two files and nothing is written.
    Measure { suggested: String, start_dir: PathBuf, avoid: Option<String>, doc: Value },
    /// The copy chosen after the question: the bytes are made, so the worker only asks where and writes. `full` is the size with the
    /// steps, said after a copy that left them out.
    CopyBytes { suggested: String, start_dir: PathBuf, avoid: Option<String>, bytes: Vec<u8>, full: Option<usize> },
    /// The autosave copy, kept in the app's own folder.
    Autosave { meta: AutosaveMeta, dir: PathBuf },
    /// Work you chose not to save: the copy goes aside for a week, with a little picture.
    Keep { meta: AutosaveMeta, dir: PathBuf },
}

pub struct Job {
    pub purpose: Purpose,
    pub snap: Snapshot,
    /// Leave the undo steps out of the file.
    pub plain: bool,
    /// The app's version, for the file's manifest.
    pub app: String,
}

/// The drawing's copy, carried back from the worker (it has no words to print).
pub struct SnapBox(pub Box<Snapshot>);

impl std::fmt::Debug for SnapBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a copy of the drawing")
    }
}

/// What came of it.
#[derive(Debug)]
pub enum Outcome {
    #[allow(dead_code)]
    Saved { path: PathBuf, bytes: usize, ms: f64, copy_id: Option<String>, version: u64, note: Option<String>, made: Option<crate::app::more6::pet::made::MadePic> },
    Copied { path: PathBuf, bytes: usize, full: Option<usize> },
    /// Both sizes of a copy, with what the worker was given handed back.
    Measured { plain: Vec<u8>, full: Vec<u8>, snap: SnapBox, suggested: String, start_dir: PathBuf, avoid: Option<String> },
    #[allow(dead_code)]
    Autosaved { version: u64, bytes: usize, ms: f64 },
    Kept,
    /// The Save dialog was closed.
    Cancelled,
    Failed(String),
}

pub struct Worker {
    rx: Receiver<Outcome>,
}

impl Worker {
    pub fn start(job: Job, wake: impl Fn() + Send + 'static) -> Worker {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("save".into())
            .spawn(move || {
                let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(job))).unwrap_or_else(|_| Outcome::Failed("Something went wrong while packing up your drawing, so it wasn't saved. Please try again.".into()));
                let _ = tx.send(out);
                wake();
            })
            .expect("a thread to save on");
        Worker { rx }
    }

    pub fn poll(&self) -> Option<Outcome> {
        match self.rx.try_recv() {
            Ok(o) => Some(o),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Outcome::Failed("Saving stopped before it finished. Please try again.".into())),
        }
    }
}

/// What a person is told when the disk says no (`friendly` in `src/main/ipc.ts`).
pub fn friendly(e: &std::io::Error, doing: &str) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        PermissionDenied => format!("Frameling isn't allowed to {doing} there. Try a different folder."),
        NotFound => "Frameling couldn't find that file or folder.".to_string(),
        StorageFull => format!("There isn't enough space on that disk to {doing}."),
        ResourceBusy => "That file is in use by another program. Close it there and try again.".to_string(),
        _ => format!("Something went wrong while trying to {doing}. Try a different place?"),
    }
}

/// The time as `new Date().toISOString()` writes it.
pub fn iso_now() -> String {
    let ts = jiff::Timestamp::now();
    let z = ts.to_zoned(jiff::tz::TimeZone::UTC);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z", z.year(), z.month(), z.day(), z.hour(), z.minute(), z.second(), z.millisecond())
}

const PREVIEW_SIZES: [f64; 3] = [160.0, 128.0, 96.0];
const PREVIEW_MAX_BYTES: usize = 40_000;

/// The frames to try for a drawing's little picture, best first (`previewFrameOrder`).
pub fn preview_frame_order(length: f64, current: f64) -> Vec<f64> {
    let last = (length - 1.0).max(0.0);
    let mut out: Vec<f64> = Vec::new();
    for f in [0.0, current.floor().max(0.0).min(last), (last / 2.0).floor(), last] {
        if !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().ok()?.write_image_data(rgba).ok()?;
    Some(out)
}

/// The little picture that goes in the file (`preview.png`), for lists of drawings: the first frame that has something on it, a few
/// KB. None when one can't be made, which is never a reason not to save.
pub fn preview_png(doc: &Value, blobs: &fl_format::load::Blobs, current: f64, sizes: &[f64], max_bytes: usize) -> Option<Vec<u8>> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let (dw, dh) = (doc.get("width").and_then(Value::as_f64)?, doc.get("height").and_then(Value::as_f64)?);
        let length = doc.get("length").and_then(Value::as_f64).unwrap_or(1.0);
        let opts = fl_render::RenderOptions::default();
        let mut first: Option<Vec<u8>> = None;
        for frame in preview_frame_order(length, current) {
            for &size in sizes {
                let scale = size / 1f64.max(dw).max(dh);
                let view = fl_render::View::export(dw, dh, scale);
                let scene = fl_render::build_scene_blobs(doc, blobs, frame, &opts, &view);
                let img = fl_render::render_cpu(&scene, fl_render::CpuOptions { threads: 0, quality: false }).ok()?;
                let png = encode_png(img.width, img.height, &img.rgba)?;
                if png.len() > max_bytes {
                    continue;
                }
                let blank = img.rgba.chunks(4).all(|p| p[3] == 0);
                if !blank {
                    return Some(png);
                }
                first.get_or_insert(png);
                break;
            }
        }
        first
    }))
    .ok()
    .flatten()
}

fn pack(snap: &Snapshot, doc: &Value, app: &str, plain: bool, preview: Option<&[u8]>) -> Result<Vec<u8>, String> {
    pack_report(snap, doc, app, plain, preview, &iso_now()).map(|(b, _)| b)
}

/// When the drawing in `file` says it was first saved: its manifest's `created`. A save over a drawing's own file keeps it, so a
/// save that changes nothing writes the same file, byte for byte (the time is in the manifest and on every entry of the zip).
pub fn created_of(file: &std::path::Path) -> Option<String> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::fs::File::open(file).ok()?).ok()?;
    let mut text = String::new();
    z.by_name("manifest.json").ok()?.take(64 * 1024).read_to_string(&mut text).ok()?;
    let manifest: Value = serde_json::from_str(&text).ok()?;
    let created = manifest.get("created")?.as_str()?;
    // Only a time written the way `iso_now` writes it: anything else is replaced with a real one.
    (created.len() == 24 && created.ends_with('Z') && created.is_ascii()).then(|| created.to_string())
}

/// `pack`, and what it did with the steps.
fn pack_report(snap: &Snapshot, doc: &Value, app: &str, plain: bool, preview: Option<&[u8]>, created: &str) -> Result<(Vec<u8>, SaveReport), String> {
    let history = if plain { None } else { snap.steps.as_ref().filter(|_| fl_format::history::history_fits_file(doc)).map(|(undo, redo)| HistorySource { doc, undo, redo }) };
    let opts = SaveOptions { preview, history: history.as_ref() };
    save_file_report(doc, &snap.blobs, app, created, &opts).map_err(|e| e.message)
}

fn pick_path(title: &str, start_dir: &PathBuf, suggested: &str) -> Option<PathBuf> {
    // Test automation, like the Electron app's: with this folder named, the dialog is skipped and answers with a file in it.
    if let Some(dir) = std::env::var_os("FRAMELING_AUTOMATION_DIR") {
        let dir = PathBuf::from(dir);
        let _ = std::fs::create_dir_all(&dir);
        return Some(dir.join(default_file_name(suggested)));
    }
    let picked = crate::app::files::picker::Picker::new().set_title(title).set_directory(start_dir).set_file_name(default_file_name(suggested)).add_filter("Frameling drawings", &["frameling"]).save_file()?;
    Some(PathBuf::from(with_frameling(&picked.to_string_lossy())))
}

/// Whether a save gives the drawing a new id: Save as on a drawing that already has a file, put somewhere else.
pub fn needs_copy_id(asked_where: bool, old_path: Option<&str>, target: &str) -> bool {
    asked_where && old_path.is_some_and(|o| path_key(o) != path_key(target))
}

fn run(job: Job) -> Outcome {
    let t0 = std::time::Instant::now();
    let Job { purpose, mut snap, plain, app } = job;
    match purpose {
        Purpose::Save { path, suggested, start_dir, old_path } => {
            let asked = path.is_none();
            let target = match path {
                Some(p) => p,
                None => match pick_path("Save your drawing", &start_dir, &suggested) {
                    Some(p) => p,
                    None => return Outcome::Cancelled,
                },
            };
            // Save as on a drawing that already has a file makes a separate copy, so the copy gets its own id (and its own version
            // history). The original keeps its id. Saved as over the same file after all: that is a plain save.
            let copy_id = needs_copy_id(asked, old_path.as_deref(), &target.to_string_lossy()).then(|| uid("d"));
            if let (Some(id), Value::Object(m)) = (&copy_id, &mut snap.doc) {
                m.insert("id".into(), Value::String(id.clone()));
            }
            let preview = preview_png(&snap.doc, &snap.blobs, snap.frame, &PREVIEW_SIZES, PREVIEW_MAX_BYTES);
            // Over its own file, the drawing keeps the time it was first saved. A new file, or a copy over some other drawing, gets now.
            let own = !asked || old_path.as_deref().is_some_and(|o| path_key(o) == path_key(&target.to_string_lossy()));
            let created = own.then(|| created_of(&target)).flatten().unwrap_or_else(iso_now);
            let (bytes, report) = match pack_report(&snap, &snap.doc, &app, plain, preview.as_deref(), &created) {
                Ok(b) => b,
                Err(_) => return Outcome::Failed("Something went wrong while packing up your drawing, so it wasn't saved. Please try again.".into()),
            };
            match write_atomic(&target, &bytes) {
                Ok(()) => {
                    // The little picture for Quill's room, made here so the window never waits on it.
                    let made = crate::app::more6::pet::made::picture_of(&snap.doc, &snap.blobs, snap.frame);
                    Outcome::Saved { path: target, bytes: bytes.len(), ms: t0.elapsed().as_secs_f64() * 1000.0, copy_id, version: snap.version, note: super::words::history_note(&report), made }
                }
                Err(e) => Outcome::Failed(friendly(&e, "save")),
            }
        }
        Purpose::Copy { suggested, start_dir, avoid, doc } => {
            let Some(target) = pick_path("Send a copy of your drawing", &start_dir, &suggested) else { return Outcome::Cancelled };
            if avoid.as_deref().is_some_and(|a| path_key(a) == path_key(&target.to_string_lossy())) {
                return Outcome::Failed("That is the drawing you're working on, and a copy would replace it. Pick a different name or place for the copy.".into());
            }
            let mut doc = doc;
            if let Value::Object(m) = &mut doc {
                m.insert("id".into(), Value::String(uid("d")));
            }
            let preview = preview_png(&doc, &snap.blobs, snap.frame, &PREVIEW_SIZES, PREVIEW_MAX_BYTES);
            let bytes = match pack(&snap, &doc, &app, plain, preview.as_deref()) {
                Ok(b) => b,
                Err(_) => return Outcome::Failed("Something went wrong while packing up your drawing, so it wasn't saved. Please try again.".into()),
            };
            match write_atomic(&target, &bytes) {
                Ok(()) => Outcome::Copied { path: target, bytes: bytes.len(), full: None },
                Err(e) => Outcome::Failed(friendly(&e, "save")),
            }
        }
        Purpose::Measure { suggested, start_dir, avoid, doc } => {
            let mut doc = doc;
            if let Value::Object(m) = &mut doc {
                m.insert("id".into(), Value::String(uid("d")));
            }
            let preview = preview_png(&doc, &snap.blobs, snap.frame, &PREVIEW_SIZES, PREVIEW_MAX_BYTES);
            let made = (pack(&snap, &doc, &app, true, preview.as_deref()), pack(&snap, &doc, &app, false, preview.as_deref()));
            match made {
                (Ok(plain), Ok(full)) => Outcome::Measured { plain, full, snap: SnapBox(Box::new(snap)), suggested, start_dir, avoid },
                _ => Outcome::Failed("Something went wrong while packing up your drawing, so it wasn't saved. Please try again.".into()),
            }
        }
        Purpose::CopyBytes { suggested, start_dir, avoid, bytes, full } => {
            let Some(target) = pick_path("Send a copy of your drawing", &start_dir, &suggested) else { return Outcome::Cancelled };
            if avoid.as_deref().is_some_and(|a| path_key(a) == path_key(&target.to_string_lossy())) {
                return Outcome::Failed("That is the drawing you're working on, and a copy would replace it. Pick a different name or place for the copy.".into());
            }
            match write_atomic(&target, &bytes) {
                Ok(()) => Outcome::Copied { path: target, bytes: bytes.len(), full },
                Err(e) => Outcome::Failed(friendly(&e, "save")),
            }
        }
        Purpose::Autosave { meta, dir } => {
            let bytes = match pack(&snap, &snap.doc, &app, false, None) {
                Ok(b) => b,
                Err(e) => return Outcome::Failed(e),
            };
            match Autosaves::new(dir).write(&bytes, &meta, super::disk::now_ms()) {
                Ok(()) => Outcome::Autosaved { version: snap.version, bytes: bytes.len(), ms: t0.elapsed().as_secs_f64() * 1000.0 },
                Err(e) => Outcome::Failed(friendly(&e, "keep a copy")),
            }
        }
        Purpose::Keep { meta, dir } => {
            let preview = preview_png(&snap.doc, &snap.blobs, snap.frame, &[120.0], 150_000);
            let bytes = match pack(&snap, &snap.doc, &app, false, preview.as_deref()) {
                Ok(b) => b,
                Err(e) => return Outcome::Failed(e),
            };
            let saves = Autosaves::new(dir);
            let now = super::disk::now_ms();
            if saves.write(&bytes, &meta, now).is_err() {
                return Outcome::Failed("Frameling could not put your unsaved work aside.".into());
            }
            let thumb = preview.map(|p| format!("data:image/png;base64,{}", super::b64::encode(&p)));
            saves.keep(thumb.as_deref(), now);
            saves.clear();
            Outcome::Kept
        }
    }
}

/// Shows a file in the file manager (best effort).
pub fn show_in_folder(path: &std::path::Path) {
    #[cfg(target_os = "linux")]
    {
        let dir = path.parent().unwrap_or(path);
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::files::snapshot::{Progress, SLICE, SnapJob};
    use fl_doc::store::Store;

    fn snap_of(store: &Store, history: bool) -> Snapshot {
        let mut job = SnapJob::begin(store, history, 0);
        loop {
            if let Progress::Done(s) = job.step(store, SLICE) {
                return *s;
            }
        }
    }

    fn drawing() -> Store {
        let (doc, blobs) = crate::app::files::templates::all().iter().find(|t| t.id == "hero-sprites").unwrap().make();
        let mut s = Store::new(doc.clone());
        s.load(doc, blobs, None, None);
        s
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("fl-saver-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn wait(w: &Worker) -> Outcome {
        loop {
            if let Some(o) = w.poll() {
                return o;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn a_save_writes_the_same_bytes_fl_format_writes_and_opens_again() {
        let dir = tmp("save");
        let store = drawing();
        let snap = snap_of(&store, false);
        let target = dir.join("hero.frameling");
        let job = Job { purpose: Purpose::Save { path: Some(target.clone()), suggested: "hero".into(), start_dir: dir.clone(), old_path: None }, snap, plain: false, app: "test".into() };
        let Outcome::Saved { path, bytes, copy_id, .. } = wait(&Worker::start(job, || {})) else { panic!("did not save") };
        assert_eq!((path.as_path(), copy_id), (target.as_path(), None));
        let written = std::fs::read(&target).unwrap();
        assert_eq!(written.len(), bytes);
        // Opens again, the same drawing, with a little picture inside.
        let back = fl_format::load::load_file(&written).unwrap();
        assert_eq!(back.doc["name"], store.doc()["name"]);
        assert!(zip_has(&written, "preview.png"), "the file carries its little picture");
        // No temporary file left beside it.
        assert!(!super::super::disk::temp_name(&target).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_that_changes_nothing_leaves_the_file_as_it_was() {
        let dir = tmp("steady");
        let target = dir.join("hero.frameling");
        let save = |store: &Store, to: &PathBuf| {
            let job = Job { purpose: Purpose::Save { path: Some(to.clone()), suggested: "hero".into(), start_dir: dir.clone(), old_path: None }, snap: snap_of(store, false), plain: false, app: "test".into() };
            assert!(matches!(wait(&Worker::start(job, || {})), Outcome::Saved { .. }));
            std::fs::read(to).unwrap()
        };
        let store = drawing();
        let first = save(&store, &target);
        // Later, and nothing drawn: the same bytes, the time it was first saved included.
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(save(&store, &target) == first, "saved again in the same sitting, the file changed");
        // Opened another day and saved: still the same bytes.
        let opened = fl_format::load::load_file(&first).unwrap();
        let mut again = Store::new(opened.doc.clone());
        again.load(opened.doc, opened.blobs, None, None);
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!(save(&again, &target) == first, "opened and saved with nothing drawn, the file changed");
        // A new file has its own time.
        let other = dir.join("copy.frameling");
        save(&again, &other);
        assert_ne!(created_of(&other), created_of(&target));
        assert!(created_of(&target).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn zip_has(bytes: &[u8], name: &str) -> bool {
        // The zip's directory at the end lists every entry by name.
        bytes.windows(name.len()).any(|w| w == name.as_bytes())
    }

    #[test]
    fn a_save_that_cannot_write_says_so_and_leaves_the_old_file() {
        let dir = tmp("fail");
        let store = drawing();
        let target = dir.join("no such folder").join("x.frameling");
        let job = Job { purpose: Purpose::Save { path: Some(target.clone()), suggested: "x".into(), start_dir: dir.clone(), old_path: None }, snap: snap_of(&store, false), plain: false, app: "test".into() };
        match wait(&Worker::start(job, || {})) {
            Outcome::Failed(m) => assert!(m.contains("couldn't find"), "{m}"),
            other => panic!("{other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_autosave_and_putting_work_aside() {
        let dir = tmp("auto");
        let store = drawing();
        let meta = AutosaveMeta { name: "Hero".into(), file_path: None, doc_id: "d_hero".into() };
        let job = Job { purpose: Purpose::Autosave { meta: meta.clone(), dir: dir.clone() }, snap: snap_of(&store, false), plain: false, app: "test".into() };
        assert!(matches!(wait(&Worker::start(job, || {})), Outcome::Autosaved { .. }));
        let saves = Autosaves::new(dir.clone());
        let found = saves.read().unwrap();
        assert_eq!(found.meta, meta);
        assert!(fl_format::load::load_file(&found.bytes).is_ok());
        let job = Job { purpose: Purpose::Keep { meta, dir: dir.clone() }, snap: snap_of(&store, false), plain: false, app: "test".into() };
        assert!(matches!(wait(&Worker::start(job, || {})), Outcome::Kept));
        assert!(saves.read().is_none(), "the autosave copy is cleared once it is put aside");
        let kept = saves.list_kept(super::super::disk::now_ms());
        assert_eq!(kept.len(), 1);
        assert!(kept[0].thumb.as_deref().is_some_and(|t| t.starts_with("data:image/png;base64,")));
        let (bytes, m) = saves.read_kept("d_hero").unwrap();
        assert!(fl_format::load::load_file(&bytes).is_ok());
        assert_eq!((m.name.as_str(), m.file_path), ("Hero", None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_as_makes_a_copy_with_its_own_id_unless_it_is_the_same_file() {
        assert!(needs_copy_id(true, Some("/a/old.frameling"), "/a/copy.frameling"));
        assert!(!needs_copy_id(true, Some("/a/old.frameling"), "/a/../a/old.frameling"), "over the same file after all: a plain save");
        assert!(!needs_copy_id(true, None, "/a/new.frameling"), "a drawing with no file yet keeps its id");
        assert!(!needs_copy_id(false, Some("/a/old.frameling"), "/a/other.frameling"), "Save never changes the id");
    }

    #[test]
    fn the_preview_picks_a_frame_with_something_on_it_and_stays_small() {
        let store = drawing();
        let png = preview_png(store.doc(), &store.blobs, 0.0, &PREVIEW_SIZES, PREVIEW_MAX_BYTES).expect("a picture");
        assert!(png.len() <= PREVIEW_MAX_BYTES && png.starts_with(&[0x89, b'P', b'N', b'G']));
        assert_eq!(preview_frame_order(24.0, 5.0), vec![0.0, 5.0, 11.0, 23.0]);
        assert_eq!(preview_frame_order(1.0, 0.0), vec![0.0]);
        assert_eq!(preview_frame_order(10.0, 99.0), vec![0.0, 9.0, 4.0]);
    }

    #[test]
    fn disk_errors_are_said_in_plain_words() {
        let e = |k: std::io::ErrorKind| std::io::Error::from(k);
        assert!(friendly(&e(std::io::ErrorKind::PermissionDenied), "save").contains("isn't allowed to save there"));
        assert!(friendly(&e(std::io::ErrorKind::StorageFull), "save").contains("enough space"));
        assert!(friendly(&e(std::io::ErrorKind::Other), "save").starts_with("Something went wrong"));
        assert_eq!(iso_now().len(), 24);
    }
}
