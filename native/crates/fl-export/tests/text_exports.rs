//! Text in Lottie, the moving SVG and PDF, held to what today's TypeScript writes in Chromium (`scripts/native/text-goldens.cjs`
//! with `TEXT_GOLDENS=exports`, goldens in `native/goldens/text/exports.json.gz`).
//!
//! The writing around the letters (layers, transforms, colours, structure) must match to the letter, with numbers within what two
//! text measurers do (Chromium and the native shaper differ by under 0.15 px). Today's letters are traced from a picture and ours are
//! the font's own outlines, so a letter's curve points are compared by how many shapes there are and the box they cover.

use fl_export::lottie::js;
use fl_export::lottie_build::{base64_decode, lottie_export, LottieOptions, PictureLook};
use fl_export::pdf::{write_pdf, PdfOptions};
use fl_export::svg_anim::{animated_svg_export, AnimatedSvgOptions};
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;

fn text_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/text")
}

fn cases() -> Vec<Value> {
    let mut s = Vec::new();
    flate2::read::GzDecoder::new(std::fs::read(text_dir().join("exports.json.gz")).unwrap().as_slice()).read_to_end(&mut s).unwrap();
    let v: Value = serde_json::from_slice(&s).unwrap();
    v["cases"].as_array().unwrap().clone()
}

fn load(c: &Value) -> fl_format::load::Loaded {
    fl_format::load::load_file(&std::fs::read(text_dir().join(c["doc"].as_str().unwrap())).unwrap()).unwrap()
}

/// Splits a text into its numbers and the words between them.
fn pieces(t: &str) -> (Vec<String>, Vec<f64>) {
    let re = regex::Regex::new(r"-?\d+(?:\.\d+)?(?:e[+-]?\d+)?").unwrap();
    let mut words = Vec::new();
    let mut nums = Vec::new();
    let mut at = 0;
    for m in re.find_iter(t) {
        words.push(t[at..m.start()].to_string());
        nums.push(m.as_str().parse().unwrap());
        at = m.end();
    }
    words.push(t[at..].to_string());
    (words, nums)
}

/// None when the two are the same words with numbers within `tol`, else what differs first.
fn close(got: &str, want: &str, tol: f64) -> Option<String> {
    let (gw, gn) = pieces(got);
    let (ww, wn) = pieces(want);
    if gw != ww || gn.len() != wn.len() {
        let at = gw.iter().zip(&ww).position(|(a, b)| a != b).unwrap_or(0);
        let ctx = |w: &[String], n: &[f64]| w.iter().zip(n).skip(at.saturating_sub(4)).take(8).map(|(w, n)| format!("{w}{n}")).collect::<String>() + w.get(at + 4).map(String::as_str).unwrap_or("");
        return Some(format!("different text near item {at} ({} vs {} numbers)\n   ours: {}\n   want: {}", gn.len(), wn.len(), ctx(&gw, &gn), ctx(&ww, &wn)));
    }
    let bad: Vec<usize> = (0..gn.len()).filter(|&i| (gn[i] - wn[i]).abs() > tolerance(&gw, i, tol)).collect();
    let i = *bad.first()?;
    let ctx = |w: &[String], n: &[f64]| w.iter().zip(n).skip(i.saturating_sub(4)).take(8).map(|(w, n)| format!("{w}{n}")).collect::<String>();
    Some(format!("{} numbers differ, the first is number {i}: {} not {}\n   ours: {}\n   want: {}", bad.len(), gn[i], wn[i], ctx(&gw, &gn), ctx(&ww, &wn)))
}

/// The box a growing set of curves covers: the curves' own extremes, not just their points.
type Box4 = (f64, f64, f64, f64);
const EMPTY: Box4 = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);

fn grow(b: &mut Box4, p: [(f64, f64); 4]) {
    for i in 0..=24 {
        let t = i as f64 / 24.0;
        let u = 1.0 - t;
        let (a, c, d, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        let (x, y) = (a * p[0].0 + c * p[1].0 + d * p[2].0 + e * p[3].0, a * p[0].1 + c * p[1].1 + d * p[2].1 + e * p[3].1);
        *b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
    }
}

/// Numbers after these words are boxes: their places may differ by a little (traced letters against the font's own outlines).
fn tolerance(words: &[String], i: usize, tol: f64) -> f64 {
    if words[i].ends_with("\"n\":") || words[i].ends_with("PATHS ") {
        0.0
    } else if words[i.saturating_sub(3)..=i].iter().any(|w| w.contains("\"box\"") || w.contains("PATHS")) {
        2.5
    } else {
        tol
    }
}

/// Where the letters' shapes legitimately differ from today's, by document (and format), with why. Everything else must match.
const KNOWN: &[(&str, &str, &str)] = &[
    ("latin-ext", "lottie pdf", "a mark that sits closer to its letter than a sixth of a pixel is joined to it by today's trace (it works from a picture); here the font's own outlines keep it apart"),
    ("scripts", "lottie pdf", "Hebrew, Arabic, Thai, Hindi and the Asian scripts come from different fallback fonts here and in Chromium, so the letters differ"),
    ("fallback-bold", "lottie pdf", "letters from a fallback font are thickened for bold: today's trace sees a picture of them thickened by Skia, here the outline is thickened, so strokes that nearly touch join in different places"),
    ("anim-slide", "pdf", "letters thrown further than 0.6 of a size from the text's box are cut off by today's trace (its picture has no more room); here they stay"),
    ("anim-rotate", "pdf", "as anim-slide"),
    ("anim-wave", "pdf", "as anim-slide"),
];

/// Cases drawn with fonts the recording machine had installed. Where one is missing the text falls back to another font,
/// so the case is skipped (and says so) rather than failed: CI runners don't have Arial or JetBrains Mono.
const NEEDS_FONTS: &[(&str, &[&str])] =
    &[("system-fonts", &["Arial", "Comic Sans MS", "Courier New", "DejaVu Sans", "Georgia", "JetBrains Mono", "Liberation Serif"]), ("transform", &["Courier New"])];

fn missing_fonts(name: &str) -> Vec<&'static str> {
    NEEDS_FONTS.iter().filter(|c| c.0 == name).flat_map(|c| c.1.iter().copied()).filter(|f| !fl_text::fonts::font_is_here(f)).collect()
}

