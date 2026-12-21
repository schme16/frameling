//! "Pack artboards into one sprite sheet" (`src/artboards/pack.ts`, and `atlasFiles` in `export.ts`): every frame of every chosen artboard
//! on one picture, with a JSON atlas whose animations are the artboards (and their clips, as "artboard/clip"). `pack_artboard_atlas` is
//! pure (rendered frames in, picture and JSON out) and is held to `goldens/exportcmds/atlas.json.gz`; `engine_files` gives the other engines
//! the files a single drawing gets; `atlas_files` draws the frames.

use crate::engines::{animation_cell_names, safe_name, separate_sprite_names, write_sheet, Ready, SheetJob, Uniquer};
use crate::plan::{file_safe, sheet_name, MAX_SHEET_SIDE};
use crate::pngio::encode_png;
use crate::run::{draw_frames, is_crisp, Progress, RunCtx, Stop};
use crate::settings::{Content, ExportSettings, RangeKind, SheetSettings};
use crate::slices::{self as sl, ExportSlice};
use crate::sheet::{build_atlas, build_cells_boxed, compose_sheet, layout_cells, layout_packed, playing, Animation, AtlasInput, Cell, GridOpts, Rect};
use fl_doc::boards::{artboard_doc, export_name_of};
use fl_doc::jv::{f_or, list, s_or_empty};
use fl_format::load::Blobs;
use fl_render::golden::Image;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;

/// One artboard's rendered frames.
pub struct ArtboardFrames {
    pub name: String,
    pub frames: Vec<Image>,
    pub clips: Vec<Value>,
    /// How fast this artboard plays (None = `PackOptions::fps`).
    pub fps: Option<f64>,
    /// The box to cut each frame to when trimming, worked out from the art alone (None = from the frame's own see-through edges).
    pub boxes: Option<Vec<Rect>>,
    /// Its slices, measured on its own frames (`slices::slices_for_export`).
    pub slices: Vec<ExportSlice>,
}

/// Every artboard's slices, moved to where its frames start on the sheet and named after it.
fn sheet_slices(sets: &[ArtboardFrames]) -> Vec<ExportSlice> {
    let mut first = 0;
    let mut out = Vec::new();
    for set in sets {
        out.extend(set.slices.iter().map(|s| sl::onto_artboard(s, &set.name, first, set.frames.len())));
        first += set.frames.len();
    }
    out
}

/// Slices are measured on whole frames, so the frame each slice's key sits on stays whole on the sheet, as for one drawing.
fn keep_whole(slices: &[ExportSlice], sets: &[ArtboardFrames], cells: &mut [Cell], cell_of_frame: &[usize]) {
    let frames: Vec<&Image> = sets.iter().flat_map(|s| s.frames.iter()).collect();
    for f in slices.iter().flat_map(|s| sl::slice_keys(s).into_iter().map(|k| k.frame.max(0.0) as usize)) {
        if let (Some(&ci), Some(img)) = (cell_of_frame.get(f), frames.get(f)) {
            if let Some(cell) = cells.get_mut(ci) {
                cell.image = (*img).clone();
                cell.trim = Rect { x: 0, y: 0, w: img.width, h: img.height };
            }
        }
    }
}

pub struct PackOptions {
    pub fps: f64,
    pub scale: f64,
    /// Cut away see-through edges and pack frames tightly (None = yes).
    pub trim: Option<bool>,
    pub padding: Option<u32>,
    pub pot: bool,
    pub max_side: u32,
    /// The picture's file name, for the JSON.
    pub image: String,
}

pub struct Packed {
    pub image: Image,
    pub json: Value,
    pub names: Vec<String>,
}

fn too_big(max_side: u32) -> String {
    format!("Everything together doesn't fit on one {max_side} pixel picture. Try a smaller size, or fewer artboards.")
}

