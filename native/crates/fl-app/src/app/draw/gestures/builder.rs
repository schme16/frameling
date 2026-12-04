//! The Shape builder (`src/tools/shapeBuilder.ts`): where shapes overlap, they make little regions (the lens where two circles cross, each
//! crescent). Drag across the regions you want as one shape; Alt-drag (or Shift-drag) across the ones you want gone. The region under the
//! pointer lights up as you go, and nothing in the drawing changes until you let go, so the whole drag is one undo step. The cutting is
//! `fl_geom::regions`; this is the pointer, the highlight and the words.

use super::ui::ToWin;
use crate::app::draw::pending::Then;
use crate::app::draw::shapes::Shapes;
use crate::app::draw::{Cx, Draw};
use eframe::egui::{self, Color32, Pos2, Stroke};
use fl_doc::jv::{list, s};
use fl_doc::store::Store;
use fl_geom::boolean::combinable;
use fl_geom::regions::{along, apply_build, build_regions, cluster_at, look_matters, plans_nothing, region_at, Arrangement, BuildLook, BuildPlan};
use fl_geom::shape_util::shape_id;
use fl_pen::stream::ToolPointer;
use std::rc::Rc;

struct Cache {
    key: String,
    from_picked: bool,
    arr: Rc<Arrangement>,
}

struct Drag {
    join: bool,
    arr: Rc<Arrangement>,
    ids: Vec<usize>,
    trail: Vec<(f64, f64)>,
    near: Option<usize>,
}

pub struct Builder {
    /// What a plain drag does: join the bits, or take them away.
    pub join: bool,
    cache: Option<Cache>,
    drag: Option<Drag>,
    hover: Option<(Rc<Arrangement>, usize, bool)>,
    /// A drag that is made once the look question is answered.
    waiting: Option<Drag>,
}

impl Default for Builder {
    fn default() -> Self {
        Builder { join: true, cache: None, drag: None, hover: None, waiting: None }
    }
}

impl Builder {
    pub fn pressed(&self) -> bool {
        self.drag.is_some()
    }
}

fn bits(n: usize) -> String {
    format!("{n} bit{}", if n == 1 { "" } else { "s" })
}

fn words(joined: usize, removed: usize, look: BuildLook, differ: bool) -> String {
    if removed > 0 {
        return format!("Took away {}.", bits(removed));
    }
    if joined == 1 {
        return "Pulled that bit out as a shape of its own.".into();
    }
    let colours = if !differ {
        ""
    } else if look == BuildLook::Dragged {
        " It wears the colours of the bit you started on."
    } else {
        " It wears the bottom shape\u{2019}s colours."
    };
    format!("Joined {} into one shape.{colours}", bits(joined))
}

