//! One frame of the canvas as draw ops: the backdrop, the page, the ghosts under the picture (light table, onion skin, empty frame
//! ghost) and the picture itself, in the window's device pixels (`stageDeviceRect` and `FramePainter.paint`, `pipeline.ts`).
//!
//! Where the old canvas had a div for the page, a canvas for the picture and a CSS turn over both, this is one scene: the turn is
//! in the matrix, so a turned picture is drawn turned (sharp), not a bitmap rotated.

use super::backdrop::{backdrop_ops, checker_ops, colour, polygon, rect_path, CanvasColours};
use super::extras;
use super::onion::{self, GhostItem, LightTable, OnionLook, Side, GHOST_ALPHA, LIGHT_TABLE_OPACITY};
use super::turn::{is_turned, turn_box, turn_matrix, Turn};
use super::view::{stage_device_rect, View};
use fl_doc::store::OnionSettings;
use fl_format::load::Blobs;
use fl_render::scene::{Op, Paint, RenderOptions, View as SceneView};
use fl_render::{build_ghost_scene_leaving, build_scene_blobs, build_scene_leaving, Leave, Scene};
use kurbo::{Affine, Shape};
use serde_json::Value;
use std::collections::HashSet;
use vello::peniko::{BlendMode, Compose, Fill, Mix};

/// What the canvas settings say about the view (`viewSettings.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewSettings {
    /// Look through the camera when the document has one, instead of at the whole stage.
    pub through_camera: bool,
    /// Look through the camera while playing, even when not looking through it otherwise.
    pub camera_while_playing: bool,
    /// On a frame with nothing drawn, show the last drawing faintly.
    pub empty_ghost: bool,
    /// Tile mode is on (a copy of the page on every side): how strongly the copies show, 1 being as strong as the page.
    pub tile_copy_alpha: Option<f64>,
    /// Dragging along the timeline with quick scrubbing on: the onion skins, ghosts and light table are left out until you let go.
    pub rough: bool,
}

impl Default for ViewSettings {
    fn default() -> Self {
        ViewSettings { through_camera: false, camera_while_playing: true, empty_ghost: true, tile_copy_alpha: None, rough: false }
    }
}

/// Everything one picture of the canvas depends on.
pub struct CanvasFrame<'a> {
    pub doc: &'a Value,
    pub blobs: &'a Blobs,
    pub frame: f64,
    pub view: View,
    pub turn: Turn,
    /// The canvas area in screen points (the window, not the turn box).
    pub window: (f64, f64),
    pub dpr: f64,
    pub playing: bool,
    pub onion: &'a OnionSettings,
    pub light_table: Option<&'a LightTable>,
    pub settings: ViewSettings,
    pub colours: &'a CanvasColours,
    /// Layers a new drawing is being started on, over the ghost (the empty frame ghost stays for them).
    pub traced: &'a HashSet<String>,
    /// Shapes of one drawing to leave out (the page without what a move is carrying), instead of a copy of the document without them.
    pub leave: Option<Leave<'a>>,
}

/// The size of the picture in device pixels for a window of this size.
pub fn target_size(window: (f64, f64), dpr: f64) -> (u32, u32) {
    ((window.0 * dpr).round().max(1.0) as u32, (window.1 * dpr).round().max(1.0) as u32)
}

/// Whether the frame is drawn through the camera: the person chose to look through it, or it is playing and they like that.
pub fn through_camera(s: &ViewSettings, playing: bool) -> bool {
    s.through_camera || (playing && s.camera_while_playing)
}

/// The matrix that takes document pixels to the window's device pixels: the stage where `stage_device_rect` puts it, then the turn.
pub fn doc_to_window(f: &CanvasFrame) -> (Affine, kurbo::Rect, Affine) {
    let (dw, dh) = (f.doc.get("width").and_then(Value::as_f64).unwrap_or(1.0), f.doc.get("height").and_then(Value::as_f64).unwrap_or(1.0));
    window_matrix((dw, dh), f.window, f.dpr, &f.turn, &f.view)
}

/// `doc_to_window` from what it is made of: the page's size, the canvas area, the pixel ratio, the turn and the view.
pub fn window_matrix(doc: (f64, f64), window: (f64, f64), dpr: f64, turn: &Turn, view: &View) -> (Affine, kurbo::Rect, Affine) {
    let (dw, dh) = doc;
    let (tw, th) = target_size(window, dpr);
    let bx = turn_box(window.0, window.1, turn);
    let to_view = Affine::new(turn_matrix(turn, (bx.0 * dpr / 2.0, bx.1 * dpr / 2.0), (tw as f64 / 2.0, th as f64 / 2.0)));
    let r = stage_device_rect(view, dw, dh, dpr);
    let page = kurbo::Rect::new(r.x, r.y, r.x + r.w, r.y + r.h);
    (to_view * Affine::new([r.w / dw.max(1.0), 0.0, 0.0, r.h / dh.max(1.0), r.x, r.y]), page, to_view)
}

