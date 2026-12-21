//! The selection tools (`src/tools/select.ts`, `select-land.ts`): Select (a box), Lasso and Polygon select. Click a shape, Shift+click to
//! add or take away, or drag a box (or a lasso) round several. Drag a selection to move it, drag a corner to resize (Shift keeps
//! proportions, Alt resizes from the middle), drag the round handle above it to turn it (Shift snaps to 15 degrees). Vector layers only.
//!
//! The drag never touches the document until you let go: the canvas shows a live picture, then one undo step lands.
//!
//! Left for later waves: the magnetic lasso and a box picking part of a merged shape (the piece cut out of it on a merge layer).

use super::edit::{active_drawing, active_layer};
use super::handles::{angle_from_centre, hit_handle, rect_from_points, rotate_matrix_for_handle, scale_matrix_for_handle, Handle};
use super::hit::HitIndex;
use super::pending::Then;
use super::turned::Turned;
use super::pick::{add_picks, pick_scoped, picked_bounds, transform_picked, with_groups, Area, PartMap, Scope, ScopedPick};
use super::{Cx, Draw, Live};
use crate::app::snap::{angle_steps, move_pulls, pt_pulls, snap_move_with, snap_pt_with, PtPulls, SnapCx};
use fl_doc::jv::{list, s};
use fl_doc::path;
use fl_doc::pose::shown_drawing;
use fl_doc::shape_geom::{inflate_rect, shapes_bounds};
use fl_doc::shape_kinds::ShapeBox;
use fl_doc::store::UiPatch;
use fl_geom::matrix::{translate, Matrix, IDENTITY};
use fl_pen::stream::ToolPointer;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// How far off (screen pixels) a click can be and still hit a thin line.
pub const HIT_TOL: f64 = 5.0;
/// A drag shorter than this (screen pixels) is still a click.
/// A drawing with fewer shapes than this is cheap enough to draw the page without the picked ones when the move starts.
const AHEAD_MIN_SHAPES: usize = 200;

const DRAG_PX: f64 = 3.0;
/// A click this close (screen pixels) to the first point closes an open lasso.
const CLOSE_PX: f64 = 8.0;
/// Points closer than this (screen pixels) to the last one are skipped, which keeps a long lasso light.
const STEP_PX: f64 = 2.0;

pub const SCOPE_CHOICE: &str = "select.vectorScope";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Box,
    Lasso,
    Polygon,
    /// A polygon whose sides cling to the outlines of the shapes.
    Magnetic,
}

impl Way {
    pub fn of(tool: &str) -> Option<Way> {
        Some(match tool {
            "select" => Way::Box,
            "select-lasso" => Way::Lasso,
            "select-polygon" => Way::Polygon,
            "select-magnetic" => Way::Magnetic,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Marquee,
    Move,
    Scale,
    Rotate,
}

/// What the pointer should look like over the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Cursor {
    #[default]
    Default,
    Crosshair,
    Move,
    ResizeNwse,
    ResizeNesw,
    /// The Transform tool's side handles: left and right, and up and down.
    ResizeEw,
    ResizeNs,
    Grab,
}

type Pt = (f64, f64);

struct Gesture {
    mode: Mode,
    start: Pt,
    cur: ToolPointer,
    drawing_id: String,
    originals: Rc<Vec<Value>>,
    bounds: Option<ShapeBox>,
    /// The box lying along the items' own turn, when they all have one: the handles and the turn are on it, not on `bounds`.
    turned: Option<Turned>,
    handle: Option<Handle>,
    start_angle: f64,
    /// Shift+click on something already selected: it comes off the selection if the click turns out not to be a drag.
    toggle_off_on_click: Option<String>,
    base: Vec<String>,
    moved: bool,
    lasso: Option<Vec<Pt>>,
    /// A lasso left open between Alt+clicks (straight sides), or a polygon, waiting for the next corner.
    open: bool,
    /// An Alt lasso: the length of the points at each Alt let-go, so one step back takes a whole side.
    marks: Vec<usize>,
    poly: bool,
    /// The move, resize or turn as last worked out (with snapping).
    m: Option<Matrix>,
    /// The shapes being moved, which the page's picture leaves out for the whole move so each frame only has them to make.
    hide: Option<Rc<std::collections::HashSet<String>>>,
    serial: u64,
    /// The drawing's shapes as they stand while a picked part of a merged shape is moved (the pieces lifted out), when there is one.
    page: Option<Rc<Vec<Value>>>,
    parts: PartMap,
    /// Shift+drag: the points that were already picked, which a new drag adds to.
    base_pick: PartMap,
    /// The Magnetic way: the trace, whose fastened points are `lasso`.
    mag: Option<Box<super::magnetic::MagneticTrace>>,
    /// The picked shapes as one list shared for the whole move (made when the move starts), for the live picture.
    shared: Option<Rc<Vec<Value>>>,
    /// What a move pulls onto, worked out once per gesture: with and without Ctrl held.
    pulls: RefCell<[Option<crate::app::snap::MovePulls>; 2]>,
    /// The same for a resize, which pulls the corner you hold.
    corner_pulls: RefCell<[Option<PtPulls>; 2]>,
}

/// The points picked on their own (just the bit you went round), for the selection as it is now.
#[derive(Default)]
struct Held {
    drawing_id: String,
    selection: Vec<String>,
    parts: PartMap,
}

/// A box or lasso that ended over part of a shape and is waiting for "the whole shape or just the bit?".
struct Asking {
    slot: Rc<RefCell<Option<String>>>,
    area: Area,
    swap: bool,
    drawing_id: String,
    shapes: Rc<Vec<Value>>,
    base: Vec<String>,
    base_pick: PartMap,
    /// What was picked on other layers before, kept by Shift.
    elsewhere: Vec<(String, Vec<String>)>,
}

#[derive(Default)]
pub struct SelectState {
    g: Option<Gesture>,
    /// Part of a merged shape picked with a box: the cut waits here until the part is moved or changed (`cut.rs`).
    pub(super) cut: Option<super::cut::PendingCut>,
    held: Option<Held>,
    asking: Vec<Asking>,
    /// What each shape of the drawing is hit on, kept while the drawing is what it was.
    hits: Option<(u64, String, HitIndex)>,
    /// What the overlay works out of the picked shapes (their boxes), kept while they are what they were.
    base: Option<(BaseKey, OverlayBase)>,
    /// The picked shapes as one shared list with their box, made once for a selection and kept: a press and the overlay both want it,
    /// and a big selection costs real time to copy out.
    picked: Option<(PickedKey, Rc<Vec<Value>>, Option<ShapeBox>)>,
    /// The ids of the picked shapes as a set, with the number that names this page-without-them (`hide_of`), for the same selection.
    ahead: Option<(PickedKey, Rc<std::collections::HashSet<String>>, u64)>,
    /// Frames since a pointer was last down: the preparing for a press waits a frame or two so the frame of a release stays small.
    quiet: u8,
    /// The turned box of the picked shapes, kept for the same selection (the pointer asks on every move, and working a turned shape's box
    /// out from its points is real work).
    turned: std::cell::RefCell<Option<(PickedKey, Option<Turned>)>>,
    /// The options of the selection tool (the Transform handles, picking from any layer), read from the remembered answers.
    pub(super) prefs: super::sel_xf::SelPrefs,
}

/// What a picked list was made for: the drawing as it stood, which one, the selection and its picked points.
type PickedKey = (u64, u64, String, Vec<String>, PartMap);

/// What a picked shape's boxes were worked out for.
#[derive(PartialEq)]
struct BaseKey {
    version: u64,
    loads: u64,
    drawing: String,
    selection: Vec<String>,
    parts: PartMap,
    gesture: Option<(Mode, u64, u64)>,
    cut: bool,
}

/// The picked shapes' boxes and picked points, the same from frame to frame until the drawing or the pick changes.
struct OverlayBase {
    count: usize,
    b0: Option<ShapeBox>,
    /// The thin box round each of several shapes, along its own turn when it has one.
    each: Vec<[Pt; 4]>,
    /// The box along the items' own turn, when they all have one.
    turned: Option<Turned>,
    points: Vec<Pt>,
}

fn snap_cx<'a>(store: &'a fl_doc::store::Store, selection: &'a [String], settings: &'a crate::app::snap::SnapSettings, kinds: &'a fl_doc::shape_kinds::ShapeKinds) -> SnapCx<'a> {
    SnapCx::new(store.doc(), store.ui().frame, selection, store.ui().active_layer_id.as_deref(), settings).with_kinds(kinds)
}

/// The box the handles go round when only some points are picked: wider than the points, so a picked corner is not under a handle.
/// The selection a pick makes: what Shift kept, and what the pick found, in the drawing's order.
fn pick_ids(shapes: &[Value], base: &[String], pick: &ScopedPick) -> Vec<String> {
    shapes.iter().filter_map(|v| s(v, "id")).filter(|id| base.iter().any(|b| b == id) || pick.ids.iter().any(|p| p == id)).map(String::from).collect()
}

/// A gesture's own fields as a copy (a box that is concluding keeps its base while the pick looks at the drawing).
fn clone_base(g: &Gesture) -> Gesture {
    Gesture {
        mode: g.mode, start: g.start, cur: g.cur, drawing_id: g.drawing_id.clone(), originals: Rc::new(Vec::new()), bounds: None, turned: None, handle: None, start_angle: 0.0, toggle_off_on_click: None,
        base: g.base.clone(), moved: false, lasso: None, open: false, marks: Vec::new(), poly: false, m: None, hide: None, serial: 0, page: None, parts: PartMap::new(), base_pick: g.base_pick.clone(), mag: None, shared: None, pulls: RefCell::new([None, None]),
            corner_pulls: RefCell::new([None, None]),
    }
}

fn handle_box(b: ShapeBox, parts: &PartMap, zoom: f64) -> ShapeBox {
    if parts.is_empty() {
        b
    } else {
        inflate_rect(&b, 16.0 / zoom)
    }
}

impl Draw {
    /// Shapes are being dragged with Select (not a box being drawn): the window watches where they're let go, as a drop on another
    /// drawing's tab copies them there instead of moving them.
    pub fn moving_selection(&self) -> bool {
        self.sel.g.as_ref().is_some_and(|g| g.mode == Mode::Move && g.lasso.is_none())
    }
}

impl Draw {
    /// The box along the picked shapes' own turn, kept while the selection is what it was.
    fn turned_of<'a>(&self, store: &fl_doc::store::Store, did: &str, selection: &[String], shapes: impl IntoIterator<Item = &'a Value>) -> Option<Turned> {
        let key: PickedKey = (store.doc_version, store.loads, did.to_string(), selection.to_vec(), PartMap::new());
        if let Some((k, t)) = &*self.sel.turned.borrow() {
            if *k == key {
                return *t;
            }
        }
        let t = Turned::of(store.doc(), &self.kinds, shapes);
        *self.sel.turned.borrow_mut() = Some((key, t));
        t
    }
}

impl SelectState {
    /// A lasso or polygon is left open, waiting for its next corner (Undo takes the last one back).
    pub fn lasso_open(&self) -> bool {
        self.g.as_ref().is_some_and(|g| g.open && g.lasso.is_some())
    }

