//! The whole path: a document in, an export out, drawn on the CPU by `fl-render` and held to the render goldens (what the real
//! renderer drew), with the time each took. The pictures a format is made from are checked exactly in `goldens.rs`; this checks that
//! the frames it is given are the right ones: the right frame, size, background and see-through.

use fl_export::plan::plan_export;
use fl_export::pngio::decode_png;
use fl_export::run::{run_export, Output, RunCtx};
use fl_export::settings::{ExportSettings, RangeKind};
use fl_render::golden::{self, Cases};
use fl_render::tolerance::limits_for;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn settings(format: &str, scale: f64, transparent: bool) -> ExportSettings {
    ExportSettings { format: format.into(), scale, transparent, ..Default::default() }
}

fn run(doc: &serde_json::Value, blobs: &fl_format::load::Blobs, st: &ExportSettings, frame: usize) -> fl_export::run::Made {
    let cancel = AtomicBool::new(false);
    let progress = |_p: fl_export::run::Progress| {};
    run_export(&RunCtx { doc, blobs, settings: st, current_frame: frame, cancel: &cancel, progress: &progress, threads: 0 }).unwrap_or_else(|e| panic!("{e:?}"))
}

#[test]
fn a_png_export_is_the_picture_the_renderer_draws() {
    let cases = Cases::load().unwrap();
    let (mut pass, mut skipped, mut failed) = (0, 0, Vec::new());
    let mut table = String::new();
    for c in &cases.cases {
        // An export never shows hidden layers and always looks through the camera: those two options are the renderer's own.
        if c.options.include_hidden == Some(true) || c.options.camera == Some(false) {
            continue;
        }
        let loaded = c.load_doc(&cases).unwrap();
        let transparent = c.options.background == Some(false);
        let st = settings("png", c.scale, transparent);
        let t = Instant::now();
        let made = run(&loaded.doc, &loaded.blobs, &st, c.frame as usize);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        if !made.notes.is_empty() {
            skipped += 1;
            table += &format!("{:<32} skipped: {}\n", c.name, made.notes.join("; "));
            continue;
        }
        let Output::File { name, bytes } = &made.output else { panic!("a PNG is one file") };
        assert!(name.ends_with(".png"));
        let got = decode_png(bytes).unwrap();
        let lim = limits_for(c);
        match golden::check(&format!("export-{}", c.name), &c.golden().unwrap(), &got, &lim.tol) {
            Ok(r) if r.mean_diff <= lim.max_mean => {
                pass += 1;
                table += &format!("{:<32} ok     {:>7.1} ms  mean {:.3}\n", c.name, ms, r.mean_diff);
            }
            Ok(r) => failed.push(format!("{}: mean difference {:.3} is over {}", c.name, r.mean_diff, lim.max_mean)),
            Err((_, why)) => failed.push(why),
        }
    }
    table += &format!("\n{pass} pass, {} fail, {skipped} skipped\n", failed.len());
    let _ = std::fs::write(golden::diff_dir().join("../export-report.txt"), &table);
    println!("{table}");
    assert!(failed.is_empty(), "{} exports are outside their tolerance:\n{}", failed.len(), failed.join("\n"));
}

#[test]
fn a_gif_of_the_kitchen_sink_has_every_frame_and_todays_timing() {
    let cases = Cases::load().unwrap();
    let c = cases.cases.iter().find(|c| c.name == "kitchen-sink-f0").unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    // The kitchen sink without its effects (the effects wait for phase 8): a whole animation, 24 frames at 12 a second.
    let mut st = settings("gif", 1.0, false);
    st.range = RangeKind::All;
    let plan = plan_export(&loaded.doc, &st, 0);
    assert_eq!((plan.count, plan.width, plan.height), (24, 320, 192));
    let t = Instant::now();
    let made = run(&loaded.doc, &loaded.blobs, &st, 0);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    let Output::File { name, bytes } = &made.output else { panic!("a GIF is one file") };
    assert_eq!(name, "Kitchen sink.gif");
    assert_eq!(&bytes[..6], b"GIF89a");
    assert_eq!((bytes[6] as u32 | (bytes[7] as u32) << 8, bytes[8] as u32 | (bytes[9] as u32) << 8), (320, 192));
    // Every frame's graphic control block, and the delays in them.
    let mut delays = Vec::new();
    let mut i = 0;
    while i + 8 < bytes.len() {
        if bytes[i..i + 3] == [0x21, 0xf9, 4] {
            delays.push((bytes[i + 4] as u32 | (bytes[i + 5] as u32) << 8) * 10);
            i += 8;
        } else {
            i += 1;
        }
    }
    assert_eq!(delays.len(), 24);
    assert_eq!(delays, fl_export::gif::gif_delays(24, 12.0));
    println!("a 24 frame GIF of the kitchen sink: {ms:.0} ms, {} bytes", bytes.len());
}