fn solid(c: [f64; 4]) -> Paint {
    Paint::Solid(colour([c[0] as u8, c[1] as u8, c[2] as u8], c[3] / 255.0))
}

/// A group drawn faintly: the ops of `ghost` laid on what is under at `alpha`, and tinted with `tint` (a CSS hex colour) when there is one.
pub(super) fn faint(ops: &mut Vec<Op>, ghost: Scene, alpha: f64, tint: Option<&str>, size: (u32, u32)) {
    if ghost.ops.is_empty() {
        return;
    }
    ops.push(Op::PushLayer { clip: None, blend: BlendMode::default(), alpha: alpha as f32 });
    ops.extend(ghost.ops);
    if let Some(t) = tint {
        // Source-in: the colour only where the ghost drew, with the ghost's own strength.
        ops.push(Op::PushLayer { clip: None, blend: BlendMode::new(Mix::Normal, Compose::SrcIn), alpha: 1.0 });
        let c = fl_doc::gradient::rgba(t);
        ops.push(Op::Fill { path: kurbo::Rect::new(0.0, 0.0, size.0 as f64, size.1 as f64).to_path(0.1).into(), rule: Fill::NonZero, paint: solid(c) });
        ops.push(Op::PopLayer);
    }
    ops.push(Op::PopLayer);
}

/// The layers of `items` that share a frame, as a ghost scene each (a frame at a time, as the layers' drawings are posed there).
fn ghost_groups(f: &CanvasFrame, items: &[GhostItem], opts: &RenderOptions, scene_view: &SceneView) -> Scene {
    let mut out = Scene { width: scene_view.width, height: scene_view.height, ..Default::default() };
    let mut frames: Vec<f64> = Vec::new();
    for g in items {
        if !frames.contains(&g.frame) {
            frames.push(g.frame);
        }
    }
    for at in frames {
        let ids: Vec<&str> = items.iter().filter(|g| g.frame == at).map(|g| g.layer_id.as_str()).collect();
        // In the document's own layer order, as they are stacked.
        let order: Vec<&str> = f.doc.get("layers").and_then(Value::as_array).into_iter().flatten().filter_map(|l| l.get("id").and_then(Value::as_str)).filter(|id| ids.contains(id)).collect();
        let s = build_ghost_scene_leaving(f.doc, f.blobs, at, f.frame, &order, opts, scene_view, f.leave);
        out.ops.extend(s.ops);
        out.unsupported.extend(s.unsupported);
    }
    out
}

/// Where on the window a live stroke needs drawing: the box round its points (and its widest line), in device pixels, kept to whole
/// blocks so the picture is only made again when the stroke leaves one. `reach` is the most the line can be wide, in document pixels.
/// Returns the corner and the size, never bigger than the window's own picture.
pub fn live_region(f: &CanvasFrame, points: &[(f64, f64)], reach: f64) -> ((u32, u32), (u32, u32)) {
    let (tw, th) = target_size(f.window, f.dpr);
    let (m, ..) = doc_to_window(f);
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in points {
        let q = m * kurbo::Point::new(p.0, p.1);
        (x0, y0, x1, y1) = (x0.min(q.x), y0.min(q.y), x1.max(q.x), y1.max(q.y));
    }
    if x0 > x1 {
        return ((0, 0), (tw, th));
    }
    // The scale the page is shown at, for turning a width into pixels.
    let [a, b, ..] = m.as_coeffs();
    let pad = reach * a.hypot(b) + 16.0;
    let (cx0, cy0) = (((x0 - pad).max(0.0) / LIVE_BLOCK).floor() * LIVE_BLOCK, ((y0 - pad).max(0.0) / LIVE_BLOCK).floor() * LIVE_BLOCK);
    let (cx1, cy1) = ((x1 + pad).min(tw as f64), (y1 + pad).min(th as f64));
    let w = (((cx1 - cx0) / LIVE_BLOCK).ceil() * LIVE_BLOCK).clamp(LIVE_BLOCK, tw as f64);
    let h = (((cy1 - cy0) / LIVE_BLOCK).ceil() * LIVE_BLOCK).clamp(LIVE_BLOCK, th as f64);
    // Never off the edge: move the corner back rather than make the picture bigger than the window.
    let ox = cx0.min(tw as f64 - w).max(0.0);
    let oy = cy0.min(th as f64 - h).max(0.0);
    ((ox as u32, oy as u32), (w as u32, h as u32))
}

/// The biggest a picture made to be slid about can be, each way, in device pixels.
pub const SLIDE_MAX: f64 = 4096.0;

