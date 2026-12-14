//! The paint bucket on vector layers (`src/tools/fill.ts`). It finds the area enclosed around the click (closing small gaps) and adds a
//! fill for it, behind the lines. Clicking paint that is already there recolours it. The heavy lifting is `fl_geom::fill`.
//!
//! Left for later waves: pixel layers (a plain flood fill), gradient wells, and the paint-and-back colour pair of the Pixel workspace.

use super::edit::{active_drawing, active_layer, EditOpts};
use super::pending::Then;
use super::shapes::{with_env, Shapes};
use super::{Cx, Draw};
use fl_doc::doc::{cel_at, uid};
use fl_doc::jv::{list, s};
use fl_doc::path;
use fl_format::types::Shape;
use fl_geom::fill::{fill_region, paths_overlap, FillRegionOptions, FillResult, LoopOverride, Rect};
use fl_geom::hit::point_in_paths;
use fl_geom::merge::{merge_shapes, MergeOptions};
use fl_geom::outline::stroke_outline_whole;
use fl_pen::stream::ToolPointer;
use serde_json::{json, Value};

pub const NO_FILL: &str = "Colour A is set to none. Pick a colour A in the Colours panel, then fill.";
/// With colour A set to none the bucket clears paint instead of pouring it.
pub const NOTHING_TO_CLEAR: &str = "Colour A is none, so the bucket clears paint. There's no paint here to clear.";
pub const LEAK: &str = "That area isn't closed in. Try a bigger gap setting, or close the gap.";
pub const CRAMPED: &str = "There isn't room to check that area from this spot. Click in a roomier part of the shape, or close the gap with a line.";
pub const ON_LINE: &str = "You clicked right on a line. Click inside the area you want to fill.";
pub const OUTSIDE: &str = "That spot is off the canvas. Click inside the area you want to fill.";
pub const NO_DRAWING: &str = "There is nothing to fill on this frame yet. Draw some lines first.";
pub const SAME: &str = "That area is already this colour. Pick a new colour A in the Colours panel, then click again.";

/// Share of an existing fill's ground the new area must cover before the click recolours it instead.
const SAME_AREA: f64 = 0.85;

/// How big a gap in the lines still counts as closed. The options panel picks the other sizes (a later wave).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Gap {
    None,
    Small,
    Medium,
    Large,
}

impl Gap {
    /// The gap width for a preset at the current brush size, in document pixels: a little more with a chunky brush.
    pub fn width(self, brush_size: f64) -> f64 {
        let base = match self {
            Gap::None => return 0.0,
            Gap::Small => 10.0,
            Gap::Medium => 24.0,
            Gap::Large => 48.0,
        };
        let k = 0.75f64.max(2.0f64.min((brush_size.max(1.0) / 8.0).sqrt()));
        (base * k + 0.5).floor()
    }
}

/// The bucket's options (`FillOptions`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FillOptions {
    pub gap: Gap,
    /// Put the new paint above the lines instead of tucked under them.
    pub on_top: bool,
    /// See lines on every visible layer, not just the selected one.
    pub all_layers: bool,
    /// On a pixel layer: recolour every pixel of the clicked colour, not only the joined ones (`allOfColour`).
    pub all_of_colour: bool,
    /// On a pixel layer: how different a colour can be and still count as the clicked one, 0 to 100 percent (`tolerance`).
    pub tolerance: f64,
    /// On a pixel layer: soften the edge of the filled patch with half see-through pixels (anti-aliasing). Off keeps it crisp, the pixel art way.
    /// Only this app has it.
    pub smooth: bool,
}

impl Default for FillOptions {
    fn default() -> Self {
        FillOptions { gap: Gap::Small, on_top: false, all_layers: false, all_of_colour: false, tolerance: 0.0, smooth: false }
    }
}

/// Index just under the lowest line, so new paint sits behind every stroke and path.
pub fn index_below_lines(shapes: &[Value]) -> usize {
    shapes.iter().position(|v| matches!(s(v, "type"), Some("stroke" | "path"))).unwrap_or(shapes.len())
}

/// The topmost shape with paint under the point: a fill, or a path that has a fill colour.
fn paint_at(shapes: &[Value], x: f64, y: f64) -> Option<usize> {
    shapes.iter().rposition(|v| {
        let paints = match s(v, "type") {
            Some("fill") => true,
            Some("path") => v.get("fill").is_some_and(|f| !f.is_null() && f != ""),
            _ => false,
        };
        paints && serde_json::from_value::<Vec<fl_format::types::SubPath>>(v["paths"].clone()).is_ok_and(|p| point_in_paths(&p, x, y))
    })
}