/// An artboard's animations: all of it, named after it, then each of its clips as "artboard/clip". `first` is where its frames start.
fn animations_of(set: &ArtboardFrames, first: usize, rate: f64) -> Vec<Animation> {
    let n = set.frames.len();
    let mut out = vec![Animation { name: set.name.clone(), fps: rate, r#loop: true, frames: (0..n).map(|i| first + i).collect(), direction: None, repeat: None, pass: None, clip: None, bounce: None }];
    for c in &set.clips {
        let (s, e) = (f_or(c, "start", 0.0), f_or(c, "end", 0.0));
        let a = s.min(e).max(0.0) as usize;
        let b = (n as f64 - 1.0).min(s.max(e));
        if (a as f64) > b {
            continue;
        }
        let b = b as usize;
        let mut an = playing((a..=b).map(|i| first + i).collect(), Some(c));
        an.name = format!("{}/{}", set.name, s_or_empty(c, "name"));
        an.fps = rate;
        an.r#loop = c.get("loop").and_then(Value::as_bool).unwrap_or(true);
        out.push(an);
    }
    out
}

pub fn pack_artboard_atlas(sets: &[ArtboardFrames], o: &PackOptions) -> Result<Packed, String> {
    if sets.is_empty() {
        return Err("Pick at least one artboard.".into());
    }
    let mut cells: Vec<Cell> = Vec::new();
    let mut cell_of_frame: Vec<usize> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut animations: Vec<Animation> = Vec::new();
    let mut cell_fps: Vec<f64> = Vec::new();
    let trim = o.trim != Some(false);
    for set in sets {
        let first = cell_of_frame.len();
        let rate = set.fps.unwrap_or(o.fps);
        let own = build_cells_boxed(&set.frames, set.boxes.as_deref(), trim, true, &HashSet::new());
        let base = cells.len();
        let many = own.cells.len() > 1;
        for (i, c) in own.cells.into_iter().enumerate() {
            cells.push(c);
            names.push(if many { format!("{}/{i}", set.name) } else { set.name.clone() });
            cell_fps.push(rate);
        }
        cell_of_frame.extend(own.cell_of_frame.iter().map(|k| base + k));
        animations.extend(animations_of(set, first, rate));
    }
    let padding = o.padding.unwrap_or(1);
    let layout = if trim {
        layout_packed(&cells, padding, o.pot, 0, o.max_side)
    } else {
        Some(layout_cells(&cells, &GridOpts { columns: 0, padding, pot: o.pot, extrude: 0 }))
    };
    let too_big = || too_big(o.max_side);
    let Some(layout) = layout else { return Err(too_big()) };
    if layout.width > o.max_side || layout.height > o.max_side {
        return Err(too_big());
    }
    let image = compose_sheet(&cells, &layout);
    let mut json = build_atlas(&AtlasInput { image: &o.image, layout: &layout, cells: &cells, cell_of_frame: &cell_of_frame, animations: &animations, fps: o.fps, scale: o.scale, frame_count: cell_of_frame.len(), names: &names, hash: true, cell_fps: Some(&cell_fps) });
    // Slices in Aseprite's own shape: bounds on the frame, so trimmed frames need nothing kept whole.
    let slices = sheet_slices(sets);
    if !slices.is_empty() {
        let s_names = sl::slice_names(&slices, &names, &|n| safe_name(n, "slice"));
        if let Some(m) = json.get_mut("meta").and_then(Value::as_object_mut) {
            m.insert("slices".into(), sl::slice_meta(&slices, &s_names));
        }
    }
    Ok(Packed { image, json, names })
}

/// What the engines' files need besides the frames.
pub struct EngineOptions<'a> {
    pub sheet: &'a SheetSettings,
    /// The files' name, and the drawing's.
    pub base: &'a str,
    pub title: &'a str,
    pub fps: f64,
    pub scale: f64,
    pub max_side: u32,
    pub pixel_art: bool,
}

/// The files an engine gets for one drawing, made from several artboards: each is an animation (and its clips), or with separate sprites
/// each is a sprite named after it. `markers` are each artboard's own, and name its frames when it has several.
pub fn engine_files(sets: &[ArtboardFrames], markers: &[Vec<Value>], o: &EngineOptions) -> Result<(Vec<(String, Vec<u8>)>, String), String> {
    if sets.is_empty() {
        return Err("Pick at least one artboard.".into());
    }
    // It is all one sheet here, so "One PNG each" (kept from exporting a drawing) doesn't count.
    let sheet = SheetSettings { separate_files: false, ..o.sheet.clone() };
    let separate = sheet.content == Content::Separate;
    let engine = sheet.engine_id().to_string();
    // A CSS animation shows every frame in the same box, so it keeps frames whole.
    let trim = sheet.trim && (engine != "css" || separate);
    let (mut cells, mut cell_of_frame, mut cell_fps): (Vec<Cell>, Vec<usize>, Vec<f64>) = Default::default();
    let mut animations: Vec<Animation> = Vec::new();
    let (mut names, mut files) = (Vec::new(), Vec::new());
    let (mut used, mut used_files, mut used_anims) = (Uniquer::default(), Uniquer::default(), Uniquer::default());
    for (k, set) in sets.iter().enumerate() {
        let (first, base, n) = (cell_of_frame.len(), cells.len(), set.frames.len());
        let rate = set.fps.unwrap_or(o.fps);
        let cuts: HashSet<i64> = set.clips.iter().flat_map(|c| { let (a, b) = (f_or(c, "start", 0.0), f_or(c, "end", 0.0)); [a.min(b) as i64, a.max(b) as i64 + 1] }).collect();
        let own = build_cells_boxed(&set.frames, set.boxes.as_deref(), trim, sheet.dedupe && !separate, &cuts);
        cell_fps.extend(own.cells.iter().map(|_| rate));
        cells.extend(own.cells);
        cell_of_frame.extend(own.cell_of_frame.iter().map(|c| base + c));
        if separate {
            let board = safe_name(&set.name, "sprite");
            let each = separate_sprite_names(0, n.saturating_sub(1), &set.clips, markers.get(k).map_or(&[], |m| m));
            for frame in each.into_iter().take(n) {
                let (name, file) = if n == 1 { (board.clone(), set.name.clone()) } else { (format!("{board}_{frame}"), format!("{}_{frame}", set.name)) };
                names.push(used.take(&name));
                files.push(used_files.take(&sheet_name(&file, "sprite")));
            }
        } else {
            for mut a in animations_of(set, first, rate) {
                // Unity keeps each animation in a file of its own, and a file's name can't have a slash in it.
                if engine == "unity" {
                    a.name = a.name.replace('/', "_");
                }
                a.name = used_anims.take(&a.name);
                animations.push(a);
            }
        }
    }
    if !separate {
        names = animation_cell_names(&animations, &cell_of_frame, cells.len());
    }
    let slices = sheet_slices(sets);
    keep_whole(&slices, sets, &mut cells, &cell_of_frame);
    let doc = json!({"name": o.title, "fps": o.fps});
    let frames = cell_of_frame.len();
    let job = SheetJob { doc: &doc, sheet: &sheet, frames: Vec::new(), range: (0, frames.saturating_sub(1)), whole: true, clip_id: None, scale: o.scale, name: o.base, typed_name: true, max_side: o.max_side, pixel_art: o.pixel_art, native_bounce: false, boxes: None, slices: &slices };
    let out = write_sheet(&job, Ready { cells, cell_of_frame, animations, names, cell_fps: Some(cell_fps), godot_files: separate.then_some(files), too_big: too_big(o.max_side) }).map_err(|e| e.to_string())?;
    Ok((out.files, out.main))
}

/// What the files are called: the name typed for the export, or the drawing's with "-atlas" after it. An engine's files get a name that is
/// safe inside a game, as a single drawing's do.
pub fn atlas_name(doc_name: &str, typed: Option<String>, sheet: &SheetSettings) -> String {
    typed.unwrap_or_else(|| {
        let own = format!("{}-atlas", file_safe(doc_name, "Drawing"));
        if sheet.engine_id() == "json" { own } else { sheet_name(&own, "atlas") }
    })
}

/// What an atlas export is made from.
pub struct AtlasJob<'a> {
    pub root: &'a Value,
    pub ids: &'a [String],
    pub blobs: &'a Blobs,
    pub scale: f64,
    pub transparent: bool,
    pub sheet: &'a SheetSettings,
    /// "Trim to what's visible" is on.
    pub trim: bool,
    /// The name typed for the export, or None for the drawing's own.
    pub name: Option<String>,
    pub cancel: &'a AtomicBool,
    pub progress: &'a (dyn Fn(Progress) + Sync),
    pub threads: u16,
}

