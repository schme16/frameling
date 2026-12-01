//! Looking through the camera, a tool gets the pen's points mapped back through it (`CanvasView::window_to_art`, with the matrix
//! `fl_doc::camera::tool_camera` makes), so what is drawn lands where the pen was on the page, whatever the camera's pan, zoom and turn.
//! The mapping itself is held to today's in `fl-doc/tests/camera_pointer.rs`; these draw with the tools and look at the picture.

use super::*;
use crate::app::canvas::{art_of_page, page_of_art};
use fl_doc::new_doc::{new_doc, NewDoc};
use fl_doc::store::Store;
use fl_pen::buttons::PointerType;
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, RenderOptions, View};
use serde_json::{json, Value};

/// The cameras tried: panned, zoomed in and out, turned a little, a lot and upside down.
const VIEWS: [(f64, f64, f64, f64); 6] = [(140.0, 40.0, 1.0, 0.0), (100.0, 50.0, 2.0, 0.0), (120.0, 40.0, 2.0, 20.0), (100.0, 50.0, 1.0, 90.0), (90.0, 60.0, 1.5, -35.0), (100.0, 50.0, 1.25, 180.0)];

fn camera_doc(view: (f64, f64, f64, f64)) -> Value {
    camera_doc_of(view, None)
}

fn camera_doc_of(view: (f64, f64, f64, f64), pixel_size: Option<f64>) -> Value {
    let mut doc = new_doc(&NewDoc { width: Some(200.0), height: Some(100.0), length: Some(10.0), background: Some(Some("#ffffff".into())), pixel_size, ..Default::default() });
    let (layer, mut drawing) = fl_doc::camera::new_camera_layer(&doc, "Camera");
    drawing["view"] = json!({ "x": view.0, "y": view.1, "zoom": view.2, "rotation": view.3 });
    doc["drawings"].as_object_mut().unwrap().insert(drawing["id"].as_str().unwrap().to_string(), drawing);
    doc["layers"].as_array_mut().unwrap().push(layer);
    doc
}

fn at(x: f64, y: f64, t: f64) -> ToolPointer {
    ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: t, tilt_x: None, tilt_y: None, twist: None }
}

struct Page {
    store: Store,
    draw: Draw,
    choices: fl_doc::choices::Choices,
    pen: fl_pen::settings::PenSettings,
    /// What the canvas holds while the pen is down (`CanvasView::lens`).
    lens: Option<fl_doc::symbols::Mat>,
}

impl Page {
    fn new(view: (f64, f64, f64, f64), tool: &str) -> Page {
        Page::of(camera_doc(view), tool)
    }

    fn of(doc: Value, tool: &str) -> Page {
        let mut store = Store::new(doc);
        let layer = store.doc()["layers"][0]["id"].as_str().unwrap().to_string();
        store.set_ui_with(|u| {
            u.tool = tool.to_string();
            u.active_layer_id = Some(layer);
        });
        let mut draw = Draw::new();
        draw.snap.snap_draw = false;
        let lens = fl_doc::camera::tool_camera(store.doc(), 0.0, store.ui().active_layer_id.as_deref(), tool, true);
        assert!(lens.is_some(), "the canvas looks through the camera");
        Page { store, draw, choices: fl_doc::choices::Choices::new(fl_doc::owners::Owners::new(), None), pen: fl_pen::settings::PenSettings::default(), lens }
    }

    /// The pen going over `pts` on the page: the canvas hands the tool each point as the art point under it.
    fn pen_over(&mut self, tool: &str, pts: &[(f64, f64)], through: bool) {
        let lens = if through { self.lens } else { None };
        let ptrs: Vec<ToolPointer> = pts.iter().enumerate().map(|(i, p)| { let a = art_of_page(lens.as_ref(), *p); at(a.0, a.1, i as f64 * 16.0) }).collect();
        let t = Tool::of(tool).unwrap();
        let mut cx = Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom: 1.0, camera: true };
        self.draw.down(t, &ptrs[0], &mut cx);
        for p in ptrs.iter().skip(1).take(ptrs.len().saturating_sub(2)) {
            self.draw.move_to(p, &mut cx);
        }
        self.draw.up(ptrs.last().unwrap(), &mut cx);
        let mut cx = Cx { store: &mut self.store, choices: &self.choices, pen: &self.pen, zoom: 1.0, camera: true };
        self.draw.frame(&mut cx);
    }

    /// What the camera shows: the page as the canvas draws it.
    fn picture(&self) -> fl_render::golden::Image {
        let view = View::export(200.0, 100.0, 1.0);
        let scene = build_scene_blobs(self.store.doc(), &self.store.blobs, 0.0, &RenderOptions { camera: true, ..Default::default() }, &view);
        render_cpu(&scene, CpuOptions::default()).unwrap()
    }
}

