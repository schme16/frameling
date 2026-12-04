//! The layers that need pictures from the renderer, held to what today's TypeScript writes in Chromium
//! (`scripts/native/export-pictures-goldens.cjs`, goldens in `native/goldens/export/pictures.json.gz`): effects Lottie has no word for
//! baked into pictures, and the same layers as pictures inside an Illustrator file.
//!
//! Pixels can't be exact between two renderers, so the writing around the pictures (the layers, their places and timing, the notes, the
//! asset ids) has to match, the pictures are compared as pictures (where they are put, and how far their pixels are from today's), within
//! what the render goldens allow.

use fl_export::lottie_build::{base64_decode, lottie_export, LottieOptions, PictureLook};
use fl_export::pdf::{write_pdf, PdfOptions};
use fl_export::pngio::decode_png;
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/export")
}

fn cases() -> Vec<Value> {
    let mut s = Vec::new();
    flate2::read::GzDecoder::new(std::fs::read(dir().join("pictures.json.gz")).unwrap().as_slice()).read_to_end(&mut s).unwrap();
    let v: Value = serde_json::from_slice(&s).unwrap();
    v["cases"].as_array().unwrap().clone()
}

fn load_doc(name: &str) -> fl_format::load::Loaded {
    fl_format::load::load_file(&std::fs::read(dir().join("../render/docs").join(format!("{name}.frameling"))).unwrap()).unwrap()
}