impl Draw {
    /// The regions for the pointer: of the picked shapes when two or more are picked, else of the shapes lying around it.
    fn builder_arrangement(&mut self, store: &Store, x: f64, y: f64) -> Option<Rc<Arrangement>> {
        let ui = store.ui();
        let d = crate::app::draw::edit::active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("vector"))?;
        let values = list(&d, "shapes");
        let hist = format!("{:?}", store.history_ids());
        let read = Shapes::read(values, &self.items.borrow())?;
        let picked: Vec<_> = read.items.iter().filter(|it| ui.selection.iter().any(|i| i == shape_id(&it.shape)) && combinable(&it.shape)).cloned().collect();
        let key_of = |from: &str, items: &[fl_geom::merge::Item]| format!("{from}|{hist}|{}", items.iter().map(|i| shape_id(&i.shape)).collect::<Vec<_>>().join("|"));
        if picked.len() >= 2 {
            let key = key_of("picked", &picked);
            if let Some(c) = self.gest.builder.cache.as_ref().filter(|c| c.from_picked && c.key == key) {
                return Some(c.arr.clone());
            }
            let arr = Rc::new(crate::app::draw::shapes::with_env(|env| build_regions(&picked, env)));
            self.gest.builder.cache = Some(Cache { key, from_picked: true, arr: arr.clone() });
            return Some(arr);
        }
        // Nothing worth working on is picked: stay with the last set while the pointer is still over one of its regions.
        let same_doc = |c: &Cache| !c.from_picked && c.key.contains(&format!("|{hist}|"));
        if let Some(c) = self.gest.builder.cache.as_ref().filter(|c| same_doc(c) && region_at(&c.arr, x, y, None).is_some()) {
            return Some(c.arr.clone());
        }
        let near = crate::app::draw::shapes::with_env(|env| cluster_at(&read.items, x, y, env));
        if near.is_empty() {
            return self.gest.builder.cache.as_ref().filter(|c| same_doc(c)).map(|c| c.arr.clone());
        }
        let key = key_of("near", &near);
        if let Some(c) = self.gest.builder.cache.as_ref().filter(|c| !c.from_picked && c.key == key) {
            return Some(c.arr.clone());
        }
        let arr = Rc::new(crate::app::draw::shapes::with_env(|env| build_regions(&near, env)));
        self.gest.builder.cache = Some(Cache { key, from_picked: false, arr: arr.clone() });
        Some(arr)
    }

    fn builder_cross(&mut self, x: f64, y: f64) {
        let Some(d) = self.gest.builder.drag.as_mut() else { return };
        let r = region_at(&d.arr, x, y, d.near);
        d.near = r;
        if let Some(id) = r {
            if !d.ids.contains(&id) {
                d.ids.push(id);
            }
        }
    }

    pub(super) fn builder_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if !self.gest_can_edit(cx.store, "The Shape builder") {
            return;
        }
        let Some(arr) = self.builder_arrangement(cx.store, e.x, e.y).filter(|a| !a.regions.is_empty()) else {
            return self.hints.push("Nothing to build here. Draw two or more shapes that overlap, then drag across the bits.".into());
        };
        let flipped = e.alt || e.shift;
        self.gest.builder.drag = Some(Drag { join: self.gest.builder.join != flipped, arr, ids: Vec::new(), trail: vec![(e.x, e.y)], near: None });
        self.gest.builder.hover = None;
        self.builder_cross(e.x, e.y);
        if self.gest.builder.drag.as_ref().is_some_and(|d| d.ids.is_empty()) {
            self.hints.push("Start the drag on a shape.".into());
        }
        self.live_changed = true;
    }

    pub(super) fn builder_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(last) = self.gest.builder.drag.as_ref().and_then(|d| d.trail.last().copied()) else { return };
        for p in along(last, (e.x, e.y), 3.0 / cx.zoom, 96) {
            self.builder_cross(p.0, p.1);
        }
        if let Some(d) = self.gest.builder.drag.as_mut() {
            d.trail.push((e.x, e.y));
        }
        self.live_changed = true;
    }

    pub(super) fn builder_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        if self.gest.builder.drag.is_none() {
            return;
        }
        self.builder_move(e, cx);
        let Some(d) = self.gest.builder.drag.take() else { return };
        if !d.ids.is_empty() {
            self.builder_commit(d, cx);
        }
        self.gest.builder.cache = None;
        self.gest.builder.hover = None;
        self.live_changed = true;
    }

    pub(super) fn builder_cancel(&mut self) {
        self.gest.builder.drag = None;
        self.gest.builder.hover = None;
        self.live_changed = true;
    }

    pub(super) fn builder_hover(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let on_vector = crate::app::draw::edit::active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref()).0.is_some_and(|i| s(&list(cx.store.doc(), "layers")[i], "kind") == Some("vector"));
        let arr = if on_vector { self.builder_arrangement(cx.store, e.x, e.y) } else { None };
        let was = self.gest.builder.hover.as_ref().map(|h| (Rc::as_ptr(&h.0), h.1, h.2));
        let near = self.gest.builder.hover.as_ref().filter(|h| arr.as_ref().is_some_and(|a| Rc::ptr_eq(a, &h.0))).map(|h| h.1);
        let next = arr.and_then(|a| region_at(&a, e.x, e.y, near).map(|id| (a, id, self.gest.builder.join != (e.alt || e.shift))));
        if next.as_ref().map(|h| (Rc::as_ptr(&h.0), h.1, h.2)) != was {
            self.gest.builder.hover = next;
            self.live_changed = true;
        }
    }

    pub(super) fn builder_left(&mut self) {
        self.gest.builder.drag = None;
        self.gest.builder.hover = None;
        self.gest.builder.cache = None;
    }

    /// Makes what the drag asked for, as one undo step.
    fn builder_commit(&mut self, d: Drag, cx: &mut Cx) {
        let plan = if d.join { BuildPlan { join: d.ids.clone(), remove: Vec::new() } } else { BuildPlan { join: Vec::new(), remove: d.ids.clone() } };
        if plans_nothing(&d.arr, &plan) {
            return self.hints.push("That one is a whole shape already. Drag across two or more bits to join them, or Alt-drag to take one away.".into());
        }
        let before = crate::app::draw::active_shapes(cx.store);
        // Not if the drawing has changed since the regions were worked out.
        let have: std::collections::HashSet<&str> = before.iter().filter_map(|v| s(v, "id")).collect();
        if !d.arr.shapes.iter().all(|it| have.contains(shape_id(&it.shape))) {
            return;
        }
        // Which shape the joined one wears: asked once, when it matters (the usual is done and said, with a Change button), then remembered.
        let matters = d.join && look_matters(&d.arr, &d.ids);
        self.gest.builder.waiting = Some(d);
        let q = self.cmds.clone();
        let _ = cx.choices.with_choice("shapes.buildLook", move |v| q.borrow_mut().push(crate::app::draw::clip::ToolCmd::Gest(super::GAct::BuildLook(v == "bottom"))), &fl_doc::choices::AskOpts { matters: Some(matters), gently: Some(fl_doc::choices::Gently::Yes) });
    }

    /// The look is answered: the drag that was waiting is made.
    pub(super) fn builder_made(&mut self, bottom: bool, cx: &mut Cx) {
        let Some(d) = self.gest.builder.waiting.take() else { return };
        let plan = if d.join { BuildPlan { join: d.ids.clone(), remove: Vec::new() } } else { BuildPlan { join: Vec::new(), remove: d.ids.clone() } };
        let label = if d.join { if d.ids.len() == 1 { "Pull a bit out as a shape" } else { "Join bits into a shape" } } else { "Take bits away" };
        let before = crate::app::draw::active_shapes(cx.store);
        let have: std::collections::HashSet<&str> = before.iter().filter_map(|v| s(v, "id")).collect();
        if !d.arr.shapes.iter().all(|it| have.contains(shape_id(&it.shape))) {
            return;
        }
        let look = if bottom { BuildLook::Bottom } else { BuildLook::Dragged };
        let Some(read) = Shapes::read(&before, &self.items.borrow()) else { return };
        let Some(res) = apply_build(&read.items, &d.arr, &plan, look, &mut || fl_doc::doc::uid("")) else { return };
        let values = read.settle(&res.shapes, &mut self.items.borrow_mut());
        let (ids, joined, removed) = (res.ids.clone(), res.joined, res.removed);
        let differ = d.join && look_matters(&d.arr, &d.ids);
        self.change_with(cx, label, None, Then::Select(ids), move |list| *list = values);
        self.says.push(words(joined, removed, look, differ));
    }

    /// The tint over the regions the drag has crossed, the faint outline of every region, and the trail of the drag.
    pub(super) fn builder_paint(&self, painter: &egui::Painter, to: ToWin, zoom: f64, ink: Color32) {
        let b = &self.gest.builder;
        let Some(arr) = b.drag.as_ref().map(|d| &d.arr).or(b.hover.as_ref().map(|h| &h.0)).or(b.cache.as_ref().map(|c| &c.arr)) else { return };
        let rose = Color32::from_rgb(0xff, 0x6f, 0x91);
        // Every region, faint, so you can see what is there to pick up.
        for r in &arr.regions {
            for poly in &r.geom {
                for ring in poly {
                    let pts: Vec<Pos2> = ring.iter().map(|p| to((p[0], p[1]))).collect();
                    painter.extend(egui::Shape::dashed_line(&pts, Stroke::new(1.0, ink.gamma_multiply(0.28)), 3.0, 3.0));
                }
            }
        }
        let light = |ids: &[usize], col: Color32, alpha: f32, striped: bool| {
            for &id in ids {
                let Some(r) = arr.regions.get(id) else { continue };
                for poly in &r.geom {
                    for ring in poly {
                        let pts: Vec<Pos2> = ring.iter().map(|p| to((p[0], p[1]))).collect();
                        painter.add(egui::Shape::convex_polygon(pts.clone(), col.gamma_multiply(alpha), Stroke::NONE));
                        painter.add(egui::Shape::closed_line(pts, Stroke::new(2.0, col)));
                    }
                }
                if striped {
                    let (x0, y0, x1, y1) = (r.bbox.x0, r.bbox.y0, r.bbox.x1, r.bbox.y1);
                    let step = 7.0 / zoom;
                    let mut o = x0 - (y1 - y0);
                    while o < x1 {
                        painter.line_segment([to((o, y1)), to((o + (y1 - y0), y0))], Stroke::new(1.0, col.gamma_multiply(0.5)));
                        o += step;
                    }
                }
            }
        };
        if let Some(d) = b.drag.as_ref() {
            let col = if d.join { ink } else { rose };
            light(&d.ids, col, 0.4, !d.join);
            let pts: Vec<Pos2> = d.trail.iter().map(|p| to(*p)).collect();
            if pts.len() >= 2 {
                painter.add(egui::Shape::line(pts.clone(), Stroke::new(5.0, Color32::from_white_alpha(217))));
                painter.add(egui::Shape::line(pts, Stroke::new(2.5, col)));
            }
        } else if let Some((_, id, join)) = b.hover.as_ref() {
            light(&[*id], if *join { ink } else { rose }, 0.3, !*join);
        }
    }
}
