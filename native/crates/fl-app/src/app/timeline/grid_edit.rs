//! Working the frames area with the pointer and the keys (`onDown`, `onMove`, `onUp`, `onDouble`, `onContext` and `onKey` in
//! `Grid.tsx`): a press starts an [`Edit`], the move works out where it would land (a [`Ghost`], drawn but not yet done), and the
//! release does it through the ops, so one drag is one undo step. What each sum is lives in `drag.rs` and `hit.rs`; the menus in
//! `grid_menus.rs`; the name box in `name_box.rs`.

use egui::{pos2, vec2, Color32, Context, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Ui};
use fl_doc::jv::{f, has, list, s, s_or_empty};
use fl_doc::store::{Store, UiPatch};
use fl_doc::tl::edit::Clash;
use fl_doc::tl::{id_of, retime, tidy};

use crate::app::shell::pointer::Pointer;
use super::clip_layout::chip_box;
use super::drag::{self, Edge, Edit, Ghost, IoEdge, KeyMove, KeysDrag};
use super::edit::menu::{self, Menu};
use super::geometry;
use super::grid_menus;
use super::hit::{self, Spot};
use fl_doc::doc::cel_at;
use super::layout::{row_at_y, RowKind};
use super::matters::hold_longer_matters;
use super::name_box::{self, NameBox};
use super::state::{EditKind, Editing};
use super::style::{mix, soft, Env, Sizes};
use super::{Drag, TimelinePanel};

/// What the grid's editing remembers between frames.
#[derive(Default)]
pub struct GridEdit {
    pub edit: Option<Edit>,
    pub ghost: Option<Ghost>,
    menu: Option<(Menu, bool)>,
    /// The name box that is open: what it is for, the text, and whether it has just opened.
    name: Option<(Editing, String, bool)>,
    /// A plain click on a frame, to offer in-betweens when it lets go.
    click: Option<(Pos2, String, f64)>,
    /// The offer of in-betweens that is showing, and the stretches that were turned down.
    pub offer: super::tween_offer::OfferState,
    /// Where the pill of that offer was drawn last frame (for the pointer, and for the checks that press it).
    pub shown: Option<super::offer_ui::OfferBox>,
    /// Where the arrow keys have got to along the rows (see `walk.rs`).
    walk: super::walk::Cursor,
}

/// Where the grid is on screen.
#[derive(Clone, Copy)]
pub struct Geo {
    /// Screen x of frame 0 and screen y of the top of the first row.
    pub ox: f32,
    pub oy: f32,
    pub top: f32,
    pub rows_grid: Rect,
    pub sizes: Sizes,
    pub cw: f32,
    pub detailed: bool,
    pub length: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Region {
    Ruler,
    Markers,
    Clips,
    Rows,
}

impl Geo {
    fn region(&self, y: f32) -> Region {
        if y < self.top + self.sizes.ruler_h {
            Region::Ruler
        } else if y < self.top + self.sizes.ruler_h + self.sizes.marks_h {
            Region::Markers
        } else if y < self.top + self.sizes.ruler_h + self.sizes.marks_h + self.sizes.clips_h {
            Region::Clips
        } else {
            Region::Rows
        }
    }
    pub(super) fn fx(&self, frame: f64) -> f32 {
        self.ox + frame as f32 * self.cw
    }
    fn frame(&self, x: f32, clamp: bool) -> f64 {
        geometry::frame_at_x((x - self.ox) as f64, self.cw as f64, if clamp { self.length - 1.0 } else { f64::INFINITY })
    }
    fn markers_y(&self) -> f32 {
        self.top + self.sizes.ruler_h
    }
    fn clips_y(&self) -> f32 {
        self.top + self.sizes.ruler_h + self.sizes.marks_h
    }
}

fn clash_for(choice: &str, alt: bool) -> Clash {
    let c = choice == "cover";
    if c != alt { Clash::Trim } else { Clash::Push }
}

impl TimelinePanel {
    fn in_symbol(store: &Store) -> bool {
        !list(store.doc(), "editing").is_empty()
    }

    /// A press in the ruler, the markers, the clips or the rows. True when it started something (else the old click handling runs).
    pub(super) fn ge_press(&mut self, env: &Env, ui: &Ui, store: &mut Store, g: Geo, pt: Pos2, shift: bool, alt: bool) -> bool {
        let region = g.region(pt.y);
        if region == Region::Rows && !g.rows_grid.contains(pt) {
            return false;
        }
        // A press on the offer of in-betweens starts no drag: it is left alone for its own click.
        if self.offer_now(ui, env, store, g).is_some_and(|b| b.pill.contains(pt)) {
            return true;
        }
        self.ge.click = None;
        let frame = g.frame(pt.x, true);
        let doc = store.doc().clone();
        let cw = g.cw as f64;
        let edit = match region {
            Region::Ruler => {
                let ex = g.fx(f(&doc, "length"));
                let range = tidy::in_out_range(&doc);
                if (pt.x - ex).abs() <= 6.0 {
                    Some(Edit::Length)
                } else if let Some((a, b)) = range.filter(|_| g.detailed || true) {
                    let (l, r) = (g.fx(a) - 1.0, g.fx(b + 1.0) - 7.0);
                    if pt.x >= l && pt.x <= l + 8.0 {
                        Some(Edit::InOutEdge { edge: IoEdge::In })
                    } else if pt.x >= r && pt.x <= r + 8.0 {
                        Some(Edit::InOutEdge { edge: IoEdge::Out })
                    } else {
                        None
                    }
                } else {
                    None
                }
                .or_else(|| if shift { Some(Edit::InOut { a: frame }) } else { None })
            }
            Region::Markers if !Self::in_symbol(store) => {
                let found = list(&doc, "markers").iter().find(|m| {
                    let x = g.fx(f(m, "frame"));
                    let w = ui.painter().layout_no_wrap(s_or_empty(m, "name").to_string(), env.font(400, 11.0), env.pal.text).size().x;
                    pt.x >= x - 1.0 && pt.x <= x + hit::marker_w(w)
                });
                found.map(|m| Edit::Marker { id: id_of(m).to_string(), start_x: pt.x, moved: false })
            }
            Region::Clips if !Self::in_symbol(store) => {
                let on = list(&doc, "clips").iter().find_map(|c| {
                    let b = chip_box(f(c, "start"), f(c, "end"), cw);
                    let x0 = g.ox + b.left as f32;
                    (pt.x >= x0 && pt.x <= x0 + b.width as f32).then(|| (id_of(c).to_string(), pt.x - x0, b.width as f32, b.edge as f32))
                });
                Some(match on {
                    Some((id, dx, _w, edge)) if edge > 0.0 && dx <= edge => Edit::ClipEdge { id, edge: Edge::Start },
                    Some((id, dx, w, edge)) if edge > 0.0 && dx >= w - edge => Edit::ClipEdge { id, edge: Edge::End },
                    Some((id, ..)) => Edit::Clip { id, start_x: pt.x, moved: false },
                    None => Edit::ClipNew { a: frame },
                })
            }
            Region::Markers | Region::Clips => return true,
            Region::Rows => {
                let ctrl = ui.ctx().input(|i| i.modifiers.command);
                return self.ge_press_rows(store, &doc, g, pt, shift, ctrl, alt);
            }
        };
        match edit {
            Some(e) => {
                if let Edit::InOut { a } = &e {
                    self.ge.ghost = Some(Ghost::InOut { start: *a, end: *a });
                }
                self.ge.edit = Some(e);
                self.drag = Some(Drag::Edit);
            }
            None if region == Region::Ruler => {
                Self::go_to(store, frame);
                self.drag = Some(Drag::Scrub);
            }
            None => {}
        }
        true
    }

