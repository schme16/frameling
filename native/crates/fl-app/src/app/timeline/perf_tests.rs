//! How long the panel takes to work the drawing out again after a change, on the made-up 600 frames by 40 layers drawing
//! (`--perf`). Run with `cargo test -p fl-app --release timeline::perf_tests -- --nocapture` to see the numbers.

use super::*;
use fl_doc::store::Store;
use fl_doc::tl::ops::{Behave, Ops};
use fl_doc::tl::edit::Clash;
use std::time::Instant;

fn timed(label: &str, panel: &mut TimelinePanel, store: &Store) -> f64 {
    let t = Instant::now();
    panel.refresh(store);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    eprintln!("{label}: {ms:.2} ms");
    ms
}

#[test]
fn refreshing_after_one_change_is_cheap() {
    let mut store = Store::new(crate::app::canvas::perf_doc::perf_doc(600, 40));
    let mut panel = TimelinePanel::new();
    let first = timed("the first time (whole drawing)", &mut panel, &store);
    // A stroke: a shape lands in a drawing.
    let did = "d1_5".to_string();
    store.update("Draw stroke", |d| {
        if let Some(Value::Array(a)) = d.at(&fl_doc::path!["drawings", did.as_str(), "shapes"]) {
            a.push(serde_json::json!({"id": "s1", "type": "stroke", "points": [{"x": 0, "y": 0, "p": 0.5}], "color": "#000", "size": 4}));
        }
    }, Default::default());
    let stroke = timed("after a stroke", &mut panel, &store);
    // A key drag: a key moves a frame later.
    {
        let mut ops = Ops::new(&mut store, Behave::default());
        let layer = "l1";
        let cel = fl_doc::jv::list(ops.store.doc(), "layers")[1]["cels"][3]["id"].as_str().unwrap().to_string();
        let o = ops.resize_cel(layer, &cel, 3.0, Clash::Push);
        assert!(o.ok, "{:?}", o.reason);
    }
    let edit = timed("after a key edit", &mut panel, &store);
    // What was worked out bit by bit is what working it all out gives.
    let mut fresh = TimelinePanel::new();
    fresh.refresh(&store);
    assert!(format!("{:?}", fresh.layout().unwrap()) == format!("{:?}", panel.layout().unwrap()), "the layout kept bit by bit matches the whole one");
    eprintln!("whole {first:.2}, stroke {stroke:.2}, key edit {edit:.2}");
    assert!(stroke < 20.0 && edit < 20.0, "an edit should not work the whole drawing out again");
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
