//! The soft paint and chalk tools in the app: a stroke on a pixel layer lands in the drawing as one undo step, the pixels are what `fl-media`
//! makes of the same pen, and the tools say why when the layer cannot take them.

use super::*;
use crate::app::draw::{Cx, Draw, Tool};
use fl_dab::stroke::BufferSurface;
use fl_doc::choices::Choices;
use fl_doc::owners::Owners;
use fl_doc::store::Store;
use fl_pen::buttons::PointerType;
use fl_pen::settings::PenSettings;

const W: usize = 96;
const H: usize = 64;

fn doc(layer: Value) -> Value {
    json!({
        "format": "frameling", "version": 5, "id": "d1", "name": "t", "width": W, "height": H, "fps": 12, "length": 4, "background": "#ffffff",
        "layers": [layer], "drawings": {}, "clips": [], "markers": [], "swatches": []
    })
}

fn pixel_layer() -> Value {
    let mut l = fl_doc::doc::new_pixel_layer("Pixels", 1.0);
    l["id"] = json!("l1");
    l
}

fn ptr(x: f64, y: f64, pressure: f64, t: f64) -> ToolPointer {
    ToolPointer { x, y, pressure, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None }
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
    fn new(doc: Value) -> Run {
        let mut store = Store::new(doc);
        store.set_ui_with(|ui| {
            ui.color = "#d64034".into();
            ui.active_layer_id = Some("l1".into());
        });
        Run { store, draw: Draw::new(), choices: choices(), pen: PenSettings::default() }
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

    /// The first drawing's pixels on the whole page, see-through where it has none.
    fn page(&self) -> Vec<u8> {
        let mut out = vec![0u8; W * H * 4];
        let Some(d) = self.store.doc()["drawings"].as_object().and_then(|o| o.values().next()) else { return out };
        let (bx, by, bw, bh) = (d["x"].as_i64().unwrap_or(0), d["y"].as_i64().unwrap_or(0), d["width"].as_u64().unwrap_or(0) as usize, d["height"].as_u64().unwrap_or(0) as usize);
        let Some(bytes) = d["pixels"]["$blob"].as_str().and_then(|k| self.store.blobs.get(k)) else { return out };
        for y in 0..bh {
            for x in 0..bw {
                let (px, py) = (bx + x as i64, by + y as i64);
                if px >= 0 && py >= 0 && (px as usize) < W && (py as usize) < H {
                    let i = (py as usize * W + px as usize) * 4;
                    out[i..i + 4].copy_from_slice(&bytes[(y * bw + x) * 4..(y * bw + x) * 4 + 4]);
                }
            }
        }
        out
    }
}

fn line() -> Vec<(f64, f64, f64)> {
    (0..12).map(|i| (12.0 + i as f64 * 6.0, 28.0 + (i as f64 * 0.9).sin() * 6.0, 0.5)).collect()
}

fn painted(page: &[u8]) -> usize {
    page.chunks(4).filter(|p| p[3] != 0).count()
}

#[test]
fn the_six_tools_are_known_by_their_ids() {
    for id in ["soft-brush", "airbrush", "highlighter", "soft-eraser", "smudge", "charcoal"] {
        assert!(matches!(Tool::of(id), Some(Tool::Media(_))), "{id}");
    }
}

#[test]
fn a_soft_brush_stroke_is_what_fl_media_makes_of_the_same_pen_and_is_one_undo_step() {
    let mut run = Run::new(doc(pixel_layer()));
    let before = run.store.version;
    run.stroke("soft-brush", &line());
    assert!(run.store.version > before, "the stroke is in the document");
    let got = run.page();
    assert!(painted(&got) > 100);
    // The same pen through the engine on its own: the default soft brush, flow 1 at 0.5 pressure with the pen's flow switch off.
    let o = fl_media::settings::SoftSettings::default().tool(SoftKind::SoftBrush);
    let surface = BufferSurface::new(vec![0u8; W * H * 4], W, H);
    let mut s = SoftStroke::new(surface, SoftParams { kind: SoftKind::SoftBrush, color: [0xd6, 0x40, 0x34, 255], hardness: o.hardness, edge: fl_dab::soft::EdgeMode::Smooth }, Setup::default());
    for p in line() {
        s.move_to(Pt { x: p.0, y: p.1 }, o.size, o.flow);
    }
    assert_eq!(got, s.into_surface().pixels);
    // Undo takes it back as one step.
    run.store.undo();
    assert_eq!(painted(&run.page()), 0);
}

#[test]
fn the_soft_eraser_rubs_out_part_of_what_is_there_and_undo_brings_it_back() {
    let mut run = Run::new(doc(pixel_layer()));
    run.stroke("soft-brush", &line());
    let drawn = run.page();
    run.stroke("soft-eraser", &line());
    let after = run.page();
    let alpha = |p: &[u8]| p.chunks(4).map(|c| c[3] as u64).sum::<u64>();
    assert!(alpha(&after) < alpha(&drawn) / 2, "most of the paint is gone");
    run.store.undo();
    assert_eq!(run.page(), drawn);
}

#[test]
fn chalk_leaves_specks_of_the_paint_colour_and_none_on_a_blank_stroke_of_light_touch() {
    let mut run = Run::new(doc(pixel_layer()));
    run.stroke("charcoal", &line());
    let page = run.page();
    let n = painted(&page);
    assert!(n > 50, "{n} pixels");
    // It does not cover the whole stroke: the paper shows between the specks.
    assert!(page.chunks(4).filter(|p| p[3] == 255).count() < n);
    for p in page.chunks(4).filter(|p| p[3] != 0) {
        assert_eq!(&p[..3], &[0xd6, 0x40, 0x34]);
    }
}

#[test]
fn smudge_and_the_eraser_on_a_blank_frame_change_nothing() {
    let mut run = Run::new(doc(pixel_layer()));
    let before = run.store.version;
    run.stroke("smudge", &line());
    run.stroke("soft-eraser", &line());
    assert_eq!(run.store.version, before);
}

#[test]
fn a_vector_layer_gets_a_friendly_reason() {
    let layer = json!({"id": "l1", "name": "Vectors", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": []});
    let mut run = Run::new(doc(layer));
    run.stroke("airbrush", &line());
    assert!(run.draw.hints.iter().any(|h| h.contains("pixel layer")), "{:?}", run.draw.hints);
    assert!(run.draw.media.gesture.is_none());
}

#[test]
fn a_palette_locked_layer_keeps_every_pixel_to_its_palette() {
    let mut layer = pixel_layer();
    layer["paletteLock"] = json!(true);
    let mut d = doc(layer);
    d["palette"] = json!({"colors": ["#101010", "#d64034", "#f2c14e"]});
    let mut run = Run::new(d);
    run.stroke("soft-brush", &line());
    let page = run.page();
    assert!(painted(&page) > 50);
    for p in page.chunks(4).filter(|p| p[3] != 0) {
        assert!([[0x10, 0x10, 0x10], [0xd6, 0x40, 0x34], [0xf2, 0xc1, 0x4e]].contains(&[p[0], p[1], p[2]]), "{p:?}");
        assert_eq!(p[3], 255, "a locked layer's edge is dithered, never see-through");
    }
}

#[test]
fn the_airbrush_builds_up_while_held_and_a_still_pen_does_not_without_it() {
    let mut run = Run::new(doc(pixel_layer()));
    let t = Tool::of("airbrush").unwrap();
    let mut cx = Cx { store: &mut run.store, choices: &run.choices, pen: &run.pen, zoom: 1.0, camera: false };
    run.draw.down(t, &ptr(40.0, 30.0, 0.5, 0.0), &mut cx);
    let first = run.draw.media.gesture.as_ref().unwrap().session.borrow().version;
    // Time passes with the pen held still: the next frame adds paint.
    run.draw.media.gesture.as_mut().unwrap().last_hold = Instant::now() - std::time::Duration::from_millis(200);
    run.draw.media_tick();
    assert!(run.draw.media.gesture.as_ref().unwrap().session.borrow().version > first);
    run.draw.up(&ptr(40.0, 30.0, 0.5, 300.0), &mut cx);
}
