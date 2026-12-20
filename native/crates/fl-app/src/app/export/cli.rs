//! Exporting from the command line, for scripts: `frameling drawing.frameling --export out.gif`. Today's Electron app has no such
//! thing (it only opens a file from the command line), so this is new; it uses the same writers as the Export dialog, without a window.
//!
//! ```text
//! frameling drawing.frameling --export out.png            the frame you ask for (the first, or --frame N), as a PNG
//! frameling drawing.frameling --export out.gif --scale 2  a GIF of the whole animation at twice the size
//! frameling drawing.frameling --export sheets/ --format sheet --engine phaser --trim
//! ```
//! frameling drawing.frameling --export sheets/ --layers --engine godot     a sprite sheet with each layer showing as a picture of its own
//! frameling drawing.frameling --export out.mp4           a video (needs FFmpeg), with the timeline's sound
//! frameling drawing.frameling --export out.jpg --quality 80
//! frameling drawing.frameling --export sheet.png --format contact --page dark
//! frameling drawing.frameling --export icons.zip --format icons --mobile
//! ```
//! The format comes from the file's ending (`.png` `.gif` `.svg` `.jpg` `.webp` `.mp4` `.webm` `.zip`), or `--format png|apng|gif|pngseq|
//! svg|sheet|jpeg|webp|mp4|webm|contact|icons|favicon`. A sprite sheet goes into a folder. Words that come back are plain; the exit code is 0 for a file written, 1 when it could not be, 2 for
//! something wrong with the command.

use super::job::{write_made, Target};
use fl_doc::jv::list;
use fl_export::plan::{plan_export, with_real_size};
use fl_export::run::{run_export, Progress, RunCtx, Stop};
use fl_export::settings::{format_info, has_format, ExportSettings, RangeKind};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

/// What the command line asked for.
#[derive(Debug, Default, PartialEq)]
pub struct Cmd {
    pub file: Option<PathBuf>,
    pub out: PathBuf,
    pub format: Option<String>,
    pub scale: Option<f64>,
    /// Counted from 1, as the timeline does.
    pub frame: Option<f64>,
    pub clip: Option<String>,
    pub all: bool,
    /// Each layer that is showing as a picture of its own, named after the layer, on one sheet.
    pub layers: bool,
    pub transparent: bool,
    pub dither: bool,
    pub once: bool,
    pub engine: Option<String>,
    pub columns: Option<u32>,
    pub padding: Option<u32>,
    pub trim: bool,
    pub pot: bool,
    pub packed: bool,
    pub scene: bool,
    pub no_json: bool,
    pub godot_path: Option<String>,
    pub threads: Option<u16>,
    pub quality: Option<f64>,
    pub lossless: Option<bool>,
    pub page_dark: bool,
    pub no_labels: bool,
    pub fill: bool,
    pub mobile: bool,
    pub codec: Option<String>,
    /// Stickers: the apps to make them for, as a comma list (every app when missing).
    pub apps: Option<String>,
    /// Illustrator: what several frames become (`one`, `files`, `artboards` or `pages`).
    pub ai_frames: Option<String>,
}

fn number(flag: &str, v: Option<String>) -> Result<f64, String> {
    v.and_then(|s| s.parse::<f64>().ok()).filter(|n| n.is_finite()).ok_or_else(|| format!("{flag} needs a number"))
}

