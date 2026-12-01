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