fn luma(img: &fl_render::golden::Image, x: f64, y: f64) -> f64 {
    let (px, py) = ((x.floor() as i64).clamp(0, img.width as i64 - 1) as usize, (y.floor() as i64).clamp(0, img.height as i64 - 1) as usize);
    let o = (py * img.width as usize + px) * 4;
    0.299 * img.rgba[o] as f64 + 0.587 * img.rgba[o + 1] as f64 + 0.114 * img.rgba[o + 2] as f64
}

/// Points along the straight line between two page points.
fn along(a: (f64, f64), b: (f64, f64), n: usize) -> Vec<(f64, f64)> {
    (0..n).map(|i| { let t = i as f64 / (n - 1) as f64; (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t) }).collect()
}

#[test]
fn the_art_of_a_page_point_and_back_is_the_page_point() {
    for v in VIEWS {
        let doc = camera_doc(v);
        let lens = fl_doc::camera::tool_camera(&doc, 0.0, None, "brush", true);
        for p in [(0.0, 0.0), (200.0, 100.0), (37.5, 81.25), (-20.0, 130.0)] {
            let back = page_of_art(lens.as_ref(), art_of_page(lens.as_ref(), p));
            assert!((back.0 - p.0).abs() < 1e-9 && (back.1 - p.1).abs() < 1e-9, "{v:?} {p:?} came back as {back:?}");
        }
    }
    // With no camera the art is the page.
    assert_eq!(art_of_page(None, (3.0, 4.0)), (3.0, 4.0));
    assert_eq!(page_of_art(None, (3.0, 4.0)), (3.0, 4.0));
}

#[test]
fn a_stroke_drawn_through_a_turned_camera_lands_where_the_pen_was() {
    for v in VIEWS {
        // A line across the middle of the page, and the page's own picture along it and beside it.
        let (a, b) = ((40.0, 22.0), (160.0, 34.0));
        let mut page = Page::new(v, "brush");
        page.pen_over("brush", &along(a, b, 24), true);
        let img = page.picture();
        let made = fl_doc::jv::list(&page.store.doc()["drawings"][page.store.doc()["layers"][0]["cels"][0]["drawingId"].as_str().unwrap()], "shapes").len();
        assert_eq!(made, 1, "{v:?}: one stroke");
        for p in along((a.0 + 8.0, a.1 + 0.8), (b.0 - 8.0, b.1 - 0.8), 9) {
            assert!(luma(&img, p.0, p.1) < 110.0, "{v:?}: no ink at {p:?} where the pen went ({})", luma(&img, p.0, p.1));
        }
        // Well to the side of the line there is none, and it is not just a blot over the whole page.
        for p in [(100.0, 60.0), (100.0, 85.0), (20.0, 50.0), (180.0, 55.0)] {
            assert!(luma(&img, p.0, p.1) > 200.0, "{v:?}: ink at {p:?}, away from the pen");
        }
        // Not mapped (the points taken as they are), the same stroke would have gone elsewhere on a camera that moves, turns or zooms the page.
        if v != (100.0, 50.0, 1.0, 0.0) {
            let mut wrong = Page::new(v, "brush");
            wrong.pen_over("brush", &along(a, b, 24), false);
            let img = wrong.picture();
            let on = along((a.0 + 8.0, a.1 + 0.8), (b.0 - 8.0, b.1 - 0.8), 9).iter().filter(|p| luma(&img, p.0, p.1) < 110.0).count();
            assert!(on < 9, "{v:?}: the stroke would have landed there with no mapping too ({on} of 9)");
        }
    }
}

