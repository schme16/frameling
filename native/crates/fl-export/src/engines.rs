//! The data files each engine wants next to a sprite sheet, and the step that turns rendered frames into the finished set of files
//! (`src/export/engines.ts`). This build writes the generic JSON, Phaser and PixiJS files and the bare picture; Unity, Godot and
//! the web page, with Unity and Godot's sheet, are in `engines_more`.

use crate::clip_play::direction_name;
use crate::engines_more::{css_id, css_prefix, css_preview_page, css_sprites, godot_atlas_texture, godot_node_name, godot_resource_path, godot_scene, godot_sprite_frames, godot_texture_path, unity_sheet, Data as MoreData, UNITY_ASMDEF, UNITY_ASMDEF_NAME, UNITY_SCRIPT, UNITY_SCRIPT_NAME};
use crate::pack::At;
use crate::plan::{sheet_name, slug};
use crate::pngio::encode_png;
use crate::settings::{Content, JsonStyle, Layout as LayoutKind, SheetSettings};
use crate::sheet::*;
use crate::slices::{self as sl, ExportSlice};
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
pub(crate) struct Uniquer {
    used: HashSet<String>,
}

impl Uniquer {
    pub(crate) fn take(&mut self, name: &str) -> String {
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

/// Phaser 3 animations, the shape `this.anims.fromJSON` and `this.load.animation` read. `as_` makes them for a slice that moves:
/// the animation's name, and the frame name for each exported frame.
fn phaser_animations(d: &SheetData, texture_key: &str, native_bounce: bool, as_: Option<(&dyn Fn(&Animation) -> String, &dyn Fn(usize) -> String)>) -> Vec<Value> {
    d.animations
        .iter()
        .map(|a| {
            let bounce = if native_bounce && (a.r#loop || a.repeat.is_some_and(|r| r != 0.0)) { a.bounce.as_ref() } else { None };
            let native = bounce.is_none() && !a.r#loop && a.repeat.is_some_and(|r| r != 0.0) && a.pass.is_some() && !a.direction.is_some_and(|x| direction_name(x).starts_with("pingpong"));
            let frames: &[usize] = if let Some(b) = bounce { &b.leg } else if native { a.pass.as_ref().unwrap() } else { &a.frames };
            let repeat: f64 = if a.r#loop { -1.0 } else if let Some(b) = bounce { b.trips - 1.0 } else if native { a.repeat.unwrap() - 1.0 } else { 0.0 };
            let names: Vec<Value> = match &as_ {
                Some((_, frame_name)) => frames.iter().map(|f| json!(frame_name(*f))).collect(),
                None => expanded_names(frames, d),
            };
            json!({
                "key": match &as_ { Some((key, _)) => key(a), None => a.name.clone() },
                "type": "frame",
                "frames": names.into_iter().map(|f| json!({"key": texture_key, "frame": f})).collect::<Vec<_>>(),
                "frameRate": jn(a.fps),
                "repeat": jn(repeat),
                "delay": 0,
                "yoyo": bounce.is_some(),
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
    /// The name was typed for this export, so the files are called just that.
    pub typed_name: bool,
    pub max_side: u32,
    /// A drawing made only of pixels: CSS and Unity are told, and Godot's scene filters it hard.
    pub pixel_art: bool,
    /// Let Godot bounce a back and forth clip that loops itself.
    pub native_bounce: bool,
    /// Slices of the sprite, in pixels of the exported picture (`slices::slices_for_export`). They are written next to the frames.
    pub slices: &'a [ExportSlice],
    /// The box to cut each frame to when the sheet trims, worked out from the art alone (None = from the frame's own see-through edges).
    pub boxes: Option<Vec<Rect>>,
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
    let Cells { mut cells, cell_of_frame } = build_cells_boxed(&job.frames, job.boxes.as_deref(), trim, sheet.dedupe && !separate, &cuts);
    let slices = job.slices;
    // Slices are measured on whole frames: the first, and each frame where a slice that moves has a key. Those stay whole on the sheet.
    let mut whole_frames: Vec<usize> = if slices.is_empty() { Vec::new() } else { vec![0] };
    for sx in slices.iter().filter(|x| sl::moves(x)) {
        for k in sl::slice_keys(sx) {
            let f = (k.frame.max(0.0) as usize).min(job.frames.len().saturating_sub(1));
            if !whole_frames.contains(&f) {
                whole_frames.push(f);
            }
        }
    }
    for f in whole_frames {
        if let (Some(&ci), Some(img)) = (cell_of_frame.get(f), job.frames.get(f)) {
            if let Some(cell) = cells.get_mut(ci) {
                cell.image = img.clone();
                cell.trim = Rect { x: 0, y: 0, w: img.width, h: img.height };
            }
        }
    }
    let names = if separate { separate_sprite_names(start, end, &clips, &markers) } else { animation_cell_names(&animations, &cell_of_frame, cells.len()) };
    let too_big = format!("The sheet would be bigger than {} pixels on a side. Try a smaller size, trimming, or exporting one clip at a time.", job.max_side);
    write_sheet(job, Ready { cells, cell_of_frame, animations, names, cell_fps: None, godot_files: None, too_big })
}

/// Cells, animations and names, worked out and waiting to be laid out and written for an engine.
pub(crate) struct Ready {
    pub cells: Vec<Cell>,
    pub cell_of_frame: Vec<usize>,
    pub animations: Vec<Animation>,
    pub names: Vec<String>,
    /// Each cell's own speed, when they come from artboards that play at different rates.
    pub cell_fps: Option<Vec<f64>>,
    /// What Godot's file for each separate sprite is called (None: the sheet's name, then the sprite's).
    pub godot_files: Option<Vec<String>>,
    /// What to say when it doesn't fit on one picture.
    pub too_big: String,
}

/// Lays the cells out and writes the files for the chosen engine: the half a single drawing and packed artboards share.
pub(crate) fn write_sheet(job: &SheetJob, ready: Ready) -> Result<SheetFiles> {
    let Ready { cells, cell_of_frame, animations, names, cell_fps, godot_files, too_big } = ready;
    let sheet = job.sheet;
    let slices = job.slices;
    let (start, end) = job.range;
    let separate = sheet.content == Content::Separate;
    let engine = sheet.engine_id();
    let clips = list(job.doc, "clips");
    let fps = f_or(job.doc, "fps", 12.0);
    let doc_name = fl_doc::jv::s(job.doc, "name").unwrap_or("");
    let own = if job.typed_name { job.name.to_string() } else { sheet_name(job.name, "sprites") };
    let texture_path = godot_texture_path(&sheet.godot_path, &format!("{own}.png"));
    let godot_base = texture_path.rsplit('/').next().map(|f| match f.rfind('.') { Some(i) => f[..i].to_string(), None => f.to_string() }).unwrap_or_default();
    let base = if engine == "godot" && !godot_base.is_empty() { godot_base } else { own };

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
    let too_big = || anyhow!("{too_big}");
    let layout = layout.ok_or_else(too_big)?;
    if layout.width > job.max_side || layout.height > job.max_side {
        return Err(too_big());
    }
    let image = format!("{base}.png");
    let mut files = vec![(image.clone(), encode_png(&compose_sheet(&cells, &layout))?)];
    let d = SheetData { image: &image, layout: &layout, cells: &cells, cell_of_frame: &cell_of_frame, animations: &animations, names: &names };
    let s_names = sl::slice_names(slices, &names, &|n| safe_name(n, "slice"));
    let at0 = layout.positions.get(cell_of_frame.first().copied().unwrap_or(0)).copied().unwrap_or(At { x: 0, y: 0 });
    // Where an exported frame sits on the sheet (the one that holds a key of a moving slice).
    let last_frame = cell_of_frame.len().saturating_sub(1);
    let at_frame = |frame: usize| -> At { layout.positions.get(cell_of_frame.get(frame.min(last_frame)).copied().unwrap_or(0)).copied().unwrap_or(at0) };
    let key_names = sl::slice_key_names(slices, &s_names, &names);
    let frame_count = cell_of_frame.len();
    let generic_json = || {
        let mut a = build_atlas(&AtlasInput { image: &image, layout: &layout, cells: &cells, cell_of_frame: &cell_of_frame, animations: &animations, fps, scale: job.scale, frame_count, names: &names, hash: sheet.json_style == JsonStyle::Hash, cell_fps: cell_fps.as_deref() });
        if !slices.is_empty() {
            if let Some(m) = a.get_mut("meta").and_then(Value::as_object_mut) {
                m.insert("slices".into(), sl::slice_meta(slices, &s_names));
            }
        }
        a
    };
    match engine {
        "json" => files.push((format!("{base}.json"), json_text(&generic_json()))),
        "phaser" => {
            let (mut frames, mut meta) = hash_atlas(&d, Vec::new());
            if !slices.is_empty() {
                frames.extend(sl::slice_frames(slices, &s_names, &at_frame, "pivot", &key_names));
                meta.insert("slices".into(), sl::slice_meta(slices, &s_names));
            }
            files.push((format!("{base}.json"), json_text(&json!({"frames": frames, "meta": meta}))));
            // A slice that moves has an animation for each clip: its sprite on each frame of the clip, in the clip's order.
            let mut anims = phaser_animations(&d, &base, job.native_bounce, None);
            for (i, sx) in slices.iter().enumerate().filter(|(_, x)| sl::moves(x)) {
                let idx = sl::key_index_per_frame(sx, frame_count);
                let key_of = |a: &Animation| sl::slice_animation_name(&s_names[i], &a.name);
                let frame_name = |f: usize| key_names[i][idx[f.min(frame_count.saturating_sub(1))]].clone();
                let own: Vec<Animation> = animations.iter().filter(|a| sl::belongs(sx, &a.frames)).cloned().collect();
                let d = SheetData { animations: &own, ..d };
                anims.extend(phaser_animations(&d, &base, job.native_bounce, Some((&key_of, &frame_name))));
            }
            if !anims.is_empty() {
                files.push((format!("{base}-anims.json"), json_text(&json!({"anims": anims, "globalTimeScale": 1}))));
            }
        }
        "pixi" => {
            let mut sheet_json = pixi_sheet(&d);
            if !slices.is_empty() {
                if let Some(f) = sheet_json.get_mut("frames").and_then(Value::as_object_mut) {
                    f.extend(sl::slice_frames(slices, &s_names, &at_frame, "anchor", &key_names));
                }
                if let Some(m) = sheet_json.get_mut("meta").and_then(Value::as_object_mut) {
                    m.insert("slices".into(), sl::slice_meta(slices, &s_names));
                }
            }
            // A slice that moves has an animation for each clip: its sprite on each frame of the clip, in the clip's order.
            let mut tracks = Map::new();
            let mut info = Map::new();
            for (i, sx) in slices.iter().enumerate().filter(|(_, x)| sl::moves(x)) {
                for a in animations.iter().filter(|a| sl::belongs(sx, &a.frames)) {
                    let key = sl::slice_animation_name(&s_names[i], &a.name);
                    tracks.insert(key.clone(), json!(sl::slice_track(sx, &key_names[i], frame_count, Some(&a.frames))));
                    let mut m = Map::new();
                    m.insert("fps".into(), jn(a.fps));
                    m.insert("loop".into(), json!(a.r#loop));
                    m.insert("animationSpeed".into(), jn((a.fps / 60.0 * 10000.0 + 0.5).floor() / 10000.0));
                    for (k, v) in play_extras(a) {
                        m.insert(k.into(), v);
                    }
                    info.insert(key, Value::Object(m));
                }
            }
            if !tracks.is_empty() {
                if let Some(anims) = sheet_json.get_mut("animations").and_then(Value::as_object_mut) {
                    anims.extend(tracks);
                }
                if let Some(per) = sheet_json.pointer_mut("/meta/frameling/animations").and_then(Value::as_object_mut) {
                    per.extend(info);
                }
            }
            files.push((format!("{base}.json"), json_text(&sheet_json)));
        }
        "unity" => {
            let md = MoreData { image: &image, layout: &layout, cells: &cells, cell_of_frame: &cell_of_frame, animations: &animations, names: &names };
            let mut u = unity_sheet(&md, job.pixel_art);
            if !slices.is_empty() {
                // Slices are sprites too: their own rect, pivot and border. A slice that moves gets a clip for each of your clips: its
                // sprite on each step of the clip, in the clip's order, held as long as the key lasts.
                let mut clips_out: Vec<Value> = Vec::new();
                for (i, sx) in slices.iter().enumerate().filter(|(_, x)| sl::moves(x)) {
                    for a in animations.iter().filter(|a| sl::belongs(sx, &a.frames)) {
                        let (frames, holds) = sl::slice_runs(sx, &key_names[i], frame_count, Some(&a.frames));
                        let mut m = Map::new();
                        m.insert("name".into(), json!(sl::slice_animation_name(&s_names[i], &a.name)));
                        m.insert("fps".into(), jn(a.fps));
                        m.insert("loop".into(), json!(a.r#loop));
                        for (k, v) in play_extras(a) {
                            m.insert(k.into(), v);
                        }
                        m.insert("frames".into(), json!(frames));
                        m.insert("holds".into(), json!(holds));
                        clips_out.push(Value::Object(m));
                    }
                }
                if let Some(f) = u.get_mut("frames").and_then(Value::as_array_mut) {
                    f.extend(sl::unity_slices(slices, &s_names, &at_frame, layout.height as f64, &key_names));
                }
                if let Some(a) = u.get_mut("animations").and_then(Value::as_array_mut) {
                    a.extend(clips_out);
                }
            }
            files.push((format!("{base}.json"), json_text(&u)));
            if sheet.unity_script {
                files.push((UNITY_SCRIPT_NAME.to_string(), UNITY_SCRIPT.as_bytes().to_vec()));
                files.push((UNITY_ASMDEF_NAME.to_string(), UNITY_ASMDEF.as_bytes().to_vec()));
            }
        }
        "css" => {
            let md = MoreData { image: &image, layout: &layout, cells: &cells, cell_of_frame: &cell_of_frame, animations: &animations, names: &names };
            let mut css = css_sprites(&md, &base, job.pixel_art, separate);
            if !slices.is_empty() {
                css += &sl::css_slice_rules(&css_prefix(&base), &image, &base, slices, &s_names, &at_frame, job.pixel_art, &css_id);
                // A 9-patch is its own small picture, cut from the slice's first frame (kept whole on the sheet), because border-image
                // takes a whole picture.
                for (i, sx) in slices.iter().enumerate() {
                    let whole = cell_of_frame.get(sx.home).and_then(|&c| cells.get(c)).map(|c| &c.image);
                    if let (true, Some(frame)) = (sx.center.is_some(), whole) {
                        let r = Rect { x: sx.x as u32, y: sx.y as u32, w: sx.w as u32, h: sx.h as u32 };
                        files.push((sl::css_nine_file(&base, &s_names[i]), encode_png(&crop_image(frame, r))?));
                    }
                }
            }
            files.push((format!("{base}.css"), css.into_bytes()));
            files.push((format!("{base}.html"), css_preview_page(&md, &base, &format!("{base}.css"), doc_name, job.pixel_art, separate).into_bytes()));
        }
        "godot" => {
            let md = MoreData { image: &image, layout: &layout, cells: &cells, cell_of_frame: &cell_of_frame, animations: &animations, names: &names };
            if separate {
                for (i, c) in cells.iter().enumerate() {
                    let file = godot_files.as_ref().map_or_else(|| format!("{base}-{}.tres", slug(&names[i], "sprite")), |f| format!("{}.tres", f[i]));
                    files.push((file, godot_atlas_texture(&texture_path, c, layout.positions[i]).into_bytes()));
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
                if !slices.is_empty() {
                    let clips_t: Vec<(String, Vec<usize>, bool)> = animations.iter().map(|a| (a.name.clone(), a.frames.clone(), a.r#loop)).collect();
                    let t = sl::SliceTrack { fps, frames: frame_count, clips: clips_t };
                    files.push((format!("{base}-slices.tscn"), sl::godot_slices_scene(&texture_path, slices, &s_names, &at_frame, job.pixel_art, Some(&t)).into_bytes()));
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
        files.push((format!("{base}.json"), json_text(&generic_json())));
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
        let out = build_sheet_files(&SheetJob { slices: &[], doc: &d, typed_name: false, sheet: &sheet, frames, range: (0, 1), whole: true, clip_id: None, scale: 1.0, name: "Hero run", max_side: 4096, pixel_art: false, native_bounce: false, boxes: None }).unwrap();
        assert_eq!(out.files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["hero-run.png", "hero-run.json"]);
        let atlas: Value = serde_json::from_slice(&out.files[1].1).unwrap();
        assert_eq!(atlas["frames"].as_array().unwrap().len(), 2);
        assert_eq!(atlas["animations"]["Run"]["frames"], json!([0, 1]));
        assert_eq!((out.width, out.height), (8, 4));
    }
}
