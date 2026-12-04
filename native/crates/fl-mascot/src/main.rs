//! Builds Quill from his Frameling files, the job `npm run build:mascot` did in the Electron days.
//!
//!   brand/mascot/mascot.frameling       -> native/crates/fl-app/assets/mascot/mascot.png + mascot.json (one animation per clip)
//!   brand/mascot/mascot-icon.frameling  -> native/packaging/icons/*.png + icon.svg, native/crates/fl-app/assets/logo.png
//!
//! Which mascots there are comes from `native/crates/fl-app/assets/mascot/mascots.json`. A mascot that lacks a clip the app asks
//! for fails the build (see docs/mascots.md). Files are written only when what they hold changes, so a rebuild with no edits
//! leaves git clean.
//!
//!   fl-mascot [build]   make the files and write the ones that changed
//!   fl-mascot check     make them in memory and say, frame by frame, how they differ from the files on disk (exit 1 if they do)
//!   fl-mascot list      the layers and the animations in the mascot file

// The sheet maths and the clip contract are the app's own, so the build holds a mascot to exactly what the app asks for.
#[path = "../../fl-app/src/app/mascot/timing.rs"]
mod timing;

mod icons;
mod image;
mod sheet;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use fl_doc::jv::{list, s, s_or_empty};
use image::Img;
use serde_json::Value;

const MANIFEST: &str = "native/crates/fl-app/assets/mascot/mascots.json";
/// Where the manifest's `sheet` and `meta` paths start.
const ASSETS: &str = "native/crates/fl-app/assets/";
const ICONS: &str = "native/packaging/icons/";
const LOGO: &str = "native/crates/fl-app/assets/logo.png";

/// Something the build makes: a path from the repo root and what goes in it.
pub enum Payload {
    Picture(Img),
    Bytes(Vec<u8>),
}

pub struct Output {
    pub path: String,
    /// The frame size, for a sheet, so a difference can say which frames.
    pub tile: Option<(usize, usize)>,
    pub payload: Payload,
}

/// The size of one frame, from a frame list.
fn frame_size(meta: &Value) -> (usize, usize) {
    (meta["frameW"].as_u64().unwrap_or(1) as usize, meta["frameH"].as_u64().unwrap_or(1) as usize)
}

/// The meta file as the app reads it: tab-indented JSON with a newline at the end.
pub fn meta_text(meta: &Value) -> String {
    use serde::Serialize;
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b"\t");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    meta.serialize(&mut ser).expect("a Value always serialises");
    buf.push(b'\n');
    String::from_utf8(buf).expect("JSON is UTF-8")
}

/// Why a built sheet breaks the clip contract, in plain words (empty when it keeps it).
pub fn contract_problems(meta: &Value) -> Vec<String> {
    match timing::parse_sheet(meta) {
        Some(sheet) => timing::sheet_problems(&sheet),
        None => vec!["the frame list is not one the app can read".to_string()],
    }
}