    pub fn busy(&self) -> bool {
        self.g.is_some()
    }

    /// The picked points of the selection, while they still go with it and the drawing.
    pub fn current_parts(&mut self, drawing_id: &str, selection: &[String]) -> PartMap {
        match &self.held {
            Some(h) if h.selection == selection && h.drawing_id == drawing_id => h.parts.clone(),
            Some(_) => {
                self.held = None;
                PartMap::new()
            }
            None => PartMap::new(),
        }
    }

    pub fn set_parts(&mut self, drawing_id: &str, selection: &[String], parts: PartMap) {
        self.held = (!parts.is_empty()).then(|| Held { drawing_id: drawing_id.to_string(), selection: selection.to_vec(), parts });
    }

    pub fn clear_parts(&mut self) {
        self.held = None;
    }
}

/// The drawing as it shows: on an in-between of a tween its symbols are where they are on this frame, so the box, clicks and drags match.
pub(super) fn vector_drawing(store: &fl_doc::store::Store) -> Option<fl_format::packed::Drawing<'_>> {
    let ui = store.ui();
    let (li, _) = active_layer(store.doc(), ui.active_layer_id.as_deref());
    let layer = &list(store.doc(), "layers")[li?];
    let d = shown_drawing(store.doc(), layer, ui.frame).or_else(|| active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame))?;
    (s(&d, "kind") == Some("vector")).then_some(d)
}

fn picked_shared_in(slot: &mut Option<(PickedKey, Rc<Vec<Value>>, Option<ShapeBox>)>, kinds: &fl_doc::shape_kinds::ShapeKinds, store: &fl_doc::store::Store, d: &Value, selection: &[String], parts: &PartMap) -> (Rc<Vec<Value>>, Option<ShapeBox>) {
    let key: PickedKey = (store.doc_version, store.loads, s(d, "id").unwrap_or("").to_string(), selection.to_vec(), parts.clone());
    if let Some((k, shared, b)) = slot {
        if *k == key {
            return (shared.clone(), *b);
        }
    }
    let _p = crate::app::prof::span("sel.picked");
    let shared = Rc::new(selected_on(d, selection));
    let b = picked_bounds(store.doc(), kinds, shared.iter(), parts);
    *slot = Some((key, shared.clone(), b));
    (shared, b)
}

/// The ids of the shapes a move leaves out of the page, and a number that names that page: the same for the same shapes of the same
/// drawing, so a page drawn ahead is the one the move wants.
/// Whether anything is drawn over these shapes of the drawing: shapes after them in it, or a shown layer above the one it's on with a
/// drawing on this frame.
pub(super) fn covered(store: &fl_doc::store::Store, drawing_id: &str, picked: &[Value]) -> bool {
    let doc = store.doc();
    let ids: std::collections::HashSet<&str> = picked.iter().filter_map(|o| s(o, "id")).collect();
    let after = fl_format::packed::drawing(doc, drawing_id).is_some_and(|d| {
        let shapes = d.get("shapes").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        let last = shapes.iter().rposition(|x| s(x, "id").is_some_and(|i| ids.contains(i)));
        last.is_some_and(|l| l + 1 < shapes.len())
    });
    if after {
        return true;
    }
    let frame = store.ui().frame;
    let layers = fl_doc::doc::layers(doc);
    fn at(l: &Value, frame: f64) -> Option<&Value> {
        fl_doc::doc::cel_at(l, frame).map(|ci| &fl_doc::jv::list(l, "cels")[ci])
    }
    let Some(mine) = layers.iter().position(|l| at(l, frame).is_some_and(|c| s(c, "drawingId") == Some(drawing_id))) else { return false };
    layers[mine + 1..].iter().any(|l| l.get("visible").and_then(Value::as_bool).unwrap_or(true) && l.get("opacity").and_then(Value::as_f64).unwrap_or(1.0) > 0.0 && at(l, frame).is_some())
}

pub(super) fn hide_of(drawing_id: &str, originals: &[Value]) -> (Rc<std::collections::HashSet<String>>, u64) {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    drawing_id.hash(&mut h);
    let ids: std::collections::HashSet<String> = originals.iter().filter_map(|o| s(o, "id").map(String::from)).collect();
    for o in originals {
        s(o, "id").hash(&mut h);
    }
    (Rc::new(ids), (h.finish() >> 2) | (1 << 61))
}

pub(super) fn selected_on(d: &Value, selection: &[String]) -> Vec<Value> {
    let want: std::collections::HashSet<&str> = selection.iter().map(String::as_str).collect();
    list(d, "shapes").iter().filter(|v| s(v, "id").is_some_and(|id| want.contains(id))).cloned().collect()
}

/// Picks these shapes on the active layer, and nothing on any other.
pub(super) fn set_selection(store: &mut fl_doc::store::Store, ids: Vec<String>) {
    if store.ui().selection != ids || !store.ui().elsewhere.is_empty() {
        store.set_ui(UiPatch { selection: Some(ids), ..Default::default() });
    }
}

/// Picks these shapes on the active layer and keeps what is picked on other layers (Shift adding to a pick that spans layers).
pub(super) fn set_selection_keeping(store: &mut fl_doc::store::Store, ids: Vec<String>) {
    let elsewhere = store.ui().elsewhere.clone();
    store.set_ui(UiPatch { selection: Some(ids), elsewhere: Some(elsewhere), ..Default::default() });
}

