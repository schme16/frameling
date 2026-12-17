//! "Pack artboards into one sprite sheet" (`src/artboards/pack.ts`, and `atlasFiles` in `export.ts`): every frame of every chosen artboard
//! on one picture, with a JSON atlas whose animations are the artboards (and their clips, as "artboard/clip"). `pack_artboard_atlas` is
//! pure (rendered frames in, picture and JSON out) and is held to `goldens/exportcmds/atlas.json.gz`; `atlas_files` draws the frames.

use crate::plan::{file_safe, MAX_SHEET_SIDE};
use crate::pngio::encode_png;
use crate::run::{draw_frames, Progress, RunCtx, Stop};
use crate::settings::{ExportSettings, RangeKind};
use crate::sheet::{build_atlas, build_cells, compose_sheet, layout_cells, layout_packed, playing, Animation, AtlasInput, Cell, GridOpts};
use fl_doc::boards::{artboard_doc, export_name_of};
use fl_doc::jv::{f_or, list, s_or_empty};
use fl_format::load::Blobs;
use fl_render::golden::Image;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;

/// One artboard's rendered frames.
pub struct ArtboardFrames {
    pub name: String,
    pub frames: Vec<Image>,
    pub clips: Vec<Value>,
    /// How fast this artboard plays (None = `PackOptions::fps`).
    pub fps: Option<f64>,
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
        let own = build_cells(&set.frames, trim, true, &HashSet::new());
        let base = cells.len();
        let many = own.cells.len() > 1;
        for (i, c) in own.cells.into_iter().enumerate() {
            cells.push(c);
            names.push(if many { format!("{}/{i}", set.name) } else { set.name.clone() });
            cell_fps.push(rate);
        }
        cell_of_frame.extend(own.cell_of_frame.iter().map(|k| base + k));
        let n = set.frames.len();
        animations.push(Animation { name: set.name.clone(), fps: rate, r#loop: true, frames: (0..n).map(|i| first + i).collect(), direction: None, repeat: None, pass: None, clip: None, bounce: None });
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
            animations.push(an);
        }
    }
    let padding = o.padding.unwrap_or(1);
    let layout = if trim {
        layout_packed(&cells, padding, o.pot, 0, o.max_side)
    } else {
        Some(layout_cells(&cells, &GridOpts { columns: 0, padding, pot: o.pot, extrude: 0 }))
    };
    let too_big = || format!("Everything together doesn't fit on one {} pixel picture. Try a smaller size, or fewer artboards.", o.max_side);
    let Some(layout) = layout else { return Err(too_big()) };
    if layout.width > o.max_side || layout.height > o.max_side {
        return Err(too_big());
    }
    let image = compose_sheet(&cells, &layout);
    let json = build_atlas(&AtlasInput { image: &o.image, layout: &layout, cells: &cells, cell_of_frame: &cell_of_frame, animations: &animations, fps: o.fps, scale: o.scale, frame_count: cell_of_frame.len(), names: &names, hash: true, cell_fps: Some(&cell_fps) });
    Ok(Packed { image, json, names })
}

/// What an atlas export is made from.
pub struct AtlasJob<'a> {
    pub root: &'a Value,
    pub ids: &'a [String],
    pub blobs: &'a Blobs,
    pub scale: f64,
    pub transparent: bool,
    pub pot: bool,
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

/// Draws every frame of each artboard and packs them onto one sheet with a JSON atlas: the files, and which one to show afterwards.
pub fn atlas_files(job: &AtlasJob) -> Result<(Vec<(String, Vec<u8>)>, String), Stop> {
    let total = frames_in(job.root, job.ids);
    let mut sets = Vec::new();
    let mut done = 0usize;
    for id in job.ids {
        let doc = artboard_doc(job.root, id);
        let name = export_name_of(job.root, id);
        let st = ExportSettings { format: "png".into(), range: RangeKind::All, scale: job.scale, transparent: job.transparent, ..Default::default() };
        let base = done;
        let report = |p: Progress| (job.progress)(Progress { done: base + p.done, total, label: format!("Drawing {name}, frame {} of {}", p.done + 1, p.total) });
        let (_, frames) = draw_frames(&RunCtx { doc: &doc, blobs: job.blobs, settings: &st, current_frame: 0, cancel: job.cancel, progress: &report, threads: job.threads })?;
        done += frames.len();
        sets.push(ArtboardFrames {
            name,
            frames: frames.into_iter().map(|f| Image { width: f.width, height: f.height, rgba: f.rgba }).collect(),
            clips: list(&doc, "clips").to_vec(),
            fps: Some(f_or(&doc, "fps", 12.0)),
        });
    }
    (job.progress)(Progress { done: total, total, label: "Packing the sheet".into() });
    let base = job.name.clone().unwrap_or_else(|| format!("{}-atlas", file_safe(s_or_empty(job.root, "name"), "Drawing")));
    let o = PackOptions { fps: f_or(job.root, "fps", 12.0), scale: job.scale, trim: None, padding: None, pot: job.pot, max_side: MAX_SHEET_SIDE, image: format!("{base}.png") };
    let packed = pack_artboard_atlas(&sets, &o).map_err(Stop::Problem)?;
    let json = serde_json::to_string_pretty(&packed.json).map_err(|e| Stop::Problem(e.to_string()))?;
    Ok((vec![(format!("{base}.png"), encode_png(&packed.image)?), (format!("{base}.json"), json.into_bytes())], format!("{base}.png")))
}
