//! The video plan held to today's (`native/goldens/import/video/plan.json`), and the real reading through FFmpeg on a small video it makes.

mod common;

use common::*;
use fl_import::video::ffmpeg;
use fl_import::video::*;
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

fn want() -> Value {
    serde_json::from_str(&std::fs::read_to_string(goldens("video").join("plan.json")).unwrap()).unwrap()
}

fn facts() -> Vec<VideoFacts> {
    vec![
        VideoFacts { name: "a.mp4".into(), duration: 2.4, width: 1920, height: 1080, fps: 29.97, has_sound: true, codec: None },
        VideoFacts { name: "b.webm".into(), duration: 95.5, width: 320, height: 240, fps: 0.0, has_sound: false, codec: None },
        VideoFacts { name: "c.mov".into(), duration: 1.0, width: 4000, height: 3000, fps: 24.0, has_sound: true, codec: Some("avc".into()) },
    ]
}

fn reqs() -> Vec<VideoRequest> {
    let r = |start, end, rate, side, kind| VideoRequest { start, end, rate, side, kind };
    vec![
        r(0.0, 2.4, 12.0, 1280.0, VideoAs::Reference),
        r(1.0, 95.5, 30.0, 480.0, VideoAs::Pixel),
        r(0.0, 1.0, 60.0, 2560.0, VideoAs::Pixel),
        r(-1.0, f64::INFINITY, 0.0, f64::NAN, VideoAs::Reference),
        r(5.0, 3.0, 200.0, 10.0, VideoAs::Reference),
    ]
}

fn jnum(x: f64) -> Value {
    if x == f64::INFINITY { json!("Infinity") } else if x.is_nan() { json!("NaN") } else { fl_format::load::js::n(x) }
}

#[test]
fn the_words_and_sums_are_today_s() {
    let w = want();
    for row in w["seconds"].as_array().unwrap() {
        assert_eq!(seconds_text(row[0].as_f64().unwrap()), row[1].as_str().unwrap());
    }
    for (i, r) in reqs().iter().enumerate() {
        let c = &w["counts"][i];
        assert_eq!(json!(frame_count(r.start, r.end, r.rate)), c[0], "count {i}");
        assert_eq!(json!(frame_count_uncapped(r.start, r.end, r.rate)), c[1], "uncapped {i}");
        let times = frame_times(r.start, if r.end.is_finite() { r.end } else { 1.0 }, if r.rate > 0.0 { r.rate } else { 1.0 });
        let times: Vec<Value> = times.into_iter().take(40).map(jnum).collect();
        assert_eq!(json!(times), c[2], "times {i}");
    }
    for (i, (wd, h, s)) in [(1920, 1080, 1280.0), (320, 240, 1280.0), (4000, 3000, 160.0), (1, 1, 16.0), (0, 0, 100.0)].into_iter().enumerate() {
        let (a, b) = frame_size(wd, h, s);
        assert_eq!(json!({"width": a, "height": b}), w["sizes"][i], "size {i}");
    }
    assert_eq!(json!(landing_frames(&[0.0, 0.1, 0.5], 0.0, 12.0, 0)), w["landing"][0]);
    assert_eq!(json!(landing_frames(&[2.0, 2.5, 3.05], 2.0, 24.0, 5)), w["landing"][1]);
    for (i, (r, f)) in [(12.0, 12.0), (24.0, 12.0), (1.0, 24.0), (30.0, 12.0)].into_iter().enumerate() {
        assert_eq!(json!(last_hold(r, f)), w["holds"][i]);
    }
    for (i, (n, wd, h, a)) in [(100, 1280, 720, VideoAs::Pixel), (300, 1280, 720, VideoAs::Reference), (1000, 320, 240, VideoAs::Pixel)].into_iter().enumerate() {
        let e = estimate_bytes(n, wd, h, a);
        assert_eq!(json!([jnum(e), mb(e), size_warning(n, wd, h, a)]), w["bytes"][i], "bytes {i}");
    }
    for (i, b) in [0.0, 1.0, 1048576.0, 3.0 * 1048576.0, 1024f64.powi(3), 2.5 * 1024f64.powi(3)].into_iter().enumerate() {
        assert_eq!(json!(mb(b)), w["mbs"][i]);
    }
    let mut k = 0;
    for f in facts() {
        for r in reqs().iter().take(3) {
            let s = found_summary(&f, r);
            assert_eq!(json!({"found": s.found, "left": s.left, "notes": s.notes}), w["found"][k], "found {k}");
            k += 1;
        }
    }
    let all: Vec<VideoRequest> = reqs().into_iter().chain([VideoRequest { start: 1.5, end: 1.5, rate: 12.0, side: 1000.0, kind: VideoAs::Pixel }]).collect();
    for (i, r) in all.iter().enumerate() {
        for (j, d) in [2.4, 0.0].into_iter().enumerate() {
            let t = tidy_request(r, d);
            let got = json!({"start": jnum(t.start), "end": jnum(t.end), "rate": jnum(t.rate), "side": jnum(t.side), "as": if t.kind == VideoAs::Pixel { "pixel" } else { "reference" }});
            assert_eq!(got, w["tidy"][i][j], "tidy {i} {j}");
        }
    }
    for (i, r) in reqs().iter().take(3).enumerate() {
        let rep = video_report("clip", 7, r, (320, 180), &["l1".to_string()], &["n1".to_string()], "Added");
        assert_eq!(json!({"headline": rep.headline, "left": rep.left, "info": rep.info}), w["report"][i]);
    }
}

#[test]
fn a_real_video_is_probed_and_its_pictures_read_through_ffmpeg() {
    let Some(ff) = fl_export::video::ffmpeg() else { return };
    let dir = std::env::temp_dir().join(format!("fl-import-video-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("clip.mp4");
    // Two seconds at 10 a second: the first second red, the second blue, with a silent audio track.
    let ok = std::process::Command::new(&ff.bin)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=red:s=64x48:r=10:d=1", "-f", "lavfi", "-i", "color=c=blue:s=64x48:r=10:d=1", "-f", "lavfi", "-i", "anullsrc=r=22050:cl=mono", "-filter_complex", "[0][1]concat=n=2:v=1:a=0[v]", "-map", "[v]", "-map", "2:a", "-t", "2", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .arg(&file)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        return;
    }
    let f = ffmpeg::probe(&file).unwrap();
    assert_eq!((f.width, f.height), (64, 48));
    assert!((f.duration - 2.0).abs() < 0.2, "{}", f.duration);
    assert!(f.has_sound);
    assert!((f.fps - 10.0).abs() < 0.5, "{}", f.fps);
    let cancel = AtomicBool::new(false);
    let frames = ffmpeg::frames(&file, 0.0, 2.0, 4.0, 8, 32, 24, &cancel, |_| {}).unwrap();
    assert_eq!(frames.len(), 8);
    // The first second is red and the second is blue (within what the codec does to the colour).
    for (i, fr) in frames.iter().enumerate() {
        assert_eq!(fr.len(), 32 * 24 * 4);
        let (r, b) = (fr[12 * 32 * 4 + 16 * 4] as i32, fr[12 * 32 * 4 + 16 * 4 + 2] as i32);
        if i < 3 {
            assert!(r > 200 && b < 60, "frame {i}: {r} {b}");
        } else if i > 4 {
            assert!(b > 200 && r < 60, "frame {i}: {r} {b}");
        }
    }
    let one = ffmpeg::frame_at(&file, 1.5, 16, 12).unwrap();
    assert!(one[2] > 200);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ffmpeg::probe(&dir.join("nothing.mp4")).is_err());
}
