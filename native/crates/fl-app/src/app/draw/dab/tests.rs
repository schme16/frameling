//! The pixel brush in the app: a stroke on a pixel layer lands in the drawing as one undo step, the pixels are what the dab engine makes
//! of the same pen, strokes build on each other, and the stroke's tiles are only the ones it reached.

use super::session::{trim_pixels, Block, Session, TILE};
use super::*;
use crate::app::draw::{Cx, Draw, Tool};
use fl_dab::spec::DabBrush;
use fl_doc::choices::Choices;
use fl_doc::owners::Owners;
use fl_doc::store::Store;
use fl_pen::buttons::PointerType;
use fl_pen::settings::PenSettings;
use serde_json::json;

const W: usize = 96;
const H: usize = 64;

fn doc(layer: Value) -> Value {
    json!({
        "format": "frameling", "version": 5, "id": "d1", "name": "t", "width": W, "height": H, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": [layer], "drawings": {}, "clips": [], "markers": [], "swatches": []
    })
}

fn pixel_layer(extra: Value) -> Value {
    let mut l = fl_doc::doc::new_pixel_layer("Pixels", 1.0);
    l["id"] = json!("l1");
    for (k, v) in extra.as_object().into_iter().flatten() {
        l[k] = v.clone();
    }
    l
}

fn ptr(x: f64, y: f64, pressure: f64, t: f64) -> ToolPointer {
    ToolPointer { x, y, pressure, has_pressure: true, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Pen, time: t, tilt_x: None, tilt_y: None, twist: None }
}

fn choices() -> Choices {
    let (_, defs) = crate::app::shell::data::load_catalogue();
    let c = Choices::new(Owners::new(), None);
    for d in defs {
        c.register_choice(d);
    }
    c
}

struct Run {
    store: Store,
    draw: Draw,
    choices: Choices,
    pen: PenSettings,
}

impl Run {
    fn new(doc: Value, brush: Value) -> Run {
        let mut store = Store::new(doc);
        store.set_ui_with(|ui| {
            ui.tool = TOOL_ID.into();
            ui.color = "#d64034".into();
            ui.fill_color = Some("#ffc94a".into());
        });
        let mut draw = Draw::new();
        draw.dab.brush = DabBrush::clean(&brush);
        Run { store, draw, choices: choices(), pen: PenSettings::default() }
    }

    fn stroke(&mut self, tool: &str, pts: &[(f64, f64, f64)]) {
        let t = Tool::of(tool).unwrap();
        let mut cx = Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom: 1.0, camera: false };
        let p = |i: usize| ptr(pts[i].0, pts[i].1, pts[i].2, 10.0 + i as f64 * 8.0);
        self.draw.down(t, &p(0), &mut cx);
        for i in 1..pts.len() - 1 {
            self.draw.move_to(&p(i), &mut cx);
        }
        self.draw.up(&p(pts.len() - 1), &mut cx);
        self.draw.frame(&mut cx);
    }

    /// The first drawing's block as placed pixels, if the layer has one.
    fn block(&self) -> Option<(i64, i64, usize, usize, Vec<u8>)> {
        let d = self.store.doc()["drawings"].as_object()?.values().next()?;
        let key = d["pixels"]["$blob"].as_str()?;
        Some((d["x"].as_i64().unwrap_or(0), d["y"].as_i64().unwrap_or(0), d["width"].as_u64()? as usize, d["height"].as_u64()? as usize, self.store.blobs.get(key)?.clone()))
    }
}

fn line() -> Vec<(f64, f64, f64)> {
    (0..12).map(|i| (12.0 + i as f64 * 6.0, 20.0 + (i as f64 * 0.9).sin() * 6.0, 0.3 + 0.05 * i as f64)).collect()
}

/// What the dab engine makes of the same pen on a plain buffer the size of the grid (the pen in the app is read the way the app reads it).
fn engine(brush: &Value, base: Option<Vec<u8>>, pts: &[(f64, f64, f64)]) -> Vec<u8> {
    use fl_dab::stroke::{BufferSurface, DabParams, DabStroke};
    let brush = DabBrush::clean(brush);
    let mut p = DabParams::new(brush.clone(), [0xd6, 0x40, 0x34, 255], edge_for(brush.aliased));
    p.back = Some([255.0, 201.0, 74.0, 255.0]);
    let mut s = DabStroke::new(BufferSurface::new(base.unwrap_or_else(|| vec![0; W * H * 4]), W, H), p);
    let mut meter = fl_dab::sense::SpeedMeter::new();
    let pen = PenSettings::default();
    let tp = pen.tool(TOOL_ID).copied().unwrap_or_else(ToolPen::plain);
    for (i, q) in pts.iter().enumerate() {
        let e = ptr(q.0, q.1, q.2, 10.0 + i as f64 * 8.0);
        let sense = sense_of(&fields(&e), meter.push(q.0, q.1, e.time));
        s.move_to(fl_dab::path::Pt { x: q.0, y: q.1 }, width_for(&brush, &tp, pen.pen.tilt_amount, &e), flow_for(&brush, &tp, &e), &sense);
    }
    s.finish();
    s.into_surface().pixels
}