fn known(name: &str, format: &str) -> Option<&'static str> {
    KNOWN.iter().find(|k| k.0 == name && k.1.split(' ').any(|f| f == format)).map(|k| k.2)
}

// ---------------------------------------------------------------- Lottie

/// Every shape's curve points in a list of items, replaced by how many shapes there are and the box their points cover.
fn mask_paths(v: &mut Value) {
    match v {
        Value::Object(m) => {
            if let Some(Value::Array(items)) = m.get_mut("it") {
                let mut n = 0;
                let mut b = EMPTY;
                let mut keep = Vec::new();
                for it in items.drain(..) {
                    let k = (it.get("ty").and_then(Value::as_str) == Some("sh")).then(|| it["ks"]["k"].clone());
                    match k.filter(|k| k["v"].is_array()) {
                        Some(k) => {
                            n += 1;
                            let pt = |key: &str, i: usize| (k[key][i][0].as_f64().unwrap(), k[key][i][1].as_f64().unwrap());
                            let len = k["v"].as_array().unwrap().len();
                            let closed = k["c"].as_bool().unwrap_or(false);
                            for i in 0..if closed { len } else { len - 1 } {
                                let j = (i + 1) % len;
                                let (v0, v1, o0, i1) = (pt("v", i), pt("v", j), pt("o", i), pt("i", j));
                                grow(&mut b, [v0, (v0.0 + o0.0, v0.1 + o0.1), (v1.0 + i1.0, v1.1 + i1.1), v1]);
                            }
                        }
                        None => keep.push(it),
                    }
                }
                if n > 0 {
                    keep.insert(0, serde_json::json!({"ty": "sh*", "n": n, "box": [b.0, b.1, b.2, b.3]}));
                }
                *items = keep;
            }
            for x in m.values_mut() {
                mask_paths(x);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(mask_paths),
        _ => {}
    }
}

#[test]
fn text_in_lottie_is_like_todays() {
    let mut report = String::new();
    let mut failed = Vec::new();
    for c in cases() {
        let name = c["name"].as_str().unwrap();
        let missing = missing_fonts(name);
        if !missing.is_empty() {
            report += &format!("{name:<20} skipped: this computer has no {}\n", missing.join(", "));
            continue;
        }
        let loaded = load(&c);
        let out = lottie_export(&loaded.doc, &loaded.blobs, &LottieOptions { pictures: PictureLook::Sharp, ..Default::default() });
        let mut got: Value = serde_json::from_str(&js(&out.data)).unwrap();
        let mut want: Value = serde_json::from_str(c["lottie"].as_str().unwrap()).unwrap();
        mask_paths(&mut got);
        mask_paths(&mut want);
        let notes_ok = out.notes.iter().map(String::as_str).collect::<Vec<_>>() == c["lottieNotes"].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect::<Vec<_>>();
        match close(&js(&got), &js(&want), 0.9) {
            None if notes_ok => report += &format!("{name:<20} same\n"),
            d => match known(name, "lottie") {
                Some(why) => report += &format!("{name:<20} known: {why}\n"),
                None => {
                    report += &format!("{name:<20} DIFFERS {}\n", d.unwrap_or_else(|| format!("notes: {:?}", out.notes)));
                    failed.push(name.to_string());
                }
            },
        }
    }
    println!("{report}");
    assert!(failed.is_empty(), "{} Lottie files differ: {}\n{report}", failed.len(), failed.join(", "));
}

// ---------------------------------------------------------------- moving SVG

#[test]
fn text_in_the_moving_svg_is_like_todays() {
    let mut report = String::new();
    let mut failed = Vec::new();
    for c in cases() {
        let name = c["name"].as_str().unwrap();
        let missing = missing_fonts(name);
        if !missing.is_empty() {
            report += &format!("{name:<20} skipped: this computer has no {}\n", missing.join(", "));
            continue;
        }
        let loaded = load(&c);
        let out = animated_svg_export(&loaded.doc, &loaded.blobs, &AnimatedSvgOptions::default());
        let notes_ok = out.notes.iter().map(String::as_str).collect::<Vec<_>>() == c["svgNotes"].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect::<Vec<_>>();
        match close(&out.svg, c["svg"].as_str().unwrap(), 0.02) {
            None if notes_ok => report += &format!("{name:<20} same\n"),
            d => {
                report += &format!("{name:<20} DIFFERS {}\n", d.unwrap_or_else(|| format!("notes: {:?}", out.notes)));
                failed.push(name.to_string());
            }
        }
    }
    println!("{report}");
    assert!(failed.is_empty(), "{} moving SVGs differ: {}\n{report}", failed.len(), failed.join(", "));
}

// ---------------------------------------------------------------- PDF

/// A PDF's page streams as text, each run of path drawing replaced by how many shapes it has and the box it covers.
fn pdf_pages(bytes: &[u8]) -> String {
    let re = regex::bytes::Regex::new(r"(?-u)stream\n").unwrap();
    let end = regex::bytes::Regex::new(r"(?-u)\nendstream").unwrap();
    let mut out = String::new();
    let mut at = 0;
    while let Some(m) = re.find_at(bytes, at) {
        let Some(e) = end.find_at(bytes, m.end()) else { break };
        let mut s = Vec::new();
        if flate2::read::ZlibDecoder::new(&bytes[m.end()..e.start()]).read_to_end(&mut s).is_ok() {
            let t = String::from_utf8_lossy(&s).to_string();
            if t.contains(" rg") || t.contains(" re") {
                out += &mask_pdf_paths(&t);
                out.push('\n');
            }
        }
        at = e.end();
    }
    out
}

fn mask_pdf_paths(t: &str) -> String {
    let mut out = String::new();
    let (mut n, mut b, mut cur) = (0, EMPTY, (0.0, 0.0));
    let flush = |out: &mut String, n: &mut i32, b: &mut Box4| {
        if *n > 0 {
            *out += &format!("PATHS {n} {} {} {} {}\n", b.0, b.1, b.2, b.3);
            *n = 0;
            *b = EMPTY;
        }
    };
    for line in t.lines() {
        let f: Vec<&str> = line.split(' ').collect();
        let op = f.last().copied().unwrap_or("");
        let nums: Vec<f64> = f[..f.len() - 1].iter().filter_map(|x| x.parse().ok()).collect();
        match op {
            "m" if nums.len() == 2 => {
                n += 1;
                cur = (nums[0], nums[1]);
                b = (b.0.min(cur.0), b.1.min(cur.1), b.2.max(cur.0), b.3.max(cur.1));
            }
            "l" if nums.len() == 2 => {
                let p = (nums[0], nums[1]);
                grow(&mut b, [cur, cur, p, p]);
                cur = p;
            }
            "c" if nums.len() == 6 => {
                let p = (nums[4], nums[5]);
                grow(&mut b, [cur, (nums[0], nums[1]), (nums[2], nums[3]), p]);
                cur = p;
            }
            "h" => {}
            _ => {
                flush(&mut out, &mut n, &mut b);
                out += line;
                out.push('\n');
            }
        }
    }
    flush(&mut out, &mut n, &mut b);
    out
}

#[test]
fn text_in_pdf_is_like_todays() {
    let mut report = String::new();
    let mut failed = Vec::new();
    for c in cases() {
        let name = c["name"].as_str().unwrap();
        let missing = missing_fonts(name);
        if !missing.is_empty() {
            report += &format!("{name:<20} skipped: this computer has no {}\n", missing.join(", "));
            continue;
        }
        let loaded = load(&c);
        let frames: Vec<usize> = c["pdfFrames"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect();
        let background = Some(loaded.doc.get("background").and_then(|b| b.as_str()).map(String::from).unwrap_or_else(|| "#ffffff".into()));
        let title = loaded.doc.get("name").and_then(|n| n.as_str()).filter(|n| !n.is_empty()).unwrap_or("Untitled").to_string();
        let out = write_pdf(&loaded.doc, &loaded.blobs, &PdfOptions { frames, scale: 1.0, background, title, crisp: false, threads: 0, native: false, ai: false }, &|_| {});
        let (got, want) = (pdf_pages(&out.bytes), pdf_pages(&base64_decode(c["pdf"].as_str().unwrap())));
        match close(&got, &want, 0.9) {
            None => report += &format!("{name:<20} same\n"),
            Some(d) => match known(name, "pdf") {
                Some(why) => report += &format!("{name:<20} known: {why}\n"),
                None => {
                    report += &format!("{name:<20} DIFFERS {d}\n");
                    failed.push(name.to_string());
                }
            },
        }
    }
    println!("{report}");
    assert!(failed.is_empty(), "{} PDFs differ: {}\n{report}", failed.len(), failed.join(", "));
}