impl Draw {
    /// Works out what each shape of the drawing is hit on, kept until the document changes.
    fn hits_fresh(&self, store: &fl_doc::store::Store, d: &Value) -> bool {
        matches!(&self.sel.hits, Some((v, i, _)) if *v == store.doc_version && Some(i.as_str()) == s(d, "id"))
    }

    fn ensure_hits(&mut self, store: &fl_doc::store::Store, d: &Value) {
        let id = s(d, "id").unwrap_or("").to_string();
        if !self.hits_fresh(store, d) {
            let _p = crate::app::prof::span("sel.hits.build");
            self.sel.hits = Some((store.doc_version, id, HitIndex::new(store.doc(), &self.kinds, list(d, "shapes"))));
        }
    }

    /// The picked shapes as one shared list and the box round them, made once for a selection (see `SelectState::picked`).
    fn picked_shared(&mut self, store: &fl_doc::store::Store, d: &Value, selection: &[String], parts: &PartMap) -> (Rc<Vec<Value>>, Option<ShapeBox>) {
        picked_shared_in(&mut self.sel.picked, &self.kinds, store, d, selection, parts)
    }

    /// The topmost shape under a point, as its index in the drawing's shapes.
    pub(super) fn top_hit(&mut self, store: &fl_doc::store::Store, d: &Value, x: f64, y: f64, tol: f64) -> Option<usize> {
        self.ensure_hits(store, d);
        self.sel.hits.as_ref().and_then(|(_, _, idx)| idx.top_at(list(d, "shapes"), store.doc(), &self.kinds, x, y, tol))
    }

    pub(super) fn select_down(&mut self, way: Way, e: &ToolPointer, cx: &mut Cx) {
        // A lasso left open by Alt+click: this click adds the next corner (or closes it).
        if self.sel.g.as_ref().is_some_and(|g| g.open && g.lasso.is_some()) {
            let zoom = cx.zoom;
            let g = self.sel.g.as_mut().expect("checked");
            g.cur = *e;
            let pts = g.lasso.as_mut().expect("checked");
            if pts.len() >= 3 && (e.x - pts[0].0).hypot(e.y - pts[0].1) * zoom <= CLOSE_PX {
                return self.finish_lasso(cx);
            }
            // The magnetic lasso fastens a point on the edge it clings to.
            if let Some(m) = g.mag.as_mut() {
                m.place((e.x, e.y), reach_of(self.cling, zoom), zoom);
                g.lasso = Some(m.pts.clone());
                self.live_changed = true;
                return;
            }
            pts.push((e.x, e.y));
            // A polygon keeps waiting for the next corner. An Alt lasso waits for the next Alt as you let go.
            g.open = g.poly;
            self.live_changed = true;
            return;
        }
        let (li, _) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        if li.is_some_and(|i| s(&list(cx.store.doc(), "layers")[i], "kind") != Some("vector")) {
            return self.hints.push("Select works on vector layers. Pick a vector layer in the timeline first.".into());
        }
        let _p = crate::app::prof::span("sel.down.drawing");
        let Some(d) = vector_drawing(cx.store) else {
            if !e.shift {
                set_selection(cx.store, Vec::new());
            }
            return;
        };
        drop(_p);
        let did = s(&d, "id").unwrap_or("").to_string();
        let selection = cx.store.ui().selection.clone();
        let shapes: &[Value] = list(&d, "shapes");
        // Part of a merged shape picked with a box: the part is what is selected, and the page is the drawing with it lifted out.
        // The magnetic lasso starts at an outline, so a click on a shape begins a trace instead of picking the shape up.
        let magnetic = way == Way::Magnetic;
        let cut = self.pending_cut(cx.store).map(|c| (c.lifted.clone(), Rc::new(c.page())));
        let parts = if cut.is_some() { PartMap::new() } else { self.sel.current_parts(&did, &selection) };
        let (originals, bounds) = match &cut {
            Some((lifted, _)) => (Rc::new(lifted.clone()), shapes_bounds(cx.store.doc(), &self.kinds, lifted)),
            None => self.picked_shared(cx.store, &d, &selection, &parts),
        };
        let zoom = cx.zoom;
        let outlines = magnetic.then(|| super::magnetic::Outlines::new(cx.store.doc(), shapes));
        let base = |bounds: Option<ShapeBox>, originals: Rc<Vec<Value>>| Gesture {
            mode: Mode::Marquee,
            start: (e.x, e.y),
            cur: *e,
            drawing_id: did.clone(),
            originals,
            bounds,
            turned: None,
            handle: None,
            start_angle: 0.0,
            toggle_off_on_click: None,
            base: selection.clone(),
            moved: false,
            lasso: None,
            open: false,
            marks: Vec::new(),
            poly: false,
            m: None,
            hide: None,
            serial: 0,
            page: cut.as_ref().map(|c| c.1.clone()),
            parts: parts.clone(),
            base_pick: PartMap::new(),
            mag: None,
            shared: None,
            pulls: RefCell::new([None, None]),
            corner_pulls: RefCell::new([None, None]),
        };
        // Items turned by a transform of their own (turned text, symbols) have the box along their own sides.
        // With the Transform handles on, they stand in for these (a press on one never reaches here).
        let xf_shown = self.sel_xf_shown(cx.store);
        let turned = if parts.is_empty() && cut.is_none() && !xf_shown { self.turned_of(cx.store, &did, &selection, originals.iter()) } else { None };
        let handle_bounds = if xf_shown { None } else { bounds };
        if let (Some(b), Some(t)) = (handle_bounds, turned) {
            if let Some(h) = t.hit(e.x, e.y, zoom) {
                let mut g = base(Some(b), originals);
                g.turned = Some(t);
                g.mode = if h == Handle::Rotate { Mode::Rotate } else { Mode::Scale };
                g.handle = Some(h);
                g.start_angle = t.start_angle((e.x, e.y));
                self.sel.g = Some(g);
                return;
            }
        } else if let Some(b) = handle_bounds {
            // Handles sit round the picked points, not on them, so a corner you picked can still be grabbed.
            let bx = handle_box(b, &parts, zoom);
            if let Some(h) = hit_handle(&bx, e.x, e.y, zoom) {
                let mut g = base(Some(bx), originals);
                g.mode = if h == Handle::Rotate { Mode::Rotate } else { Mode::Scale };
                g.handle = Some(h);
                g.start_angle = angle_from_centre(&bx, e.x, e.y);
                self.sel.g = Some(g);
                return;
            }
        }
        // A click on a point you picked grabs it, even where the shape's own line is a little way off.
        if !e.shift && !magnetic && !parts.is_empty() && near_picked_point(shapes, &parts, e, zoom) {
            let mut g = base(bounds, originals);
            g.mode = Mode::Move;
            self.sel.g = Some(g);
            return;
        }
        // A click on the lifted part moves it.
        if let (Some((lifted, _)), false) = (&cut, e.shift || magnetic) {
            let doc = cx.store.doc();
            if HitIndex::new(doc, &self.kinds, lifted).top_at(lifted, doc, &self.kinds, e.x, e.y, HIT_TOL / zoom).is_some() {
                let mut g = base(bounds, originals);
                g.mode = Mode::Move;
                self.sel.g = Some(g);
                return;
            }
        }
        if cut.is_some() {
            self.sel.cut = None;
        }
        // Picking from any layer: the topmost thing you can see is what a click picks, and the layer list goes to its layer.
        if !magnetic {
            match self.auto_layer_plan(e, cx) {
                super::sel_xf::Plan::Normal => {}
                plan => {
                    if self.auto_layer_apply(plan, e, cx) {
                        return self.select_down(way, e, cx);
                    }
                    return;
                }
            }
        }
        let _p = crate::app::prof::span("sel.down.hit");
        let hit = if magnetic { None } else { self.top_hit(cx.store, &d, e.x, e.y, HIT_TOL / zoom) };
        drop(_p);
        let _p = crate::app::prof::span("sel.down.pick");
        if let Some(hi) = hit {
            let hid = s(&shapes[hi], "id").unwrap_or("").to_string();
            let mut ids: Vec<String> = if cut.is_some() { Vec::new() } else { selection.clone() };
            let mut toggle = None;
            // A shape in a group brings the whole group with it.
            let family = with_groups(shapes, std::slice::from_ref(&hid));
            if e.shift {
                if ids.contains(&hid) {
                    toggle = Some(hid.clone());
                } else {
                    for id in family {
                        if !ids.contains(&id) {
                            ids.push(id);
                        }
                    }
                }
            } else if !ids.contains(&hid) {
                ids = family;
            }
            let list_ids: Vec<String> = shapes.iter().filter_map(|v| s(v, "id")).filter(|id| ids.iter().any(|x| x == id)).map(String::from).collect();
            // Shift+click on another shape keeps the points already picked; a click on a shape already picked keeps them too.
            let same = list_ids == selection;
            let keep: PartMap = if e.shift { parts.iter().filter(|(id, _)| ids.contains(id)).map(|(k, v)| (k.clone(), v.clone())).collect() } else if same { parts.clone() } else { PartMap::new() };
            // The same picked shapes again (a press on what is already picked): nothing to copy out or measure.
            let (originals, b) = if same && cut.is_none() && keep == parts {
                (originals.clone(), bounds)
            } else {
                let originals: Vec<Value> = shapes.iter().filter(|v| list_ids.iter().any(|x| Some(x.as_str()) == s(v, "id"))).cloned().collect();
                let b = picked_bounds(cx.store.doc(), &self.kinds, &originals, &keep);
                (Rc::new(originals), b)
            };
            if e.shift {
                set_selection_keeping(cx.store, list_ids.clone());
            } else {
                set_selection(cx.store, list_ids.clone());
            }
            self.sel.set_parts(&did, &list_ids, keep.clone());
            let mut g = base(b, originals);
            g.mode = Mode::Move;
            g.toggle_off_on_click = toggle;
            g.parts = keep;
            self.sel.g = Some(g);
            self.live_changed = true;
            return;
        }
        if !e.shift {
            set_selection(cx.store, Vec::new());
            // Clicked something you can see but cannot pick: say it is on a locked layer instead of doing nothing.
            if let (None, Some(name)) = (&cut, self.locked_layer_at(cx.store, &did, e.x, e.y, HIT_TOL / zoom)) {
                self.hints.push(format!("That's on \"{name}\", which is locked. Unlock it in the timeline to select it."));
            }
        }
        let poly = way == Way::Polygon || magnetic;
        let mut mag = None;
        if let Some(outlines) = outlines {
            let mut m = super::magnetic::MagneticTrace::new(outlines);
            m.begin((e.x, e.y), reach_of(self.cling, zoom));
            mag = Some(Box::new(m));
        }
        let lasso = match &mag {
            Some(m) => Some(m.pts.clone()),
            None => (way == Way::Lasso || poly).then(|| vec![(e.x, e.y)]),
        };
        let mut g = base(bounds, Rc::new(Vec::new()));
        g.mag = mag;
        g.base = if e.shift { selection } else { Vec::new() };
        g.lasso = lasso;
        g.open = poly;
        g.poly = poly;
        g.parts = PartMap::new();
        g.base_pick = if e.shift { parts } else { PartMap::new() };
        self.sel.g = Some(g);
        self.live_changed = true;
    }

