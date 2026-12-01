//! Runs an export (`src/export/run.ts` and the `formats/` folder): draws each frame at an exact frame number on the CPU (so the
//! result never depends on how fast the computer is), feeds the encoder, and hands back the finished file or files. It is meant to
//! run on a worker thread: it reports progress as it goes and stops between frames when asked.

use crate::apng::encode_apng;
use crate::engines::{build_sheet_files, SheetJob};
use crate::gif::{build_palette, sample_frames, GifOptions, GifWriter};
use crate::plan::{frame_number, plan_export, plan_frames, Plan, MAX_SHEET_SIDE};
use crate::pngio::encode_png;
use crate::settings::{format_info, ExportSettings, RangeKind};
use crate::svg::{frame_svg_export, SvgOptions};
use anyhow::{anyhow, Result};
use fl_doc::jv::{f_or, list};
use fl_format::load::Blobs;
use fl_render::golden::Image;
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, RenderOptions, View};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

/// How far an export has got, in words a person can read.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub label: String,
}

/// What a finished export is: one file, or a set of files (a sprite sheet with its data).
#[derive(Clone, Debug)]
pub enum Output {
    File { name: String, bytes: Vec<u8> },
    Files { folder: String, files: Vec<(String, Vec<u8>)>, main: String },
}

#[derive(Debug)]
pub struct Made {
    pub output: Output,
    /// What the file could not keep, in plain words.
    pub notes: Vec<String>,
}

/// Why no file came out.
#[derive(Debug)]
pub enum Stop {
    /// The person pressed Cancel.
    Cancelled,
    /// Something plain-worded to show.
    Problem(String),
}

impl From<anyhow::Error> for Stop {
    fn from(e: anyhow::Error) -> Stop {
        Stop::Problem(e.to_string())
    }
}

pub struct RunCtx<'a> {
    pub doc: &'a Value,
    pub blobs: &'a Blobs,
    pub settings: &'a ExportSettings,
    /// The frame being looked at (for "This frame" and the stills).
    pub current_frame: usize,
    pub cancel: &'a AtomicBool,
    pub progress: &'a (dyn Fn(Progress) + Sync),
    /// Threads for drawing one frame (0 = this thread only).
    pub threads: u16,
}

/// How the page is painted behind the art.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    Doc,
    None,
    White,
}

/// Whether a page comes out see-through where the format can hold it: when "Transparent background" is ticked, and always when the
/// page has no background colour of its own.
pub fn wants_see_through(doc: &Value, transparent: bool) -> bool {
    transparent || doc.get("background").is_none_or(Value::is_null)
}

pub fn background_for(doc: &Value, transparent: bool, format_allows_alpha: bool) -> Back {
    if wants_see_through(doc, transparent) && format_allows_alpha {
        return Back::None;
    }
    if doc.get("background").and_then(Value::as_str).is_some_and(|b| !b.is_empty()) { Back::Doc } else { Back::White }
}

/// The document as an export draws it: reference layers are only there to help while drawing, so they are left out.
fn export_doc(doc: &Value, back: Back) -> Value {
    let mut d = doc.clone();
    if let Some(Value::Array(layers)) = d.get_mut("layers") {
        layers.retain(|l| !fl_doc::jv::truthy(l.get("reference")));
    }
    if back == Back::White && d.get("background").is_none_or(Value::is_null) {
        d["background"] = Value::String("#ffffff".into());
    }
    d
}

struct Drawer<'a> {
    doc: Value,
    blobs: &'a Blobs,
    opts: RenderOptions,
    scale: f64,
    cpu: CpuOptions,
    notes: std::sync::Mutex<Vec<String>>,
}

impl Drawer<'_> {
    fn draw(&self, frame: usize) -> Result<Image> {
        let (w, h) = (f_or(&self.doc, "width", 1.0), f_or(&self.doc, "height", 1.0));
        let scene = build_scene_blobs(&self.doc, self.blobs, frame as f64, &self.opts, &View::export(w, h, self.scale));
        if !scene.unsupported.is_empty() {
            let mut n = self.notes.lock().unwrap();
            for u in &scene.unsupported {
                let line = plain_note(u);
                if !n.contains(&line) {
                    n.push(line);
                }
            }
        }
        render_cpu(&scene, self.cpu)
    }
}

