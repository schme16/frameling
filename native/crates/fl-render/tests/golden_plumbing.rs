//! Proves the plumbing the renderer will be tested through, before there is a renderer: every golden in native/goldens/render loads
//! with the size its document says, and the comparison helper measures and reports as it should. Regenerate the goldens with
//! `NATIVE_GOLDENS=1 npx vitest run test/native/render.gen.test.ts` (after `npm run build`).

use fl_render::golden::*;
use std::collections::HashSet;

#[test]
fn every_golden_loads_with_its_documents_size() {
    let cases = Cases::load().unwrap();
    assert_eq!(cases.alpha, "straight");
    assert!(cases.cases.len() >= 100, "only {} cases", cases.cases.len());
    let mut names = HashSet::new();
    let mut problems = Vec::new();
    for c in &cases.cases {
        assert!(names.insert(c.name.clone()), "two cases are called {}", c.name);
        assert!(c.phase == 3 || c.phase == 8, "{}: phase {}", c.name, c.phase);
        assert!(c.tolerance.max_share >= 0.0 && c.tolerance.max_share <= 1.0, "{}: share", c.name);
        let golden = match c.golden() {
            Ok(g) => g,
            Err(e) => {
                problems.push(format!("{e:#}"));
                continue;
            }
        };
        if (golden.width, golden.height) != (c.width, c.height) {
            problems.push(format!("{}: png is {}x{}, cases.json says {}x{}", c.name, golden.width, golden.height, c.width, c.height));
        }
        if golden.fnv() != c.rgba_fnv {
            problems.push(format!("{}: pixels changed since cases.json was written ({} vs {})", c.name, golden.fnv(), c.rgba_fnv));
        }
        assert!(golden.width <= 384 && golden.height <= 384, "{}: {}x{} is bigger than a small golden should be", c.name, golden.width, golden.height);
        match c.load_doc(&cases) {
            Ok(loaded) => {
                let want = c.expected_size(&loaded.doc);
                if want != (golden.width, golden.height) {
                    problems.push(format!("{}: document {}x{} at scale {} should be {}x{}, golden is {}x{}", c.name, loaded.doc["width"], loaded.doc["height"], c.scale, want.0, want.1, golden.width, golden.height));
                }
                let length = loaded.doc["length"].as_u64().unwrap_or(1) as u32;
                if c.frame >= length {
                    problems.push(format!("{}: frame {} is past the document's {} frames", c.name, c.frame, length));
                }
            }
            Err(e) => problems.push(format!("{e:#}")),
        }
    }
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.join("\n"));
    // Every PNG in the folder belongs to a case, and every document to a case.
    let known: HashSet<String> = cases.cases.iter().map(|c| c.png.clone()).collect();
    for entry in std::fs::read_dir(golden_dir()).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().to_string();
        if name.ends_with(".png") {
            assert!(known.contains(&name), "{name} belongs to no case");
        }
    }
    let used: HashSet<&String> = cases.cases.iter().map(|c| &c.doc).collect();
    for k in cases.docs.keys() {
        assert!(used.contains(k), "document {k} is drawn by no case");
    }
}

#[test]
fn the_cases_cover_what_the_plan_asks_for() {
    let cases = Cases::load().unwrap();
    for g in ["fills", "strokes", "linestyles", "trims", "tips", "gradients", "layers", "blends", "folders", "pixels", "tilemaps", "symbols", "tweens", "camera", "repeats", "background", "scale", "kitchen-sink"] {
        assert!(cases.cases.iter().any(|c| c.group == g), "no case in group {g}");
    }
    // Every blend mode the format allows (src/core/format.ts BlendMode).
    for m in ["normal", "multiply", "screen", "overlay", "darken", "lighten", "color-dodge", "color-burn", "hard-light", "soft-light", "difference", "exclusion", "hue", "saturation", "color", "luminosity", "add", "linear-dodge", "subtract", "divide"] {
        assert!(cases.case(&format!("blend-{m}")).is_some(), "no case for blend {m}");
    }
    assert!(cases.cases.iter().any(|c| c.scale == 2.0) && cases.cases.iter().any(|c| c.scale == 1.0));
    assert!(!cases.skipped.is_empty());
}

fn solid(w: u32, h: u32, p: [u8; 4]) -> Image {
    Image::new(w, h, (0..w * h).flat_map(|_| p).collect()).unwrap()
}

const TOL: Tolerance = Tolerance { max_channel: 4, max_share: 0.05 };

#[test]
fn a_golden_compared_with_itself_is_exact() {
    let cases = Cases::load().unwrap();
    for c in cases.cases.iter().step_by(7) {
        let g = c.golden().unwrap();
        let r = compare(&g, &g.clone(), &c.tolerance).unwrap();
        assert_eq!((r.max_diff, r.differing, r.beyond), (0, 0, 0), "{}", c.name);
        assert_eq!(r.mean_diff, 0.0);
        assert!(r.passes(&c.tolerance));
    }
}