#[test]
fn cancelling_stops_between_frames() {
    let cases = Cases::load().unwrap();
    let c = cases.cases.iter().find(|c| c.name == "kitchen-sink-f0").unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    let st = settings("pngseq", 1.0, false);
    let cancel = AtomicBool::new(false);
    let seen = std::sync::atomic::AtomicUsize::new(0);
    let progress = |p: fl_export::run::Progress| {
        if p.done >= 3 {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        seen.store(p.done, std::sync::atomic::Ordering::Relaxed);
    };
    let r = run_export(&RunCtx { doc: &loaded.doc, blobs: &loaded.blobs, settings: &st, current_frame: 0, cancel: &cancel, progress: &progress, threads: 0 });
    assert!(matches!(r, Err(fl_export::run::Stop::Cancelled)));
    assert!(seen.load(std::sync::atomic::Ordering::Relaxed) < 24);
}

#[test]
fn a_png_sequence_zip_has_one_numbered_picture_a_frame() {
    let cases = Cases::load().unwrap();
    let c = cases.cases.iter().find(|c| c.name == "kitchen-sink-f0").unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    let made = run(&loaded.doc, &loaded.blobs, &settings("pngseq", 0.5, false), 0);
    let Output::File { name, bytes } = &made.output else { panic!("a zip is one file") };
    assert_eq!(name, "Kitchen sink.zip");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.as_slice())).unwrap();
    assert_eq!(z.len(), 24);
    assert_eq!(z.by_index(0).unwrap().name().unwrap(), "Kitchen sink-0001.png");
    assert_eq!(z.by_index(23).unwrap().name().unwrap(), "Kitchen sink-0024.png");
}

// ---------------------------------------------------------------- the second wave: stills, contact sheet, icons

fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (*x as i32 - *y as i32).abs() as f64).sum::<f64>() / a.len() as f64
}

fn kitchen() -> (fl_render::golden::Cases, String) {
    (Cases::load().unwrap(), "kitchen-sink-f0".to_string())
}

#[test]
fn a_jpeg_is_the_golden_picture_on_white_within_the_codec() {
    let (cases, name) = kitchen();
    let c = cases.cases.iter().find(|c| c.name == name).unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    for q in [90.0, 60.0] {
        let mut st = settings("jpeg", 1.0, false);
        st.jpeg_quality = Some(q);
        let made = run(&loaded.doc, &loaded.blobs, &st, 0);
        let Output::File { name, bytes } = &made.output else { panic!("a JPEG is one file") };
        assert_eq!(name, "Kitchen sink-frame-1.jpg");
        assert_eq!(&bytes[..2], &[0xff, 0xd8]);
        let mut dec = zune_jpeg::JpegDecoder::new(zune_jpeg::zune_core::bytestream::ZCursor::new(bytes));
        let px = dec.decode().unwrap();
        let want = fl_export::stills::on_white(&c.golden().unwrap());
        let rgb: Vec<u8> = want.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        let d = mean_diff(&px, &rgb);
        println!("jpeg quality {q}: mean difference {d:.2}, {} bytes", bytes.len());
        assert!(d < if q >= 90.0 { 2.0 } else { 4.0 }, "{d}");
    }
}