struct Pic {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

fn decode_url(url: &str) -> Option<Pic> {
    if let Some(b) = url.strip_prefix("data:image/png;base64,") {
        let i = decode_png(&base64_decode(b)).ok()?;
        return Some(Pic { w: i.width as usize, h: i.height as usize, rgba: i.rgba });
    }
    let b = url.strip_prefix("data:image/webp;base64,")?;
    let bytes = base64_decode(b);
    let img = webp::Decoder::new(&bytes).decode()?;
    let (w, h) = (img.width() as usize, img.height() as usize);
    let rgba = if img.is_alpha() { img.to_vec() } else { img.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect() };
    Some(Pic { w, h, rgba })
}

/// How far apart two pictures are once each is put where its layer puts it (in stage pixels at the picture scale), measured the way the
/// render goldens are: on a picture of the whole stage (or both boxes, if they reach past it), the largest channel difference of each
/// pixel, the mean over every pixel, and the share of pixels beyond `far`.
fn apart(a: (&Pic, f64, f64), b: (&Pic, f64, f64), stage: (usize, usize), far: u8) -> (f64, f64) {
    let (ax, ay, bx, by) = (a.1.round() as i64, a.2.round() as i64, b.1.round() as i64, b.2.round() as i64);
    let (x0, y0) = (0.min(ax).min(bx), 0.min(ay).min(by));
    let (x1, y1) = ((stage.0 as i64).max(ax + a.0.w as i64).max(bx + b.0.w as i64), (stage.1 as i64).max(ay + a.0.h as i64).max(by + b.0.h as i64));
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let put = |p: &Pic, px: i64, py: i64| {
        let mut rgba = vec![0u8; w as usize * h as usize * 4];
        for y in 0..p.h {
            for x in 0..p.w {
                let o = (((py - y0) as usize + y) * w as usize + (px - x0) as usize + x) * 4;
                rgba[o..o + 4].copy_from_slice(&p.rgba[(y * p.w + x) * 4..(y * p.w + x) * 4 + 4]);
            }
        }
        fl_render::golden::Image::new(w, h, rgba).unwrap()
    };
    let r = fl_render::golden::compare(&put(b.0, bx, by), &put(a.0, ax, ay), &fl_render::golden::Tolerance { max_channel: far, max_share: 1.0 }).unwrap();
    (r.mean_diff, r.share_beyond)
}

/// What a document's baked pictures are held to: the render goldens' own limits for its effects (a soft edge differs by a few levels
/// everywhere it is soft, 2 on average over the picture; Pixelate's squares by a bit more), and a little room for the odd Pixelate, whose
/// squares are 21 pixels here (10.5 at twice the size): the two renderers cut them on different sides of the pixel boundaries.
fn limits(doc: &str) -> (f64, f64) {
    if doc.starts_with("fx-pixelate-odd") {
        (11.0, 0.09)
    } else if doc.starts_with("fx-pixelate") || doc.starts_with("fx-glow") {
        (3.5, 0.004)
    } else if doc.starts_with("fx-symbol") || doc.starts_with("fx-shape") {
        (3.5, 0.015)
    } else {
        (2.5, 0.004)
    }
}

/// Every image asset of a Lottie file as its id, size and picture, and where its first layer puts it (document pixels).
fn pictures_of(json: &Value) -> Vec<(String, Pic, f64, f64, f64)> {
    let none: Vec<Value> = vec![];
    let assets = json["assets"].as_array().unwrap_or(&none);
    let mut layers: Vec<&Value> = json["layers"].as_array().map_or(vec![], |l| l.iter().collect());
    for a in assets {
        if let Some(ls) = a["layers"].as_array() {
            layers.extend(ls.iter());
        }
    }
    let mut out = Vec::new();
    for a in assets {
        let (Some(id), Some(url)) = (a["id"].as_str(), a["p"].as_str()) else { continue };
        let Some(pic) = decode_url(url) else { continue };
        let Some(l) = layers.iter().find(|l| l["refId"].as_str() == Some(id) && l["nm"].as_str() == Some("Baked")) else { continue };
        let k = &l["ks"]["p"]["k"];
        let (x, y) = (k[0].as_f64().unwrap_or(0.0), k[1].as_f64().unwrap_or(0.0));
        let s = l["ks"]["s"]["k"][0].as_f64().unwrap_or(100.0) / 100.0;
        out.push((id.to_string(), pic, x, y, s));
    }
    out
}

/// The file with each baked picture replaced by its size, so what is left is the writing around them.
fn bare(json: &str) -> Value {
    let mut v: Value = serde_json::from_str(json).unwrap();
    fn walk(v: &mut Value) {
        match v {
            Value::Object(m) => {
                if m.get("p").is_some_and(|p| p.as_str().is_some_and(|s| s.starts_with("data:image/"))) {
                    m.insert("p".into(), Value::String("picture".into()));
                }
                m.values_mut().for_each(walk);
            }
            Value::Array(a) => a.iter_mut().for_each(walk),
            _ => {}
        }
    }
    walk(&mut v);
    v
}

fn look_of(o: &Value) -> PictureLook {
    match o["pictures"].as_str() {
        Some("sharp") => PictureLook::Sharp,
        Some("small") => PictureLook::Small,
        _ => PictureLook::Balanced,
    }
}

/// Numbers within `tol`, the rest exactly the same: None when the two files agree, else where they first don't.
fn agree(got: &Value, want: &Value, path: &str, tol: f64, near: &dyn Fn(&str) -> bool) -> Option<String> {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            let t = if near(path) { tol } else { 1e-9 };
            ((a - b).abs() > t).then(|| format!("{path}: {a} not {b}"))
        }
        (Value::Object(a), Value::Object(b)) => {
            let keys: Vec<&String> = a.keys().collect();
            let keys_b: Vec<&String> = b.keys().collect();
            if keys != keys_b {
                return Some(format!("{path}: keys {keys:?} not {keys_b:?}"));
            }
            a.iter().find_map(|(k, v)| agree(v, &b[k], &format!("{path}/{k}"), tol, near))
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                return Some(format!("{path}: {} items not {}", a.len(), b.len()));
            }
            a.iter().zip(b).enumerate().find_map(|(i, (x, y))| agree(x, y, &format!("{path}/{i}"), tol, near))
        }
        _ if got == want => None,
        _ => Some(format!("{path}: {got} not {want}")),
    }
}

