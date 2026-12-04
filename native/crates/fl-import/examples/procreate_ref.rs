//! Draws each Procreate brush in a file along Procreate's own thumbnail stroke, for the lab that compares an import with the picture
//! Procreate made of the same brush: `cargo run --release -p fl-import --example procreate_ref -- <out dir> <label> <file>...`.
//!
//! The stroke is the one Procreate draws every `QuickLook/Thumbnail.png` with: 36 pen points at 240 Hz along an S curve (fitted off
//! full length thumbnails), pressure a bell from 0.105925 up to 1.003143 and back, a stamp brush one dab at (530, 162). The picture is
//! 1060 by 324; a narrower picture (327 wide) is the same stroke scaled by width / 1060.
//!
//! For each brush writes `<name>-pro.png` (Procreate's own picture, ink 20 on grey 222), `<name>-<label>.png` (ours, the same way)
//! and `<name>-<label>clip.png` (ours cut where a short picture of Procreate's stops, no end taper), plus `meta-<label>.json`.
//! Env: `ONLY` (a substring of the brush name), `TWEAK` (JSON merged over the brush before it is drawn), `SPEED` (the pen speed
//! 0 to 1, default 0.3 as the preview pen), `SEED`, `DRAW1060=0` (draw narrow pictures at their own width), `NOGRAIN=1` (the tip alone), `END=1` (keep a classic taper's end).
use fl_dab::dynamics::Sense;
use fl_dab::path::Pt;
use fl_dab::soft::EdgeMode;
use fl_dab::spec::DabBrush;
use fl_dab::stroke::{BufferSurface, DabParams, DabStroke};
use fl_import::brushes::bplist::{PlistValue, parse_plist, unarchive};
use fl_import::brushes::{ImportResult, read_brush_file};
use serde_json::{Value, json};
use std::io::{Cursor, Read, Write};

const BG: f64 = 222.0;
const INK: u8 = 20;
const STAMP_AT: [f64; 2] = [530.0, 162.0];
const X0: f64 = 119.0;
const X1: f64 = 932.0;
const POINTS: usize = 36;
const PRESSURE_LO: f64 = 0.105925;
const PRESSURE_HI: f64 = 1.003143;
/// The S curve's height at x (a polynomial in u = (x - X0) / (X1 - X0), highest power first).
const COEF: [f64; 10] = [6946.621213230064, -32252.433127350236, 63018.480631854334, -67189.12210248245, 42145.05152660277, -15368.933040048581, 3250.4623800038316, -792.3701380161497, 215.6288492324927, 185.52056211318424];

fn y_at(x: f64) -> f64 {
    let u = (x - X0) / (X1 - X0);
    COEF.iter().fold(0.0, |a, c| a * u + c)
}
fn pressure_at(t: f64) -> f64 {
    PRESSURE_LO + (PRESSURE_HI - PRESSURE_LO) * (std::f64::consts::PI * t).sin()
}
/// The line through the 36 points as a Catmull-Rom curve in steps of about `step` px, each with its pressure.
fn dense(step: f64) -> Vec<[f64; 3]> {
    let pts: Vec<[f64; 2]> = (0..POINTS)
        .map(|i| {
            let t = i as f64 / (POINTS - 1) as f64;
            let x = X0 + t * (X1 - X0);
            [x, y_at(x)]
        })
        .collect();
    let n = POINTS;
    let mut out = Vec::new();
    for i in 0..n - 1 {
        let (p0, p1, p2, p3) = (pts[i.saturating_sub(1)], pts[i], pts[i + 1], pts[(i + 2).min(n - 1)]);
        let steps = ((p2[0] - p1[0]).hypot(p2[1] - p1[1]) / step).ceil().max(1.0) as usize;
        for k in (if i == 0 { 0 } else { 1 })..=steps {
            let t = k as f64 / steps as f64;
            let (t2, t3) = (t * t, t * t * t);
            let f = |a: f64, b: f64, c: f64, d: f64| 0.5 * (2.0 * b + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (-a + 3.0 * b - 3.0 * c + d) * t3);
            out.push([f(p0[0], p1[0], p2[0], p3[0]), f(p0[1], p1[1], p2[1], p3[1]), pressure_at((i as f64 + t) / (n - 1) as f64)]);
        }
    }
    out
}

fn js(v: f64) -> u8 {
    fl_dab::js_round(v).clamp(0.0, 255.0) as u8
}
/// Ink at `alpha` over the grey, as the lab's pictures are.
fn over(alpha: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 3];
    for i in 0..w * h {
        let a = alpha[i] as f64 / 255.0;
        for k in 0..3 {
            out[i * 3 + k] = js(BG * (1.0 - a) + INK as f64 * a);
        }
    }
    out
}
fn write_png(path: &str, rgb: &[u8], w: usize, h: usize) {
    let f = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(rgb).unwrap();
}
/// The alpha channel of a PNG, and its size.
fn read_alpha(bytes: &[u8]) -> Option<(Vec<u8>, usize, usize)> {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let ch = info.color_type.samples();
    let alpha = (0..w * h)
        .map(|i| match info.color_type {
            png::ColorType::Rgba => buf[i * 4 + 3],
            png::ColorType::GrayscaleAlpha => buf[i * 2 + 1],
            _ => 255,
        })
        .collect();
    let _ = ch;
    Some((alpha, w, h))
}