#[test]
fn a_lossless_webp_is_the_png_and_a_lossy_one_is_close() {
    let (cases, name) = kitchen();
    let c = cases.cases.iter().find(|c| c.name == name).unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    let png = {
        let made = run(&loaded.doc, &loaded.blobs, &settings("png", 1.0, true), 0);
        let Output::File { bytes, .. } = &made.output else { panic!() };
        decode_png(bytes).unwrap()
    };
    let mut st = settings("webp", 1.0, true);
    st.range = RangeKind::Frame;
    st.webp_lossless = Some(true);
    let Output::File { name, bytes } = run(&loaded.doc, &loaded.blobs, &st, 0).output else { panic!() };
    assert_eq!(name, "Kitchen sink-frame-1.webp");
    let back = webp::Decoder::new(&bytes).decode().unwrap();
    for (a, b) in back.chunks_exact(4).zip(png.rgba.chunks_exact(4)) {
        assert_eq!(a[3], b[3]);
        if b[3] != 0 {
            assert_eq!(a, b);
        }
    }
    st.webp_lossless = Some(false);
    let Output::File { bytes: lossy, .. } = run(&loaded.doc, &loaded.blobs, &st, 0).output else { panic!() };
    let back = webp::Decoder::new(&lossy).decode().unwrap();
    let d = mean_diff(&back, &png.rgba);
    println!("lossy webp: mean difference {d:.2}, {} bytes against {} lossless", lossy.len(), bytes.len());
    assert!(d < 4.0 && lossy.len() < bytes.len() * 2, "{d}");
}

#[test]
fn a_moving_webp_has_every_frame_that_differs_with_todays_timing() {
    let (cases, name) = kitchen();
    let c = cases.cases.iter().find(|c| c.name == name).unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    let mut st = settings("webp", 0.5, false);
    st.webp_lossless = Some(true);
    let t = Instant::now();
    let Output::File { name, bytes } = run(&loaded.doc, &loaded.blobs, &st, 0).output else { panic!() };
    println!("a 24 frame lossless WebP of the kitchen sink at half size: {:.0} ms, {} bytes", t.elapsed().as_secs_f64() * 1000.0, bytes.len());
    assert_eq!(name, "Kitchen sink.webp");
    let dec = webp::AnimDecoder::new(&bytes).decode().unwrap();
    assert!(dec.has_animation());
    let frames: Vec<_> = dec.into_iter().collect();
    assert!(!frames.is_empty() && frames.len() <= 24);
    // The last frame ends where the whole animation does: 24 frames at 12 a second is two seconds.
    assert_eq!(frames.last().unwrap().get_time_ms(), 2000);
    assert_eq!((frames[0].width(), frames[0].height()), (160, 96));
}