/// Where on the window a picture of some shapes that will be slid about needs drawing: the box round `points` (and `reach`), in whole
/// blocks, wherever it lies, even past the window's edge, since what is out of sight now may slide in. None when it would be too big
/// to make. The corner is in the window's device pixels (it can be negative).
pub fn slide_region(m: &Affine, points: &[(f64, f64)], reach: f64) -> Option<((i32, i32), (u32, u32))> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in points {
        let q = *m * kurbo::Point::new(p.0, p.1);
        (x0, y0, x1, y1) = (x0.min(q.x), y0.min(q.y), x1.max(q.x), y1.max(q.y));
    }
    if x0 > x1 {
        return None;
    }
    let [a, b, ..] = m.as_coeffs();
    let pad = reach * a.hypot(b) + 16.0;
    let (cx0, cy0) = (((x0 - pad) / LIVE_BLOCK).floor() * LIVE_BLOCK, ((y0 - pad) / LIVE_BLOCK).floor() * LIVE_BLOCK);
    let (w, h) = (((x1 + pad - cx0) / LIVE_BLOCK).ceil() * LIVE_BLOCK, ((y1 + pad - cy0) / LIVE_BLOCK).ceil() * LIVE_BLOCK);
    (w <= SLIDE_MAX && h <= SLIDE_MAX).then_some(((cx0 as i32, cy0 as i32), (w as u32, h as u32)))
}

/// The size, in device pixels, the live picture grows in.
pub const LIVE_BLOCK: f64 = 128.0;

/// What is being drawn right now (a stroke the pen has not lifted from) as a picture of its own, laid in the window the same way the
/// page's picture is but only over `region` (`live_region`): a box `size` big whose corner is `origin` in the window's device pixels.
/// Cut to the page. `live_doc` is a one-frame document holding just the stroke (`draw::live::stroke_doc`).
pub fn build_live_scene(f: &CanvasFrame, live_doc: &Value, origin: (i32, i32), size: (u32, u32)) -> Scene {
    build_live_scene_clipped(f, live_doc, origin, size, true)
}

/// `build_live_scene`, with or without the cut to the page (a picture that is slid about is cut to the page when it is shown instead).
pub fn build_live_scene_clipped(f: &CanvasFrame, live_doc: &Value, origin: (i32, i32), size: (u32, u32), clip_page: bool) -> Scene {
    build_live_scene_through(f, live_doc, origin, size, clip_page, None)
}

/// `build_live_scene_clipped`, with the camera the canvas looks through: the stroke is in the picked layer's art, which the page shows moved
/// by `lens` (`fl_doc::camera::tool_camera`), so the line under the pen is drawn where the finished one will be.
pub fn build_live_scene_through(f: &CanvasFrame, live_doc: &Value, origin: (i32, i32), size: (u32, u32), clip_page: bool, lens: Option<&fl_doc::symbols::Mat>) -> Scene {
    let (m, page, to_view) = doc_to_window(f);
    let m = lens.map_or(m, |l| m * Affine::new(*l));
    // The corner of the region is where this picture starts: everything moves up and left by it.
    let shift = Affine::translate((-(origin.0 as f64), -(origin.1 as f64)));
    let scene_view = SceneView { width: size.0, height: size.1, transform: (shift * m).as_coeffs() };
    let mut sc = Scene { width: size.0, height: size.1, ..Default::default() };
    let page_path = polygon(&[(page.x0, page.y0), (page.x1, page.y0), (page.x1, page.y1), (page.x0, page.y1)], &(shift * to_view));
    if clip_page {
        sc.ops.push(Op::PushLayer { clip: Some(page_path), blend: BlendMode::default(), alpha: 1.0 });
    }
    let opts = RenderOptions { background: false, include_hidden: false, camera: false, dither: false, ..RenderOptions::default() };
    let picture = build_scene_blobs(live_doc, f.blobs, 0.0, &opts, &scene_view);
    sc.unsupported = picture.unsupported;
    sc.ops.extend(picture.ops);
    if clip_page {
        sc.ops.push(Op::PopLayer);
    }
    sc
}

