//! The pixel goldens (native/goldens/render) and how a renderer's picture is compared with them.
//!
//! The goldens are what today's renderer (src/core/render.ts, Canvas2D in Chromium) draws for a set of small documents. They are
//! a reference to match or beat, not a thing to copy pixel for pixel, so the comparison measures: it reports the mean and the
//! largest difference and the share of pixels that differ, and only then says whether that is inside a case's tolerance.
//!
//! Nothing here depends on a drawing engine. A picture is 8-bit RGBA with **straight (not premultiplied) alpha**, which is what
//! Canvas2D's getImageData hands back and what the PNGs hold. An engine that works premultiplied converts first (`Image::from_premultiplied`).
//!
//! How pixels are compared: a pixel's colour only means something where it is visible, so both sides are premultiplied (colour times
//! alpha, rounded) first, and the difference of a pixel is its largest channel difference over premultiplied R, G, B and straight A.
//! This way a nearly see-through pixel whose colour is noise in a straight-alpha picture does not count as a big difference.

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// The folder the goldens live in: native/goldens/render.
pub fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/render")
}

/// Where a failed comparison writes its picture: native/target/render-diffs.
pub fn diff_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/render-diffs")
}

/// An 8-bit RGBA picture, row by row from the top left, straight alpha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Result<Image> {
        if rgba.len() != width as usize * height as usize * 4 {
            bail!("{} bytes is not {width} x {height} RGBA", rgba.len());
        }
        Ok(Image { width, height, rgba })
    }

    /// A picture from premultiplied RGBA (what most engines draw into): colours are divided by alpha, rounded, as getImageData does.
    pub fn from_premultiplied(width: u32, height: u32, mut rgba: Vec<u8>) -> Result<Image> {
        for p in rgba.chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a == 0 {
                p[0] = 0;
                p[1] = 0;
                p[2] = 0;
            } else if a < 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        Image::new(width, height, rgba)
    }

    /// Reads a PNG as 8-bit RGBA (grey, grey with alpha, palette and RGB files are widened).
    pub fn read_png(path: &Path) -> Result<Image> {
        let file = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
        let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().with_context(|| format!("read {}", path.display()))?;
        let mut buf = vec![0; reader.output_buffer_size().ok_or_else(|| anyhow!("{} is too big", path.display()))?];
        let info = reader.next_frame(&mut buf).with_context(|| format!("decode {}", path.display()))?;
        buf.truncate(info.buffer_size());
        let rgba = match info.color_type {
            png::ColorType::Rgba => buf,
            png::ColorType::Rgb => buf.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
            png::ColorType::GrayscaleAlpha => buf.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
            png::ColorType::Grayscale => buf.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => bail!("{}: palette PNG was not expanded", path.display()),
        };
        Image::new(info.width, info.height, rgba)
    }

    /// Writes the picture as an 8-bit RGBA PNG, making the folder if needed.
    pub fn write_png(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = std::io::BufWriter::new(std::fs::File::create(path).with_context(|| format!("create {}", path.display()))?);
        let mut enc = png::Encoder::new(file, self.width, self.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()?.write_image_data(&self.rgba)?;
        Ok(())
    }

    /// FNV-1a of the bytes, eight hex digits: the `rgbaFnv` in cases.json.
    pub fn fnv(&self) -> String {
        fl_format::load::fnv1a(&self.rgba)
    }
}

/// What a case allows: no pixel may differ by more than `max_channel` (of 255), except for `max_share` of the pixels (0 to 1).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tolerance {
    pub max_channel: u8,
    pub max_share: f64,
}

/// How far a picture is from its golden.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    pub width: u32,
    pub height: u32,
    /// The biggest difference of any pixel (of 255).
    pub max_diff: u8,
    /// The average over all pixels of their difference (of 255), so a few big misses and a haze of small ones both show.
    pub mean_diff: f64,
    /// Pixels whose difference is more than `Tolerance::max_channel`, and their share of all pixels (0 to 1).
    pub beyond: u64,
    pub share_beyond: f64,
    /// Pixels that are not exactly equal at all, and their share.
    pub differing: u64,
    pub share_differing: f64,
}

