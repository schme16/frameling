//! Holds the native header to today's: every part's width, the width the header needs at every level, and the level it settles on,
//! against what the Electron app measured at a run of panel widths (`native/goldens/timeline/header-widths.json.gz`, written by
//! `scripts/native/header-widths.cjs`) over the kitchen sink on frame 7.

use super::header::{level_at, plan_widths};
use super::header_fold::{LEVELS, WORD_STEPS};
use super::style::Env;
use super::testutil::{doc, gunzip};
use crate::app::shell::icons::Icons;
use crate::app::shell::theme::{Look, Mode, Palette, Themes};
use crate::app::shell::{data, fonts};
use fl_doc::store::{LightTable, Store, UiPatch};
use serde_json::{json, Value};

/// Within a pixel of what the page measured (a font's rounding, never a missing 4 px margin).
const TOL: f32 = 1.0;

fn golden() -> Value {
    gunzip(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/timeline/header-widths.json.gz"))
}

/// What the page calls a child of the header, in the words the native plan uses.
fn page_name(c: &Value) -> String {
    let cls = c["cls"].as_str().unwrap_or("");
    let step = c["step"].as_str();
    if let Some(n) = c["sep"].as_str() {
        return format!("sep{n}");
    }
    if cls.contains("tl-grow") {
        return "grow".into();
    }
    if cls.contains("tl-overflow") {
        return "more".into();
    }
    if cls.contains("tl-counter") {
        return "counter".into();
    }
    if cls.contains("tl-fps") {
        return "fps".into();
    }
    if cls.contains("tl-lighttable") {
        return "light".into();
    }
    if cls.contains("tl-range") {
        return "range".into();
    }
    if cls.contains("tl-zoom") {
        return "zoom".into();
    }
    match step {
        Some(s) => s.to_string(),
        None if cls.contains("tl-group") => "playback".into(),
        None => panic!("a header child nobody named: {c}"),
    }
}

/// A level from what the page says it folded and dropped.
fn level_of(actual: &Value) -> i32 {
    let words = actual["bare"].as_str().unwrap().split_whitespace().count() as i32;
    let folded = actual["folded"].as_str().unwrap().split_whitespace().count() as i32;
    if folded > 0 { WORD_STEPS.len() as i32 + folded } else { words }
}

fn rig_store(state: &str, golden: &Value) -> Store {
    let mut d = doc("kitchen-sink");
    assert_eq!(d["length"].as_f64(), golden["length"].as_f64(), "the same document as the page measured");
    if state.contains("play range") {
        d["inOut"] = json!({"start": 2, "end": 9});
    }
    // The layer the page had picked, found by its name.
    let layer = golden["activeLayer"].as_str().and_then(|n| fl_doc::jv::list(&d, "layers").iter().find(|l| fl_doc::jv::s(l, "name") == Some(n)).and_then(|l| fl_doc::jv::s(l, "id")).map(String::from));
    let mut store = Store::new(d);
    store.set_ui(UiPatch { frame: Some(6.0), active_layer_id: Some(layer), ..Default::default() });
    if state.contains("light table") {
        store.set_ui_with(|u| u.light_table = Some(LightTable { frame: 0.0, layer_id: None, opacity: 0.4 }));
    }
    store
}

#[test]
fn the_header_is_as_wide_as_todays_at_every_width() {
    let g = golden();
    let ctx = egui::Context::default();
    fonts::install(&ctx);
    let themes = Themes::from_json(&serde_json::from_str(data::THEMES).unwrap());
    let pal = Palette::from_theme(themes.pick(Mode::Dark, "midnight-sketchbook"));
    let mut icons = Icons::from_json(&serde_json::from_str(data::ICONS).unwrap());
    let mut requests = Vec::new();
    let mut fails: Vec<String> = Vec::new();
    let mut checked = 0;
    // The fonts take effect on the second frame.
    for frame in 0..2 {
        let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 200.0))), ..Default::default() };
        input.time = Some(frame as f64 * 0.016);
        let mut out = ctx.run_ui(input, |ui| {
            let env = Env { pal: &pal, look: Look::Cosy, icons: &mut icons, requests: &mut requests };
            if frame == 0 {
                return;
            }
            let p = ui.painter().clone();
            for state in g["states"].as_array().unwrap() {
                let name = state["name"].as_str().unwrap();
                let store = rig_store(name, &g);
                let mut prev: Option<i32> = None;
                for w in state["widths"].as_array().unwrap() {
                    let width = w["width"].as_f64().unwrap() as f32;
                    // The page's level, found the way it found it: from where it was before.
                    let want = level_of(&w["actual"]);
                    if let Some(start) = prev {
                        let got = level_at(&env, &p, &store, start, width, false);
                        checked += 1;
                        if got != want {
                            fails.push(format!("{name} @ {width}: settles on level {got}, the page on {want} (from {start})"));
                        }
                    }
                    prev = Some(want);
                    // What every level needs, and every part's width at it.
                    for lv in w["needed"].as_array().unwrap() {
                        let level = lv["level"].as_i64().unwrap() as i32;
                        if level > LEVELS {
                            continue;
                        }
                        let (parts, needed) = plan_widths(&env, &p, &store, level, width, false);
                        checked += 1;
                        let want_needed = lv["needed"].as_f64().unwrap() as f32;
                        if (needed - want_needed).abs() > TOL {
                            fails.push(format!("{name} @ {width} level {level}: needs {needed:.2}, the page {want_needed:.2}"));
                        }
                        let page: Vec<(String, f32)> = lv["children"].as_array().unwrap().iter().map(|c| (page_name(c), c["w"].as_f64().unwrap() as f32)).collect();
                        let names = |v: &[(String, f32)]| v.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
                        if names(&parts) != names(&page) {
                            fails.push(format!("{name} @ {width} level {level}: parts {:?}, the page {:?}", names(&parts), names(&page)));
                            continue;
                        }
                        for ((n, got), (_, want)) in parts.iter().zip(&page) {
                            if n != "grow" && (got - want).abs() > TOL {
                                fails.push(format!("{name} @ {width} level {level}: {n} is {got:.2} wide, the page's {want:.2}"));
                            }
                        }
                    }
                }
            }
        });
        out.textures_delta.clear();
    }
    assert!(checked > 500, "the golden was read ({checked} checks)");
    assert!(fails.is_empty(), "{} of {checked} checks differ:\n{}", fails.len(), fails.iter().take(60).cloned().collect::<Vec<_>>().join("\n"));
}