/// The lines the bucket sees: the active drawing, plus every visible vector layer's drawing at this frame when asked. Paint counts as a
/// wall only where it can be seen standing on the page: the fills on layers above the one being filled (and not on a merge layer, where
/// every fill's edge is a wall already).
fn barrier_shapes(doc: &Value, frame: f64, own: &[Value], all_layers: bool, active: Option<&str>, with_fills: bool) -> Vec<Value> {
    let mut out: Vec<Value> = own.to_vec();
    if !all_layers {
        return out;
    }
    let layers = list(doc, "layers");
    let active_at = active.and_then(|a| layers.iter().position(|l| s(l, "id") == Some(a)));
    for (i, l) in layers.iter().enumerate() {
        if Some(i) == active_at || s(l, "id") == active || !fl_doc::jv::has(l, "visible") || s(l, "kind") != Some("vector") {
            continue;
        }
        let Some(ci) = cel_at(l, frame) else { continue };
        let Some(d) = fl_format::packed::drawing(doc, s(&list(l, "cels")[ci], "drawingId").unwrap_or("")) else { continue };
        let d = &*d;
        if s(d, "kind") != Some("vector") {
            continue;
        }
        let above = active_at.is_none_or(|a| i > a);
        for sh in list(d, "shapes") {
            if s(sh, "type") == Some("instance") || (s(sh, "type") == Some("fill") && !(with_fills && above)) {
                continue;
            }
            out.push(sh.clone());
        }
    }
    out
}

impl Draw {
    /// A click with the bucket.
    pub(super) fn bucket_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let (li, problem) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if let Some(p) = problem {
            return self.say(p);
        }
        let Some(li) = li else { return self.say(super::edit::EditResult::NoLayer) };
        if s(&list(cx.store.doc(), "layers")[li], "kind") == Some("pixel") {
            return self.pixel_fill(e, cx);
        }
        if s(&list(cx.store.doc(), "layers")[li], "kind") != Some("vector") {
            self.hints.push("The paint bucket works on vector layers for now. Pick a vector layer in the timeline first.".into());
            return;
        }
        let ui = cx.store.ui();
        // The bucket pours colour A, the same colour the brush paints with.
        let Some(color) = fl_doc::colour::colour_a(ui) else {
            return self.bucket_clear(e, cx);
        };
        let (frame, brush_size, active) = (ui.frame, ui.brush.size, ui.active_layer_id.clone());
        let doc = cx.store.doc();
        let drawing = active_drawing(doc, active.as_deref(), frame);
        let opts = self.fill;
        // With lines from all layers, the colour layer can start empty: the first fill makes its drawing.
        if (drawing.is_none() && !opts.all_layers) || drawing.as_deref().is_some_and(|d| s(d, "kind") != Some("vector")) {
            self.hints.push(NO_DRAWING.into());
            return;
        }
        let own: Vec<Value> = drawing.as_deref().map(|d| list(d, "shapes").to_vec()).unwrap_or_default();
        let (w, h) = (fl_doc::jv::f(doc, "width"), fl_doc::jv::f(doc, "height"));
        let bounds = Rect { x: 0.0, y: 0.0, width: w, height: h };
        // On a merge layer the lines are painted areas themselves, so their edges are the walls.
        let merge = super::is_merge(cx.store);
        let lid = s(&list(doc, "layers")[li], "id").map(String::from);
        let lines = barrier_shapes(doc, frame, &own, opts.all_layers, lid.as_deref(), !merge);
        let typed: Vec<Shape> = lines.iter().filter_map(|v| serde_json::from_value::<Shape>(v.clone()).ok()).collect();
        let outline = |st: &fl_format::types::StrokeShape| stroke_outline_whole(st);
        let res = fill_region(&typed, fl_geom::bezier::v(e.x, e.y), &FillRegionOptions { gap: Some(opts.gap.width(brush_size)), bounds, max_pixels: None, include_fills: merge, fit: LoopOverride::default() }, &outline);
        let hit = paint_at(&own, e.x, e.y);

