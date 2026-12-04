//! How much the panel works out again after a change, on the made-up 600 frames by 40 layers drawing (`--perf`). The check is the
//! work done (layers worked out again), not the clock, so a busy machine can't fail it. Run with
//! `cargo test -p fl-app --release timeline::perf_tests -- --nocapture` to see the times too.

use super::*;
use fl_doc::store::Store;
use fl_doc::tl::ops::{Behave, Ops};
use fl_doc::tl::edit::Clash;
use std::time::Instant;

/// Works the panel's view of the document out again and says how many layers that took (the clock is only printed).
fn worked(label: &str, panel: &mut TimelinePanel, store: &Store) -> u64 {
    let before = panel.stats.layers_worked;
    let t = Instant::now();
    panel.refresh(store);
    eprintln!("{label}: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0);
    panel.stats.layers_worked - before
}

#[test]
fn refreshing_after_one_change_is_cheap() {
    let mut store = Store::new(crate::app::canvas::perf_doc::perf_doc(600, 40));
    let mut panel = TimelinePanel::new();
    let first = worked("the first time (whole drawing)", &mut panel, &store);
    assert_eq!(first, 40, "the first time works every layer out");
    // A stroke: a shape lands in a drawing.
    let did = "d1_5".to_string();
    store.update("Draw stroke", |d| {
        if let Some(Value::Array(a)) = d.at(&fl_doc::path!["drawings", did.as_str(), "shapes"]) {
            a.push(serde_json::json!({"id": "s1", "type": "stroke", "points": [{"x": 0, "y": 0, "p": 0.5}], "color": "#000", "size": 4}));
        }
    }, Default::default());
    let stroke = worked("after a stroke", &mut panel, &store);
    // A key drag: a key moves a frame later.
    {
        let mut ops = Ops::new(&mut store, Behave::default());
        let layer = "l1";
        let cel = fl_doc::jv::list(ops.store.doc(), "layers")[1]["cels"][3]["id"].as_str().unwrap().to_string();
        let o = ops.resize_cel(layer, &cel, 3.0, Clash::Push);
        assert!(o.ok, "{:?}", o.reason);
    }
    let edit = worked("after a key edit", &mut panel, &store);
    // What was worked out bit by bit is what working it all out gives.
    let mut fresh = TimelinePanel::new();
    fresh.refresh(&store);
    assert!(format!("{:?}", fresh.layout().unwrap()) == format!("{:?}", panel.layout().unwrap()), "the layout kept bit by bit matches the whole one");
    eprintln!("layers worked out: whole {first}, stroke {stroke}, key edit {edit}");
    assert_eq!(stroke, 1, "a stroke in one drawing works only the layer that shows it out again");
    assert_eq!(edit, 1, "a key edit on one layer works only that layer out again");
}

#[test]
fn where_the_time_goes() {
    let store = Store::new(crate::app::canvas::perf_doc::perf_doc(600, 40));
    let doc = store.doc();
    let shut = Default::default();
    let open = Default::default();
    let t = Instant::now();
    let rows = rows::timeline_rows(doc, &shut);
    eprintln!("rows {:.2}", t.elapsed().as_secs_f64() * 1000.0);
    let layers = fl_doc::jv::list(doc, "layers");
    let t = Instant::now();
    let tr: Vec<_> = layers.iter().map(|l| tracks::layer_tracks(doc, l)).collect();
    eprintln!("tracks {:.2}", t.elapsed().as_secs_f64() * 1000.0);
    let t = Instant::now();
    let _ = layout::build_layout(doc, &rows, Style::Detailed, &open, &mut |i| tr[i].clone());
    eprintln!("layout {:.2}", t.elapsed().as_secs_f64() * 1000.0);
    let t = Instant::now();
    let _ = shared::shared_drawings(doc);
    eprintln!("shared {:.2}", t.elapsed().as_secs_f64() * 1000.0);
}

/// The same split on a file from the stress set, opened the way the app opens it (drawings packed):
/// `FRAMELING_PERF_DOC=vec-stress.frameling cargo test -p fl-app --release where_the_time_goes_in_a_file -- --ignored --nocapture`.
#[test]
#[ignore]
fn where_the_time_goes_in_a_file() {
    let Some(path) = std::env::var_os("FRAMELING_PERF_DOC") else { return eprintln!("FRAMELING_PERF_DOC names the file to look at") };
    let l = fl_format::load::load_file_packed(&std::fs::read(path).expect("the file")).expect("opens");
    let mut store = Store::new(serde_json::Value::Null);
    store.enable_packing(fl_format::packed::MIN_PACK_BYTES);
    store.load(l.doc, l.blobs, None, l.history);
    let doc = store.doc();
    let shut = Default::default();
    let open = Default::default();
    let t = Instant::now();
    let rows = rows::timeline_rows(doc, &shut);
    eprintln!("rows {:.2}", t.elapsed().as_secs_f64() * 1000.0);
    let layers = fl_doc::jv::list(doc, "layers");
    let t = Instant::now();
    let tr: Vec<_> = layers.iter().map(|l| tracks::layer_tracks(doc, l)).collect();
    eprintln!("tracks {:.2}", t.elapsed().as_secs_f64() * 1000.0);
    let t = Instant::now();
    let _ = layout::build_layout(doc, &rows, Style::Detailed, &open, &mut |i| tr[i].clone());
    eprintln!("layout {:.2}", t.elapsed().as_secs_f64() * 1000.0);
    let t = Instant::now();
    let _ = shared::shared_drawings(doc);
    eprintln!("shared {:.2}", t.elapsed().as_secs_f64() * 1000.0);
    let t = Instant::now();
    let mut panel = TimelinePanel::new();
    panel.refresh(&store);
    eprintln!("whole refresh {:.2}", t.elapsed().as_secs_f64() * 1000.0);
}
