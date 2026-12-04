//! What every importer shares: the error with words fit to show, the finished result, a fresh document, and the pixel helpers.

use fl_format::blobs::Blobs;
use serde_json::{Map, Value, json};

/// An error whose message is fit to show to a person (`AsepriteProblem`, `ImportProblem` and the like).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem(pub String);

impl Problem {
    pub fn new(s: impl Into<String>) -> Problem {
        Problem(s.into())
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Problem {}

pub type Res<T> = Result<T, Problem>;

/// A whole new drawing and what could not be carried over exactly, in plain words.
pub struct Made {
    pub doc: Value,
    pub blobs: Blobs,
    pub notes: Vec<String>,
}

/// What `new_doc` takes, for the importers: every part given, and a background of None meaning see-through.
#[derive(Clone, Debug, Default)]
pub struct NewDoc {
    pub name: String,
    pub width: f64,
    pub height: f64,
    pub fps: f64,
    pub length: f64,
    /// None is see-through.
    pub background: Option<String>,
    /// Some(px) makes the first layer a pixel layer of that art pixel size.
    pub pixel_size: Option<f64>,
}

/// `newDoc`: an empty drawing with one layer and the usual swatches, made by the one shared copy in `fl-doc`.
pub fn new_doc(o: &NewDoc) -> Value {
    fl_doc::new_doc::new_doc(&fl_doc::new_doc::NewDoc {
        name: Some(o.name.clone()),
        width: Some(o.width),
        height: Some(o.height),
        fps: Some(o.fps),
        length: Some(o.length),
        background: Some(o.background.clone()),
        animated: None,
        pixel_size: o.pixel_size,
    })
}

/// A block of pixels placed on the page (`Placed` in `src/core/pixelBounds.ts`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placed {
    pub x: i64,
    pub y: i64,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// The smallest block holding every pixel that is not fully see-through, placed at (ox, oy). A blank picture gives 0 x 0.
pub fn trim_pixels(pixels: Vec<u8>, w: usize, h: usize, ox: i64, oy: i64) -> Placed {
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, -1i64, -1i64);
    for y in 0..h {
        let row = y * w;
        let first = (0..w).find(|&x| pixels[(row + x) * 4 + 3] != 0);
        let Some(first) = first else { continue };
        let last = (first..w).rev().find(|&x| pixels[(row + x) * 4 + 3] != 0).unwrap_or(first);
        x0 = x0.min(first);
        x1 = x1.max(last as i64);
        if y0 == h {
            y0 = y;
        }
        y1 = y as i64;
    }
    if x1 < 0 {
        return Placed::default();
    }
    let bw = x1 as usize - x0 + 1;
    let bh = y1 as usize - y0 + 1;
    if bw == w && bh == h {
        return Placed { x: ox, y: oy, width: w, height: h, pixels };
    }
    let mut out = vec![0u8; bw * bh * 4];
    for y in 0..bh {
        let s = ((y0 + y) * w + x0) * 4;
        out[y * bw * 4..(y + 1) * bw * 4].copy_from_slice(&pixels[s..s + bw * 4]);
    }
    Placed { x: ox + x0 as i64, y: oy + y0 as i64, width: bw, height: bh, pixels: out }
}

/// Two hex digits of a number, clamped and rounded as `hex2` does.
pub fn hex2(v: f64) -> String {
    let r = (v + 0.5).floor().clamp(0.0, 255.0) as u8;
    format!("{r:02x}")
}

/// Whitespace runs of lines become one space, then trimmed (`plain`).
pub fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut in_run = false;
    for c in s.chars() {
        if c == '\r' || c == '\n' {
            if !in_run {
                out.push(' ');
            }
            in_run = true;
        } else {
            out.push(c);
            in_run = false;
        }
    }
    fl_format::load::js::trim(&out).to_string()
}

/// `Math.round`: halves go up.
pub fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// The pixel drawing the format holds: its block's bytes live in `blobs`, named `drawing:<id>`.
pub fn pixel_drawing(blobs: &mut Blobs, id: &str, p: Placed) -> Value {
    let mut d = Map::new();
    d.insert("id".into(), json!(id));
    d.insert("kind".into(), json!("pixel"));
    if p.x != 0 {
        d.insert("x".into(), json!(p.x));
    }
    if p.y != 0 {
        d.insert("y".into(), json!(p.y));
    }
    d.insert("width".into(), json!(p.width));
    d.insert("height".into(), json!(p.height));
    let key = format!("drawing:{id}");
    d.insert("pixels".into(), json!({ "$blob": key }));
    blobs.insert(key, p.pixels);
    Value::Object(d)
}

/// `${n} ${one}` or `${n} ${one}s`.
pub fn plural_n(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}
