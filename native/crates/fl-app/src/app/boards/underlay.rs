//! The pasteboard round the page (`src/artboards/Underlay.tsx`): every board but the open one, drawn behind it where it sits, with a
//! soft shadow, its colour (or the chequer when it has none) and the frame it was left on. The names are written over the page by
//! `panel::paint_names`, which draws text.

use std::cell::RefCell;
use std::collections::HashMap;

use fl_doc::boards::{active_artboard, artboard_doc, artboards_of, has_artboards, size_of};
use fl_doc::jv::{f, has, list, s_or_empty};
use fl_render::scene::{Op, Paint, RenderOptions, View as SceneView};
use fl_render::{build_scene_blobs, Scene};
use kurbo::Affine;
use vello::peniko::{BlendMode, Fill};

use crate::app::canvas::backdrop::{checker_ops, colour, rect_path};
use crate::app::canvas::compose::CanvasFrame;

thread_local! {
    /// The frame each board was left on, kept by the host from the boards' memory (frame 0 for one never visited).
    static FRAMES: RefCell<HashMap<String, f64>> = RefCell::new(HashMap::new());
}

/// The host hands over what the boards remember, once a frame.
pub fn set_frames(frames: HashMap<String, f64>) {
    FRAMES.with(|m| *m.borrow_mut() = frames);
}

/// The frame a board was left on, held to its length (`rememberedFrame`): what a still of every board takes.
pub fn remembered_frame(id: &str, length: usize) -> usize {
    let at = FRAMES.with(|m| m.borrow().get(id).copied().unwrap_or(0.0));
    at.min((length.max(1) - 1) as f64).max(0.0) as usize
}

/// The other boards, as ops laid under the page. `m` takes the open board's pixels to the window's device pixels; `page` and `to_view`
/// are the page's box and the turn, as `build_canvas_scene` has them.
pub fn ops(f_: &CanvasFrame, scene_view: &SceneView, m: &Affine, page: kurbo::Rect, to_view: &Affine, size: (u32, u32), out: &mut Scene) {
    let doc = f_.doc;
    if !has_artboards(doc) || !list(doc, "editing").is_empty() {
        return;
    }
    let act = active_artboard(doc);
    let k = page.width() / f(doc, "width").max(1.0);
    for a in artboards_of(doc).iter() {
        let id = s_or_empty(a, "id");
        if id == s_or_empty(&act, "id") {
            continue;
        }
        let (bw, bh) = size_of(doc, a);
        let (dx, dy) = (f(a, "x") - f(&act, "x"), f(a, "y") - f(&act, "y"));
        let r = kurbo::Rect::new(page.x0 + dx * k, page.y0 + dy * k, page.x0 + (dx + bw) * k, page.y0 + (dy + bh) * k);
        // Out of sight altogether.
        let win = kurbo::Rect::new(0.0, 0.0, size.0 as f64, size.1 as f64);
        let corners = [(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)].map(|(x, y)| *to_view * kurbo::Point::new(x, y));
        let bb = corners.iter().fold(kurbo::Rect::new(f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, p| kurbo::Rect::new(b.x0.min(p.x), b.y0.min(p.y), b.x1.max(p.x), b.y1.max(p.y)));
        if bb.intersect(win).area() <= 0.0 || r.width() < 0.5 {
            continue;
        }
        let ad = artboard_doc(doc, id);
        // A soft edge under it, so it reads as a sheet lying on the desk.
        let grow = 3.0 * f_.dpr;
        let shade = rect_path(r.x0 - grow * 0.4, r.y0 - grow * 0.4 + grow, r.width() + grow * 0.8, r.height() + grow * 0.8, to_view);
        out.ops.push(Op::Fill { path: shade.into(), rule: Fill::NonZero, paint: Paint::Solid(colour([0, 0, 0], 0.22)) });
        out.ops.push(Op::PushLayer { clip: Some(rect_path(r.x0, r.y0, r.width(), r.height(), to_view)), blend: BlendMode::default(), alpha: 1.0 });
        match ad.get("background").and_then(|b| b.as_str()).filter(|b| !b.is_empty()) {
            None => out.ops.extend(checker_ops(f_.colours, r, to_view, (size.0 as f64, size.1 as f64), f_.dpr)),
            Some(bg) => {
                let c = fl_doc::gradient::rgba(bg);
                if c[3] > 0.0 {
                    out.ops.push(Op::Fill { path: rect_path(r.x0, r.y0, r.width(), r.height(), to_view).into(), rule: Fill::NonZero, paint: Paint::Solid(colour([c[0] as u8, c[1] as u8, c[2] as u8], c[3] / 255.0)) });
                }
            }
        }
        let frame = FRAMES.with(|m| m.borrow().get(id).copied()).unwrap_or(0.0).min(f(&ad, "length") - 1.0).max(0.0);
        let frame = if f_.playing { 0.0 } else { frame };
        let t = *m * Affine::translate((dx, dy));
        let sv = SceneView { width: scene_view.width, height: scene_view.height, transform: t.as_coeffs() };
        let opts = RenderOptions { background: false, include_hidden: false, camera: has(a, "variationOf"), dither: false, ..RenderOptions::default() };
        let pic = build_scene_blobs(&ad, f_.blobs, frame, &opts, &sv);
        out.unsupported.extend(pic.unsupported);
        out.ops.extend(pic.ops);
        out.ops.push(Op::PopLayer);
    }
}
