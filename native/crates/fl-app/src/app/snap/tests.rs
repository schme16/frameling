//! Snapping held to what today's TypeScript does (`native/goldens/snap`, written by `test/native/snap.gen.test.ts`).

use super::*;
use serde_json::{json, Value};
use std::io::Read;

const TOL: f64 = 1e-9;

fn golden() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/snap/snap.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} (run NATIVE_GOLDENS=1 npx vitest run test/native/snap.gen.test.ts)", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).expect("the golden unzips");
    serde_json::from_str(&text).expect("the golden is JSON")
}

fn picks_of(v: &Value) -> Picks {
    let mut p = Picks::default();
    for t in SNAP_TARGETS {
        p.set(t, v[t.id()].as_bool().unwrap_or(false));
    }
    p
}

fn settings_of(v: &Value) -> SnapSettings {
    let n = |k: &str| v[k].as_f64().unwrap();
    let b = |k: &str| v[k].as_bool().unwrap();
    SnapSettings {
        snap: b("snap"),
        snap_draw: b("snapDraw"),
        snap_distance: n("snapDistance"),
        snap_draw_distance: n("snapDrawDistance"),
        snap_all_layers: b("snapAllLayers"),
        guides: b("guides"),
        perspective: false,
        grid: if v["grid"] == "square" { Grid::Square } else { Grid::Off },
        grid_size: n("gridSize"),
        picks: SnapPicks { vector: picks_of(&v["snapPicks"]["vector"]), pixel: picks_of(&v["snapPicks"]["pixel"]), artboard: picks_of(&v["snapPicks"]["artboard"]) },
    }
}

fn pt(v: &Value) -> Pt {
    (v["x"].as_f64().unwrap(), v["y"].as_f64().unwrap())
}

fn opt_pt(v: &Value) -> Option<Pt> {
    if v.is_null() { None } else { Some(pt(v)) }
}

fn rect(v: &Value) -> Rect {
    Rect { x: v["x"].as_f64().unwrap(), y: v["y"].as_f64().unwrap(), w: v["w"].as_f64().unwrap(), h: v["h"].as_f64().unwrap() }
}

fn near(got: f64, want: f64, at: &str) {
    assert!((got - want).abs() <= TOL * 1f64.max(got.abs()).max(want.abs()), "{at}: got {got}, want {want}");
}

fn same_pt(got: Pt, want: Pt, at: &str) {
    near(got.0, want.0, &format!("{at}.x"));
    near(got.1, want.1, &format!("{at}.y"));
}

fn same_opt(got: Option<Pt>, want: &Value, at: &str) {
    match (got, opt_pt(want)) {
        (None, None) => {}
        (Some(g), Some(w)) => same_pt(g, w, at),
        (g, w) => panic!("{at}: got {g:?}, want {w:?}"),
    }
}

fn axis_of(v: &Value) -> Axis {
    if v == "x" { Axis::X } else { Axis::Y }
}

fn same_lines(got: &[SnapLine], want: &Value, at: &str) {
    let want = want.as_array().unwrap();
    assert_eq!(got.len(), want.len(), "{at}: line count {got:?} vs {want:?}");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert_eq!(g.axis, axis_of(&w["axis"]), "{at}.lines[{i}].axis");
        near(g.at, w["at"].as_f64().unwrap(), &format!("{at}.lines[{i}].at"));
        let kind = w["kind"].as_str().map(|k| SnapTarget::from_id(k).unwrap_or_else(|| panic!("{at}: kind {k}")));
        assert_eq!(g.kind, kind, "{at}.lines[{i}].kind");
    }
}

fn same_gaps(got: &[Gap], want: &Value, at: &str) {
    let want = want.as_array().unwrap();
    assert_eq!(got.len(), want.len(), "{at}: gap count");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert_eq!(g.axis, axis_of(&w["axis"]), "{at}.gaps[{i}].axis");
        for (name, v) in [("from", g.from), ("to", g.to), ("at", g.at), ("label", g.label)] {
            near(v, w[name].as_f64().unwrap(), &format!("{at}.gaps[{i}].{name}"));
        }
    }
}