/// `build_live_scene_through` for a plain line that comes as its outline (`Live::Line`): the same picture, laid straight from the
/// outline instead of through a document of one stroke. The page is always the line's clip.
pub fn build_live_line_scene(f: &CanvasFrame, line: &crate::app::draw::live::LiveLine, origin: (i32, i32), size: (u32, u32), lens: Option<&fl_doc::symbols::Mat>) -> Scene {
    let (m, page, to_view) = doc_to_window(f);
    let m = lens.map_or(m, |l| m * Affine::new(*l));
    let shift = Affine::translate((-(origin.0 as f64), -(origin.1 as f64)));
    let scene_view = SceneView { width: size.0, height: size.1, transform: (shift * m).as_coeffs() };
    let mut sc = Scene { width: size.0, height: size.1, ..Default::default() };
    let page_path = polygon(&[(page.x0, page.y0), (page.x1, page.y0), (page.x1, page.y1), (page.x0, page.y1)], &(shift * to_view));
    sc.ops.push(Op::PushLayer { clip: Some(page_path), blend: BlendMode::default(), alpha: 1.0 });
    let (color, opacity) = (line.meta["color"].as_str().unwrap_or("#000000"), line.meta["opacity"].as_f64().unwrap_or(1.0));
    for l in line.all() {
        match (&l.stamps, &l.bristles) {
            (Some(stamps), _) => sc.ops.extend(fl_render::stamp_ops(&mut stamps.borrow_mut(), color, opacity, &scene_view)),
            (None, Some(hairs)) => sc.ops.extend(fl_render::bristle_ops(&mut hairs.borrow_mut(), opacity, &scene_view, RenderOptions::default().flatten)),
            (None, None) => sc.ops.extend(fl_render::plain_stroke_op_grown(&l.outline, l.layout.as_ref(), &mut l.flat.borrow_mut(), color, opacity, &scene_view, RenderOptions::default().flatten)),
        }
    }
    sc.ops.push(Op::PopLayer);
    sc
}