/// A block placed on the whole grid.
fn on_grid(b: &(i64, i64, usize, usize, Vec<u8>)) -> Vec<u8> {
    let mut g = vec![0u8; W * H * 4];
    for y in 0..b.3 {
        let to = ((b.1 as usize + y) * W + b.0 as usize) * 4;
        g[to..to + b.2 * 4].copy_from_slice(&b.4[y * b.2 * 4..(y + 1) * b.2 * 4]);
    }
    g
}

const SOFT: &str = r##"{"size":9,"hardness":0.4,"aliased":false,"spacing":0.1,"flow":0.8}"##;

#[test]
fn a_stroke_is_one_undo_step_with_the_pixels_the_engine_makes() {
    let brush: Value = serde_json::from_str(SOFT).unwrap();
    let mut run = Run::new(doc(pixel_layer(json!({}))), brush.clone());
    let pts = line();
    run.stroke(TOOL_ID, &pts);
    let b = run.block().expect("the stroke made a drawing");
    assert!(b.2 > 0 && b.3 > 0 && b.2 < W && b.3 < H, "the block is trimmed to the paint: {}x{}", b.2, b.3);
    assert_eq!(on_grid(&b), engine(&brush, None, &pts), "the pixels are the engine's");
    assert_eq!(run.store.undo_label(), Some("Draw with the pixel brush"));
    run.store.undo();
    let after = run.block();
    assert!(after.is_none_or(|b| b.2 == 0 || b.3 == 0), "undo takes the stroke away");
    run.store.redo();
    assert_eq!(on_grid(&run.block().unwrap()), engine(&brush, None, &pts));
}

#[test]
fn the_brush_on_a_pixel_layer_paints_dabs_too() {
    let brush: Value = serde_json::from_str(SOFT).unwrap();
    let mut run = Run::new(doc(pixel_layer(json!({}))), brush.clone());
    let pts = line();
    run.stroke("brush", &pts);
    assert_eq!(on_grid(&run.block().expect("the Brush painted")), engine(&brush, None, &pts));
}

#[test]
fn the_next_stroke_builds_on_the_first() {
    let brush: Value = serde_json::from_str(SOFT).unwrap();
    let mut run = Run::new(doc(pixel_layer(json!({}))), brush.clone());
    let first = line();
    let second: Vec<_> = first.iter().map(|p| (p.0, p.1 + 7.0, 0.9)).collect();
    run.stroke(TOOL_ID, &first);
    run.stroke(TOOL_ID, &second);
    let want = engine(&brush, Some(engine(&brush, None, &first)), &second);
    assert_eq!(on_grid(&run.block().unwrap()), want);
    // Two steps: the second can be undone on its own.
    run.store.undo();
    assert_eq!(on_grid(&run.block().unwrap()), engine(&brush, None, &first));
}

#[test]
fn a_vector_layer_says_why_not() {
    let mut run = Run::new(doc(fl_doc::doc::new_vector_layer("Lines")), serde_json::from_str(SOFT).unwrap());
    run.stroke(TOOL_ID, &line());
    assert!(run.block().is_none());
    assert!(run.draw.hints.iter().any(|h| h.contains("pixel layer")), "{:?}", run.draw.hints);
    assert!(!run.store.can_undo());
}

#[test]
fn a_locked_layer_does_not_paint() {
    let mut run = Run::new(doc(pixel_layer(json!({"locked": true}))), serde_json::from_str(SOFT).unwrap());
    run.stroke(TOOL_ID, &line());
    assert!(run.block().is_none());
    assert!(!run.draw.hints.is_empty());
}

#[test]
fn a_stroke_off_the_corner_keeps_its_place() {
    let brush: Value = json!({"size": 5, "aliased": false, "spacing": 0.2});
    let mut run = Run::new(doc(pixel_layer(json!({}))), brush.clone());
    let pts: Vec<_> = (0..6).map(|i| (60.0 + i as f64 * 4.0, 40.0, 0.5)).collect();
    run.stroke(TOOL_ID, &pts);
    let b = run.block().unwrap();
    assert!(b.0 > 40 && b.1 > 30, "the block sits where it was painted: ({}, {})", b.0, b.1);
    assert_eq!(on_grid(&b), engine(&brush, None, &pts));
}

