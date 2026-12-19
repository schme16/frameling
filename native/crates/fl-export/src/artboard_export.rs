//! Exporting several artboards from the Export window (`src/artboards/export.ts`): just the open one, each as its own file (a folder, or one
//! zip), every one in order as one film, or every frame packed onto one sheet (`artboard_atlas`). This file decides which of those the
//! format allows, plans them for the line at the foot of the window, and makes the first two; the window and the questions are the app's.

use crate::plan::{file_safe, out_name, plan_export, sheet_name, typed_name};
use crate::run::{run_export, Made, Output, Progress, RunCtx, Stop};
use crate::settings::{format_info, ExportSettings, Items, RangeKind};
use fl_doc::boards::join::{join_shots, JoinOptions};
use fl_doc::boards::{artboard_doc, export_name_of};
use fl_doc::jv::{f_or, list, s_or_empty};
use fl_format::load::Blobs;
use serde_json::Value;
use std::sync::atomic::AtomicBool;

/// How several artboards (or layers) go out. The window has "Frames", "Layers" and "Artboards"; this is the way picked under those.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Just the artboard that is open.
    #[default]
    One,
    /// One file for each, named after it.
    Each,
    /// One after another, as the shots of one film (or one sprite on a sheet).
    Joined,
    /// Every frame of every one packed on one sprite sheet, with a JSON atlas.
    Atlas,
    /// Layers only: the ones picked, stacked as they are in the drawing, as one picture or animation.
    Merged,
}

impl Mode {
    /// The word the settings keep.
    pub fn word(self) -> Option<&'static str> {
        match self {
            Mode::One => None,
            Mode::Each => Some("each"),
            Mode::Joined => Some("joined"),
            Mode::Atlas => Some("atlas"),
            Mode::Merged => Some("merged"),
        }
    }

    pub fn from_word(w: Option<&str>) -> Option<Mode> {
        match w? {
            "each" => Some(Mode::Each),
            "joined" => Some(Mode::Joined),
            "atlas" => Some(Mode::Atlas),
            "merged" => Some(Mode::Merged),
            _ => None,
        }
    }
}

/// How these settings send artboards out: the way picked, or one file each when that doesn't go with the format. One when the
/// settings are for frames or layers.
pub fn artboards_mode(st: &ExportSettings) -> Mode {
    if st.items != Items::Artboards {
        return Mode::One;
    }
    Mode::from_word(st.items_as.as_deref()).filter(|m| mode_off(*m, st).is_none()).unwrap_or(Mode::Each)
}

/// The settings one artboard of several goes out with: the export's name goes in front of the artboard's own. An artboard with an "Export as"
/// name has been told what its file is called, so it keeps that until a name is typed for the export.
pub fn settings_of_one(root: &Value, id: &str, st: &ExportSettings) -> ExportSettings {
    let own = file_safe(&export_name_of(root, id), "Untitled");
    let told = list(root, "artboards").iter().any(|a| s_or_empty(a, "id") == id && !s_or_empty(a, "exportName").trim().is_empty());
    let name = match typed_name(st) {
        Some(t) => Some(format!("{t}-{own}")),
        None if told => None,
        // Sprite sheets go into game projects, where names are lower case with dashes until somebody types one.
        None if st.format == "sheet" => Some(sheet_name(&format!("{}-{own}", out_name(root, st)), "sprites")),
        None => Some(format!("{}-{own}", out_name(root, st))),
    };
    ExportSettings { name, ..st.clone() }
}

/// Why a way of exporting doesn't go with this format, or None when it does.
pub fn mode_off(mode: Mode, st: &ExportSettings) -> Option<&'static str> {
    match mode {
        Mode::Joined if !format_info(&st.format).animated => Some("Pick a video, an animation or a sprite sheet for this"),
        Mode::Atlas if st.format != "sheet" => Some("Pick Sprite sheet for this"),
        Mode::Merged => Some("Pick Layers for this"),
        _ => None,
    }
}

