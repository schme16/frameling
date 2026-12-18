//! Runs an export (`src/export/run.ts` and the `formats/` folder): draws each frame at an exact frame number on the CPU (so the
//! result never depends on how fast the computer is), feeds the encoder, and hands back the finished file or files. It is meant to
//! run on a worker thread: it reports progress as it goes and stops between frames when asked.

use crate::apng::encode_apng;
use crate::contact::Sheet;
use crate::icons::{build_icns, build_ico, favicon_html, favicon_manifest, favicon_readme, fit_of, fit_rect, plan_favicon, plan_icons};
use crate::engines::{build_sheet_files, SheetJob};
use crate::gif::{build_palette, sample_frames, GifOptions, GifWriter};
use crate::layer_export::LayerSet;
use crate::plan::{frame_number, plan_export, plan_frames, slug, typed_name, Plan, MAX_SHEET_SIDE};
use crate::pngio::encode_png;
use crate::settings::{format_info, ExportSettings, RangeKind, SheetSettings};
use crate::sheet::{crop_image, Rect};
use crate::visible::{even_box, union, visible_box_of, CORNER};
use crate::stills::{build_animated_webp, encode_jpeg, encode_webp_still, jpeg_quality_of, webp_delays, webp_lossless_of, webp_quality_of, WebpFrameIn, WebpOut};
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
    /// Layers as the pictures: picture N is layer N on its own, so `doc` is only looked at for the page.
    layers: Option<&'a LayerSet<'a>>,
    back: Back,
    blobs: &'a Blobs,
    opts: RenderOptions,
    scale: f64,
    /// The size of the picture: the plan's (a video's is even, so a spare row or column is background).
    size: (u32, u32),
    cpu: CpuOptions,
    notes: std::sync::Mutex<Vec<String>>,
    /// Every picture is cut to this box (the one that fits every frame of an animation, from "Trim to what's visible").
    crop: Option<Rect>,
}

impl Drawer<'_> {
    fn draw(&self, frame: usize) -> Result<Image> {
        let img = self.draw_view(frame, &self.full_view())?;
        Ok(match self.crop {
            Some(r) => crop_image(&img, r),
            None => img,
        })
    }

    fn full_view(&self) -> View {
        View { width: self.size.0, height: self.size.1, transform: [self.scale, 0.0, 0.0, self.scale, 0.0, 0.0] }
    }

    /// The whole frame, and the box around its art. The art is judged on the layers that are showing with no page behind them, so a painted
    /// background never counts as something to keep.
    fn draw_with_box(&self, frame: usize) -> Result<(Image, Option<Rect>)> {
        let view = self.full_view();
        let img = self.draw_view(frame, &view)?;
        let art = if self.back == Back::None { visible_box_of(&img) } else { visible_box_of(&self.render(frame, &view, &RenderOptions { background: false, ..self.opts })?) };
        Ok((img, art))
    }

    /// The frame cut to the box around its own art. A frame with nothing visible comes out as one pixel, and says so.
    fn draw_own(&self, frame: usize, label: &str) -> Result<Image> {
        let (img, art) = self.draw_with_box(frame)?;
        if art.is_none() {
            self.note(format!("{label} has nothing visible in it, so it came out as a 1 pixel picture."));
        }
        Ok(crop_image(&img, art.unwrap_or(CORNER)))
    }

    fn note(&self, line: String) {
        let mut n = self.notes.lock().unwrap();
        if !n.contains(&line) {
            n.push(line);
        }
    }

    /// The frame drawn into any view: a small picture on a contact sheet, or an icon's size.
    fn draw_view(&self, frame: usize, view: &View) -> Result<Image> {
        self.render(frame, view, &self.opts)
    }

    fn render(&self, frame: usize, view: &View, opts: &RenderOptions) -> Result<Image> {
        let scene = match self.layers {
            Some(set) => build_scene_blobs(&export_doc(&set.doc_of(frame), self.back), self.blobs, set.frame as f64, opts, view),
            None => build_scene_blobs(&self.doc, self.blobs, frame as f64, opts, view),
        };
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

    /// The frame in a box of any shape (square for icons), as large as it fits (or fills), the margins painted like the page.
    fn draw_box(&self, frame: usize, width: u32, height: u32, fit: crate::icons::Fit, back: Back) -> Result<Image> {
        let (dw, dh) = (f_or(&self.doc, "width", 1.0), f_or(&self.doc, "height", 1.0));
        let b = fit_rect(dw, dh, width as f64, height as f64, fit);
        let inner = self.draw_view(frame, &View { width: b.width, height: b.height, transform: [b.scale, 0.0, 0.0, b.scale, 0.0, 0.0] })?;
        if b.width == width && b.height == height {
            return Ok(inner);
        }
        let paper: [u8; 4] = match back {
            Back::White => [255, 255, 255, 255],
            Back::Doc => self.doc.get("background").and_then(Value::as_str).and_then(fl_doc::colour::parse_hex).unwrap_or([255, 255, 255, 255]),
            Back::None => [0, 0, 0, 0],
        };
        let mut out = Image { width, height, rgba: paper.iter().copied().cycle().take(width as usize * height as usize * 4).collect() };
        for row in 0..inner.height as i64 {
            let y = row + b.y;
            if y < 0 || y >= height as i64 {
                continue;
            }
            let (x0, x1) = ((-b.x).max(0), (inner.width as i64).min(width as i64 - b.x));
            if x1 <= x0 {
                continue;
            }
            let from = (row as usize * inner.width as usize + x0 as usize) * 4;
            let to = (y as usize * width as usize + (x0 + b.x) as usize) * 4;
            let n = (x1 - x0) as usize * 4;
            out.rgba[to..to + n].copy_from_slice(&inner.rgba[from..from + n]);
        }
        Ok(out)
    }
}