#[test]
fn a_shape_dragged_through_a_turned_camera_has_its_corners_where_the_pen_went() {
    for v in VIEWS {
        let (a, b) = ((60.0, 30.0), (140.0, 70.0));
        let mut page = Page::new(v, "rect");
        page.store.set_ui_with(|u| u.fill_color = Some("#000000".into()));
        page.pen_over("rect", &[a, along(a, b, 3)[1], b], true);
        let img = page.picture();
        // Opposite corners of the box are at the two points, so just inside each, towards the other, is filled; the middle too.
        let toward = |from: (f64, f64), to: (f64, f64), d: f64| { let l = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt(); (from.0 + (to.0 - from.0) / l * d, from.1 + (to.1 - from.1) / l * d) };
        for p in [toward(a, b, 4.0), toward(b, a, 4.0), ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)] {
            assert!(luma(&img, p.0, p.1) < 110.0, "{v:?}: nothing at {p:?}");
        }
    }
}

#[test]
fn the_eyedropper_reads_the_colour_the_camera_shows_under_the_pen() {
    for v in VIEWS {
        let mut page = Page::new(v, "brush");
        page.pen_over("brush", &along((40.0, 22.0), (160.0, 34.0), 24), true);
        // The brush's colour is what was laid; over the line it is that, off it the page's own white.
        let ink = fl_doc::colour::active_colour(page.store.ui());
        page.store.set_ui_with(|u| u.tool = "eyedropper".into());
        page.lens = fl_doc::camera::tool_camera(page.store.doc(), 0.0, page.store.ui().active_layer_id.as_deref(), "eyedropper", true);
        page.store.set_ui_with(|u| u.color = "#123456".into());
        page.pen_over("eyedropper", &[(100.0, 28.0)], true);
        assert_eq!(fl_doc::colour::active_colour(page.store.ui()), ink, "{v:?}: over the line");
        page.pen_over("eyedropper", &[(100.0, 90.0)], true);
        assert_eq!(fl_doc::colour::active_colour(page.store.ui()).as_deref(), Some("#ffffff"), "{v:?}: off the line");
    }
}

#[test]
fn a_pixel_pencil_drawn_through_a_turned_camera_lands_where_the_pen_was() {
    for v in VIEWS {
        let mut page = Page::of(camera_doc_of(v, Some(4.0)), "pencil");
        assert_eq!(page.store.doc()["layers"][0]["kind"], "pixel");
        // Near the middle of the page, where the art is on the stage whichever way the camera turns (a pixel layer is only the stage).
        let (a, b) = ((78.0, 44.0), (122.0, 56.0));
        page.pen_over("pencil", &along(a, b, 30), true);
        let img = page.picture();
        for p in along((a.0 + 6.0, a.1 + 1.5), (b.0 - 6.0, b.1 - 1.5), 7) {
            // A pixel is four wide (a little more where the camera zooms in), so a stroke is a few pixels thick: the line is on ink.
            let dark = (-8..=8).any(|dx| (-8..=8).any(|dy| luma(&img, p.0 + dx as f64, p.1 + dy as f64) < 110.0));
            assert!(dark, "{v:?}: no pixels at {p:?} where the pen went");
        }
        for p in [(100.0, 80.0), (100.0, 92.0), (30.0, 50.0), (170.0, 50.0)] {
            assert!(luma(&img, p.0, p.1) > 200.0, "{v:?}: pixels at {p:?}, away from the pen");
        }
    }
}

// ---------------------------------------------------------------- the lines over the page

use crate::app::canvas::through::{cell_lines, guide_ends, PageQuad};
use egui::pos2;

fn page_pos(lens: Option<&fl_doc::symbols::Mat>, a: (f64, f64)) -> egui::Pos2 {
    let p = page_of_art(lens, a);
    pos2(p.0 as f32, p.1 as f32)
}

/// What the camera shows, as which pixels of the page are dark.
fn dark(img: &fl_render::golden::Image, p: (f64, f64)) -> bool {
    luma(img, p.0, p.1) < 110.0
}