/// The way it will really export: what was picked, unless it doesn't go with the format.
pub fn effective_mode(mode: Mode, st: &ExportSettings) -> Mode {
    if mode_off(mode, st).is_some() { Mode::One } else { mode }
}

/// The artboards one after another as one film, and the settings to export it with. A sprite sheet turns it into one sprite: every
/// frame of every artboard in order as a single animation (the boards' own clips are left out, they would split it), always the whole of it.
pub struct Film {
    pub doc: Value,
    pub starts: Vec<f64>,
}

pub fn film_of(root: &Value, ids: &[String], st: &ExportSettings, opts: &JoinOptions) -> Result<Film, String> {
    let j = join_shots(root, ids, opts)?;
    let mut doc = j.doc;
    if st.format == "sheet" {
        if let Some(o) = doc.as_object_mut() {
            o.insert("clips".into(), Value::Array(Vec::new()));
        }
    }
    Ok(Film { doc, starts: j.starts })
}

/// The settings the film is exported with: as set, except a sprite sheet takes the whole of it.
pub fn film_settings(st: &ExportSettings) -> ExportSettings {
    if st.format == "sheet" { ExportSettings { range: RangeKind::All, clip_id: None, ..st.clone() } } else { st.clone() }
}

/// What a several-artboards export will make, for the line at the foot of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct ArtboardPlan {
    pub mode: Mode,
    /// How many files come out.
    pub files: usize,
    /// Frames in all across the ticked artboards.
    pub frames: usize,
    /// The picture's size: only for "all in order, as one".
    pub size: Option<(u32, u32)>,
    /// For one file each, or all packed on one sheet: the size every frame comes out at when they all match.
    pub frame_size: Option<(u32, u32)>,
    /// The boards would come out at different sizes, so the line cannot give one.
    pub sizes_vary: bool,
    pub problem: Option<String>,
}

fn common_size(sizes: &[(u32, u32)]) -> (Option<(u32, u32)>, bool) {
    match sizes.first() {
        Some(first) if sizes.iter().all(|s| s == first) => (Some(*first), false),
        _ => (None, sizes.len() > 1),
    }
}

fn length_of(doc: &Value) -> usize {
    f_or(doc, "length", 1.0).max(1.0) as usize
}

/// The plan for the several-artboards export. `frame_of` is the frame each board was last showing (for the formats that make one frame);
/// `current_frame` is the open board's. None when the mode is just the open artboard.
pub fn plan_artboards(root: &Value, mode: Mode, ids: &[String], st: &ExportSettings, current_frame: usize, frame_of: &dyn Fn(&str, usize) -> usize, opts: &JoinOptions) -> Option<ArtboardPlan> {
    let mode = effective_mode(mode, st);
    if mode == Mode::One {
        return None;
    }
    let none = |files, problem: &str| Some(ArtboardPlan { mode, files, frames: 0, size: None, frame_size: None, sizes_vary: false, problem: Some(problem.to_string()) });
    if ids.is_empty() {
        return none(0, "Pick at least one artboard to export.");
    }
    match mode {
        Mode::Joined => match film_of(root, ids, st, opts) {
            Err(why) => none(1, &why),
            Ok(f) => {
                let p = plan_export(&f.doc, &film_settings(st), current_frame);
                Some(ArtboardPlan { mode, files: 1, frames: p.count, size: Some((p.width, p.height)), frame_size: None, sizes_vary: false, problem: p.problem })
            }
        },
        Mode::Atlas => {
            let sizes: Vec<(u32, u32)> = ids
                .iter()
                .map(|id| {
                    let p = plan_export(&artboard_doc(root, id), st, 0);
                    (p.width, p.height)
                })
                .collect();
            let (frame_size, sizes_vary) = common_size(&sizes);
            Some(ArtboardPlan { mode, files: 1, frames: ids.iter().map(|id| length_of(&artboard_doc(root, id))).sum(), size: None, frame_size, sizes_vary, problem: None })
        }
        _ => {
            let (mut frames, mut problem) = (0usize, None);
            let mut sizes = Vec::new();
            for id in ids {
                let doc = artboard_doc(root, id);
                let p = plan_export(&doc, st, frame_of(id, length_of(&doc)));
                frames += p.count;
                sizes.push((p.width, p.height));
                if problem.is_none() {
                    problem = p.problem.map(|x| format!("{}: {x}", export_name_of(root, id)));
                }
            }
            if problem.is_none() && st.format == "prores" {
                problem = Some("ProRes makes one film at a time. Pick \"Frames\" or \"All in order, as one\", or another format.".into());
            }
            let (frame_size, sizes_vary) = common_size(&sizes);
            Some(ArtboardPlan { mode, files: ids.len(), frames, size: None, frame_size, sizes_vary, problem })
        }
    }
}

