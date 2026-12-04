//! Text drawn through vello_cpu and held to today's pictures (native/goldens/text, made by `test/native/text.gen.test.ts`).
//! Chromium's text can't be matched bit for bit (its edge smoothing is Skia's), so the picture is held to a tolerance: no
//! pixel further than `MAX_CHANNEL` from today's except for a small share. Run with `-- --nocapture` for the numbers per case.

use std::path::PathBuf;

use fl_render::golden::{self, Image, Tolerance};
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, RenderOptions, View};
use serde_json::Value;

/// The agreed tolerance for text pictures: the biggest difference of a pixel (of 255) and the share of pixels allowed past it.
const TOLERANCE: Tolerance = Tolerance { max_channel: 160, max_share: 0.005 };

/// And the average difference over the whole picture (of 255). Latin, Cyrillic and Greek in the shipped fonts stay within 2: what is left
/// is Skia's edge smoothing and text contrast. System fonts add hinting (3.6 measured); the scripts picture has Hebrew and Arabic in a
/// different fallback font from the one Chromium picks on this machine (4.1 measured). Letters from a fallback font that has no bold
/// are thickened the way Skia does a fake bold (fallback-bold, 2.4 measured).
fn tolerance(name: &str) -> Tolerance {
    if name == "scripts" { Tolerance { max_channel: 160, max_share: 0.03 } } else { TOLERANCE }
}

fn max_mean(name: &str) -> f64 {
    match name {
        "system-fonts" => 4.5,
        "scripts" => 4.5,
        "fallback-bold" => 2.6,
        "emoji" => 3.0,
        _ => 2.0,
    }
}

/// Cases drawn with fonts this computer may not have (CI's runners have none of them): they skip, naming what's missing.
const NEEDS_FONTS: &[(&str, &[&str])] = &[
    ("system-fonts", &["Arial", "Comic Sans MS", "Courier New", "DejaVu Sans", "Georgia", "JetBrains Mono", "Liberation Serif"]),
    ("transform", &["Courier New"]),
    ("fallback-bold", &["Noto Sans CJK JP", "Noto Sans Thai", "Noto Sans Devanagari"]),
    ("emoji", &["Noto Color Emoji"]),
    ("scripts", &["Noto Sans Hebrew", "Noto Sans Arabic UI", "Noto Sans Thai", "Noto Sans Devanagari", "Noto Sans CJK JP"]),
];

fn missing_fonts(name: &str) -> Vec<&'static str> {
    NEEDS_FONTS.iter().filter(|c| c.0 == name).flat_map(|c| c.1.iter().copied()).filter(|f| !fl_text::fonts::font_is_here(f)).collect()
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/text")
}

#[test]
fn text_goldens_through_vello_cpu() {
    let index: Value = serde_json::from_slice(&std::fs::read(dir().join("cases.json")).unwrap()).unwrap();
    let mut failed = Vec::new();
    let mut table = String::new();
    let mut worst: f64 = 0.0;
    for c in index["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let missing = missing_fonts(name);
        if !missing.is_empty() {
            table += &format!("{name:<22} skipped: this computer has no {}\n", missing.join(", "));
            continue;
        }
        let file = index["docs"][c["doc"].as_str().unwrap()].as_str().unwrap();
        let loaded = fl_format::load::load_file(&std::fs::read(dir().join(file)).unwrap()).map_err(|e| format!("{e:?}")).unwrap();
        let doc = &loaded.doc;
        let (w, h) = (doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap());
        let scene = build_scene_blobs(doc, &loaded.blobs, c["frame"].as_f64().unwrap(), &RenderOptions::default(), &View::export(w, h, 1.0));
        assert!(scene.unsupported.is_empty(), "{name}: {:?}", scene.unsupported);
        let got = render_cpu(&scene, CpuOptions::default()).unwrap();
        let gold = Image::read_png(&dir().join(c["png"].as_str().unwrap())).unwrap();
        let tol = tolerance(name);
        let r = golden::compare(&gold, &got, &tol).unwrap();
        table += &format!("{name:<22} {}\n", r.line());
        // Every native picture is kept, for the side-by-sides (native/target/text-renders).
        let _ = got.write_png(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/text-renders").join(format!("{name}.png")));
        worst = worst.max(r.mean_diff);
        if !r.passes(&tol) || r.mean_diff > max_mean(name) {
            let _ = golden::diff_image(&gold, &got, &tol).write_png(&golden::diff_dir().join(format!("text-{name}.png")));
            let _ = got.write_png(&golden::diff_dir().join(format!("text-{name}-native.png")));
            failed.push(name.to_string());
        }
    }
    println!("{table}worst mean {worst:.3}");
    let _ = std::fs::write(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/text-report.txt"), &table);
    assert!(failed.is_empty(), "past the tolerance: {failed:?}");
}