/// Reads the command line. None when it does not ask for an export (so the window opens as usual).
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Cmd>, String> {
    let args: Vec<String> = args.into_iter().collect();
    if !args.iter().any(|a| a == "--export") {
        return Ok(None);
    }
    let mut c = Cmd::default();
    let mut out: Option<PathBuf> = None;
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--export" => out = Some(it.next().ok_or("--export needs a file to write, like out.png")?.into()),
            "--format" => c.format = Some(it.next().ok_or("--format needs png, apng, gif, pngseq, svg, sheet, jpeg, webp, mp4, webm, contact, icons, favicon, lottie, svganim, pdf, ai or stickers")?),
            "--scale" => c.scale = Some(number("--scale", it.next())?),
            "--frame" => c.frame = Some(number("--frame", it.next())?),
            "--clip" => c.clip = Some(it.next().ok_or("--clip needs the name of a clip")?),
            "--all" => c.all = true,
            "--layers" => c.layers = true,
            "--transparent" => c.transparent = true,
            "--dither" => c.dither = true,
            "--once" => c.once = true,
            "--engine" => c.engine = Some(it.next().ok_or("--engine needs json, phaser, pixi, unity, css, godot or none")?),
            "--columns" => c.columns = Some(number("--columns", it.next())? as u32),
            "--padding" => c.padding = Some(number("--padding", it.next())? as u32),
            "--trim" => c.trim = true,
            "--pot" => c.pot = true,
            "--packed" => c.packed = true,
            "--scene" => c.scene = true,
            "--no-json" => c.no_json = true,
            "--godot-path" => c.godot_path = Some(it.next().ok_or("--godot-path needs where the picture will live in the Godot project, like sprites/hero.png")?),
            "--quality" => c.quality = Some(number("--quality", it.next())?),
            "--lossless" => c.lossless = Some(true),
            "--lossy" => c.lossless = Some(false),
            "--page" => c.page_dark = it.next().ok_or("--page needs light or dark")? == "dark",
            "--no-labels" => c.no_labels = true,
            "--fill" => c.fill = true,
            "--mobile" => c.mobile = true,
            "--apps" => c.apps = Some(it.next().ok_or("--apps needs a list of apps, like slack,line")?),
            "--ai-frames" => c.ai_frames = Some(it.next().filter(|v| matches!(v.as_str(), "one" | "files" | "artboards" | "pages")).ok_or("--ai-frames needs one, files, artboards or pages")?),
            "--codec" => c.codec = Some(it.next().ok_or("--codec needs av1 or vp9")?),
            "--threads" => c.threads = Some(number("--threads", it.next())? as u16),
            flag if flag.starts_with("--") => return Err(format!("I don't know {flag}")),
            file => c.file = Some(file.into()),
        }
    }
    c.out = out.ok_or("--export needs a file to write, like out.png")?;
    Ok(Some(c))
}

/// The format a file name says: `.gif`, `.svg`, `.zip` (a PNG sequence), `.png` (a picture).
pub fn format_of(out: &std::path::Path) -> Option<&'static str> {
    match out.extension()?.to_string_lossy().to_lowercase().as_str() {
        "png" => Some("png"),
        "gif" => Some("gif"),
        "svg" => Some("svg"),
        "jpg" | "jpeg" => Some("jpeg"),
        "webp" => Some("webp"),
        "mp4" => Some("mp4"),
        "webm" => Some("webm"),
        "zip" => Some("pngseq"),
        "pdf" => Some("pdf"),
        "ai" => Some("ai"),
        "psd" => Some("psd"),
        "mov" => Some("prores"),
        "json" => Some("lottie"),
        "lottie" => Some("lottie"),
        _ => None,
    }
}

