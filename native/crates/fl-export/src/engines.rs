//! The data files each engine wants next to a sprite sheet, and the step that turns rendered frames into the finished set of files
//! (`src/export/engines.ts`). This build writes the generic JSON, Phaser and PixiJS files and the bare picture; Unity, Godot and
//! the web page, with Unity and Godot's sheet, are in `engines_more`.

use crate::clip_play::direction_name;
use crate::engines_more::{css_preview_page, css_sprites, godot_atlas_texture, godot_node_name, godot_resource_path, godot_scene, godot_sprite_frames, godot_texture_path, unity_sheet, Data as MoreData, UNITY_ASMDEF, UNITY_ASMDEF_NAME, UNITY_SCRIPT, UNITY_SCRIPT_NAME};
use crate::pack::At;
use crate::plan::slug;
use crate::pngio::encode_png;
use crate::settings::{Content, JsonStyle, Layout as LayoutKind, SheetSettings};
use crate::sheet::*;
use anyhow::{anyhow, Result};
use fl_doc::jv::{f_or, list, s};
use fl_format::load::js::n as jn;
use fl_render::golden::Image;
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// Letters, digits, _ - and . only, so a name is safe in every engine and as part of a file name.
pub fn safe_name(text: &str, fallback: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join("_");
    let t: String = joined.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')).collect();
    if t.is_empty() { fallback.to_string() } else { t }
}

#[derive(Default)]
struct Uniquer {
    used: HashSet<String>,
}

impl Uniquer {
    fn take(&mut self, name: &str) -> String {
        let mut n = name.to_string();
        let mut k = 2;
        while self.used.contains(&n) {
            n = format!("{name}_{k}");
            k += 1;
        }
        self.used.insert(n.clone());
        n
    }
}

/// A name per cell for an animation: `run_0`, `run_1`... after the first animation that shows it, else `frame_N`.
pub fn animation_cell_names(animations: &[Animation], cell_of_frame: &[usize], cell_count: usize) -> Vec<String> {
    let mut names: Vec<Option<String>> = vec![None; cell_count];
    let mut u = Uniquer::default();
    for a in animations {
        let frames = a.clip.as_ref().unwrap_or(&a.frames);
        for (k, r) in animation_runs(frames, cell_of_frame).iter().enumerate() {
            if names[r.0].is_none() {
                names[r.0] = Some(u.take(&format!("{}_{k}", safe_name(&a.name, "anim"))));
            }
        }
    }
    names.into_iter().enumerate().map(|(i, n)| n.unwrap_or_else(|| u.take(&format!("frame_{i}")))).collect()
}

/// A name per frame for separate sprites: a marker on that frame names it, else the clip it is in, else `frame_N` from 1.
pub fn separate_sprite_names(start: usize, end: usize, clips: &[Value], markers: &[Value]) -> Vec<String> {
    let mut u = Uniquer::default();
    let mut out = Vec::new();
    for f in start..=end {
        let marker = markers.iter().find(|m| f_or(m, "frame", -1.0) == f as f64 && !s(m, "name").unwrap_or("").trim().is_empty());
        let clip = clips.iter().find(|c| {
            let (a, b) = (f_or(c, "start", 0.0), f_or(c, "end", 0.0));
            f as f64 >= a.min(b) && f as f64 <= a.max(b)
        });
        if let Some(m) = marker {
            out.push(u.take(&safe_name(s(m, "name").unwrap_or(""), "sprite")));
        } else if let Some(c) = clip {
            let from = f_or(c, "start", 0.0).min(f_or(c, "end", 0.0));
            out.push(u.take(&format!("{}_{}", safe_name(s(c, "name").unwrap_or(""), "clip"), f as f64 - from)));
        } else {
            out.push(u.take(&format!("frame_{}", f + 1)));
        }
    }
    out
}

struct SheetData<'a> {
    image: &'a str,
    layout: &'a Layout,
    cells: &'a [Cell],
    cell_of_frame: &'a [usize],
    animations: &'a [Animation],
    names: &'a [String],
}