    /// The name of the locked layer a visible shape lies under a point on, when the topmost layer holding something there is a locked one
    /// (the layer being worked on and masks are left out): for "that is on a locked layer" (`lockedLayerAt`).
    fn locked_layer_at(&self, store: &fl_doc::store::Store, skip_drawing: &str, x: f64, y: f64, tol: f64) -> Option<String> {
        let doc = store.doc();
        let frame = store.ui().frame;
        let active = store.ui().active_layer_id.as_deref();
        let (li, _) = active_layer(doc, active);
        let skip = li.and_then(|i| s(&list(doc, "layers")[i], "id"));
        for l in list(doc, "layers").iter().rev() {
            if s(l, "id") == skip || !fl_doc::jv::has(l, "visible") || s(l, "kind").unwrap_or("vector") != "vector" || fl_doc::jv::has(l, "mask") {
                continue;
            }
            let Some(d) = shown_drawing(doc, l, frame) else { continue };
            if s(&d, "kind") != Some("vector") || s(&d, "id") == Some(skip_drawing) {
                continue;
            }
            let shapes = list(&d, "shapes");
            if HitIndex::new(doc, &self.kinds, shapes).top_at(shapes, doc, &self.kinds, x, y, tol).is_some() {
                return fl_doc::jv::has(l, "locked").then(|| s(l, "name").unwrap_or("").to_string());
            }
        }
        None
    }