/// The settings the command line adds up to for this drawing.
pub fn settings_for(c: &Cmd, doc: &Value) -> Result<ExportSettings, String> {
    let format = match (&c.format, format_of(&c.out)) {
        (Some(f), _) => f.clone(),
        (None, Some(f)) => f.to_string(),
        // A folder (no ending) is where a sprite sheet goes.
        (None, None) if c.out.extension().is_none() => "sheet".into(),
        (None, None) => return Err(format!("I can't tell the format from {}. Add --format png, apng, gif, pngseq, svg, sheet, jpeg, webp, mp4, webm, prores, contact, icons, favicon, lottie, svganim, pdf, ai, psd or stickers.", c.out.display())),
    };
    if !has_format(&format) || !format_info(&format).live {
        return Err(format!("{format} is not a format this version makes. It makes png, apng, gif, pngseq, svg, sheet, jpeg, webp, mp4, webm, prores, contact, icons, favicon, lottie, svganim, pdf, ai, psd and stickers."));
    }
    let mut s = fl_export::plan::default_settings(doc);
    s.format = format;
    s.scale = c.scale.unwrap_or(1.0);
    s.transparent = c.transparent;
    s.dither = c.dither;
    s.r#loop = !c.once;
    s.range = if c.frame.is_some() { RangeKind::Frame } else { RangeKind::All };
    if c.all {
        s.range = RangeKind::All;
    }
    if let Some(name) = &c.clip {
        let clip = list(doc, "clips").iter().find(|k| k.get("name").and_then(Value::as_str) == Some(name.as_str())).ok_or_else(|| format!("The drawing has no clip called \"{name}\"."))?;
        s.range = RangeKind::Clip;
        s.clip_id = clip.get("id").and_then(Value::as_str).map(str::to_string);
    }
    s.jpeg_quality = c.quality.filter(|_| s.format == "jpeg");
    s.webp_quality = c.quality.filter(|_| s.format == "webp");
    s.webp_lossless = c.lossless;
    s.contact_page = c.page_dark.then(|| "dark".to_string());
    s.contact_labels = c.no_labels.then_some(false);
    s.contact_columns = c.columns.filter(|_| s.format == "contact").map(f64::from);
    s.icon_fit = c.fill.then(|| "fill".to_string());
    if c.mobile {
        s.icon_files = Some(fl_export::settings::IconParts { mobile: true, ..Default::default() });
    }
    s.webm_codec = c.codec.clone();
    s.sticker_for = c.apps.clone().filter(|_| s.format == "stickers");
    // A `.lottie` file is the dotLottie kind (the current layout).
    if s.format == "lottie" && c.out.extension().is_some_and(|e| e.eq_ignore_ascii_case("lottie")) {
        s.lottie_file = Some("dotlottie".into());
    }
    if s.format == "ai" {
        s.ai_frames = c.ai_frames.clone().filter(|v| v != "one");
    }
    if matches!(s.format.as_str(), "lottie" | "pdf" | "ai") {
        s.scale = c.scale.unwrap_or(1.0);
    }
    if c.layers {
        if s.format != "sheet" {
            return Err("--layers puts each layer on a sprite sheet, so it needs a folder to write to, like --export sheets/.".into());
        }
        (s.items, s.items_as) = (fl_export::settings::Items::Layers, Some("joined".into()));
    }
    let sheet = &mut s.sheet;
    if let Some(e) = &c.engine {
        if !fl_export::settings::ENGINES.iter().any(|x| x.0 == e && x.4) {
            return Err(format!("{e} is not a sprite sheet kind this version makes. It makes json, phaser, pixi, unity, css, godot and none."));
        }
        sheet.engine = Some(e.clone());
    }
    sheet.columns = c.columns.unwrap_or(sheet.columns);
    sheet.padding = c.padding.unwrap_or(sheet.padding);
    sheet.godot_scene = c.scene;
    if c.no_json {
        sheet.json = false;
    }
    if let Some(p) = &c.godot_path {
        sheet.godot_path = p.clone();
    }
    sheet.trim = c.trim;
    sheet.pot = c.pot;
    if c.packed {
        sheet.layout = fl_export::settings::Layout::Packed;
    }
    // --trim is "Trim to what's visible" for every format that writes pictures, not only a sheet.
    s.trim = c.trim;
    Ok(s)
}

