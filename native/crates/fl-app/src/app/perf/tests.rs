//! The settings held to what today's TypeScript does (`goldens/perf/perf.json.gz`, from `test/native/perf.gen.test.ts`).

use super::report::bytes_text;
use super::settings::*;
use serde_json::Value;
use std::io::Read;

fn golden() -> Value {
    let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/perf/perf.json.gz");
    let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut s = String::new();
    flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut s).unwrap();
    serde_json::from_str(&s).unwrap()
}

#[test]
fn saved_settings_are_repaired_as_today() {
    let g = golden();
    let rows = g["clean"].as_array().unwrap();
    assert!(rows.len() > 25);
    for r in rows {
        let raw = if r["raw"] == "__undefined" { Value::Null } else { r["raw"].clone() };
        let out = clean(&raw);
        let want = &r["out"];
        assert_eq!(out.cache_mb as u64, want["cacheMb"].as_u64().unwrap(), "{raw}");
        assert_eq!(out.quick_scrub, want["scrub"] == "quick", "{raw}");
        assert_eq!(out.fps_cap as u64, want["fpsCap"].as_u64().unwrap(), "{raw}");
        assert_eq!(out.is_default(), r["isDefault"].as_bool().unwrap(), "{raw}");
    }
}

#[test]
fn a_cache_size_means_the_same_pixels() {
    for r in golden()["pixels"].as_array().unwrap() {
        assert_eq!(cache_pixels(r["mb"].as_f64().unwrap()), r["out"].as_u64().unwrap());
    }
}

#[test]
fn a_cap_decides_when_a_frame_is_due() {
    let rows = golden()["due"].as_array().unwrap().clone();
    assert!(rows.len() > 80);
    for r in rows {
        let (now, last, cap) = (r["now"].as_f64().unwrap(), r["last"].as_f64().unwrap(), r["cap"].as_f64().unwrap());
        assert_eq!(frame_due(now, last, cap), r["out"].as_bool().unwrap(), "{r}");
    }
}

#[test]
fn a_cap_is_described_in_the_same_words() {
    for r in golden()["effects"].as_array().unwrap() {
        assert_eq!(cap_effect(r["cap"].as_f64().unwrap(), r["fps"].as_f64().unwrap()), r["out"].as_str().unwrap(), "{r}");
    }
}

#[test]
fn bytes_read_the_same() {
    for r in golden()["bytes"].as_array().unwrap() {
        assert_eq!(bytes_text(r["b"].as_f64().unwrap()), r["out"].as_str().unwrap(), "{r}");
    }
}

#[test]
fn the_saved_form_is_the_electron_one() {
    let p = PerfSettings { cache_mb: 320, quick_scrub: true, fps_cap: 24, ..Default::default() };
    assert_eq!(p.to_json(), serde_json::json!({"cacheMb": 320, "scrub": "quick", "fpsCap": 24}));
    assert_eq!(clean(&p.to_json()), p);
    assert!(PerfSettings::default().is_default());
}

#[test]
fn the_cache_scales_with_the_setting() {
    let usual = PerfSettings::default().cache_bytes();
    assert_eq!(usual, fl_render::cache::DEFAULT_BUDGET);
    assert_eq!(PerfSettings { cache_mb: 320, ..Default::default() }.cache_bytes(), usual * 2);
}

#[test]
fn the_paper_picture_size_is_one_of_two_and_only_written_when_it_is_not_the_usual() {
    assert_eq!(PerfSettings::default().grain_side, 1024);
    assert_eq!(clean(&serde_json::json!({"grainSide": 512})).grain_side, 512);
    // Anything else is the usual: a size that is not on offer, text, nothing.
    for odd in [serde_json::json!({"grainSide": 2048}), serde_json::json!({"grainSide": "big"}), serde_json::json!({})] {
        assert_eq!(clean(&odd).grain_side, 1024, "{odd}");
    }
    let small = PerfSettings { grain_side: 512, ..Default::default() };
    assert_eq!(small.to_json()["grainSide"], 512);
    assert_eq!(clean(&small.to_json()), small);
    assert!(PerfSettings::default().to_json().get("grainSide").is_none());
    assert!(!small.is_default());
}