/// The widely used "JSON hash" atlas shape: frames keyed by name. Phaser's `load.atlas` and PixiJS both read it.
fn hash_atlas(d: &SheetData, extra_meta: Vec<(&str, Value)>) -> (Map<String, Value>, Map<String, Value>) {
    let mut frames = Map::new();
    for (i, c) in d.cells.iter().enumerate() {
        frames.insert(d.names[i].clone(), Value::Object(atlas_frame(c, d.layout.positions[i])));
    }
    let mut meta = Map::new();
    meta.insert("app".into(), json!("Frameling"));
    meta.insert("version".into(), json!("1"));
    meta.insert("image".into(), json!(d.image));
    meta.insert("format".into(), json!("RGBA8888"));
    meta.insert("size".into(), json!({"w": d.layout.width, "h": d.layout.height}));
    meta.insert("scale".into(), json!("1"));
    for (k, v) in extra_meta {
        meta.insert(k.into(), v);
    }
    (frames, meta)
}

fn expanded_names(frames: &[usize], d: &SheetData) -> Vec<Value> {
    frames.iter().map(|f| json!(d.names[d.cell_of_frame[*f]])).collect()
}

/// Phaser 3 animations, the shape `this.anims.fromJSON` and `this.load.animation` read.
fn phaser_animations(d: &SheetData, texture_key: &str) -> Vec<Value> {
    d.animations
        .iter()
        .map(|a| {
            let native = !a.r#loop && a.repeat.is_some() && a.pass.is_some() && !a.direction.is_some_and(|x| direction_name(x).starts_with("pingpong"));
            let frames: &[usize] = if native { a.pass.as_ref().unwrap() } else { &a.frames };
            let repeat: f64 = if a.r#loop { -1.0 } else if native { a.repeat.unwrap() - 1.0 } else { 0.0 };
            json!({
                "key": a.name,
                "type": "frame",
                "frames": expanded_names(frames, d).into_iter().map(|f| json!({"key": texture_key, "frame": f})).collect::<Vec<_>>(),
                "frameRate": jn(a.fps),
                "repeat": jn(repeat),
                "delay": 0,
                "yoyo": false,
            })
        })
        .collect()
}