/// Does what the command line asked. The exit code.
pub fn run(c: &Cmd) -> i32 {
    let Some(file) = &c.file else {
        eprintln!("Name the drawing to export, like: frameling drawing.frameling --export out.png");
        return 2;
    };
    let bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("I can't read {}: {e}", file.display());
            return 1;
        }
    };
    let mut loaded = match fl_format::load::load_file(&bytes) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{}: {}", file.display(), e.message);
            return 1;
        }
    };
    crate::app::files::names::name_after_file(&mut loaded.doc, file.to_str());
    let st = match settings_for(c, &loaded.doc) {
        Ok(s) => with_real_size(&loaded.doc, &s),
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let frame = c.frame.map(|f| (f - 1.0).max(0.0) as usize).unwrap_or(0);
    let plan = plan_export(&loaded.doc, &st, frame);
    if let Some(p) = &plan.problem {
        eprintln!("{p}");
        return 1;
    }
    let cancel = AtomicBool::new(false);
    let quiet = std::env::var_os("FRAMELING_EXPORT_QUIET").is_some();
    let progress = |p: Progress| {
        if !quiet && p.total > 1 {
            eprint!("\r{} ({}/{})        ", p.label, p.done, p.total);
        }
    };
    let threads = c.threads.unwrap_or_else(|| std::thread::available_parallelism().map(|n| n.get().min(4) as u16).unwrap_or(1));
    let t = std::time::Instant::now();
    let ids = if c.layers { fl_export::layer_export::chosen_ids(&loaded.doc, &st) } else { Vec::new() };
    let count = if c.layers { ids.len() } else { plan.count };
    let done = if c.layers {
        fl_export::layer_export::layers_together(&fl_export::layer_export::LayersJob { root: &loaded.doc, ids: &ids, blobs: &loaded.blobs, settings: &st, frame, cancel: &cancel, progress: &progress, threads })
    } else {
        run_export(&RunCtx { doc: &loaded.doc, blobs: &loaded.blobs, settings: &st, current_frame: frame, cancel: &cancel, progress: &progress, threads })
    };
    let made = match done {
        Ok(m) => m,
        Err(Stop::Cancelled) => return 1,
        Err(Stop::Problem(p)) => {
            eprintln!("\n{p}");
            return 1;
        }
    };
    if !quiet && count > 1 {
        eprintln!();
    }
    let target = if st.format == "sheet" { Target::Folder(c.out.clone()) } else { Target::File(c.out.clone()) };
    match write_made(&made, &target, &|_| true) {
        Ok(Some(w)) => {
            for n in &made.notes {
                eprintln!("{n}");
            }
            println!("wrote {} ({} file{}, {} frame{}, {} x {}, {}, {:.0} ms)", w.shown.display(), w.paths.len(), if w.paths.len() == 1 { "" } else { "s" }, count, if count == 1 { "" } else { "s" }, plan.width, plan.height, super::job::size_words(w.bytes), t.elapsed().as_secs_f64() * 1000.0);
            0
        }
        Ok(None) => 1,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn no_export_flag_means_the_window_opens() {
        assert_eq!(parse(words("drawing.frameling --frame 3")).unwrap(), None);
    }

    #[test]
    fn reads_the_flags() {
        let c = parse(words("a.frameling --export out.gif --scale 2 --frame 3 --dither --once --clip Run")).unwrap().unwrap();
        assert_eq!((c.file, c.out, c.scale, c.frame, c.dither, c.once, c.clip), (Some("a.frameling".into()), "out.gif".into(), Some(2.0), Some(3.0), true, true, Some("Run".into())));
        assert_eq!(parse(words("a --export")).unwrap_err(), "--export needs a file to write, like out.png");
        assert_eq!(parse(words("a --export o --wobble")).unwrap_err(), "I don't know --wobble");
        assert_eq!(parse(words("a --export o --scale x")).unwrap_err(), "--scale needs a number");
    }

    #[test]
    fn the_ending_says_the_format() {
        let doc = serde_json::json!({"width": 8, "height": 8, "length": 6, "layers": [], "clips": [{"id": "c", "name": "Run", "start": 1, "end": 3, "loop": true}]});
        let s = |a: &str| settings_for(&parse(words(a)).unwrap().unwrap(), &doc);
        assert_eq!(s("x --export o.gif").unwrap().format, "gif");
        assert_eq!(s("x --export o.zip").unwrap().format, "pngseq");
        assert_eq!(s("x --export sheets/ --engine phaser").unwrap().sheet.engine.as_deref(), Some("phaser"));
        assert_eq!(s("x --export sheets/ --layers").unwrap().items, fl_export::settings::Items::Layers);
        assert!(s("x --export o.png --layers").unwrap_err().contains("needs a folder"));
        assert_eq!(s("x --export o.png --frame 2").unwrap().range, RangeKind::Frame);
        assert_eq!(s("x --export o.gif --clip Run").unwrap().range, RangeKind::Clip);
        assert!(s("x --export o.gif --clip Nope").unwrap_err().contains("no clip called"));
        assert_eq!(s("x --export o.mp4").unwrap().format, "mp4");
        assert_eq!(s("x --export o.pdf").unwrap().format, "pdf");
        assert_eq!(s("x --export o.psd").unwrap().format, "psd");
        assert_eq!(s("x --export o.mov").unwrap().format, "prores");
        assert_eq!(s("x --export o.json").unwrap().format, "lottie");
        assert_eq!(s("x --export o.svg --format svganim").unwrap().format, "svganim");
        assert_eq!(s("x --export o.jpg --quality 70").unwrap().jpeg_quality, Some(70.0));
        assert_eq!(s("x --export o.webp --lossless").unwrap().webp_lossless, Some(true));
        assert_eq!(s("x --export o.zip --format icons --mobile --fill").unwrap().icon_files.map(|p| p.mobile), Some(true));
        assert_eq!(s("x --export o.png --format contact --page dark --no-labels --columns 4").unwrap().contact_columns, Some(4.0));
        assert!(s("x --export o.xyz").unwrap_err().contains("can't tell the format"));
        assert!(s("x --export o.gif --format interactives").unwrap_err().contains("not a format this version makes"));
        // Illustrator: one frame unless asked, and the way several frames come out.
        assert_eq!(s("x --export o.ai").unwrap().format, "ai");
        assert_eq!(s("x --export o.ai").unwrap().ai_frames, None);
        assert_eq!(s("x --export o.ai --ai-frames artboards --all").unwrap().ai_frames.as_deref(), Some("artboards"));
        assert!(parse(["x", "--export", "o.ai", "--ai-frames", "sideways"].map(String::from)).unwrap_err().contains("--ai-frames needs"));
    }
}