#[test]
fn a_stroke_only_makes_the_tiles_it_reaches() {
    // A page of 4 x 4 tiles; a short stroke in one corner.
    let mut s = Session::new(TILE * 4, TILE * 4, 1.0, Block::default());
    s.put(5, 5, [10, 20, 30, 255], Some((&[10.0, 20.0, 30.0, 255.0], 1.0)));
    s.put(TILE + 3, 2, [10, 20, 30, 128], Some((&[10.0, 20.0, 30.0, 255.0], 0.5)));
    assert_eq!(s.tiles(), vec![0, 1]);
    assert_eq!(s.tiles_across(), 4);
    let dirty = s.take_dirty();
    assert_eq!(dirty.len(), 2);
    assert_eq!((dirty[0].x0, dirty[0].y0, dirty[0].x1, dirty[0].y1), (5, 5, 5, 5));
    assert!(s.take_dirty().is_empty(), "the rows are handed over once");
    // The stroke's own picture is premultiplied: half of the colour at half the see-through.
    let o = s.overlay(1).unwrap();
    let i = (2 * TILE + 3) * 4;
    assert_eq!(&o[i..i + 4], &[5, 10, 15, 128]);
    assert_eq!(s.touched(), Some((5, 2, (TILE + 3) as i64, 5)));
}

#[test]
fn the_finished_block_is_the_old_one_with_the_changed_tiles_on_top_cut_to_the_paint() {
    // An old block of 4 x 2 at (10, 10), all red; the stroke changes one pixel inside it and lays one beside it.
    let old = Block { x: 10, y: 10, width: 4, height: 2, pixels: Arc::new([255, 0, 0, 255].repeat(8)) };
    let mut s = Session::new(64, 64, 1.0, old);
    s.put(11, 10, [0, 0, 255, 255], None);
    s.put(20, 14, [0, 255, 0, 255], None);
    let p = s.finish();
    assert_eq!((p.x, p.y, p.width, p.height), (10, 10, 11, 5));
    assert_eq!(&p.pixels[4..8], &[0, 0, 255, 255], "the changed pixel");
    assert_eq!(&p.pixels[0..4], &[255, 0, 0, 255], "the old ones stay");
    let last = ((4 * 11) + 10) * 4;
    assert_eq!(&p.pixels[last..last + 4], &[0, 255, 0, 255], "the new one");
    assert_eq!(&p.pixels[(4 * 11 + 5) * 4..(4 * 11 + 5) * 4 + 4], &[0, 0, 0, 0], "see-through between");
}

#[test]
fn trimming_keeps_the_painted_part() {
    let mut px = vec![0u8; 5 * 4 * 4];
    px[(2 * 5 + 3) * 4 + 3] = 9;
    let t = trim_pixels(px, 5, 4, 7, 7);
    assert_eq!((t.x, t.y, t.width, t.height), (10, 9, 1, 1));
    assert_eq!(t.pixels, vec![0, 0, 0, 9]);
    assert_eq!(trim_pixels(vec![0; 16], 2, 2, 3, 3), Default::default());
}

#[test]
fn a_big_block_is_copied_while_the_pen_is_down_and_only_the_changed_tiles_are_laid_on_it() {
    // 1200 x 900 is over what is copied beforehand; all of it painted, so the block is tight and keeps its box.
    let (w, h) = (1200usize, 900usize);
    let old = Arc::new([255u8, 0, 0, 255].repeat(w * h));
    let mut s = Session::new(w, h, 1.0, Block { x: 0, y: 0, width: w, height: h, pixels: old.clone() });
    s.put(5, 5, [0, 0, 255, 255], None);
    s.put(600, 400, [0, 255, 0, 255], None);
    s.put(601, 402, [0, 255, 0, 255], None);
    let p = s.finish();
    assert_eq!((p.x, p.y, p.width, p.height), (0, 0, w, h));
    // The bytes the store holds are not touched: Undo has them.
    assert_eq!(&old[(5 * w + 5) * 4..(5 * w + 5) * 4 + 4], &[255, 0, 0, 255]);
    assert_eq!(&p.pixels[(5 * w + 5) * 4..(5 * w + 5) * 4 + 4], &[0, 0, 255, 255]);
    assert_eq!(&p.pixels[(402 * w + 601) * 4..(402 * w + 601) * 4 + 4], &[0, 255, 0, 255]);
    assert_eq!(&p.pixels[0..4], &[255, 0, 0, 255]);
    // What changed, tile by tile: the box of the pixels the stroke put in each.
    let mut r = p.changed.expect("the same box, so the changes are named");
    r.sort();
    assert_eq!(r, vec![[5, 5, 6, 6], [600, 400, 602, 403]]);
    // Everything outside those rectangles is as it was.
    let mut same = true;
    for y in 0..h {
        for x in 0..w {
            let inside = r.iter().any(|q| (x as u32) >= q[0] && (x as u32) < q[2] && (y as u32) >= q[1] && (y as u32) < q[3]);
            let i = (y * w + x) * 4;
            if !inside && p.pixels[i..i + 4] != old[i..i + 4] {
                same = false;
            }
        }
    }
    assert!(same);
}

