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
        let slices: Vec<fl_export::slices::ExportSlice> = c.get("slices").map(|v| serde_json::from_value(v.clone()).unwrap()).unwrap_or_default();
        let out = build_sheet_files(&SheetJob { slices: &slices, doc: &doc, typed_name: false, sheet: &sheet, frames, range: (0, last), whole: c["whole"].as_bool().unwrap(), clip_id: c["clipId"].as_str(), scale: c["scale"].as_f64().unwrap(), name: "Kitchen sink", max_side: c["maxSide"].as_u64().unwrap() as u32, pixel_art: c["pixelArt"].as_bool().unwrap_or(false), native_bounce: false, boxes: None }).unwrap_or_else(|e| panic!("{name}: {e}"));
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

#[test]
fn slices_are_found_on_pixel_layers_as_todays_finds_them() {
    let all = read_json("slices-for-export.json");
    let layers = all["layers"].as_array().unwrap();
    for c in all["cases"].as_array().unwrap() {
        let range = c.get("range").filter(|r| !r.is_null()).map(|r| (r["start"].as_u64().unwrap() as usize, r["end"].as_u64().unwrap() as usize));
        let got = fl_export::slices::slices_for_export(layers, c["scale"].as_f64().unwrap(), range);
        let want: Vec<fl_export::slices::ExportSlice> = serde_json::from_value(c["out"].clone()).unwrap();
        assert_eq!(got, want, "scale {} range {:?}", c["scale"], range);
    }
}

#[test]
fn the_clip_flow_carry_lines_are_todays() {
    use fl_export::carries::{carry_lines, doc_features, flow_export_notes};
    let all = read_json("carry-lines.json");
    let lines = |v: &Value| -> Vec<String> { v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect() };
    for c in all["cases"].as_array().unwrap() {
        let doc = &all["docs"][c["doc"].as_str().unwrap()];
        let format = c["format"].as_str().unwrap();
        assert_eq!(carry_lines(doc, &doc_features(doc), format), lines(&c["lines"]), "{} on {format}", c["doc"]);
    }
    for t in all["targets"].as_array().unwrap() {
        let doc = &all["docs"][t["doc"].as_str().unwrap()];
        assert_eq!(flow_export_notes(doc, t["target"].as_str().unwrap()), lines(&t["lines"]), "{} for {}", t["doc"], t["target"]);
    }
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
    ("tilemap-non-square", "a map of tiles that are not square, turned on their diagonal: laid tile by tile, not as one picture"),
];