        let paths = match &res {
            FillResult::Outside { .. } => return self.hints.push(OUTSIDE.into()),
            FillResult::OnLine { .. } => return self.hints.push(ON_LINE.into()),
            FillResult::Ok { paths, .. } => Some(paths.clone()),
            _ => None,
        };
        // Paint is already here and the lines around it have not changed (or have leaked since): recolour it.
        if let Some(hi) = hit {
            let hv = &own[hi];
            let hit_paths: Vec<fl_format::types::SubPath> = serde_json::from_value(hv["paths"].clone()).unwrap_or_default();
            if paths.as_ref().is_none_or(|p| paths_overlap(p, &hit_paths, bounds, None) >= SAME_AREA) {
                let current = if s(hv, "type") == Some("fill") { s(hv, "color") } else { s(hv, "fill") };
                if current.is_some_and(|c| c.eq_ignore_ascii_case(&color)) && hv.get("gradient").is_none() && hv.get("fillGradient").is_none() {
                    return self.hints.push(SAME.into());
                }
                let id = s(hv, "id").unwrap_or("").to_string();
                let mut recoloured = hv.clone();
                let is_fill = s(hv, "type") == Some("fill");
                if is_fill {
                    recoloured["color"] = json!(color);
                    recoloured.as_object_mut().map(|o| o.remove("gradient"));
                } else {
                    recoloured["fill"] = json!(color);
                    recoloured.as_object_mut().map(|o| o.remove("fillGradient"));
                }
                let then = Then::Pop { x: e.x, y: e.y, color: color.clone() };
                if merge && is_fill && hv.get("group").is_none() {
                    // Recoloured paint joins any paint of the new colour it touches.
                    let before = own.clone();
                    let at = before.iter().position(|x| s(x, "id") == Some(&id)).unwrap_or(0);
                    let rest: Vec<Value> = before.into_iter().filter(|x| s(x, "id") != Some(&id)).collect();
                    let next = self.merged_under(&rest, recoloured, Some(at as f64));
                    if let Some(next) = next {
                        self.set_shapes(cx, "Recolour fill", next, then);
                    }
                    return;
                }
                self.edit(cx, "Recolour fill", EditOpts::default(), then, move |d, t| {
                    if let Some(Value::Array(shapes)) = d.at(&path!["drawings", &t.drawing_id, "shapes"]) {
                        if let Some(slot) = shapes.iter_mut().find(|x| s(x, "id") == Some(&id)) {
                            *slot = recoloured;
                        }
                    }
                });
                return;
            }
        }
        let Some(paths) = paths else {
            return self.hints.push(if matches!(res, FillResult::Cramped { .. }) { CRAMPED } else { LEAK }.into());
        };
        let mut shape = json!({"id": uid("f"), "type": "fill", "paths": super::stroke::norm(serde_json::to_value(&paths).expect("paths are JSON")), "color": color, "opacity": 1});
        self.with_well_gradients(cx.store, &mut shape);
        let then = Then::Pop { x: e.x, y: e.y, color: color.clone() };
        if merge {
            // Paint only covers empty ground, and joins any of its own colour it touches.
            let at = index_below_lines(&own);
            if let Some(next) = self.merged_under(&own, shape, Some(at as f64)) {
                self.set_shapes(cx, "Fill", next, then);
            }
            return;
        }
        let on_top = opts.on_top;
        self.edit(cx, "Fill", EditOpts::default(), then, move |d, t| {
            if let Some(Value::Array(shapes)) = d.at(&path!["drawings", &t.drawing_id, "shapes"]) {
                // Behind every line, so lines always read on top of paint (unless asked otherwise).
                let at = if on_top { shapes.len() } else { index_below_lines(shapes) };
                shapes.insert(at, shape);
            }
        });
    }

    /// The bucket with colour A set to none: a click on paint takes it away. A fill goes; a closed shape keeps its outline and loses its
    /// inside.
    fn bucket_clear(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let ui = cx.store.ui();
        let (frame, active) = (ui.frame, ui.active_layer_id.clone());
        let Some(drawing) = active_drawing(cx.store.doc(), active.as_deref(), frame) else {
            return self.hints.push(NOTHING_TO_CLEAR.into());
        };
        let own: Vec<Value> = list(&drawing, "shapes").to_vec();
        let Some(hi) = paint_at(&own, e.x, e.y) else {
            return self.hints.push(NOTHING_TO_CLEAR.into());
        };
        let id = s(&own[hi], "id").unwrap_or("").to_string();
        let is_fill = s(&own[hi], "type") == Some("fill");
        self.edit(cx, "Clear fill", EditOpts::default(), Then::Nothing, move |d, t| {
            if let Some(Value::Array(shapes)) = d.at(&path!["drawings", &t.drawing_id, "shapes"]) {
                if is_fill {
                    shapes.retain(|x| s(x, "id") != Some(&id));
                } else if let Some(slot) = shapes.iter_mut().find(|x| s(x, "id") == Some(&id)) {
                    if let Some(o) = slot.as_object_mut() {
                        o.insert("fill".into(), Value::Null);
                        o.remove("fillGradient");
                    }
                }
            }
        });
    }

    /// `mergeShapes(before, [shape], { under: true, at })` as document values.
    fn merged_under(&mut self, before: &[Value], shape: Value, at: Option<f64>) -> Option<Vec<Value>> {
        let have = {
            let cache = self.items.borrow();
            Shapes::read(before, &cache)
        }?;
        let incoming = {
            let cache = self.items.borrow();
            Shapes::read(std::slice::from_ref(&shape), &cache)
        }?;
        let r = with_env(|env| merge_shapes(&have.items, &incoming.items, &MergeOptions { under: true, at }, env));
        Some(super::merge_values(&have, &incoming, &r.shapes, &mut self.items.borrow_mut()))
    }
}
