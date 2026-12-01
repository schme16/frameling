//! What else the canvas draws around and under the picture: the scene around a symbol being edited, the other artboards on the
//! pasteboard, the onion skin of the boards either side, tile mode's copies, and what lies off the page when there is a camera
//! (`backdrop.ts`, `Underlay.tsx`, `pipeline.ts` `paintOnion`, `paintStage` and `paintPasteboard`). Each gives ops for `compose.rs` to
//! put in the right place in the scene; none of them touches the document.

use super::backdrop::{colour, mix, polygon, shadow_bands};
use super::boards::{self, Board};
use super::compose::{faint, CanvasFrame};
use fl_doc::camera::{camera_frame_corners, camera_layer_of, camera_view_on};
use fl_doc::symbols::{editing_matrix, invert, root_doc};
use fl_render::scene::{Op, Paint, RenderOptions, View as SceneView};
use fl_render::{build_scene_blobs, build_scene_leaving, Leave, Scene};
use kurbo::{Affine, BezPath, Rect, RoundedRect, Shape};
use serde_json::Value;
use std::collections::HashSet;
use vello::peniko::{BlendMode, Fill};

/// How strongly the scene around an open symbol shows, 0 to 1 (`BACKDROP_ALPHA`).
pub const BACKDROP_ALPHA: f64 = 0.35;

fn opts(camera: bool) -> RenderOptions {
    RenderOptions { background: false, include_hidden: false, camera, flatten: 0.03, dither: false, seams: true }
}

fn fill(path: BezPath, paint: Paint) -> Op {
    Op::Fill { path: path.into(), rule: Fill::NonZero, paint }
}