/// One brush's own folder as a plain `.brush` zip, and every entry of it by name.
struct Folder {
    brush: Vec<u8>,
    thumb: Option<Vec<u8>>,
    archive: Option<Vec<u8>>,
}

fn folders(bytes: &[u8]) -> Vec<Folder> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).expect("a zip");
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        if f.is_dir() {
            continue;
        }
        let mut d = Vec::new();
        f.read_to_end(&mut d).unwrap();
        entries.push((f.name().map(|n| n.to_string()).unwrap_or_default(), d));
    }
    let mut dirs: Vec<String> = Vec::new();
    for (n, _) in &entries {
        if let Some((d, rest)) = n.split_once('/')
            && rest == "Brush.archive"
            && d != "Reset"
            && !dirs.contains(&d.to_string())
        {
            dirs.push(d.to_string());
        }
    }
    let make = |prefix: &str| -> Folder {
        let mut buf = Cursor::new(Vec::new());
        let mut w = zip::ZipWriter::new(&mut buf);
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let (mut thumb, mut archive) = (None, None);
        for (n, d) in &entries {
            if !n.starts_with(prefix) || n[prefix.len()..].starts_with("Reset/") {
                continue;
            }
            let short = &n[prefix.len()..];
            if short == "QuickLook/Thumbnail.png" {
                thumb = Some(d.clone());
            }
            if short == "Brush.archive" {
                archive = Some(d.clone());
            }
            w.start_file(short, opt).unwrap();
            w.write_all(d).unwrap();
        }
        w.finish().unwrap();
        Folder { brush: buf.into_inner(), thumb, archive }
    };
    if dirs.is_empty() { vec![make("")] } else { dirs.iter().map(|d| make(&format!("{d}/"))).collect() }
}

fn raw_num(d: &PlistValue, k: &str) -> f64 {
    let PlistValue::Dict(d) = d else { return 0.0 };
    match d.get(k) {
        Some(PlistValue::Num(n)) => *n,
        Some(PlistValue::Bool(b)) => *b as u8 as f64,
        _ => 0.0,
    }
}

fn draw(brush: &DabBrush, stamp: bool, w: usize, h: usize, seed: f64, speed: f64, clip_x: f64) -> Vec<u8> {
    let k = w as f64 / 1060.0;
    let mut p = DabParams::new(brush.clone(), [INK, INK, INK, 255], EdgeMode::Smooth);
    p.seed = Some(seed);
    let mut s = DabStroke::new(BufferSurface::new(vec![0; w * h * 4], w, h), p);
    let (size, flow) = (brush.size, brush.flow);
    if stamp {
        s.move_to(Pt { x: STAMP_AT[0] * k, y: STAMP_AT[1] * k }, size, flow, &Sense { pressure: Some(1.0), speed: Some(0.0), ..Sense::default() });
        s.finish();
    } else {
        let mut first = true;
        for q in dense(1.5 / k) {
            let (x, y) = (q[0] * k, q[1] * k);
            if x > clip_x {
                break;
            }
            s.move_to(Pt { x, y }, size, flow, &Sense { pressure: Some(q[2]), speed: Some(if first { 0.0 } else { speed }), ..Sense::default() });
            first = false;
        }
        s.finish();
    }
    let px = s.into_surface().pixels;
    (0..w * h).map(|i| px[i * 4 + 3]).collect()
}

/// A narrow picture drawn on the 1060 wide canvas (where the importer's sizes and the grain are measured) and shrunk by box averaging,
/// as Procreate makes its own from the one preview canvas. `DRAW1060=0` draws it at its own width instead.
fn draw_scaled(brush: &DabBrush, stamp: bool, w: usize, h: usize, seed: f64, speed: f64, clip_x: f64) -> Vec<u8> {
    if w >= 1060 || std::env::var("DRAW1060").is_ok_and(|v| v == "0") {
        return draw(brush, stamp, w, h, seed, speed, clip_x);
    }
    let f = 1060.0 / w as f64;
    let (bw, bh) = (1060usize, (h as f64 * f).round() as usize);
    let big = draw(brush, stamp, bw, bh, seed, speed, clip_x * f);
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let (mut a, mut n) = (0.0, 0.0);
            for yy in (y as f64 * f).floor() as usize..bh.min(((y + 1) as f64 * f).floor() as usize) {
                for xx in (x as f64 * f).floor() as usize..bw.min(((x + 1) as f64 * f).floor() as usize) {
                    a += big[yy * bw + xx] as f64;
                    n += 1.0;
                }
            }
            out[y * w + x] = if n > 0.0 { js(a / n) } else { 0 };
        }
    }
    out
}

