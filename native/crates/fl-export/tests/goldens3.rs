//! The third wave's writers held to what today's TypeScript writes (`test/native/export3.gen.test.ts`, goldens in
//! `native/goldens/export`): Lottie and dotLottie, the moving SVG, PDF, the Godot clip flow script, stickers and slices.

use fl_export::lottie::js;
use fl_export::lottie_build::{base64_decode, lottie_export, LottieOptions, PictureLook};
use fl_export::pngio::decode_png;
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/export")
}

fn read_gz(rel: &str) -> Value {
    let mut s = Vec::new();
    flate2::read::GzDecoder::new(std::fs::read(dir().join(rel)).unwrap().as_slice()).read_to_end(&mut s).unwrap();
    serde_json::from_slice(&s).unwrap()
}

fn load_doc(name: &str) -> fl_format::load::Loaded {
    let bytes = std::fs::read(dir().join("../render/docs").join(format!("{name}.frameling"))).unwrap();
    fl_format::load::load_file(&bytes).unwrap()
}

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325u64, |h, x| (h ^ *x as u64).wrapping_mul(0x100000001b3))
}

/// Pictures inside a Lottie file written by two different PNG encoders: compared by their pixels.
fn strip_pictures(v: &mut Value) {
    match v {
        Value::Object(m) => {
            if let Some(Value::String(p)) = m.get("p") {
                if let Some(b64) = p.strip_prefix("data:image/png;base64,") {
                    let img = decode_png(&base64_decode(b64)).unwrap();
                    let tag = format!("png:{}x{}:{:x}", img.width, img.height, fnv(&img.rgba));
                    m.insert("p".into(), Value::String(tag));
                }
            }
            for x in m.values_mut() {
                strip_pictures(x);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(strip_pictures),
        _ => {}
    }
}

fn norm(text: &str) -> String {
    let mut v: Value = serde_json::from_str(text).unwrap();
    strip_pictures(&mut v);
    js(&v)
}

/// What this version leaves out, by case name prefix, with why. Everything else must match to the letter.
const KNOWN_LOTTIE: &[(&str, &str)] = &[
    ("tilemap-non-square", "a map of tiles that are not square, turned on their diagonal: laid tile by tile, not as one picture"),
    ("kitchen-sink", "text (this file was written without a canvas, so today's left it out; text is held by text_exports.rs), and effects Lottie has no word for (they need pictures drawn by the renderer)"),
];

/// The documents with effects Lottie has no word for. Today's file here was written without a canvas, so it left them out; this version
/// bakes them into pictures, and those are held to today's written in Chromium (`pictures.rs`).
const BAKED_LOTTIE: &[&str] = &["fx-glow", "fx-adjust", "fx-outline", "fx-pixelate", "fx-grain", "fx-wave", "fx-fringe", "fx-vignette", "fx-motionblur", "fx-stack", "fx-shape", "fx-symbol", "fx-tooth-layer"];

fn first_diff(got: &str, want: &str) -> String {
    let at = got.bytes().zip(want.bytes()).position(|(a, b)| a != b).unwrap_or(got.len().min(want.len()));
    let ctx = |s: &str| s.chars().skip(at.saturating_sub(70)).take(160).collect::<String>();
    format!("at {at}\n   ours: {}\n   want: {}", ctx(got), ctx(want))
}

#[test]
fn lottie_is_the_same_text_as_todays() {
    let all = read_gz("lottie.json.gz");
    let mut report = String::new();
    let (mut same, mut known, mut failed) = (0, 0, Vec::new());
    for c in all["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let docname = c["doc"].as_str().unwrap();
        let loaded = load_doc(docname);
        let o = &c["opts"];
        let opts = LottieOptions {
            range: o.get("range").map(|r| (r["start"].as_f64().unwrap(), r["end"].as_f64().unwrap())),
            transparent: o["transparent"].as_bool().unwrap_or(false),
            pictures: PictureLook::Sharp,
            soft_as_pictures: o["softAndShadow"].as_str() == Some("pictures"),
            order: o.get("order").map(|a| a.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect()),
        };
        let out = lottie_export(&loaded.doc, &loaded.blobs, &opts);
        let (got, want) = (norm(&js(&out.data)), norm(c["json"].as_str().unwrap()));
        let why = KNOWN_LOTTIE.iter().find(|k| name.starts_with(k.0)).map(|k| k.1).or_else(|| BAKED_LOTTIE.iter().any(|b| docname.starts_with(b)).then_some("effects baked into pictures; today's here has none (no canvas), see pictures.rs"));
        if got == want {
            same += 1;
            report += &format!("{name:<40} same\n");
        } else if let Some(why) = why {
            known += 1;
            report += &format!("{name:<40} known: {why}\n");
        } else {
            report += &format!("{name:<40} DIFFERS {}\n", first_diff(&got, &want));
            failed.push(name.to_string());
        }
    }
    report += &format!("\n{same} same, {known} known, {} differ\n", failed.len());
    let _ = std::fs::create_dir_all(dir().join("../../target"));
    let _ = std::fs::write(dir().join("../../target/lottie-report.txt"), &report);
    println!("{report}");
    assert!(failed.is_empty(), "{} Lottie files differ: {}", failed.len(), failed.join(", "));
}

// ---------------------------------------------------------------- dotLottie

fn unzip_all(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..z.len()).map(|i| {
        let mut f = z.by_index(i).unwrap();
        let mut b = Vec::new();
        f.read_to_end(&mut b).unwrap();
        (f.name().map(|n| n.to_string()).unwrap_or_default(), b)
    }).collect()
}

#[test]
fn dotlottie_holds_the_same_files_as_todays() {
    use fl_export::dotlottie::{dot_lottie_bytes, DotLottieOptions};
    let all: Value = serde_json::from_slice(&std::fs::read(dir().join("dotlottie.json")).unwrap()).unwrap();
    for c in all["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let loaded = load_doc(c["doc"].as_str().unwrap());
        let data = lottie_export(&loaded.doc, &loaded.blobs, &LottieOptions { pictures: PictureLook::Sharp, ..Default::default() }).data;
        let opts = DotLottieOptions { generator: "Frameling".into(), r#loop: c["loop"].as_bool().unwrap(), version: c["version"].as_u64().unwrap() as u8 };
        let ours = unzip_all(&dot_lottie_bytes(&data, &opts));
        let theirs = unzip_all(&std::fs::read(dir().join(c["file"].as_str().unwrap())).unwrap());
        let names = |v: &[(String, Vec<u8>)]| v.iter().map(|x| x.0.clone()).collect::<Vec<_>>();
        assert_eq!(names(&ours), names(&theirs), "{name}: the files and their order");
        for ((n, a), (_, b)) in ours.iter().zip(&theirs) {
            if n.ends_with(".json") {
                assert_eq!(String::from_utf8_lossy(a), String::from_utf8_lossy(b), "{name}: {n}");
            } else {
                let (x, y) = (decode_png(a).unwrap(), decode_png(b).unwrap());
                assert_eq!((x.width, x.height, x.rgba), (y.width, y.height, y.rgba), "{name}: {n}");
            }
        }
    }
}

// ---------------------------------------------------------------- the moving SVG

/// The counter ids (`fx3`, `mk12`, `base7`) renamed in the order they first appear, so two runs with different counters compare.
fn normalise_ids(svg: &str) -> String {
    let re = regex::Regex::new(r##"(id="|#|href="#)((?:fx|mk|base)[0-9a-z]+)"##).unwrap();
    let mut seen: Vec<String> = Vec::new();
    re.replace_all(svg, |c: &regex::Captures| {
        let id = c[2].to_string();
        let k = match seen.iter().position(|s| *s == id) {
            Some(k) => k,
            None => {
                seen.push(id);
                seen.len() - 1
            }
        };
        format!("{}ID{}", &c[1], k)
    })
    .into_owned()
}

/// What the moving SVG leaves out by case name prefix, with why.
const KNOWN_MOVING: &[(&str, &str)] = &[
    ("tilemap-non-square", "a map of tiles that are not square, turned on their diagonal: laid tile by tile, not as one picture"),
    ("kitchen-sink", "text (this file was written without a canvas, so today's left it out; text is held by text_exports.rs)"),
];

#[test]
fn the_moving_svg_is_the_same_text_as_todays() {
    use fl_export::svg_anim::{animated_svg_export, AnimatedSvgOptions};
    let all = read_gz("movingsvg.json.gz");
    let mut report = String::new();
    let (mut same, mut known, mut failed) = (0, 0, Vec::new());
    for c in all["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let loaded = load_doc(c["doc"].as_str().unwrap());
        let o = &c["opts"];
        let opts = AnimatedSvgOptions {
            range: o.get("range").map(|r| (r["start"].as_u64().unwrap() as usize, r["end"].as_u64().unwrap() as usize)),
            order: o.get("order").map(|a| a.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect()),
            scale: o["scale"].as_f64().unwrap_or(1.0),
            transparent: o["transparent"].as_bool().unwrap_or(false),
            r#loop: o["loop"].as_bool().unwrap_or(true),
        };
        let out = animated_svg_export(&loaded.doc, &loaded.blobs, &opts);
        let (got, want) = (normalise_ids(&out.svg), normalise_ids(c["svg"].as_str().unwrap()));
        let why = KNOWN_MOVING.iter().find(|k| name.starts_with(k.0)).map(|k| k.1);
        if got == want {
            same += 1;
            report += &format!("{name:<40} same\n");
        } else if let Some(why) = why {
            known += 1;
            report += &format!("{name:<40} known: {why}\n");
        } else {
            report += &format!("{name:<40} DIFFERS {}\n", first_diff(&got, &want));
            failed.push(name.to_string());
        }
    }
    report += &format!("\n{same} same, {known} known, {} differ\n", failed.len());
    let _ = std::fs::write(dir().join("../../target/movingsvg-report.txt"), &report);
    println!("{report}");
    assert!(failed.is_empty(), "{} moving SVGs differ: {}", failed.len(), failed.join(", "));
}

// ---------------------------------------------------------------- PDF

/// A PDF as its objects: each as text, with every Flate stream opened and the stream lengths left out.
fn pdf_objects(bytes: &[u8]) -> Vec<(u32, String)> {
    let re = regex::bytes::Regex::new(r"(?-u)\n?(\d+) 0 obj\n").unwrap();
    let marks: Vec<(usize, usize, u32)> = re.captures_iter(bytes).map(|c| (c.get(0).unwrap().start(), c.get(0).unwrap().end(), String::from_utf8_lossy(&c[1]).parse().unwrap())).collect();
    let mut out = Vec::new();
    for (k, (_, body_start, id)) in marks.iter().enumerate() {
        let end = marks.get(k + 1).map_or(bytes.len(), |m| m.0);
        let mut body = &bytes[*body_start..end];
        if let Some(at) = body.windows(8).rposition(|w| w == b"\nendobj\n") {
            body = &body[..at + 7];
        }
        let body = body.strip_suffix(b"endobj").unwrap_or(body);
        let body = body.strip_suffix(b"\n").unwrap_or(body);
        let text = match body.windows(7).position(|w| w == b"stream\n") {
            Some(at) if body.starts_with(b"<<") => {
                let head = String::from_utf8_lossy(&body[..at]).to_string();
                let data = body[at + 7..].strip_suffix(b"\nendstream").unwrap_or(&body[at + 7..]);
                let head = regex::Regex::new(r"/Length \d+").unwrap().replace(&head, "/Length N").to_string();
                if head.contains("/FlateDecode") {
                    let mut s = Vec::new();
                    flate2::read::ZlibDecoder::new(data).read_to_end(&mut s).unwrap();
                    format!("{head}stream\n{}", String::from_utf8_lossy(&s))
                } else {
                    format!("{head}stream\n{} bytes", data.len())
                }
            }
            _ => String::from_utf8_lossy(body).to_string(),
        };
        out.push((*id, text));
    }
    out
}

/// What this version leaves out of a PDF, by document name, with why.
const KNOWN_PDF: &[(&str, &str)] = &[
    ("kitchen-sink", "text (this file was written without a canvas, so today's left it out; text is held by text_exports.rs), and the layers on bones (held by pictures.rs, with a canvas)"),
    ("tilemap", "a tile map in a PDF is one picture from the renderer, within the render tolerance and not byte for byte"),
];

#[test]
fn pdfs_have_the_same_objects_as_todays() {
    use fl_export::pdf::{write_pdf, PdfOptions};
    let all = read_gz("pdf.json.gz");
    let mut report = String::new();
    let (mut same, mut known, mut failed) = (0, 0, Vec::new());
    for c in all["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let docname = c["doc"].as_str().unwrap();
        if c.get("threw").is_some() {
            // Today's PDF needs a canvas for the layers that come in as pictures; the goldens have none to compare with.
            known += 1;
            report += &format!("{name:<40} known: today's needs a canvas for its pictures, so the golden has none\n");
            continue;
        }
        let loaded = load_doc(docname);
        let o = &c["opts"];
        let frames: Vec<usize> = o["range"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect();
        let transparent = o["transparent"].as_bool().unwrap();
        let background = if transparent { None } else { Some(loaded.doc.get("background").and_then(|b| b.as_str()).map(String::from).unwrap_or_else(|| "#ffffff".into())) };
        let title = loaded.doc.get("name").and_then(|n| n.as_str()).filter(|n| !n.is_empty()).unwrap_or("Untitled").to_string();
        let out = write_pdf(&loaded.doc, &loaded.blobs, &PdfOptions { frames, scale: o["scale"].as_f64().unwrap(), background, title, crisp: false, threads: 0, native: false, ai: false }, &|_| {});
        let ours = pdf_objects(&out.bytes);
        let want = pdf_objects(&base64_decode(c["pdf"].as_str().unwrap()));
        let why = KNOWN_PDF.iter().find(|k| docname.starts_with(k.0)).map(|k| k.1);
        if ours == want {
            same += 1;
            report += &format!("{name:<40} same ({} objects)\n", ours.len());
        } else if let Some(why) = why {
            known += 1;
            report += &format!("{name:<40} known: {why}\n");
        } else {
            let at = ours.iter().zip(&want).position(|(a, b)| a != b).unwrap_or(ours.len().min(want.len()));
            let (a, b) = (ours.get(at), want.get(at));
            let show = |x: Option<&(u32, String)>| x.map(|(id, t)| format!("obj {id}: {}", t.chars().take(300).collect::<String>())).unwrap_or_else(|| "(none)".into());
            report += &format!("{name:<40} DIFFERS at object #{at} ({} vs {} objects)\n   ours: {}\n   want: {}\n", ours.len(), want.len(), show(a), show(b));
            failed.push(name.to_string());
        }
    }
    report += &format!("\n{same} same, {known} known, {} differ\n", failed.len());
    let _ = std::fs::write(dir().join("../../target/pdf-report.txt"), &report);
    println!("{report}");
    assert!(failed.is_empty(), "{} PDFs differ: {}", failed.len(), failed.join(", "));
}

/// The PDF's pages drawn by a PDF reader (poppler's `pdftoppm`, when this machine has it) look like the render goldens: the same
/// shapes in the same places, the edges and gradients within what two different rasterisers do.
#[test]
fn pdf_pages_look_like_the_render_goldens() {
    use fl_export::pdf::{write_pdf, PdfOptions};
    if std::process::Command::new("pdftoppm").arg("-v").output().is_err() {
        println!("no pdftoppm here: skipped");
        return;
    }
    let cases: Value = serde_json::from_slice(&std::fs::read(dir().join("../render/cases.json")).unwrap()).unwrap();
    let tmp = std::env::temp_dir().join(format!("fl-pdf-look-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut seen: Vec<String> = Vec::new();
    let mut worst: (f64, String) = (0.0, String::new());
    let mut report = String::new();
    for c in cases["cases"].as_array().unwrap() {
        let (name, docname) = (c["name"].as_str().unwrap(), c["doc"].as_str().unwrap());
        // Plain whole-stage pictures at the document's size, on the page colour.
        if c["scale"].as_f64() != Some(1.0) || c["options"]["background"] == Value::Bool(false) || seen.iter().any(|d| d == docname) || docname.starts_with("kitchen") || docname.starts_with("blend-") || docname.starts_with("camera") {
            continue;
        }
        let loaded = load_doc(docname);
        let frame = c["frame"].as_u64().unwrap() as usize;
        let bg = loaded.doc.get("background").and_then(|b| b.as_str()).map(String::from).unwrap_or_else(|| "#ffffff".into());
        let out = write_pdf(&loaded.doc, &loaded.blobs, &PdfOptions { frames: vec![frame], scale: 1.0, background: Some(bg), title: "t".into(), crisp: false, threads: 0, native: false, ai: false }, &|_| {});
        let pdf = tmp.join(format!("{name}.pdf"));
        std::fs::write(&pdf, &out.bytes).unwrap();
        let png_base = tmp.join(name);
        // 72 dpi: a point is a pixel, so the page is the picture's size.
        let ok = std::process::Command::new("pdftoppm").args(["-png", "-r", "72", "-singlefile"]).arg(&pdf).arg(&png_base).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            continue;
        }
        let got = decode_png(&std::fs::read(tmp.join(format!("{name}.png"))).unwrap()).unwrap();
        let want = decode_png(&std::fs::read(dir().join("../render").join(format!("{name}.png"))).unwrap()).unwrap();
        if (got.width, got.height) != (want.width, want.height) {
            report += &format!("{name}: size {}x{} vs {}x{}\n", got.width, got.height, want.width, want.height);
            continue;
        }
        let mut sum = 0.0;
        for (a, b) in got.rgba.chunks(4).zip(want.rgba.chunks(4)) {
            // Over white, so see-through pixels compare as what you see.
            let flat = |p: &[u8]| (0..3).map(|i| p[i] as f64 * p[3] as f64 / 255.0 + 255.0 * (1.0 - p[3] as f64 / 255.0)).collect::<Vec<_>>();
            let (x, y) = (flat(a), flat(b));
            sum += (0..3).map(|i| (x[i] - y[i]).abs()).sum::<f64>() / 3.0;
        }
        let mean = sum / (got.rgba.len() / 4) as f64;
        report += &format!("{name:<36} mean difference {mean:.2} of 255 ({} pictures in the file)\n", out.pictures);
        if mean > worst.0 {
            worst = (mean, name.to_string());
        }
        seen.push(docname.to_string());
    }
    println!("{report}");
    let _ = std::fs::write(dir().join("../../target/pdf-look-report.txt"), &report);
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(seen.len() > 20, "only {} pages compared", seen.len());
    // Pixel art comes in as a picture at twice the size that a reader shrinks with its own smoothing, so its hard edges come out soft: that is the most any page is away.
    assert!(worst.0 < 30.0, "{} is {:.2} away from the render golden", worst.1, worst.0);
}

// ---------------------------------------------------------------- the Godot clip flow

#[test]
fn the_godot_clip_flow_is_the_same_text_as_todays() {
    use fl_export::flow::{export_clip_names, flow_manifest, godot_flow_script};
    let all: Value = serde_json::from_slice(&std::fs::read(dir().join("flow.json")).unwrap()).unwrap();
    for c in all["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let doc = &c["doc"];
        let clips = doc["clips"].as_array().unwrap();
        let in_range = |k: &Value| {
            let (a, b) = (k["start"].as_f64().unwrap(), k["end"].as_f64().unwrap());
            a.min(b).max(0.0) <= b.max(a).min(29.0)
        };
        let names = export_clip_names(clips, &in_range, true);
        let m = flow_manifest(doc, &|k| names.get(k["id"].as_str().unwrap()).cloned());
        match (&m, &c["manifest"]) {
            (None, Value::Null) => {}
            (Some(m), want) => {
                assert_eq!(js(m), js(want), "{name}: the flow");
                assert_eq!(godot_flow_script(m, "hero.tres"), c["script"].as_str().unwrap(), "{name}: the script");
            }
            (None, _) => panic!("{name}: no flow where today's has one"),
        }
    }
}