#[test]
fn baked_lottie_pictures_are_todays_within_the_render_tolerance() {
    let mut report = String::new();
    let (mut same, mut failed) = (0, Vec::new());
    for c in cases() {
        let name = c["name"].as_str().unwrap();
        let loaded = load_doc(c["doc"].as_str().unwrap());
        for (k, run) in c["lottie"].as_array().unwrap().iter().enumerate() {
            let o = &run["opts"];
            let opts = LottieOptions {
                range: o.get("range").map(|r| (r["start"].as_f64().unwrap(), r["end"].as_f64().unwrap())),
                transparent: o["transparent"].as_bool().unwrap_or(false),
                pictures: look_of(o),
                soft_as_pictures: o["softAndShadow"].as_str() == Some("pictures"),
                order: None,
            };
            let out = lottie_export(&loaded.doc, &loaded.blobs, &opts);
            let label = format!("{name} (options {k})");
            let want_notes: Vec<String> = run["notes"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_string()).collect();
            let mut problems: Vec<String> = Vec::new();
            if out.notes != want_notes {
                problems.push(format!("notes differ\n   ours: {:?}\n   want: {:?}", out.notes, want_notes));
            }
            let got_json = lottie_export_text(&out.data);
            let want_json = run["json"].as_str().unwrap();
            // A picture is cropped to where its alpha is above 2 of 255, so where the faint tail of a soft effect stops (and so the picture's size and
            // place) can be a few pixels off between two renderers; the pictures themselves are compared below.
            let near = |p: &str| p.ends_with("/w") || p.ends_with("/h") || (p.contains("/ks/p/k") && p.contains("/layers/")) || p.contains("/ks/p/k/");
            if let Some(d) = agree(&bare(&got_json), &bare(want_json), "", 16.0, &near) {
                problems.push(format!("the writing differs: {d}"));
            }
            let (ours, theirs) = (pictures_of(&serde_json::from_str(&got_json).unwrap()), pictures_of(&serde_json::from_str(want_json).unwrap()));
            if ours.len() != theirs.len() {
                problems.push(format!("{} pictures, today's has {}", ours.len(), theirs.len()));
            }
            let mut worst = (0.0f64, 0.0f64);
            let scale = o["pictures"].as_str().map_or(2.0, |p| if p == "small" { 1.0 } else { 2.0 });
            let stage = ((f_of(&loaded.doc, "width") * scale).round() as usize, (f_of(&loaded.doc, "height") * scale).round() as usize);
            for (a, b) in ours.iter().zip(&theirs) {
                let d = apart((&a.1, a.2 * scale, a.3 * scale), (&b.1, b.2 * scale, b.3 * scale), stage, 32);
                worst = (worst.0.max(d.0), worst.1.max(d.1));
            }
            let (max_mean, max_share) = limits(c["doc"].as_str().unwrap());
            if worst.0 > max_mean || worst.1 > max_share {
                problems.push(format!("pictures differ: mean {:.2} of 255 (up to {max_mean}), {:.2}% beyond 32 (up to {:.1}%)", worst.0, worst.1 * 100.0, max_share * 100.0));
            }
            if problems.is_empty() {
                same += 1;
                report += &format!("{label:<44} same ({} pictures, off by {:.2} of 255 on average, {:.2}% beyond 32)\n", ours.len(), worst.0, worst.1 * 100.0);
            } else {
                report += &format!("{label:<44} DIFFERS\n   {}\n", problems.join("\n   "));
                failed.push(label);
            }
        }
    }
    report += &format!("\n{same} within the tolerance, {} differ\n", failed.len());
    let _ = std::fs::create_dir_all(dir().join("../../target"));
    let _ = std::fs::write(dir().join("../../target/pictures-report.txt"), &report);
    println!("{report}");
    assert!(failed.is_empty(), "{} Lottie files with pictures differ: {}", failed.len(), failed.join(", "));
}