/// A PixiJS spritesheet: the hash atlas plus `animations`, which `Spritesheet` turns into lists of textures.
fn pixi_sheet(d: &SheetData) -> Value {
    let mut per = Map::new();
    for a in d.animations {
        let mut m = Map::new();
        m.insert("fps".into(), jn(a.fps));
        m.insert("loop".into(), json!(a.r#loop));
        m.insert("animationSpeed".into(), jn((a.fps / 60.0 * 10000.0 + 0.5).floor() / 10000.0));
        for (k, v) in play_extras(a) {
            m.insert(k.into(), v);
        }
        per.insert(a.name.clone(), Value::Object(m));
    }
    let (frames, meta) = hash_atlas(d, vec![("frameling", json!({"animations": per}))]);
    let mut anims = Map::new();
    for a in d.animations {
        anims.insert(a.name.clone(), Value::Array(expanded_names(&a.frames, d)));
    }
    json!({"frames": frames, "animations": anims, "meta": meta})
}

pub struct SheetJob<'a> {
    pub doc: &'a Value,
    pub sheet: &'a SheetSettings,
    /// The exported frames, first to last of the range.
    pub frames: Vec<Image>,
    pub range: (usize, usize),
    /// Whole animation (every clip becomes an animation) or one clip / frame.
    pub whole: bool,
    pub clip_id: Option<&'a str>,
    pub scale: f64,
    /// Name for the files when the engine doesn't decide it.
    pub name: &'a str,
    pub max_side: u32,
    /// A drawing made only of pixels: CSS and Unity are told, and Godot's scene filters it hard.
    pub pixel_art: bool,
    /// Let Godot bounce a back and forth clip that loops itself.
    pub native_bounce: bool,
}

pub struct SheetFiles {
    pub files: Vec<(String, Vec<u8>)>,
    /// The file to point at afterwards.
    pub main: String,
    pub width: u32,
    pub height: u32,
}

fn json_text(v: &Value) -> Vec<u8> {
    let mut t = serde_json::to_string_pretty(v).expect("JSON writes");
    t.push('\n');
    t.into_bytes()
}

/// Turns rendered frames into the finished files for the chosen engine.
pub fn build_sheet_files(job: &SheetJob) -> Result<SheetFiles> {
    let sheet = job.sheet;
    let (start, end) = job.range;
    let separate = sheet.content == Content::Separate;
    let engine = sheet.engine_id();
    let clips: Vec<Value> = list(job.doc, "clips").to_vec();
    let markers: Vec<Value> = list(job.doc, "markers").to_vec();
    let fps = f_or(job.doc, "fps", 12.0);
    let animations = if separate { Vec::new() } else { build_animations(&clips, start, end, fps, job.whole, job.clip_id) };
    // A new clip must start a new cell, or two clips would share a picture that one of them might later change.
    let mut cuts: HashSet<i64> = HashSet::new();
    for c in &clips {
        let (a, b) = (f_or(c, "start", 0.0), f_or(c, "end", 0.0));
        cuts.insert(a.min(b) as i64 - start as i64);
        cuts.insert(a.max(b) as i64 + 1 - start as i64);
    }
    // CSS animations show every frame in the same box, so they keep frames whole.
    let trim = sheet.trim && !(engine == "css" && !separate);
    let Cells { cells, cell_of_frame } = build_cells(&job.frames, trim, sheet.dedupe && !separate, &cuts);
    let names = if separate { separate_sprite_names(start, end, &clips, &markers) } else { animation_cell_names(&animations, &cell_of_frame, cells.len()) };
    let doc_name = fl_doc::jv::s(job.doc, "name").unwrap_or("");
    let texture_path = godot_texture_path(&sheet.godot_path, doc_name);
    let godot_base = texture_path.rsplit('/').next().map(|f| match f.rfind('.') { Some(i) => f[..i].to_string(), None => f.to_string() }).unwrap_or_default();
    let base = if engine == "godot" && !godot_base.is_empty() { godot_base } else { slug(job.name, "sprites") };

    if separate && sheet.separate_files {
        let mut files = Vec::new();
        for (i, c) in cells.iter().enumerate() {
            files.push((format!("{}.png", names[i]), encode_png(&c.image)?));
        }
        let main = files.first().map(|f| f.0.clone()).unwrap_or_default();
        return Ok(SheetFiles { files, main, width: 0, height: 0 });
    }

    let grid = GridOpts { columns: sheet.columns as usize, padding: sheet.padding, pot: sheet.pot, extrude: sheet.extrude_px() };
    let layout = match sheet.layout {
        LayoutKind::Packed => layout_packed(&cells, sheet.padding, sheet.pot, sheet.extrude_px(), job.max_side),
        LayoutKind::Grid => Some(layout_cells(&cells, &grid)),
    };
    let too_big = || anyhow!("The sheet would be bigger than {} pixels on a side. Try a smaller size, trimming, or exporting one clip at a time.", job.max_side);
    let layout = layout.ok_or_else(too_big)?;
    if layout.width > job.max_side || layout.height > job.max_side {
        return Err(too_big());
    }
    let image = format!("{base}.png");
    let mut files = vec![(image.clone(), encode_png(&compose_sheet(&cells, &layout))?)];
    let d = SheetData { image: &image, layout: &layout, cells: &cells, cell_of_frame: &cell_of_frame, animations: &animations, names: &names };
    match engine {
        "json" => {
            let a = build_atlas(&AtlasInput { image: &image, layout: &layout, cells: &cells, cell_of_frame: &cell_of_frame, animations: &animations, fps, scale: job.scale, frame_count: job.frames.len(), names: &names, hash: sheet.json_style == JsonStyle::Hash });
            files.push((format!("{base}.json"), json_text(&a)));
        }
        "phaser" => {
            let (frames, meta) = hash_atlas(&d, Vec::new());
            files.push((format!("{base}.json"), json_text(&json!({"frames": frames, "meta": meta}))));
            let anims = phaser_animations(&d, &base);
            if !anims.is_empty() {
                files.push((format!("{base}-anims.json"), json_text(&json!({"anims": anims, "globalTimeScale": 1}))));
            }
        }
        "pixi" => files.push((format!("{base}.json"), json_text(&pixi_sheet(&d)))),
        "unity" => {
            let md = MoreData { image: &image, layout: &layout, cells: &cells, cell_of_frame: &cell_of_frame, animations: &animations, names: &names };
            files.push((format!("{base}.json"), json_text(&unity_sheet(&md, job.pixel_art))));
            if sheet.unity_script {
                files.push((UNITY_SCRIPT_NAME.to_string(), UNITY_SCRIPT.as_bytes().to_vec()));
                files.push((UNITY_ASMDEF_NAME.to_string(), UNITY_ASMDEF.as_bytes().to_vec()));
            }
        }
        "css" => {
            let md = MoreData { image: &image, layout: &layout, cells: &cells, cell_of_frame: &cell_of_frame, animations: &animations, names: &names };
            files.push((format!("{base}.css"), css_sprites(&md, &base, job.pixel_art, separate).into_bytes()));
            files.push((format!("{base}.html"), css_preview_page(&md, &base, &format!("{base}.css"), doc_name, job.pixel_art, separate).into_bytes()));
        }
        "godot" => {
            let md = MoreData { image: &image, layout: &layout, cells: &cells, cell_of_frame: &cell_of_frame, animations: &animations, names: &names };
            if separate {
                for (i, c) in cells.iter().enumerate() {
                    files.push((format!("{base}-{}.tres", slug(&names[i], "sprite")), godot_atlas_texture(&texture_path, c, layout.positions[i]).into_bytes()));
                }
            } else {
                files.push((format!("{base}.tres"), godot_sprite_frames(&texture_path, &md, job.native_bounce).into_bytes()));
                // The clip flow: which clip follows which, as JSON plus a small script that plays it.
                let in_range = |c: &Value| {
                    let (a, b) = (f_or(c, "start", 0.0), f_or(c, "end", 0.0));
                    (start as f64).max(a.min(b)) <= (end as f64).min(a.max(b))
                };
                let clip_names = crate::flow::export_clip_names(&clips, &in_range, true);
                let flow = if job.whole { crate::flow::flow_manifest(job.doc, &|c| clip_names.get(s(c, "id").unwrap_or("")).cloned()) } else { None };
                if let Some(flow) = flow {
                    files.push((format!("{base}-flow.json"), json_text(&flow)));
                    files.push((format!("{base}_flow.gd"), crate::flow::godot_flow_script(&flow, &format!("{base}.tres")).into_bytes()));
                }
                if sheet.godot_scene {
                    let scene = godot_scene(&godot_resource_path(&texture_path), &godot_node_name(doc_name), &animations[0].name, job.pixel_art);
                    files.push((format!("{base}.tscn"), scene.into_bytes()));
                }
            }
        }
        _ => {}
    }
    // The generic JSON can ride along with engines that don't already write a JSON file.
    if sheet.json && matches!(engine, "godot" | "css") {
        let a = build_atlas(&AtlasInput { image: &image, layout: &layout, cells: &cells, cell_of_frame: &cell_of_frame, animations: &animations, fps, scale: job.scale, frame_count: job.frames.len(), names: &names, hash: sheet.json_style == JsonStyle::Hash });
        files.push((format!("{base}.json"), json_text(&a)));
    }
    Ok(SheetFiles { files, main: image, width: layout.width, height: layout.height })
}

/// The positions of the cells on the sheet, for checks.
pub fn positions(layout: &Layout) -> &[At] {
    &layout.positions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, c: [u8; 4]) -> Image {
        Image { width: w, height: h, rgba: c.repeat((w * h) as usize) }
    }

    fn doc() -> Value {
        json!({"name": "Hero run", "fps": 12, "clips": [{"id": "a", "name": "Run", "start": 0, "end": 1, "loop": true}], "markers": []})
    }

    #[test]
    fn names_are_safe_and_unique() {
        assert_eq!(safe_name("Hero run!", "x"), "Hero_run");
        assert_eq!(safe_name("???", "x"), "x");
        let a = Animation { name: "Run".into(), fps: 12.0, r#loop: true, frames: vec![0, 1, 2], direction: None, repeat: None, pass: None, clip: None, bounce: None };
        assert_eq!(animation_cell_names(&[a], &[0, 1, 1], 3), vec!["Run_0", "Run_1", "frame_2"]);
    }

    #[test]
    fn a_json_sheet_has_a_picture_and_an_atlas() {
        let d = doc();
        let frames = vec![solid(4, 4, [255, 0, 0, 255]), solid(4, 4, [0, 255, 0, 255])];
        let sheet = SheetSettings::default();
        let out = build_sheet_files(&SheetJob { doc: &d, sheet: &sheet, frames, range: (0, 1), whole: true, clip_id: None, scale: 1.0, name: "Hero run", max_side: 4096, pixel_art: false, native_bounce: false }).unwrap();
        assert_eq!(out.files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["hero-run.png", "hero-run.json"]);
        let atlas: Value = serde_json::from_slice(&out.files[1].1).unwrap();
        assert_eq!(atlas["frames"].as_array().unwrap().len(), 2);
        assert_eq!(atlas["animations"]["Run"]["frames"], json!([0, 1]));
        assert_eq!((out.width, out.height), (8, 4));
    }
}