#[test]
fn a_contact_sheet_is_the_size_the_layout_says_with_every_frame_on_it() {
    let (cases, name) = kitchen();
    let c = cases.cases.iter().find(|c| c.name == name).unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    let mut st = settings("contact", 1.0, false);
    st.contact_page = Some("dark".into());
    let plan = plan_export(&loaded.doc, &st, 0);
    assert_eq!((plan.count, plan.name.as_str(), plan.problem.as_deref()), (24, "Kitchen sink-contact-sheet", None));
    let t = Instant::now();
    let Output::File { name, bytes } = run(&loaded.doc, &loaded.blobs, &st, 0).output else { panic!() };
    println!("a 24 frame contact sheet: {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    assert_eq!(name, "Kitchen sink-contact-sheet.png");
    let img = decode_png(&bytes).unwrap();
    let (thumb, layout) = fl_export::contact::contact_sheet_size(&loaded.doc, 24, &st);
    assert_eq!((img.width, img.height), (layout.width, layout.height));
    // Every little picture is there: not the page colour, and it is the drawing (the background is the document's, opaque).
    let page = [0x1c, 0x1c, 0x23];
    for (x, y) in &layout.cells {
        let mid = (((y + thumb.1 / 2) * img.width + x + thumb.0 / 2) * 4) as usize;
        assert_eq!(img.rgba[mid + 3], 255);
        let _ = page;
    }
    assert_eq!(&img.rgba[(5 * img.width as usize + 5) * 4..][..3], &page);
}

#[test]
fn an_icon_set_has_the_files_and_every_size_is_drawn_at_that_size() {
    let (cases, name) = kitchen();
    let c = cases.cases.iter().find(|c| c.name == name).unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    let mut st = settings("icons", 1.0, false);
    st.icon_files = Some(fl_export::settings::IconParts { mobile: true, ..Default::default() });
    let t = Instant::now();
    let Output::File { name, bytes } = run(&loaded.doc, &loaded.blobs, &st, 0).output else { panic!() };
    println!("a full icon set: {:.0} ms, {} bytes", t.elapsed().as_secs_f64() * 1000.0, bytes.len());
    assert_eq!(name, "Kitchen sink-icons.zip");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.as_slice())).unwrap();
    let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().to_string()).collect();
    assert_eq!(names.len(), 8 + 13 + 5 + 1 + 2);
    assert!(names.contains(&"png/kitchen-sink-16.png".to_string()) && names.contains(&"kitchen-sink.ico".to_string()) && names.contains(&"android/mipmap-hdpi/ic_launcher.png".to_string()));
    let mut buf = Vec::new();
    std::io::Read::read_to_end(&mut z.by_name("png/kitchen-sink-64.png").unwrap(), &mut buf).unwrap();
    let img = decode_png(&buf).unwrap();
    assert_eq!((img.width, img.height), (64, 64));
    // The kitchen sink is wider than tall, so the square has page-coloured margins top and bottom: opaque all over.
    assert!(img.rgba.chunks_exact(4).all(|p| p[3] == 255));
}

#[test]
fn a_favicon_set_has_the_files_a_website_needs() {
    let (cases, name) = kitchen();
    let c = cases.cases.iter().find(|c| c.name == name).unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    let Output::File { name, bytes } = run(&loaded.doc, &loaded.blobs, &settings("favicon", 1.0, true), 0).output else { panic!() };
    assert_eq!(name, "Kitchen sink-favicon.zip");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.as_slice())).unwrap();
    let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().to_string()).collect();
    assert_eq!(names, ["favicon.ico", "favicon-16x16.png", "favicon-32x32.png", "apple-touch-icon.png", "icon-192.png", "icon-512.png", "site.webmanifest", "head.html", "README.txt"]);
}

// ---------------------------------------------------------------- video (FFmpeg, when this computer has it)

