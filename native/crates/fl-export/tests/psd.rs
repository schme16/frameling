//! Photoshop layers held to what today's TypeScript writes (`test/native/psd.gen.test.ts`, goldens in `native/goldens/psd`): the writer byte for
//! byte over records made there, and whole files of the render goldens' documents against ones written in Chromium: the same layers, names,
//! blend modes, flags and group markers, the pictures within what two renderers do.

use fl_export::lottie_build::base64_decode;
use fl_export::psd::{read, write_psd, Group, PsdLayer, psd_file, PsdOptions};
use fl_export::run::Back;
use fl_render::golden::Image;
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens")
}

fn read_json(rel: &str) -> Value {
    let bytes = std::fs::read(dir().join("psd").join(rel)).unwrap();
    if rel.ends_with(".gz") {
        let mut s = Vec::new();
        flate2::read::GzDecoder::new(bytes.as_slice()).read_to_end(&mut s).unwrap();
        serde_json::from_slice(&s).unwrap()
    } else {
        serde_json::from_slice(&bytes).unwrap()
    }
}

#[test]
fn the_writer_writes_todays_bytes() {
    let all = read_json("writer.json");
    let mut bad = Vec::new();
    for c in all["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let (w, h) = (c["width"].as_u64().unwrap() as u32, c["height"].as_u64().unwrap() as u32);
        let layers: Vec<PsdLayer> = c["layers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| PsdLayer {
                name: l["name"].as_str().unwrap().to_string(),
                image: l["image"].as_str().map(|b| Rc::new(Image { width: w, height: h, rgba: base64_decode(b) })),
                opacity: l["opacity"].as_f64().unwrap(),
                blend: l["blend"].as_str().unwrap().to_string(),
                hidden: l["hidden"].as_bool().unwrap(),
                clipping: l["clipping"].as_bool().unwrap(),
                group: match l["group"].as_str() {
                    Some("open") => Some(Group::Open),
                    Some("closed") => Some(Group::Closed),
                    Some("end") => Some(Group::End),
                    _ => None,
                },
                mask: l["mask"].as_str().map(base64_decode),
            })
            .collect();
        let merged = Image { width: w, height: h, rgba: base64_decode(c["merged"].as_str().unwrap()) };
        let ours = write_psd(w, h, &layers, &merged);
        let want = base64_decode(c["psd"].as_str().unwrap());
        if ours != want {
            let at = ours.iter().zip(&want).position(|(a, b)| a != b).unwrap_or(ours.len().min(want.len()));
            bad.push(format!("{name}: differs at byte {at} (ours {} bytes, today's {})", ours.len(), want.len()));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn what_the_writer_wrote_reads_back() {
    let all = read_json("writer.json");
    for c in all["cases"].as_array().unwrap() {
        let f = read::read(&base64_decode(c["psd"].as_str().unwrap()));
        assert_eq!(f.records.len(), c["layers"].as_array().unwrap().len(), "{}", c["name"]);
        assert_eq!(f.merged.len(), 4);
    }
}

fn load_doc(name: &str) -> fl_format::load::Loaded {
    let bytes = std::fs::read(dir().join("render/docs").join(format!("{name}.frameling"))).unwrap();
    fl_format::load::load_file(&bytes).unwrap()
}

/// A record's picture on the whole page (straight RGBA, nothing outside its box).
fn record_picture(r: &read::Record, w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    let (rw, rh) = ((r.rect.right - r.rect.left) as usize, (r.rect.bottom - r.rect.top) as usize);
    for (id, plane) in &r.channels {
        let k = match id {
            0 => 0,
            1 => 1,
            2 => 2,
            -1 => 3,
            _ => continue,
        };
        if plane.is_empty() {
            continue;
        }
        for y in 0..rh {
            for x in 0..rw {
                let at = ((r.rect.top as usize + y) * w + r.rect.left as usize + x) * 4 + k;
                out[at] = plane[y * rw + x];
            }
        }
    }
    out
}

/// How far apart two pictures are: the largest difference of each pixel (alpha, and colour weighted by alpha so the colour of nothing doesn't
/// count), the mean over the page and the share of pixels beyond `far`.
fn apart(a: &[u8], b: &[u8], far: u32) -> (f64, f64) {
    let n = a.len() / 4;
    let (mut sum, mut beyond) = (0u64, 0u64);
    for (p, q) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        let pm = |c: u8, al: u8| (c as u32 * al as u32 + 127) / 255;
        let mut d = (p[3] as i32 - q[3] as i32).unsigned_abs();
        for k in 0..3 {
            d = d.max((pm(p[k], p[3]) as i32 - pm(q[k], q[3]) as i32).unsigned_abs());
        }
        sum += d as u64;
        if d > far {
            beyond += 1;
        }
    }
    (sum as f64 / n as f64, beyond as f64 / n as f64)
}

/// What a picture is held to: a document's layers each have their own soft edges, and the page is measured whole, so a layer's mean is over the
/// page and the share beyond 32 is what two renderers cut differently at thin dashes, bristles and wide soft edges (the render goldens'
/// "edges" tier). A shifted layer would show as far more.
fn limits(doc: &str) -> (f64, f64) {
    if doc.starts_with("fx-pixelate-odd") {
        (11.0, 0.09)
    } else if doc.starts_with("fx-pixelate") || doc.starts_with("fx-glow") || doc.starts_with("fx-stack") || doc.starts_with("fx-symbol") || doc.starts_with("fx-shape") {
        (3.5, 0.03)
    } else {
        (2.5, 0.012)
    }
}

/// Documents whose files are not held layer by layer, and why.
const KNOWN: &[(&str, &str)] = &[];

#[test]
fn whole_files_have_todays_layers_and_pictures() {
    let all = read_json("files.json.gz");
    let mut report = String::new();
    let (mut same, mut known, mut failed) = (0, 0, Vec::new());
    for c in all["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let docname = c["doc"].as_str().unwrap();
        if let Some((_, why)) = KNOWN.iter().find(|k| name.starts_with(k.0)) {
            known += 1;
            report += &format!("{name:<44} known: {why}\n");
            continue;
        }
        let loaded = load_doc(docname);
        let o = &c["opts"];
        let back = match o["background"].as_str().unwrap() {
            "none" => Back::None,
            "white" => Back::White,
            _ => Back::Doc,
        };
        let mut doc = loaded.doc.clone();
        if let Some(Value::Array(layers)) = doc.get_mut("layers") {
            layers.retain(|l| !fl_doc::jv::truthy(l.get("reference")));
        }
        let ours = psd_file(&doc, &loaded.blobs, &PsdOptions { frame: o["frame"].as_u64().unwrap() as usize, scale: o["scale"].as_f64().unwrap(), background: back, threads: 0 }).unwrap();
        let (a, b) = (read::read(&ours.bytes), read::read(&base64_decode(c["psd"].as_str().unwrap())));
        let mut problems: Vec<String> = Vec::new();
        if (a.width, a.height) != (b.width, b.height) {
            problems.push(format!("size {}x{} but today's is {}x{}", a.width, a.height, b.width, b.height));
        } else if a.records.len() != b.records.len() {
            problems.push(format!("{} records but today's has {}: ours {:?}, today's {:?}", a.records.len(), b.records.len(), a.records.iter().map(|r| r.unicode_name.as_str()).collect::<Vec<_>>(), b.records.iter().map(|r| r.unicode_name.as_str()).collect::<Vec<_>>()));
        } else {
            let (w, h) = (a.width as usize, a.height as usize);
            let (max_mean, max_share) = limits(docname);
            let mut worst = (0.0f64, 0.0f64);
            for (i, (x, y)) in a.records.iter().zip(&b.records).enumerate() {
                let same_words = x.name == y.name && x.unicode_name == y.unicode_name && x.blend == y.blend && x.opacity == y.opacity && x.clipping == y.clipping && x.flags == y.flags && x.section == y.section && x.mask_rect == y.mask_rect && x.channels.iter().map(|c| c.0).collect::<Vec<_>>() == y.channels.iter().map(|c| c.0).collect::<Vec<_>>();
                if !same_words {
                    problems.push(format!("record {i}: ours {:?} {} {} {} {} {:?}, today's {:?} {} {} {} {} {:?}", x.unicode_name, x.blend, x.opacity, x.clipping, x.flags, x.section, y.unicode_name, y.blend, y.opacity, y.clipping, y.flags, y.section));
                    continue;
                }
                let (pa, pb) = (record_picture(x, w, h), record_picture(y, w, h));
                let (m, s) = apart(&pa, &pb, 32);
                worst = (worst.0.max(m), worst.1.max(s));
                // A mask is its own plane: held the same way as a picture.
                if let (Some((_, ma)), Some((_, mb))) = (x.channels.iter().find(|c| c.0 == -2), y.channels.iter().find(|c| c.0 == -2)) {
                    let (m, s) = apart(&ma.iter().flat_map(|v| [0, 0, 0, *v]).collect::<Vec<_>>(), &mb.iter().flat_map(|v| [0, 0, 0, *v]).collect::<Vec<_>>(), 32);
                    worst = (worst.0.max(m), worst.1.max(s));
                }
            }
            // The merged picture, on white, the way both write it.
            for k in 0..4 {
                let (m, s) = apart(&a.merged[k].iter().flat_map(|v| [0, 0, 0, *v]).collect::<Vec<_>>(), &b.merged[k].iter().flat_map(|v| [0, 0, 0, *v]).collect::<Vec<_>>(), 32);
                worst = (worst.0.max(m), worst.1.max(s));
            }
            if worst.0 > max_mean || worst.1 > max_share {
                problems.push(format!("pictures differ: mean {:.2} of 255 (up to {max_mean}), {:.2}% beyond 32 (up to {:.1}%)", worst.0, worst.1 * 100.0, max_share * 100.0));
            }
            if problems.is_empty() {
                report += &format!("{name:<44} ok: {} records, worst mean {:.2}, {:.3}% beyond 32\n", a.records.len(), worst.0, worst.1 * 100.0);
            }
        }
        if problems.is_empty() {
            same += 1;
        } else {
            report += &format!("{name:<44} FAIL: {}\n", problems.join(" | "));
            failed.push(format!("{name}: {}", problems.join(" | ")));
        }
    }
    report += &format!("\n{same} match today's, {known} known, {} differ\n", failed.len());
    let _ = std::fs::write(std::env::temp_dir().join("psd-report.txt"), &report);
    assert!(failed.is_empty(), "{} files differ from today's:\n{}", failed.len(), failed.join("\n"));
}