    pub(super) fn select_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let zoom = cx.zoom;
        let Some(g) = self.sel.g.as_mut() else { return };
        g.cur = *e;
        if let Some(pts) = g.lasso.as_mut() {
            // The lasso picks when it closes; until then it's just a line.
            if let Some(m) = g.mag.as_mut() {
                m.move_to((e.x, e.y), reach_of(self.cling, zoom), zoom);
                *pts = m.pts.clone();
            } else if !g.open {
                lasso_point(pts, (e.x, e.y), zoom);
            }
            self.live_changed = true;
            return;
        }
        if g.mode == Mode::Marquee {
            // A live picture with the way you have set (or Ctrl's other way); the question, if there is one, comes on letting go.
            let area = Area::Box(rect_from_points(g.start, (e.x, e.y)));
            let setting = self.scope_setting(cx);
            let scope = if super::is_merge(cx.store) { Scope::Whole } else { Scope::for_drag(setting, e.modifier) };
            let Some((pick, ids)) = self.pick_now(cx, &area, scope) else { return };
            self.land_pick(cx, ids, pick);
            self.live_changed = true;
        } else {
            self.update_preview(cx);
        }
    }

    fn scope_setting(&self, cx: &Cx) -> Scope {
        Scope::of(&cx.choices.current_choice(SCOPE_CHOICE).unwrap_or_default())
    }

    /// What the area picks of the drawing as it is now, and the ids that makes of the selection (what Shift kept, and these).
    fn pick_now(&mut self, cx: &Cx, area: &Area, scope: Scope) -> Option<(ScopedPick, Vec<String>)> {
        let d = vector_drawing(cx.store)?;
        let shapes = list(&d, "shapes");
        self.ensure_hits(cx.store, &d);
        let rough = self.sel.hits.as_ref().map(|(_, _, ix)| ix);
        let pick = pick_scoped(cx.store.doc(), &self.kinds, shapes, area, scope, !super::is_merge(cx.store), rough);
        let g = self.sel.g.as_ref();
        let ids = pick_ids(shapes, g.map_or(&[][..], |g| &g.base), &pick);
        Some((pick, ids))
    }

    /// Puts a pick on the selection (and on top of what Shift kept).
    fn land_pick(&mut self, cx: &mut Cx, ids: Vec<String>, pick: ScopedPick) {
        let Some(g) = &self.sel.g else { return };
        let (did, base, base_pick) = (g.drawing_id.clone(), g.base.clone(), g.base_pick.clone());
        self.land_pick_on(cx, &did, ids, &base, &base_pick, pick);
    }

    fn land_pick_on(&mut self, cx: &mut Cx, did: &str, ids: Vec<String>, base: &[String], base_pick: &PartMap, pick: ScopedPick) {
        set_selection(cx.store, ids.clone());
        let parts = add_picks(base_pick, base, &pick.parts);
        self.sel.set_parts(did, &ids, parts);
    }

    /// The move, resize or turn as it stands now. With `snap`, moves and resizes pull onto guides and the page.
    fn gesture_matrix(&self, cx: &Cx, snap: bool) -> Matrix {
        let Some(g) = &self.sel.g else { return IDENTITY };
        let zoom = cx.zoom;
        let sel_ids: Vec<String> = cx.store.ui().selection.clone();
        let sc = snap_cx(cx.store, &sel_ids, &self.snap, &self.kinds);
        match g.mode {
            Mode::Move => {
                let (mut dx, mut dy) = (g.cur.x - g.start.0, g.cur.y - g.start.1);
                if g.cur.shift {
                    if dx.abs() > dy.abs() {
                        dy = 0.0;
                    } else {
                        dx = 0.0;
                    }
                }
                if snap {
                    let (lock_x, lock_y) = (g.cur.shift && dx == 0.0, g.cur.shift && dy == 0.0);
                    // What it pulls onto stays the same for the whole drag, so it is looked up once.
                    let slot = usize::from(g.cur.modifier);
                    let mut pulls = g.pulls.borrow_mut();
                    let p = pulls[slot].get_or_insert_with(|| move_pulls(&sc, g.cur.modifier));
                    let (d, _) = snap_move_with(p, self.snap.snap_distance, g.bounds, dx, dy, zoom);
                    dx = if lock_x { 0.0 } else { d.0 };
                    dy = if lock_y { 0.0 } else { d.1 };
                }
                translate(dx, dy)
            }
            Mode::Scale if g.turned.is_some() => match (g.turned, g.handle) {
                (Some(t), Some(h)) if h != Handle::Rotate => {
                    let p = if snap {
                        let slot = usize::from(g.cur.modifier);
                        let mut pulls = g.corner_pulls.borrow_mut();
                        let pp = pulls[slot].get_or_insert_with(|| pt_pulls(&sc, g.cur.modifier, true));
                        snap_pt_with(pp, self.snap.snap_distance, (g.cur.x, g.cur.y), zoom, None).0
                    } else {
                        (g.cur.x, g.cur.y)
                    };
                    t.scale(h, p, g.cur.shift, g.cur.alt)
                }
                _ => IDENTITY,
            },
            Mode::Rotate if g.turned.is_some() => match g.turned {
                Some(t) => t.turn(g.start_angle, (g.cur.x, g.cur.y), g.cur.shift && angle_steps(&sc)),
                None => IDENTITY,
            },
            Mode::Scale => match (g.bounds, g.handle) {
                (Some(b), Some(h)) if h != Handle::Rotate => {
                    let p = if snap {
                        let slot = usize::from(g.cur.modifier);
                        let mut pulls = g.corner_pulls.borrow_mut();
                        let pp = pulls[slot].get_or_insert_with(|| pt_pulls(&sc, g.cur.modifier, true));
                        snap_pt_with(pp, self.snap.snap_distance, (g.cur.x, g.cur.y), zoom, None).0
                    } else {
                        (g.cur.x, g.cur.y)
                    };
                    scale_matrix_for_handle(&b, h, p.0, p.1, g.cur.shift, g.cur.alt)
                }
                _ => IDENTITY,
            },
            Mode::Rotate => match g.bounds {
                Some(b) => rotate_matrix_for_handle(&b, g.start_angle, g.cur.x, g.cur.y, g.cur.shift && angle_steps(&sc)),
                None => IDENTITY,
            },
            Mode::Marquee => IDENTITY,
        }
    }

    /// A press that may turn into a drag of the picked shapes looks up what the move pulls onto now, while nothing is moving yet, so the
    /// first frame of the drag does not.
    /// What a press will want, got ready in quiet frames while nothing is held, one piece to a frame so no frame is a long one: what each
    /// shape is hit on, then the picked shapes' list. True while there is more to do (the host then asks for another frame, and waits
    /// with the page ahead of a move until this is done).
    pub(super) fn prep_select(&mut self, cx: &Cx) -> bool {
        if self.sel.g.is_some() {
            self.sel.quiet = 0;
            return false;
        }
        if self.sel.quiet < 2 {
            self.sel.quiet += 1;
            return true;
        }
        let Some(d) = vector_drawing(cx.store) else { return false };
        let _p = crate::app::prof::span("sel.prep");
        if !self.hits_fresh(cx.store, &d) {
            self.ensure_hits(cx.store, &d);
            return true;
        }
        let selection = cx.store.ui().selection.clone();
        if !selection.is_empty() && self.pending_cut(cx.store).is_none() {
            let parts = self.sel.current_parts(s(&d, "id").unwrap_or(""), &selection);
            let key: PickedKey = (cx.store.doc_version, cx.store.loads, s(&d, "id").unwrap_or("").to_string(), selection.clone(), parts.clone());
            if self.sel.picked.as_ref().is_none_or(|(k, ..)| *k != key) {
                self.picked_shared(cx.store, &d, &selection, &parts);
                return true;
            }
        }
        false
    }

    /// The page a move of the picked shapes would start from, when it can be drawn ahead: the drawing's id, the shapes left out, and the
    /// number that names it. Only for a plain pick of whole shapes on a drawing big enough for the page to cost something.
    pub fn move_ahead(&mut self, store: &fl_doc::store::Store) -> Option<(String, Rc<std::collections::HashSet<String>>, u64)> {
        if !matches!(crate::app::draw::Tool::of(&store.ui().tool), Some(crate::app::draw::Tool::Select(_))) {
            return None;
        }
        if self.sel.g.as_ref().is_some_and(|g| g.mode != Mode::Move || g.moved) {
            return None;
        }
        let selection = store.ui().selection.clone();
        if selection.is_empty() || self.pending_cut(store).is_some() {
            return None;
        }
        let d = vector_drawing(store)?;
        if list(&d, "shapes").len() < AHEAD_MIN_SHAPES {
            return None;
        }
        let did = s(&d, "id").unwrap_or("").to_string();
        if !self.sel.current_parts(&did, &selection).is_empty() {
            return None;
        }
        let key: PickedKey = (store.doc_version, store.loads, did.clone(), selection.clone(), PartMap::new());
        if self.sel.ahead.as_ref().is_none_or(|(k, ..)| *k != key) {
            let (picked, _) = self.picked_shared(store, &d, &selection, &PartMap::new());
            let (hide, named) = hide_of(&did, &picked);
            self.sel.ahead = Some((key, hide, named));
        }
        let (_, hide, named) = self.sel.ahead.as_ref()?;
        Some((did, hide.clone(), *named))
    }

    pub(super) fn prime_move(&mut self, cx: &Cx) {
        if self.sel.g.as_ref().is_some_and(|g| g.mode == Mode::Move && g.lasso.is_none() && g.originals.len() > 20) {
            let _ = self.gesture_matrix(cx, true);
        }
    }

    fn update_preview(&mut self, cx: &mut Cx) {
        let zoom = cx.zoom;
        let Some(g) = &self.sel.g else { return };
        if !g.moved && (g.cur.x - g.start.0).hypot(g.cur.y - g.start.1) * zoom < DRAG_PX {
            return;
        }
        let _p = crate::app::prof::span("move.matrix");
        let m = self.gesture_matrix(cx, true);
        drop(_p);
        self.live_gen += 1;
        let serial_now = self.live_gen;
        let g = self.sel.g.as_mut().expect("held");
        if !g.moved {
            // The first frame of a move: the page without the moved shapes, once.
            let (hide, named) = hide_of(&g.drawing_id, &g.originals);
            g.hide = Some(hide);
            g.shared = Some(g.originals.clone());
            // The same shapes on the same page are the same picture, so one drawn ahead (`move_ahead`) is the one this move wants. A
            // lifted part has a page of its own for every move.
            g.serial = if g.page.is_some() { serial_now } else { named };
        }
        g.moved = true;
        g.m = Some(m);
        self.live_changed = true;
    }

    /// The drawing as it would be if the gesture landed now, for the canvas to show while it goes on. A plain move of whole shapes
    /// (`fits` says the canvas can slide a picture of them) keeps the shapes as they were picked and only says how far they went, so
    /// nothing is made again as it goes.
    pub(super) fn select_live(&self, store: &fl_doc::store::Store, fits: &dyn Fn(&ShapeBox) -> bool) -> Option<Live> {
        let g = self.sel.g.as_ref()?;
        let m = g.m?;
        if g.mode == Mode::Marquee || !g.moved {
            return None;
        }
        // Something drawn over the shapes (later shapes in the drawing, or a layer above it): they're shown moving in their own place in
        // the stack, the whole drawing made again each frame, so they never jump in front of what covers them.
        if g.page.is_none() && g.parts.is_empty() && covered(store, &g.drawing_id, &g.originals) {
            let ids: std::collections::HashMap<&str, &Value> = g.originals.iter().filter_map(|o| Some((s(o, "id")?, o))).collect();
            let d = fl_format::packed::drawing_cloned(store.doc(), &g.drawing_id)?;
            let shapes = d.get("shapes").and_then(Value::as_array).map(|a| a.iter().map(|x| match s(x, "id").and_then(|i| ids.get(i)) {
                Some(o) => transform_picked(store.doc(), &self.kinds, o, &m, &g.parts),
                None => x.clone(),
            }).collect()).unwrap_or_default();
            return Some(Live::Erased { drawing_id: g.drawing_id.clone(), shapes });
        }
        if let (Mode::Move, true, Some(b), Some(shared)) = (g.mode, g.parts.is_empty(), g.bounds, &g.shared) {
            if m[0] == 1.0 && m[1] == 0.0 && m[2] == 0.0 && m[3] == 1.0 && fits(&b) {
                return Some(Live::Moved { drawing_id: g.drawing_id.clone(), serial: g.serial, hide: g.hide.clone()?, page: g.page.clone(), moved: shared.clone(), bounds: b, shift: Some((m[4], m[5])) });
            }
        }
        let _p = crate::app::prof::span("live.transform");
        let moved: Vec<Value> = g.originals.iter().map(|o| transform_picked(store.doc(), &self.kinds, o, &m, &g.parts)).collect();
        drop(_p);
        let _p = crate::app::prof::span("live.bounds");
        // A whole selection resized or turned: the box it was in, carried by the same matrix and given some room, which covers it
        // without working every shape's outline out again on every frame.
        let bounds = match g.bounds {
            Some(b) if g.parts.is_empty() && g.mode != Mode::Move && moved.len() > 8 => {
                let q = quad(&b, &m);
                let (x0, x1) = q.iter().fold((f64::MAX, f64::MIN), |(a, z), p| (a.min(p.0), z.max(p.0)));
                let (y0, y1) = q.iter().fold((f64::MAX, f64::MIN), |(a, z), p| (a.min(p.1), z.max(p.1)));
                let room = 0.1 * (x1 - x0).max(y1 - y0);
                ShapeBox { x: x0 - room, y: y0 - room, w: x1 - x0 + 2.0 * room, h: y1 - y0 + 2.0 * room }
            }
            _ => shapes_bounds(store.doc(), &self.kinds, &moved)?,
        };
        Some(Live::Moved { drawing_id: g.drawing_id.clone(), serial: g.serial, hide: g.hide.clone()?, page: g.page.clone(), moved: Rc::new(moved), bounds, shift: None })
    }

    /// How far a drag of the selection has taken it, before it lands: the drawing still has the shapes where they were.
    pub(in crate::app::draw) fn select_dragged(&self) -> Option<fl_geom::matrix::Matrix> {
        self.sel.g.as_ref().filter(|g| g.moved && g.mode != Mode::Marquee)?.m
    }

    pub(super) fn select_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let zoom = cx.zoom;
        let Some(mut s_) = self.sel.g.take() else { return };
        s_.cur = *e;
        self.live_changed = true;
        if let Some(pts) = s_.lasso.as_mut() {
            // A polygon is built from clicks, so letting go of one does nothing but wait for the next corner.
            if s_.poly {
                s_.open = true;
                self.sel.g = Some(s_);
                return;
            }
            lasso_point(pts, (e.x, e.y), zoom);
            // Alt held as you let go keeps the lasso open: each Alt+click adds a straight side.
            if e.alt {
                s_.open = true;
                s_.marks.push(pts.len());
                self.sel.g = Some(s_);
                return;
            }
            self.sel.g = Some(s_);
            return self.finish_lasso(cx);
        }
        if s_.mode == Mode::Marquee {
            self.sel.g = Some(s_);
            self.select_move(e, cx);
            let s_ = self.sel.g.take().expect("held");
            self.selection_stays_here(&[s_.start, (e.x, e.y)], cx);
            let area = Area::Box(rect_from_points(s_.start, (e.x, e.y)));
            self.conclude(cx, s_, area, e.modifier);
            return;
        }
        if !s_.moved && (e.x - s_.start.0).hypot(e.y - s_.start.1) * zoom < DRAG_PX {
            if let Some(id) = &s_.toggle_off_on_click {
                let ids: Vec<String> = cx.store.ui().selection.iter().filter(|x| *x != id).cloned().collect();
                set_selection_keeping(cx.store, ids);
            }
            return;
        }
        self.sel.g = Some(s_);
        let m = self.gesture_matrix(cx, true);
        let s_ = self.sel.g.take().expect("held");
        let label = match s_.mode {
            Mode::Move => "Move",
            Mode::Scale => "Resize",
            _ => "Rotate",
        };
        self.land_matrix(cx, label, &s_.originals, MatrixFor::All(m), &s_.parts, None, true);
    }

    /// Closes a lasso and selects what it touches.
    fn finish_lasso(&mut self, cx: &mut Cx) {
        let Some(s_) = self.sel.g.take() else { return };
        self.live_changed = true;
        let pts = match &s_.mag {
            Some(m) => m.outline(),
            None => s_.lasso.clone().unwrap_or_default(),
        };
        if pts.len() < 3 {
            return;
        }
        self.selection_stays_here(&pts, cx);
        let swap = s_.cur.modifier;
        self.conclude(cx, s_, Area::Lasso(pts), swap);
    }

    /// The end of a box or a lasso: picks what it covers. The first time it covers only part of a shape, Frameling asks which you meant
    /// (the whole shape, or just the bit you went round) and remembers. Ctrl swaps the answer for this one drag.
    fn conclude(&mut self, cx: &mut Cx, g: Gesture, area: Area, swap: bool) {
        // The gesture's own base is what the pick goes on top of.
        self.sel.g = Some(g);
        let g = self.sel.g.take().expect("just put");
        let (did, base, base_pick) = (g.drawing_id.clone(), g.base.clone(), g.base_pick.clone());
        let elsewhere = cx.store.ui().elsewhere.clone();
        let place = |this: &mut Draw, cx: &mut Cx, scope: Scope| -> Option<(ScopedPick, Vec<String>)> {
            this.sel.g = Some(Gesture { ..clone_base(&g) });
            let r = this.pick_now(cx, &area, scope);
            this.sel.g = None;
            r
        };
        if super::is_merge(cx.store) {
            if let Some((pick, ids)) = place(self, cx, Scope::Whole) {
                self.land_pick_on(cx, &did, ids, &base, &base_pick, pick);
            }
            // A box or lasso over only part of a shape picks just that part (cut out when it moves or changes).
            self.pick_part(cx, &area);
            return;
        }
        let Some((probe, _)) = place(self, cx, Scope::Whole) else { return };
        let slot: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let s2 = slot.clone();
        // Nothing to ask when every shape is wholly inside, or when Ctrl is already saying which way this one goes.
        let opts = fl_doc::choices::AskOpts { matters: Some(probe.differs && !swap), gently: None };
        let _ = cx.choices.with_choice(SCOPE_CHOICE, move |v| *s2.borrow_mut() = Some(v.to_string()), &opts);
        let answer = slot.borrow_mut().take();
        match answer {
            Some(v) => {
                if let Some((pick, ids)) = place(self, cx, Scope::for_drag(Scope::of(&v), swap)) {
                    self.land_pick_on(cx, &did, ids, &base, &base_pick, pick);
                }
                self.span_area(cx, &area, elsewhere);
            }
            // A sheet is up: the shapes as they are wait with it (the drawing may change under the sheet).
            None => {
                let shapes = Rc::new(vector_drawing(cx.store).map(|d| list(&d, "shapes").to_vec()).unwrap_or_default());
                self.sel.asking.push(Asking { slot, area, swap, drawing_id: did, shapes, base, base_pick, elsewhere });
            }
        }
    }

    /// Takes the answers to "the whole shape or just the bit?" that came since the last frame.
    pub(super) fn pump_select(&mut self, cx: &mut Cx) {
        let mut i = 0;
        while i < self.sel.asking.len() {
            let answer = self.sel.asking[i].slot.borrow_mut().take();
            match answer {
                Some(v) => {
                    let a = self.sel.asking.remove(i);
                    let scope = Scope::for_drag(Scope::of(&v), a.swap);
                    let pick = pick_scoped(cx.store.doc(), &self.kinds, &a.shapes, &a.area, scope, !super::is_merge(cx.store), None);
                    let ids = pick_ids(&a.shapes, &a.base, &pick);
                    self.land_pick_on(cx, &a.drawing_id, ids, &a.base, &a.base_pick, pick);
                    self.span_area(cx, &a.area, a.elsewhere);
                    self.live_changed = true;
                }
                None => i += 1,
            }
        }
    }

    pub(super) fn select_cancel(&mut self, cx: &mut Cx) {
        if let Some(g) = self.sel.g.take() {
            if g.mode == Mode::Marquee {
                set_selection(cx.store, g.base.clone());
                self.sel.set_parts(&g.drawing_id, &g.base, g.base_pick);
            }
            self.live_changed = true;
        }
    }

    /// Lets go of a lasso or polygon left open, without picking anything.
    pub fn cancel_open_lasso(&mut self) -> bool {
        if self.sel.g.as_ref().is_some_and(|g| g.open) {
            self.sel.g = None;
            self.live_changed = true;
            return true;
        }
        false
    }

    /// Is a lasso or polygon left open on a vector layer, waiting for Enter?
    pub fn lasso_open(&self) -> bool {
        self.sel.g.as_ref().is_some_and(|g| g.open && g.lasso.is_some())
    }

    /// Closes a lasso or polygon left open and picks what it covers (Enter).
    pub fn close_open_lasso(&mut self, cx: &mut Cx) -> bool {
        if self.lasso_open() {
            self.finish_lasso(cx);
            return true;
        }
        false
    }

    /// Takes the last corner of an open polygon or lasso back (Backspace). At the first one, it lets go of the whole thing.
    pub fn back_open_lasso(&mut self, zoom: f64) -> bool {
        if self.px.back_open(self.cling, zoom) {
            self.live_changed = true;
            return true;
        }
        let reach = reach_of(self.cling, zoom);
        let Some(g) = self.sel.g.as_mut().filter(|g| g.open && g.lasso.is_some()) else { return false };
        let pts = g.lasso.as_mut().expect("checked");
        let keep = if let Some(m) = g.mag.as_mut() {
            // A magnetic trace takes back its last fastened stretch, and carries on from the pointer.
            let kept = m.back();
            if kept {
                m.move_to((g.cur.x, g.cur.y), reach, zoom);
                *pts = m.pts.clone();
            }
            kept
        } else if g.poly {
            if pts.len() <= 1 {
                false
            } else {
                pts.pop();
                true
            }
        } else {
            g.marks.pop();
            match g.marks.last() {
                Some(&n) => {
                    pts.truncate(n);
                    true
                }
                None => false,
            }
        };
        if !keep {
            self.sel.g = None;
        }
        self.live_changed = true;
        true
    }

    /// What the pointer looks like over the canvas with a selection tool: a resize arrow on a handle, a move cross over a shape.
    pub(super) fn select_hover(&mut self, e: &ToolPointer, cx: &mut Cx) -> Cursor {
        if self.sel.g.as_ref().is_some_and(|g| g.open) {
            let reach = reach_of(self.cling, cx.zoom);
            if let Some(g) = self.sel.g.as_mut() {
                g.cur = *e;
                // The magnetic trace follows the pointer to the edge it is near.
                if let Some(m) = g.mag.as_mut() {
                    m.move_to((e.x, e.y), reach, cx.zoom);
                    g.lasso = Some(m.pts.clone());
                }
            }
            self.live_changed = true;
            return Cursor::Crosshair;
        }
        let Some(d) = vector_drawing(cx.store) else { return Cursor::Default };
        let did = s(&d, "id").unwrap_or("").to_string();
        let selection = cx.store.ui().selection.clone();
        let cut = self.pending_cut(cx.store).map(|c| c.lifted.clone());
        let sel = cut.clone().unwrap_or_else(|| selected_on(&d, &selection));
        let parts = if cut.is_some() { PartMap::new() } else { self.sel.current_parts(&did, &selection) };
        let turned = if parts.is_empty() && cut.is_none() { self.turned_of(cx.store, &did, &selection, sel.iter()) } else { None };
        if let Some(t) = turned {
            use super::transform::maths::Handle as BH;
            let f = t.frame();
            match t.hit(e.x, e.y, cx.zoom) {
                Some(Handle::Rotate) => return Cursor::Grab,
                Some(h) => {
                    let bh = match h {
                        Handle::Nw => BH::Nw,
                        Handle::Ne => BH::Ne,
                        Handle::Se => BH::Se,
                        _ => BH::Sw,
                    };
                    return super::transform::arrow_for(&f, bh, false);
                }
                None => {}
            }
        } else if let Some(b) = if cut.is_some() { shapes_bounds(cx.store.doc(), &self.kinds, &sel) } else { picked_bounds(cx.store.doc(), &self.kinds, &sel, &parts) } {
            let bx = handle_box(b, &parts, cx.zoom);
            match hit_handle(&bx, e.x, e.y, cx.zoom) {
                Some(Handle::Nw | Handle::Se) => return Cursor::ResizeNwse,
                Some(Handle::Ne | Handle::Sw) => return Cursor::ResizeNesw,
                Some(Handle::Rotate) => return Cursor::Grab,
                None => {}
            }
        }
        let on = self.top_hit(cx.store, &d, e.x, e.y, HIT_TOL / cx.zoom).is_some();
        if on {
            Cursor::Move
        } else {
            Cursor::Default
        }
    }

    // ---------------------------------------------------------------- landing a matrix

    /// Puts a matrix on the selected shapes as one undo step: what letting go of a drag does, and what the Position and size boxes do.
    /// On a merge layer they land the merge way (joining their colour and cutting what they cover). Mid-tween the same change is made
    /// to the key it creates.
    pub(super) fn land_matrix(&mut self, cx: &mut Cx, label: &str, originals: &[Value], m: MatrixFor, parts: &PartMap, coalesce: Option<&str>, in_between_aware: bool) {
        let ids: Vec<(String, Matrix)> = originals.iter().filter_map(|o| Some((s(o, "id")?.to_string(), m.for_shape(o)?))).collect();
        if ids.is_empty() {
            return;
        }
        // Looked up by id, so thousands of shapes picked cost what they should.
        let by_id: HashMap<String, Matrix> = ids.iter().cloned().collect();
        if super::is_merge(cx.store) {
            let moved: Vec<Value> = originals.iter().filter_map(|o| by_id.get(s(o, "id")?).map(|mm| transform_picked(cx.store.doc(), &self.kinds, o, mm, parts))).collect();
            // Part of a merged shape picked with a box lands from the drawing as it is cut.
            let before = match self.pending_cut(cx.store) {
                Some(c) => c.shapes.clone(),
                None => super::active_shapes(cx.store),
            };
            self.sel.cut = None;
            let next = {
                let cache = self.items.borrow();
                match (super::Shapes::read(&before, &cache), super::Shapes::read(&moved, &cache)) {
                    (Some(have), Some(inc)) => Some(super::with_env(|env| fl_geom::merge::place_moved(&have.items, &inc.items, env))).map(|r| (have, inc, r)),
                    _ => None,
                }
            };
            let Some((have, inc, r)) = next else { return };
            let values = super::merge_values(&have, &inc, &r.shapes, &mut self.items.borrow_mut());
            let then = Then::Select(r.added.iter().map(|i| i.to_string()).collect());
            self.set_shapes_with(cx, label, values, then, coalesce);
            return;
        }
        let parts = parts.clone();
        let co = coalesce.map(String::from);
        // Only the shapes that move are put aside and compared, so a drawing of thousands costs what the few do.
        let _p = crate::app::prof::span("land.prebuilt");
        let prebuilt: Option<HashMap<String, Value>> = (!in_between_aware).then(|| {
            // The shapes as they were picked, moved now (Nudge and Flip): what lands is these, whatever the frame turns out to hold.
            originals.iter().filter_map(|o| by_id.get_key_value(s(o, "id")?).map(|(id, mm)| (id.clone(), transform_picked(cx.store.doc(), &self.kinds, o, mm, &parts)))).collect()
        });
        drop(_p);
        self.edit_with(cx, label, co, Then::Nothing, move |d, t| {
            let _p = crate::app::prof::span("land.recipe");
            // Worked out on the drawing as the edit finds it (a new key is made first when the frame asks for one), so mid-tween the same
            // change is made to what the frame holds.
            let k = super::kinds::kinds();
            let base = path!["drawings", &t.drawing_id, "shapes"];
            let found: Vec<(usize, Value)> = match d.get(&base) {
                Some(Value::Array(shapes)) => shapes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, sh)| {
                        let id = s(sh, "id")?;
                        let next = match &prebuilt {
                            Some(repl) => repl.get(id)?.clone(),
                            None => {
                                let mm = by_id.get(id)?;
                                transform_picked(d.doc(), &k, sh, mm, &parts)
                            }
                        };
                        Some((i, next))
                    })
                    .collect(),
                _ => Vec::new(),
            };
            for (i, v) in found {
                let mut at = base.clone();
                at.push(fl_format::patch::Seg::Index(i as i64));
                if let Some(slot) = d.at(&at) {
                    *slot = v;
                }
            }
        });
    }
}