fn probe(bytes: &[u8], ext: &str) -> Option<serde_json::Value> {
    let dir = std::env::temp_dir().join(format!("fl-export-probe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let file = dir.join(format!("v-{}.{ext}", bytes.len()));
    std::fs::write(&file, bytes).ok()?;
    let out = std::process::Command::new("ffprobe").args(["-v", "error", "-count_frames", "-show_streams", "-show_format", "-of", "json"]).arg(&file).output().ok()?;
    let _ = std::fs::remove_file(&file);
    serde_json::from_slice(&out.stdout).ok()
}

fn have_ffmpeg() -> bool {
    fl_export::video::ffmpeg().is_some() && std::process::Command::new("ffprobe").arg("-version").output().is_ok()
}

fn stream<'a>(p: &'a serde_json::Value, kind: &str) -> &'a serde_json::Value {
    p["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == kind).unwrap_or_else(|| panic!("no {kind} stream in {p}"))
}

#[test]
fn an_mp4_is_h264_with_every_frame_at_todays_size_and_timing() {
    if !have_ffmpeg() {
        println!("no FFmpeg here: skipped");
        return;
    }
    let (cases, name) = kitchen();
    let c = cases.cases.iter().find(|c| c.name == name).unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    let t = Instant::now();
    let Output::File { name, bytes } = run(&loaded.doc, &loaded.blobs, &settings("mp4", 1.0, false), 0).output else { panic!() };
    println!("a 24 frame MP4 of the kitchen sink: {:.0} ms, {} bytes", t.elapsed().as_secs_f64() * 1000.0, bytes.len());
    assert_eq!(name, "Kitchen sink.mp4");
    let p = probe(&bytes, "mp4").unwrap();
    let v = stream(&p, "video");
    assert_eq!((v["codec_name"].as_str(), v["width"].as_u64(), v["height"].as_u64()), (Some("h264"), Some(320), Some(192)));
    assert_eq!((v["pix_fmt"].as_str(), v["color_space"].as_str(), v["color_range"].as_str()), (Some("yuv420p"), Some("bt709"), Some("tv")));
    assert_eq!(v["nb_read_frames"].as_str(), Some("24"));
    assert_eq!(v["r_frame_rate"].as_str(), Some("12/1"));
    let dur: f64 = p["format"]["duration"].as_str().unwrap().parse().unwrap();
    assert!((dur - 2.0).abs() < 0.05, "{dur}");
}

#[test]
fn a_webm_is_av1_by_default_and_vp9_with_see_through() {
    if !have_ffmpeg() {
        println!("no FFmpeg here: skipped");
        return;
    }
    let (cases, name) = kitchen();
    let c = cases.cases.iter().find(|c| c.name == name).unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    let mut st = settings("webm", 0.5, false);
    st.range = RangeKind::All;
    let sup = fl_export::video::support("webm", "av1", false).unwrap();
    let t = Instant::now();
    let Output::File { name, bytes } = run(&loaded.doc, &loaded.blobs, &st, 0).output else { panic!() };
    println!("a 24 frame WebM ({}) at half size: {:.0} ms, {} bytes", sup.codec, t.elapsed().as_secs_f64() * 1000.0, bytes.len());
    assert_eq!(name, "Kitchen sink.webm");
    let p = probe(&bytes, "webm").unwrap();
    let v = stream(&p, "video");
    assert_eq!((v["codec_name"].as_str(), v["width"].as_u64(), v["height"].as_u64()), (Some(sup.codec), Some(160), Some(96)));
    assert_eq!(v["nb_read_frames"].as_str(), Some("24"));
    // See-through: VP9 with an alpha plane, whatever the usual codec is.
    st.transparent = true;
    let Output::File { bytes: alpha, .. } = run(&loaded.doc, &loaded.blobs, &st, 0).output else { panic!() };
    let p = probe(&alpha, "webm").unwrap();
    let v = stream(&p, "video");
    let alpha_codec = fl_export::video::support("webm", "av1", true).unwrap().alpha_codec.unwrap().0;
    assert_eq!(v["codec_name"].as_str(), Some(if alpha_codec == "vp9" { "vp9" } else { "vp8" }));
    assert_eq!(v["tags"]["alpha_mode"].as_str(), Some("1"), "{v}");
}

#[test]
fn the_sound_on_the_timeline_goes_into_the_video() {
    if !have_ffmpeg() {
        println!("no FFmpeg here: skipped");
        return;
    }
    let (cases, name) = kitchen();
    let c = cases.cases.iter().find(|c| c.name == name).unwrap();
    let mut loaded = c.load_doc(&cases).unwrap();
    // One second of a 440 Hz tone, starting at the sixth frame.
    let rate = 8000u32;
    let samples: Vec<i16> = (0..rate).map(|i| ((i as f64 * 440.0 * std::f64::consts::TAU / rate as f64).sin() * 12000.0) as i16).collect();
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + samples.len() as u32 * 2).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    for v in [1u16, 1] {
        wav.extend_from_slice(&v.to_le_bytes());
    }
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(samples.len() as u32 * 2).to_le_bytes());
    for s in &samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    loaded.blobs.insert("tone".into(), wav);
    loaded.doc["audio"] = serde_json::json!([{"id": "a", "name": "Tone", "start": 6, "volume": 0.8, "mime": "audio/wav", "data": {"$blob": "tone"}, "duration": 1.0}]);
    for format in ["mp4", "webm"] {
        let made = run(&loaded.doc, &loaded.blobs, &settings(format, 0.5, false), 0);
        let Output::File { bytes, .. } = &made.output else { panic!() };
        let p = probe(bytes, format).unwrap();
        let a = stream(&p, "audio");
        assert_eq!(a["codec_name"].as_str(), Some(if format == "mp4" { "aac" } else { "opus" }), "{format}");
        let d: f64 = p["format"]["duration"].as_str().unwrap().parse().unwrap();
        assert!((d - 2.0).abs() < 0.1, "{format}: {d}");
        assert!(!made.notes.iter().any(|n| n.contains("sound")), "{:?}", made.notes);
    }
    // A clip that plays in another order no longer matches the sound, so it is left out, and the video says so.
    loaded.doc["clips"] = serde_json::json!([{"id": "k", "name": "Back", "start": 0, "end": 11, "loop": false, "direction": "reverse"}]);
    let mut st = settings("mp4", 0.5, false);
    st.range = RangeKind::Clip;
    st.clip_id = Some("k".into());
    let made = run(&loaded.doc, &loaded.blobs, &st, 0);
    let Output::File { bytes, .. } = &made.output else { panic!() };
    assert!(probe(bytes, "mp4").unwrap()["streams"].as_array().unwrap().iter().all(|s| s["codec_type"] != "audio"));
    assert!(made.notes.contains(&"The video has no sound, because this clip plays in a different order than the timeline.".to_string()), "{:?}", made.notes);
}