fn size_words(a: &ArtboardPlan) -> String {
    match (a.frame_size, a.sizes_vary) {
        (Some((w, h)), _) => format!(", {w} \u{d7} {h} px each"),
        (None, true) => ", sizes vary".into(),
        _ => String::new(),
    }
}

fn many(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// The line at the foot of the window for an artboard export: counts, frames in all and the size.
pub fn summary(a: &ArtboardPlan) -> String {
    if let (Mode::Joined, Some((w, h))) = (a.mode, a.size) {
        return format!("{} in all, {w} \u{d7} {h} px", many(a.frames, "frame"));
    }
    if a.mode == Mode::Atlas {
        return format!("{} on one sheet{}", many(a.frames, "frame"), size_words(a));
    }
    format!("{}, {} in all{}", many(a.files, "file"), many(a.frames, "frame"), size_words(a))
}

/// The window's note for a format that makes one frame: with several boards it is one frame from each, the one it was last showing.
pub fn single_frame_note(a: Option<&ArtboardPlan>, frame: usize) -> String {
    match a {
        Some(a) if a.mode == Mode::Each && a.files == 1 => "Exports one frame, the one that board was last showing.".into(),
        Some(a) if a.mode == Mode::Each && a.files > 1 => format!("Exports one frame from each of the {} boards, the one each was last showing.", a.files),
        _ => format!("Exports frame {}, the one you are looking at.", frame + 1),
    }
}

fn and_list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [a] => a.to_string(),
        [a, b] => format!("{a} and {b}"),
        _ => format!("{} and {}", names[..names.len() - 1].join(", "), names[names.len() - 1]),
    }
}

/// What the window says about speed when the ticked artboards do not all play at the same one (`speedNote`). One film has one speed, so
/// "all in order, as one" takes the first artboard's and the others run faster or slower.
pub fn speed_note(mode: Mode, boards: &[(String, f64)]) -> Option<String> {
    let first = boards.first()?;
    if boards.len() < 2 || boards.iter().all(|b| b.1 == first.1) {
        return None;
    }
    let words = fl_doc::boards::rates::rate_words(&boards.iter().map(|b| b.1).collect::<Vec<_>>());
    match mode {
        Mode::Each => return Some(format!("The artboards play at different speeds ({words}); each file keeps its own.")),
        Mode::Atlas => return Some(format!("The artboards play at different speeds ({words}); each animation keeps its own.")),
        Mode::One | Mode::Merged => return None,
        Mode::Joined => {}
    }
    let slower: Vec<&str> = boards.iter().filter(|b| b.1 < first.1).map(|b| b.0.as_str()).collect();
    let faster: Vec<&str> = boards.iter().filter(|b| b.1 > first.1).map(|b| b.0.as_str()).collect();
    let mut how = Vec::new();
    if !slower.is_empty() {
        how.push(format!("{} will run faster", and_list(&slower)));
    }
    if !faster.is_empty() {
        how.push(format!("{} will run slower", and_list(&faster)));
    }
    Some(format!("The artboards play at different speeds ({words}), and a film has one: it uses {}'s {} fps, so {}. Export them as separate files to keep each speed.", first.0, first.1, how.join(", and ")))
}