/// What the renderer could not draw yet, in plain words for the person who exported.
pub fn plain_note(unsupported: &str) -> String {
    match unsupported {
        "rig" => "Bones aren't in the new Frameling yet, so a layer that follows a bone is drawn where it rests.".to_string(),
        "layer effects" | "shape effects" | "folder effects" => "Effects (blur, shadow, glow and the like) are left out for now.".to_string(),
        "blend modes, effects, clipping or masks inside a symbol" => "Blend modes, masks and effects inside a symbol are left out for now.".to_string(),
        "bent (mesh) drawings" => "Drawings bent by bones are left out for now.".to_string(),
        other => format!("{} {} left out for now.", capitalise(other), if other.ends_with('s') { "are" } else { "is" }),
    }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn check(cancel: &AtomicBool) -> Result<(), Stop> {
    if cancel.load(Ordering::Relaxed) { Err(Stop::Cancelled) } else { Ok(()) }
}

/// Runs the export the settings ask for.
pub fn run_export(ctx: &RunCtx) -> Result<Made, Stop> {
    let st = ctx.settings;
    let plan = plan_export(ctx.doc, st, ctx.current_frame);
    if let Some(p) = &plan.problem {
        return Err(Stop::Problem(p.clone()));
    }
    let info = format_info(&st.format);
    let back = background_for(ctx.doc, st.transparent, info.alpha);
    let step = |done: usize, label: String| (ctx.progress)(Progress { done, total: plan.count, label });
    match st.format.as_str() {
        "svg" => {
            step(0, "Writing the drawing".into());
            let doc = export_doc(ctx.doc, back);
            let out = frame_svg_export(&doc, ctx.blobs, plan.range.start as f64, SvgOptions { scale: st.scale, transparent: back == Back::None });
            step(1, "Writing the drawing".into());
            return Ok(Made { output: Output::File { name: format!("{}.svg", plan.name), bytes: out.svg.into_bytes() }, notes: out.notes });
        }
        "png" | "pngseq" | "gif" | "apng" | "sheet" => {}
        other => return Err(Stop::Problem(format!("{} is not made by this version yet.", format_info(other).title))),
    }
    let drawer = Drawer {
        doc: export_doc(ctx.doc, back),
        blobs: ctx.blobs,
        opts: RenderOptions { background: back != Back::None, ..RenderOptions::default() },
        scale: st.scale,
        cpu: CpuOptions { threads: ctx.threads, quality: true },
        notes: Default::default(),
    };
    let frames = plan_frames(&plan);
    let out = make(ctx, &plan, &frames, &drawer, back, &step)?;
    Ok(Made { output: out, notes: drawer.notes.into_inner().unwrap() })
}

fn make(ctx: &RunCtx, plan: &Plan, frames: &[usize], drawer: &Drawer, back: Back, step: &dyn Fn(usize, String)) -> Result<Output, Stop> {
    let st = ctx.settings;
    let fps = f_or(ctx.doc, "fps", 12.0);
    match st.format.as_str() {
        "png" => {
            step(0, "Drawing the picture".into());
            check(ctx.cancel)?;
            let img = drawer.draw(frames[0])?;
            Ok(Output::File { name: format!("{}.png", plan.name), bytes: encode_png(&img)? })
        }
        "pngseq" => {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            for (i, f) in frames.iter().enumerate() {
                check(ctx.cancel)?;
                step(i, format!("Drawing frame {} of {}", i + 1, plan.count));
                let img = drawer.draw(*f)?;
                zip.start_file(format!("{}-{}.png", plan.name, frame_number(i, plan.count)), o).map_err(|e| anyhow!("zip: {e}"))?;
                zip.write_all(&encode_png(&img)?).map_err(|e| anyhow!("zip: {e}"))?;
            }
            step(plan.count, "Packing the zip".into());
            let bytes = zip.finish().map_err(|e| anyhow!("zip: {e}"))?.into_inner();
            Ok(Output::File { name: format!("{}.zip", plan.name), bytes })
        }
        "gif" => {
            let transparent = back == Back::None;
            // First look at a spread of frames to choose one set of colours for the whole GIF.
            let samples = sample_frames(plan.count, 24);
            let mut sampled: HashMap<usize, Image> = HashMap::new();
            for (k, i) in samples.iter().enumerate() {
                check(ctx.cancel)?;
                step(0, "Choosing colours".into());
                let _ = k;
                sampled.insert(*i, drawer.draw(frames[*i])?);
            }
            let pics: Vec<&[u8]> = samples.iter().map(|i| sampled[i].rgba.as_slice()).collect();
            let palette = build_palette(&pics, transparent);
            let first = sampled.get(&0).ok_or_else(|| anyhow!("no first frame"))?;
            let mut w = GifWriter::new(GifOptions { width: first.width, height: first.height, fps, r#loop: plan.r#loop, transparent, dither: st.dither }, palette, plan.count);
            for (i, f) in frames.iter().enumerate() {
                check(ctx.cancel)?;
                step(i, format!("Drawing frame {} of {}", i + 1, plan.count));
                match sampled.remove(&i) {
                    Some(img) => w.add_frame(&img.rgba),
                    None => w.add_frame(&drawer.draw(*f)?.rgba),
                }
            }
            step(plan.count, "Finishing up".into());
            Ok(Output::File { name: format!("{}.gif", plan.name), bytes: w.finish() })
        }
        "apng" => {
            let mut imgs = Vec::with_capacity(plan.count);
            for (i, f) in frames.iter().enumerate() {
                check(ctx.cancel)?;
                step(i, format!("Drawing frame {} of {}", i + 1, plan.count));
                imgs.push(drawer.draw(*f)?);
            }
            step(plan.count, "Finishing up".into());
            let refs: Vec<&Image> = imgs.iter().collect();
            Ok(Output::File { name: format!("{}.png", plan.name), bytes: encode_apng(&refs, fps, plan.r#loop)? })
        }
        "sheet" => {
            let mut imgs = Vec::with_capacity(plan.count);
            for (i, f) in frames.iter().enumerate() {
                check(ctx.cancel)?;
                step(i, format!("Drawing frame {} of {}", i + 1, plan.count));
                imgs.push(drawer.draw(*f)?);
            }
            step(plan.count, "Packing the sheet".into());
            check(ctx.cancel)?;
            let out = build_sheet_files(&SheetJob { doc: ctx.doc, sheet: &st.sheet, frames: imgs, range: (plan.range.start, plan.range.end), whole: st.range == RangeKind::All, clip_id: st.clip_id.as_deref(), scale: st.scale, name: &plan.name, max_side: MAX_SHEET_SIDE })?;
            let folder = out.main.trim_end_matches(".png").to_string();
            Ok(Output::Files { folder, files: out.files, main: out.main })
        }
        _ => Err(Stop::Problem("That kind of export is not made by this version yet.".into())),
    }
}

/// Where each file of an output goes, under `dir` (a sprite sheet gets its own folder).
pub fn write_output(made: &Made, dir: &std::path::Path, name_override: Option<&str>) -> std::io::Result<Vec<std::path::PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let mut written = Vec::new();
    match &made.output {
        Output::File { name, bytes } => {
            let p = dir.join(name_override.unwrap_or(name));
            std::fs::write(&p, bytes)?;
            written.push(p);
        }
        Output::Files { files, .. } => {
            for (name, bytes) in files {
                let p = dir.join(name);
                std::fs::write(&p, bytes)?;
                written.push(p);
            }
        }
    }
    Ok(written)
}

/// How many layers a document has, for progress words.
pub fn layer_count(doc: &Value) -> usize {
    list(doc, "layers").len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_could_not_be_drawn_is_said_plainly() {
        assert!(plain_note("rig").starts_with("Bones aren't in the new Frameling yet"));
        assert_eq!(plain_note("text shapes"), "Text shapes are left out for now.");
        assert_eq!(plain_note("particle"), "Particle is left out for now.");
    }
}