fn num(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

/// While a symbol is open for editing, the scene around it is drawn dimmed underneath, placed so the symbol's own content lines up with
/// where its instance sits; the instance itself is left out (its live content is drawn on top). Nothing when the symbol was opened
/// from the Library rather than from an instance.
pub fn edit_backdrop(f: &CanvasFrame, m: &Affine, view: &SceneView) -> Option<Scene> {
    let stack = f.doc.get("editing")?.as_array()?;
    if stack.is_empty() || stack.iter().any(|fr| fr.get("instanceId").and_then(Value::as_str).is_none_or(str::is_empty)) {
        return None;
    }
    let root = root_doc(f.doc);
    let f0 = &stack[0];
    let frame = num(f0, "frame");
    let instance = f0.get("instanceId").and_then(Value::as_str)?.to_string();
    // The drawing the instance sits in, on the frame editing started on.
    let mut drawing = None;
    for layer in root.get("layers").and_then(Value::as_array).into_iter().flatten() {
        let Some(ci) = fl_doc::doc::cel_at(layer, frame) else { continue };
        let did = layer.get("cels")?.get(ci)?.get("drawingId")?.as_str()?;
        let d = root.get("drawings")?.get(did)?;
        if d.get("kind").and_then(Value::as_str) == Some("vector") && d.get("shapes").and_then(Value::as_array).is_some_and(|s| s.iter().any(|x| x.get("id").and_then(Value::as_str) == Some(&instance))) {
            drawing = Some(did.to_string());
            break;
        }
    }
    let inv = invert(&editing_matrix(f.doc));
    if inv.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let sv = SceneView { width: view.width, height: view.height, transform: (*m * Affine::new(inv)).as_coeffs() };
    let gone: HashSet<String> = std::iter::once(instance).collect();
    let leave = drawing.as_deref().map(|d| Leave { drawing: d, shapes: &gone });
    Some(build_scene_leaving(&root, f.blobs, frame, &opts(false), &sv, leave))
}

/// The dimmed scene around an open symbol as ops laid on what is under.
pub fn edit_backdrop_ops(f: &CanvasFrame, m: &Affine, view: &SceneView, size: (u32, u32)) -> Vec<Op> {
    let mut ops = Vec::new();
    if let Some(s) = edit_backdrop(f, m, view) {
        faint(&mut ops, s, BACKDROP_ALPHA, None, size);
    }
    ops
}

/// A board's box in the turn box's device pixels, given the open page's box there and the pixels per document pixel.
fn board_rect(b: &Board, open: &Board, page: Rect, scale: f64) -> Rect {
    let (x, y) = (page.x0 + (b.x - open.x) * scale, page.y0 + (b.y - open.y) * scale);
    Rect::new(x, y, x + b.w * scale, y + b.h * scale)
}

/// The other artboards, behind the open one: each with a soft shadow, its background (or the checkerboard that says it has none), and its
/// picture. `page` is the open page's box in the turn box, `to_view` takes the box to the window, `scale` is device pixels per document
/// pixel. Names are written over them by the overlays.
#[allow(clippy::too_many_arguments)]
pub fn underlay_ops(f: &CanvasFrame, page: Rect, to_view: &Affine, scale: f64, window: (f64, f64), dpr: f64, raised: [u8; 3]) -> Vec<Op> {
    let mut ops = Vec::new();
    if !boards::has_artboards(f.doc) || f.doc.get("editing").and_then(Value::as_array).is_some_and(|e| !e.is_empty()) {
        return ops;
    }
    let list = boards::boards(f.doc);
    let Some(open) = list.iter().find(|b| b.open) else { return ops };
    for b in list.iter().filter(|b| !b.open) {
        let r = board_rect(b, open, page, scale);
        let corners = [(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)].map(|(x, y)| *to_view * kurbo::Point::new(x, y));
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for c in corners {
            (x0, y0, x1, y1) = (x0.min(c.x), y0.min(c.y), x1.max(c.x), y1.max(c.y));
        }
        if x0 >= window.0 || y0 >= window.1 || x1 <= 0.0 || y1 <= 0.0 {
            continue;
        }
        // The shadow: black at 35%, blurred 8 pixels.
        for (reach, a) in shadow_bands(0.35, 8.0) {
            if a <= 0.0 {
                continue;
            }
            let e = reach * dpr;
            let band = Rect::new(r.x0 - e, r.y0 - e, r.x1 + e, r.y1 + e);
            let path = if e > 0.5 { RoundedRect::from_rect(band, e).to_path(0.1) } else { band.to_path(0.1) };
            ops.push(fill(*to_view * path, Paint::Solid(colour([0, 0, 0], a))));
        }
        let bd = boards::board_doc(f.doc, &b.id);
        let bg = bd.get("background").and_then(Value::as_str).filter(|s| !s.is_empty());
        let rect_p = polygon(&[(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)], to_view);
        match bg {
            Some(c) => ops.push(fill(rect_p.clone(), solid_of(fl_doc::gradient::rgba(c)))),
            None => {
                ops.push(fill(rect_p.clone(), Paint::Solid(colour(raised, 1.0))));
                // A faint checkerboard in 8 pixel squares.
                let s = 8.0 * dpr;
                let mut squares = BezPath::new();
                let (cols, rows) = ((r.width() / s).ceil() as i64, (r.height() / s).ceil() as i64);
                for j in 0..rows.min(2000) {
                    for i in ((j % 2)..cols.min(2000)).step_by(2) {
                        let (ax, ay) = (r.x0 + i as f64 * s, r.y0 + j as f64 * s);
                        let (bx, by) = ((ax + s).min(r.x1), (ay + s).min(r.y1));
                        for (k, (px, py)) in [(ax, ay), (bx, ay), (bx, by), (ax, by)].into_iter().enumerate() {
                            let q = *to_view * kurbo::Point::new(px, py);
                            if k == 0 { squares.move_to(q) } else { squares.line_to(q) }
                        }
                        squares.close_path();
                    }
                }
                ops.push(fill(squares, Paint::Solid(colour([128, 128, 128], 0.18))));
            }
        }
        let t = *to_view * Affine::new([scale, 0.0, 0.0, scale, r.x0, r.y0]);
        let view = SceneView { width: window.0 as u32, height: window.1 as u32, transform: t.as_coeffs() };
        let scene = build_scene_blobs(&bd, f.blobs, 0.0, &opts(b.variation), &view);
        ops.push(Op::PushLayer { clip: Some(rect_p), blend: BlendMode::default(), alpha: 1.0 });
        ops.extend(scene.ops);
        ops.push(Op::PopLayer);
    }
    ops
}

fn solid_of(c: [f64; 4]) -> Paint {
    Paint::Solid(colour([c[0] as u8, c[1] as u8, c[2] as u8], c[3] / 255.0))
}

/// The boards either side of the open one, as ghosts under this shot's own (the onion skin's "boards" choice): each board's picture
/// fitted whole into the page, tinted and faded by how far away it is. `m` takes the page to the window.
pub fn onion_board_ops(f: &CanvasFrame, m: &Affine, size: (u32, u32), camera: bool) -> Vec<Op> {
    let mut ops = Vec::new();
    for b in boards::onion_boards(f.doc, f.onion.before, f.onion.after, f.onion.boards == Some(true)) {
        let mut nd = boards::board_doc(f.doc, &b.id);
        // Only the layers that ghost: shown, not left out of the onion skin, and not a level or a camera.
        if let Some(Value::Array(layers)) = nd.get_mut("layers") {
            layers.retain(|l| l.get("visible") != Some(&Value::Bool(false)) && l.get("onion") != Some(&Value::Bool(false)) && !matches!(l.get("kind").and_then(Value::as_str), Some("tilemap") | Some("camera")));
        }
        let view = SceneView { width: size.0, height: size.1, transform: (*m * Affine::new(b.fit)).as_coeffs() };
        let scene = build_scene_blobs(&nd, f.blobs, b.frame, &opts(camera), &view);
        let colour = if b.before { &f.onion.before_color } else { &f.onion.after_color };
        faint(&mut ops, scene, f.onion.opacity * 0.65f64.powf(b.dist - 1.0), f.onion.tint.then_some(colour.as_str()), size);
    }
    ops
}

/// The eight copies of the page round it in tile mode, each the same picture a page further along, laid over what is behind, with the
/// stage colour under them. `alpha` fades the copies towards the canvas (1 is as strong as the page itself).
pub fn tile_copy_ops(f: &CanvasFrame, m: &Affine, page: Rect, to_view: &Affine, scale: f64, size: (u32, u32), alpha: f64) -> Vec<Op> {
    let mut ops = Vec::new();
    let (dw, dh) = (num(f.doc, "width"), num(f.doc, "height"));
    let bg = f.doc.get("background").and_then(Value::as_str).filter(|b| !b.is_empty());
    let camera = false;
    for (i, j) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
        let r = Rect::new(page.x0 + i as f64 * page.width(), page.y0 + j as f64 * page.height(), page.x1 + i as f64 * page.width(), page.y1 + j as f64 * page.height());
        let poly = polygon(&[(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)], to_view);
        let b = poly.bounding_box();
        if b.x0 >= size.0 as f64 || b.y0 >= size.1 as f64 || b.x1 <= 0.0 || b.y1 <= 0.0 {
            continue;
        }
        ops.push(Op::PushLayer { clip: Some(poly.clone()), blend: BlendMode::default(), alpha: alpha as f32 });
        if let Some(c) = bg {
            let col = fl_doc::gradient::rgba(c);
            if col[3] > 0.0 {
                ops.push(fill(poly, solid_of(col)));
            }
        }
        let view = SceneView { width: size.0, height: size.1, transform: (*m * Affine::translate((i as f64 * dw, j as f64 * dh))).as_coeffs() };
        let scene = build_scene_blobs(f.doc, f.blobs, f.frame, &opts(camera), &view);
        ops.extend(scene.ops);
        ops.push(Op::PopLayer);
    }
    let _ = scale;
    ops
}

