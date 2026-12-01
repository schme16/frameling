//! The Illustrator file held to what today's TypeScript writes (`test/native/export4.gen.test.ts`, goldens in `native/goldens/export`):
//! Illustrator's own data (the layers, artboards, gradients, pictures and live text) text for text, and the PDF part around it object for
//! object.

use fl_export::lottie_build::base64_decode;
use fl_export::pdf::{write_pdf, PdfOptions};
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

fn load(from: &str, name: &str) -> fl_format::load::Loaded {
    let path = if from == "render" { dir().join("../render/docs").join(format!("{name}.frameling")) } else { dir().join("ai/docs").join(format!("{name}.frameling")) };
    fl_format::load::load_file(&std::fs::read(path).unwrap()).unwrap()
}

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
        // The time the file was written is the one thing that is different every run.
        let text = regex::Regex::new(r"D:\d{14}Z").unwrap().replace_all(&text, "D:TIME").to_string();
        out.push((*id, text));
    }
    out
}

/// Illustrator's part of the file, the way Illustrator finds it: the header and the private blocks.
fn illustrator_part(objs: &[(u32, String)]) -> Vec<String> {
    let Some((_, dict)) = objs.iter().find(|(_, t)| t.contains("/NumBlock")) else { return vec![] };
    let re = regex::Regex::new(r"/(AIMetaData|AIPrivateData\d+) (\d+) 0 R").unwrap();
    re.captures_iter(dict).map(|c| {
        let id: u32 = c[2].parse().unwrap();
        format!("{}: {}", &c[1], objs.iter().find(|o| o.0 == id).map(|o| o.1.clone()).unwrap_or_default())
    }).collect()
}

/// What this version holds back, by case name, with why.
fn known(name: &str, doc: &str) -> Option<&'static str> {
    if doc.starts_with("kitchen-sink") {
        return Some("text outlines (this file was written without a canvas, so today's left them out; text is held by text_exports.rs; the layers on bones are held by pictures.rs, which has today's with a canvas)");
    }
    if doc.starts_with("tilemap") {
        return Some("a tile map in a PDF is one picture from the renderer, within the render tolerance and not byte for byte");
    }
    if doc.starts_with("ai-text") || name.starts_with("ai-text") {
        return Some("the letter outlines of the PDF part (today's, written without a canvas, has none); Illustrator's own data is held exactly");
    }
    None
}