#[test]
fn a_stroke_that_grows_the_block_does_not_claim_to_be_a_few_changed_rectangles() {
    let old = Arc::new([255u8, 0, 0, 255].repeat(8));
    let mut s = Session::new(64, 64, 1.0, Block { x: 10, y: 10, width: 4, height: 2, pixels: old });
    s.put(20, 14, [0, 255, 0, 255], None);
    let p = s.finish();
    assert_eq!((p.width, p.height), (11, 5));
    assert!(p.changed.is_none());
}

#[test]
fn a_second_stroke_starts_from_the_stores_own_bytes_and_its_block_is_linked_to_the_old_one() {
    let brush: Value = serde_json::from_str(SOFT).unwrap();
    let mut run = Run::new(doc(pixel_layer(json!({}))), brush);
    run.stroke(TOOL_ID, &line());
    let key1 = run.store.doc()["drawings"].as_object().unwrap().values().next().unwrap()["pixels"]["$blob"].as_str().unwrap().to_string();
    let old = run.store.blobs.get_shared(&key1).unwrap().clone();
    // A short stroke inside the first one's box.
    let inside: Vec<(f64, f64, f64)> = (0..6).map(|i| (30.0 + i as f64 * 4.0, 21.0 + i as f64, 0.5)).collect();
    {
        let t = Tool::of(TOOL_ID).unwrap();
        let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
        run.draw.down(t, &ptr(inside[0].0, inside[0].1, 0.5, 100.0), &mut cx);
        // The stroke is drawing from the very bytes the store holds, not from a copy of them.
        assert!(Arc::strong_count(&old) >= 3, "the store, the stroke and this test hold one block: {}", Arc::strong_count(&old));
        for (i, q) in inside.iter().enumerate().skip(1).take(inside.len() - 2) {
            run.draw.move_to(&ptr(q.0, q.1, 0.5, 100.0 + i as f64 * 8.0), &mut cx);
        }
        let last = inside[inside.len() - 1];
        run.draw.up(&ptr(last.0, last.1, 0.5, 200.0), &mut cx);
        run.draw.frame(&mut cx);
    }
    let key2 = run.store.doc()["drawings"].as_object().unwrap().values().next().unwrap()["pixels"]["$blob"].as_str().unwrap().to_string();
    assert_ne!(key1, key2);
    let new = run.store.blobs.get_shared(&key2).unwrap().clone();
    let links = run.store.blobs.links();
    let (rects, (w, h)) = links.between(&old, &new, 2).expect("the new block says which old one it grew from");
    assert!(!rects.is_empty() && w > 0 && h > 0);
    // Both ways, and the rectangles hold every pixel that differs.
    assert!(links.between(&new, &old, 2).is_some());
    let w = w as usize;
    for (i, (a, b)) in old.chunks(4).zip(new.chunks(4)).enumerate() {
        if a != b {
            let (x, y) = ((i % w) as u32, (i / w) as u32);
            assert!(rects.iter().any(|r| x >= r[0] && x < r[2] && y >= r[1] && y < r[3]), "pixel ({x}, {y}) changed outside the named rectangles");
        }
    }
    // Undo goes back to the same bytes.
    run.store.undo();
    assert!(Arc::ptr_eq(run.store.blobs.get_shared(&key1).unwrap(), &old));
}

#[test]
fn a_big_block_that_grows_keeps_every_old_pixel_where_it_was() {
    // Rows of the old block go to the new one a band to each thread: each row must land in its own place.
    let (w, h) = (1100usize, 700usize);
    let old: Vec<u8> = (0..w * h).flat_map(|i| [(i % 251) as u8, (i / w) as u8, 7, 255]).collect();
    let mut s = Session::new(1300, 900, 1.0, Block { x: 100, y: 50, width: w, height: h, pixels: Arc::new(old.clone()) });
    s.put(10, 5, [1, 2, 3, 255], None);
    s.put(1250, 850, [4, 5, 6, 255], None);
    let p = s.finish();
    assert_eq!((p.x, p.y, p.width, p.height), (10, 5, 1241, 846));
    assert!(p.changed.is_none());
    for (y, x) in [(0usize, 0usize), (3, 17), (699, 1099), (350, 600), (1, 1099)] {
        let from = (y * w + x) * 4;
        let to = ((y + 50 - 5) * p.width + (x + 100 - 10)) * 4;
        assert_eq!(&p.pixels[to..to + 4], &old[from..from + 4], "old pixel ({x}, {y})");
    }
    assert_eq!(&p.pixels[0..4], &[1, 2, 3, 255]);
    assert_eq!(&p.pixels[p.pixels.len() - 4..], &[4, 5, 6, 255]);
}