/// What lies off the page when there is a camera to pan over it: the picture's own ops again, outside the page only, faded towards the canvas
/// colour except inside the camera's view, which shows as the camera sees it (with the stage colour behind). `picture` is the whole
/// picture's ops, drawn with nothing cut to the page.
pub fn pasteboard_ops(f: &CanvasFrame, m: &Affine, to_view: &Affine, page: Rect, size: (u32, u32), picture: &[Op], canvas_bg: [u8; 3]) -> Vec<Op> {
    let mut ops = Vec::new();
    let Some(cam) = camera_layer_of(f.doc) else { return ops };
    let frame_pts: Option<Vec<(f64, f64)>> = (cam.get("visible") != Some(&Value::Bool(false))).then(|| camera_view_on(f.doc, cam, f.frame)).flatten().map(|v| camera_frame_corners(f.doc, &v));
    let win = Rect::new(0.0, 0.0, size.0 as f64, size.1 as f64);
    // Outside the page: the window with the page cut out (the page wound the other way, so the cut is a hole).
    let page_pts = [(page.x0, page.y0), (page.x1, page.y0), (page.x1, page.y1), (page.x0, page.y1)];
    let mut outside = win.to_path(0.1);
    let page_poly = polygon(&page_pts, to_view);
    let page_area = signed_area(&page_poly);
    let win_area = signed_area(&outside);
    outside.extend(if page_area * win_area > 0.0 { reversed(&page_poly) } else { page_poly }.elements().iter().copied());
    ops.push(Op::PushLayer { clip: Some(outside), blend: BlendMode::default(), alpha: 1.0 });
    let frame_path = frame_pts.as_ref().map(|pts| polygon(pts, m));
    if let (Some(fp), Some(bg)) = (&frame_path, f.doc.get("background").and_then(Value::as_str).filter(|b| !b.is_empty())) {
        let c = fl_doc::gradient::rgba(bg);
        if c[3] > 0.0 {
            ops.push(fill(fp.clone(), solid_of(c)));
        }
    }
    ops.extend(picture.iter().cloned());
    // Faded towards the canvas colour, so the page still reads as the page; the camera's view is left as it is.
    let mut fade = win.to_path(0.1);
    if let Some(fp) = &frame_path {
        fade.extend(fp.elements().iter().copied());
    }
    ops.push(Op::Fill { path: fade.into(), rule: Fill::EvenOdd, paint: Paint::Solid(colour(canvas_bg, 0.55)) });
    ops.push(Op::PopLayer);
    let _ = mix;
    ops
}