/// What to do to each shape: the same matrix for all of them (a drag), or one each (Align and Spread out).
pub enum MatrixFor {
    All(Matrix),
    /// A matrix for each shape by its id; a shape with none stays where it is.
    Each(HashMap<String, Matrix>),
}

impl MatrixFor {
    fn for_shape(&self, sh: &Value) -> Option<Matrix> {
        match self {
            MatrixFor::All(m) => Some(*m),
            MatrixFor::Each(by_id) => by_id.get(s(sh, "id")?).copied(),
        }
    }
}

/// Adds a point to a lasso if it's far enough from the last one.
/// How far (document pixels) the magnetic lasso reaches for an outline, from the cling setting (`clingReach`).
fn reach_of(cling: f64, zoom: f64) -> f64 {
    (3.0 + cling.round().clamp(1.0, 10.0) * 3.0) / zoom
}

fn lasso_point(pts: &mut Vec<Pt>, p: Pt, zoom: f64) {
    if pts.last().is_none_or(|l| (p.0 - l.0).hypot(p.1 - l.1) * zoom >= STEP_PX) {
        pts.push(p);
    }
}

/// Whether the pointer is on a point of a picked part.
fn near_picked_point(shapes: &[Value], parts: &PartMap, e: &ToolPointer, zoom: f64) -> bool {
    let reach = (HIT_TOL * 2.0) / zoom;
    shapes.iter().any(|sh| s(sh, "id").and_then(|id| parts.get(id)).is_some_and(|keys| super::pick::shape_points(sh).iter().any(|p| keys.contains(&p.0) && (p.1 - e.x).hypot(p.2 - e.y) <= reach)))
}

