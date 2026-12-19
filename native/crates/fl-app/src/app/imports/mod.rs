//! Bringing work in from elsewhere (phase 7, `src/import/`, `src/aseprite/`, `src/pixel/import/`): Aseprite files, layered Photoshop
//! files, pictures and sprite sheets, a folder or zip of pictures as frames, and a video to trace over. The reading and the mapping to a
//! drawing are `fl-import`, held to today's through the goldens in `native/goldens/import`; this folder is the commands, the windows, the
//! drop, and what each one does to the drawing (a new drawing, or one undo step on the open one).
//!
//! - `mod.rs`: the commands, the workers that read a file off the window's thread, and what lands.
//! - `windows.rs`: the video window, the picture window and "What came in".

mod windows;

use crate::app::ask::{Action, Kind as AskKind, ToastOpts};
use crate::app::files::ctl::{After, Files, HostAction};
use crate::app::shell::commands::Handler;
use crate::app::shell::Shell;
use fl_doc::choices::Choices;
use fl_doc::draft::Draft;
use fl_doc::store::{Store, UiPatch};
use fl_format::blobs::Blobs;
use fl_format::load::Loaded;
use fl_import::aseprite::{self, Target, TargetTileset};
use fl_import::common::Problem;
use fl_import::layered::build::{count_nodes, count_text, layered_pieces};
use fl_import::layered::read::{is_layered_name, read_layered_here};
use fl_import::picture::{decode_picture, picture_ext};
use fl_import::pieces::{VectorLayerIn, vector_pieces};
use fl_import::craft::vectorcraft::{VectorcraftFile, read_vectorcraft};
use fl_import::svg::convert::{SvgImport, import_svg, svg_text_of};
use fl_import::pieces::{STILL_LENGTH, Stage as Page, add_pieces, centre_on, doc_from_pieces};
use fl_import::reference::{NewPicture, add_reference_layer, jpeg_of, make_reference_layer, name_from_file};
use fl_import::sequence::{DecodedPicture, NamedBytes, SequenceTiming, decode_all, is_sequence_picture, plan_sequence, read_zip_pictures, sequence_report, sequence_sprite};
use fl_import::sprite::{BuildOptions, Sprite, sprite_doc, sprite_into};
use fl_import::video::{self, VideoAs, VideoFacts, VideoRequest};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use windows::{PictureWin, SequenceWin, VideoWin};

pub use windows::Report;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cmd {
    OpenAseprite,
    AddAseprite,
    PaletteAseprite,
    Layered,
    Photocraft,
    /// A layered file opened by name: always a drawing of its own.
    OpenLayered,
    Svg,
    OpenSvg,
    Vectorcraft,
    OpenVectorcraft,
    /// Pictures to trace or copy from, put behind the drawing.
    Reference,
    /// A picture for this frame on, on the active reference layer.
    PictureHere,
    Video,
    OpenPicture,
    AddPicture,
    SequenceFiles,
    SequenceFolder,
}

#[derive(Default)]
struct Shared {
    cmds: RefCell<Vec<Cmd>>,
    reports: RefCell<Vec<Report>>,
}

/// What a worker found: a drawing to open, or pieces to add to the open one.
enum Done {
    /// A whole new drawing.
    Open { doc: Value, blobs: Blobs, report: Report },
    /// Aseprite pieces for the open drawing, fitted to it.
    AddAse { pieces: Box<aseprite::Pieces>, name: String, report: Report },
    /// Layers of a layered file, centred on the open drawing.
    AddLayers { pieces: Box<fl_import::pieces::Pieces>, label: String, report: Report },
    /// Only the colours of an Aseprite file.
    Palette { palette: Value, label: String, report: Report },
    /// A layered file that was read; where it goes is asked next.
    Layered { file: Box<fl_import::layered::LayeredFile>, name: String },
    /// Reference pictures read from files, with what could not be.
    References { pics: Vec<NewPicture>, problems: Vec<String> },
    /// A VectorCraft file that was read; where it goes is asked next.
    Craft { file: Box<VectorcraftFile>, name: String },
    /// An SVG that was read; where it goes is asked next.
    Svg { svg: Box<SvgImport>, name: String },
    /// A file for the picture window to be opened on.
    Picture { name: String, picture: Box<fl_import::picture::Picture>, into: bool, companion: Option<fl_import::sprite::SheetData> },
    /// The pictures of a folder or zip, read; the window comes next.
    SequenceRead { name: String, decoded: Vec<DecodedPicture>, unreadable: Vec<(String, String)>, plan: fl_import::sequence::SequencePlan },
    /// A sequence of pictures as a sprite, to open or add.
    Sprite { sprite: Box<Sprite>, name: String, extra: Vec<String>, report_left: Vec<String>, headline_frames: usize },
    /// A video that was probed, for its window.
    Video { path: PathBuf, facts: VideoFacts },
    Failed(String),
}

/// Something asked of a person that has to be answered before the work goes on.
enum Then {
    /// A layered file's where: add to the drawing, or a new one.
    Layered { file: Box<fl_import::layered::LayeredFile>, name: String },
    /// A VectorCraft file's where.
    Craft { file: Box<VectorcraftFile>, name: String, several_asked: bool },
    /// An SVG's where.
    Svg { svg: Box<SvgImport>, name: String },
    /// An Aseprite file dropped on the window: open or add.
    AseDrop { paths: Vec<PathBuf> },
    /// A sequence: where it goes.
    Sequence { sprite: Box<Sprite>, name: String, left: Vec<String>, info: Vec<String>, frames: usize },
    /// A video as pixel frames: where they go.
    VideoPixels { sprite: Box<Sprite>, name: String, req: VideoRequest, size: (usize, usize), left: Vec<String>, notes: Vec<String> },
}

enum Stage {
    Idle,
    /// The file dialog is open (on its own thread, so the window still turns).
    Picking { rx: Receiver<Vec<PathBuf>>, cmd: Cmd },
    /// A worker is reading.
    Working { rx: Receiver<Done>, label: String, cmd: Cmd, progress: Arc<Mutex<(usize, usize)>> },
    /// A question about where it goes is showing; the answer comes through `answer`.
    Asking { answer: Rc<RefCell<Option<String>>>, then: Box<Then> },
    Video(Box<VideoWin>),
    Picture(Box<PictureWin>),
    /// The pictures of a folder or zip, with what to choose before they become frames.
    Sequence(Box<SequenceWin>),
    /// A video is being read for pixel frames or a reference layer.
    Reading { rx: Receiver<VideoDone>, progress: Arc<Mutex<(usize, usize)>>, cancel: Arc<AtomicBool>, win: Box<VideoWin>, req: VideoRequest },
}

/// The pictures out of a video.
pub struct VideoDone {
    frames: Result<Vec<Vec<u8>>, Problem>,
    size: (usize, usize),
}

pub struct Imports {
    shared: Rc<Shared>,
    store: Rc<RefCell<Store>>,
    choices: Choices,
    ctx: egui::Context,
    stage: Stage,
    report: Option<Report>,
    /// The commands waiting for the person to answer a file chooser, and where the choice was made from.
    start_dir: Option<PathBuf>,
}