fn signed_area(p: &BezPath) -> f64 {
    p.area()
}

fn reversed(p: &BezPath) -> BezPath {
    p.reverse_subpaths()
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::backdrop::CanvasColours;
    use super::super::compose::{build_canvas_scene, ViewSettings};
    use super::super::turn::Turn;
    use super::super::view::View;
    use fl_render::{render_cpu, CpuOptions};
    use serde_json::json;

    fn open(name: &str) -> fl_doc::Store {
        let bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens").join(name)).unwrap();
        let loaded = fl_format::load::load_file(&bytes).unwrap();
        let mut st = fl_doc::Store::new(loaded.doc.clone());
        st.blobs = loaded.blobs.clone();
        st
    }

    fn scene_of(st: &fl_doc::Store, window: (f64, f64), view: View, settings: ViewSettings, frame: f64) -> fl_render::Scene {
        let ui = st.ui().clone();
        let colours = CanvasColours::default();
        let traced = HashSet::new();
        let f = CanvasFrame { doc: st.doc(), blobs: &st.blobs, frame, view, turn: Turn::default(), window, dpr: 1.0, playing: false, onion: &ui.onion, light_table: None, settings, colours: &colours, traced: &traced, leave: None };
        build_canvas_scene(&f)
    }

    fn px(img: &fl_render::golden::Image, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * img.width + x) * 4) as usize;
        [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2], img.rgba[i + 3]]
    }

    #[test]
    fn a_hole_is_wound_the_other_way() {
        let r = Rect::new(0.0, 0.0, 10.0, 10.0).to_path(0.1);
        assert!(signed_area(&r) * signed_area(&reversed(&r)) < 0.0);
    }

    #[test]
    fn the_scene_around_an_open_symbol_shows_dimmed_under_it() {
        let mut st = open("render/docs/symbol-static.frameling");
        let view = View { zoom: 1.0, pan_x: 20.0, pan_y: 20.0 };
        let before = scene_of(&st, (200.0, 160.0), view, ViewSettings::default(), 0.0);
        // Open the symbol from the first instance: its shapes are in the instance's place.
        st.update("edit", |d| {
            let at = json!({"frame": 0, "instanceId": "inst-1", "matrix": [1, 0, 0, 1, 30, 30]});
            fl_doc::symbols::enter_symbol(d.root(), "sym", &at);
        }, Default::default());
        let after = scene_of(&st, (200.0, 160.0), view, ViewSettings::default(), 0.0);
        let dim = |s: &fl_render::Scene| s.ops.iter().filter(|o| matches!(o, Op::PushLayer { alpha, .. } if (*alpha - BACKDROP_ALPHA as f32).abs() < 1e-6)).count();
        assert_eq!(dim(&before), 0);
        assert_eq!(dim(&after), 1, "the surrounding scene is laid on at 35%");
        // Opened from the Library (no instance to line up with): nothing around it.
        st.update("edit", |d| { d.root()["editing"][0].as_object_mut().unwrap().remove("instanceId"); }, Default::default());
        assert_eq!(dim(&scene_of(&st, (200.0, 160.0), view, ViewSettings::default(), 0.0)), 0);
    }

    #[test]
    fn tile_mode_repeats_the_page_on_every_side() {
        let st = open("render/docs/camera-pan.frameling");
        let (w, h) = (st.doc()["width"].as_f64().unwrap(), st.doc()["height"].as_f64().unwrap());
        let at = (w + 10.0, h + 10.0);
        let win = (w * 3.0 + 20.0, h * 3.0 + 20.0);
        let view = View { zoom: 1.0, pan_x: at.0, pan_y: at.1 };
        let tiled = ViewSettings { tile_copy_alpha: Some(1.0), ..ViewSettings::default() };
        let img = render_cpu(&scene_of(&st, win, view, tiled, 0.0), CpuOptions::default()).unwrap();
        let (x, y) = (at.0 as u32 + 20, at.1 as u32 + 20);
        // A point of the page and the same point of the copy a page to the left, above and diagonally.
        let me = px(&img, x, y);
        assert_eq!(px(&img, x - w as u32, y), me);
        assert_eq!(px(&img, x, y - h as u32), me);
        assert_eq!(px(&img, x + w as u32, y + h as u32), me);
        // Without tile mode the same place is the canvas colour.
        let plain = render_cpu(&scene_of(&st, win, view, ViewSettings::default(), 0.0), CpuOptions::default()).unwrap();
        assert_ne!(px(&plain, x - w as u32, y), me);
    }

    #[test]
    fn a_camera_shows_what_is_off_the_page_faded() {
        let st = open("render/docs/camera-pan.frameling");
        let (w, h) = (st.doc()["width"].as_f64().unwrap(), st.doc()["height"].as_f64().unwrap());
        let view = View { zoom: 1.0, pan_x: 100.0, pan_y: 100.0 };
        let sc = scene_of(&st, (w + 200.0, h + 200.0), view, ViewSettings::default(), 2.0);
        // The fade over the outside is an even-odd fill of the whole window with the camera's view cut out.
        let fade = |s: &fl_render::Scene| s.ops.iter().any(|o| matches!(o, Op::Fill { rule: Fill::EvenOdd, path, .. } if (path.bounding_box().width() - (w + 200.0)).abs() < 1e-6));
        assert!(fade(&sc));
        // Looking through the camera there is no pasteboard.
        let through = scene_of(&st, (w + 200.0, h + 200.0), view, ViewSettings { through_camera: true, ..ViewSettings::default() }, 2.0);
        assert!(!fade(&through));
    }

    #[test]
    fn the_other_boards_sit_behind_the_open_one_and_leave_in_tile_mode() {
        let st = open("file/variation-vector.frameling");
        let list = boards::boards(st.doc());
        assert!(list.len() >= 2);
        let rect = boards::all_boards_rect(st.doc()).unwrap();
        let view = View { zoom: 1.0, pan_x: -rect.x + 20.0, pan_y: -rect.y + 20.0 };
        let win = (rect.w + 40.0, rect.h + 40.0);
        let with = scene_of(&st, win, view, ViewSettings::default(), 0.0);
        let tiled = scene_of(&st, win, view, ViewSettings { tile_copy_alpha: Some(1.0), ..ViewSettings::default() }, 0.0);
        let img = render_cpu(&with, CpuOptions::default()).unwrap();
        // The middle of the second board is not the canvas colour: it has been drawn.
        let o = list.iter().find(|b| b.open).unwrap();
        let b = list.iter().find(|b| !b.open).unwrap();
        let canvas = CanvasColours::default().canvas_bg;
        let at = px(&img, (view.pan_x + (b.x - o.x) + b.w / 2.0) as u32, (view.pan_y + (b.y - o.y) + b.h / 2.0) as u32);
        assert_ne!([at[0], at[1], at[2]], canvas);
        // In tile mode the neighbours are copies of the page, not the other boards.
        let timg = render_cpu(&tiled, CpuOptions::default()).unwrap();
        let page_mid = px(&timg, (view.pan_x + o.w / 2.0) as u32, (view.pan_y + o.h / 2.0) as u32);
        assert_ne!(at, page_mid);
    }

    #[test]
    fn the_onion_skin_ghosts_the_neighbouring_boards_when_asked() {
        let mut st = open("file/variation-vector.frameling");
        // Every board a board of its own (none a variation), so each is the next one.
        st.update("boards", |d| {
            if let Some(Value::Array(list)) = d.root().get_mut("artboards") {
                for a in list {
                    a.as_object_mut().unwrap().remove("variationOf");
                }
            }
        }, Default::default());
        st.set_ui_with(|ui| {
            ui.onion.enabled = true;
            ui.onion.boards = Some(true);
            ui.onion.before = 1.0;
            ui.onion.after = 1.0;
        });
        let list = boards::onion_boards(st.doc(), 1.0, 1.0, true);
        assert!(!list.is_empty());
        let view = View { zoom: 1.0, pan_x: 0.0, pan_y: 0.0 };
        let with_boards = scene_of(&st, (400.0, 300.0), view, ViewSettings::default(), 0.0);
        st.set_ui_with(|ui| ui.onion.boards = Some(false));
        let without = scene_of(&st, (400.0, 300.0), view, ViewSettings::default(), 0.0);
        assert!(with_boards.ops.len() > without.ops.len(), "the boards either side are ghosted under this one");
    }
}
