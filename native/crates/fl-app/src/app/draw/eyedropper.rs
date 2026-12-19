//! The eyedropper (`src/tools/eyedropper.ts`): press to pick up the colour you see on the page, drag to keep looking. It reads the
//! page as it looks (every layer together, with the background), or just the layer you are on when Alt is held or the option
//! "Only the layer I'm on" is on, and puts the colour in the box that is in front (fill or outline). A spot with nothing there (outside
//! the page, or see-through) says so and leaves the colour alone. The colour read goes to the recent colours when the press ends.
//!
//! The colour is read by drawing the one pixel under the pointer with the same scene builder and CPU painter the exports use, so it is
//! what the page shows there, blends and all. Looking through the camera, the page on screen is the camera's picture, so that is
//! what is read.

use super::{Cx, Draw};
use fl_doc::colour::set_active_colour;
use fl_doc::jv::{list, s};
use fl_doc::store::Store;
use fl_render::cpu::{render_cpu, CpuOptions};
use fl_render::scene::{RenderOptions, View};
use fl_render::build_scene_blobs;
use fl_pen::stream::ToolPointer;
use serde_json::{Map, Value};

/// What to say when the spot has no colour.
pub const NOTHING_THERE: &str = "There's nothing to pick up there. It's see-through.";

/// The page with just the layer `id` in it (and the drawings it shows), for reading one layer by itself.
fn only_layer(doc: &Value, id: &str) -> Option<Value> {
    let layer = list(doc, "layers").iter().find(|l| s(l, "id") == Some(id))?;
    let wanted: Vec<&str> = list(layer, "cels").iter().filter_map(|c| s(c, "drawingId")).collect();
    let mut out = Map::new();
    for (k, v) in doc.as_object()? {
        match k.as_str() {
            "layers" => {
                out.insert(k.clone(), Value::Array(vec![layer.clone()]));
            }
            "drawings" => {
                let kept: Map<String, Value> = v.as_object()?.iter().filter(|(d, _)| wanted.contains(&d.as_str())).map(|(d, x)| (d.clone(), x.clone())).collect();
                out.insert(k.clone(), Value::Object(kept));
            }
            _ => {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    Some(Value::Object(out))
}

/// The colour the page shows at a point (document pixels) as `#rrggbb`, or None when there is nothing there. `only` is a layer to read by
/// itself (no background), `camera` reads the camera's picture.
pub fn sample_colour(store: &Store, x: f64, y: f64, only: Option<&str>, camera: bool) -> Option<String> {
    let doc = store.doc();
    let (w, h) = (doc.get("width").and_then(Value::as_f64)?, doc.get("height").and_then(Value::as_f64)?);
    if x < 0.0 || y < 0.0 || x >= w || y >= h {
        return None;
    }
    let small;
    let doc = match only {
        Some(id) => {
            small = only_layer(doc, id)?;
            &small
        }
        None => doc,
    };
    let opts = RenderOptions { background: only.is_none(), include_hidden: false, camera, dither: false, ..RenderOptions::default() };
    // Aim the one pixel read at the middle of the spot.
    let view = View { width: 1, height: 1, transform: [1.0, 0.0, 0.0, 1.0, 0.5 - x, 0.5 - y] };
    let scene = build_scene_blobs(doc, &store.blobs, store.ui().frame, &opts, &view);
    let img = render_cpu(&scene, CpuOptions { threads: 0, quality: false }).ok()?;
    let p = img.rgba.get(0..4)?;
    (p[3] != 0).then(|| format!("#{:02x}{:02x}{:02x}", p[0], p[1], p[2]))
}

impl Draw {
    /// A press with the eyedropper: look, and keep looking as the pointer moves.
    pub(super) fn pick_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.picking = true;
        self.pick_at(e, cx, true);
    }

    pub(super) fn pick_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.pick_at(e, cx, false);
    }

    /// The press ends: the colour in the box goes to the recent colours (the host takes it from `picked`).
    pub(super) fn pick_up(&mut self, cx: &mut Cx) {
        self.picking = false;
        // The colours picked in one press are one undo step.
        if let Some(w) = &self.grad_wells {
            w.borrow_mut().end_gesture();
        }
        self.picked = fl_doc::colour::active_colour(cx.store.ui());
        self.live_changed = true;
    }

    fn pick_at(&mut self, e: &ToolPointer, cx: &mut Cx, speak: bool) {
        // Alt, or the option, reads only the layer you are on. Alt is what asked for it, so it does not also count as the option.
        let only = (e.alt || self.settings.pick_active_layer_only).then(|| super::active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref()).0).flatten().and_then(|i| s(&list(cx.store.doc(), "layers")[i], "id").map(String::from));
        // The pointer arrives on the stage (the eyedropper is a stage tool, so the pen took it back through the plain camera); the page on
        // screen is the camera's picture, so the spot read is where the camera carries that stage point (`sampleColor`).
        let (x, y) = fl_doc::camera::canvas_camera(cx.store.doc(), cx.store.ui().frame, cx.camera).map_or((e.x, e.y), |m| fl_doc::symbols::apply_mat(&m, e.x, e.y));
        let Some(c) = sample_colour(cx.store, x, y, only.as_deref(), cx.camera) else {
            if speak {
                self.hints.push(NOTHING_THERE.into());
            }
            return;
        };
        let before = fl_doc::colour::active_colour(cx.store.ui()).unwrap_or_default();
        cx.store.set_ui_with(|u| {
            set_active_colour(u, &c);
        });
        // Picked vector shapes take the colour too, as they do when a swatch is clicked.
        if let Some(wells) = self.grad_wells.clone() {
            let mut ctx = crate::app::colours::gradients::Ctx { store: cx.store, choices: cx.choices, wells: &wells, pixel_wells: self.px.opts.paint_wells };
            ctx.follow_box_change(&before);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::draw::Tool;
    use fl_pen::buttons::PointerType;
    use serde_json::json;

    fn rect(id: &str, (x0, y0, x1, y1): (f64, f64, f64, f64), fill: &str, opacity: f64) -> Value {
        json!({ "id": id, "type": "path", "paths": [{ "closed": true, "points": [{ "x": x0, "y": y0 }, { "x": x1, "y": y0 }, { "x": x1, "y": y1 }, { "x": x0, "y": y1 }] }], "fill": fill, "opacity": opacity })
    }

    /// A 100 by 100 white page: a red square on the lower layer, a blue one half over it on the upper layer.
    fn page() -> Store {
        let layer = |id: &str, drawing: &str| json!({ "id": id, "name": id, "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{ "id": format!("c{id}"), "start": 0, "length": 24, "drawingId": drawing }] });
        let doc = json!({
            "format": "frameling", "version": 5, "lineage": true, "id": "d", "name": "T", "width": 100, "height": 100, "fps": 12, "length": 24, "background": "#ffffff",
            "layers": [layer("low", "dl"), layer("high", "dh")],
            "drawings": {
                "dl": { "id": "dl", "kind": "vector", "shapes": [rect("a", (10.0, 10.0, 50.0, 50.0), "#ff0000", 1.0)] },
                "dh": { "id": "dh", "kind": "vector", "shapes": [rect("b", (30.0, 30.0, 70.0, 70.0), "#0000ff", 1.0)] }
            },
            "clips": [], "markers": [], "swatches": []
        });
        Store::new(doc)
    }

    #[test]
    fn it_reads_what_the_page_shows_where_you_point() {
        let st = page();
        assert_eq!(sample_colour(&st, 20.0, 20.0, None, false).as_deref(), Some("#ff0000"));
        // The upper layer is in front where they overlap.
        assert_eq!(sample_colour(&st, 40.0, 40.0, None, false).as_deref(), Some("#0000ff"));
        // The page's own colour, and nothing outside the page.
        assert_eq!(sample_colour(&st, 90.0, 90.0, None, false).as_deref(), Some("#ffffff"));
        assert_eq!(sample_colour(&st, -1.0, 5.0, None, false), None);
        assert_eq!(sample_colour(&st, 100.0, 5.0, None, false), None);
    }

    #[test]
    fn one_layer_by_itself_leaves_out_the_others_and_the_background() {
        let st = page();
        assert_eq!(sample_colour(&st, 40.0, 40.0, Some("low"), false).as_deref(), Some("#ff0000"));
        assert_eq!(sample_colour(&st, 60.0, 60.0, Some("low"), false), None);
        assert_eq!(sample_colour(&st, 90.0, 90.0, Some("high"), false), None);
        assert_eq!(sample_colour(&st, 60.0, 60.0, Some("high"), false).as_deref(), Some("#0000ff"));
    }

    #[test]
    fn a_see_through_layer_shows_what_is_under_it() {
        let mut st = page();
        st.update("fade", |d| {
            d.put_key(&fl_doc::path!["layers", 1usize], "opacity", Some(json!(0.5)));
        }, Default::default());
        // Half blue over red: straight colour out, as a canvas gives it (to within the rounding of the half).
        let c = sample_colour(&st, 40.0, 40.0, None, false).unwrap();
        let ch = |i: usize| i64::from_str_radix(&c[1 + 2 * i..3 + 2 * i], 16).unwrap();
        assert!((ch(0) - 128).abs() <= 1 && ch(1) == 0 && (ch(2) - 128).abs() <= 1, "{c}");
    }

    fn at(x: f64, y: f64, alt: bool) -> ToolPointer {
        ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: 0.0, tilt_x: None, tilt_y: None, twist: None }
    }

    fn pick_with(draw: &mut Draw, store: &mut Store, e: ToolPointer) {
        let (choices, pen) = (fl_doc::choices::Choices::new(fl_doc::owners::Owners::new(), None), fl_pen::settings::PenSettings::default());
        let mut cx = Cx { store, choices: &choices, pen: &pen, zoom: 1.0, camera: false };
        draw.down(Tool::Eyedropper, &e, &mut cx);
        draw.up(&e, &mut cx);
    }

    #[test]
    fn the_colour_goes_into_the_box_in_front() {
        let (mut st, mut draw) = (page(), Draw::new());
        // The outline box is in front to begin with.
        pick_with(&mut draw, &mut st, at(20.0, 20.0, false));
        assert_eq!((st.ui().color.as_str(), st.ui().stroke_on), ("#ff0000", true));
        assert_eq!(draw.picked.take().as_deref(), Some("#ff0000"));
        // Then the fill box.
        st.set_ui_with(|u| u.active_well = "fill".into());
        pick_with(&mut draw, &mut st, at(40.0, 40.0, false));
        assert_eq!(st.ui().fill_color.as_deref(), Some("#0000ff"));
        assert_eq!(st.ui().color, "#ff0000");
        assert_eq!(draw.picked.take().as_deref(), Some("#0000ff"));
    }

    #[test]
    fn a_picked_vector_shape_takes_the_colour_the_eyedropper_picks_up_as_one_undo_step() {
        let (mut st, mut draw) = (page(), Draw::new());
        draw.grad_wells = Some(Default::default());
        st.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("low".into())), selection: Some(vec!["a".into()]), ..Default::default() });
        let before = st.history_list().0.len();
        let (choices, pen) = (fl_doc::choices::Choices::new(fl_doc::owners::Owners::new(), None), fl_pen::settings::PenSettings::default());
        let mut cx = Cx { store: &mut st, choices: &choices, pen: &pen, zoom: 1.0, camera: false };
        // Press on the blue square, drag over the white page, let go: colour A ends white, and the picked red square with it.
        draw.down(Tool::Eyedropper, &at(40.0, 40.0, false), &mut cx);
        draw.move_to(&at(90.0, 90.0, false), &mut cx);
        draw.up(&at(90.0, 90.0, false), &mut cx);
        let fill = |st: &Store| list(&st.doc()["drawings"]["dl"], "shapes")[0]["fill"].as_str().unwrap().to_string();
        assert_eq!(st.ui().color, "#ffffff");
        assert_eq!(fill(&st), "#ffffff");
        assert_eq!(st.history_list().0.len(), before + 1, "one press is one undo step");
        // The shape that was not picked keeps its colour.
        assert_eq!(list(&st.doc()["drawings"]["dh"], "shapes")[0]["fill"], "#0000ff");
        st.undo();
        assert_eq!(fill(&st), "#ff0000");
    }

    #[test]
    fn picking_up_a_colour_in_the_pixel_workspace_leaves_vector_shapes_alone() {
        let (mut st, mut draw) = (page(), Draw::new());
        draw.grad_wells = Some(Default::default());
        draw.px.opts.paint_wells = true;
        st.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("low".into())), selection: Some(vec!["a".into()]), ..Default::default() });
        pick_with(&mut draw, &mut st, at(40.0, 40.0, false));
        assert_eq!(st.ui().color, "#0000ff");
        assert_eq!(list(&st.doc()["drawings"]["dl"], "shapes")[0]["fill"], "#ff0000");
    }

    #[test]
    fn a_see_through_spot_says_so_and_changes_nothing() {
        let (mut st, mut draw) = (page(), Draw::new());
        let before = st.ui().color.clone();
        pick_with(&mut draw, &mut st, at(200.0, 20.0, false));
        assert_eq!(st.ui().color, before);
        assert_eq!(draw.hints, vec![NOTHING_THERE.to_string()]);
        // Dragging on does not say it again and again.
        draw.hints.clear();
        let (choices, pen) = (fl_doc::choices::Choices::new(fl_doc::owners::Owners::new(), None), fl_pen::settings::PenSettings::default());
        let mut cx = Cx { store: &mut st, choices: &choices, pen: &pen, zoom: 1.0, camera: false };
        draw.down(Tool::Eyedropper, &at(20.0, 20.0, false), &mut cx);
        draw.move_to(&at(300.0, 300.0, false), &mut cx);
        assert!(draw.hints.is_empty());
        assert_eq!(cx.store.ui().color, "#ff0000");
    }

    #[test]
    fn alt_or_the_option_reads_only_the_layer_you_are_on() {
        let (mut st, mut draw) = (page(), Draw::new());
        st.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some("low".into())), ..Default::default() });
        // Alt: the red layer by itself, so the blue on top is not seen.
        pick_with(&mut draw, &mut st, at(40.0, 40.0, true));
        assert_eq!(st.ui().color, "#ff0000");
        // Plain: what shows.
        pick_with(&mut draw, &mut st, at(40.0, 40.0, false));
        assert_eq!(st.ui().color, "#0000ff");
        // The option does what Alt does.
        draw.settings.pick_active_layer_only = true;
        pick_with(&mut draw, &mut st, at(40.0, 40.0, false));
        assert_eq!(st.ui().color, "#ff0000");
    }

    /// How long one read takes on a page of 4,000 strokes (`cargo test --release -p fl-app one_read -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn one_read_on_a_crowded_page() {
        let st = Store::new(crate::app::canvas::compose::leave_tests::crowded(4000));
        let mut ms = Vec::new();
        for i in 0..30 {
            let t0 = std::time::Instant::now();
            sample_colour(&st, 100.0 + i as f64, 200.0, None, false);
            ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        ms.sort_by(|a, b| a.total_cmp(b));
        eprintln!("one read on 4,000 strokes, ms: median {:.2}, 95th {:.2}", ms[15], ms[28]);
    }
}
