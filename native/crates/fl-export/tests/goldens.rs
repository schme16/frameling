//! The writers held to what today's TypeScript writes (`test/native/export.gen.test.ts`, goldens in `native/goldens/export`). The
//! pictures every case is made from are the render goldens' (what the real renderer drew), so GIF, animated PNG and sprite sheet
//! are held to the exact bytes or pixels; the SVG is held to the exact text (its counter ids renamed in order of appearance); the
//! plan is held to the same frames, order, size, name and words.

use fl_export::apng::{encode_apng, read_apng};
use fl_export::engines::{build_sheet_files, SheetJob};
use fl_export::gif::{build_palette, encode_gif, gif_delays, sample_frames, GifOptions};
use fl_export::plan::plan_export;
use fl_export::pngio::decode_png;
use fl_export::settings::{ExportSettings, SheetSettings};
use fl_export::svg::{frame_svg_export, SvgOptions};
use fl_render::golden::Image;
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/export")
}

fn read(rel: &str) -> Vec<u8> {
    std::fs::read(dir().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn read_json(rel: &str) -> Value {
    serde_json::from_slice(&read(rel)).unwrap()
}

fn read_gz(rel: &str) -> Value {
    let mut s = Vec::new();
    flate2::read::GzDecoder::new(read(rel).as_slice()).read_to_end(&mut s).unwrap();
    serde_json::from_slice(&s).unwrap()
}

fn render_picture(name: &str) -> Image {
    decode_png(&std::fs::read(dir().join("../render").join(format!("{name}.png"))).unwrap()).unwrap()
}

// ---------------------------------------------------------------- the plan

#[test]
fn the_plan_is_the_same_as_todays() {
    let all = read_gz("plan.json.gz");
    let docs = &all["docs"];
    let cases = all["cases"].as_array().unwrap();
    let mut bad = Vec::new();
    for c in cases {
        let doc = &docs[c["doc"].as_str().unwrap()];
        let mut st: ExportSettings = serde_json::from_value(c["settings"].clone()).unwrap();
        // The TypeScript starts from the document's own default settings; the plan only reads these.
        st.transparent = false;
        let p = plan_export(doc, &st, c["frame"].as_u64().unwrap() as usize);
        let want = &c["plan"];
        let got = serde_json::json!({
            "range": {"start": p.range.start, "end": p.range.end},
            "count": p.count,
            "order": p.order,
            "loop": p.r#loop,
            "loopFromClip": p.loop_from_clip,
            "width": p.width,
            "height": p.height,
            "name": p.name,
            "problem": p.problem,
        });
        if &got != want {
            bad.push(format!("{} {}: want {want}, got {got}", c["doc"], c["settings"]));
        }
    }
    assert!(bad.is_empty(), "{} of {} plans differ:\n{}", bad.len(), cases.len(), bad.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
}

// ---------------------------------------------------------------- GIF

#[test]
fn gifs_are_the_same_bytes_as_todays() {
    let all = read_json("gif.json");
    let mut n = 0;
    for c in all["cases"].as_array().unwrap().iter().filter(|c| c.get("apng").is_none()) {
        let name = c["name"].as_str().unwrap();
        let imgs: Vec<Image> = c["frames"].as_array().unwrap().iter().map(|f| render_picture(f.as_str().unwrap())).collect();
        let transparent = c["transparent"].as_bool().unwrap();
        // The delays first: the same list to the millisecond.
        let delays: Vec<u32> = c["delays"].as_array().unwrap().iter().map(|d| d.as_u64().unwrap() as u32).collect();
        assert_eq!(gif_delays(imgs.len(), c["fps"].as_f64().unwrap()), delays, "{name}: delays");
        // Then the palette, colour for colour.
        let samples: Vec<&[u8]> = sample_frames(imgs.len(), 24).into_iter().map(|i| imgs[i].rgba.as_slice()).collect();
        let palette = build_palette(&samples, transparent);
        let want: Vec<[u8; 3]> = c["palette"].as_array().unwrap().iter().map(|p| [p[0].as_u64().unwrap() as u8, p[1].as_u64().unwrap() as u8, p[2].as_u64().unwrap() as u8]).collect();
        assert_eq!(palette, want, "{name}: palette");
        // And the whole file.
        let opts = GifOptions { width: imgs[0].width, height: imgs[0].height, fps: c["fps"].as_f64().unwrap(), r#loop: c["loop"].as_bool().unwrap(), transparent, dither: c["dither"].as_bool().unwrap() };
        let frames: Vec<&[u8]> = imgs.iter().map(|i| i.rgba.as_slice()).collect();
        let got = encode_gif(&frames, opts);
        let expected = read(c["file"].as_str().unwrap());
        if got != expected {
            let first = got.iter().zip(&expected).position(|(a, b)| a != b);
            panic!("{name}: the GIF differs from today's ({} bytes against {}, first difference at {first:?})", got.len(), expected.len());
        }
        n += 1;
    }
    assert!(n >= 6);
}

// ---------------------------------------------------------------- animated PNG

#[test]
fn animated_pngs_have_the_same_frames_and_timing_as_todays() {
    let all = read_json("gif.json");
    let mut n = 0;
    for a in all["cases"].as_array().unwrap().iter().filter(|c| c.get("apng").is_some()) {
        let name = a["apng"].as_str().unwrap();
        let g = all["cases"].as_array().unwrap().iter().find(|c| c.get("name").and_then(Value::as_str) == Some(name)).unwrap();
        let imgs: Vec<Image> = g["frames"].as_array().unwrap().iter().map(|f| render_picture(f.as_str().unwrap())).collect();
        let refs: Vec<&Image> = imgs.iter().collect();
        let fps = g["fps"].as_f64().unwrap();
        let forever = g["loop"].as_bool().unwrap();
        let ours = encode_apng(&refs, fps, forever).unwrap();
        let (plays, delays, frames) = read_apng(&ours).unwrap();
        let (theirs_plays, theirs_delays, theirs_frames) = read_apng(&read(a["file"].as_str().unwrap())).unwrap();
        assert_eq!(plays as u64, a["plays"].as_u64().unwrap(), "{name}: plays");
        assert_eq!(plays, theirs_plays, "{name}: plays read back");
        let want: Vec<(u16, u16)> = a["delays"].as_array().unwrap().iter().map(|d| (d["num"].as_u64().unwrap() as u16, d["den"].as_u64().unwrap() as u16)).collect();
        assert_eq!(delays, want, "{name}: delays");
        assert_eq!(theirs_delays, want, "{name}: delays in today's file");
        assert_eq!(frames, imgs, "{name}: our frames are the pictures");
        assert_eq!(theirs_frames, imgs, "{name}: today's frames are the pictures");
        n += 1;
    }
    assert!(n >= 6);
}

// ---------------------------------------------------------------- sprite sheets

#[test]
fn sprite_sheets_have_the_same_files_as_todays() {
    let all = read_json("sheet.json");
    let mut n = 0;
    for c in all["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let frames: Vec<Image> = c["frames"].as_array().unwrap().iter().map(|f| render_picture(f.as_str().unwrap())).collect();
        let sheet: SheetSettings = serde_json::from_value(c["sheet"].clone()).unwrap();
        let doc = serde_json::json!({"name": "Kitchen sink", "clips": c["clips"], "markers": c["markers"], "fps": c["fps"]});
        let last = frames.len() - 1;
        let out = build_sheet_files(&SheetJob { doc: &doc, sheet: &sheet, frames, range: (0, last), whole: c["whole"].as_bool().unwrap(), clip_id: c["clipId"].as_str(), scale: c["scale"].as_f64().unwrap(), name: "Kitchen sink", max_side: c["maxSide"].as_u64().unwrap() as u32 }).unwrap_or_else(|e| panic!("{name}: {e}"));
        let want_names: Vec<&str> = c["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
        assert_eq!(out.files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), want_names, "{name}: files");
        assert_eq!(out.main, c["main"].as_str().unwrap(), "{name}: main file");
        assert_eq!((out.width as u64, out.height as u64), (c["width"].as_u64().unwrap(), c["height"].as_u64().unwrap()), "{name}: size");
        for (file, bytes) in &out.files {
            let theirs = read(&format!("sheet/{name}/{file}"));
            if file.ends_with(".png") {
                assert_eq!(decode_png(bytes).unwrap(), decode_png(&theirs).unwrap(), "{name}: {file} pixels");
            } else {
                assert_eq!(String::from_utf8_lossy(bytes), String::from_utf8_lossy(&theirs), "{name}: {file}");
            }
        }
        n += 1;
    }
    assert!(n >= 10);
}

// ---------------------------------------------------------------- SVG

/// The counter ids (`fx3`, `mk12`, `base7`) renamed in the order they first appear, so two runs with different counters compare.
fn normalise(svg: &str) -> String {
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

/// What this version leaves out of an SVG, by document, with why. Everything else must match to the letter.
const KNOWN: &[(&str, &str)] = &[
    ("kitchen-sink-effects-f0", "effects as SVG filters"),
    ("kitchen-sink-effects-f12", "effects as SVG filters"),
    ("tilemap-non-square", "a map of tiles that are not square, turned on their diagonal: laid tile by tile, not as one picture"),
];

/// The bent sleeve of the kitchen sink. Today's SVG writes a layer bent by bones as a picture, made with a canvas, and the generator
/// that wrote these files has no canvas, so its SVGs have nothing there. Ours is vector (a clipped, mapped group for each triangle of
/// the mesh), so it is cut out of ours before comparing: everything else, the hand that follows a bone included, must match.
fn without_sleeve(svg: &str) -> String {
    let start = r#"<g style="mix-blend-mode:multiply"><g id="Sleeve-bends">"#;
    let Some(at) = svg.find(start) else { return svg.to_string() };
    let (mut depth, mut i) = (0i32, at);
    let bytes = svg.as_bytes();
    while i < svg.len() {
        if svg[i..].starts_with("<g ") || svg[i..].starts_with("<g>") {
            depth += 1;
        } else if svg[i..].starts_with("</g>") {
            depth -= 1;
            if depth == 0 {
                i += 4;
                break;
            }
        }
        i += 1;
        let _ = bytes;
    }
    format!("{}{}", &svg[..at], &svg[i..])
}

#[test]
fn svgs_are_the_same_text_as_todays() {
    let all = read_gz("svg.json.gz");
    let cases = all["cases"].as_array().unwrap();
    let render = dir().join("../render");
    let mut report = String::new();
    let (mut same, mut known, mut failed) = (0, 0, Vec::new());
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let docname = c["doc"].as_str().unwrap();
        let bytes = std::fs::read(render.join("docs").join(format!("{docname}.frameling"))).unwrap();
        let loaded = fl_format::load::load_file(&bytes).unwrap();
        let out = frame_svg_export(&loaded.doc, &loaded.blobs, c["frame"].as_f64().unwrap(), SvgOptions { scale: 1.0, transparent: c["transparent"].as_bool().unwrap() });
        let mut got = normalise(&out.svg);
        if docname == "kitchen-sink-no-effects" {
            assert!(got.contains(r#"<g id="Sleeve-bends">"#) && got.contains("clip-path"), "{name}: the bent sleeve is there");
            got = without_sleeve(&got);
        }
        let want = normalise(c["svg"].as_str().unwrap());
        let why = KNOWN.iter().find(|k| k.0 == name).map(|k| k.1);
        if got == want {
            same += 1;
            report += &format!("{name:<36} same\n");
        } else if let Some(why) = why {
            known += 1;
            report += &format!("{name:<36} known: {why}\n");
        } else {
            let at = got.bytes().zip(want.bytes()).position(|(a, b)| a != b).unwrap_or(got.len().min(want.len()));
            let ctx = |s: &str| s.chars().skip(at.saturating_sub(60)).take(140).collect::<String>();
            report += &format!("{name:<36} DIFFERS at {at}\n   ours: {}\n   want: {}\n", ctx(&got), ctx(&want));
            failed.push(name.to_string());
        }
    }
    report += &format!("\n{same} same, {known} known, {} differ\n", failed.len());
    let _ = std::fs::create_dir_all(dir().join("../../target"));
    let _ = std::fs::write(dir().join("../../target/svg-report.txt"), &report);
    println!("{report}");
    assert!(failed.is_empty(), "{} SVGs differ: {}", failed.len(), failed.join(", "));
}