/// The whole picture of the canvas for one frame.
pub fn build_canvas_scene(f: &CanvasFrame) -> Scene {
    let (tw, th) = target_size(f.window, f.dpr);
    let (m, page, to_view) = doc_to_window(f);
    let scene_view = SceneView { width: tw, height: th, transform: m.as_coeffs() };
    let mut sc = Scene { width: tw, height: th, ..Default::default() };
    sc.ops = backdrop_ops(f.colours, page, &to_view, (tw as f64, th as f64), f.dpr);
    let camera = through_camera(&f.settings, f.playing);
    let scale = page.width() / f.doc.get("width").and_then(Value::as_f64).unwrap_or(1.0).max(1.0);
    // The other artboards behind the open one, lying on the pasteboard (not in tile mode, nor looking through the camera).
    if f.settings.tile_copy_alpha.is_none() && !camera {
    crate::app::boards::underlay::ops(f, &scene_view, &m, page, &to_view, (tw, th), &mut sc);
    }

    // Everything on the page is cut to the page.
    let page_path = polygon(&[(page.x0, page.y0), (page.x1, page.y0), (page.x1, page.y1), (page.x0, page.y1)], &to_view);
    sc.ops.push(Op::PushLayer { clip: Some(page_path), blend: BlendMode::default(), alpha: 1.0 });
    let background = f.doc.get("background").and_then(Value::as_str).filter(|b| !b.is_empty());
    match background {
        None => sc.ops.extend(checker_ops(f.colours, page, &to_view, (tw as f64, th as f64), f.dpr)),
        Some(bg) => {
            let c = fl_doc::gradient::rgba(bg);
            if c[3] > 0.0 {
                sc.ops.push(Op::Fill { path: rect_path(page.x0, page.y0, page.width(), page.height(), &to_view).into(), rule: Fill::NonZero, paint: solid(c) });
            }
        }
    }

    // Inside a symbol: the scene around it, dimmed, lined up with where the symbol sits.
    sc.ops.extend(extras::edit_backdrop_ops(f, &m, &scene_view, (tw, th)));
    // Reference pictures sit at the very back, behind the ghosts and the drawing; exports never draw them.
    sc.ops.extend(fl_render::reference::reference_ops(f.doc, f.blobs, f.frame, &fl_render::View { width: tw, height: th, transform: m.as_coeffs() }));
    let ghost_opts = RenderOptions { background: false, include_hidden: false, camera, flatten: 0.03, dither: false, seams: true };
    // Playing, or a quick scrub, leaves the onion skins, ghosts and light table out.
    if !f.playing && !f.settings.rough {
        let lt_items = onion::light_table_items(f.doc, f.light_table, f.frame);
        if !lt_items.is_empty() {
            let alpha = f.light_table.map_or(LIGHT_TABLE_OPACITY, |l| l.opacity);
            let g = ghost_groups(f, &lt_items, &ghost_opts, &scene_view);
            faint(&mut sc.ops, g, alpha, None, (tw, th));
        }
        if f.onion.enabled {
            let look = OnionLook { before: f.onion.before, after: f.onion.after, keys_only: f.onion.keys_only.unwrap_or(false), across_clips: f.onion.across_clips.unwrap_or(false) };
            // The boards either side go on first: they are another shot, so they sit under this shot's own ghosts.
            sc.ops.extend(extras::onion_board_ops(f, &m, (tw, th), camera));
            // Furthest first, so the nearest ghost ends up on top.
            for o in onion::onion_frames(f.doc, f.frame, &look) {
                let items = onion::onion_layers(f.doc, f.frame, o.frame);
                if items.is_empty() {
                    continue;
                }
                let colour = if o.side == Side::Before { &f.onion.before_color } else { &f.onion.after_color };
                let g = ghost_groups(f, &items, &ghost_opts, &scene_view);
                faint(&mut sc.ops, g, f.onion.opacity * 0.65f64.powf(o.dist - 1.0), f.onion.tint.then_some(colour.as_str()), (tw, th));
            }
        } else if f.settings.empty_ghost {
            let items: Vec<GhostItem> = onion::ghost_items(f.doc, f.frame, f.traced).into_iter().filter(|g| !lt_items.iter().any(|l| l.drawing_id == g.drawing_id)).collect();
            if !items.is_empty() {
                let g = ghost_groups(f, &items, &ghost_opts, &scene_view);
                faint(&mut sc.ops, g, GHOST_ALPHA, None, (tw, th));
            }
        }
    }

    // The old canvas does not dither gradients (it draws them with Canvas2D), and working them out pixel by pixel costs the
    // processor tens of milliseconds a frame on a big gradient, so the canvas leaves it to exports.
    let opts = RenderOptions { background: false, include_hidden: false, camera, dither: false, ..RenderOptions::default() };
    let picture = build_scene_leaving(f.doc, f.blobs, f.frame, &opts, &scene_view, f.leave);
    sc.unsupported = picture.unsupported;
    let editing = f.doc.get("editing").and_then(Value::as_array).is_some_and(|e| !e.is_empty());
    // What lies off the page, faded, when there is a camera to pan over it (not while looking through it, playing or editing a symbol).
    let pasteboard = !f.playing && !editing && !camera && fl_doc::camera::camera_layer_of(f.doc).is_some();
    let off_page = pasteboard.then(|| picture.ops.clone());
    sc.ops.extend(picture.ops);
    sc.ops.push(Op::PopLayer);
    if let Some(all) = off_page {
        sc.ops.extend(extras::pasteboard_ops(f, &m, &to_view, page, (tw, th), &all, f.colours.canvas_bg));
    }
    if let Some(alpha) = f.settings.tile_copy_alpha {
        sc.ops.extend(extras::tile_copy_ops(f, &m, page, &to_view, scale, (tw, th), alpha));
    }
    let _ = is_turned;
    sc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::canvas::backdrop::CanvasColours;
    use fl_doc::store::LightTable;
    use fl_render::golden::{self, Cases, Image};
    use fl_render::{render_cpu, CpuOptions};

    /// The canvas's picture of a case's frame at 100% with the page at (px, py): the window cropped to the page.
    fn page_of(case: &str, window: (f64, f64), at: (f64, f64), turn: Turn, settings: ViewSettings, tweak: impl Fn(&mut fl_doc::store::UiState)) -> (Image, Image, golden::Tolerance, Image) {
        let cases = Cases::load().unwrap();
        let c = cases.case(case).unwrap();
        let loaded = c.load_doc(&cases).unwrap();
        let mut store = fl_doc::Store::new(loaded.doc.clone());
        store.blobs = loaded.blobs.clone();
        store.set_ui_with(|ui| {
            ui.frame = c.frame as f64;
            ui.zoom = 1.0;
            ui.pan_x = at.0;
            ui.pan_y = at.1;
            tweak(ui);
        });
        let ui = store.ui().clone();
        let colours = CanvasColours::default();
        let traced = HashSet::new();
        let frame = CanvasFrame { doc: store.doc(), blobs: &store.blobs, frame: ui.frame, view: View { zoom: 1.0, pan_x: at.0, pan_y: at.1 }, turn, window, dpr: 1.0, playing: ui.playing, onion: &ui.onion, light_table: ui.light_table.as_ref(), settings, colours: &colours, traced: &traced, leave: None };
        let scene = build_canvas_scene(&frame);
        let picture = render_cpu(&scene, CpuOptions::default()).unwrap();
        let (w, h) = (loaded.doc["width"].as_f64().unwrap() as u32, loaded.doc["height"].as_f64().unwrap() as u32);
        let mut crop = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let row = ((at.1 as u32 + y) * picture.width + at.0 as u32) as usize * 4;
            crop.extend_from_slice(&picture.rgba[row..row + w as usize * 4]);
        }
        (Image::new(w, h, crop).unwrap(), c.golden().unwrap(), c.tolerance, picture)
    }

    #[test]
    fn the_ghosts_sit_under_the_picture_and_leave_while_playing() {
        let through = ViewSettings { through_camera: true, ..ViewSettings::default() };
        let base = |tweak: &dyn Fn(&mut fl_doc::store::UiState)| page_of("kitchen-sink-f6", (700.0, 480.0), (100.0, 60.0), Turn::default(), through, tweak).3;
        let plain = base(&|_| {});
        let onion = base(&|ui| ui.onion.enabled = true);
        let table = base(&|ui| ui.light_table = Some(LightTable { frame: 0.0, layer_id: None, opacity: 0.3 }));
        assert!(plain != onion, "the onion skin changed nothing");
        assert!(plain != table, "the light table changed nothing");
        // Playing leaves every ghost out.
        let playing = base(&|ui| {
            ui.onion.enabled = true;
            ui.light_table = Some(LightTable { frame: 0.0, layer_id: None, opacity: 0.3 });
            ui.playing = true;
        });
        assert!(playing == base(&|ui| ui.playing = true), "a ghost showed while playing");
        // A ghost is faint: the picture is only a little different from the plain one.
        let r = golden::compare(&plain, &onion, &golden::Tolerance { max_channel: 255, max_share: 1.0 }).unwrap();
        assert!(r.mean_diff < 5.0, "{}", r.line());
    }

    #[test]
    fn the_page_at_a_hundred_percent_is_the_renderers_picture() {
        let through = ViewSettings { through_camera: true, ..ViewSettings::default() };
        for case in ["fill-shape", "kitchen-sink-f0", "kitchen-sink-f6", "kitchen-sink-f12", "kitchen-sink-f18", "folder-opacity", "camera-pan"] {
            let (got, want, tol, picture) = page_of(case, (700.0, 480.0), (100.0, 60.0), Turn::default(), through, |_| {});
            let r = golden::compare(&want, &got, &tol).unwrap();
            if !r.passes(&tol) {
                let _ = picture.write_png(&golden::diff_dir().join(format!("canvas-{case}.png")));
            }
            assert!(r.passes(&tol), "{case}: {}", r.line());
        }
    }
}