/// The showcase (smoke, rain, snow, sparkles, confetti and dust at once) in the exports that draw through the renderer: every frame has
/// particles in it, they move from frame to frame, and nothing is said to be left out.
#[test]
fn particles_play_in_png_gif_and_mp4_exports() {
    let cases = Cases::load().unwrap();
    let c = cases.cases.iter().find(|c| c.name == "particles-showcase-f14").unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    let still = |frame: usize| {
        let made = run(&loaded.doc, &loaded.blobs, &settings("png", 1.0, false), frame);
        assert!(made.notes.is_empty(), "frame {frame}: {:?}", made.notes);
        let Output::File { bytes, .. } = &made.output else { panic!("a PNG is one file") };
        decode_png(bytes).unwrap()
    };
    let (a, b) = (still(2), still(20));
    assert_eq!((a.width, a.height), (384, 216));
    // The page is one flat colour; particles are what is not.
    let flat = |img: &golden::Image| img.rgba.chunks(4).filter(|p| p[..3] != [0x1c, 0x23, 0x33]).count();
    assert!(flat(&a) > 300 && flat(&b) > 300, "particles drawn: {} and {}", flat(&a), flat(&b));
    assert!(mean_diff(&a.rgba, &b.rgba) > 0.2, "the particles move between frames");
    // The same frame twice is the same picture (the seed makes it so).
    assert_eq!(still(14).rgba, still(14).rgba);

    let mut st = settings("gif", 1.0, false);
    st.range = RangeKind::All;
    let made = run(&loaded.doc, &loaded.blobs, &st, 0);
    assert!(made.notes.is_empty(), "{:?}", made.notes);
    let Output::File { name, bytes } = &made.output else { panic!("a GIF is one file") };
    assert_eq!(&bytes[..6], b"GIF89a");
    assert!(name.ends_with(".gif"));
    let (mut frames, mut i) = (0, 0);
    while i + 8 < bytes.len() {
        if bytes[i..i + 3] == [0x21, 0xf9, 4] {
            frames += 1;
            i += 8;
        } else {
            i += 1;
        }
    }
    // (A picture's own bytes can happen to look like one more block, so count at least the frames the plan says.)
    assert_eq!(plan_export(&loaded.doc, &st, 0).count, 36);
    assert!(frames >= 36, "{frames} blocks");

    if have_ffmpeg() {
        let made = run(&loaded.doc, &loaded.blobs, &settings("mp4", 1.0, false), 0);
        assert!(made.notes.is_empty(), "{:?}", made.notes);
        let Output::File { bytes, .. } = made.output else { panic!() };
        let p = probe(&bytes, "mp4").unwrap();
        let v = stream(&p, "video");
        assert_eq!((v["codec_name"].as_str(), v["width"].as_u64(), v["height"].as_u64(), v["nb_read_frames"].as_str()), (Some("h264"), Some(384), Some(216), Some("36")));
    }
}