fn main() {
    let mut a = std::env::args().skip(1);
    let out = a.next().expect("an output folder");
    let label = a.next().expect("a label");
    let files: Vec<String> = a.collect();
    std::fs::create_dir_all(&out).unwrap();
    let only = std::env::var("ONLY").ok();
    let tweak: Option<Value> = std::env::var("TWEAK").ok().and_then(|t| serde_json::from_str(&t).ok());
    let speed = std::env::var("SPEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0.3);
    let seed = std::env::var("SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(7.0);
    let mut meta = Vec::new();
    for file in files {
        let bytes = std::fs::read(&file).unwrap();
        for f in folders(&bytes) {
            let Some(thumb) = &f.thumb else { continue };
            let b = match read_brush_file(&f.brush, "one.brush") {
                ImportResult::Ok { brushes, .. } => brushes.into_iter().next().unwrap(),
                ImportResult::Err { error, .. } => {
                    eprintln!("{file}: {error}");
                    continue;
                }
            };
            if only.as_deref().is_some_and(|o| !b.name.contains(o)) {
                continue;
            }
            let raw = f.archive.as_ref().and_then(|a| parse_plist(a).ok()).and_then(|p| unarchive(&p).ok().flatten()).unwrap_or(PlistValue::Null);
            let stamp = raw_num(&raw, "stamp") != 0.0;
            let Some((talpha, w, h)) = read_alpha(thumb) else { continue };
            let safe: String = {
                let mut s = String::new();
                for c in b.name.chars() {
                    if c.is_ascii_alphanumeric() {
                        s.push(c);
                    } else if !s.ends_with('_') {
                        s.push('_');
                    }
                }
                s
            };
            let mut dab = b.dab.clone();
            // A classic (version 0) taper's end is drawn when the pen lifts, which Procreate's picture never shows.
            // A taper that only fades (size 0, opacity on) is the exception: Procreate's pictures of those dissolve at the right end as at the left.
            let fade_only = dab.get("taper").is_some_and(|t| t["size"].as_f64().unwrap_or(1.0) <= 0.01 && t["opacity"].as_f64().unwrap_or(0.0) > 0.0);
            if std::env::var("END").is_err() && raw_num(&raw, "taperVersion") < 1.0 && !fade_only && let Some(t) = dab.get_mut("taper") {
                t["end"] = Value::from(0);
            }
            if std::env::var("NOGRAIN").is_ok() {
                dab["grain"] = Value::Null;
            }
            if let (Some(Value::Object(tw)), Some(o)) = (&tweak, dab.as_object_mut()) {
                for (k, v) in tw {
                    o.insert(k.clone(), v.clone());
                }
            }
            write_png(&format!("{out}/{safe}-pro.png"), &over(&talpha, w, h), w, h);
            let brush = DabBrush::clean(&dab);
            let ours = draw_scaled(&brush, stamp, w, h, seed, speed, f64::INFINITY);
            write_png(&format!("{out}/{safe}-{label}.png"), &over(&ours, w, h), w, h);
            // A picture much shorter than the stroke: Procreate cut it short. Draw ours cut at the same place with no end taper.
            let (mut first_x, mut last_x) = (w, 0);
            for x in 0..w {
                if (0..h).any(|y| talpha[y * w + x] > 12) {
                    first_x = first_x.min(x);
                    last_x = x;
                }
            }
            let clip_path = format!("{out}/{safe}-{label}clip.png");
            if (last_x as f64 - first_x as f64) < 500.0 * (w as f64 / 1060.0) && !stamp {
                let mut cut = dab.clone();
                if let Some(t) = b.dab.get("taper") {
                    let mut t = t.clone();
                    t["end"] = Value::from(0);
                    cut["taper"] = t;
                }
                let cb = DabBrush::clean(&cut);
                write_png(&clip_path, &over(&draw_scaled(&cb, stamp, w, h, seed, speed, last_x as f64), w, h), w, h);
            } else {
                std::fs::copy(format!("{out}/{safe}-{label}.png"), &clip_path).unwrap();
            }
            println!("{}\t{}px\tsp {:.3}\tstamp {stamp}", b.name, brush.size.round(), dab["spacing"].as_f64().unwrap_or(0.0));
            meta.push(json!({ "name": b.name, "safe": safe, "size": brush.size.round(), "spacing": dab["spacing"].as_f64().unwrap_or(0.0), "scatter": dab["scatter"].as_f64().unwrap_or(0.0), "w": w, "h": h, "stamp": stamp, "dab": dab }));
        }
    }
    std::fs::write(format!("{out}/meta-{label}.json"), serde_json::to_string_pretty(&meta).unwrap()).unwrap();
}
