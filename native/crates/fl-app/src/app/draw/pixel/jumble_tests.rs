//! The Jumble tool on a pixel layer, driven the way the pen drives it: the colours that were there are the colours that are there after, in
//! other places; it stays inside a selection; it can leave empty pixels alone; a stroke is one undo step.

use super::tests::Run;
use super::*;
use crate::app::files::b64;
use fl_pen::buttons::PointerType;
use serde_json::json;

fn mk(x: f64, y: f64, t: f64) -> ToolPointer {
    ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None }
}

/// A 40 x 40 pixel layer with a red, a green and a blue bar painted on it with the pencil.
fn painted() -> Run {
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 40, "height": 40, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "pixelSize": 1, "visible": true, "locked": false, "opacity": 1, "cels": []}], "drawings": {}, "clips": [], "markers": [], "swatches": []});
    let mut run = Run::new(&doc);
    run.draw.px.opts.brush_size = 3.0;
    for (i, colour) in ["#ff0000", "#00ff00", "#0000ff"].iter().enumerate() {
        run.store.set_ui_with(|ui| ui.color = colour.to_string());
        let y = 12.5 + i as f64 * 6.0;
        run.stroke("pencil", &[mk(6.5, y, 0.0), mk(20.5, y, 8.0), mk(32.5, y, 16.0)], false);
    }
    run
}

fn grid(run: &Run) -> Vec<u8> {
    let cels = run.cels();
    b64::decode(cels.as_array().unwrap().iter().rev().find_map(|c| c["grid"].as_str()).expect("a grid")).unwrap()
}

fn sorted(g: &[u8]) -> Vec<[u8; 4]> {
    let mut v: Vec<[u8; 4]> = g.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
    v.sort();
    v
}

fn stir(run: &mut Run, size: f64, strength: f64, empty: bool) {
    run.draw.px.opts.jumble_size = size;
    run.draw.px.opts.jumble_strength = strength;
    run.draw.px.opts.jumble_empty = empty;
    run.stroke("jumble", &[mk(8.5, 12.5, 0.0), mk(20.5, 18.5, 8.0), mk(30.5, 24.5, 16.0), mk(30.5, 24.5, 20.0)], false);
}

#[test]
fn the_same_colours_are_there_after_but_not_in_the_same_places() {
    let mut run = painted();
    let before = grid(&run);
    stir(&mut run, 14.0, 100.0, true);
    let after = grid(&run);
    assert_ne!(before, after, "something moved");
    assert_eq!(sorted(&before), sorted(&after), "nothing was made and nothing was lost");
}

#[test]
fn a_stroke_is_one_step_and_undo_puts_it_all_back() {
    let mut run = painted();
    let before = grid(&run);
    let steps = run.store.history_list().0.len();
    stir(&mut run, 14.0, 100.0, true);
    assert_eq!(run.store.history_list().0.len(), steps + 1);
    assert_eq!(run.store.undo_label(), Some("Jumble pixels"));
    run.store.undo();
    run.settle();
    assert_eq!(grid(&run), before);
}

#[test]
fn leaving_empty_pixels_out_keeps_the_empty_ones_empty() {
    let mut run = painted();
    let before = grid(&run);
    stir(&mut run, 14.0, 100.0, false);
    let after = grid(&run);
    assert_ne!(before, after);
    for (a, b) in before.chunks(4).zip(after.chunks(4)) {
        assert_eq!(a[3] == 0, b[3] == 0, "a painted pixel never lands on an empty one, and the other way round");
    }
}

#[test]
fn mixing_empty_pixels_in_lets_paint_drift_into_the_gaps() {
    let mut run = painted();
    let before = grid(&run);
    stir(&mut run, 14.0, 100.0, true);
    let moved_into_gaps = before.chunks(4).zip(grid(&run).chunks(4)).filter(|(a, b)| a[3] == 0 && b[3] != 0).count();
    assert!(moved_into_gaps > 0);
}

#[test]
fn a_gentler_strength_moves_fewer_pixels() {
    let count = |strength: f64| {
        let mut run = painted();
        let before = grid(&run);
        stir(&mut run, 14.0, strength, true);
        before.chunks(4).zip(grid(&run).chunks(4)).filter(|(a, b)| a != b).count()
    };
    let (soft, full) = (count(20.0), count(100.0));
    assert!(soft > 0 && soft < full, "{soft} then {full}");
}

#[test]
fn it_stays_inside_the_selection() {
    let mut run = painted();
    run.stroke("pixel-select", &[mk(5.5, 10.5, 0.0), mk(20.5, 20.5, 8.0), mk(20.5, 20.5, 12.0)], false);
    assert!(run.draw.px.has_selection());
    let before = grid(&run);
    stir(&mut run, 20.0, 100.0, true);
    let after = grid(&run);
    assert_ne!(before, after);
    let w = 40;
    for i in 0..w * w {
        let (x, y) = (i % w, i / w);
        if !(5..=20).contains(&x) || !(10..=20).contains(&y) {
            assert_eq!(before[i * 4..i * 4 + 4], after[i * 4..i * 4 + 4], "({x},{y}) is outside the selection");
        }
    }
}

#[test]
fn it_says_it_needs_a_pixel_layer() {
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 40, "height": 40, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Lines", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": []}], "drawings": {}, "clips": [], "markers": [], "swatches": []});
    let mut run = Run::new(&doc);
    run.stroke("jumble", &[mk(5.5, 5.5, 0.0), mk(9.5, 9.5, 8.0)], false);
    assert!(run.hints.iter().any(|h| h.contains("works on pixel layers")), "{:?}", run.hints);
}

#[test]
fn its_settings_are_kept_and_kept_sensible() {
    let mut o = settings::PixelOpts::default();
    o.jumble_size = 20.0;
    o.jumble_strength = 35.0;
    o.jumble_empty = false;
    let back = settings::PixelOpts::from_json(&o.to_json(&json!({})));
    assert_eq!((back.jumble_size, back.jumble_strength, back.jumble_empty), (20.0, 35.0, false));
    let wild = settings::PixelOpts::from_json(&json!({"pixelSettings": {"jumbleSize": 9000, "jumbleStrength": -4}}));
    assert_eq!((wild.jumble_size, wild.jumble_strength), (fl_pixel::jumble::MAX_SIZE, 1.0));
    assert!(settings::PixelOpts::from_json(&json!({})).jumble_empty, "empty pixels mix in by default");
}