    fn ge_press_rows(&mut self, store: &mut Store, doc: &serde_json::Value, g: Geo, pt: Pos2, shift: bool, ctrl: bool, _alt: bool) -> bool {
        let Some(cache) = self.cache.as_ref() else { return false };
        let y = (pt.y - g.oy) as f64;
        let Some(i) = row_at_y(&cache.layout, y).filter(|_| y >= 0.0 && y <= cache.layout.height) else { return true };
        let row = cache.layout.rows[i].clone();
        let f_at = g.frame(pt.x, true);
        let (layer_id, is_prop) = match &row.kind {
            RowKind::Folder { .. } => return true,
            RowKind::Prop { layer, .. } => (id_of(&list(doc, "layers")[*layer]).to_string(), true),
            RowKind::Layer { layer, .. } => (id_of(&list(doc, "layers")[*layer]).to_string(), false),
        };
        let spot = hit::spot_in_row(doc, &row, (pt.x - g.ox) as f64, y - row.y, g.cw as f64, g.detailed);
        match spot {
            Spot::Key { r#ref, .. } if g.detailed => {
                let was = self.tl.keys.contains(&r#ref);
                if shift {
                    if was { self.tl.keys.remove(&r#ref); } else { self.tl.keys.insert(r#ref.clone()); }
                } else if !was {
                    self.tl.pick_keys([r#ref.clone()], false);
                }
                let refs: Vec<String> = self.tl.keys.iter().cloned().collect();
                let rr: Vec<&str> = refs.iter().map(String::as_str).collect();
                let grab = retime::first_frame_of(doc, &[r#ref.as_str()]).unwrap_or(f_at);
                Self::pick_layer(store, &layer_id, Some(grab));
                self.ge.click = None;
                if !self.tl.keys.contains(&r#ref) {
                    return true;
                }
                let spots = hit::key_spots(doc, &cache.layout, &self.tl.keys);
                let _ = rr;
                self.ge.edit = Some(Edit::Keys(Box::new(KeysDrag { refs, start_x: pt.x, grab, r#ref, was_picked: was && !shift, moved: false, last: 0.0, spots })));
                self.drag = Some(Drag::Edit);
                true
            }
            Spot::Empty if g.detailed && (is_prop || shift) => {
                Self::pick_layer(store, &layer_id, Some(f_at));
                self.ge.edit = Some(Edit::Box { x0: pt.x - g.ox, y0: pt.y - g.oy, add: shift });
                self.ge.ghost = Some(Ghost::Box { x0: pt.x - g.ox, y0: pt.y - g.oy, x1: pt.x - g.ox, y1: pt.y - g.oy });
                self.drag = Some(Drag::Edit);
                true
            }
            Spot::Cel { cel } if (shift || ctrl) && !is_prop => {
                // Shift or Ctrl on a drawing picks it too (or lets it go), so a frame can be added to or taken off several at once.
                // With nothing picked yet, the drawing you were on comes along, as the first of the run.
                let Some(l) = list(doc, "layers").iter().find(|l| id_of(l) == layer_id) else { return true };
                let r = super::tracks::cel_ref(&layer_id, id_of(&list(l, "cels")[cel]));
                if self.tl.keys.is_empty() {
                    let ui = store.ui();
                    let here = ui.active_layer_id.as_deref().and_then(|a| list(doc, "layers").iter().find(|l| id_of(l) == a));
                    if let Some((hl, ci)) = here.and_then(|hl| fl_doc::doc::cel_at(hl, ui.frame).map(|ci| (hl, ci))) {
                        self.tl.keys.insert(super::tracks::cel_ref(id_of(hl), id_of(&list(hl, "cels")[ci])));
                    }
                }
                if !self.tl.keys.remove(&r) {
                    self.tl.keys.insert(r);
                }
                Self::pick_layer(store, &layer_id, Some(f_at));
                self.ge.click = None;
                self.drag = Some(Drag::Scrub);
                true
            }
            other => {
                if !shift {
                    self.tl.clear_keys();
                }
                if is_prop {
                    Self::pick_layer(store, &layer_id, Some(f_at));
                    self.drag = Some(Drag::Scrub);
                    return true;
                }
                let handle = matches!(other, Spot::Handle { .. });
                self.ge.click = (!handle).then(|| (pt, layer_id.clone(), f_at));
                Self::pick_layer(store, &layer_id, Some(f_at));
                let layer = list(doc, "layers").iter().find(|l| id_of(l) == layer_id);
                match (other, layer) {
                    (Spot::Handle { cel }, Some(l)) => {
                        self.ge.edit = Some(Edit::Resize { layer_id, cel_id: id_of(&list(l, "cels")[cel]).to_string() });
                        self.drag = Some(Drag::Edit);
                    }
                    (Spot::Cel { cel }, Some(l)) => {
                        let c = &list(l, "cels")[cel];
                        self.ge.edit = Some(Edit::Move { layer_id, cel_id: id_of(c).to_string(), grab: f_at - f(c, "start"), start: pt, moved: false });
                        self.drag = Some(Drag::Edit);
                    }
                    _ => self.drag = Some(Drag::Scrub),
                }
                true
            }
        }
    }

    /// The pointer moves while an edit is going: work out where it would land.
    pub(super) fn ge_drag(&mut self, store: &mut Store, g: Geo, pt: Pos2, alt: bool) {
        let Some(edit) = self.ge.edit.clone() else { return };
        let doc = store.doc();
        let cw = g.cw as f64;
        match edit {
            Edit::Scrub { .. } => {}
            Edit::Length => self.ge.ghost = Some(Ghost::Length(drag::length_at((pt.x - g.ox) as f64, cw))),
            Edit::Move { layer_id, cel_id, grab, start, moved } => {
                if !moved && drag::is_click(start, pt) {
                    return;
                }
                if let Some(Edit::Move { moved, .. }) = self.ge.edit.as_mut() {
                    *moved = true;
                }
                let from = list(doc, "layers").iter().find(|l| id_of(l) == layer_id);
                let cel = from.and_then(|l| list(l, "cels").iter().find(|c| id_of(c) == cel_id));
                let (Some(from), Some(cel)) = (from, cel) else { return };
                let under = self.cache.as_ref().and_then(|c| row_at_y(&c.layout, (pt.y - g.oy) as f64).map(|i| c.layout.rows[i].clone()));
                let target = match under.map(|r| r.kind) {
                    Some(RowKind::Layer { layer, .. }) => list(doc, "layers").get(layer).filter(|l| s(l, "kind") == s(from, "kind")).unwrap_or(from),
                    _ => from,
                };
                self.ge.ghost = Some(Ghost::Cel { layer_id: id_of(target).to_string(), start: drag::cel_drop_start(g.frame(pt.x, false), grab), length: f(cel, "length"), trim: alt });
            }
            Edit::Resize { layer_id, cel_id } => {
                let cel = list(doc, "layers").iter().find(|l| id_of(l) == layer_id).and_then(|l| list(l, "cels").iter().find(|c| id_of(c) == cel_id));
                let Some(cel) = cel else { return };
                self.ge.ghost = Some(Ghost::Cel { layer_id, start: f(cel, "start"), length: drag::cel_resized(f(cel, "start"), g.frame(pt.x, false)), trim: alt });
            }
            Edit::Keys(mut k) => {
                if !k.moved && (pt.x - k.start_x).abs() < drag::SLOP {
                    return;
                }
                k.moved = true;
                let by = ((pt.x - k.start_x) as f64 / cw).round();
                let stretch = alt && k.refs.len() > 1;
                let key = if stretch { by + 0.5 } else { by };
                if key == k.last && self.ge.ghost.is_some() {
                    self.ge.edit = Some(Edit::Keys(k));
                    return;
                }
                k.last = key;
                let rr: Vec<&str> = k.refs.iter().map(String::as_str).collect();
                self.ge.ghost = drag::key_ghost(doc, &rr, k.grab, by, alt).map(|(by, text)| Ghost::Keys { by, text });
                self.ge.edit = Some(Edit::Keys(k));
            }
            Edit::Box { x0, y0, .. } => self.ge.ghost = Some(Ghost::Box { x0, y0, x1: pt.x - g.ox, y1: pt.y - g.oy }),
            Edit::Marker { id, start_x, moved } => {
                if !moved && (pt.x - start_x).abs() < drag::SLOP {
                    return;
                }
                if let Some(Edit::Marker { moved, .. }) = self.ge.edit.as_mut() {
                    *moved = true;
                }
                self.ge.ghost = Some(Ghost::Marker { id, frame: g.frame(pt.x, true) });
            }
            Edit::ClipNew { a } => {
                let fr = g.frame(pt.x, true);
                self.ge.ghost = Some(Ghost::Clip { id: None, start: a.min(fr), end: a.max(fr) });
            }
            Edit::Clip { start_x, moved, .. } => {
                if !moved && (pt.x - start_x).abs() < drag::SLOP {
                    return;
                }
                if let Some(Edit::Clip { moved, .. }) = self.ge.edit.as_mut() {
                    *moved = true;
                }
            }
            Edit::InOut { a } => {
                let fr = g.frame(pt.x, true);
                self.ge.ghost = Some(Ghost::InOut { start: a.min(fr), end: a.max(fr) });
            }
            Edit::InOutEdge { edge } => {
                let (a, b) = drag::io_edge_range(tidy::in_out_range(doc), f(doc, "length"), edge, g.frame(pt.x, true));
                self.ge.ghost = Some(Ghost::InOut { start: a, end: b });
            }
            Edit::ClipEdge { id, edge } => {
                let Some(c) = list(doc, "clips").iter().find(|c| id_of(c) == id) else { return };
                let (a, b) = drag::clip_edge_range(f(c, "start"), f(c, "end"), edge, g.frame(pt.x, true));
                self.ge.ghost = Some(Ghost::Clip { id: Some(id), start: a, end: b });
            }
        }
    }

    /// Escape drops what is being dragged.
    pub(super) fn ge_cancel(&mut self) {
        self.ge.edit = None;
        self.ge.ghost = None;
        self.drag = None;
    }

    /// The pointer lets go: do it.
    pub(super) fn ge_release(&mut self, store: &mut Store, g: Geo, pt: Pos2, alt: bool) {
        let (edit, ghost) = (self.ge.edit.take(), self.ge.ghost.take());
        let Some(hub) = self.hub.clone() else { return };
        let Some(edit) = edit else { return };
        match (edit, ghost) {
            (Edit::Length, Some(Ghost::Length(n))) => {
                hub.run(store, |ops| ops.set_doc_length(n));
            }
            (Edit::Move { layer_id, cel_id, moved: true, .. }, Some(Ghost::Cel { layer_id: to, start, length, .. })) => {
                let matters = list(store.doc(), "layers").iter().find(|l| id_of(l) == to).is_none_or(|l| hold_longer_matters(list(l, "cels"), &cel_id, start, length));
                hub.ask("timeline.holdLonger", Some(matters), !alt, move |store, hub, c| {
                    let clash = clash_for(c, alt);
                    let other = (to != layer_id).then_some(to.clone());
                    hub.run_say(store, |ops| ops.move_cel(&layer_id, &cel_id, start, clash, other.as_deref()));
                });
                hub.run_pending(store);
            }
            (Edit::Resize { layer_id, cel_id }, Some(Ghost::Cel { start, length, .. })) => {
                let matters = list(store.doc(), "layers").iter().find(|l| id_of(l) == layer_id).is_none_or(|l| hold_longer_matters(list(l, "cels"), &cel_id, start, length));
                hub.ask("timeline.holdLonger", Some(matters), !alt, move |store, hub, c| {
                    let clash = clash_for(c, alt);
                    hub.run_say(store, |ops| ops.resize_cel(&layer_id, &cel_id, length, clash));
                });
                hub.run_pending(store);
            }
            (Edit::Keys(k), ghost) => {
                if !k.moved {
                    // A plain click on one of several picked keys picks just that one.
                    if k.was_picked && self.tl.keys.len() > 1 {
                        self.tl.pick_keys([k.r#ref.clone()], false);
                    }
                } else if let Some(Ghost::Keys { by, .. }) = ghost {
                    let rr: Vec<&str> = k.refs.iter().map(String::as_str).collect();
                    let shift_by = by.map(k.grab) - k.grab;
                    let out = match by {
                        KeyMove::Scale { factor, anchor } => hub.run(store, |ops| ops.scale_keys(&rr, factor, Some(anchor))),
                        KeyMove::Shift(_) => hub.run(store, |ops| ops.move_keys(&rr, shift_by, None)),
                    };
                    match out {
                        Ok(refs) => {
                            self.tl.pick_keys(refs, false);
                            store.set_ui(UiPatch { frame: Some(drag::frame_after(k.grab, shift_by)), ..Default::default() });
                        }
                        Err(why) if !why.is_empty() => hub.say(&why),
                        Err(_) => {}
                    }
                }
            }
            (Edit::Box { add, .. }, Some(Ghost::Box { x0, y0, x1, y1 })) => {
                let (f0, f1, ya, yb) = drag::box_range(x0, y0, x1, y1, g.cw as f64);
                if let Some(cache) = self.cache.as_ref() {
                    let found = hit::keys_in(store.doc(), &cache.layout, ya, yb, f0, f1);
                    self.tl.pick_keys(found, add);
                }
            }
            (Edit::Marker { id, moved, .. }, ghost) => {
                if let (true, Some(Ghost::Marker { frame, .. })) = (moved, ghost) {
                    hub.run(store, |ops| ops.move_marker(&id, frame));
                } else if let Some(m) = list(store.doc(), "markers").iter().find(|m| id_of(m) == id) {
                    let fr = f(m, "frame");
                    store.set_ui(UiPatch { frame: Some(fr), ..Default::default() });
                }
            }
            (Edit::ClipNew { .. }, Some(Ghost::Clip { start, end, .. })) if end > start => {
                let o = hub.run_say(store, |ops| ops.add_clip(start, end, None));
                if let Some(id) = o.id.filter(|_| o.ok) {
                    self.tl.editing = Some(Editing { kind: EditKind::Clip, id });
                }
            }
            (Edit::Clip { id, moved: false, .. }, _) => self.pick_clip_toggle(store, &id),
            (Edit::ClipEdge { id, .. }, Some(Ghost::Clip { start, end, .. })) => {
                hub.run(store, |ops| ops.set_clip_range(&id, start, end));
            }
            (Edit::InOut { .. }, Some(Ghost::InOut { start, end })) | (Edit::InOutEdge { .. }, Some(Ghost::InOut { start, end })) => {
                // A shift-click without a drag just moves the playhead.
                if start == end && matches!(self.ge.edit, None) && tidy::in_out_range(store.doc()).is_none() && pt.x == pt.x {
                    Self::go_to(store, start);
                }
                hub.run(store, |ops| ops.set_in_out(start, end));
                if has(store.doc(), "inOut") {
                    self.tl.clip_id = None;
                }
            }
            _ => {}
        }
        let _ = g;
    }

    /// `pickClip`: picks a clip to play on its own, or lets go of it when it is the picked one.
    pub(super) fn pick_clip_toggle(&mut self, store: &mut Store, id: &str) {
        let Some(c) = list(store.doc(), "clips").iter().find(|c| id_of(c) == id).cloned() else { return };
        let on = if self.tl.clip_id.as_deref() == Some(id) { None } else { Some(id.to_string()) };
        self.tl.clip_id = on.clone();
        let frame = store.ui().frame;
        if on.is_some() && (frame < f(&c, "start") || frame > f(&c, "end")) {
            store.set_ui(UiPatch { frame: Some(f(&c, "start")), ..Default::default() });
        }
    }

    // ------------------------------------------------------------ double clicks and right clicks

    /// A double click: name what is under it (or make a marker).
    pub(super) fn ge_double(&mut self, env: &Env, ui: &Ui, store: &mut Store, g: Geo, pt: Pos2) {
        let Some(hub) = self.hub.clone() else { return };
        let doc = store.doc().clone();
        let frame = g.frame(pt.x, true);
        match g.region(pt.y) {
            Region::Markers if !Self::in_symbol(store) => {
                let m = list(&doc, "markers").iter().find(|m| {
                    let x = g.fx(f(m, "frame"));
                    let w = ui.painter().layout_no_wrap(s_or_empty(m, "name").to_string(), env.font(400, 11.0), env.pal.text).size().x;
                    pt.x >= x - 1.0 && pt.x <= x + hit::marker_w(w)
                });
                match m {
                    Some(m) => self.tl.editing = Some(Editing { kind: EditKind::Marker, id: id_of(m).to_string() }),
                    None => grid_menus::add_marker_at(store, &hub, frame),
                }
            }
            Region::Clips if !Self::in_symbol(store) => {
                let cw = g.cw as f64;
                let c = list(&doc, "clips").iter().find(|c| {
                    let b = chip_box(f(c, "start"), f(c, "end"), cw);
                    pt.x >= g.ox + b.left as f32 && pt.x <= g.ox + (b.left + b.width) as f32
                });
                if let Some(c) = c {
                    self.tl.editing = Some(Editing { kind: EditKind::Clip, id: id_of(c).to_string() });
                }
            }
            Region::Rows if g.rows_grid.contains(pt) => {
                let Some(cache) = self.cache.as_ref() else { return };
                let y = (pt.y - g.oy) as f64;
                let Some(i) = row_at_y(&cache.layout, y) else { return };
                let row = &cache.layout.rows[i];
                if let RowKind::Layer { layer, .. } = &row.kind {
                    let l = &list(&doc, "layers")[*layer];
                    if let Spot::Cel { cel } | Spot::Handle { cel } = hit::spot_in_row(&doc, row, (pt.x - g.ox) as f64, y - row.y, g.cw as f64, g.detailed) {
                        self.tl.editing = Some(Editing { kind: EditKind::Cel, id: id_of(&list(l, "cels")[cel]).to_string() });
                    } else if let Some(ci) = fl_doc::doc::cel_at(l, frame) {
                        let _ = ci;
                    }
                }
            }
            _ => {}
        }
    }

    /// Is one of the grid's menus open?
    pub fn ge_menu_open(&self) -> bool {
        self.ge.menu.is_some()
    }

    /// A right click: the menu for what is under it.
    pub(super) fn ge_context(&mut self, store: &mut Store, g: Geo, pt: Pos2) {
        let Some(hub) = self.hub.clone() else { return };
        let doc = store.doc().clone();
        let frame = g.frame(pt.x, true);
        let cw = g.cw as f64;
        let menu = match g.region(pt.y) {
            Region::Ruler => Some(grid_menus::ruler_menu(frame, has(&doc, "inOut"), pt)),
            Region::Markers if !Self::in_symbol(store) => {
                let m = list(&doc, "markers").iter().find(|m| (g.fx(f(m, "frame")) - pt.x).abs() < 12.0 || (pt.x >= g.fx(f(m, "frame")) && pt.x <= g.fx(f(m, "frame")) + 80.0));
                Some(grid_menus::marker_menu(m, frame, pt))
            }
            Region::Clips if !Self::in_symbol(store) => list(&doc, "clips")
                .iter()
                .find(|c| {
                    let b = chip_box(f(c, "start"), f(c, "end"), cw);
                    pt.x >= g.ox + b.left as f32 && pt.x <= g.ox + (b.left + b.width) as f32
                })
                .map(|c| grid_menus::clip_menu(c, self.tl.clip_id.as_deref() == Some(id_of(c)), pt)),
            Region::Rows if g.rows_grid.contains(pt) => {
                let Some(cache) = self.cache.as_ref() else { return };
                let y = (pt.y - g.oy) as f64;
                let Some(i) = row_at_y(&cache.layout, y) else { return };
                let row = cache.layout.rows[i].clone();
                let layer_id = match &row.kind {
                    RowKind::Folder { .. } => return,
                    RowKind::Prop { layer, .. } | RowKind::Layer { layer, .. } => id_of(&list(&doc, "layers")[*layer]).to_string(),
                };
                match hit::spot_in_row(&doc, &row, (pt.x - g.ox) as f64, y - row.y, g.cw as f64, g.detailed) {
                    Spot::Key { r#ref, frame: kf } if g.detailed => {
                        if !self.tl.keys.contains(&r#ref) {
                            self.tl.pick_keys([r#ref.clone()], false);
                        }
                        let grab = retime::first_frame_of(&doc, &[r#ref.as_str()]).unwrap_or(kf);
                        Self::pick_layer(store, &layer_id, Some(grab));
                        let refs: Vec<String> = self.tl.keys.iter().cloned().collect();
                        let extra = if matches!(row.kind, RowKind::Layer { .. }) { grid_menus::cel_entries(store, &hub, &layer_id, grab) } else { Vec::new() };
                        Some(grid_menus::key_menu(refs, extra, &hub, pt))
                    }
                    _ => {
                        Self::pick_layer(store, &layer_id, Some(frame));
                        Some(grid_menus::cel_menu(store, &hub, &layer_id, frame, pt))
                    }
                }
            }
            _ => None,
        };
        if let Some(m) = menu {
            self.ge.menu = Some((m, true));
        }
    }

    // ------------------------------------------------------------ what is drawn over the grid

    /// The ghosts of whatever is being dragged: where it would land.
    pub(super) fn ge_paint(&self, env: &Env, rows_p: &Painter, top_p: &Painter, store: &Store, g: Geo) {
        let Some(ghost) = &self.ge.ghost else { return };
        let pal = env.pal;
        let cw = g.cw;
        let doc = store.doc();
        let lane = Rect::from_min_max(pos2(g.rows_grid.left(), g.top), pos2(g.rows_grid.right(), g.rows_grid.top()));
        match ghost {
            Ghost::Cel { layer_id, start, length, trim } => {
                let Some(cache) = self.cache.as_ref() else { return };
                let Some(row) = cache.layout.rows.iter().find(|r| matches!(&r.kind, RowKind::Layer { layer, .. } if id_of(&list(doc, "layers")[*layer]) == layer_id)) else { return };
                let gap = geometry::cel_gap(cw as f64) as f32;
                let r = Rect::from_min_size(pos2(g.fx(*start) + gap / 2.0, g.oy + row.y as f32 + 3.0), vec2((*length as f32 * cw - gap).max(1.0), row.h as f32 - 6.0));
                rows_p.rect_filled(r, 3.0, soft(pal.accent, 0.25));
                rows_p.rect_stroke(r, 3.0, Stroke::new(if *trim { 1.0 } else { 2.0 }, pal.accent), StrokeKind::Inside);
            }
            Ghost::Length(n) => {
                let x = g.fx(*n as f64);
                rows_p.rect_filled(Rect::from_min_max(pos2(x - 1.0, g.rows_grid.top()), pos2(x + 1.0, g.rows_grid.bottom())), 0.0, pal.sunny);
                top_p.rect_filled(Rect::from_min_max(pos2(x - 1.0, g.top), pos2(x + 1.0, g.top + g.sizes.ruler_h)), 0.0, pal.sunny);
            }
            Ghost::Marker { frame, .. } => {
                let x = g.fx(*frame);
                top_p.rect_filled(Rect::from_min_max(pos2(x - 1.0, g.top), pos2(x + 1.0, g.clips_y())), 0.0, pal.peach);
            }
            Ghost::Clip { start, end, .. } => {
                let r = Rect::from_min_size(pos2(g.fx(*start), g.clips_y() + 1.0), vec2((*end - *start + 1.0) as f32 * cw, g.sizes.clips_h - 2.0));
                top_p.rect_filled(r, 3.0, soft(pal.sky, 0.35));
                top_p.rect_stroke(r, 3.0, Stroke::new(1.5, pal.sky), StrokeKind::Inside);
            }
            Ghost::InOut { start, end } => {
                let r = Rect::from_min_max(pos2(g.fx(*start), g.top + 2.0), pos2(g.fx(*end + 1.0), g.top + g.sizes.ruler_h - 2.0));
                top_p.rect_filled(r, 3.0, soft(pal.mint, 0.3));
                top_p.rect_stroke(r, 3.0, Stroke::new(2.0, pal.mint), StrokeKind::Inside);
            }
            Ghost::Keys { by, text } => {
                let Some(Edit::Keys(k)) = &self.ge.edit else { return };
                for sp in &k.spots {
                    let c = pos2(g.fx(by.map(sp.frame) + 0.5), g.oy + sp.y as f32);
                    let size = if sp.small { 4.5 } else { 6.5 };
                    rows_p.add(egui::Shape::convex_polygon(vec![pos2(c.x, c.y - size), pos2(c.x + size, c.y), pos2(c.x, c.y + size), pos2(c.x - size, c.y)], soft(pal.accent, 0.5), Stroke::new(1.5, pal.accent)));
                }
                if let Some(first) = k.spots.first() {
                    let x = g.fx(by.map(first.frame) + 0.5);
                    let gal = rows_p.layout_no_wrap(text.clone(), env.font(700, 10.0), pal.chosen_fg);
                    let r = Rect::from_min_size(pos2(x + 8.0, g.oy + first.y as f32 - 22.0), gal.size() + vec2(10.0, 4.0));
                    rows_p.rect_filled(r, 4.0, pal.chosen_bg);
                    rows_p.galley(r.min + vec2(5.0, 2.0), gal, pal.chosen_fg);
                }
            }
            Ghost::Box { x0, y0, x1, y1 } => {
                let r = Rect::from_two_pos(pos2(g.ox + x0, g.oy + y0), pos2(g.ox + x1, g.oy + y1));
                rows_p.rect_filled(r, 0.0, soft(pal.accent, 0.12));
                rows_p.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, pal.accent), StrokeKind::Inside);
            }
        }
        let _ = (mix(Color32::BLACK, Color32::WHITE, 0.0), lane);
    }

    /// The menu and the name box over the grid, and the keys while the pointer is over the timeline.
    pub(super) fn ge_post(&mut self, ui: &mut Ui, env: &mut Env, store: &mut Store, g: Geo, over: bool) {
        let ctx = ui.ctx().clone();
        // The frames as a whole have a name and can take the keyboard, so a screen reader finds them.
        super::a11y::frames(ui.interact(g.rows_grid, ui.scope_id().with("tl-frames"), egui::Sense::focusable_noninteractive()));
        // The menu.
        if let Some((m, fresh)) = self.ge.menu.as_mut() {
            let was_fresh = std::mem::replace(fresh, false);
            match menu::show(&ctx, env.pal, env.look, m) {
                menu::Outcome::Open => {}
                menu::Outcome::Live(run) => {
                    if let Some(hub) = self.hub.clone() {
                        run(store, &hub);
                        hub.run_pending(store);
                    }
                }
                menu::Outcome::Close => {
                    if !was_fresh {
                        self.ge.menu = None;
                    }
                }
                menu::Outcome::Picked(run) => {
                    self.ge.menu = None;
                    if let (Some(run), Some(hub)) = (run, self.hub.clone()) {
                        run(store, &hub);
                        hub.run_pending(store);
                    }
                }
            }
        }
        self.ge_name_box(ui, env, store, g);
        if over && self.ge.menu.is_none() && self.drag.is_none() {
            self.ge_keys(&ctx, store);
            self.ge_walk(&ctx, store, g);
        }
    }

    /// The name box for a drawing, a marker or a clip.
    fn ge_name_box(&mut self, ui: &mut Ui, env: &mut Env, store: &mut Store, g: Geo) {
        let Some(e) = self.tl.editing.clone().filter(|e| e.kind != EditKind::Layer) else {
            self.ge.name = None;
            return;
        };
        let doc = store.doc().clone();
        let cw = g.cw as f64;
        // Where it goes, and the name it starts with.
        let found: Option<(Rect, String)> = match e.kind {
            EditKind::Marker => list(&doc, "markers").iter().find(|m| id_of(m) == e.id).map(|m| (Rect::from_min_size(pos2(g.fx(f(m, "frame")) + 14.0, g.markers_y() + 1.0), vec2(120.0, g.sizes.marks_h - 2.0)), s_or_empty(m, "name").to_string())),
            EditKind::Clip => list(&doc, "clips").iter().find(|c| id_of(c) == e.id).map(|c| {
                let b = chip_box(f(c, "start"), f(c, "end"), cw);
                (Rect::from_min_size(pos2(g.ox + b.left as f32, g.clips_y() + 1.0), vec2((b.width as f32).max(110.0), g.sizes.clips_h - 2.0)), s_or_empty(c, "name").to_string())
            }),
            EditKind::Cel => {
                let cache = self.cache.as_ref();
                list(&doc, "layers").iter().enumerate().find_map(|(li, l)| {
                    let c = list(l, "cels").iter().find(|c| id_of(c) == e.id)?;
                    let row = cache?.layout.rows.iter().find(|r| matches!(&r.kind, RowKind::Layer { layer, .. } if *layer == li))?;
                    let r = Rect::from_min_size(pos2(g.fx(f(c, "start")) + 2.0, g.oy + row.y as f32 + 3.0), vec2(((f(c, "length") as f32) * g.cw).max(110.0), (row.h as f32 - 6.0).max(20.0)));
                    Some((r, s_or_empty(c, "name").to_string()))
                })
            }
            EditKind::Layer => None,
        };
        let Some((rect, name)) = found else {
            self.tl.editing = None;
            self.ge.name = None;
            return;
        };
        let first = !matches!(&self.ge.name, Some((cur, ..)) if *cur == e);
        if first {
            self.ge.name = Some((e.clone(), name, true));
        }
        let Some((_, text, fresh)) = self.ge.name.as_mut() else { return };
        let first_frame = std::mem::replace(fresh, false);
        match name_box::show(ui, env, rect, text, first_frame || first) {
            NameBox::Open => {}
            done => {
                let text = text.clone();
                self.tl.editing = None;
                self.ge.name = None;
                if done == NameBox::Keep {
                    if let Some(hub) = self.hub.clone() {
                        match e.kind {
                            EditKind::Marker => drop(hub.run_say(store, |ops| ops.rename_marker(&e.id, &text))),
                            EditKind::Clip => drop(hub.run_say(store, |ops| ops.rename_clip(&e.id, &text))),
                            EditKind::Cel => {
                                let layer = list(store.doc(), "layers").iter().find(|l| list(l, "cels").iter().any(|c| id_of(c) == e.id)).map(|l| id_of(l).to_string());
                                if let Some(l) = layer {
                                    hub.run_say(store, |ops| ops.rename_cel(&l, &e.id, &text));
                                }
                            }
                            EditKind::Layer => {}
                        }
                    }
                }
            }
        }
    }

    /// Keys while the pointer is over the timeline (`onKey` in `Grid.tsx`).
    fn ge_keys(&mut self, ctx: &Context, store: &mut Store) {
        use egui::Key;
        let Some(hub) = self.hub.clone() else { return };
        let picked: Vec<String> = self.tl.keys.iter().cloned().collect();
        let typing = ctx.egui_wants_keyboard_input();
        if typing {
            return;
        }
        let (del, esc, left, right, alt) = ctx.input_mut(|i| {
            let alt = i.modifiers.alt;
            (
                i.consume_key(egui::Modifiers::NONE, Key::Delete) || i.consume_key(egui::Modifiers::NONE, Key::Backspace),
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
                alt && i.consume_key(egui::Modifiers::ALT, Key::ArrowLeft),
                alt && i.consume_key(egui::Modifiers::ALT, Key::ArrowRight),
                alt,
            )
        });
        let _ = alt;
        if del && !picked.is_empty() {
            hub.run_command("timeline.deleteKeys");
        } else if esc && !picked.is_empty() {
            self.tl.clear_keys();
        } else if (left || right) && !picked.is_empty() {
            let dir = if right { 1.0 } else { -1.0 };
            let rr: Vec<&str> = picked.iter().map(String::as_str).collect();
            match hub.run(store, |ops| ops.move_keys(&rr, dir, Some("nudge-keys".into()))) {
                Ok(refs) => {
                    self.tl.pick_keys(refs, false);
                    let fr = store.ui().frame + dir;
                    store.set_ui(UiPatch { frame: Some(fr.max(0.0)), ..Default::default() });
                }
                Err(why) if !why.is_empty() => hub.say(&why),
                Err(_) => {}
            }
        }
        // Copy, cut and paste work on keys while the pointer is on the frames.
        let (copy, cut, paste) = ctx.input_mut(|i| {
            let m = egui::Modifiers::COMMAND;
            (i.consume_key(m, Key::C), i.consume_key(m, Key::X), i.consume_key(m, Key::V))
        });
        if copy {
            hub.run_command("timeline.copyKeys");
        }
        if cut {
            hub.run_command("timeline.cutKeys");
        }
        if paste {
            hub.run_command("timeline.pasteKeys");
        }
    }

    /// The arrow keys on the frames (`onKey` in `Grid.tsx`): step the playhead, jump to the next key on the row with Ctrl, change row
    /// with up and down, and pick the keys in between with Shift. Alt and the arrows nudge picked keys (`ge_keys`), so they are left alone.
    fn ge_walk(&mut self, ctx: &Context, store: &mut Store, g: Geo) {
        use super::walk::{walk, Arrow};
        use egui::{Key, Modifiers as M};
        if ctx.egui_wants_keyboard_input() || ctx.input(|i| i.modifiers.alt) {
            return;
        }
        let mut hit: Option<(Arrow, bool, bool)> = None;
        ctx.input_mut(|i| {
            for (key, arrow) in [(Key::ArrowLeft, Arrow::Left), (Key::ArrowRight, Arrow::Right), (Key::ArrowUp, Arrow::Up), (Key::ArrowDown, Arrow::Down)] {
                let horiz = matches!(arrow, Arrow::Left | Arrow::Right);
                // Ctrl with up or down is the arrange commands' own, so only the sideways arrows take it.
                let combos: &[(M, bool, bool)] = if horiz { &[(M::COMMAND.plus(M::SHIFT), true, true), (M::COMMAND, false, true), (M::SHIFT, true, false), (M::NONE, false, false)] } else { &[(M::SHIFT, true, false), (M::NONE, false, false)] };
                for (m, shift, ctrl) in combos {
                    if hit.is_none() && i.consume_key(*m, key) {
                        hit = Some((arrow, *shift, *ctrl));
                    }
                }
            }
        });
        let Some((arrow, shift, ctrl)) = hit else { return };
        let Some(cache) = self.cache.as_ref() else { return };
        let step = {
            let ui = store.ui();
            walk(store.doc(), &cache.layout, &self.ge.walk, ui.active_layer_id.as_deref(), ui.frame, g.length, arrow, shift, ctrl)
        };
        let Some(step) = step else { return };
        self.ge.walk = step.cursor;
        if let Some(refs) = step.pick {
            self.tl.pick_keys(refs, false);
        }
        store.set_ui(UiPatch { frame: Some(step.frame), active_layer_id: Some(Some(step.layer_id)), ..Default::default() });
    }
}

/// What the pointer is over in the frames area: the shape it takes, and the tip for the part (its box and its words).
#[derive(Default)]
pub(super) struct Hover {
    pub pointer: Option<Pointer>,
    pub tip: Option<(Rect, String)>,
}

impl TimelinePanel {
    /// The pointer's shape and tip over the frames area, worked out the way a press is (`ge_press`): the length handle and the play
    /// range's ends, a clip's edges and a hold's end are left-right arrows, a drawing is a hand (closed while it moves), the ruler, the
    /// markers and the clips are pointers. While something is dragged the shape stays what it was grabbed as, and there is no tip.
    pub(super) fn ge_hover(&self, env: &Env, ui: &Ui, store: &Store, g: Geo, pt: Pos2) -> Hover {
        if let Some(edit) = self.ge.edit.as_ref().filter(|_| matches!(self.drag, Some(super::Drag::Edit))) {
            let pointer = match edit {
                Edit::Length | Edit::InOutEdge { .. } | Edit::ClipEdge { .. } | Edit::Resize { .. } | Edit::Keys(_) => Some(Pointer::EwResize),
                Edit::Move { .. } => Some(Pointer::Grabbing),
                Edit::Marker { .. } | Edit::Clip { .. } => Some(Pointer::Pointer),
                _ => None,
            };
            return Hover { pointer, tip: None };
        }
        if matches!(self.drag, Some(super::Drag::Pan { .. })) {
            return Hover { pointer: Some(Pointer::Grabbing), tip: None };
        }
        if self.drag.is_some() {
            return Hover::default();
        }
        let doc = store.doc();
        let cw = g.cw as f64;
        let top = g.top;
        match g.region(pt.y) {
            Region::Ruler => {
                if pt.x < g.rows_grid.left() {
                    return Hover::default();
                }
                let strip = |x: f32, w: f32| Rect::from_min_size(pos2(x, top), vec2(w, g.sizes.ruler_h));
                let ex = g.fx(f(doc, "length"));
                if (pt.x - ex).abs() <= 6.0 {
                    return Hover { pointer: Some(Pointer::EwResize), tip: Some((strip(ex - 7.0, 14.0), "Drag to make your animation longer or shorter".into())) };
                }
                if let Some((a, b)) = tidy::in_out_range(doc) {
                    let (l, r) = (g.fx(a) - 1.0, g.fx(b + 1.0) - 7.0);
                    if pt.x >= l && pt.x <= l + 8.0 {
                        return Hover { pointer: Some(Pointer::EwResize), tip: Some((strip(l, 8.0), format!("Play range starts at frame {}. Drag to move it.", a as i64 + 1))) };
                    }
                    if pt.x >= r && pt.x <= r + 8.0 {
                        return Hover { pointer: Some(Pointer::EwResize), tip: Some((strip(r, 8.0), format!("Play range ends at frame {}. Drag to move it.", b as i64 + 1))) };
                    }
                }
                // A dot where a frame has notes says how many, and whether they are all done.
                let dot_y = top + g.sizes.ruler_h - 1.0 - 3.5;
                for (fr, n) in fl_doc::notes::frames_with_notes(doc) {
                    let x = g.fx(fr as f64) + g.cw / 2.0 + 0.5;
                    if (pt.x - x).abs() <= 4.0_f32.max(g.cw / 2.0) && (pt.y - dot_y).abs() <= 6.0 {
                        let words = notes_dot_tip(n.total, fr, n.open > 0);
                        return Hover { pointer: Some(Pointer::Pointer), tip: Some((Rect::from_center_size(pos2(x, dot_y), vec2(8.0_f32.max(g.cw), 12.0)), words)) };
                    }
                }
                Hover { pointer: Some(Pointer::Pointer), tip: None }
            }
            Region::Markers if !Self::in_symbol(store) => {
                let lane = Rect::from_min_size(pos2(g.rows_grid.left(), g.markers_y()), vec2(g.rows_grid.width(), g.sizes.marks_h));
                let found = list(doc, "markers").iter().find_map(|m| {
                    let x = g.fx(f(m, "frame"));
                    let w = ui.painter().layout_no_wrap(s_or_empty(m, "name").to_string(), env.font(400, 11.0), env.pal.text).size().x;
                    let right = x + hit::marker_w(w);
                    (pt.x >= x - 1.0 && pt.x <= right).then(|| (Rect::from_min_max(pos2(x - 1.0, lane.top()), pos2(right, lane.bottom())), format!("{} (frame {}). Double-click to rename, drag to move.", s_or_empty(m, "name"), f(m, "frame") as i64 + 1)))
                });
                match found {
                    Some(t) => Hover { pointer: Some(Pointer::Pointer), tip: Some(t) },
                    None => Hover { pointer: None, tip: Some((lane, "Double-click to add a marker: a named moment, like a footstep".into())) },
                }
            }
            Region::Clips if !Self::in_symbol(store) => {
                let lane = Rect::from_min_size(pos2(g.rows_grid.left(), g.clips_y()), vec2(g.rows_grid.width(), g.sizes.clips_h));
                let found = list(doc, "clips").iter().find_map(|c| {
                    let b = chip_box(f(c, "start"), f(c, "end"), cw);
                    let x0 = g.ox + b.left as f32;
                    if pt.x < x0 || pt.x > x0 + b.width as f32 {
                        return None;
                    }
                    let (dx, edge) = (pt.x - x0, b.edge as f32);
                    let shape = if edge > 0.0 && (dx <= edge || dx >= b.width as f32 - edge) { Pointer::EwResize } else { Pointer::Pointer };
                    let words = format!("{}: frames {} to {}. Click to play just this clip and see how it plays in Properties. Double-click to rename. Right-click for more.", s_or_empty(c, "name"), f(c, "start") as i64 + 1, f(c, "end") as i64 + 1);
                    Some((shape, Rect::from_min_max(pos2(x0, lane.top()), pos2(x0 + b.width as f32, lane.bottom())), words))
                });
                match found {
                    Some((shape, r, words)) => Hover { pointer: Some(shape), tip: Some((r, words)) },
                    None => Hover { pointer: None, tip: Some((lane, "Drag across frames to make a clip: a named stretch like idle or run".into())) },
                }
            }
            Region::Rows if g.rows_grid.contains(pt) => {
                let Some(cache) = self.cache.as_ref() else { return Hover::default() };
                let y = (pt.y - g.oy) as f64;
                let Some(i) = row_at_y(&cache.layout, y).filter(|_| y >= 0.0 && y <= cache.layout.height) else { return Hover::default() };
                let row = &cache.layout.rows[i];
                let layer = match &row.kind {
                    RowKind::Layer { layer, .. } | RowKind::Prop { layer, .. } => list(doc, "layers").get(*layer),
                    RowKind::Folder { .. } => None,
                };
                let locked = layer.and_then(|l| l.get("locked")).and_then(serde_json::Value::as_bool).unwrap_or(false);
                let spot = hit::spot_in_row(doc, row, (pt.x - g.ox) as f64, y - row.y, cw, g.detailed);
                let row_top = g.oy + row.y as f32;
                let cel_of = |ci: usize| layer.and_then(|l| list(l, "cels").get(ci));
                let tip = match (&spot, layer, &row.kind) {
                    (Spot::Handle { cel }, _, _) => cel_of(*cel).map(|c| {
                        let right = g.fx(f(c, "start") + f(c, "length"));
                        (Rect::from_min_size(pos2(right - hit::HANDLE_W as f32 - 1.0, row_top), vec2(hit::HANDLE_W as f32 + 1.0, row.h as f32)), "Drag to hold this drawing for longer or shorter".to_string())
                    }),
                    (Spot::Key { .. }, Some(l), RowKind::Layer { .. }) => cel_at(l, (((pt.x - g.ox) as f64) / cw).floor()).and_then(|ci| list(l, "cels").get(ci)).map(|c| {
                        let start = f(c, "start");
                        let span = if f(c, "length") > 1.0 { format!(", held for {}", geometry::hold_words(f(c, "length"))) } else { String::new() };
                        let name = s_or_empty(c, "name");
                        let name = if name.is_empty() { String::new() } else { format!("\"{name}\", ") };
                        (Rect::from_min_size(pos2(g.fx(start), row_top), vec2(g.cw, row.h as f32)), format!("{}: {name}drawing at frame {}{span}. Drag the diamond to retime it, drag the block to move it, drag its end to hold it longer.", s_or_empty(l, "name"), start as i64 + 1))
                    }),
                    _ => None,
                };
                Hover { pointer: hit::spot_pointer(&spot, locked), tip }
            }
            _ => Hover::default(),
        }
    }
}

/// What a dot on the ruler says when you hover it: how many notes the frame has, and when they are all done.
pub fn notes_dot_tip(total: u32, frame: i64, open: bool) -> String {
    format!("{total} note{} on frame {}{}", if total == 1 { "" } else { "s" }, frame + 1, if open { "" } else { " (done)" })
}

impl TimelinePanel {
    /// The pointer let go after a press in the rows: a plain click on a held or empty frame offers in-betweens there (`offerTweenAt`);
    /// anything else (a drag, the press on the ruler) takes the offer away.
    pub(super) fn ge_clicked(&mut self, store: &Store, pt: Pos2) {
        let click = self.ge.click.take();
        let clicked = click.filter(|(p0, _, _)| drag::is_click(*p0, pt)).filter(|_| !store.ui().playing);
        let Some((_, layer_id, frame)) = clicked else { return self.ge.offer.close() };
        let doc = store.doc();
        let Some(layer) = list(doc, "layers").iter().find(|l| id_of(l) == layer_id) else { return };
        let on = self.hub.as_ref().is_none_or(|h| h.choices.current_choice("timeline.tweenOffer").as_deref() != Some("off"));
        let blobs = &store.blobs;
        self.ge.offer.offer_at(doc, layer, frame, on, &|d| d.is_some_and(|d| fl_doc::tl::pixels::has_art(d, blobs)));
    }
}