/// The marquee box, the lasso so far and the selection's own box, for the canvas to draw over the page.
pub struct Overlay {
    pub marquee: Option<ShapeBox>,
    pub lasso: Option<LassoMarks>,
    /// The box round the selection (as it would land), the handles on it, and a box for each when there are several.
    pub frame: Option<SelectionFrame>,
}

/// The lasso as it stands: its points, the line from the last one to the pointer while it is left open (one or several points), and the
/// edge point a magnetic trace holds.
pub struct LassoMarks {
    pub pts: Vec<Pt>,
    pub rubber: Option<Vec<Pt>>,
    pub cling: Option<Pt>,
}

pub struct SelectionFrame {
    pub corners: [Pt; 4],
    pub stem: (Pt, Pt),
    pub handles: [Pt; 4],
    pub each: Vec<[Pt; 4]>,
    pub points: Vec<Pt>,
}

fn quad(b: &ShapeBox, m: &Matrix) -> [Pt; 4] {
    use fl_geom::matrix::apply;
    [apply(m, b.x, b.y), apply(m, b.x + b.w, b.y), apply(m, b.x + b.w, b.y + b.h), apply(m, b.x, b.y + b.h)]
}

impl Draw {
    /// What a selection tool draws over the canvas this frame.
    pub fn select_overlay(&mut self, store: &fl_doc::store::Store, zoom: f64) -> Overlay {
        use fl_geom::matrix::apply;
        // The picked points of the selection as it is now (worked out first: it may forget stale ones).
        let drawing = vector_drawing(store);
        let selection = store.ui().selection.clone();
        let now_parts = drawing.as_ref().map(|d| self.sel.current_parts(s(d, "id").unwrap_or(""), &selection)).unwrap_or_default();
        let g = self.sel.g.as_ref();
        let marquee = g.filter(|g| g.mode == Mode::Marquee && g.lasso.is_none()).map(|g| rect_from_points(g.start, (g.cur.x, g.cur.y)));
        // A magnetic trace shows the stretch along the edge it is clinging to, where the others show a straight line to the pointer.
        let lasso = g.and_then(|g| {
            g.lasso.as_ref().map(|p| {
                let rubber = match (&g.mag, g.open) {
                    (_, false) => None,
                    (Some(m), true) if m.target.is_some() => Some(m.tail.clone()),
                    (_, true) => Some(vec![(g.cur.x, g.cur.y)]),
                };
                LassoMarks { pts: p.clone(), rubber, cling: g.mag.as_ref().and_then(|m| m.target) }
            })
        });
        let mut out = Overlay { marquee, lasso, frame: None };
        // A pick that spans layers has one box round the lot (see many.rs).
        if super::many::spans(store).is_some() {
            return out;
        }
        let Some(d) = drawing else { return out };
        let in_gesture = g.filter(|g| g.mode != Mode::Marquee);
        let cut = if in_gesture.is_some() { None } else { self.pending_cut(store) };
        let parts_now: &PartMap = in_gesture.map_or(&now_parts, |g| &g.parts);
        let key = BaseKey {
            version: store.doc_version,
            loads: store.loads,
            drawing: s(&d, "id").unwrap_or("").to_string(),
            selection: selection.clone(),
            parts: parts_now.clone(),
            gesture: in_gesture.map(|g| (g.mode, g.start.0.to_bits(), g.start.1.to_bits())),
            cut: cut.is_some(),
        };
        if self.sel.base.as_ref().is_none_or(|(k, _)| *k != key) {
            let _p = crate::app::prof::span("overlay.boxes");
            // The picked shapes by reference: a big pick is not copied out just to be measured.
            let (sel, b0): (Vec<&Value>, Option<ShapeBox>) = match in_gesture {
                Some(g) => (g.originals.iter().collect(), g.bounds),
                None => match cut {
                    Some(c) => (c.lifted.iter().collect(), shapes_bounds(store.doc(), &self.kinds, &c.lifted)),
                    None => {
                        let want: std::collections::HashSet<&str> = selection.iter().map(String::as_str).collect();
                        let sel: Vec<&Value> = list(&d, "shapes").iter().filter(|v| s(v, "id").is_some_and(|id| want.contains(id))).collect();
                        let b = picked_bounds(store.doc(), &self.kinds, sel.iter().copied(), parts_now);
                        (sel, b)
                    }
                },
            };
            let each = if sel.len() > 1 { sel.iter().filter(|v| !parts_now.contains_key(s(v, "id").unwrap_or(""))).map(|v| fl_doc::shape_geom::shape_quad(store.doc(), &self.kinds, v)).collect() } else { Vec::new() };
            let points = sel.iter().flat_map(|v| parts_now.get(s(v, "id").unwrap_or("")).map(|keys| super::pick::shape_points(v).into_iter().filter(|p| keys.contains(&p.0)).map(|p| (p.1, p.2)).collect::<Vec<_>>()).unwrap_or_default()).collect();
            let turned = if parts_now.is_empty() { Turned::of(store.doc(), &self.kinds, sel.iter().copied()) } else { None };
            self.sel.base = Some((key, OverlayBase { count: sel.len(), b0, each, turned, points }));
        }
        let base = &self.sel.base.as_ref().expect("just made").1;
        let (b0, count) = (base.b0, base.count);
        let parts = parts_now;
        let Some(b0) = b0 else { return out };
        if count == 0 {
            return out;
        }
        let in_gesture = in_gesture.is_some_and(|g| g.mode == Mode::Scale || g.mode == Mode::Rotate);
        let b = if in_gesture { b0 } else { handle_box(b0, parts, zoom) };
        let m = g.filter(|g| g.mode != Mode::Marquee && g.moved).and_then(|g| g.m).unwrap_or(IDENTITY);
        let each = base.each.iter().map(|q| q.map(|p| apply(&m, p.0, p.1))).collect();
        let points = base.points.iter().map(|p| apply(&m, p.0, p.1)).collect();
        if let Some(t) = base.turned {
            let q = t.corners();
            let (stem, knob) = t.knob(zoom);
            let at = |p: Pt| apply(&m, p.0, p.1);
            out.frame = Some(SelectionFrame { corners: q.map(at), stem: (at(stem), at(knob)), handles: q.map(at), each, points });
            return out;
        }
        use super::handles::{handle_point, Handle as H};
        let hp = |h| handle_point(&b, h, zoom);
        let top = apply(&m, hp(H::Rotate).0, b.y);
        let rot = apply(&m, hp(H::Rotate).0, hp(H::Rotate).1);
        out.frame = Some(SelectionFrame { corners: quad(&b, &m), stem: (top, rot), handles: [H::Nw, H::Ne, H::Se, H::Sw].map(|h| apply(&m, hp(h).0, hp(h).1)), each, points });
        out
    }
}