fn f_of(doc: &Value, k: &str) -> f64 {
    doc.get(k).and_then(Value::as_f64).unwrap_or(1.0)
}

fn lottie_export_text(data: &Value) -> String {
    fl_export::lottie::js(data)
}

// ---------------------------------------------------------------- Illustrator

fn return_head(out: &mut Vec<(u32, Vec<u8>)>, id: u32, head: &str) {
    out.push((id, format!("PICTURE {}", regex::Regex::new(r"/Length \d+").unwrap().replace_all(head, "/Length N")).into_bytes()));
}

/// A PDF as its objects: each as text, with every Flate stream opened and the stream lengths left out.
fn pdf_objects(bytes: &[u8]) -> Vec<(u32, Vec<u8>)> {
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
                // A picture keeps its dictionary (its size and mask) and leaves its pixels, which differ a little between two renderers.
                if head.contains("/Subtype /Image") {
                    return_head(&mut out, *id, &head);
                    continue;
                }
                let data = body[at + 7..].strip_suffix(b"\nendstream").unwrap_or(&body[at + 7..]);
                if head.contains("/FlateDecode") {
                    let mut s = Vec::new();
                    flate2::read::ZlibDecoder::new(data).read_to_end(&mut s).unwrap();
                    s
                } else {
                    data.to_vec()
                }
            }
            _ => body.to_vec(),
        };
        out.push((*id, text));
    }
    out
}

/// Illustrator's blocks joined into one text (the preview block first, then the document).
fn illustrator_text(objs: &[(u32, Vec<u8>)]) -> Option<Vec<u8>> {
    let (_, dict) = objs.iter().find(|(_, t)| String::from_utf8_lossy(t).contains("/NumBlock"))?;
    let dict = String::from_utf8_lossy(dict).to_string();
    let n: usize = regex::Regex::new(r"/NumBlock (\d+)").unwrap().captures(&dict)?[1].parse().ok()?;
    let mut all = Vec::new();
    for i in 2..=n {
        let id: u32 = regex::Regex::new(&format!(r"/AIPrivateData{i} (\d+) 0 R")).unwrap().captures(&dict)?[1].parse().ok()?;
        all.extend_from_slice(&objs.iter().find(|o| o.0 == id)?.1);
    }
    Some(all)
}

/// The document with each raster's bytes taken out: what is left is the writing, and the pictures come back as their own list.
fn split_rasters(doc: &[u8]) -> (String, Vec<(Vec<u8>, usize)>) {
    let mut text = String::new();
    let mut pics = Vec::new();
    let mut at = 0;
    let begin = b"XI\r\n";
    loop {
        let Some(i) = doc[at..].windows(begin.len()).position(|w| w == begin) else { break };
        let head_end = at + i + begin.len();
        text += &String::from_utf8_lossy(&doc[at..head_end]);
        let end_tag = b"%%EndData";
        let Some(j) = doc[head_end..].windows(end_tag.len()).position(|w| w == end_tag) else { break };
        // The head says how many pixels there are (`%%BeginData: 3 per pixel and 4`).
        let head = String::from_utf8_lossy(&doc[at..head_end]);
        let pixels = regex::Regex::new(r"%%BeginData: (\d+)").unwrap().captures_iter(&head).last().and_then(|c| c[1].parse::<usize>().ok()).map_or(0, |n| (n - 4) / 3);
        pics.push((doc[head_end..head_end + j].to_vec(), pixels));
        at = head_end + j;
    }
    text += &String::from_utf8_lossy(&doc[at..]);
    (text, pics)
}

