//! ProRes (`src/export/prores.ts`, `src/main/video.ts`): the FFmpeg arguments are today's, and the file FFmpeg writes reads back as ProRes 4444
//! with the size and frame count the plan said, with the see-through background kept when asked. Needs FFmpeg with `prores_ks` (and `ffprobe`);
//! says so and passes when this computer has neither.

use fl_export::plan::plan_export;
use fl_export::run::{run_export, Output, RunCtx};
use fl_export::settings::{ExportSettings, RangeKind};
use fl_export::video::{ffmpeg, prores_args, prores_support};
use serde_json::Value;
use std::process::Command;
use std::sync::atomic::AtomicBool;

fn golden() -> Value {
    serde_json::from_slice(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../goldens/export/prores.json")).unwrap()).unwrap()
}

#[test]
fn the_ffmpeg_arguments_are_todays() {
    for c in golden()["cases"].as_array().unwrap() {
        let ours = prores_args(c["width"].as_u64().unwrap() as u32, c["height"].as_u64().unwrap() as u32, c["fps"].as_f64().unwrap(), c["alpha"].as_bool().unwrap(), c["out"].as_str().unwrap());
        let want: Vec<String> = c["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect();
        assert_eq!(ours, want, "{}", c["out"]);
    }
}

fn probe(file: &std::path::Path) -> Value {
    let out = Command::new("ffprobe").args(["-v", "error", "-count_frames", "-select_streams", "v:0", "-show_entries", "stream=codec_name,profile,width,height,pix_fmt,nb_read_frames,r_frame_rate,codec_tag_string", "-of", "json"]).arg(file).output().expect("ffprobe");
    assert!(out.status.success(), "ffprobe: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice::<Value>(&out.stdout).unwrap()["streams"][0].clone()
}

/// The first picture of the file as straight RGBA, decoded by FFmpeg.
fn first_picture(file: &std::path::Path) -> Vec<u8> {
    let out = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(file).args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-"]).output().expect("ffmpeg");
    assert!(out.status.success());
    out.stdout
}

fn run(doc: &Value, blobs: &fl_format::load::Blobs, st: &ExportSettings) -> Vec<u8> {
    let cancel = AtomicBool::new(false);
    let progress = |_p: fl_export::run::Progress| {};
    let made = run_export(&RunCtx { doc, blobs, settings: st, current_frame: 0, cancel: &cancel, progress: &progress, threads: 0 }).unwrap_or_else(|e| panic!("{e:?}"));
    let Output::File { name, bytes } = made.output else { panic!("ProRes is one file") };
    assert!(name.ends_with(".mov"), "{name}");
    bytes
}

fn load(name: &str) -> fl_format::load::Loaded {
    fl_format::load::load_file(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../goldens/render/docs/").to_string() + name + ".frameling").unwrap()).unwrap()
}

#[test]
fn the_file_reads_back_as_prores_with_the_right_size_frames_and_see_through() {
    if ffmpeg().is_none() || prores_support().is_err() || Command::new("ffprobe").arg("-version").output().is_err() {
        println!("no FFmpeg with ProRes here: skipped");
        return;
    }
    let loaded = load("tween-classic");
    // FFmpeg's decoder says 12 bits for ProRes 4444 whatever it was written from (10 bit here, as today's).
    for (transparent, pix) in [(true, "yuva444p12le"), (false, "yuv444p12le")] {
        let st = ExportSettings { format: "prores".into(), range: RangeKind::All, transparent, ..Default::default() };
        let plan = plan_export(&loaded.doc, &st, 0);
        assert!(plan.problem.is_none(), "{:?}", plan.problem);
        assert!(plan.count > 1);
        let bytes = run(&loaded.doc, &loaded.blobs, &st);
        let file = std::env::temp_dir().join(format!("prores-test-{}-{transparent}.mov", std::process::id()));
        std::fs::write(&file, &bytes).unwrap();
        let s = probe(&file);
        let picture = first_picture(&file);
        let _ = std::fs::remove_file(&file);
        assert_eq!(s["codec_name"], "prores", "{s}");
        assert_eq!(s["profile"], "4444", "{s}");
        assert_eq!(s["codec_tag_string"], "ap4h", "{s}");
        assert_eq!(s["pix_fmt"], pix, "{s}");
        assert_eq!((s["width"].as_u64().unwrap() as u32, s["height"].as_u64().unwrap() as u32), (plan.width, plan.height), "{s}");
        assert_eq!(s["nb_read_frames"].as_str().unwrap().parse::<usize>().unwrap(), plan.count, "{s}");
        let fps = s["r_frame_rate"].as_str().unwrap();
        assert_eq!(fps, format!("{}/1", loaded.doc["fps"].as_f64().unwrap_or(12.0) as i64), "{s}");
        // The see-through background: some pictures' pixels are clear, and without it none are.
        let alphas: Vec<u8> = picture.chunks_exact(4).map(|p| p[3]).collect();
        let clear = alphas.iter().filter(|a| **a < 8).count();
        let solid = alphas.iter().filter(|a| **a > 247).count();
        if transparent {
            assert!(clear > 0 && solid > 0, "a see-through ProRes keeps both clear ({clear}) and solid ({solid}) pixels");
        } else {
            assert_eq!(clear, 0, "a ProRes with a page has no clear pixels");
        }
    }
}

#[test]
fn a_picture_that_is_not_animated_is_told_so_before_anything_is_made() {
    let loaded = load("fill-shape");
    let st = ExportSettings { format: "prores".into(), range: RangeKind::Frame, ..Default::default() };
    let plan = plan_export(&loaded.doc, &st, 0);
    assert!(plan.problem.unwrap().contains("A video needs at least two frames"));
}