fn is_svg_name(l: &str) -> bool {
    l.ends_with(".svg") || l.ends_with(".svgz")
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn stem_of(p: &Path) -> String {
    p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// Whether there is anything drawn yet: a blank page has nothing to add to.
fn has_drawing(doc: &Value) -> bool {
    doc.get("drawings").and_then(Value::as_object).is_some_and(|d| {
        d.values().any(|v| {
        let v = fl_format::packed::resolve(v);
        let v = &*v;
        match v["kind"].as_str() {
            Some("pixel") => v["width"].as_f64().unwrap_or(0.0) > 0.0 && v["height"].as_f64().unwrap_or(0.0) > 0.0,
            Some("vector") => v["shapes"].as_array().is_some_and(|s| !s.is_empty()),
            Some("tilemap") => v["cells"].as_array().is_some_and(|c| c.iter().any(|x| x.as_f64().unwrap_or(0.0) != 0.0)),
            _ => false,
        }
        })
    })
}

impl Imports {
    pub fn new(ctx: &egui::Context, store: Rc<RefCell<Store>>, choices: Choices) -> Imports {
        Imports { shared: Rc::new(Shared::default()), store, choices, ctx: ctx.clone(), stage: Stage::Idle, report: None, start_dir: None }
    }

    /// The File menu's lines for bringing things in, with today's ids. The ones this version can't do yet stay greyed.
    pub fn register(&self, shell: &mut Shell) {
        for (id, cmd) in [
            ("file.openAseprite", Cmd::OpenAseprite),
            ("file.importAseprite", Cmd::AddAseprite),
            ("palette.fromAseprite", Cmd::PaletteAseprite),
            ("file.importLayered", Cmd::Layered),
            ("file.importPhotocraft", Cmd::Photocraft),
            ("file.importSvg", Cmd::Svg),
            ("file.importVectorcraft", Cmd::Vectorcraft),
            ("file.importReference", Cmd::Reference),
            ("file.importVideo", Cmd::Video),
            ("file.openPicture", Cmd::OpenPicture),
            ("file.importPicture", Cmd::AddPicture),
            ("file.importSequenceFiles", Cmd::SequenceFiles),
            ("file.importSequenceFolder", Cmd::SequenceFolder),
        ] {
            let shared = self.shared.clone();
            shell.commands.register(id, Handler::new(move || shared.cmds.borrow_mut().push(cmd)));
        }
        // Another picture from this frame on, for the active reference layer.
        let (shared, store) = (self.shared.clone(), self.store.clone());
        shell.commands.register(
            "reference.pictureFromHere",
            Handler::new(move || shared.cmds.borrow_mut().push(Cmd::PictureHere)).enabled(move || store.try_borrow().map(|s| fl_doc::doc::find_layer(s.doc(), s.ui().active_layer_id.as_deref()).is_some_and(|l| l.get("picture").is_some_and(|p| !p.is_null()))).unwrap_or(true)),
        );
    }

    /// Whether a file's ending is one of ours (so File > Open and a double-click hand it over).
    pub fn handles(path: &Path) -> bool {
        let p = path.to_string_lossy();
        let l = p.to_lowercase();
        l.ends_with(".aseprite") || l.ends_with(".ase") || is_layered_name(&p) || video::is_video_name(&p) || picture_ext(&p) || is_svg_name(&l) || l.ends_with(".vectorcraft")
    }

    /// A file handed over by name (File > Open, Open recent, a double-click, the command line): it opens as a new drawing.
    pub fn open_path(&mut self, path: PathBuf) {
        let l = path.to_string_lossy().to_lowercase();
        if l.ends_with(".aseprite") || l.ends_with(".ase") {
            self.read_file(Cmd::OpenAseprite, path);
        } else if is_layered_name(&l) {
            self.read_file(Cmd::OpenLayered, path);
        } else if is_svg_name(&l) {
            self.read_file(Cmd::OpenSvg, path);
        } else if l.ends_with(".vectorcraft") {
            self.read_file(Cmd::OpenVectorcraft, path);
        } else if video::is_video_name(&l) {
            self.read_file(Cmd::Video, path);
        } else if picture_ext(&l) {
            self.read_file(Cmd::OpenPicture, path);
        }
    }

    /// Files dropped on the window. Returns false when none is ours.
    pub fn drop_files(&mut self, paths: &[PathBuf]) -> bool {
        let ours: Vec<PathBuf> = paths.iter().filter(|p| Self::handles(p)).cloned().collect();
        if ours.is_empty() || !matches!(self.stage, Stage::Idle) {
            return !ours.is_empty();
        }
        let ase: Vec<PathBuf> = ours.iter().filter(|p| matches!(p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref(), Some("aseprite" | "ase"))).cloned().collect();
        if !ase.is_empty() {
            // Open or add, as remembered.
            let answer = Rc::new(RefCell::new(None));
            let a = answer.clone();
            if self.choices.choose("aseprite.drop", move |v| *a.borrow_mut() = Some(v)).is_ok() {
                self.stage = Stage::Asking { answer, then: Box::new(Then::AseDrop { paths: ase }) };
                self.ctx.request_repaint();
                return true;
            }
        }
        // The rest, one at a time: only the first can open as the drawing.
        let first = ours[0].clone();
        if picture_ext(&first.to_string_lossy()) && ours.len() > 1 && ours.iter().all(|p| picture_ext(&p.to_string_lossy())) {
            self.read_sequence(ours.iter().map(|p| p.to_string_lossy().into_owned()).collect());
        } else {
            self.open_path(first);
        }
        true
    }

    // ------------------------------------------------------------ the commands

    fn pick(&mut self, cmd: Cmd) {
        let (title, filters): (&str, Vec<(&str, Vec<&str>)>) = match cmd {
            Cmd::OpenAseprite => ("Open an Aseprite file", vec![("Aseprite files", vec!["aseprite", "ase"])]),
            Cmd::AddAseprite => ("Add an Aseprite file to this drawing", vec![("Aseprite files", vec!["aseprite", "ase"])]),
            Cmd::PaletteAseprite => ("Use the palette from an Aseprite file", vec![("Aseprite files", vec!["aseprite", "ase"])]),
            Cmd::Layered | Cmd::OpenLayered => ("Bring in a layered file", vec![("Layered files", vec!["psd", "ora", "pcraft", "photocraft"])]),
            Cmd::Photocraft => ("Bring in a Photocraft file", vec![("Photocraft files", vec!["pcraft", "photocraft"])]),
            Cmd::Reference => ("Pick the reference pictures", vec![("JPG and PNG pictures", vec!["jpg", "jpeg", "png"])]),
            Cmd::PictureHere => ("Pick the picture for this frame", vec![("JPG and PNG pictures", vec!["jpg", "jpeg", "png"])]),
            Cmd::Vectorcraft | Cmd::OpenVectorcraft => ("Bring in a VectorCraft file", vec![("VectorCraft files", vec!["vectorcraft"])]),
            Cmd::Svg | Cmd::OpenSvg => ("Bring in an SVG", vec![("SVG files", vec!["svg", "svgz"])]),
            Cmd::Video => ("Open a video to trace over", vec![("Videos", vec!["mp4", "m4v", "mov", "webm", "mkv"])]),
            Cmd::OpenPicture | Cmd::AddPicture => ("Pick a picture or sprite sheet", vec![("Pictures", vec!["png", "apng", "gif", "webp", "jpg", "jpeg", "bmp"])]),
            Cmd::SequenceFiles => ("Pick the pictures (or a zip of them)", vec![("Pictures or a zip", vec!["png", "jpg", "jpeg", "webp", "bmp", "gif", "zip"])]),
            Cmd::SequenceFolder => ("Pick a folder of pictures", vec![]),
        };
        let (tx, rx) = channel();
        let (start, ctx) = (self.start_dir.clone(), self.ctx.clone());
        let (title, folder, multi) = (title.to_string(), cmd == Cmd::SequenceFolder, cmd == Cmd::SequenceFiles || cmd == Cmd::Reference);
        let filters: Vec<(String, Vec<String>)> = filters.into_iter().map(|(n, e)| (n.to_string(), e.into_iter().map(String::from).collect())).collect();
        std::thread::spawn(move || {
            let mut d = crate::app::files::picker::Picker::new().set_title(&title);
            for (n, e) in &filters {
                d = d.add_filter(n, e);
            }
            if let Some(s) = start {
                d = d.set_directory(s);
            }
            let got = if folder { d.pick_folder().into_iter().collect() } else if multi { d.pick_files().unwrap_or_default() } else { d.pick_file().into_iter().collect() };
            let _ = tx.send(got);
            ctx.request_repaint();
        });
        self.stage = Stage::Picking { rx, cmd };
    }

    fn spawn(&mut self, cmd: Cmd, label: &str, work: impl FnOnce(Sender<Done>, Arc<Mutex<(usize, usize)>>) + Send + 'static) {
        let (tx, rx) = channel();
        let progress = Arc::new(Mutex::new((0, 0)));
        let (p2, ctx) = (progress.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            work(tx, p2);
            ctx.request_repaint();
        });
        self.stage = Stage::Working { rx, label: label.to_string(), cmd, progress };
    }

    /// What the open drawing is, for fitting an add to it.
    fn target(&self) -> (Target, Value) {
        let st = self.store.borrow();
        let d = st.doc();
        let ts = d.get("tileset").filter(|t| !t.is_null()).map(|t| TargetTileset {
            tile_width: t["tileWidth"].as_u64().unwrap_or(0) as usize,
            tile_height: t["tileHeight"].as_u64().unwrap_or(0) as usize,
            next_key: t["nextKey"].as_i64().unwrap_or(1),
            grid_x: t["gridX"].as_i64().unwrap_or(0) as i32,
            grid_y: t["gridY"].as_i64().unwrap_or(0) as i32,
        });
        (Target { width: d["width"].as_f64().unwrap_or(1.0), height: d["height"].as_f64().unwrap_or(1.0), fps: d["fps"].as_f64(), tileset: ts }, d.clone())
    }

    fn read_file(&mut self, cmd: Cmd, path: PathBuf) {
        let name = name_of(&path);
        match cmd {
            Cmd::OpenAseprite | Cmd::AddAseprite | Cmd::PaletteAseprite => {
                let (target, _) = self.target();
                let label = format!("Reading \"{name}\"...");
                self.spawn(cmd, &label, move |tx, _| {
                    let _ = tx.send(read_aseprite(cmd, &path, target));
                });
            }
            Cmd::Layered | Cmd::OpenLayered | Cmd::Photocraft => {
                let label = format!("Reading \"{name}\"...");
                self.spawn(cmd, &label, move |tx, _| {
                    let _ = tx.send(match std::fs::read(&path).map_err(|_| Problem::new("Frameling couldn't read that file.")).and_then(|b| read_layered_here(&b, &path.to_string_lossy())) {
                        Ok(file) => Done::Layered { file: Box::new(file), name: stem_of(&path) },
                        Err(e) => Done::Failed(e.0),
                    });
                });
            }
            Cmd::Vectorcraft | Cmd::OpenVectorcraft => {
                let label = format!("Reading \"{name}\"...");
                self.spawn(cmd, &label, move |tx, _| {
                    let stem = stem_of(&path);
                    let read = std::fs::read(&path).map_err(|_| Problem::new("Frameling couldn't read that file.")).and_then(|b| read_vectorcraft(&b));
                    let _ = tx.send(match read {
                        Ok(f) if !f.boards.iter().any(|b| b.layers.iter().any(|l| !l.shapes.is_empty())) => Done::Failed(format!("There is nothing drawn in \"{name}\" that Frameling can bring in.{}", f.left.first().map(|l| format!(" {l}")).unwrap_or_default())),
                        Ok(f) => {
                            let title = f.title.trim().to_string();
                            Done::Craft { name: if !title.is_empty() { title } else if !stem.is_empty() { stem } else { "Drawing".into() }, file: Box::new(f) }
                        }
                        Err(e) => Done::Failed(e.0),
                    });
                });
            }
            Cmd::Svg | Cmd::OpenSvg => {
                let label = format!("Reading \"{name}\"...");
                self.spawn(cmd, &label, move |tx, _| {
                    let stem = stem_of(&path);
                    let read = std::fs::read(&path).map_err(|_| Problem::new("Frameling couldn't read that file.")).and_then(|b| svg_text_of(&b)).and_then(|t| import_svg(&t, if stem.is_empty() { "Drawing" } else { &stem }));
                    let _ = tx.send(match read {
                        Ok(svg) if svg.counts.shapes == 0 => Done::Failed(format!("There is nothing drawn in \"{name}\" that Frameling can bring in.{}", svg.left.first().map(|l| format!(" {l}")).unwrap_or_default())),
                        Ok(svg) => Done::Svg { svg: Box::new(svg), name: if stem.is_empty() { "Drawing".into() } else { stem } },
                        Err(e) => Done::Failed(e.0),
                    });
                });
            }
            Cmd::Video => {
                let label = format!("Reading \"{name}\"...");
                self.spawn(cmd, &label, move |tx, _| {
                    let _ = tx.send(match video::ffmpeg::probe(&path) {
                        Ok(facts) if facts.duration > 0.0 => Done::Video { path, facts },
                        Ok(_) => Done::Failed(format!("\"{name}\" has no length Frameling can read, so there is nothing to bring in.")),
                        Err(e) => Done::Failed(e.0),
                    });
                });
            }
            Cmd::OpenPicture | Cmd::AddPicture => {
                let label = format!("Reading \"{name}\"...");
                let into = cmd == Cmd::AddPicture;
                self.spawn(cmd, &label, move |tx, _| {
                    let _ = tx.send(match std::fs::read(&path).map_err(|_| Problem::new("Frameling couldn't read that file.")).and_then(|b| decode_picture(&b)) {
                        Ok(p) => {
                            // A sheet's data file sitting next to it (slime-sheet.png and slime-sheet.json) comes along.
                            let companion = std::fs::read_to_string(path.with_extension("json")).ok().and_then(|t| fl_import::sprite::read_sheet_json(&t));
                            Done::Picture { name: stem_of(&path), picture: Box::new(p), into, companion }
                        }
                        Err(e) => Done::Failed(e.0),
                    });
                });
            }
            Cmd::SequenceFiles | Cmd::SequenceFolder => self.read_sequence(vec![path.to_string_lossy().into_owned()]),
            Cmd::Reference => self.read_references(vec![path]),
            Cmd::PictureHere => self.read_references_as(Cmd::PictureHere, vec![path]),
        }
    }

    /// JPG and PNG pictures to put behind the drawing, each as a layer of its own.
    fn read_references(&mut self, paths: Vec<PathBuf>) {
        self.read_references_as(Cmd::Reference, paths)
    }

    fn read_references_as(&mut self, cmd: Cmd, paths: Vec<PathBuf>) {
        let label = if paths.len() == 1 { format!("Reading \"{}\"...", name_of(&paths[0])) } else { "Reading the pictures...".to_string() };
        self.spawn(cmd, &label, move |tx, _| {
            let (mut pics, mut problems) = (Vec::new(), Vec::new());
            for p in &paths {
                let name = name_of(p);
                match std::fs::read(p).map_err(|_| format!("Frameling couldn't read \"{name}\".")).and_then(|b| fl_import::reference::reference_picture(b, &name)) {
                    Ok(pic) => pics.push(pic),
                    Err(e) => problems.push(e),
                }
            }
            let _ = tx.send(Done::References { pics, problems });
        });
    }

    /// A folder, a zip, or several pictures, as the frames of one animation.
    fn read_sequence(&mut self, paths: Vec<String>) {
        let fps = self.store.borrow().doc()["fps"].as_f64().unwrap_or(12.0);
        self.spawn(Cmd::SequenceFiles, "Reading the pictures...", move |tx, progress| {
            let mut files: Vec<NamedBytes> = Vec::new();
            let mut others: Vec<String> = Vec::new();
            let mut name = "Pictures".to_string();
            for p in &paths {
                let path = Path::new(p);
                if path.is_dir() {
                    name = name_of(path);
                    let mut list: Vec<PathBuf> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
                    list.sort();
                    for f in list {
                        let n = name_of(&f);
                        if is_sequence_picture(&n) {
                            if let Ok(b) = std::fs::read(&f) {
                                files.push(NamedBytes { path: n, bytes: b });
                            }
                        } else if !fl_import::sequence::is_junk(&n) {
                            others.push(n);
                        }
                    }
                } else if p.to_lowercase().ends_with(".zip") {
                    name = stem_of(path);
                    match std::fs::read(path).map_err(|_| Problem::new("Frameling couldn't read that zip.")).and_then(|b| read_zip_pictures(&b)) {
                        Ok((pics, o)) => {
                            files.extend(pics);
                            others.extend(o);
                        }
                        Err(e) => return drop(tx.send(Done::Failed(e.0))),
                    }
                } else if let Ok(b) = std::fs::read(path) {
                    if paths.len() == 1 {
                        name = stem_of(path);
                    }
                    files.push(NamedBytes { path: name_of(path), bytes: b });
                }
            }
            let mut names: Vec<String> = files.iter().map(|f| f.path.clone()).collect();
            names.extend(others);
            let plan = plan_sequence(&names);
            let ordered: Vec<NamedBytes> = plan.pictures.iter().filter_map(|n| files.iter().find(|f| &f.path == n).cloned()).collect();
            if ordered.is_empty() {
                return drop(tx.send(Done::Failed("There are no pictures there that Frameling can bring in.".into())));
            }
            let decoded = decode_all(&ordered, |d, t| *progress.lock().unwrap() = (d, t));
            if decoded.pictures.is_empty() {
                return drop(tx.send(Done::Failed("None of those pictures could be read. They may be damaged, or not pictures.".into())));
            }
            let _ = fps;
            let _ = tx.send(Done::SequenceRead { name, decoded: decoded.pictures, unreadable: decoded.unreadable, plan });
        });
    }

    // ------------------------------------------------------------ every frame

    /// Runs what was asked, shows the windows and lands what the workers found. Returns what the window itself has to do.
    pub fn show(&mut self, ctx: &egui::Context, shell: &mut Shell, files: &mut Files) -> Vec<HostAction> {
        let mut acts = Vec::new();
        let cmds: Vec<Cmd> = std::mem::take(&mut *self.shared.cmds.borrow_mut());
        for c in cmds {
            if matches!(self.stage, Stage::Idle) {
                self.pick(c);
            }
        }
        for r in std::mem::take(&mut *self.shared.reports.borrow_mut()) {
            self.report = Some(r);
        }
        match std::mem::replace(&mut self.stage, Stage::Idle) {
            Stage::Idle => {}
            Stage::Picking { rx, cmd } => match rx.try_recv() {
                Ok(paths) => {
                    if let Some(first) = paths.first() {
                        self.start_dir = first.parent().map(PathBuf::from);
                        if cmd == Cmd::SequenceFiles || cmd == Cmd::SequenceFolder {
                            self.read_sequence(paths.iter().map(|p| p.to_string_lossy().into_owned()).collect());
                        } else if cmd == Cmd::Reference {
                            self.read_references(paths);
                        } else {
                            self.read_file(cmd, first.clone());
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.stage = Stage::Picking { rx, cmd },
                Err(_) => {}
            },
            Stage::Working { rx, label, cmd, progress } => match rx.try_recv() {
                Ok(done) => self.landed(done, cmd, shell, files, &mut acts),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    let (d, t) = *progress.lock().unwrap();
                    let text = if t > 1 { format!("{label} {} of {t}", d.min(t)) } else { label.clone() };
                    windows::busy(ctx, shell, &text);
                    ctx.request_repaint_after(std::time::Duration::from_millis(60));
                    self.stage = Stage::Working { rx, label, cmd, progress };
                }
                Err(_) => {}
            },
            Stage::Asking { answer, then } => {
                let a = answer.borrow_mut().take();
                match a {
                    Some(v) => self.answered(*then, &v, shell, files, &mut acts),
                    None => {
                        self.stage = Stage::Asking { answer, then };
                    }
                }
            }
            Stage::Video(mut w) => {
                let out = windows::video_window(ctx, shell, &mut w);
                match out {
                    windows::VideoOut::Open => self.stage = Stage::Video(w),
                    windows::VideoOut::Close => {}
                    windows::VideoOut::Go(req) => self.start_video(w, req),
                }
            }
            Stage::Picture(mut w) => match windows::picture_window(ctx, shell, &mut w) {
                windows::PictureOut::Open => self.stage = Stage::Picture(w),
                windows::PictureOut::Close => {}
                windows::PictureOut::Go => self.finish_picture(*w, shell, files, &mut acts),
            },
            Stage::Sequence(mut w) => match windows::sequence_window(ctx, shell, &mut w) {
                windows::SequenceOut::Open => self.stage = Stage::Sequence(w),
                windows::SequenceOut::Close => {}
                windows::SequenceOut::Go => {
                    let pics: Vec<DecodedPicture> = w.picked().into_iter().map(|p| DecodedPicture { path: p.path.clone(), width: p.width, height: p.height, pixels: p.pixels.clone() }).collect();
                    match sequence_sprite(&pics, w.timing()) {
                        Err(e) => self.fail(shell, &e.0),
                        Ok(sprite) => {
                            let paths = fl_import::sequence::pictures_of(&w.plan, w.run.as_deref());
                            let mut plan = w.plan.clone();
                            plan.pictures = paths.clone();
                            if w.run.is_some() {
                                plan.gaps = fl_import::sequence::gaps_in(&paths);
                            }
                            let unreadable: Vec<(String, String)> = w.unreadable.iter().filter(|u| paths.contains(&u.0)).cloned().collect();
                            let size = (sprite.width, sprite.height);
                            let rep = sequence_report(&w.name, false, sprite.frames.len(), size, &plan, &unreadable, &sprite.notes.clone());
                            let frames = sprite.frames.len();
                            self.landed(Done::Sprite { sprite: Box::new(sprite), name: w.name.clone(), extra: rep.info, report_left: rep.left, headline_frames: frames }, Cmd::SequenceFiles, shell, files, &mut acts);
                        }
                    }
                }
            },
            Stage::Reading { rx, progress, cancel, mut win, req } => match rx.try_recv() {
                Ok(done) => self.video_read(done, win, req, shell, files, &mut acts),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    let (d, t) = *progress.lock().unwrap();
                    if windows::reading(ctx, shell, &mut win, d, t) {
                        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    ctx.request_repaint_after(std::time::Duration::from_millis(60));
                    self.stage = Stage::Reading { rx, progress, cancel, win, req };
                }
                Err(_) => {}
            },
        }
        if let Some(r) = self.report.clone() {
            if !windows::report_window(ctx, shell, &r) {
                self.report = None;
            }
        }
        acts
    }

    // ------------------------------------------------------------ what landed

    fn say(&mut self, shell: &mut Shell, r: Report) {
        let shared = self.shared.clone();
        let rr = r.clone();
        let (msg, kind, action, ms) = if !r.left.is_empty() {
            (format!("{} {} couldn't be brought in.", r.headline, plural(r.left.len(), "thing")), AskKind::Warn, Some(Action::new("See what was left out", move || shared.reports.borrow_mut().push(rr.clone()))), 14000)
        } else if !r.info.is_empty() {
            (r.headline.clone(), AskKind::Success, Some(Action::new("Good to know", move || shared.reports.borrow_mut().push(rr.clone()))), 9000)
        } else {
            (r.headline.clone(), AskKind::Success, None, 6000)
        };
        shell.asks.toast(&msg, ToastOpts { kind: Some(kind), action, duration_ms: Some(ms), ..Default::default() });
    }

    fn fail(&mut self, shell: &mut Shell, msg: &str) {
        shell.asks.toast(msg, ToastOpts { kind: Some(AskKind::Error), duration_ms: Some(10_000), ..Default::default() });
    }

    /// A new drawing with no file yet, so Save asks where to put it. Asks about unsaved work first.
    fn open_new(&mut self, doc: Value, blobs: Blobs, files: &mut Files, shell: &mut Shell, acts: &mut Vec<HostAction>) {
        let loaded = Loaded { doc, manifest: json!({}), warnings: Vec::new(), blobs, history: None };
        files.guard(After::Load { path: None, loaded: Box::new(loaded), dirty: true, recent: false, hint: None }, shell, acts);
    }

    /// A picture from the playhead on, on the active reference layer (`pickPictureForFrame`).
    fn picture_here(&mut self, shell: &mut Shell, pic: NewPicture) {
        let (layer, frame) = {
            let st = self.store.borrow();
            (fl_doc::doc::find_layer(st.doc(), st.ui().active_layer_id.as_deref()).filter(|l| l.get("picture").is_some_and(|p| !p.is_null())).map(|l| fl_doc::jv::s_or_empty(l, "id").to_string()), st.ui().frame)
        };
        let Some(layer) = layer else {
            return self.say(shell, Report { headline: "Pick a reference layer first, then choose a picture for this frame.".into(), left: Vec::new(), info: Vec::new() });
        };
        let id = fl_doc::doc::uid("p");
        let key = format!("pictures/{id}.{}", if pic.mime == "image/png" { "png" } else { "jpg" });
        let entry = serde_json::json!({"id": id, "name": pic.name, "data": {"$blob": key}, "mime": pic.mime, "width": pic.width, "height": pic.height});
        self.store.borrow_mut().blobs.insert(key, pic.jpeg);
        let mut st = self.store.borrow_mut();
        let mut ops = fl_doc::tl::ops::Ops::new(&mut st, fl_doc::tl::ops::Behave::from_choices(&self.choices));
        ops.show_picture_from(&layer, frame, entry, true);
        drop(st);
        self.say(shell, Report { headline: format!("That picture shows from frame {} on.", frame as i64 + 1), left: Vec::new(), info: Vec::new() });
    }

    fn put_blobs(&mut self, b: &Blobs) {
        let mut st = self.store.borrow_mut();
        for (k, v) in b.iter() {
            st.blobs.insert(k.clone(), v.clone());
        }
    }

    fn landed(&mut self, done: Done, cmd: Cmd, shell: &mut Shell, files: &mut Files, acts: &mut Vec<HostAction>) {
        match done {
            Done::Failed(m) => self.fail(shell, &m),
            Done::Open { doc, blobs, report } if !doc.is_null() => {
                self.open_new(doc, blobs, files, shell, acts);
                self.say(shell, report);
            }
            Done::Open { .. } => {}
            Done::References { pics, problems } if cmd == Cmd::PictureHere => {
                for p in &problems {
                    self.warn(shell, p);
                }
                if let Some(pic) = pics.into_iter().next() {
                    self.picture_here(shell, pic);
                }
            }
            Done::References { pics, problems } => {
                for p in &problems {
                    self.warn(shell, p);
                }
                let stage = {
                    let st = self.store.borrow();
                    (st.doc()["width"].as_f64().unwrap_or(1.0), st.doc()["height"].as_f64().unwrap_or(1.0))
                };
                let count = pics.len();
                let mut last = String::new();
                for pic in pics {
                    last = name_from_file(&pic.name);
                    let layer = fl_import::reference::single_reference_layer(pic, stage);
                    self.put_blobs(&layer.blobs);
                    self.store.borrow_mut().update(&format!("Add reference \"{last}\""), |d| add_reference_layer(d, &layer, None), Default::default());
                }
                if count == 1 {
                    self.say(shell, Report { headline: format!("Added \"{last}\" behind your drawing as a reference. It is never exported."), left: Vec::new(), info: Vec::new() });
                } else if count > 1 {
                    self.say(shell, Report { headline: format!("Added {count} reference pictures behind your drawing. They are never exported."), left: Vec::new(), info: Vec::new() });
                }
            }
            Done::Craft { file, name } => {
                let several = file.boards.len() > 1;
                let doc_has = has_drawing(self.store.borrow().doc());
                let asked = cmd == Cmd::Vectorcraft;
                let then = Then::Craft { file, name, several_asked: several && asked && doc_has };
                if several || !doc_has || cmd == Cmd::OpenVectorcraft {
                    self.answered(then, "new", shell, files, acts);
                } else {
                    let answer = Rc::new(RefCell::new(None));
                    let a = answer.clone();
                    if self.choices.choose("import.where", move |v| *a.borrow_mut() = Some(v)).is_err() {
                        self.answered(then, "add", shell, files, acts);
                    } else {
                        self.stage = Stage::Asking { answer, then: Box::new(then) };
                    }
                }
            }
            Done::Svg { svg, name } => {
                let then = Then::Svg { svg, name };
                if !has_drawing(self.store.borrow().doc()) || cmd == Cmd::OpenSvg {
                    self.answered(then, "new", shell, files, acts);
                } else {
                    let answer = Rc::new(RefCell::new(None));
                    let a = answer.clone();
                    if self.choices.choose("import.where", move |v| *a.borrow_mut() = Some(v)).is_err() {
                        self.answered(then, "add", shell, files, acts);
                    } else {
                        self.stage = Stage::Asking { answer, then: Box::new(then) };
                    }
                }
            }
            Done::Layered { file, name } => {
                let then = Then::Layered { file, name };
                let doc_has = has_drawing(self.store.borrow().doc());
                // A drawing with nothing in it yet is replaced without asking: there is nothing to add to.
                if !doc_has || cmd == Cmd::OpenLayered {
                    self.answered(then, "new", shell, files, acts);
                } else {
                    let answer = Rc::new(RefCell::new(None));
                    let a = answer.clone();
                    if self.choices.choose("import.where", move |v| *a.borrow_mut() = Some(v)).is_err() {
                        self.answered(then, "add", shell, files, acts);
                    } else {
                        self.stage = Stage::Asking { answer, then: Box::new(then) };
                    }
                }
            }
            Done::AddAse { pieces, name, report } => {
                self.put_blobs(&pieces.blobs);
                let p = *pieces;
                self.store.borrow_mut().update(&format!("Add Aseprite file \"{name}\""), |d| aseprite::merge_pieces(d, &p, &name), Default::default());
                self.say(shell, report);
            }
            Done::AddLayers { pieces, label, report } => {
                self.put_blobs(&pieces.blobs);
                let p = *pieces;
                let last = p.layers.last().and_then(|l| l["id"].as_str().map(String::from));
                self.store.borrow_mut().update(&label, |d| add_pieces(d, &p), Default::default());
                if let Some(id) = last {
                    self.store.borrow_mut().set_ui(UiPatch { active_layer_id: Some(Some(id)), ..Default::default() });
                }
                self.say(shell, report);
            }
            Done::Palette { palette, label, report } => {
                match fl_pixel::palette::Palette::from_json(&palette) {
                    Some(p) => crate::app::palette::ops::switch_palette(&mut self.store.borrow_mut(), &p, &label),
                    None => self.store.borrow_mut().update(&label, |d| { d.set(&[], "palette", palette.clone()); }, Default::default()),
                }
                self.say(shell, report);
            }
            Done::Picture { name, picture, into, companion } => {
                let doc_has = has_drawing(self.store.borrow().doc());
                let into = into && doc_has;
                self.stage = Stage::Picture(Box::new(PictureWin::new(&self.ctx, name, *picture, into, self.store.borrow().doc()["fps"].as_f64().unwrap_or(12.0), companion)));
            }
            Done::SequenceRead { name, decoded, unreadable, plan } => {
                let (fps, has) = { let st = self.store.borrow(); (st.doc()["fps"].as_f64().unwrap_or(12.0), has_drawing(st.doc())) };
                self.stage = Stage::Sequence(Box::new(SequenceWin::new(name, decoded, unreadable, plan, has, fps)));
            }
            Done::Sprite { sprite, name, extra, report_left, headline_frames } => {
                let _ = headline_frames;
                let frames = sprite.frames.len();
                let doc_has = has_drawing(self.store.borrow().doc());
                let then = Then::Sequence { sprite, name, left: report_left, info: extra, frames };
                if !doc_has {
                    self.answered(then, "new", shell, files, acts);
                } else {
                    let answer = Rc::new(RefCell::new(None));
                    let a = answer.clone();
                    if self.choices.choose("import.where", move |v| *a.borrow_mut() = Some(v)).is_err() {
                        self.answered(then, "add", shell, files, acts);
                    } else {
                        self.stage = Stage::Asking { answer, then: Box::new(then) };
                    }
                }
            }
            Done::Video { path, facts } => {
                let (fps, has) = { let s = self.store.borrow(); (s.doc()["fps"].as_f64().unwrap_or(12.0), has_drawing(s.doc())) };
                self.stage = Stage::Video(Box::new(VideoWin::new(&self.ctx, path, facts, fps, has)));
            }
        }
        let _ = cmd;
        if let Some(Stage::Idle) = Some(&self.stage) {}
    }

    /// The answer to a question that was in the way.
    fn answered(&mut self, then: Then, value: &str, shell: &mut Shell, files: &mut Files, acts: &mut Vec<HostAction>) {
        match then {
            Then::AseDrop { paths } => {
                for (i, p) in paths.iter().enumerate() {
                    if value == "add" {
                        self.read_file(Cmd::AddAseprite, p.clone());
                    } else {
                        self.read_file(Cmd::OpenAseprite, p.clone());
                    }
                    // Only the first one can open as the drawing; the rest would replace it.
                    if value != "add" || i == 0 {
                        break;
                    }
                }
            }
            Then::Craft { file, name, several_asked } => {
                let add = value == "add";
                let st_doc = self.store.borrow().doc().clone();
                let boards = file.boards.len();
                let (shapes, text) = fl_import::craft::build::craft_counts(&file, !add);
                let mut bits = plural(shapes - text, "shape");
                if text > 0 {
                    bits = format!("{bits} and {}", if text == 1 { "1 piece of text".to_string() } else { format!("{text} pieces of text") });
                }
                let on = if boards > 1 && !add { plural(boards, "artboard") } else { plural(file.boards[0].layers.len(), "layer") };
                let sw = if file.swatches.is_empty() { String::new() } else { format!(" {} joined the swatches.", plural(file.swatches.len(), "colour")) };
                let mut info = file.info.clone();
                if several_asked {
                    info.insert(0, format!("The file has {boards} artboards, so it opened as a drawing of its own with each artboard kept, rather than being added to the one you had open."));
                }
                if add {
                    let pieces = fl_import::craft::build::craft_pieces(&file, Some(Page { width: st_doc["width"].as_f64().unwrap_or(1.0), height: st_doc["height"].as_f64().unwrap_or(1.0) }), st_doc["length"].as_f64().unwrap_or(STILL_LENGTH));
                    let scaled = pieces.scale.map(|s| format!(" It was made {}% of its size to fit.", fl_geom::js::round(s * 100.0))).unwrap_or_default();
                    let report = Report { headline: format!("Added \"{name}\": {bits} on {on}.{sw}{scaled}"), left: file.left.clone(), info };
                    self.landed(Done::AddLayers { pieces: Box::new(pieces), label: format!("Add \"{name}\""), report }, Cmd::Vectorcraft, shell, files, acts);
                } else {
                    let (doc, k, first) = fl_import::craft::build::craft_doc(&file, &name);
                    let scaled = if k < 1.0 { format!(" It was made {}% of its size to fit.", fl_geom::js::round(k * 100.0)) } else { String::new() };
                    let report = Report { headline: format!("Opened \"{name}\": {bits} on {on}.{sw}{scaled}"), left: file.left.clone(), info };
                    self.landed(Done::Open { doc, blobs: first.blobs, report }, Cmd::Vectorcraft, shell, files, acts);
                }
            }
            Then::Svg { svg, name } => {
                let add = value == "add";
                let st_doc = self.store.borrow().doc().clone();
                let length = if add { st_doc["length"].as_f64().unwrap_or(STILL_LENGTH) } else { STILL_LENGTH };
                let layers: Vec<VectorLayerIn> = svg.layers.iter().map(|l| VectorLayerIn { name: l.name.clone(), visible: l.visible, opacity: None, locked: false, shapes: l.shapes.clone() }).collect();
                let stage = add.then(|| Page { width: st_doc["width"].as_f64().unwrap_or(1.0), height: st_doc["height"].as_f64().unwrap_or(1.0) });
                let pieces = vector_pieces(&layers, Page { width: svg.width, height: svg.height }, stage, length);
                let bits = {
                    let shapes = plural(svg.counts.shapes - svg.counts.text, "shape");
                    if svg.counts.text > 0 { format!("{shapes} and {}", if svg.counts.text == 1 { "1 piece of text".to_string() } else { format!("{} pieces of text", svg.counts.text) }) } else { shapes }
                };
                let scaled = pieces.scale.map(|s| format!(" It was made {}% of its size to fit.", fl_geom::js::round(s * 100.0))).unwrap_or_default();
                let headline = format!("{} \"{name}\": {bits} on {}.{scaled}", if add { "Added" } else { "Opened" }, plural(svg.layers.len(), "layer"));
                let report = Report { headline, left: svg.left.clone(), info: svg.info.clone() };
                if add {
                    self.landed(Done::AddLayers { pieces: Box::new(pieces), label: format!("Add SVG \"{name}\""), report }, Cmd::Svg, shell, files, acts);
                } else {
                    let doc = doc_from_pieces(&pieces, &name, None, None);
                    self.landed(Done::Open { doc, blobs: pieces.blobs, report }, Cmd::Svg, shell, files, acts);
                }
            }
            Then::Layered { file, name } => {
                let add = value == "add";
                let st_doc = self.store.borrow().doc().clone();
                let length = if add { st_doc["length"].as_f64().unwrap_or(STILL_LENGTH) } else { STILL_LENGTH };
                let pieces = layered_pieces(&file, length);
                if pieces.layers.is_empty() {
                    let first = file.left.first().map(|l| format!(" {l}")).unwrap_or_default();
                    return self.warn(shell, &format!("There are no picture layers in \"{name}\" that Frameling can bring in.{first}"));
                }
                let (layers, groups) = count_nodes(&file.nodes);
                let words = count_text(&file.nodes);
                let what = format!("{}{}{}, {} x {}", plural(layers, "layer"), if groups > 0 { format!(" in {}", plural(groups, "group")) } else { String::new() }, if words > 0 { format!(" ({words} of them text you can edit)") } else { String::new() }, file.width, file.height);
                if add {
                    let (c, cut_off) = centre_on(&pieces, Page { width: st_doc["width"].as_f64().unwrap_or(1.0), height: st_doc["height"].as_f64().unwrap_or(1.0) });
                    let headline = format!("Added \"{name}\": {what}.{}", if cut_off { " It is bigger than the drawing, so the edges were cut off." } else { "" });
                    self.landed(Done::AddLayers { pieces: Box::new(c), label: format!("Add layers from \"{name}\""), report: Report { headline, left: file.left.clone(), info: file.info.clone() } }, Cmd::Layered, shell, files, acts);
                } else {
                    let doc = doc_from_pieces(&pieces, &name, None, None);
                    let headline = format!("Opened \"{name}\": {what}.");
                    self.landed(Done::Open { doc, blobs: pieces.blobs, report: Report { headline, left: file.left.clone(), info: file.info.clone() } }, Cmd::Layered, shell, files, acts);
                }
            }
            Then::Sequence { sprite, name, left, info, frames } => {
                let add = value == "add";
                let mut o = BuildOptions::new("animation", &name);
                let size = (sprite.width, sprite.height);
                if add {
                    let frame = self.store.borrow().ui().frame as usize;
                    let fps = self.store.borrow().doc()["fps"].as_f64().unwrap_or(12.0);
                    let mut s = (*sprite).clone();
                    for f in s.frames.iter_mut() {
                        f.delay = None;
                    }
                    let (notes, blobs) = self.add_sprite(&s, &o, frame, &format!("Add \"{name}\""));
                    let _ = fps;
                    let rep = Report { headline: format!("Added \"{name}\": {} of {} x {}.", plural(frames, "frame"), size.0, size.1), left, info: [info, notes.into_iter().filter(|n| !n.contains("same size")).collect()].concat() };
                    let _ = blobs;
                    self.say(shell, rep);
                } else {
                    o.fps = Some(self.store.borrow().doc()["fps"].as_f64().unwrap_or(12.0));
                    match sprite_doc(&sprite, &o) {
                        Ok((doc, blobs, notes)) => {
                            self.open_new(doc, blobs, files, shell, acts);
                            self.say(shell, Report { headline: format!("Opened \"{name}\": {} of {} x {}.", plural(frames, "frame"), size.0, size.1), left, info: [info, notes.into_iter().filter(|n| !n.contains("same size")).collect()].concat() });
                        }
                        Err(e) => self.fail(shell, &e.0),
                    }
                }
            }
            Then::VideoPixels { sprite, name, req, size, left, notes } => {
                let add = value == "add";
                let count = sprite.frames.len();
                let mut o = BuildOptions::new("animation", &name);
                if add {
                    let frame = self.store.borrow().ui().frame as usize;
                    let hold = video::last_hold(req.rate, self.store.borrow().doc()["fps"].as_f64().unwrap_or(12.0));
                    let mut s = (*sprite).clone();
                    let fps = self.store.borrow().doc()["fps"].as_f64().unwrap_or(12.0);
                    let delay = 1000.0 * hold as f64 / fps;
                    for f in s.frames.iter_mut() {
                        f.delay = Some(delay);
                    }
                    let (n2, _) = self.add_sprite(&s, &o, frame, &format!("Add video \"{name}\""));
                    let rep = video::video_report(&name, count, &req, size, &left, &[notes, n2.into_iter().filter(|n| !n.contains("same size")).collect()].concat(), "Added");
                    self.say(shell, Report { headline: rep.headline, left: rep.left, info: rep.info });
                } else {
                    o.fps = Some(req.rate);
                    match sprite_doc(&sprite, &o) {
                        Ok((doc, blobs, n2)) => {
                            self.open_new(doc, blobs, files, shell, acts);
                            let rep = video::video_report(&name, count, &req, size, &left, &[notes, n2.into_iter().filter(|n| !n.contains("same size")).collect()].concat(), "Opened");
                            self.say(shell, Report { headline: rep.headline, left: rep.left, info: rep.info });
                        }
                        Err(e) => self.fail(shell, &e.0),
                    }
                }
            }
        }
    }

    fn warn(&mut self, shell: &mut Shell, msg: &str) {
        shell.asks.toast(msg, ToastOpts { kind: Some(AskKind::Warn), duration_ms: Some(10_000), ..Default::default() });
    }

    /// Adds a sprite's frames to the open drawing as one undo step. Returns what to tell.
    fn add_sprite(&mut self, s: &Sprite, o: &BuildOptions, frame: usize, label: &str) -> (Vec<String>, Blobs) {
        let before = self.store.borrow().doc().clone();
        let mut work = before.clone();
        let mut blobs = Blobs::new();
        let notes = sprite_into(&mut work, &mut blobs, s, o, frame);
        self.put_blobs(&blobs);
        let changed: Vec<(String, Value)> = work.as_object().into_iter().flatten().filter(|(k, v)| before.get(*k) != Some(*v)).map(|(k, v)| (k.clone(), v.clone())).collect();
        let last_layer = work["layers"].as_array().and_then(|l| l.last()).and_then(|l| l["id"].as_str()).map(String::from);
        self.store.borrow_mut().update(label, |d: &mut Draft| {
            for (k, v) in &changed {
                d.put_key(&[], k, Some(v.clone()));
            }
        }, Default::default());
        if let (Some(id), false) = (last_layer, s.frames.is_empty()) {
            if o.way == "picture" || o.way == "animation" {
                self.store.borrow_mut().set_ui(UiPatch { active_layer_id: Some(Some(id)), ..Default::default() });
            }
        }
        (notes, blobs)
    }

    fn finish_picture(&mut self, w: PictureWin, shell: &mut Shell, files: &mut Files, acts: &mut Vec<HostAction>) {
        let sprite = w.sprite();
        let mut o = w.options();
        let name = w.name.clone();
        let (frames, size) = (sprite.frames.len(), (sprite.width, sprite.height));
        if w.into {
            let frame = self.store.borrow().ui().frame as usize;
            let (notes, _) = self.add_sprite(&sprite, &o, frame, &format!("Add picture \"{name}\""));
            let boards = o.way == "boards" || o.way == "sheet";
            let headline = if boards { format!("Added \"{name}\": {} as boards.", plural(frames, "frame")) } else { format!("Added \"{name}\": {} of {} x {}.", plural(frames, "frame"), size.0, size.1) };
            self.say(shell, Report { headline, left: vec![], info: notes });
        } else {
            if o.fps.is_none() {
                o.fps = None;
            }
            match sprite_doc(&sprite, &o) {
                Ok((doc, blobs, notes)) => {
                    self.open_new(doc, blobs, files, shell, acts);
                    self.say(shell, Report { headline: format!("Opened \"{name}\": {} of {} x {}.", plural(frames, "frame"), size.0, size.1), left: vec![], info: notes });
                }
                Err(e) => self.fail(shell, &e.0),
            }
        }
    }

    // ------------------------------------------------------------ video

    fn start_video(&mut self, win: Box<VideoWin>, req: VideoRequest) {
        let facts = win.facts.clone();
        let times = video::frame_times(req.start, req.end, req.rate);
        let size = video::frame_size(facts.width, facts.height, req.side);
        let (tx, rx) = channel();
        let progress = Arc::new(Mutex::new((0usize, times.len())));
        let cancel = Arc::new(AtomicBool::new(false));
        let (p2, c2, ctx, path) = (progress.clone(), cancel.clone(), self.ctx.clone(), win.path.clone());
        let (count, length) = (times.len(), req.end - req.start);
        std::thread::spawn(move || {
            let frames = video::ffmpeg::frames(&path, req.start, length, req.rate, count, size.0, size.1, &c2, |n| {
                p2.lock().unwrap().0 = n;
                ctx.request_repaint();
            });
            let _ = tx.send(VideoDone { frames, size });
            ctx.request_repaint();
        });
        self.stage = Stage::Reading { rx, progress, cancel, win, req };
    }

    fn video_read(&mut self, done: VideoDone, win: Box<VideoWin>, req: VideoRequest, shell: &mut Shell, files: &mut Files, acts: &mut Vec<HostAction>) {
        let facts = win.facts.clone();
        let name = stem_of(&win.path);
        let name = if name.is_empty() { "Video".to_string() } else { name };
        let size = done.size;
        let frames = match done.frames {
            Ok(f) => f,
            Err(e) => {
                self.fail(shell, &e.0);
                self.stage = Stage::Video(win);
                return;
            }
        };
        if frames.is_empty() {
            self.fail(shell, "No pictures could be read from that stretch of the video. Try a different part, or convert the video to an MP4 first.");
            self.stage = Stage::Video(win);
            return;
        }
        let times = video::frame_times(req.start, req.end, req.rate);
        let info = video::found_summary(&facts, &req);
        let missed = times.len().saturating_sub(frames.len());
        let mut left = info.left.clone();
        if missed > 0 {
            left.push(format!("{missed} {} the video had nothing for (past its end).", if missed == 1 { "picture" } else { "pictures" }));
        }
        let shown_times = &times[..frames.len().min(times.len())];
        let (fps, length, first, doc_has, page) = {
            let s = self.store.borrow();
            let d = s.doc();
            (d["fps"].as_f64().unwrap_or(12.0), d["length"].as_f64().unwrap_or(1.0) as usize, s.ui().frame as usize, has_drawing(d), (d["width"].as_f64().unwrap_or(1.0), d["height"].as_f64().unwrap_or(1.0)))
        };
        if req.kind == VideoAs::Reference {
            let starts = video::landing_frames(shown_times, req.start, fps, first);
            let hold = video::last_hold(req.rate, fps);
            let need = starts.last().copied().unwrap_or(0) + hold;
            let mut extend = false;
            if need > length {
                extend = self.choices.current_choice("reference.longVideo").as_deref() != Some("keep");
            }
            let keep = if extend { frames.len() } else { starts.iter().filter(|s| **s < length).count() };
            if keep < frames.len() {
                left.push(format!("{} pictures that fall after the last frame of your animation.", frames.len() - keep));
            }
            let mut pics = Vec::new();
            for (i, f) in frames.iter().take(keep).enumerate() {
                match jpeg_of(f, size.0, size.1) {
                    Ok(jpeg) => pics.push(NewPicture { name: format!("{name} {:04}", i + 1), width: size.0, height: size.1, jpeg, mime: "image/jpeg" }),
                    Err(e) => return self.fail(shell, &e),
                }
            }
            if pics.is_empty() {
                self.warn(shell, "None of the pictures fit in your animation. Move to an earlier frame, or let the animation grow.");
                self.stage = Stage::Video(win);
                return;
            }
            let count = pics.len();
            let layer = make_reference_layer(&format!("Video \"{name}\" as reference"), pics, &starts[..keep.min(starts.len())], hold, page);
            // The layer is named like the file.
            let mut layer = layer;
            layer.layer["name"] = json!(name_from_file(&name));
            self.put_blobs(&layer.blobs);
            self.store.borrow_mut().update(&format!("Video \"{name}\" as reference"), |d| add_reference_layer(d, &layer, extend.then_some(need)), Default::default());
            let rep = video::video_report(&name, count, &req, size, &left, &info.notes, "Added");
            self.say(shell, Report { headline: rep.headline, left: rep.left, info: rep.info });
            return;
        }
        // Pixel frames: the same path as a sequence of pictures.
        let pictures: Vec<DecodedPicture> = frames.into_iter().enumerate().map(|(i, px)| DecodedPicture { path: format!("{name} {:04}", i + 1), width: size.0, height: size.1, pixels: px }).collect();
        let rate = if doc_has { fps } else { req.rate };
        let hold = if doc_has { video::last_hold(req.rate, fps) as f64 } else { 1.0 };
        let sprite = match sequence_sprite(&pictures, SequenceTiming { fps: rate, hold, reverse: false }) {
            Ok(s) => s,
            Err(e) => return self.fail(shell, &e.0),
        };
        let then = Then::VideoPixels { sprite: Box::new(sprite), name, req, size, left, notes: info.notes };
        if !doc_has {
            self.answered(then, "new", shell, files, acts);
        } else {
            let answer = Rc::new(RefCell::new(None));
            let a = answer.clone();
            if self.choices.choose("import.where", move |v| *a.borrow_mut() = Some(v)).is_err() {
                self.answered(then, "add", shell, files, acts);
            } else {
                self.stage = Stage::Asking { answer, then: Box::new(then) };
            }
        }
    }
}

/// An Aseprite file read and mapped, off the window's thread.
fn read_aseprite(cmd: Cmd, path: &Path, target: Target) -> Done {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(_) => return Done::Failed("Frameling could not read that Aseprite file.".into()),
    };
    let name = stem_of(path);
    let base = name_of(path);
    // Adobe swatch files share the .ase ending: they are palettes, not drawings.
    if bytes.len() >= 4 && &bytes[0..4] == b"ASEF" {
        return Done::Failed("That is an Adobe swatch file that also ends in .ase. Use \"Take colours from a picture\" or the palette menu for swatch files.".into());
    }
    let file = match aseprite::parse_aseprite(&bytes) {
        Ok(f) => f,
        Err(e) => return Done::Failed(e.0),
    };
    let notes_report = |headline: String, notes: Vec<String>| {
        let _ = &headline;
        notes
    };
    match cmd {
        Cmd::OpenAseprite => match aseprite::aseprite_doc(&file, &if name.is_empty() { "Aseprite drawing".to_string() } else { name.clone() }) {
            Ok(m) => {
                let layers = m.doc["layers"].as_array().map(|l| l.len()).unwrap_or(0);
                let fps = m.doc["fps"].as_f64().unwrap_or(12.0);
                let headline = format!("Opened \"{base}\": {}, {} at {} fps.", plural(layers, "layer"), plural(file.frames.len(), "frame"), fl_format::load::js::num_str(fps));
                Done::Open { doc: m.doc, blobs: m.blobs, report: Report { headline, left: vec![], info: notes_report(String::new(), m.notes) } }
            }
            Err(e) => Done::Failed(e.0),
        },
        Cmd::AddAseprite => match aseprite::aseprite_pieces(&file, &name, Some(&target)) {
            Ok(p) => {
                let headline = format!("Added \"{base}\": {} and {}.", plural(p.layers.len(), "layer"), plural(file.frames.len(), "frame"));
                let notes = p.notes.clone();
                Done::AddAse { pieces: Box::new(p), name: base, report: Report { headline, left: vec![], info: notes } }
            }
            Err(e) => Done::Failed(e.0),
        },
        _ => {
            let Some(p) = aseprite::palette_at(&file, 0).filter(|p| !p.is_empty()) else { return Done::Failed("That Aseprite file has no palette of its own.".into()) };
            let colors: Vec<String> = aseprite::palette_colors(p).into_iter().take(256).collect();
            let more = if p.len() > 256 { " (the first 256)" } else { "" };
            let headline = format!("Loaded the palette from \"{base}\": {}{more}.", plural(colors.len(), "colour"));
            Done::Palette { palette: json!({"name": if name.is_empty() { "Aseprite palette".to_string() } else { name }, "colors": colors}), label: "Use palette from Aseprite file".into(), report: Report { headline, left: vec![], info: vec![] } }
        }
    }
}