/// How many frames the artboards have in all.
pub fn frames_in(root: &Value, ids: &[String]) -> usize {
    ids.iter().map(|id| f_or(&artboard_doc(root, id), "length", 1.0).max(1.0) as usize).sum()
}

/// Draws every frame of each artboard and packs them onto one sheet, with the files the chosen engine reads: the files, and which one to
/// show afterwards.
pub fn atlas_files(job: &AtlasJob) -> Result<(Vec<(String, Vec<u8>)>, String), Stop> {
    let total = frames_in(job.root, job.ids);
    // Trimming asked for here or by the sheet's own tick: each frame is cut to its art, and the files say where it sat.
    let boxes = job.trim || job.sheet.trim;
    let sheet = SheetSettings { trim: boxes, ..job.sheet.clone() };
    let (mut sets, mut markers) = (Vec::new(), Vec::new());
    let mut pixel_art = !job.ids.is_empty();
    let mut done = 0usize;
    for id in job.ids {
        let doc = artboard_doc(job.root, id);
        let name = export_name_of(job.root, id);
        // "sheet", so every frame is drawn: a format that makes one picture would only give the first.
        let st = ExportSettings { format: "sheet".into(), range: RangeKind::All, scale: job.scale, transparent: job.transparent, trim: boxes, ..Default::default() };
        let base = done;
        let report = |p: Progress| (job.progress)(Progress { done: base + p.done, total, label: format!("Drawing {name}, frame {} of {}", p.done + 1, p.total) });
        let (_, frames) = draw_frames(&RunCtx { doc: &doc, blobs: job.blobs, settings: &st, current_frame: 0, cancel: job.cancel, progress: &report, threads: job.threads })?;
        done += frames.len();
        let frames_len = frames.len();
        let art: Vec<Rect> = frames.iter().map(|f| f.art.unwrap_or(crate::visible::CORNER)).collect();
        pixel_art &= is_crisp(&doc);
        markers.push(list(&doc, "markers").to_vec());
        let slices = sl::slices_for_export(list(&doc, "layers"), job.scale, Some((0, frames_len.saturating_sub(1))));
        sets.push(ArtboardFrames {
            name,
            frames: frames.into_iter().map(|f| Image { width: f.width, height: f.height, rgba: f.rgba }).collect(),
            clips: list(&doc, "clips").to_vec(),
            fps: Some(f_or(&doc, "fps", 12.0)),
            boxes: boxes.then_some(art),
            slices,
        });
    }
    (job.progress)(Progress { done: total, total, label: "Packing the sheet".into() });
    let title = s_or_empty(job.root, "name");
    let base = atlas_name(title, job.name.clone(), &sheet);
    if sheet.engine_id() != "json" {
        let o = EngineOptions { sheet: &sheet, base: &base, title, fps: f_or(job.root, "fps", 12.0), scale: job.scale, max_side: MAX_SHEET_SIDE, pixel_art };
        return engine_files(&sets, &markers, &o).map_err(Stop::Problem);
    }
    let o = PackOptions { fps: f_or(job.root, "fps", 12.0), scale: job.scale, trim: None, padding: None, pot: sheet.pot, max_side: MAX_SHEET_SIDE, image: format!("{base}.png") };
    let packed = pack_artboard_atlas(&sets, &o).map_err(Stop::Problem)?;
    let json = serde_json::to_string_pretty(&packed.json).map_err(|e| Stop::Problem(e.to_string()))?;
    Ok((vec![(format!("{base}.png"), encode_png(&packed.image)?), (format!("{base}.json"), json.into_bytes())], format!("{base}.png")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, c: [u8; 4]) -> Image {
        Image { width: w, height: h, rgba: c.repeat((w * h) as usize) }
    }

    #[test]
    fn packed_artboards_say_where_a_cut_frame_sat_when_the_boxes_are_given() {
        let set = ArtboardFrames { name: "coin".into(), frames: vec![solid(30, 20, [255, 0, 0, 255])], clips: vec![], fps: Some(12.0), boxes: Some(vec![Rect { x: 7, y: 3, w: 10, h: 12 }]), slices: vec![] };
        let o = PackOptions { fps: 12.0, scale: 1.0, trim: None, padding: None, pot: false, max_side: 4096, image: "a.png".into() };
        let packed = pack_artboard_atlas(&[set], &o).unwrap();
        let f = packed.json["frames"].as_object().map(|m| m.values().next().unwrap().clone()).unwrap_or_else(|| packed.json["frames"][0].clone());
        assert_eq!(f["spriteSourceSize"], json!({"x": 7, "y": 3, "w": 10, "h": 12}), "{}", packed.json);
        assert_eq!(f["sourceSize"], json!({"w": 30, "h": 20}));
    }

    /// Two still sprites and one with a clip, all different sizes, the last at its own speed.
    fn cast() -> Vec<ArtboardFrames> {
        let one = |name: &str, w, c| ArtboardFrames { name: name.into(), frames: vec![solid(w, 16, c)], clips: vec![], fps: Some(12.0), boxes: None, slices: vec![] };
        let hero = (0..4).map(|i| solid(24, 32, [i * 50, 0, 200, 255])).collect();
        vec![
            one("toast", 16, [200, 0, 0, 255]),
            one("Ham_Bun", 20, [0, 200, 0, 255]),
            ArtboardFrames { name: "Hero".into(), frames: hero, clips: vec![json!({"id": "r", "name": "run", "start": 1, "end": 2, "loop": true})], fps: Some(8.0), boxes: None, slices: vec![] },
        ]
    }

    fn made(engine: &str, change: impl Fn(&mut SheetSettings)) -> Vec<(String, String)> {
        let mut sheet = SheetSettings { engine: Some(engine.into()), json: false, ..Default::default() };
        change(&mut sheet);
        let o = EngineOptions { sheet: &sheet, base: "meals", title: "Meals", fps: 12.0, scale: 1.0, max_side: 4096, pixel_art: true };
        let (files, main) = engine_files(&cast(), &[], &o).unwrap();
        assert_eq!(main, "meals.png");
        files.into_iter().map(|(n, b)| (n, String::from_utf8_lossy(&b).into_owned())).collect()
    }

    fn names(files: &[(String, String)]) -> Vec<&str> {
        files.iter().map(|f| f.0.as_str()).collect()
    }

    /// The cast, with a slice on the hero that moves on its third frame, and a 9-patch on the bun.
    fn sliced() -> Vec<ArtboardFrames> {
        let mut c = cast();
        let key = |frame: f64, x: f64| sl::Key { frame, x, y: 2.0, w: 6.0, h: 5.0, center: None, pivot: None };
        c[2].slices = vec![ExportSlice { name: "hand".into(), x: 1.0, y: 2.0, w: 6.0, h: 5.0, keys: Some(vec![key(0.0, 1.0), key(2.0, 9.0)]), ..Default::default() }];
        c[1].slices = vec![ExportSlice { name: "box".into(), x: 0.0, y: 0.0, w: 20.0, h: 16.0, center: Some(sl::R4 { x: 4.0, y: 4.0, w: 12.0, h: 8.0 }), ..Default::default() }];
        c
    }

    fn made_sliced(engine: &str) -> Vec<(String, String)> {
        let sheet = SheetSettings { engine: Some(engine.into()), json: false, dedupe: false, ..Default::default() };
        let o = EngineOptions { sheet: &sheet, base: "meals", title: "Meals", fps: 12.0, scale: 1.0, max_side: 4096, pixel_art: true };
        let (files, _) = engine_files(&sliced(), &[], &o).unwrap();
        files.into_iter().map(|(n, b)| (n, String::from_utf8_lossy(&b).into_owned())).collect()
    }

    #[test]
    fn packed_artboards_bring_their_slices_named_after_their_artboard() {
        // The bun is frame 1 on the sheet, the hero frames 2 to 5: each slice is cut from its own artboard's frames.
        let phaser = made_sliced("phaser");
        let v: Value = serde_json::from_str(&phaser[1].1).unwrap();
        let at = |f: &str| v["frames"][f]["frame"].clone();
        let cell = |name: &str| v["frames"][name]["frame"].clone();
        let hero0 = cell("Hero_0");
        let hero2 = cell("Hero_2");
        assert_eq!(at("Hero_hand")["x"].as_f64(), Some(hero0["x"].as_f64().unwrap() + 1.0), "{v}");
        assert_eq!(at("Hero_hand_f3")["x"].as_f64(), Some(hero2["x"].as_f64().unwrap() + 9.0), "the later key counts frames from the hero's own start: {v}");
        assert_eq!(at("Ham_Bun_box")["w"], json!(20));
        // The moving slice plays along the hero's animations only.
        let anims = &phaser[2].1;
        assert!(anims.contains("slice_Hero_hand_Hero") && !anims.contains("slice_Hero_hand_toast"), "{anims}");
        let godot = made_sliced("godot");
        assert!(names(&godot).contains(&"meals-slices.tscn"), "{:?}", names(&godot));
        let css = made_sliced("css");
        assert!(names(&css).contains(&"meals-ham-bun-box.png"), "a 9-patch picture of its own: {:?}", names(&css));
        let unity = made_sliced("unity");
        assert!(unity[1].1.contains("\"Hero_hand\""), "{}", unity[1].1);
    }

    #[test]
    fn the_plain_atlas_carries_slices_in_asepritess_shape() {
        let o = PackOptions { fps: 12.0, scale: 1.0, trim: None, padding: None, pot: false, max_side: 4096, image: "a.png".into() };
        let packed = pack_artboard_atlas(&sliced(), &o).unwrap();
        let s = &packed.json["meta"]["slices"];
        assert_eq!(s[0]["name"], json!("Ham_Bun_box"), "{s}");
        assert_eq!(s[1]["keys"][0]["frame"], json!(2), "the hero starts on frame 2: {s}");
        assert_eq!(s[1]["keys"][1]["frame"], json!(4));
    }

    #[test]
    fn every_engine_gets_its_own_files() {
        assert_eq!(names(&made("godot", |s| s.godot_scene = true)), ["meals.png", "meals.tres", "meals.tscn"]);
        assert_eq!(names(&made("phaser", |_| ())), ["meals.png", "meals.json", "meals-anims.json"]);
        assert_eq!(names(&made("pixi", |_| ())), ["meals.png", "meals.json"]);
        assert_eq!(names(&made("css", |_| ())), ["meals.png", "meals.css", "meals.html"]);
        assert_eq!(names(&made("none", |_| ())), ["meals.png"]);
        assert_eq!(names(&made("unity", |_| ()))[..2], ["meals.png", "meals.json"]);
    }

    #[test]
    fn every_frame_of_an_artboard_that_moves_is_drawn() {
        let board = |length: u32| json!({"width": 8, "height": 8, "background": "#ffffff", "length": length, "animated": length > 1, "fps": 8, "layers": [], "clips": [], "markers": []});
        let mut root = board(1);
        (root["name"], root["drawings"]) = (json!("Cast"), json!({}));
        root["activeArtboard"] = json!("a");
        root["artboards"] = json!([{"id": "a", "name": "Coin", "x": 0, "y": 0}, {"id": "b", "name": "Hero", "x": 20, "y": 0, "content": board(4)}]);
        for engine in ["json", "pixi"] {
            let sheet = SheetSettings { engine: Some(engine.into()), dedupe: false, ..Default::default() };
            let (ids, cancel) = (["a".to_string(), "b".to_string()], AtomicBool::new(false));
            let job = AtlasJob { root: &root, ids: &ids, blobs: &Blobs::default(), scale: 1.0, transparent: false, sheet: &sheet, trim: false, name: None, cancel: &cancel, progress: &|_| (), threads: 1 };
            let Ok((files, _)) = atlas_files(&job) else { panic!("{engine}: no files") };
            let v: Value = serde_json::from_slice(&files[1].1).unwrap();
            let hero = &v["animations"]["Hero"];
            let n = hero.as_array().or_else(|| hero["frames"].as_array()).unwrap().len();
            assert_eq!(n, 4, "{engine}: {hero}");
        }
    }

    #[test]
    fn separate_sprites_in_godot_are_each_named_after_their_artboard() {
        // "One PNG each" is kept from another export, and doesn't split a sheet that was asked for as one.
        let files = made("godot", |s| (s.content, s.separate_files) = (Content::Separate, true));
        assert_eq!(names(&files), ["meals.png", "toast.tres", "ham_bun.tres", "hero_frame_1.tres", "hero_run_0.tres", "hero_run_1.tres", "hero_frame_4.tres"]);
        assert!(files[1].1.contains("path=\"meals.png\"") && files[1].1.contains("region = Rect2(0, 0, 16, 16)"), "{}", files[1].1);
        assert!(files[2].1.contains("20, 16)"), "its own size: {}", files[2].1);
    }

    #[test]
    fn artboards_are_animations_with_their_clips_and_their_own_speed() {
        let godot = &made("godot", |_| ())[1].1;
        for part in ["&\"toast\"", "&\"Hero\"", "&\"Hero/run\"", "\"speed\": 8.0", "\"speed\": 12.0"] {
            assert!(godot.contains(part), "{part} in {godot}");
        }
        // Unity makes a file of each animation, so no slash.
        let unity = &made("unity", |_| ())[1].1;
        assert!(unity.contains("\"Hero_run\"") && !unity.contains("Hero/run"));
    }

    #[test]
    fn a_web_page_gives_each_artboard_a_box_its_own_size() {
        let css = &made("css", |_| ())[1].1;
        let hero = css.split(".meals-hero {").nth(1).unwrap().split('}').next().unwrap();
        assert!(hero.contains("width: 24px;") && hero.contains("height: 32px;"), "{hero}");
        let toast = css.split(".meals-toast {").nth(1).unwrap().split('}').next().unwrap();
        assert!(!toast.contains("width"), "the first one's size is the base class's: {toast}");
    }

    #[test]
    fn the_sheet_settings_do_what_they_say() {
        let size = |change: &dyn Fn(&mut SheetSettings)| {
            let v: Value = serde_json::from_str(&made("pixi", change)[1].1).unwrap();
            (v["meta"]["size"]["w"].as_u64().unwrap(), v["meta"]["size"]["h"].as_u64().unwrap())
        };
        // Six frames in cells as big as the biggest (24 x 32).
        assert_eq!(size(&|s| s.columns = 6), (144, 32));
        assert_eq!(size(&|s| s.columns = 2), (48, 96));
        assert_eq!(size(&|s| (s.columns, s.padding) = (6, 2)), (158, 36));
        let packed = size(&|s| s.layout = crate::settings::Layout::Packed);
        assert!(packed.0 * packed.1 < 144 * 32, "{packed:?}");
    }

    #[test]
    fn the_name_is_safe_for_an_engine_and_a_typed_one_is_left_alone() {
        let of = |e: &str| SheetSettings { engine: Some(e.into()), ..Default::default() };
        assert_eq!(atlas_name("SS meals", None, &of("godot")), "ss-meals-atlas");
        assert_eq!(atlas_name("ss_meals", None, &of("godot")), "ss_meals-atlas");
        assert_eq!(atlas_name("SS meals", None, &of("json")), "SS meals-atlas");
        assert_eq!(atlas_name("SS meals", Some("Food".into()), &of("godot")), "Food");
    }
}