#[test]
fn the_pixel_grid_through_a_turned_camera_sits_on_the_pixels_it_measures() {
    for v in VIEWS {
        let mut page = Page::of(camera_doc_of(v, Some(4.0)), "pencil");
        let lens = page.lens;
        let lens = lens.as_ref();
        // One pixel of the layer, in the middle of the page: the cell at column 25, row 12 is art (100, 48) to (104, 52).
        page.pen_over("pencil", &[page_of_art(lens, (102.0, 50.0))], true);
        let img = page.picture();
        // The cell's four lines of the grid, carried through the camera, are the edges of a quad; it is the pixel.
        let cell = 4.0;
        let corners = [(25.0 * cell, 12.0 * cell), (26.0 * cell, 12.0 * cell), (26.0 * cell, 13.0 * cell), (25.0 * cell, 13.0 * cell)];
        let quad = PageQuad::new(corners.map(|c| page_pos(lens, c)));
        // Those lines are among the ones the grid draws.
        let lines = cell_lines(cell, 50, 25);
        for x in [100.0, 104.0] {
            assert!(lines.iter().any(|(p, q)| p.0 == x && q.0 == x && p.1 <= 48.0 && q.1 >= 52.0), "{v:?}: no grid line up and down at {x}");
        }
        for y in [48.0, 52.0] {
            assert!(lines.iter().any(|(p, q)| p.1 == y && q.1 == y && p.0 <= 100.0 && q.0 >= 104.0), "{v:?}: no grid line across at {y}");
        }
        let (mut inside, mut outside) = (0, 0);
        for y in 0..100 {
            for x in 0..200 {
                let p = (x as f64 + 0.5, y as f64 + 0.5);
                let at = pos2(p.0 as f32, p.1 as f32);
                // A pixel well inside the quad is dark; one well outside is not (a little room at the edges for the picture's own softness).
                if quad.contains(at, -1.2) {
                    assert!(dark(&img, p), "{v:?}: the pixel at {p:?} is inside the grid's cell but not drawn");
                    inside += 1;
                } else if !quad.contains(at, 1.2) {
                    assert!(!dark(&img, p), "{v:?}: the pixel at {p:?} is drawn but outside the grid's cell");
                    outside += 1;
                }
            }
        }
        assert!(inside >= 4 && outside > 15000, "{v:?}: {inside} inside, {outside} outside");
    }
}

#[test]
fn a_guide_through_a_turned_camera_runs_along_the_edge_it_marks() {
    for v in VIEWS {
        // A filled box with its left edge at art x = 130, and a guide at x = 130.
        let mut page = Page::new(v, "rect");
        let lens = page.lens;
        let lens = lens.as_ref();
        page.store.set_ui_with(|u| u.fill_color = Some("#000000".into()));
        let (a, b) = ((130.0, 30.0), (170.0, 70.0));
        let (pa, pb) = (page_of_art(lens, a), page_of_art(lens, b));
        let mid = ((pa.0 + pb.0) / 2.0, (pa.1 + pb.1) / 2.0);
        page.pen_over("rect", &[pa, mid, pb], true);
        let img = page.picture();
        let (e0, e1) = guide_ends(true, 130.0, 200.0, 100.0);
        let (w0, w1) = (page_pos(lens, e0), page_pos(lens, e1));
        let quad = PageQuad::new([pos2(0.0, 0.0), pos2(200.0, 0.0), pos2(200.0, 100.0), pos2(0.0, 100.0)]);
        let Some([c0, c1]) = quad.clip(w0, w1) else { panic!("{v:?}: the guide is off the page") };
        let k = fl_doc::camera::matrix_scale(lens.unwrap());
        let mut checked = 0;
        for i in 0..=12 {
            let y = 34.0 + i as f64 * 2.5;
            let (on, inner, outer) = (page_of_art(lens, (130.0, y)), page_of_art(lens, (130.0 + 4.0 / k, y)), page_of_art(lens, (130.0 - 6.0 / k, y)));
            let seen = |p: (f64, f64)| p.0 > 3.0 && p.0 < 197.0 && p.1 > 3.0 && p.1 < 97.0;
            if !(seen(on) && seen(inner) && seen(outer)) {
                continue;
            }
            // The point on the edge is on the line the guide draws, which is cut to the page...
            let (dx, dy) = ((c1.x - c0.x) as f64, (c1.y - c0.y) as f64);
            let off = (dx * (on.1 - c0.y as f64) - dy * (on.0 - c0.x as f64)).abs() / dx.hypot(dy);
            assert!(off < 0.05, "{v:?}: the guide misses the edge by {off} at y {y}");
            // ... and the picture has the box on the one side of it and the page on the other.
            assert!(dark(&img, on), "{v:?}: no box on the guide at y {y}");
            assert!(dark(&img, inner), "{v:?}: no box just inside the guide at y {y}");
            assert!(!dark(&img, outer), "{v:?}: the box reaches well past the guide at y {y}");
            checked += 1;
        }
        assert!(checked >= 3, "{v:?}: only {checked} places to check");
    }
}