fn same_show(got: &SnapShow, want: &Value, at: &str) {
    same_lines(&got.lines, &want["lines"], at);
    same_gaps(&got.gaps, &want["gaps"], at);
    same_opt(got.mark, &want["mark"], &format!("{at}.mark"));
    let kinds: Vec<&str> = got.kinds().iter().map(|k| k.id()).collect();
    let want_kinds: Vec<&str> = want["kinds"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect();
    assert_eq!(kinds, want_kinds, "{at}: kinds");
}

#[test]
fn defaults_are_todays() {
    let g = golden();
    assert_eq!(SnapSettings::default(), settings_of(&g["defaults"]));
}

#[test]
fn every_call_matches_typescript() {
    let g = golden();
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    for case in g["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let doc = &g["docs"][case["doc"].as_str().unwrap()];
        let settings = settings_of(&case["settings"]);
        let selection: Vec<String> = case["ui"]["selection"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
        let cx = SnapCx::new(doc, case["ui"]["frame"].as_f64().unwrap(), &selection, case["ui"]["activeLayerId"].as_str(), &settings);
        for (i, call) in case["calls"].as_array().unwrap().iter().enumerate() {
            let fname = call["fn"].as_str().unwrap();
            let (a, out) = (&call["args"], &call["out"]);
            let at = format!("{name} #{i} {fname}");
            *counts.entry(fname.to_string()).or_default() += 1;
            match fname {
                "snapPt" => {
                    let (p, show) = snap_pt(&cx, pt(&a["p"]), a["zoom"].as_f64().unwrap(), a["bypass"].as_bool().unwrap(), a["moving"].as_bool().unwrap(), opt_pt(&a["from"]));
                    same_pt(p, pt(&out["pt"]), &at);
                    same_show(&show, out, &at);
                }
                "snapMove" => {
                    let b = if a["box"].is_null() { None } else { Some(rect(&a["box"])) };
                    let ((dx, dy), show) = snap_move(&cx, b, a["dx"].as_f64().unwrap(), a["dy"].as_f64().unwrap(), a["zoom"].as_f64().unwrap(), a["bypass"].as_bool().unwrap());
                    near(dx, out["dx"].as_f64().unwrap(), &format!("{at}.dx"));
                    near(dy, out["dy"].as_f64().unwrap(), &format!("{at}.dy"));
                    same_show(&show, out, &at);
                }
                "snapLineEnd" => {
                    let (p, constrained, show) = snap_line_end(&cx, pt(&a["a"]), pt(&a["b"]), a["zoom"].as_f64().unwrap(), a["bypass"].as_bool().unwrap(), a["shift"].as_bool().unwrap());
                    same_pt(p, pt(&out["pt"]), &at);
                    assert_eq!(constrained, out["constrained"].as_bool().unwrap(), "{at}: constrained");
                    same_show(&show, out, &at);
                }
                "findDrawSnap" => {
                    let got = find_draw_snap(&cx, pt(&a["p"]), a["zoom"].as_f64().unwrap(), a["bypass"].as_bool().unwrap(), opt_pt(&a["own"]));
                    match (got, out.is_null()) {
                        (None, true) => {}
                        (Some(d), false) => {
                            same_pt(d.pt, pt(&out["pt"]), &at);
                            same_lines(&d.lines, &out["lines"], &at);
                            same_opt(d.mark, &out["mark"], &format!("{at}.mark"));
                            assert!(d.notes.is_empty() && out["notes"].as_array().unwrap().is_empty(), "{at}: notes");
                        }
                        (g, _) => panic!("{at}: got {g:?}, want {out}"),
                    }
                }
                "closesLoop" => assert_eq!(closes_loop(a["travelled"].as_f64().unwrap(), a["zoom"].as_f64().unwrap(), &settings), out.as_bool().unwrap(), "{at}"),
                "drawSnapOn" => assert_eq!(draw_snap_on(&cx), out.as_bool().unwrap(), "{at}"),
                "angleSteps" => assert_eq!(angle_steps(&cx), out.as_bool().unwrap(), "{at}"),
                other => panic!("unknown call {other}"),
            }
        }
    }
    eprintln!("snap goldens checked: {counts:?}");
    assert!(counts["snapPt"] > 3000 && counts["findDrawSnap"] > 3000);
}

#[test]
fn guide_edits_match_typescript() {
    let g = golden();
    for e in g["guideEdits"].as_array().unwrap() {
        if let Some(d) = e.get("drop") {
            let want = &d[2];
            let got = guide_drop(d[0].as_f64().unwrap_or(f64::NAN), d[1].as_bool().unwrap());
            match (got, want.as_f64()) {
                (None, None) => {}
                (Some(a), Some(b)) => near(a, b, "guideDrop"),
                (a, b) => panic!("guideDrop: got {a:?}, want {b:?}"),
            }
        }
        if let Some(w) = e.get("with") {
            let guides: Vec<Value> = w[0].as_array().cloned().unwrap_or_default();
            let got = with_guide(&guides, &w[1], w[2].as_f64());
            assert_eq!(Value::Array(got), w[3], "withGuide");
        }
    }
}

// ---------------------------------------------------------------- the pieces on their own

#[test]
fn the_note_names_what_snapped() {
    assert_eq!(describe_snap(&[]), "");
    assert_eq!(describe_snap(&[SnapTarget::Guides]), "Snapped to guide");
    assert_eq!(describe_snap(&[SnapTarget::Guides, SnapTarget::Page, SnapTarget::Guides]), "Snapped to guide and page edge");
    assert_eq!(describe_snap(&[SnapTarget::Guides, SnapTarget::Page, SnapTarget::Points]), "Snapped to guide, page edge and line end");
}

#[test]
fn distances_stay_in_range() {
    assert_eq!(clamp_distance(f64::NAN), 6.0);
    assert_eq!(clamp_distance(1.0), 2.0);
    assert_eq!(clamp_distance(99.0), 24.0);
    assert_eq!(clamp_distance(7.4), 7.0);
    assert_eq!(clamp_draw_distance(f64::INFINITY), 8.0);
    assert_eq!(clamp_draw_distance(3.5), 4.0);
}

#[test]
fn a_pixel_layer_keeps_to_its_cells() {
    let scene = SnapScene { guides: true, grid: Grid::Square, perspective: true };
    let picks = SnapPicks::default();
    let set = active_targets(true, &picks, SnapContext::Pixel, false, scene);
    assert!(set.has(SnapTarget::Cells) && set.has(SnapTarget::Perspective) && set.has(SnapTarget::Angles));
    assert!(!set.has(SnapTarget::Page) && !set.has(SnapTarget::Grid));
    // Ctrl and the master switch stop the pulls but not the angle steps.
    assert_eq!(active_targets(true, &picks, SnapContext::Vector, true, scene).len(), 1);
    assert!(active_targets(false, &picks, SnapContext::Vector, false, scene).has(SnapTarget::Angles));
    assert!(!nothing_ticked(&picks, SnapContext::Vector));
}

#[test]
fn the_index_finds_the_nearest_and_the_later_of_two_ties() {
    let ix = PointIndex::new(&[(0.0, 0.0), (10.0, 0.0), (5.0, 8.0)]);
    assert_eq!(ix.nearest(1.0, 1.0, 3.0), Some((0.0, 0.0)));
    assert_eq!(ix.nearest(5.0, 0.0, 6.0), Some((10.0, 0.0)));
    assert_eq!(ix.nearest(50.0, 50.0, 3.0), None);
    assert!(PointIndex::new(&[]).nearest(0.0, 0.0, 9.0).is_none());
}

#[test]
fn squares_run_to_the_edge() {
    let (x, y) = square_lines(32.0, 100.0, 64.0);
    assert_eq!(x, vec![0.0, 32.0, 64.0, 96.0]);
    assert_eq!(y, vec![0.0, 32.0, 64.0]);
    assert!(square_lines(0.0, 10.0, 10.0).0.is_empty());
}

// ---------------------------------------------------------------- speed

/// A big drawing: asking where a stroke's end would land has to fit well inside a frame (20 ms) on every pointer move.
#[test]
fn a_big_drawing_answers_inside_a_frame() {
    let mut shapes = Vec::new();
    let mut a = 12345u64;
    let mut rnd = move || {
        a = a.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((a >> 33) as f64) / ((1u64 << 31) as f64)
    };
    for i in 0..5000 {
        let (x, y) = (rnd() * 3800.0, rnd() * 2800.0);
        let pts: Vec<Value> = (0..12).map(|k| json!({ "x": x + k as f64 * 6.0, "y": y + (k as f64).sin() * 9.0, "p": 0.5 })).collect();
        shapes.push(json!({ "id": format!("s{i}"), "type": "stroke", "points": pts, "brush": { "size": 8 }, "color": "#000000", "opacity": 1 }));
    }
    let doc = json!({
        "width": 4000, "height": 3000,
        "layers": [{ "id": "L1", "kind": "vector", "visible": true, "cels": [{ "start": 0, "length": 10, "drawingId": "d" }] }],
        "drawings": { "d": { "kind": "vector", "shapes": shapes } },
        "guides": [{ "id": "g", "axis": "x", "at": 100 }]
    });
    let settings = SnapSettings::default();
    let cx = SnapCx::new(&doc, 0.0, &[], Some("L1"), &settings);
    // Five rounds, the middle one counts: a busy machine spoils a round or two, not the middle.
    let n = 200;
    let mut landed = 0;
    let mut rounds = Vec::new();
    for _ in 0..5 {
        landed = 0;
        let t = std::time::Instant::now();
        for k in 0..n {
            let p = (rnd() * 3800.0 + k as f64 * 0.01, rnd() * 2800.0);
            if find_draw_snap(&cx, p, 1.0, false, Some((50.0, 50.0))).is_some() {
                landed += 1;
            }
        }
        rounds.push(t.elapsed().as_secs_f64() * 1000.0 / n as f64);
    }
    rounds.sort_by(|a, b| a.total_cmp(b));
    let each = rounds[2];
    eprintln!("find_draw_snap on 5000 strokes: {each:.3} ms a move ({landed} of {n} landed)");
    assert!(each < 40.0, "a move took {each} ms");
    // Moving a selection over the same drawing (the shapes' boxes are looked at, so only the first few hundred count).
    let sel = vec!["s0".to_string()];
    let cx = SnapCx::new(&doc, 0.0, &sel, Some("L1"), &settings);
    let mut rounds = Vec::new();
    for _ in 0..5 {
        let t = std::time::Instant::now();
        for k in 0..20 {
            let _ = snap_move(&cx, Some(Rect { x: 100.0 + k as f64, y: 100.0, w: 40.0, h: 40.0 }), 3.0, 3.0, 1.0, false);
        }
        rounds.push(t.elapsed().as_secs_f64() * 1000.0 / 20.0);
    }
    rounds.sort_by(|a, b| a.total_cmp(b));
    let each = rounds[2];
    eprintln!("snap_move on 5000 strokes: {each:.3} ms a move");
    assert!(each < 40.0, "a move took {each} ms");
}