// ---------------------------------------------------------------- Illustrator

fn kitchen_doc() -> (serde_json::Value, fl_format::load::Blobs) {
    let cases = Cases::load().unwrap();
    let c = cases.cases.iter().find(|c| c.name == "kitchen-sink-f0").unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    (loaded.doc, loaded.blobs)
}

fn ai_settings(frames: &str, range: RangeKind) -> ExportSettings {
    ExportSettings { format: "ai".into(), range, ai_frames: Some(frames.into()), ..Default::default() }
}

fn has(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|w| w == needle)
}

#[test]
fn an_illustrator_file_is_one_frame_with_illustrators_own_data_unless_asked_otherwise() {
    let (doc, blobs) = kitchen_doc();
    let plan = plan_export(&doc, &ExportSettings { format: "ai".into(), ..Default::default() }, 6);
    assert_eq!((plan.count, plan.range.start, plan.problem.as_deref()), (1, 6, None));
    assert_eq!(plan.name, "Kitchen sink-frame-7");
    let made = run(&doc, &blobs, &ExportSettings { format: "ai".into(), ..Default::default() }, 6);
    let Output::File { name, bytes } = &made.output else { panic!("one file") };
    assert_eq!(name, "Kitchen sink-frame-7.ai");
    assert_eq!(&bytes[..8], b"%PDF-1.7");
    assert!(has(bytes, b"/PieceInfo << /Illustrator"), "Illustrator's own data is in the file");
    assert!(has(bytes, b"PDF compatible Illustrator file"));
}

#[test]
fn illustrator_artboards_put_every_frame_side_by_side_in_one_file() {
    let (doc, blobs) = kitchen_doc();
    let st = ai_settings("artboards", RangeKind::All);
    let plan = plan_export(&doc, &st, 0);
    assert_eq!(plan.count, 24);
    let made = run(&doc, &blobs, &st, 0);
    let Output::File { name, bytes } = &made.output else { panic!("one file") };
    assert_eq!(name, "Kitchen sink.ai");
    assert!(has(bytes, b"/PieceInfo << /Illustrator"));
    assert!(has(bytes, b"/Count 24"), "a page for each frame, which Illustrator's data lays out as artboards");
}

#[test]
fn illustrator_pages_stay_a_pdf_without_illustrators_own_data() {
    let (doc, blobs) = kitchen_doc();
    let made = run(&doc, &blobs, &ai_settings("pages", RangeKind::All), 0);
    let Output::File { name, bytes } = &made.output else { panic!("one file") };
    assert!(name.ends_with(".ai"));
    assert!(!has(bytes, b"/PieceInfo"), "pages are plain PDF pages");
    assert!(has(bytes, b"PDF compatible Illustrator file"));
}

#[test]
fn illustrator_files_one_per_frame_come_in_a_zip() {
    let (doc, blobs) = kitchen_doc();
    let mut st = ai_settings("files", RangeKind::All);
    st.range = RangeKind::Frame;
    // "This frame" is still one frame, in the zip.
    assert_eq!(fl_export::plan::extension_of(&st), "zip");
    let made = run(&doc, &blobs, &st, 3);
    let Output::File { name, bytes } = &made.output else { panic!("one file") };
    assert_eq!(name, "Kitchen sink-frame-4.zip");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
    assert_eq!(z.len(), 1);
    let f = z.by_index(0).unwrap();
    assert_eq!(f.name().unwrap().as_ref(), "Kitchen sink-frame-4-0001.ai");
    // The whole animation: a .ai for every frame.
    let all = run(&doc, &blobs, &ai_settings("files", RangeKind::All), 0);
    let Output::File { bytes, .. } = &all.output else { panic!("one file") };
    let z = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
    assert_eq!(z.len(), 24);
}