fn open(root: &Path, rel: &str) -> Result<(Value, fl_format::load::Blobs), String> {
    let bytes = std::fs::read(root.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
    let loaded = fl_format::load::load_file(&bytes).map_err(|e| format!("{rel}: {e}"))?;
    for w in &loaded.warnings {
        eprintln!("{rel}: {w}");
    }
    Ok((loaded.doc, loaded.blobs))
}

/// Everything the manifest's mascots make. Err when the files cannot be read; `broken` counts mascots that break the contract.
fn build_all(root: &Path, broken: &mut usize) -> Result<Vec<Output>, String> {
    let manifest: Value = serde_json::from_slice(&std::fs::read(root.join(MANIFEST)).map_err(|e| format!("{MANIFEST}: {e}"))?).map_err(|e| format!("{MANIFEST}: {e}"))?;
    let mut out = Vec::new();
    for m in list(&manifest, "mascots") {
        let (id, name, source) = (s_or_empty(m, "id"), s_or_empty(m, "name"), s_or_empty(m, "source"));
        let (doc, blobs) = open(root, source)?;
        let built = sheet::build_sheet(&doc, &blobs, sheet::SHEET_COLUMNS).map_err(|e| format!("{source}: {e}"))?;
        for w in &built.warnings {
            eprintln!("{source}: {w}");
        }
        let problems = contract_problems(&built.meta);
        if !problems.is_empty() {
            *broken += 1;
            eprintln!("{name} ({source}) breaks the clip contract: {}.", problems.join(", "));
        }
        let names: Vec<String> = sheet::animation_list(&built.meta).into_iter().map(|a| a.0).collect();
        println!("mascot {id}: {} animations ({})", names.len(), names.join(", "));
        out.push(Output { tile: Some(frame_size(&built.meta)), path: format!("{ASSETS}{}", s_or_empty(m, "sheet")), payload: Payload::Picture(built.image.clone()) });
        out.push(Output { tile: None, path: format!("{ASSETS}{}", s_or_empty(m, "meta")), payload: Payload::Bytes(meta_text(&built.meta).into_bytes()) });

        // The app icon and logo belong to the app, so only the mascot that lists one makes them.
        if let Some(icon_source) = s(m, "appIcon") {
            let (idoc, iblobs) = open(root, icon_source)?;
            let big = icons::clip_art(&idoc, &iblobs, "icon32").map_err(|e| format!("{icon_source}: {e}"))?;
            let small = icons::clip_art(&idoc, &iblobs, "icon16").map_err(|e| format!("{icon_source}: {e}"))?;
            for (file, img) in icons::icon_pictures(&big, &small) {
                let path = if file == "logo.png" { LOGO.to_string() } else { format!("{ICONS}{file}") };
                out.push(Output { tile: None, path, payload: Payload::Picture(img) });
            }
            out.push(Output { tile: None, path: format!("{ICONS}icon.svg"), payload: Payload::Bytes(icons::icon_svg(&big).into_bytes()) });
        }
    }
    Ok(out)
}

/// What differs between a built picture and the file on disk, in plain words (None when the pixels are the same).
/// `tile` is the frame size, so a sheet can say which frames differ.
pub fn picture_difference(built: &Img, on_disk: &Img, tile: Option<(usize, usize)>) -> Option<String> {
    if (built.w, built.h) != (on_disk.w, on_disk.h) {
        return Some(format!("is {} x {} but the file is {} x {}", built.w, built.h, on_disk.w, on_disk.h));
    }
    let (mut count, mut max) = (0usize, 0u8);
    let mut frames: Vec<(usize, usize)> = Vec::new();
    for (i, (a, b)) in built.px.chunks_exact(4).zip(on_disk.px.chunks_exact(4)).enumerate() {
        if a != b {
            count += 1;
            max = max.max(a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0));
            if let Some((tw, th)) = tile {
                let t = (i / built.w / th, i % built.w / tw);
                if !frames.contains(&t) {
                    frames.push(t);
                }
            }
        }
    }
    if count == 0 {
        return None;
    }
    let which = if frames.is_empty() { String::new() } else { format!(" in {} frame(s) (row, column): {}", frames.len(), frames.iter().map(|(r, c)| format!("{r},{c}")).collect::<Vec<_>>().join(" ")) };
    Some(format!("differs in {count} pixel(s), by at most {max} in a channel{which}"))
}

/// The difference between one output and the file on disk, or None when the file is already what the build makes.
fn difference(root: &Path, o: &Output) -> Option<String> {
    let Ok(existing) = std::fs::read(root.join(&o.path)) else { return Some("is missing".to_string()) };
    match &o.payload {
        Payload::Bytes(b) => (existing != *b).then(|| "has different text".to_string()),
        Payload::Picture(img) => match image::decode_png(&existing) {
            Ok(disk) => picture_difference(img, &disk, o.tile),
            Err(e) => Some(format!("cannot be read ({e})")),
        },
    }
}

fn find_root(arg: Option<String>) -> PathBuf {
    arg.map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.."))
}