impl Report {
    /// Within the tolerance: the share beyond it is no more than the case allows.
    pub fn passes(&self, tol: &Tolerance) -> bool {
        self.share_beyond <= tol.max_share
    }

    /// One line for a log or a board caption.
    pub fn line(&self) -> String {
        format!(
            "{}x{}: mean {:.3}, max {}, {:.3}% beyond tolerance ({} px), {:.2}% not identical",
            self.width,
            self.height,
            self.mean_diff,
            self.max_diff,
            self.share_beyond * 100.0,
            self.beyond,
            self.share_differing * 100.0
        )
    }
}

/// Colour times alpha, rounded, per channel (alpha kept).
fn premul(p: &[u8]) -> [u8; 4] {
    let a = p[3] as u32;
    let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
    [m(p[0]), m(p[1]), m(p[2]), p[3]]
}

/// A pixel's difference: the largest channel difference over premultiplied colour and alpha.
fn pixel_diff(a: &[u8], b: &[u8]) -> u8 {
    if a == b {
        return 0;
    }
    let (a, b) = (premul(a), premul(b));
    (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap()
}

/// Measures `got` against `golden`. The pictures must be the same size.
pub fn compare(golden: &Image, got: &Image, tol: &Tolerance) -> Result<Report> {
    if (golden.width, golden.height) != (got.width, got.height) {
        bail!("size {}x{} but the golden is {}x{}", got.width, got.height, golden.width, golden.height);
    }
    let n = golden.width as u64 * golden.height as u64;
    let (mut max_diff, mut sum, mut beyond, mut differing) = (0u8, 0u64, 0u64, 0u64);
    for (a, b) in golden.rgba.chunks_exact(4).zip(got.rgba.chunks_exact(4)) {
        let d = pixel_diff(a, b);
        max_diff = max_diff.max(d);
        sum += d as u64;
        if d > 0 {
            differing += 1;
        }
        if d > tol.max_channel {
            beyond += 1;
        }
    }
    let share = |k: u64| if n == 0 { 0.0 } else { k as f64 / n as f64 };
    Ok(Report { width: golden.width, height: golden.height, max_diff, mean_diff: if n == 0 { 0.0 } else { sum as f64 / n as f64 }, beyond, share_beyond: share(beyond), differing, share_differing: share(differing) })
}

/// Three pictures side by side: the golden, the picture, and the difference. In the difference a pixel that is equal is white,
/// a different one is grey (darker for more, four times amplified) and one beyond the tolerance is red.
pub fn diff_image(golden: &Image, got: &Image, tol: &Tolerance) -> Image {
    let (w, h) = (golden.width as usize, golden.height as usize);
    let mut out = vec![0u8; w * 3 * h * 4];
    for y in 0..h {
        for x in 0..w {
            let at = (y * w + x) * 4;
            let (g, p) = (&golden.rgba[at..at + 4], got.rgba.get(at..at + 4).unwrap_or(&[0, 0, 0, 0]));
            let d = pixel_diff(g, p);
            let diff = if d == 0 {
                [255, 255, 255, 255]
            } else if d > tol.max_channel {
                [230, 30, 30, 255]
            } else {
                let v = 255 - (d as u32 * 4).min(200) as u8;
                [v, v, v, 255]
            };
            for (k, px) in [g, p, &diff[..]].into_iter().enumerate() {
                let o = (y * w * 3 + k * w + x) * 4;
                out[o..o + 4].copy_from_slice(px);
            }
        }
    }
    Image { width: golden.width * 3, height: golden.height, rgba: out }
}

/// For a renderer's own test: compares `got` with the golden of `case` and, if it is outside the tolerance, writes the
/// three-up picture to native/target/render-diffs/<case>.png and returns an error saying how far off it is. Either way the
/// report is what a later comparison of engines would show, so the Ok side carries it too.
pub fn check(case: &str, golden: &Image, got: &Image, tol: &Tolerance) -> Result<Report, (Report, String)> {
    let report = compare(golden, got, tol).map_err(|e| {
        let none = Report { width: got.width, height: got.height, max_diff: 255, mean_diff: 255.0, beyond: 0, share_beyond: 1.0, differing: 0, share_differing: 1.0 };
        (none, format!("{case}: {e}"))
    })?;
    if report.passes(tol) {
        return Ok(report);
    }
    let path = diff_dir().join(format!("{case}.png"));
    let wrote = match diff_image(golden, got, tol).write_png(&path) {
        Ok(()) => format!(", picture in {}", path.display()),
        Err(e) => format!(", could not write the picture ({e})"),
    };
    Err((report, format!("{case}: {} (allowed: {} per channel, {:.3}% of pixels){wrote}", report.line(), tol.max_channel, tol.max_share * 100.0)))
}

/// cases.json: the list of goldens.
#[derive(Debug, Deserialize)]
pub struct Cases {
    pub alpha: String,
    /// Document key to its saved file, relative to the goldens folder.
    pub docs: std::collections::BTreeMap<String, String>,
    pub cases: Vec<Case>,
    #[serde(default)]
    pub skipped: Vec<Skipped>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Case {
    pub name: String,
    pub group: String,
    /// A key of `Cases::docs`.
    pub doc: String,
    pub frame: u32,
    pub scale: f64,
    /// The serialisable part of RenderOptions: background, includeHidden, camera (each missing = the renderer's default).
    pub options: Options,
    pub tolerance: Tolerance,
    /// 3 when the renderer of phase 3 should match it, 8 when it needs effects and the rest.
    pub phase: u32,
    #[serde(default)]
    pub note: Option<String>,
    /// The picture's name in the goldens folder, its size, and an FNV-1a of its RGBA bytes.
    pub png: String,
    pub width: u32,
    pub height: u32,
    pub rgba_fnv: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub background: Option<bool>,
    pub include_hidden: Option<bool>,
    pub camera: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct Skipped {
    pub name: String,
    pub why: String,
}

impl Cases {
    pub fn load() -> Result<Cases> {
        let path = golden_dir().join("cases.json");
        serde_json::from_slice(&std::fs::read(&path).with_context(|| format!("read {}", path.display()))?).with_context(|| format!("parse {}", path.display()))
    }

    pub fn case(&self, name: &str) -> Option<&Case> {
        self.cases.iter().find(|c| c.name == name)
    }
}

impl Case {
    /// The golden picture.
    pub fn golden(&self) -> Result<Image> {
        Image::read_png(&golden_dir().join(&self.png))
    }

    /// The case's document, read by fl-format's loader (`doc` is the plain document JSON, pixel blobs are in `blobs`).
    pub fn load_doc(&self, cases: &Cases) -> Result<fl_format::load::Loaded> {
        let rel = cases.docs.get(&self.doc).ok_or_else(|| anyhow!("{}: no document '{}'", self.name, self.doc))?;
        let bytes = std::fs::read(golden_dir().join(rel)).with_context(|| format!("read {rel}"))?;
        fl_format::load::load_file(&bytes).map_err(|e| anyhow!("{}: {}", self.name, e.message))
    }

    /// The size the picture should be: the document's size times the scale, rounded, at least 1 (renderFrameToCanvas).
    pub fn expected_size(&self, doc: &serde_json::Value) -> (u32, u32) {
        let side = |k: &str| ((doc[k].as_f64().unwrap_or(0.0) * self.scale).round().max(1.0)) as u32;
        (side("width"), side("height"))
    }
}
