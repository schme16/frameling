//! What the rig tools draw over the page (`drawSkeleton` in `src/rig/tools.ts` and `drawWeightsOverlay` in `weightsTool.ts`): the bones,
//! the bone being drawn, the pink of bones about to go, and the heat map of how much the picked bone pulls each part of a bending layer
//! with the brush's ring on top. Painted with egui straight over the canvas, so none of it is in the picture or an export.

use eframe::egui::{self, epaint, Color32, Pos2, Shape, Stroke};
use fl_doc::doc::find_layer;
use fl_doc::jv::{has, list, s};
use fl_doc::rig::{mesh_at, rig_pose_at, rig_state, RigState};
use fl_doc::rig_ops::{current_rig, paint_bone, paint_target};
use fl_doc::rig_tool::{handles, BoneDrag, BoneLook, RigTools};
use fl_doc::rig_weights::{bone_weights, heat_colour};
use fl_doc::rig_tools::Mesh;
use fl_doc::store::Store;

use crate::app::shell::theme::Palette;

const INK: Color32 = Color32::from_rgb(0x1d, 0x1b, 0x26);

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// One bone as the picture needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub id: String,
    pub base: (f64, f64),
    pub tip: (f64, f64),
    pub pin: bool,
}

/// Where every bone of a rig layer is at `frame`, with whether it is pinned.
pub fn bones_seen(doc: &serde_json::Value, rig: &serde_json::Value, frame: f64) -> Vec<Seen> {
    let st: RigState = rig_state(&rig["rig"], &rig_pose_at(doc, rig, frame));
    st.bones.iter().map(|b| Seen { id: b.id.clone(), base: b.base, tip: b.tip, pin: list(&rig["rig"], "bones").iter().any(|x| s(x, "id") == Some(b.id.as_str()) && has(x, "pin")) }).collect()
}

/// What to show about the bones: which is picked, which the pointer is over, which are about to go.
#[derive(Default)]
pub struct Look<'a> {
    pub selected: Option<&'a str>,
    pub hover: Option<&'a str>,
    pub doomed: &'a [String],
    pub capsule: bool,
    pub faded: bool,
}

/// `drawSkeleton`.
pub fn draw_skeleton(painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> Pos2, pal: &Palette, bones: &[Seen], look: &Look) {
    let (base, sel, pin_c) = (pal.grape, pal.sunny, pal.rose);
    let fade = if look.faded { 0.45 } else { 1.0 };
    for b in bones {
        let doomed = look.doomed.contains(&b.id);
        let on = look.selected == Some(b.id.as_str()) && !doomed;
        let hot = look.hover == Some(b.id.as_str()) || doomed;
        let col = if doomed { pin_c } else if on { sel } else { base };
        let (a, t) = (to_win(b.base), to_win(b.tip));
        let len = ((t.x - a.x).powi(2) + (t.y - a.y).powi(2)).sqrt().max(1e-3);
        let (nx, ny) = ((t.x - a.x) / len, (t.y - a.y) / len);
        if !look.capsule {
            let w = (len * 0.13).min(12.0).max(3.0);
            let (mx, my) = (a.x + nx * len * 0.2, a.y + ny * len * 0.2);
            let pts = vec![a, Pos2::new(mx - ny * w, my + nx * w), t, Pos2::new(mx + ny * w, my - nx * w)];
            let fill = with_alpha(col, fade * if on || hot { 0.7 } else { 0.45 });
            painter.add(Shape::convex_polygon(pts.clone(), fill, Stroke::new(1.5, with_alpha(INK, fade))));
            painter.add(Shape::closed_line(pts, Stroke::new(1.0, with_alpha(col, fade))));
        } else {
            painter.add(Shape::line_segment([a, t], Stroke::new(if on || hot { 9.0 } else { 7.0 }, with_alpha(INK, fade * 0.5))));
            painter.add(Shape::line_segment([a, t], Stroke::new(if on || hot { 6.0 } else { 4.5 }, with_alpha(col, fade * 0.85))));
            painter.circle_filled(a, if on || hot { 4.5 } else { 3.5 }, with_alpha(INK, fade * 0.5));
            painter.circle_filled(t, if on || hot { 4.5 } else { 3.5 }, with_alpha(INK, fade * 0.5));
            painter.circle_filled(a, if on || hot { 3.0 } else { 2.25 }, with_alpha(col, fade * 0.85));
            painter.circle_filled(t, if on || hot { 3.0 } else { 2.25 }, with_alpha(col, fade * 0.85));
        }
        // The joint and the tip.
        painter.circle(a, 4.2, with_alpha(if b.pin { pin_c } else { col }, fade), Stroke::new(1.5, with_alpha(INK, fade)));
        painter.circle(t, 2.6, with_alpha(Color32::WHITE, fade), Stroke::new(1.5, with_alpha(col, fade)));
        if b.pin {
            // A little pin head above the joint.
            painter.line_segment([Pos2::new(a.x, a.y - 5.0), Pos2::new(a.x, a.y - 12.0)], Stroke::new(2.0, with_alpha(pin_c, fade)));
            painter.circle_filled(Pos2::new(a.x, a.y - 13.0), 3.0, with_alpha(pin_c, fade));
        }
    }
}