/// What the renderer could not draw yet, in plain words for the person who exported.
pub fn plain_note(unsupported: &str) -> String {
    match unsupported {
        "blend modes, effects, clipping or masks inside a symbol" => "Blend modes, masks and effects inside a symbol are left out for now.".to_string(),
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

/// Lets the picture caches give back what a big frame made them keep, when an export is over (however it ends).
struct Relax;
impl Drop for Relax {
    fn drop(&mut self) {
        fl_render::cache::relax();
    }
}

/// Runs the export the settings ask for.
pub fn run_export(ctx: &RunCtx) -> Result<Made, Stop> {
    run_with(ctx, None)
}

/// The same with a set of layers as the pictures, one each: `ctx.doc` is the set's own `strip`.
pub(crate) fn run_layers(ctx: &RunCtx, set: &LayerSet) -> Result<Made, Stop> {
    run_with(ctx, Some(set))
}

fn run_with(ctx: &RunCtx, layers: Option<&LayerSet>) -> Result<Made, Stop> {
    let _relax = Relax;
    let st = ctx.settings;
    let mut plan = plan_export(ctx.doc, st, ctx.current_frame);
    if let Some(p) = &plan.problem {
        return Err(Stop::Problem(p.clone()));
    }
    let count = plan.count;
    let info = format_info(&st.format);
    // A WebM can only be see-through when this computer has a codec that carries it.
    if st.format == "prores" {
        crate::video::prores_support().map_err(Stop::Problem)?;
    }
    let video_support = if info.video && matches!(st.format.as_str(), "mp4" | "webm") {
        Some(crate::video::support(&st.format, st.webm_codec.as_deref().unwrap_or("av1"), st.transparent).map_err(Stop::Problem)?)
    } else {
        None
    };
    let alpha_ok = video_support.as_ref().map_or(info.alpha, |v| st.format == "webm" && v.alpha);
    let back = background_for(ctx.doc, st.transparent, alpha_ok);
    let step = |done: usize, label: String| (ctx.progress)(Progress { done, total: count, label });
    match st.format.as_str() {
        "svg" => {
            step(0, "Writing the drawing".into());
            let doc = export_doc(ctx.doc, back);
            let out = frame_svg_export(&doc, ctx.blobs, plan.range.start as f64, SvgOptions { scale: st.scale, transparent: back == Back::None });
            step(1, "Writing the drawing".into());
            return Ok(Made { output: Output::File { name: format!("{}.svg", plan.name), bytes: out.svg.into_bytes() }, notes: out.notes });
        }
        "lottie" => {
            step(0, "Writing the animation".into());
            let doc = export_doc(ctx.doc, back);
            let opts = crate::lottie_build::LottieOptions {
                range: Some((plan.range.start as f64, plan.range.end as f64)),
                transparent: back == Back::None,
                pictures: match st.lottie_pictures.as_deref() {
                    Some("sharp") => crate::lottie_build::PictureLook::Sharp,
                    Some("small") => crate::lottie_build::PictureLook::Small,
                    _ => crate::lottie_build::PictureLook::Balanced,
                },
                soft_as_pictures: st.lottie_soft.as_deref() == Some("pictures"),
                order: plan.order.clone(),
            };
            let out = crate::lottie_build::lottie_export(&doc, ctx.blobs, &opts);
            let name = if st.lottie_file.as_deref() == Some("dotlottie") {
                let version = if st.dot_lottie_version == Some(1.0) { 1 } else { 2 };
                let bytes = crate::dotlottie::dot_lottie_bytes(&out.data, &crate::dotlottie::DotLottieOptions { generator: "Frameling".into(), r#loop: plan.r#loop, version });
                step(1, "Writing the animation".into());
                return Ok(Made { output: Output::File { name: format!("{}.lottie", plan.name), bytes }, notes: out.notes });
            } else {
                format!("{}.json", plan.name)
            };
            step(1, "Writing the animation".into());
            return Ok(Made { output: Output::File { name, bytes: crate::lottie::js(&out.data).into_bytes() }, notes: out.notes });
        }
        "pdf" | "ai" => {
            let ai = st.format == "ai";
            let how = crate::settings::ai_frames_of(st);
            let doc = export_doc(ctx.doc, back);
            let frames = plan_frames(&plan);
            let background = if back == Back::None { None } else { Some(doc.get("background").and_then(Value::as_str).filter(|b| !b.is_empty()).unwrap_or("#ffffff").to_string()) };
            let title = Some(doc_name_of(ctx.doc)).filter(|n| !n.is_empty()).unwrap_or("Untitled").to_string();
            let total = plan.count;
            let crisp = is_crisp(ctx.doc);
            if ai && how == "files" {
                // Each frame as an Illustrator file of its own, together in a zip.
                let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
                let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
                let mut notes: Vec<String> = Vec::new();
                for (i, frame) in frames.iter().enumerate() {
                    if ctx.cancel.load(std::sync::atomic::Ordering::Relaxed) {
                        return Err(Stop::Cancelled);
                    }
                    step(i, format!("Writing frame {} of {}", i + 1, plan.count));
                    let one = crate::pdf::PdfOptions { frames: vec![*frame], scale: st.scale, background: background.clone(), title: title.clone(), crisp, threads: ctx.threads, native: true, ai: true };
                    let out = crate::pdf::write_pdf(&doc, ctx.blobs, &one, &|_| {});
                    for n in out.notes {
                        if !notes.contains(&n) {
                            notes.push(n);
                        }
                    }
                    let _ = zip.start_file(format!("{}-{}.ai", plan.name, frame_number(i, plan.count)), o);
                    let _ = std::io::Write::write_all(&mut zip, &out.bytes);
                }
                step(plan.count, "Packing the zip".into());
                let bytes = zip.finish().map(|c| c.into_inner()).unwrap_or_default();
                return Ok(Made { output: Output::File { name: format!("{}.zip", plan.name), bytes }, notes });
            }
            // Illustrator's own data (real layers and artboards) goes in unless each frame is to stay a PDF page.
            let native = ai && how != "pages";
            step(0, "Writing the pages".into());
            let out = crate::pdf::write_pdf(&doc, ctx.blobs, &crate::pdf::PdfOptions { frames, scale: st.scale, background, title, crisp, threads: ctx.threads, native, ai }, &|i| (ctx.progress)(Progress { done: i + 1, total, label: format!("Writing page {} of {total}", i + 1) }));
            return Ok(Made { output: Output::File { name: format!("{}.{}", plan.name, if ai { "ai" } else { "pdf" }), bytes: out.bytes }, notes: out.notes });
        }
        "psd" => {
            step(0, "Drawing every layer".into());
            let doc = export_doc(ctx.doc, back);
            let out = crate::psd::psd_file(&doc, ctx.blobs, &crate::psd::PsdOptions { frame: plan.range.start, scale: st.scale, background: back, threads: ctx.threads })?;
            step(1, "Writing the file".into());
            return Ok(Made { output: Output::File { name: format!("{}.psd", plan.name), bytes: out.bytes }, notes: out.notes });
        }
        "svganim" => {
            step(0, "Writing the animation".into());
            let doc = export_doc(ctx.doc, back);
            let opts = crate::svg_anim::AnimatedSvgOptions { range: Some((plan.range.start, plan.range.end)), order: plan.order.clone(), scale: st.scale, transparent: back == Back::None, r#loop: plan.r#loop };
            let out = crate::svg_anim::animated_svg_export(&doc, ctx.blobs, &opts);
            step(1, "Writing the animation".into());
            return Ok(Made { output: Output::File { name: format!("{}.svg", plan.name), bytes: out.svg.into_bytes() }, notes: out.notes });
        }
        "png" | "pngseq" | "gif" | "apng" | "sheet" | "jpeg" | "webp" | "contact" | "icons" | "favicon" | "stickers" | "mp4" | "webm" | "prores" => {}
        other => return Err(Stop::Problem(format!("Frameling can't make {} here.", format_info(other).title))),
    }
    let mut drawer = Drawer {
        doc: export_doc(ctx.doc, back),
        layers,
        back,
        blobs: ctx.blobs,
        opts: RenderOptions { background: back != Back::None, ..RenderOptions::default() },
        scale: st.scale,
        size: (plan.width, plan.height),
        cpu: CpuOptions { threads: ctx.threads, quality: true },
        notes: Default::default(),
        crop: None,
    };
    let frames = plan_frames(&plan);
    // Trimming an animation: one box that fits every frame, so nothing jumps. Videos need it even.
    if st.trims() && matches!(st.format.as_str(), "gif" | "apng" | "webp" | "mp4" | "webm" | "prores") {
        let mut art: Option<Rect> = None;
        let mut seen = std::collections::HashSet::new();
        for (i, f) in frames.iter().enumerate() {
            check(ctx.cancel)?;
            if !seen.insert(*f) {
                continue;
            }
            step(i, "Finding what's visible".into());
            art = union(art, drawer.draw_with_box(*f)?.1);
        }
        if art.is_none() {
            drawer.note("Nothing is visible in any frame, so the picture is as small as it can be.".into());
        }
        let mut r = art.unwrap_or(CORNER);
        if info.video {
            r = even_box(r, plan.width, plan.height);
        }
        (plan.width, plan.height) = (r.w, r.h);
        drawer.crop = Some(r);
    }
    if st.format == "prores" {
        let output = make_prores(ctx, &plan, &frames, &drawer, back, &step)?;
        return Ok(Made { output, notes: drawer.notes.into_inner().unwrap() });
    }
    if let Some(sup) = &video_support {
        let (output, mut notes) = make_video(ctx, &plan, &frames, &drawer, back, sup, &step)?;
        notes.extend(drawer.notes.into_inner().unwrap());
        return Ok(Made { output, notes });
    }
    let out = make(ctx, &plan, &frames, &drawer, back, &step)?;
    Ok(Made { output: out, notes: drawer.notes.into_inner().unwrap() })
}

/// One picture of one frame, plain RGBA, row by row.
pub struct RawFrame {
    /// Which frame of the drawing it is.
    pub frame: usize,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// The box around the art, when the settings trim (None = nothing is visible, or trimming is off).
    pub art: Option<Rect>,
}

/// Every frame the settings choose, as plain pictures drawn the way an export draws them, in plain order whatever a clip's own play settings are
/// (a plugin's exporter is told those separately). This is what a plugin's exporter is handed. `settings.format` is ignored: a picture
/// that keeps see-through is always allowed.
pub fn draw_frames(ctx: &RunCtx) -> Result<(Plan, Vec<RawFrame>), Stop> {
    let st = ctx.settings;
    let mut plan = plan_export(ctx.doc, st, ctx.current_frame);
    if let Some(p) = &plan.problem {
        return Err(Stop::Problem(p.clone()));
    }
    plan.order = None;
    plan.count = plan.range.end - plan.range.start + 1;
    let back = background_for(ctx.doc, st.transparent, true);
    let drawer = Drawer {
        doc: export_doc(ctx.doc, back),
        layers: None,
        back,
        blobs: ctx.blobs,
        opts: RenderOptions { background: back != Back::None, ..RenderOptions::default() },
        scale: st.scale,
        size: (plan.width, plan.height),
        cpu: CpuOptions { threads: ctx.threads, quality: true },
        notes: Default::default(),
        crop: None,
    };
    let mut out = Vec::with_capacity(plan.count);
    for i in 0..plan.count {
        check(ctx.cancel)?;
        (ctx.progress)(Progress { done: i, total: plan.count, label: "Drawing the frames".into() });
        let frame = plan.range.start + i;
        let (img, art) = if st.trims() { drawer.draw_with_box(frame)? } else { (drawer.draw(frame)?, None) };
        out.push(RawFrame { frame, width: img.width, height: img.height, rgba: img.rgba, art });
    }
    Ok((plan, out))
}

/// ProRes 4444 (`runProres`, `src/export/prores.ts`): every frame goes to FFmpeg as it is drawn, in a .mov with no sound, see-through when the page is.
fn make_prores(ctx: &RunCtx, plan: &Plan, frames: &[usize], drawer: &Drawer, back: Back, step: &dyn Fn(usize, String)) -> Result<Output, Stop> {
    use crate::video::{ffmpeg, scratch_file, Encoder};
    let f = ffmpeg().ok_or_else(|| Stop::Problem("ProRes needs FFmpeg, a free video tool. Install it from ffmpeg.org, then open Export again.".into()))?;
    let fps = f_or(ctx.doc, "fps", 12.0);
    let scratch = scratch_file("mov");
    let mut enc = Encoder::start_prores(f, plan.width, plan.height, fps, back == Back::None, &scratch)?;
    for (i, fr) in frames.iter().enumerate() {
        if check(ctx.cancel).is_err() {
            enc.cancel();
            return Err(Stop::Cancelled);
        }
        step(i, format!("Drawing frame {} of {}", i + 1, plan.count));
        let img = match drawer.draw(*fr) {
            Ok(img) => img,
            Err(e) => {
                enc.cancel();
                return Err(e.into());
            }
        };
        if let Err(e) = enc.add(&img.rgba) {
            let _ = std::fs::remove_file(&scratch);
            return Err(e.into());
        }
    }
    step(plan.count, "Finishing the video".into());
    if let Err(e) = enc.finish() {
        let _ = std::fs::remove_file(&scratch);
        return Err(e.into());
    }
    let bytes = std::fs::read(&scratch).map_err(|e| anyhow!("The video could not be read back: {e}"));
    let _ = std::fs::remove_file(&scratch);
    let bytes = bytes?;
    if bytes.is_empty() {
        return Err(Stop::Problem("The video came out empty. Please try again.".into()));
    }
    Ok(Output::File { name: format!("{}.mov", plan.name), bytes })
}

/// MP4 and WebM: every frame goes to FFmpeg as it is drawn, with the timeline's sound mixed in when the drawing has any.
fn make_video(ctx: &RunCtx, plan: &Plan, frames: &[usize], drawer: &Drawer, back: Back, sup: &crate::video::Support, step: &dyn Fn(usize, String)) -> Result<(Output, Vec<String>), Stop> {
    use crate::video::{audible, ffmpeg, prepare_sounds, scratch_file, Encoder, Job};
    let st = ctx.settings;
    let mp4 = st.format == "mp4";
    let f = ffmpeg().ok_or_else(|| Stop::Problem("Video needs FFmpeg, a free video tool. Install it from ffmpeg.org, then open Export again.".into()))?;
    let fps = f_or(ctx.doc, "fps", 12.0);
    let mut notes = Vec::new();
    // A clip that plays backward or a set number of times no longer matches the timeline's sound, so that is left out.
    let has_sound = !audible(list(ctx.doc, "audio")).is_empty();
    let sounds = if plan.order.is_some() {
        if has_sound {
            notes.push("The video has no sound, because this clip plays in a different order than the timeline.".to_string());
        }
        None
    } else {
        let s = prepare_sounds(f, ctx.doc, ctx.blobs, plan.range.start, plan.count);
        if has_sound && s.is_none() {
            notes.push(format!("The sound could not be read, so the video has no sound.{}", if mp4 { "" } else { " An MP4 keeps its sound." }));
        }
        s
    };
    let mov = mp4 && sounds.is_some() && !f.aac;
    if mov {
        notes.push("This computer can't compress sound for an MP4, so this video is a MOV file that carries the sound as it is. QuickTime, Safari and iPhones play it, and the file is bigger.".to_string());
    }
    let job = Job { format: &st.format, width: plan.width, height: plan.height, fps, frames: plan.count, support: sup, alpha: back == Back::None, sounds: sounds.as_ref() };
    let ext = if mov { "mov" } else if mp4 { "mp4" } else { "webm" };
    let scratch = scratch_file(ext);
    let mut enc = Encoder::start(f, &job, &scratch)?;
    for (i, fr) in frames.iter().enumerate() {
        if check(ctx.cancel).is_err() {
            enc.cancel();
            return Err(Stop::Cancelled);
        }
        step(i, format!("Drawing frame {} of {}", i + 1, plan.count));
        let img = match drawer.draw(*fr) {
            Ok(img) => img,
            Err(e) => {
                enc.cancel();
                return Err(e.into());
            }
        };
        if let Err(e) = enc.add(&img.rgba) {
            let _ = std::fs::remove_file(&scratch);
            return Err(e.into());
        }
    }
    step(plan.count, "Finishing the video".into());
    if let Err(e) = enc.finish() {
        let _ = std::fs::remove_file(&scratch);
        return Err(e.into());
    }
    let bytes = std::fs::read(&scratch).map_err(|e| anyhow!("The video could not be read back: {e}"));
    let _ = std::fs::remove_file(&scratch);
    let bytes = bytes?;
    if bytes.is_empty() {
        return Err(Stop::Problem("The video came out empty. Please try again.".into()));
    }
    Ok((Output::File { name: format!("{}.{ext}", plan.name), bytes }, notes))
}

fn make(ctx: &RunCtx, plan: &Plan, frames: &[usize], drawer: &Drawer, back: Back, step: &dyn Fn(usize, String)) -> Result<Output, Stop> {
    let st = ctx.settings;
    let fps = f_or(ctx.doc, "fps", 12.0);
    // One picture of a frame, cut to its own art when "Trim to what's visible" is on.
    let trims = st.trims();
    let pic = |i: usize, f: usize| -> Result<Image> {
        if !trims {
            return drawer.draw(f);
        }
        let label = match drawer.layers {
            Some(set) => format!("The layer {}", set.names[i]),
            None => format!("Frame {}", f + 1),
        };
        drawer.draw_own(f, &label)
    };
    match st.format.as_str() {
        "png" => {
            step(0, "Drawing the picture".into());
            check(ctx.cancel)?;
            let img = pic(0, frames[0])?;
            Ok(Output::File { name: format!("{}.png", plan.name), bytes: encode_png(&img)? })
        }
        "pngseq" => {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            for (i, f) in frames.iter().enumerate() {
                check(ctx.cancel)?;
                step(i, format!("Drawing frame {} of {}", i + 1, plan.count));
                let img = pic(i, *f)?;
                let tail = drawer.layers.map_or_else(|| frame_number(i, plan.count), |set| set.names[i].clone());
                zip.start_file(format!("{}-{tail}.png", plan.name), o).map_err(|e| anyhow!("zip: {e}"))?;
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
            // Each frame is cut to its own art, and the engine files say where it sat.
            let mut boxes: Vec<Rect> = Vec::new();
            let mut blank = 0;
            for (i, f) in frames.iter().enumerate() {
                check(ctx.cancel)?;
                step(i, format!("Drawing frame {} of {}", i + 1, plan.count));
                if trims {
                    let (img, art) = drawer.draw_with_box(*f)?;
                    blank += art.is_none() as usize;
                    boxes.push(art.unwrap_or(CORNER));
                    imgs.push(img);
                } else {
                    imgs.push(drawer.draw(*f)?);
                }
            }
            if blank > 0 {
                drawer.note(format!("{blank} {} nothing visible, so {} a 1 pixel picture on the sheet.", if blank == 1 { "frame has" } else { "frames have" }, if blank == 1 { "it is" } else { "they are" }));
            }
            let sheet = SheetSettings { trim: trims, ..st.sheet.clone() };
            step(plan.count, "Packing the sheet".into());
            check(ctx.cancel)?;
            let slices = if drawer.layers.is_some() { Vec::new() } else { crate::slices::slices_for_export(fl_doc::jv::list(ctx.doc, "layers"), st.scale, Some((plan.range.start, plan.range.end))) };
            let out = build_sheet_files(&SheetJob { slices: &slices, doc: ctx.doc, sheet: &sheet, frames: imgs, range: (plan.range.start, plan.range.end), whole: st.range == RangeKind::All, clip_id: st.clip_id.as_deref(), scale: st.scale, name: &plan.name, typed_name: crate::plan::typed_name(st).is_some(), max_side: MAX_SHEET_SIDE, pixel_art: is_crisp(ctx.doc), native_bounce: false, boxes: trims.then_some(boxes) })?;
            let folder = out.main.trim_end_matches(".png").to_string();
            Ok(Output::Files { folder, files: out.files, main: out.main })
        }
        "jpeg" => {
            step(0, "Drawing the picture".into());
            check(ctx.cancel)?;
            let img = pic(0, frames[0])?;
            step(0, "Making the JPEG".into());
            Ok(Output::File { name: format!("{}.jpg", plan.name), bytes: encode_jpeg(&img, jpeg_quality_of(st))? })
        }
        "webp" => {
            let lossless = webp_lossless_of(st, is_crisp(ctx.doc));
            let quality = webp_quality_of(st);
            if plan.count == 1 {
                step(0, "Drawing the picture".into());
                check(ctx.cancel)?;
                let img = drawer.draw(frames[0])?;
                return Ok(Output::File { name: format!("{}.webp", plan.name), bytes: encode_webp_still(&img, quality, lossless)? });
            }
            let delays = webp_delays(plan.count, fps);
            let mut out: Vec<WebpFrameIn> = Vec::new();
            let mut prev: Option<Image> = None;
            for (i, f) in frames.iter().enumerate() {
                check(ctx.cancel)?;
                step(i, format!("Drawing frame {} of {}", i + 1, plan.count));
                let img = drawer.draw(*f)?;
                // A frame that looks the same as the one before is stored once and shows for longer.
                if prev.as_ref().is_some_and(|p| p.rgba == img.rgba) {
                    if let Some(last) = out.last_mut() {
                        last.ms += delays[i];
                    }
                    continue;
                }
                out.push(WebpFrameIn { file: encode_webp_still(&img, quality, lossless)?, ms: delays[i] });
                prev = Some(img);
            }
            step(plan.count, "Packing the WebP".into());
            Ok(Output::File { name: format!("{}.webp", plan.name), bytes: build_animated_webp(&out, &WebpOut { width: plan.width, height: plan.height, r#loop: plan.r#loop })? })
        }
        "contact" => {
            let mut sheet = Sheet::new(ctx.doc, plan.count, st).map_err(Stop::Problem)?;
            let (tw, th) = sheet.thumb;
            let k = tw as f64 / f_or(ctx.doc, "width", 1.0);
            for (i, f) in frames.iter().enumerate() {
                check(ctx.cancel)?;
                step(i, format!("Drawing frame {} of {}", i + 1, plan.count));
                let pic = drawer.draw_view(*f, &View { width: tw, height: th, transform: [k, 0.0, 0.0, k, 0.0, 0.0] })?;
                sheet.place(i, *f, &pic);
            }
            step(plan.count, "Saving the picture".into());
            Ok(Output::File { name: format!("{}.png", plan.name), bytes: encode_png(&sheet.image)? })
        }
        "icons" | "favicon" => {
            let fav = st.format == "favicon";
            let (icons, favicon) = (plan_icons(st.icon_files.unwrap_or_default(), &typed_name(st).unwrap_or_else(|| slug(doc_name_of(ctx.doc), "icon"))), plan_favicon());
            let sizes = if fav { favicon.sizes.clone() } else { icons.sizes.clone() };
            let fit = fit_of(st);
            let mut pngs: HashMap<u32, Vec<u8>> = HashMap::new();
            for (i, size) in sizes.iter().enumerate() {
                check(ctx.cancel)?;
                step(i, format!("Drawing the {size} pixel icon"));
                pngs.insert(*size, encode_png(&drawer.draw_box(plan.range.start, *size, *size, fit, back)?)?);
            }
            step(sizes.len(), "Packing the zip".into());
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            let mut add = |path: &str, bytes: &[u8]| -> Result<(), Stop> {
                zip.start_file(path, o).map_err(|e| anyhow!("zip: {e}"))?;
                zip.write_all(bytes).map_err(|e| anyhow!("zip: {e}"))?;
                Ok(())
            };
            let pick = |list: &[u32]| -> Vec<(u32, Vec<u8>)> { list.iter().map(|s| (*s, pngs[s].clone())).collect() };
            if fav {
                add(&favicon.ico.0, &build_ico(&pick(&favicon.ico.1)))?;
                for p in &favicon.pngs {
                    add(&p.path, &pngs[&p.size])?;
                }
                add("site.webmanifest", favicon_manifest(crate::plan::doc_name(ctx.doc)).as_bytes())?;
                add("head.html", favicon_html().as_bytes())?;
                add("README.txt", favicon_readme().as_bytes())?;
            } else {
                for p in &icons.pngs {
                    add(&p.path, &pngs[&p.size])?;
                }
                if let Some((path, list)) = &icons.ico {
                    add(path, &build_ico(&pick(list)))?;
                }
                if let Some((path, types)) = &icons.icns {
                    let parts: Vec<(&str, Vec<u8>)> = types.iter().map(|(t, s)| (*t, pngs[s].clone())).collect();
                    add(path, &build_icns(&parts))?;
                }
            }
            let bytes = zip.finish().map_err(|e| anyhow!("zip: {e}"))?.into_inner();
            Ok(Output::File { name: format!("{}.zip", plan.name), bytes })
        }
        "stickers" => {
            let services = crate::stickers::sticker_pick(st.sticker_for.as_deref());
            let base = typed_name(st).unwrap_or_else(|| slug(doc_name_of(ctx.doc), "sticker"));
            let fit = fit_of(st);
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            let mut over: Vec<&crate::stickers::StickerService> = Vec::new();
            let total = plan.count * services.len();
            let mut done = 0;
            for (i, f) in frames.iter().enumerate() {
                let mut drawn: HashMap<(u32, u32), Image> = HashMap::new();
                for sv in &services {
                    check(ctx.cancel)?;
                    step(done, format!("Making {} {} of {}", sv.title, i + 1, plan.count));
                    done += 1;
                    // Apps that want the same shape share one drawing, so LINE's 370 x 320 doesn't reuse a 370 square.
                    let shape = (sv.size, sv.tall());
                    if !drawn.contains_key(&shape) {
                        drawn.insert(shape, drawer.draw_box(*f, shape.0, shape.1, fit, back)?);
                    }
                    let img = &drawn[&shape];
                    let bytes = match sv.kind {
                        crate::stickers::StickerType::Webp => {
                            let (b, fits) = crate::stickers::webp_under(img, sv.max_bytes)?;
                            if !fits && !over.iter().any(|x| x.id == sv.id) {
                                over.push(sv);
                            }
                            b
                        }
                        crate::stickers::StickerType::Png => {
                            let b = encode_png(img)?;
                            if b.len() > sv.max_bytes && !over.iter().any(|x| x.id == sv.id) {
                                over.push(sv);
                            }
                            b
                        }
                    };
                    let name = if let Some(set) = drawer.layers { format!("{base}-{}", set.names[i]) } else if plan.count == 1 { base.clone() } else { format!("{base}-{}", crate::plan::frame_number(i, plan.count)) };
                    zip.start_file(format!("{}/{name}.{}", sv.id, sv.kind.ext()), o).map_err(|e| anyhow!("zip: {e}"))?;
                    zip.write_all(&bytes).map_err(|e| anyhow!("zip: {e}"))?;
                }
            }
            step(total, "Packing the zip".into());
            let bytes = zip.finish().map_err(|e| anyhow!("zip: {e}"))?.into_inner();
            if !over.is_empty() {
                drawer.notes.lock().unwrap().push(format!("Over the size limit for {}. Try a simpler drawing or fewer colours.", over.iter().map(|s| format!("{} ({})", s.title, crate::stickers::kilobytes(s.max_bytes))).collect::<Vec<_>>().join(", ")));
            }
            Ok(Output::File { name: format!("{}.zip", plan.name), bytes })
        }
        _ => Err(Stop::Problem("Frameling can't make that kind of export.".into())),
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

fn doc_name_of(doc: &Value) -> &str {
    crate::plan::doc_name(doc)
}

/// A drawing made only of pixels (or rigged pictures): its hard edges stay hard.
pub fn is_crisp(doc: &Value) -> bool {
    let layers = list(doc, "layers");
    !layers.is_empty() && layers.iter().all(|l| fl_doc::jv::s(l, "kind") != Some("vector") || l.get("rig").is_some_and(|r| !r.is_null()))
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
        assert_eq!(plain_note("text shapes"), "Text shapes are left out for now.");
        assert_eq!(plain_note("particle"), "Particle is left out for now.");
    }
}