/// The bent sleeve of the kitchen sink. Today's SVG writes a layer bent by bones as a picture, made with a canvas, and the generator
/// that wrote these files has no canvas, so its SVGs have nothing there. Ours is vector (a clipped, mapped group for each triangle of
/// the mesh), so it is cut out of ours before comparing: everything else, the hand that follows a bone included, must match.
fn without_sleeve(svg: &str) -> String {
    let plain = r#"<g style="mix-blend-mode:multiply"><g id="Sleeve-bends">"#;
    let re = regex::Regex::new(r##"<g style="mix-blend-mode:multiply"><g filter="url\(#([0-9a-z]+)\)"><g id="Sleeve-bends">"##).unwrap();
    // The sleeve's own effects filter is defined too (today's has no sleeve, so no such filter): it is cut out with it.
    let (at, filter) = match (svg.find(plain), re.captures(svg)) {
        (Some(at), _) => (at, None),
        (None, Some(c)) => (c.get(0).unwrap().start(), Some(c[1].to_string())),
        (None, None) => return svg.to_string(),
    };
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
    let mut out = format!("{}{}", &svg[..at], &svg[i..]);
    if let Some(id) = filter {
        let def = format!(r#"<filter id="{id}""#);
        if let Some(d) = out.find(&def) {
            if let Some(end) = out[d..].find("</filter>") {
                let mut stop = d + end + "</filter>".len();
                if out[stop..].starts_with('\n') {
                    stop += 1;
                }
                out.replace_range(d..stop, "");
            }
        }
    }
    out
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
        let mut raw = out.svg.clone();
        if docname.starts_with("kitchen-sink") {
            assert!(raw.contains(r#"<g id="Sleeve-bends">"#) && raw.contains("clip-path"), "{name}: the bent sleeve is there");
            raw = without_sleeve(&raw);
        }
        let got = normalise(&raw);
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

// ---------------------------------------------------------------- moving WebP, contact sheet, icons (the second wave)

#[test]
fn moving_webps_are_the_same_bytes_as_todays() {
    use fl_export::stills::{build_animated_webp, webp_delays, WebpFrameIn, WebpOut};
    let all = read_json("webp.json");
    for c in all["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let delays: Vec<u32> = c["delays"].as_array().unwrap().iter().map(|d| d.as_u64().unwrap() as u32).collect();
        let frames: Vec<WebpFrameIn> = c["inputs"].as_array().unwrap().iter().enumerate().map(|(i, f)| WebpFrameIn { file: read(&format!("webp/{}", f.as_str().unwrap())), ms: delays[i] }).collect();
        let got = build_animated_webp(&frames, &WebpOut { width: c["width"].as_u64().unwrap() as u32, height: c["height"].as_u64().unwrap() as u32, r#loop: c["loop"].as_bool().unwrap() }).unwrap();
        assert_eq!(got, read(c["file"].as_str().unwrap()), "{name}");
        assert_eq!(webp_delays(frames.len(), c["fps"].as_f64().unwrap()), delays, "{name}: delays");
    }
    for d in all["delays"].as_array().unwrap() {
        let want: Vec<u32> = d["delays"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u32).collect();
        assert_eq!(webp_delays(d["count"].as_u64().unwrap() as usize, d["fps"].as_f64().unwrap()), want, "{} fps", d["fps"]);
    }
}

#[test]
fn contact_sheets_are_laid_out_as_todays() {
    use fl_export::contact::{contact_sheet_size, subtitle};
    let all = read_json("contact.json");
    let mut n = 0;
    for c in all["cases"].as_array().unwrap() {
        let doc = serde_json::json!({"width": c["doc"]["width"], "height": c["doc"]["height"]});
        let o = &c["opts"];
        let st = ExportSettings {
            contact_size: o.get("contactSize").and_then(Value::as_str).map(str::to_string),
            contact_columns: o.get("contactColumns").and_then(Value::as_f64),
            contact_labels: o.get("contactLabels").and_then(Value::as_bool),
            ..Default::default()
        };
        let (thumb, l) = contact_sheet_size(&doc, c["count"].as_u64().unwrap() as usize, &st);
        let want = |k: &str| c[k].as_u64().unwrap() as u32;
        assert_eq!((thumb.0, thumb.1), (c["thumb"]["width"].as_u64().unwrap() as u32, c["thumb"]["height"].as_u64().unwrap() as u32), "{c}");
        assert_eq!((l.columns, l.rows, l.width, l.height, l.label_h), (want("columns"), want("rows"), want("width"), want("height"), want("labelH")), "{c}");
        let cells: Vec<(u32, u32)> = c["cells"].as_array().unwrap().iter().map(|p| (p["x"].as_u64().unwrap() as u32, p["y"].as_u64().unwrap() as u32)).collect();
        assert_eq!(l.cells, cells, "{c}");
        n += 1;
    }
    assert!(n > 200);
    for s in all["subtitles"].as_array().unwrap() {
        assert_eq!(subtitle(s["n"].as_u64().unwrap() as usize, s["f"].as_f64().unwrap(), s["w"].as_f64().unwrap(), s["h"].as_f64().unwrap()), s["text"].as_str().unwrap());
    }
}

#[test]
fn icon_files_are_the_same_bytes_as_todays() {
    use fl_export::icons::*;
    use fl_export::settings::IconParts;
    let pngs = |sizes: &[u32]| -> Vec<(u32, Vec<u8>)> { sizes.iter().map(|s| (*s, read(&format!("icons/in-{s}.png")))).collect() };
    assert_eq!(build_ico(&pngs(&ICO_SIZES)), read("icons/test.ico"));
    assert_eq!(build_ico(&pngs(&FAVICON_ICO_SIZES)), read("icons/fav.ico"));
    let parts: Vec<(&str, Vec<u8>)> = ICNS_TYPES.iter().map(|(t, s)| (*t, read(&format!("icons/in-{s}.png")))).collect();
    assert_eq!(build_icns(&parts), read("icons/test.icns"));

    let all = read_json("icons.json");
    for p in all["plans"].as_array().unwrap() {
        let b = |k: &str| p["parts"].get(k).and_then(Value::as_bool);
        let d = IconParts::default();
        let parts = IconParts { png: b("png").unwrap_or(d.png), ico: b("ico").unwrap_or(d.ico), icns: b("icns").unwrap_or(d.icns), mobile: b("mobile").unwrap_or(d.mobile) };
        let got = plan_icons(parts, "hero-run");
        let want = &p["plan"];
        let sizes: Vec<u64> = want["sizes"].as_array().unwrap().iter().map(|s| s.as_u64().unwrap()).collect();
        assert_eq!(got.sizes.iter().map(|s| *s as u64).collect::<Vec<_>>(), sizes, "{p}");
        let files: Vec<(String, u64)> = want["pngs"].as_array().unwrap().iter().map(|f| (f["path"].as_str().unwrap().to_string(), f["size"].as_u64().unwrap())).collect();
        assert_eq!(got.pngs.iter().map(|f| (f.path.clone(), f.size as u64)).collect::<Vec<_>>(), files, "{p}");
        assert_eq!(got.ico.as_ref().map(|i| i.0.clone()), want["ico"]["path"].as_str().map(str::to_string), "{p}");
        assert_eq!(got.icns.as_ref().map(|i| i.0.clone()), want["icns"]["path"].as_str().map(str::to_string), "{p}");
    }
    for f in all["fits"].as_array().unwrap() {
        let mode = if f["mode"] == "fill" { Fit::Fill } else { Fit::Fit };
        let b = fit_rect(f["w"].as_f64().unwrap(), f["h"].as_f64().unwrap(), f["bw"].as_f64().unwrap(), f["bh"].as_f64().unwrap(), mode);
        let w = &f["box"];
        assert_eq!((b.width as u64, b.height as u64, b.x, b.y), (w["width"].as_u64().unwrap(), w["height"].as_u64().unwrap(), w["x"].as_f64().unwrap() as i64, w["y"].as_f64().unwrap() as i64), "{f}");
        assert!((b.scale - w["scale"].as_f64().unwrap()).abs() < 1e-12);
    }
    assert_eq!(favicon_html(), all["html"].as_str().unwrap());
    assert_eq!(favicon_readme(), all["readme"].as_str().unwrap());
    for m in all["manifests"].as_array().unwrap() {
        assert_eq!(favicon_manifest(m["name"].as_str().unwrap()), m["text"].as_str().unwrap());
    }
    let fav = plan_favicon();
    assert_eq!(fav.sizes.iter().map(|s| *s as u64).collect::<Vec<_>>(), all["favicon"]["sizes"].as_array().unwrap().iter().map(|s| s.as_u64().unwrap()).collect::<Vec<_>>());
}

#[test]
fn video_colour_and_sound_plan_are_todays() {
    use fl_export::video::{clip_gain, plan_mix, rgba_to_i420};
    let all = read_json("video.json");
    for c in all["cases"].as_array().unwrap() {
        let (name, w, h) = (c["name"].as_str().unwrap(), c["width"].as_u64().unwrap() as usize, c["height"].as_u64().unwrap() as usize);
        let rgba = if name == "kitchen" { render_picture("kitchen-sink-f0").rgba } else { read(&format!("video/{name}.rgba")) };
        let mut got = Vec::new();
        rgba_to_i420(&rgba, w, h, &mut got);
        assert!(got == read(&format!("video/{name}.i420")), "{name}: the YUV bytes differ");
    }
    let clips = all["clips"].as_array().unwrap();
    for (c, g) in clips.iter().zip(all["gains"].as_array().unwrap()) {
        assert_eq!(clip_gain(c), g.as_f64().unwrap(), "{c}");
    }
    for m in all["mixes"].as_array().unwrap() {
        let got = plan_mix(clips, m["fps"].as_f64().unwrap(), m["start"].as_u64().unwrap() as usize, m["count"].as_u64().unwrap() as usize, &|_, _| 3.0);
        let want = m["parts"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{m}");
        for (g, w) in got.iter().zip(want) {
            assert_eq!(g.index as u64, w["index"].as_u64().unwrap());
            for (a, k) in [(g.when, "when"), (g.offset, "offset"), (g.length, "length"), (g.gain, "gain")] {
                assert!((a - w[k].as_f64().unwrap()).abs() < 1e-12, "{m} {k}");
            }
        }
    }
}