pub struct EachJob<'a> {
    pub root: &'a Value,
    pub ids: &'a [String],
    pub blobs: &'a Blobs,
    pub settings: &'a ExportSettings,
    /// The frame each board was last showing, for the formats that make one frame.
    pub frame_of: &'a dyn Fn(&str, usize) -> usize,
    pub cancel: &'a AtomicBool,
    pub progress: &'a (dyn Fn(Progress) + Sync),
    pub threads: u16,
}

/// A name that is not yet in the list: "Run.png" then "Run-2.png".
fn free_name(taken: &[(String, Vec<u8>)], name: &str) -> String {
    if !taken.iter().any(|f| f.0 == name) {
        return name.to_string();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) => (s.to_string(), format!(".{e}")),
        None => (name.to_string(), String::new()),
    };
    (2..).map(|n| format!("{stem}-{n}{ext}")).find(|c| !taken.iter().any(|f| &f.0 == c)).unwrap_or_else(|| name.to_string())
}

/// Adds what one of the exports made to the set, under names that are free.
pub(crate) fn take_files(files: &mut Vec<(String, Vec<u8>)>, output: Output) {
    let set = match output {
        Output::File { name, bytes } => vec![(name, bytes)],
        Output::Files { files, .. } => files,
    };
    for (file, bytes) in set {
        let file = free_name(files, &file);
        files.push((file, bytes));
    }
}

/// Each artboard exported on its own, the way the window is set: every file they make, and what some file could not keep.
pub fn each_files(job: &EachJob) -> Result<(Vec<(String, Vec<u8>)>, Vec<String>), Stop> {
    if job.ids.is_empty() {
        return Err(Stop::Problem("Pick at least one artboard to export.".into()));
    }
    if job.settings.format == "prores" {
        return Err(Stop::Problem("ProRes makes one film at a time. Pick \"Frames\" or \"All in order, as one\", or another format.".into()));
    }
    let n = job.ids.len();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut notes = Vec::new();
    for (k, id) in job.ids.iter().enumerate() {
        let doc = artboard_doc(job.root, id);
        let name = export_name_of(job.root, id);
        let frame = (job.frame_of)(id, length_of(&doc));
        let st = settings_of_one(job.root, id, job.settings);
        let p = plan_export(&doc, &st, frame);
        if let Some(why) = p.problem {
            return Err(Stop::Problem(format!("{name}: {why}")));
        }
        let step = |q: Progress| (job.progress)(Progress { done: k * 100 + q.done * 100 / q.total.max(1), total: n * 100, label: format!("{name}: {}", q.label) });
        let made = run_export(&RunCtx { doc: &doc, blobs: job.blobs, settings: &st, current_frame: frame, cancel: job.cancel, progress: &step, threads: job.threads })?;
        take_files(&mut files, made.output);
        for note in made.notes {
            notes.push(format!("{name}: {note}"));
        }
    }
    Ok((files, notes))
}

/// The files in one zip, stored as they are (the pictures are already squeezed).
pub fn zip_files(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in files {
        zip.start_file(name.as_str(), o).map_err(|e| e.to_string())?;
        std::io::Write::write_all(&mut zip, bytes).map_err(|e| e.to_string())?;
    }
    Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
}