#[cfg(test)]
mod gpu_tests {
    use super::*;
    use fl_render::golden::{self, Cases};
    use fl_render::{render_cpu, CpuOptions, GpuRenderer};

    #[test]
    fn the_card_draws_what_the_cpu_does() {
        let Some(mut gpu) = GpuRenderer::new().unwrap() else { return };
        let cases = Cases::load().unwrap();
        for (case, zoom, window) in [("kitchen-sink-f0", 1.0, (700.0, 480.0)), ("fill-shape", 1.0, (700.0, 480.0)), ("kitchen-sink-f0", 4.0, (1400.0, 900.0)), ("kitchen-sink-f0", 2.5, (1000.0, 600.0))] {
            let c = cases.case(case).unwrap();
            let loaded = c.load_doc(&cases).unwrap();
            let mut store = fl_doc::Store::new(loaded.doc.clone());
            store.blobs = loaded.blobs.clone();
            let colours = CanvasColours::default();
            let traced = HashSet::new();
            let ui = store.ui().clone();
            let frame = CanvasFrame { doc: store.doc(), blobs: &store.blobs, frame: 0.0, view: View { zoom, pan_x: 100.0, pan_y: 60.0 }, turn: Turn::default(), window, dpr: 1.0, playing: false, onion: &ui.onion, light_table: None, settings: ViewSettings { through_camera: true, ..Default::default() }, colours: &colours, traced: &traced, leave: None };
            let scene = build_canvas_scene(&frame);
            let cpu = render_cpu(&scene, CpuOptions::default()).unwrap();
            let img = gpu.render(&scene).unwrap();
            let tol = golden::Tolerance { max_channel: 24, max_share: 0.01 };
            let r = golden::compare(&cpu, &img, &tol).unwrap();
            if !r.passes(&tol) {
                let _ = img.write_png(&golden::diff_dir().join(format!("canvas-gpu-{case}-{zoom}.png")));
                let _ = cpu.write_png(&golden::diff_dir().join(format!("canvas-cpu-{case}-{zoom}.png")));
            }
            assert!(r.passes(&tol), "{case}: card and CPU differ: {}", r.line());
        }
    }
}


#[cfg(test)]
pub(crate) mod leave_tests {
    use super::*;
    use serde_json::json;