#[test]
fn pictures_in_illustrator_files_are_todays_within_the_render_tolerance() {
    fl_export::ai_text::use_installed_fonts(false);
    let mut report = String::new();
    let (mut same, mut failed) = (0, Vec::new());
    for c in cases() {
        let name = c["name"].as_str().unwrap();
        let loaded = load_doc(c["doc"].as_str().unwrap());
        for run in c["ai"].as_array().unwrap().iter() {
            let o = &run["opts"];
            let frames: Vec<usize> = o["frames"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect();
            let transparent = o["transparent"].as_bool().unwrap();
            let background = if transparent { None } else { Some(loaded.doc.get("background").and_then(|b| b.as_str()).map(String::from).unwrap_or_else(|| "#ffffff".into())) };
            let title = loaded.doc.get("name").and_then(|n| n.as_str()).filter(|n| !n.is_empty()).unwrap_or("Untitled").to_string();
            let opts = PdfOptions { frames, scale: o["scale"].as_f64().unwrap(), background, title, crisp: false, threads: 0, native: true, ai: true };
            let out = write_pdf(&loaded.doc, &loaded.blobs, &opts, &|_| {});
            let label = format!("{name} (frames {:?})", o["frames"]);
            let (ours, want) = (illustrator_text(&pdf_objects(&out.bytes)), illustrator_text(&pdf_objects(&base64_decode(run["ai"].as_str().unwrap()))));
            let (Some(ours), Some(want)) = (ours, want) else {
                report += &format!("{label:<44} DIFFERS: no Illustrator data\n");
                failed.push(label);
                continue;
            };
            let ((t_ours, p_ours), (t_want, p_want)) = (split_rasters(&ours), split_rasters(&want));
            let mut problems: Vec<String> = Vec::new();
            if t_ours != t_want {
                let at = t_ours.chars().zip(t_want.chars()).position(|(a, b)| a != b).unwrap_or(t_ours.len().min(t_want.len()));
                let cut = |s: &str| s.chars().skip(at.saturating_sub(100)).take(220).collect::<String>();
                problems.push(format!("the writing differs at {at}\n   ours: {:?}\n   want: {:?}", cut(&t_ours), cut(&t_want)));
            }
            if p_ours.len() != p_want.len() {
                problems.push(format!("{} pictures, today's has {}", p_ours.len(), p_want.len()));
            }
            let mut worst = (0.0f64, 0.0f64);
            let mut k_pic = 0;
            for ((a, n), (b, _)) in p_ours.iter().zip(&p_want) {
                if a.len() != b.len() {
                    problems.push(format!("a picture is {} bytes, today's is {}", a.len(), b.len()));
                    continue;
                }
                // The bytes are red, green and blue for each pixel, then a plane of see-through when some is: put back as pictures to measure the same way.
                let n = *n;
                let alpha = a.len() == n * 4;
                let side = (n as f64).sqrt();
                let _ = side;
                let rgba = |v: &Vec<u8>| -> Vec<u8> { (0..n).flat_map(|i| [v[3 * i], v[3 * i + 1], v[3 * i + 2], if alpha { v[3 * n + i] } else { 255 }]).collect() };
                let (w, h) = (loaded.doc.get("width").and_then(Value::as_f64).unwrap_or(1.0) * o["scale"].as_f64().unwrap_or(1.0), loaded.doc.get("height").and_then(Value::as_f64).unwrap_or(1.0) * o["scale"].as_f64().unwrap_or(1.0));
                let _ = (w, h);
                let (pw, ph) = picture_size(&t_want, k_pic);
                k_pic += 1;
                let (ga, gb) = (fl_render::golden::Image::new(pw, ph, rgba(b)), fl_render::golden::Image::new(pw, ph, rgba(a)));
                let (Ok(ga), Ok(gb)) = (ga, gb) else {
                    problems.push(format!("a picture is {pw} x {ph} in the head but its bytes say otherwise"));
                    continue;
                };
                let r = fl_render::golden::compare(&ga, &gb, &fl_render::golden::Tolerance { max_channel: 32, max_share: 1.0 }).unwrap();
                worst = (worst.0.max(r.mean_diff), worst.1.max(r.share_beyond));
            }
            let (max_mean, max_share) = limits(c["doc"].as_str().unwrap());
            if worst.0 > max_mean || worst.1 > max_share {
                problems.push(format!("pictures differ: mean {:.2} of 255 (up to {max_mean}), {:.2}% beyond 32 (up to {:.1}%)", worst.0, worst.1 * 100.0, max_share * 100.0));
            }
            if problems.is_empty() {
                same += 1;
                report += &format!("{label:<44} same ({} pictures, off by {:.2} of 255 on average, {:.2}% beyond 32)\n", p_ours.len(), worst.0, worst.1 * 100.0);
            } else {
                report += &format!("{label:<44} DIFFERS\n   {}\n", problems.join("\n   "));
                failed.push(label);
            }
        }
    }
    report += &format!("\n{same} within the tolerance, {} differ\n", failed.len());
    let _ = std::fs::write(dir().join("../../target/ai-pictures-report.txt"), &report);
    println!("{report}");
    assert!(failed.is_empty(), "{} Illustrator files with pictures differ: {}", failed.len(), failed.join(", "));
}

/// The PDF part of a file as text, one string per object, with the raster of each picture taken out (its pixels differ a little between two
/// renderers, and `pictures_in_illustrator_files_are_todays_within_the_render_tolerance` measures those): what is left is the layers, the
/// shapes, the transparency groups and where each picture is put.
fn pdf_without_rasters(objs: &[(u32, Vec<u8>)]) -> Vec<String> {
    // Illustrator's own blocks (and the dictionary that lists them) are held by the test above.
    let listed: Vec<u32> = objs
        .iter()
        .filter(|(_, t)| String::from_utf8_lossy(t).contains("/NumBlock"))
        .flat_map(|(_, t)| regex::Regex::new(r"/(?:AIMetaData|AIPrivateData\d+) (\d+) 0 R").unwrap().captures_iter(&String::from_utf8_lossy(t)).map(|c| c[1].parse::<u32>().unwrap()).collect::<Vec<_>>())
        .collect();
    objs.iter()
        .filter(|(id, t)| !listed.contains(id) && !String::from_utf8_lossy(t).contains("/NumBlock"))
        .map(|(id, t)| {
            let text = String::from_utf8_lossy(t).to_string();
            let text = regex::Regex::new(r"D:\d{14}Z").unwrap().replace_all(&text, "D:TIME").to_string();
            let text = regex::Regex::new(r"/Length \d+").unwrap().replace_all(&text, "/Length N").to_string();
            format!("{id}: {text}")
        })
        .collect()
}

#[test]
fn the_pdf_part_of_files_with_pictures_is_todays_apart_from_the_pictures() {
    let mut report = String::new();
    let (mut same, mut failed) = (0, Vec::new());
    for c in cases() {
        let name = c["name"].as_str().unwrap();
        let loaded = load_doc(c["doc"].as_str().unwrap());
        for run in c["ai"].as_array().unwrap().iter() {
            let o = &run["opts"];
            let frames: Vec<usize> = o["frames"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect();
            let transparent = o["transparent"].as_bool().unwrap();
            let background = if transparent { None } else { Some(loaded.doc.get("background").and_then(|b| b.as_str()).map(String::from).unwrap_or_else(|| "#ffffff".into())) };
            let title = loaded.doc.get("name").and_then(|n| n.as_str()).filter(|n| !n.is_empty()).unwrap_or("Untitled").to_string();
            let opts = PdfOptions { frames, scale: o["scale"].as_f64().unwrap(), background, title, crisp: false, threads: 0, native: true, ai: true };
            let out = write_pdf(&loaded.doc, &loaded.blobs, &opts, &|_| {});
            let label = format!("{name} (frames {:?})", o["frames"]);
            let ours = pdf_without_rasters(&pdf_objects(&out.bytes));
            let want = pdf_without_rasters(&pdf_objects(&base64_decode(run["ai"].as_str().unwrap())));
            if ours == want {
                same += 1;
                report += &format!("{label:<44} same ({} objects)\n", ours.len());
                continue;
            }
            let at = ours.iter().zip(&want).position(|(a, b)| a != b).unwrap_or(ours.len().min(want.len()));
            let detail = match (ours.get(at), want.get(at)) {
                (Some(a), Some(b)) => {
                    let p = a.chars().zip(b.chars()).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
                    let cut = |s: &str| s.chars().skip(p.saturating_sub(100)).take(220).collect::<String>();
                    format!("\n   ours: {:?}\n   want: {:?}", cut(a), cut(b))
                }
                _ => String::new(),
            };
            report += &format!("{label:<44} DIFFERS at object #{at} ({} vs {} objects){detail}\n", ours.len(), want.len());
            failed.push(label);
        }
    }
    report += &format!("\n{same} same, {} differ\n", failed.len());
    let _ = std::fs::write(dir().join("../../target/ai-pictures-pdf-report.txt"), &report);
    println!("{report}");
    assert!(failed.is_empty(), "{} files differ in their PDF part: {}", failed.len(), failed.join(", "));
}

/// The width and height a picture's head gives (`... W H 0 Xh`), the `k`th in the text.
fn picture_size(text: &str, k: usize) -> (u32, u32) {
    let re = regex::Regex::new(r"\] (\d+) (\d+) 0 Xh").unwrap();
    re.captures_iter(text).nth(k).map_or((1, 1), |c| (c[1].parse().unwrap_or(1), c[2].parse().unwrap_or(1)))
}

/// For looking: writes today's picture, ours and the difference of one document's .ai into native/target/ai-pictures (run it by name with --ignored).
#[test]
#[ignore]
fn look_at_an_illustrator_picture() {
    let want_doc = std::env::var("LOOK_DOC").unwrap_or_else(|_| "fx-glow".into());
    for c in cases() {
        if c["name"].as_str() != Some(want_doc.as_str()) {
            continue;
        }
        let loaded = load_doc(&want_doc);
        let run = &c["ai"].as_array().unwrap()[0];
        let o = &run["opts"];
        let opts = PdfOptions { frames: vec![0], scale: 1.0, background: Some("#ffffff".into()), title: "t".into(), crisp: false, threads: 0, native: true, ai: true };
        let _ = o;
        let out = write_pdf(&loaded.doc, &loaded.blobs, &opts, &|_| {});
        let (ours, want) = (illustrator_text(&pdf_objects(&out.bytes)).unwrap(), illustrator_text(&pdf_objects(&base64_decode(run["ai"].as_str().unwrap()))).unwrap());
        let ((t_a, p_a), (t_b, p_b)) = (split_rasters(&ours), split_rasters(&want));
        let _ = t_b;
        let dirp = dir().join("../../target/ai-pictures");
        std::fs::create_dir_all(&dirp).unwrap();
        for (k, ((a, n), (b, _))) in p_a.iter().zip(&p_b).enumerate() {
            let (w, h) = picture_size(&t_a, k);
            let alpha = a.len() == n * 4;
            let rgba = |v: &Vec<u8>| -> Vec<u8> { (0..*n).flat_map(|i| [v[3 * i], v[3 * i + 1], v[3 * i + 2], if alpha { v[3 * n + i] } else { 255 }]).collect() };
            let (ga, gb) = (fl_render::golden::Image::new(w, h, rgba(b)).unwrap(), fl_render::golden::Image::new(w, h, rgba(a)).unwrap());
            let d = fl_render::golden::diff_image(&ga, &gb, &fl_render::golden::Tolerance { max_channel: 32, max_share: 1.0 });
            std::fs::write(dirp.join(format!("{want_doc}-{k}.png")), fl_export::pngio::encode_png(&d).unwrap()).unwrap();
        }
    }
}