#[test]
fn illustrator_files_have_the_same_data_as_todays() {
    // The goldens were written where no font is installed.
    fl_export::ai_text::use_installed_fonts(false);
    let all = read_gz("ai.json.gz");
    let mut report = String::new();
    let (mut same, mut known_n, mut failed) = (0, 0, Vec::new());
    for c in all["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let docname = c["doc"].as_str().unwrap();
        if c.get("threw").is_some() {
            known_n += 1;
            report += &format!("{name:<44} known: today's needs a canvas for its pictures, so the golden has none\n");
            continue;
        }
        let loaded = load(c["from"].as_str().unwrap(), docname);
        let o = &c["opts"];
        let frames: Vec<usize> = o["range"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect();
        let transparent = o["transparent"].as_bool().unwrap();
        let background = if transparent { None } else { Some(loaded.doc.get("background").and_then(|b| b.as_str()).map(String::from).unwrap_or_else(|| "#ffffff".into())) };
        let title = loaded.doc.get("name").and_then(|n| n.as_str()).filter(|n| !n.is_empty()).unwrap_or("Untitled").to_string();
        let opts = PdfOptions { frames, scale: o["scale"].as_f64().unwrap(), background, title, crisp: false, threads: 0, native: o["native"].as_bool().unwrap(), ai: true };
        let out = write_pdf(&loaded.doc, &loaded.blobs, &opts, &|_| {});
        let ours = pdf_objects(&out.bytes);
        let want = pdf_objects(&base64_decode(c["ai"].as_str().unwrap()));
        let (ai_ours, ai_want) = (illustrator_part(&ours), illustrator_part(&want));
        let why = known(name, docname);
        if ours == want {
            same += 1;
            report += &format!("{name:<44} same ({} objects, {} Illustrator blocks)\n", ours.len(), ai_ours.len());
        } else if why.is_some() && !ai_want.is_empty() && ai_ours == ai_want {
            known_n += 1;
            report += &format!("{name:<44} Illustrator data same; PDF part known: {}\n", why.unwrap());
        } else if why.is_some() && ai_want.is_empty() && ours.len() == want.len() {
            known_n += 1;
            report += &format!("{name:<44} known: {}\n", why.unwrap());
        } else {
            let (a, b): (Vec<(u32, String)>, Vec<(u32, String)>) = if ai_ours.len() == ai_want.len() && !ai_want.is_empty() && ai_ours != ai_want {
                (ai_ours.iter().cloned().enumerate().map(|(i, t)| (i as u32, t)).collect(), ai_want.iter().cloned().enumerate().map(|(i, t)| (i as u32, t)).collect())
            } else {
                (ours.clone(), want.clone())
            };
            let at = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
            let show = |x: Option<&(u32, String)>| x.map(|(id, t)| format!("obj {id}: {}", t.chars().take(200).collect::<String>())).unwrap_or_else(|| "(none)".into());
            // Where the two texts first differ, with a little before it.
            let detail = match (a.get(at), b.get(at)) {
                (Some(x), Some(y)) => {
                    let p = x.1.chars().zip(y.1.chars()).position(|(m, n)| m != n).unwrap_or(x.1.len().min(y.1.len()));
                    let cut = |s: &str| s.chars().skip(p.saturating_sub(120)).take(240).collect::<String>();
                    format!("\n   first difference at character {p}:\n   ours: {:?}\n   want: {:?}", cut(&x.1), cut(&y.1))
                }
                _ => String::new(),
            };
            report += &format!("{name:<44} DIFFERS at #{at} ({} vs {} items)\n   ours: {}\n   want: {}{detail}\n", a.len(), b.len(), show(a.get(at)), show(b.get(at)));
            failed.push(name.to_string());
        }
    }
    report += &format!("\n{same} same, {known_n} known, {} differ\n", failed.len());
    let _ = std::fs::create_dir_all(dir().join("../../target"));
    let _ = std::fs::write(dir().join("../../target/ai-report.txt"), &report);
    println!("{report}");
    assert!(failed.is_empty(), "{} Illustrator files differ: {}", failed.len(), failed.join(", "));
}


/// Blend modes inside a symbol stay blend modes in the file (as today's), mixing only with the symbol's own layers; this is held by the
/// golden above, and said here in words so a plain-looking file can't pass for it.
#[test]
fn blend_modes_inside_a_symbol_are_kept_in_a_group_of_their_own() {
    let loaded = load("ai", "ai-symbol-blend");
    let opts = PdfOptions { frames: vec![0], scale: 1.0, background: Some("#ffffff".into()), title: "t".into(), crisp: false, threads: 0, native: false, ai: false };
    let out = write_pdf(&loaded.doc, &loaded.blobs, &opts, &|_| {});
    let text = String::from_utf8_lossy(&out.bytes).to_string();
    assert!(text.contains("/BM /Multiply") && text.contains("/BM /Screen"), "the symbol's multiply and screen layers are blend modes in the file");
    assert!(text.contains("/I true"), "and sit in an isolated group, so they mix with the symbol's own layers only");
    assert!(out.notes.is_empty(), "nothing is left out: {:?}", out.notes);
}

/// The Export window says how many layers come in as pictures before anyone exports: none for shapes and blend modes, some for effects.
#[test]
fn the_window_counts_the_layers_that_become_pictures() {
    let shapes = load("ai", "ai-symbol-blend");
    assert_eq!(fl_export::pdf::picture_count(&shapes.doc, 0, true), 0);
    let bones = load("ai", "ai-bones");
    assert_eq!(fl_export::pdf::picture_count(&bones.doc, 0, true), 0, "a layer that follows a bone stays shapes");
    let effects = load("render", "fx-glow");
    assert_eq!(fl_export::pdf::picture_count(&effects.doc, 0, false), 1);
}