#[test]
fn the_report_measures_how_far_apart_two_pictures_are() {
    let a = solid(10, 10, [100, 100, 100, 255]);
    let mut b = a.clone();
    // 4 pixels off by 3 (inside the tolerance), 2 pixels off by 40 (beyond it).
    for i in 0..4 {
        b.rgba[i * 4] = 103;
    }
    for i in 4..6 {
        b.rgba[i * 4 + 1] = 140;
    }
    let r = compare(&a, &b, &TOL).unwrap();
    assert_eq!((r.differing, r.beyond, r.max_diff), (6, 2, 40));
    assert!((r.mean_diff - (4.0 * 3.0 + 2.0 * 40.0) / 100.0).abs() < 1e-9, "{}", r.mean_diff);
    assert!((r.share_beyond - 0.02).abs() < 1e-9 && (r.share_differing - 0.06).abs() < 1e-9);
    assert!(r.passes(&TOL));
    // The same difference fails a case that allows none beyond.
    assert!(!r.passes(&Tolerance { max_channel: 4, max_share: 0.01 }));
    assert!(r.line().contains("mean 0.920") && r.line().contains("max 40"), "{}", r.line());
}

#[test]
fn colour_that_is_not_visible_does_not_count() {
    // The same nothing, with different leftover colour in the straight picture.
    let a = solid(4, 4, [0, 0, 0, 0]);
    let b = solid(4, 4, [200, 10, 90, 0]);
    assert_eq!(compare(&a, &b, &TOL).unwrap().max_diff, 0);
    // But alpha is compared as it is.
    let c = solid(4, 4, [0, 0, 0, 30]);
    assert_eq!(compare(&a, &c, &TOL).unwrap().max_diff, 30);
    // Hardly visible pixels: colours far apart in the straight form, one step apart premultiplied.
    let d = solid(4, 4, [255, 0, 0, 2]);
    let e = solid(4, 4, [0, 255, 0, 2]);
    assert_eq!(compare(&d, &e, &TOL).unwrap().max_diff, 2);
}

#[test]
fn premultiplied_pictures_convert_to_straight() {
    let im = Image::from_premultiplied(3, 1, vec![0, 0, 0, 0, 64, 0, 0, 128, 200, 100, 50, 255]).unwrap();
    assert_eq!(im.rgba, vec![0, 0, 0, 0, 128, 0, 0, 128, 200, 100, 50, 255]);
}

#[test]
fn a_size_mismatch_is_an_error_and_a_miss_writes_the_three_up_picture() {
    assert!(compare(&solid(4, 4, [0; 4]), &solid(4, 5, [0; 4]), &TOL).is_err());
    let golden = solid(12, 8, [10, 200, 30, 255]);
    let mut got = golden.clone();
    for p in got.rgba.chunks_exact_mut(4).take(24) {
        p[0] = 250;
    }
    let case = "__selftest";
    let path = diff_dir().join(format!("{case}.png"));
    let _ = std::fs::remove_file(&path);
    // Passing writes nothing.
    assert!(check(case, &golden, &golden, &TOL).is_ok());
    assert!(!path.exists());
    let (report, message) = check(case, &golden, &got, &TOL).unwrap_err();
    assert_eq!(report.beyond, 24);
    assert!(message.contains(case) && message.contains("render-diffs"), "{message}");
    let pic = Image::read_png(&path).unwrap();
    assert_eq!((pic.width, pic.height), (36, 8));
    // Left third the golden, middle the picture, right the difference (red where beyond the tolerance).
    assert_eq!(&pic.rgba[..4], &golden.rgba[..4]);
    assert_eq!(&pic.rgba[12 * 4..12 * 4 + 4], &[250, 200, 30, 255]);
    assert_eq!(&pic.rgba[24 * 4..24 * 4 + 4], &[230, 30, 30, 255]);
    let last = (7 * 36 + 35) * 4;
    assert_eq!(&pic.rgba[last..last + 4], &[255, 255, 255, 255]);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn png_round_trip_keeps_straight_alpha() {
    let im = Image::new(2, 2, vec![0, 0, 0, 0, 255, 0, 0, 10, 12, 34, 56, 128, 255, 255, 255, 255]).unwrap();
    let path = std::env::temp_dir().join(format!("fl-render-roundtrip-{}.png", std::process::id()));
    im.write_png(&path).unwrap();
    assert_eq!(Image::read_png(&path).unwrap(), im);
    std::fs::remove_file(path).unwrap();
}