/// The heat of the brush's bone over the bending layer: triangles split in three so the colours blend across them.
pub fn weights_heat(mesh: &Mesh, posed: &[f64], bone: &str, gold: bool, to_win: &dyn Fn((f64, f64)) -> Pos2) -> (epaint::Mesh, Vec<Shape>) {
    let w = bone_weights(mesh, bone);
    let at = |i: usize| to_win((posed.get(i * 2).copied().unwrap_or(0.0), posed.get(i * 2 + 1).copied().unwrap_or(0.0)));
    let mut out = epaint::Mesh::default();
    let mut edges: Vec<Shape> = Vec::new();
    for tri in mesh.triangles.chunks_exact(3) {
        let (a, b, c) = (tri[0], tri[1], tri[2]);
        let (pa, pb, pc) = (at(a), at(b), at(c));
        let centre = Pos2::new((pa.x + pb.x + pc.x) / 3.0, (pa.y + pb.y + pc.y) / 3.0);
        let mean = (w.get(a).copied().unwrap_or(0.0) + w.get(b).copied().unwrap_or(0.0) + w.get(c).copied().unwrap_or(0.0)) / 3.0;
        for (p, q) in [(a, b), (b, c), (c, a)] {
            let v = (w.get(p).copied().unwrap_or(0.0) + w.get(q).copied().unwrap_or(0.0) + mean) / 3.0;
            let col = if gold {
                Color32::from_rgba_unmultiplied(255, 190, 40, (((0.08 + v * 0.92) * 0.55) * 255.0).round() as u8)
            } else {
                let [r, g, b] = heat_colour(v);
                Color32::from_rgba_unmultiplied(r, g, b, (0.55 * 255.0f64).round() as u8)
            };
            let i = out.vertices.len() as u32;
            out.colored_vertex(centre, col);
            out.colored_vertex(at(p), col);
            out.colored_vertex(at(q), col);
            out.indices.extend([i, i + 1, i + 2]);
        }
        edges.push(Shape::closed_line(vec![pa, pb, pc], Stroke::new(1.0, with_alpha(INK, 0.25))));
    }
    (out, edges)
}

/// Draws whatever the rig tool in hand shows over the page.
pub fn paint(painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> Pos2, zoom: f64, pal: &Palette, store: &Store, tools: &RigTools, tool: &str, doomed: &dyn Fn(&str) -> Vec<String>) {
    if !handles(tool) {
        return;
    }
    let doc = store.doc();
    let frame = store.ui().frame;
    let capsule = tools.ui.look == BoneLook::Capsule;
    if tool == "weights" {
        if let Some(t) = paint_target(doc, store.ui().active_layer_id.as_deref()) {
            let layer = find_layer(doc, Some(&t.layer_id));
            let rig = list(doc, "layers").iter().find(|l| s(l, "id") == Some(t.rig_id.as_str()));
            if let (Some(layer), Some(rig)) = (layer, rig) {
                let mesh = Mesh::from_value(&layer["bind"]["mesh"]);
                let posed = mesh_at(doc, layer, frame).unwrap_or_else(|| mesh.points.clone());
                let bone = paint_bone(doc, &t, tools.ui.selected.as_deref());
                let (heat, edges) = weights_heat(&mesh, &posed, &bone, tools.weights.gold, to_win);
                painter.add(Shape::mesh(heat));
                painter.extend(edges);
                draw_skeleton(painter, to_win, pal, &bones_seen(doc, rig, frame), &Look { selected: Some(&bone), capsule, faded: true, ..Default::default() });
            }
        }
        if let Some(c) = tools.weights.cursor {
            let p = to_win(c);
            let r = (tools.weights.brush.size * zoom) as f32;
            painter.circle_stroke(p, r, Stroke::new(2.5, INK));
            painter.circle_stroke(p, r, Stroke::new(1.2, pal.sunny));
            painter.extend(Shape::dashed_line(&circle_points(p, r * 0.5), Stroke::new(1.0, pal.sunny), 3.0, 3.0));
        }
        return;
    }
    let Some(rig) = current_rig(doc, store.ui().active_layer_id.as_deref()) else {
        paint_ghost(painter, to_win, pal, tools, capsule);
        return;
    };
    let hover = tools.hover.as_deref();
    let doomed_ids: Vec<String> = if tool == "bone-remove" { hover.map(doomed).unwrap_or_default() } else { Vec::new() };
    draw_skeleton(painter, to_win, pal, &bones_seen(doc, rig, frame), &Look { selected: tools.ui.selected.as_deref(), hover, doomed: &doomed_ids, capsule, faded: false });
    paint_ghost(painter, to_win, pal, tools, capsule);
}

/// A bone being drawn, shown as the bone it will be.
fn paint_ghost(painter: &egui::Painter, to_win: &dyn Fn((f64, f64)) -> Pos2, pal: &Palette, tools: &RigTools, capsule: bool) {
    if let Some(BoneDrag::New { from, to, .. }) = &tools.bone_drag {
        if (to.0 - from.0).hypot(to.1 - from.1) > 0.0 {
            let ghost = [Seen { id: "~new".into(), base: *from, tip: *to, pin: false }];
            draw_skeleton(painter, to_win, pal, &ghost, &Look { selected: Some("~new"), capsule, ..Default::default() });
        }
    }
}

fn circle_points(c: Pos2, r: f32) -> Vec<Pos2> {
    let n = 48;
    (0..=n).map(|i| {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        Pos2::new(c.x + r * a.cos(), c.y + r * a.sin())
    }).collect()
}