    /// A page of `n` brush strokes in one drawing.
    pub(crate) fn crowded(n: usize) -> Value {
        let brush = json!({ "size": 3, "thinning": 0.6, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true });
        let shapes: Vec<Value> = (0..n)
            .map(|i| {
                let (x, y) = ((i * 37 % 1240) as f64 + 20.0, (i * 91 % 680) as f64 + 20.0);
                let pts: Vec<Value> = (0..10).map(|k| json!({ "x": x + 6.0 * k as f64, "y": y + 3.0 * (k as f64 * 0.7).sin() * 4.0, "p": 0.5 })).collect();
                json!({ "id": format!("s{i}"), "type": "stroke", "points": pts, "brush": brush, "color": "#336699", "opacity": 1 })
            })
            .collect();
        json!({ "format": "frameling", "version": 5, "id": "d", "name": "T", "width": 1280, "height": 720, "fps": 12, "length": 24, "background": "#ffffff",
                "layers": [{ "id": "l1", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{ "id": "c1", "start": 0, "length": 24, "drawingId": "d1" }] }],
                "drawings": { "d1": { "id": "d1", "kind": "vector", "shapes": shapes } }, "clips": [], "markers": [], "swatches": [] })
    }

    fn frame_of<'a>(store: &'a fl_doc::Store, doc: &'a Value, ui: &'a fl_doc::store::UiState, colours: &'a CanvasColours, traced: &'a HashSet<String>, leave: Option<Leave<'a>>) -> CanvasFrame<'a> {
        CanvasFrame { doc, blobs: &store.blobs, frame: 0.0, view: View { zoom: 1.0, pan_x: 100.0, pan_y: 60.0 }, turn: Turn::default(), window: (1400.0, 900.0), dpr: 1.0, playing: false, onion: &ui.onion, light_table: None, settings: ViewSettings::default(), colours, traced, leave }
    }

    /// Leaving shapes out draws what taking them out of a copy of the document draws.
    #[test]
    fn leaving_shapes_out_is_the_same_as_removing_them() {
        let doc = crowded(300);
        let store = fl_doc::Store::new(doc.clone());
        let ui = store.ui().clone();
        let (colours, traced) = (CanvasColours::default(), HashSet::new());
        let hide: HashSet<String> = (0..300).step_by(7).map(|i| format!("s{i}")).collect();
        let mut removed = doc.clone();
        if let Some(Value::Array(list)) = removed.pointer_mut("/drawings/d1/shapes") {
            list.retain(|v| !v["id"].as_str().is_some_and(|i| hide.contains(i)));
        }
        let want = build_canvas_scene(&frame_of(&store, &removed, &ui, &colours, &traced, None));
        let got = build_canvas_scene(&frame_of(&store, &doc, &ui, &colours, &traced, Some(Leave { drawing: "d1", shapes: &hide })));
        let whole = build_canvas_scene(&frame_of(&store, &doc, &ui, &colours, &traced, None));
        assert_eq!(format!("{:?}", got.ops), format!("{:?}", want.ops));
        assert!(got.ops.len() < whole.ops.len());
        // Another drawing's shapes with the same ids stay.
        let other = build_canvas_scene(&frame_of(&store, &doc, &ui, &colours, &traced, Some(Leave { drawing: "nope", shapes: &hide })));
        assert_eq!(format!("{:?}", other.ops), format!("{:?}", whole.ops));
    }

    /// The first frame of a move on a page of 4,000 strokes, the old way (a copy of the document without the moved shapes) and now
    /// (`cargo test --release -p fl-app first_frame_of_a_move -- --ignored --nocapture`). The stroke cache is warm, as it is when the move starts.
    #[test]
    #[ignore]
    fn first_frame_of_a_move() {
        let doc = crowded(4000);
        let store = fl_doc::Store::new(doc.clone());
        let ui = store.ui().clone();
        let (colours, traced) = (CanvasColours::default(), HashSet::new());
        let hide: HashSet<String> = (0..40).map(|i| format!("s{}", i * 97)).collect();
        build_canvas_scene(&frame_of(&store, &doc, &ui, &colours, &traced, None));
        let (mut old, mut new) = (Vec::new(), Vec::new());
        for _ in 0..40 {
            let t0 = std::time::Instant::now();
            let mut copy = store.doc().clone();
            if let Some(Value::Array(list)) = copy.pointer_mut("/drawings/d1/shapes") {
                list.retain(|v| !v["id"].as_str().is_some_and(|i| hide.contains(i)));
            }
            let a = build_canvas_scene(&frame_of(&store, &copy, &ui, &colours, &traced, None));
            old.push(t0.elapsed().as_secs_f64() * 1000.0);
            let t0 = std::time::Instant::now();
            let b = build_canvas_scene(&frame_of(&store, &doc, &ui, &colours, &traced, Some(Leave { drawing: "d1", shapes: &hide })));
            new.push(t0.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(a.ops.len(), b.ops.len());
        }
        let m = |v: &mut Vec<f64>| {
            v.sort_by(|a, b| a.total_cmp(b));
            (v[v.len() / 2], v[(v.len() * 95 / 100).min(v.len() - 1)])
        };
        let (o, n) = (m(&mut old), m(&mut new));
        eprintln!("first frame of a move on 4,000 strokes, ms (median, 95th): old way {:.2}, {:.2}; leaving out {:.2}, {:.2}", o.0, o.1, n.0, n.1);
    }
}