fn run() -> Result<bool, String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let root = match args.iter().position(|a| a == "--root") {
        Some(i) if i + 1 < args.len() => {
            let r = args.remove(i + 1);
            args.remove(i);
            find_root(Some(r))
        }
        _ => find_root(None),
    };
    let cmd = args.first().map(String::as_str).unwrap_or("build");
    match cmd {
        "build" | "check" => {
            let mut broken = 0;
            let outputs = build_all(&root, &mut broken)?;
            let mut changed = 0;
            for o in &outputs {
                let Some(why) = difference(&root, o) else { continue };
                changed += 1;
                if cmd == "check" {
                    println!("{} {why}", o.path);
                    continue;
                }
                let file = root.join(&o.path);
                if let Some(dir) = file.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", o.path))?;
                }
                let bytes = match &o.payload {
                    Payload::Bytes(b) => b.clone(),
                    Payload::Picture(img) => image::encode_png(img)?,
                };
                std::fs::write(&file, bytes).map_err(|e| format!("{}: {e}", o.path))?;
                println!("  wrote {}", o.path);
            }
            if cmd == "check" {
                println!("{}", if changed == 0 { "the files on disk are what the mascot files build".to_string() } else { format!("{changed} file(s) differ from what the mascot files build") });
                return Ok(changed == 0 && broken == 0);
            }
            println!("{}", if changed > 0 { format!("{changed} file(s) updated") } else { "nothing changed".to_string() });
            Ok(broken == 0)
        }
        "list" => {
            let manifest: Value = serde_json::from_slice(&std::fs::read(root.join(MANIFEST)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            for m in list(&manifest, "mascots") {
                let (doc, blobs) = open(&root, s_or_empty(m, "source"))?;
                println!("layers, top to bottom:");
                for l in list(&doc, "layers").iter().rev() {
                    let folder = s(l, "folder").and_then(|f| doc.get("folders")?.get(f)).and_then(|f| s(f, "name")).map(|n| format!("  (in {n})")).unwrap_or_default();
                    println!("  {}{folder}", s_or_empty(l, "name"));
                }
                let built = sheet::build_sheet(&doc, &blobs, sheet::SHEET_COLUMNS)?;
                println!("animations, in order:");
                for (name, poses, frames, looping) in sheet::animation_list(&built.meta) {
                    println!("  {name:<10} {poses:>2} poses, {frames} frames{}", if looping { ", loops" } else { "" });
                }
            }
            Ok(true)
        }
        other => Err(format!("Unknown command \"{other}\". Try: build, check, list.")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn meta_with(anims: &[(&str, bool)]) -> Value {
        let mut m = serde_json::Map::new();
        for (name, looping) in anims {
            m.insert(name.to_string(), json!({"loop": looping, "frames": [{"x": 0, "y": 0, "ms": 100}]}));
        }
        json!({"frameW": 48, "frameH": 48, "anims": Value::Object(m)})
    }

    fn all_clips() -> Vec<(&'static str, bool)> {
        timing::CLIPS.iter().map(|c| (*c, matches!(*c, "idle" | "sleep"))).collect()
    }

    #[test]
    fn a_sheet_with_every_clip_keeps_the_contract() {
        assert!(contract_problems(&meta_with(&all_clips())).is_empty());
    }

    #[test]
    fn a_missing_clip_is_named() {
        let clips: Vec<_> = all_clips().into_iter().filter(|(n, _)| *n != "wave").collect();
        assert_eq!(contract_problems(&meta_with(&clips)), vec!["no \"wave\" clip"]);
    }

    #[test]
    fn idle_and_sleep_must_loop() {
        let clips: Vec<_> = all_clips().into_iter().map(|(n, l)| (n, if n == "sleep" { false } else { l })).collect();
        assert_eq!(contract_problems(&meta_with(&clips)), vec!["\"sleep\" must loop"]);
    }

    #[test]
    fn an_extra_clip_that_is_drawn_must_loop_where_it_should() {
        let mut clips = all_clips();
        clips.push(("nuzzle", false));
        clips.push(("hop", false));
        assert_eq!(contract_problems(&meta_with(&clips)), vec!["\"nuzzle\" must loop"]);
    }

    #[test]
    fn a_frame_list_the_app_cannot_read_is_a_problem() {
        assert_eq!(contract_problems(&json!({"anims": {}})).len(), 1);
    }

    #[test]
    fn meta_is_tab_indented_with_a_newline() {
        let text = meta_text(&json!({"frameW": 2, "anims": {"idle": {"loop": true, "frames": [{"x": 0, "y": 0, "ms": 10}]}}}));
        assert_eq!(text, "{\n\t\"frameW\": 2,\n\t\"anims\": {\n\t\t\"idle\": {\n\t\t\t\"loop\": true,\n\t\t\t\"frames\": [\n\t\t\t\t{\n\t\t\t\t\t\"x\": 0,\n\t\t\t\t\t\"y\": 0,\n\t\t\t\t\t\"ms\": 10\n\t\t\t\t}\n\t\t\t]\n\t\t}\n\t}\n}\n");
    }

    fn solid(w: usize, h: usize, c: u8) -> Img {
        Img { w, h, px: vec![c; w * h * 4] }
    }

    #[test]
    fn same_pictures_do_not_differ() {
        assert_eq!(picture_difference(&solid(4, 4, 7), &solid(4, 4, 7), Some((2, 2))), None);
    }

    #[test]
    fn a_difference_says_how_many_pixels_by_how_much_and_which_frame() {
        let a = solid(4, 2, 0);
        let mut b = a.clone();
        // one pixel (x 3, y 1) in the second frame, off by 9
        b.px[(4 + 3) * 4 + 1] = 9;
        let why = picture_difference(&a, &b, Some((2, 2))).unwrap();
        assert!(why.contains("1 pixel(s)") && why.contains("at most 9") && why.contains("1 frame(s)") && why.contains("0,1"), "{why}");
        assert!(picture_difference(&a, &solid(2, 2, 0), None).unwrap().contains("4 x 2 but the file is 2 x 2"));
    }
}