/// What the finished set is: one zip, or the files for a folder.
pub fn made_of(files: Vec<(String, Vec<u8>)>, notes: Vec<String>, zip_as: Option<&str>) -> Result<Made, String> {
    let output = match zip_as {
        Some(name) => Output::File { name: name.to_string(), bytes: zip_files(&files)? },
        None => {
            let main = files.first().map(|f| f.0.clone()).unwrap_or_default();
            Output::Files { folder: String::new(), files, main }
        }
    };
    Ok(Made { output, notes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn st(format: &str) -> ExportSettings {
        ExportSettings { format: format.into(), ..Default::default() }
    }

    #[test]
    fn a_way_that_does_not_go_with_the_format_falls_back_to_one() {
        assert_eq!(effective_mode(Mode::Joined, &st("png")), Mode::One);
        assert_eq!(effective_mode(Mode::Joined, &st("gif")), Mode::Joined);
        assert_eq!(effective_mode(Mode::Joined, &st("sheet")), Mode::Joined);
        assert_eq!(effective_mode(Mode::Atlas, &st("gif")), Mode::One);
        assert_eq!(effective_mode(Mode::Atlas, &st("sheet")), Mode::Atlas);
        assert_eq!(effective_mode(Mode::Each, &st("png")), Mode::Each);
        assert!(mode_off(Mode::Atlas, &st("png")).is_some());
    }

    #[test]
    fn the_foot_of_the_window_says_what_comes_out() {
        let a = ArtboardPlan { mode: Mode::Each, files: 3, frames: 14, size: None, frame_size: Some((64, 32)), sizes_vary: false, problem: None };
        assert_eq!(summary(&a), "3 files, 14 frames in all, 64 \u{d7} 32 px each");
        let a = ArtboardPlan { frame_size: None, sizes_vary: true, files: 1, frames: 1, ..a };
        assert_eq!(summary(&a), "1 file, 1 frame in all, sizes vary");
        let a = ArtboardPlan { mode: Mode::Joined, size: Some((100, 50)), frames: 9, ..a };
        assert_eq!(summary(&a), "9 frames in all, 100 \u{d7} 50 px");
        let a = ArtboardPlan { mode: Mode::Atlas, frames: 1, frame_size: Some((8, 8)), sizes_vary: false, ..a };
        assert_eq!(summary(&a), "1 frame on one sheet, 8 \u{d7} 8 px each");
    }

    #[test]
    fn a_still_says_which_frame_each_board_gives() {
        let each = |files| ArtboardPlan { mode: Mode::Each, files, frames: files, size: None, frame_size: None, sizes_vary: false, problem: None };
        assert_eq!(single_frame_note(None, 3), "Exports frame 4, the one you are looking at.");
        assert_eq!(single_frame_note(Some(&each(1)), 3), "Exports one frame, the one that board was last showing.");
        assert_eq!(single_frame_note(Some(&each(4)), 3), "Exports one frame from each of the 4 boards, the one each was last showing.");
    }

    #[test]
    fn different_speeds_are_said_out_loud() {
        let b = |n: &str, f: f64| (n.to_string(), f);
        assert_eq!(speed_note(Mode::Each, &[b("A", 12.0), b("B", 12.0)]), None);
        assert_eq!(speed_note(Mode::Each, &[b("A", 12.0), b("B", 24.0)]).unwrap(), "The artboards play at different speeds (12 to 24 fps); each file keeps its own.");
        let j = speed_note(Mode::Joined, &[b("Run", 24.0), b("Idle", 12.0), b("Hit", 12.0), b("Fly", 30.0)]).unwrap();
        assert!(j.contains("it uses Run's 24 fps, so Idle and Hit will run faster, and Fly will run slower."), "{j}");
    }

    #[test]
    fn files_that_share_a_name_are_both_kept() {
        let taken = vec![("Run.png".to_string(), vec![]), ("Run-2.png".to_string(), vec![])];
        assert_eq!(free_name(&taken, "Run.png"), "Run-3.png");
        assert_eq!(free_name(&taken, "Walk.png"), "Walk.png");
    }

    #[test]
    fn a_zip_holds_every_file() {
        let bytes = zip_files(&[("a.png".into(), vec![1, 2, 3]), ("b.png".into(), vec![4])]).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        assert_eq!(z.len(), 2);
        let mut got = Vec::new();
        std::io::Read::read_to_end(&mut z.by_name("a.png").unwrap(), &mut got).unwrap();
        assert_eq!(got, vec![1, 2, 3]);
    }

    #[test]
    fn nothing_ticked_is_a_problem_in_words() {
        let root = json!({"width": 8, "height": 8, "length": 1, "layers": [], "drawings": {}});
        let p = plan_artboards(&root, Mode::Each, &[], &st("png"), 0, &|_, _| 0, &JoinOptions::default()).unwrap();
        assert_eq!(p.problem.as_deref(), Some("Pick at least one artboard to export."));
        assert!(plan_artboards(&root, Mode::One, &[], &st("png"), 0, &|_, _| 0, &JoinOptions::default()).is_none());
    }

    fn two_boards() -> Value {
        let content = |w: u32, len: u32| json!({"width": w, "height": 16, "length": len, "fps": 12, "layers": [], "clips": [], "markers": []});
        json!({"id": "d", "name": "Film", "width": 16, "height": 16, "length": 2, "fps": 12, "layers": [], "clips": [], "markers": [], "drawings": {},
            "activeArtboard": "a1",
            "artboards": [{"id": "a1", "name": "One", "x": 0, "y": 0, "content": content(16, 2)}, {"id": "a2", "name": "Two", "x": 40, "y": 0, "content": content(32, 3)}]})
    }

    #[test]
    fn an_artboards_file_has_the_exports_name_in_front() {
        let mut root = two_boards();
        root["artboards"][1]["exportName"] = json!("Hero jump");
        let name = |id: &str, st: &ExportSettings| settings_of_one(&root, id, st).name;
        let (gif, sheet) = (st("gif"), st("sheet"));
        assert_eq!(name("a1", &gif).as_deref(), Some("Film-One"), "the drawing's name to start with");
        assert_eq!(name("a1", &sheet).as_deref(), Some("film-one"), "a game file keeps to lower case");
        assert_eq!(name("a2", &gif), None, "its own Export as name is used as it is");
        let typed = ExportSettings { name: Some("Reel".into()), ..st("gif") };
        assert_eq!((name("a1", &typed).as_deref(), name("a2", &typed).as_deref()), (Some("Reel-One"), Some("Reel-Hero jump")));
    }

    #[test]
    fn each_board_comes_out_as_its_own_file_and_all_in_order_is_one_film() {
        let root = two_boards();
        let ids: Vec<String> = vec!["a1".into(), "a2".into()];
        let blobs = Blobs::default();
        let cancel = AtomicBool::new(false);
        let progress = |_p: Progress| {};
        let png = st("png");
        let frame_of = |_: &str, _: usize| 0usize;
        let (files, notes) = each_files(&EachJob { root: &root, ids: &ids, blobs: &blobs, settings: &png, frame_of: &frame_of, cancel: &cancel, progress: &progress, threads: 0 }).unwrap();
        assert!(notes.is_empty());
        assert_eq!(files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["Film-One.png", "Film-Two.png"]);
        let made = made_of(files, vec![], Some("Film-artboards.zip")).unwrap();
        assert!(matches!(made.output, Output::File { ref name, .. } if name == "Film-artboards.zip"));

        let plan = plan_artboards(&root, Mode::Each, &ids, &png, 0, &frame_of, &JoinOptions::default()).unwrap();
        assert_eq!((plan.files, plan.sizes_vary), (2, true));
        let gif = st("gif");
        let joined = plan_artboards(&root, Mode::Joined, &ids, &gif, 0, &frame_of, &JoinOptions::default()).unwrap();
        assert_eq!((joined.frames, joined.size, joined.problem.clone()), (5, Some((16, 16)), None));
        assert_eq!(summary(&joined), "5 frames in all, 16 \u{d7} 16 px");
    }
}