#[cfg(test)]
mod timing {
    use super::*;
    use fl_render::golden::Cases;

    /// How long building one frame takes for each of the render goldens' documents at a big window (`cargo test -p fl-app timing -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn build_times() {
        let cases = Cases::load().unwrap();
        let mut rows = Vec::new();
        for c in &cases.cases {
            let loaded = c.load_doc(&cases).unwrap();
            let mut store = fl_doc::Store::new(loaded.doc.clone());
            store.blobs = loaded.blobs.clone();
            let ui = store.ui().clone();
            let colours = CanvasColours::default();
            let traced = HashSet::new();
            let (dw, dh) = (loaded.doc["width"].as_f64().unwrap(), loaded.doc["height"].as_f64().unwrap());
            let v = super::super::view::fit_view(1400.0, 900.0, dw, dh, 48.0, 0.0, None);
            let f = CanvasFrame { doc: store.doc(), blobs: &store.blobs, frame: c.frame as f64, view: v, turn: Turn::default(), window: (1400.0, 900.0), dpr: 1.0, playing: false, onion: &ui.onion, light_table: None, settings: ViewSettings { through_camera: true, ..Default::default() }, colours: &colours, traced: &traced, leave: None };
            let t0 = std::time::Instant::now();
            let s = build_canvas_scene(&f);
            rows.push((t0.elapsed().as_secs_f64() * 1000.0, c.name.clone(), s.ops.len()));
        }
        rows.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (ms, name, ops) in rows.iter().take(8) {
            eprintln!("{ms:7.2} ms  {name} ({ops} ops)");
        }
    }

    /// How long the scene takes to build for drawings of growing size (shapes with a fill and a line each, 10 layers): the measure that
    /// says whether the canvas needs to build it away from the window's thread. `cargo test -p fl-app big_doc -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn big_doc_build_times() {
        for shapes in [1_000usize, 5_000, 20_000, 60_000] {
            let mut drawings = serde_json::Map::new();
            let mut layers = Vec::new();
            for l in 0..10 {
                let mut list = Vec::new();
                for i in 0..shapes / 10 {
                    let (x, y) = (((i * 37 + l * 11) % 900) as f64, ((i * 53 + l * 7) % 600) as f64);
                    list.push(serde_json::json!({"id": format!("s{l}_{i}"), "type": "path", "paths": [{"closed": true, "points": [x, y, x + 20.0, y, x + 25.0, y + 18.0, x + 5.0, y + 22.0]}], "fill": "#e5484d", "stroke": {"color": "#1d1b26", "width": 2, "join": "round", "cap": "round"}, "opacity": 1}));
                }
                let did = format!("d{l}");
                drawings.insert(did.clone(), serde_json::json!({"id": did, "kind": "vector", "shapes": list}));
                layers.push(serde_json::json!({"id": format!("l{l}"), "name": "x", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": format!("c{l}"), "start": 0, "length": 1, "drawingId": did}]}));
            }
            let doc = serde_json::json!({"format": "frameling", "version": 5, "id": "big", "name": "big", "width": 1000, "height": 700, "fps": 12, "length": 1, "background": "#ffffff", "layers": layers, "drawings": drawings});
            let store = fl_doc::Store::new(doc);
            let ui = store.ui().clone();
            let colours = CanvasColours::default();
            let traced = HashSet::new();
            let v = super::super::view::fit_view(1400.0, 900.0, 1000.0, 700.0, 48.0, 0.0, None);
            let f = CanvasFrame { doc: store.doc(), blobs: &store.blobs, frame: 0.0, view: v, turn: Turn::default(), window: (1400.0, 900.0), dpr: 1.0, playing: false, onion: &ui.onion, light_table: None, settings: ViewSettings::default(), colours: &colours, traced: &traced, leave: None };
            let t0 = std::time::Instant::now();
            let first = build_canvas_scene(&f);
            let cold = t0.elapsed().as_secs_f64() * 1000.0;
            let t1 = std::time::Instant::now();
            let again = build_canvas_scene(&f);
            let again_ms = t1.elapsed().as_secs_f64() * 1000.0;
            // What a worker would first need: the document copied, so the window's thread can go on changing its own.
            let t2 = std::time::Instant::now();
            let copy = store.doc().clone();
            let clone_ms = t2.elapsed().as_secs_f64() * 1000.0;
            drop(copy);
            eprintln!("{shapes:6} shapes: first {cold:7.1} ms, again {again_ms:7.1} ms ({} ops); copying the document for a worker {clone_ms:6.1} ms", again.ops.len().max(first.ops.len()));
        }
    }
}
