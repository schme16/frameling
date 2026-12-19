//! One Transform session (`src/transform/session.ts`): the box round the selection, what has been done to it so far, and landing it.
//!
//! The document is never touched until you commit. The preview is the canvas's live layer (the same way a Select drag shows), so Escape puts
//! everything back by just letting go of it, and the whole session lands as ONE undo step however many drags it took. Landing reuses what the
//! typed numbers use: `land_matrix` for shapes and the pixel block commit for pixels.

use super::maths::{frame_turned, is_identity, to_art, Frame};
use super::{PICK_LAYER, PICK_PIXELS};
use crate::app::draw::dab::session::{trim_pixels, Block, Session as DabSession};
use crate::app::draw::dab::{block_of, pixel_grid};
use fl_doc::store::Store;
use crate::app::draw::edit::{active_drawing_plain, active_layer};
use crate::app::draw::pixel::fill::place_on_grid;
use crate::app::draw::pick::{transform_picked, PartMap};
use crate::app::draw::select::{hide_of, selected_on, vector_drawing, MatrixFor};
use crate::app::draw::{Cx, Draw, Live};
use fl_doc::edit_ops::Rect;
use fl_doc::jv::{f_or, list, s};
use fl_doc::shape_geom::{shapes_bounds, turned_selection_box};
use fl_doc::shape_kinds::ShapeBox;
use fl_geom::matrix::{Matrix, IDENTITY};
use fl_pixel::mask::{clear_pixels, extract_pixels, mask_bounds, mask_from_alpha, mask_to_image, overlay_pixels, Box4, Mask};
use fl_pixel::resample::{is_lossless, is_square, resample_pixels, Img, Resample, Upscaled};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

/// What landing said: it worked, and whether the pixels were picked again so the result is not exactly what went in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Landed {
    pub ok: bool,
    pub lossy: bool,
}

/// What the shapes of a vector session keep.
pub(super) struct VecPart {
    drawing_id: String,
    /// The shapes picked, as they were when the session began (every preview works from these).
    originals: Rc<Vec<Value>>,
    /// The ids of those, for the page's picture to leave out, and the number that names that page.
    hide: Rc<HashSet<String>>,
    serial: u64,
    /// The drawing's shapes while a picked part of a merged shape is moved (the pieces lifted out), when there is one.
    page: Option<Rc<Vec<Value>>>,
}

/// What the pixels of a pixel session keep: the drawing with the selected pixels taken out, only the selected ones, and the mask as a picture.
pub(super) struct PixPart {
    size: f64,
    w: usize,
    h: usize,
    mask: Mask,
    b: Box4,
    base: Vec<u8>,
    lifted: Img,
    mask_img: Img,
    up_lifted: Option<Upscaled>,
    up_mask: Option<Upscaled>,
    how: Resample,
    /// What the canvas shows: the whole drawing as it is with the pixels where they are now.
    live: Rc<RefCell<DabSession>>,
    shown: bool,
    /// The selection as the box has put it, which the marching outline follows while the change is open.
    shown_mask: Option<Mask>,
}

pub(super) enum Part {
    Vector(VecPart),
    Pixel(Box<PixPart>),
}

pub struct Session {
    pub(super) part: Part,
    layer_id: String,
    frame: f64,
    doc_version: u64,
    selection: Vec<String>,
    pub f: Frame,
    /// What kinds of change were made (Move, Resize, Turn, Slant), to name the undo step.
    used: Vec<&'static str>,
}

impl Session {
    pub fn is_pixel(&self) -> bool {
        matches!(self.part, Part::Pixel(_))
    }

    /// Document pixels to an art pixel (1 for shapes).
    pub fn pixel_size(&self) -> f64 {
        match &self.part {
            Part::Pixel(p) => p.size,
            Part::Vector(_) => 1.0,
        }
    }

    /// The name of the undo step: what was done, or Transform when it was several things.
    pub fn label(&self) -> &'static str {
        if self.used.len() == 1 {
            self.used[0]
        } else {
            "Transform"
        }
    }

    pub fn dirty(&self) -> bool {
        !is_identity(&self.f.m)
    }
}

/// Numbers typed one after another in the same box on the same pixels. Each starts again from the pixels the first one began with, so
/// stepping a width up and back down gives back what was there.
struct NumRun {
    s: Session,
    key: &'static str,
    /// What the last one left behind: anything else changing the drawing or the selection ends the run.
    doc_version: u64,
    mask: Option<Mask>,
}

/// What the Transform tool remembers between frames.
#[derive(Default)]
pub struct Xform {
    pub(super) s: Option<Session>,
    pub(super) drag: Option<super::Drag>,
    /// Something is changed and open, for Undo to put back before it goes to the drawing's own steps.
    pub open: Rc<Cell<bool>>,
    /// Where the last thing to ask said its words: a command's go to the toast, the tool's to the canvas hint. A change behind the session's
    /// back is told the same way (`sayWith`).
    pub(super) says: bool,
    /// The box round the picked shapes, kept while the drawing, the layer, the frame and the selection are what they were (working shapes'
    /// outlines out is real work, and the overlay, the options and the pointer all ask every frame).
    run: Option<NumRun>,
    box_cache: RefCell<Option<(BoxKey, Option<(Rect, Matrix)>)>>,
}

type BoxKey = (u64, u64, String, u64, Vec<String>);

impl Xform {
    pub fn session(&self) -> Option<&Session> {
        self.s.as_ref()
    }
}

/// What a selection's box is: whether it is pixels, and its rectangle in document pixels.
pub(in crate::app::draw) struct BoxOf {
    pub pixel: bool,
    pub r0: Rect,
    /// Where `r0` lies: the identity for an upright box, or the own turn and slant of the item (or items turned alike) it is round.
    pub base: Matrix,
}

/// The active pixel layer, with the grid it paints on.
fn grid_of(store: &Store) -> Option<(Value, usize, usize)> {
    let (li, problem) = active_layer(store.doc(), store.ui().active_layer_id.as_deref());
    if problem.is_some() {
        return None;
    }
    let layer = list(store.doc(), "layers").get(li?)?.clone();
    (s(&layer, "kind") == Some("pixel")).then(|| {
        let (w, h) = pixel_grid(store.doc(), &layer);
        (layer, w, h)
    })
}

/// The drawing on this frame as a whole grid of pixels (clear when there is none), and the drawing's id.
fn grid_pixels(store: &Store, w: usize, h: usize) -> (Vec<u8>, Option<String>) {
    let ui = store.ui();
    match active_drawing_plain(store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("pixel")) {
        Some(d) => (place_on_grid(&crate::app::draw::pixel::block_placed(d, &store.blobs), w, h), s(d, "id").map(String::from)),
        None => (vec![0; w * h * 4], None),
    }
}

impl Draw {
    // ---------------------------------------------------------------- what is selected

    /// The box round what is selected on the layer you are on, and which kind of thing it is. None when nothing is.
    pub(in crate::app::draw) fn xf_selection_box(&self, store: &Store) -> Option<BoxOf> {
        if let Some((layer, w, h)) = grid_of(store) {
            let m = self.px.selection().filter(|m| m.width == w && m.height == h)?;
            let b = mask_bounds(&m)?;
            let sz = f_or(&layer, "pixelSize", 1.0).max(1.0);
            let (x0, y0, x1, y1) = (b.x0 as f64, b.y0 as f64, b.x1 as f64, b.y1 as f64);
            return Some(BoxOf { pixel: true, r0: Rect { x: x0 * sz, y: y0 * sz, w: (x1 - x0 + 1.0) * sz, h: (y1 - y0 + 1.0) * sz }, base: IDENTITY });
        }
        let key: BoxKey = (store.doc_version, store.loads, store.ui().active_layer_id.clone().unwrap_or_default(), store.ui().frame.to_bits(), store.ui().selection.clone());
        if let Some((k, r0)) = &*self.xf.box_cache.borrow() {
            if *k == key && self.sel.cut.is_none() {
                return r0.map(|(r0, base)| BoxOf { pixel: false, r0, base });
            }
        }
        // Text, particles and symbols that are turned or slanted get a box lying along their own sides; anything else the upright one.
        let r0 = self.xf_vector_target(store).and_then(|(originals, _, _)| {
            if let Some((b, base)) = turned_selection_box(store.doc(), &self.kinds, &originals) {
                return Some((Rect { x: b.x, y: b.y, w: b.w, h: b.h }, base));
            }
            shapes_bounds(store.doc(), &self.kinds, &originals).map(|b| (Rect { x: b.x, y: b.y, w: b.w, h: b.h }, IDENTITY))
        });
        // A lifted part of a merged shape changes what is picked without changing the key, so that is never kept.
        if self.sel.cut.is_none() {
            *self.xf.box_cache.borrow_mut() = Some((key, r0));
        }
        r0.map(|(r0, base)| BoxOf { pixel: false, r0, base })
    }

    /// The selected shapes on the active vector layer (part of a merged shape picked with a box counts as that part), the drawing's id and the
    /// page a lifted part leaves.
    fn xf_vector_target(&self, store: &Store) -> Option<(Vec<Value>, String, Option<Rc<Vec<Value>>>)> {
        let d = vector_drawing(store)?;
        let did = s(&d, "id").unwrap_or("").to_string();
        let (originals, page) = match self.pending_cut(store) {
            Some(c) => (c.lifted.clone(), Some(Rc::new(c.page()))),
            None => (selected_on(&d, &store.ui().selection), None),
        };
        (!originals.is_empty()).then_some((originals, did, page))
    }

    /// The frame to draw and hit-test: the session's, or a fresh one round the selection when no session has begun.
    pub(in crate::app::draw) fn xf_current_frame(&self, store: &Store) -> Option<Frame> {
        match &self.xf.s {
            Some(s) => Some(s.f),
            None => self.xf_selection_box(store).map(|b| frame_turned(b.r0, b.base)),
        }
    }

    /// Why a session can't begin here, in plain words, or None when it can.
    pub(in crate::app::draw) fn xf_why_not(&self, store: &Store) -> Option<String> {
        let (li, problem) = active_layer(store.doc(), store.ui().active_layer_id.as_deref());
        if let Some(p) = problem {
            return p.hint().map(String::from);
        }
        let kind = li.and_then(|i| s(&list(store.doc(), "layers")[i], "kind").map(String::from));
        let Some(kind) = kind.filter(|k| k == "vector" || k == "pixel") else { return Some(PICK_LAYER.into()) };
        if kind == "pixel" {
            if let Some(why) = self.words_in_the_way(store) {
                return Some(why.into());
            }
        }
        if self.xf_selection_box(store).is_none() {
            return Some(if kind == "pixel" { PICK_PIXELS.into() } else { PICK_SHAPE_SELECT.into() });
        }
        None
    }

    pub fn xf_dirty(&self) -> bool {
        self.xf.s.as_ref().is_some_and(|s| s.dirty())
    }

    /// Something is open: the Undo command puts it back first.
    pub(super) fn xf_sync_open(&self) {
        self.xf.open.set(self.xf_dirty());
    }

    // ---------------------------------------------------------------- beginning, changing, ending

    /// Is the session still about what it began on? Anything else changing the drawing, the frame, the layer or the selection ends it.
    fn xf_still_here(&self, cx: &Cx) -> bool {
        let Some(s) = &self.xf.s else { return false };
        let ui = cx.store.ui();
        if cx.store.doc_version != s.doc_version || ui.frame != s.frame || ui.active_layer_id.as_deref() != Some(s.layer_id.as_str()) || ui.selection != s.selection {
            return false;
        }
        match &s.part {
            Part::Pixel(p) => self.px.sel.as_ref() == Some(&p.mask),
            Part::Vector(_) => true,
        }
    }

    /// Begins a session on what is selected, or hands back the one that is open. None (the reason in `xf_why_not`) when it can't.
    pub(super) fn xf_begin(&mut self, cx: &mut Cx) -> Option<Frame> {
        if let Some(s) = &self.xf.s {
            return Some(s.f);
        }
        if self.px.is_floating() {
            self.drop_floating(cx);
        }
        let sel = self.xf_selection_box(cx.store)?;
        self.xf_why_not(cx.store).is_none().then_some(())?;
        let ui = cx.store.ui().clone();
        let layer_id = ui.active_layer_id.clone().unwrap_or_default();
        let part = if sel.pixel {
            let (layer, w, h) = grid_of(cx.store)?;
            let mask = self.px.selection().filter(|m| m.width == w && m.height == h)?;
            let b = mask_bounds(&mask)?;
            let (pixels, drawing) = grid_pixels(cx.store, w, h);
            let lifted = Img { width: w, height: h, pixels: extract_pixels(&pixels, &mask) };
            let mask_img = Img { width: w, height: h, pixels: mask_to_image(&mask) };
            let size = f_or(&layer, "pixelSize", 1.0).max(1.0);
            let live = self.xf_float_session(cx, size, drawing.as_deref(), w, h);
            let how = Resample::of(cx.choices.current_choice(super::RESAMPLE_CHOICE).as_deref().unwrap_or("crisp"));
            Part::Pixel(Box::new(PixPart { size, w, h, base: clear_pixels(&pixels, &mask), mask, b, lifted, mask_img, up_lifted: None, up_mask: None, how, live, shown: false, shown_mask: None }))
        } else {
            let (originals, did, page) = self.xf_vector_target(cx.store)?;
            let (hide, named) = hide_of(&did, &originals);
            self.live_gen += 1;
            let serial = if page.is_some() { self.live_gen } else { named };
            Part::Vector(VecPart { drawing_id: did, originals: Rc::new(originals), hide, serial, page })
        };
        let f = frame_turned(sel.r0, sel.base);
        self.xf.s = Some(Session { part, layer_id, frame: ui.frame, doc_version: cx.store.doc_version, selection: ui.selection, f, used: Vec::new() });
        self.live_changed = true;
        Some(f)
    }

    /// The picture the canvas shows while pixels are transformed: a session of the drawing's own pixels, filled in by `xf_show_pixels`.
    fn xf_float_session(&self, cx: &Cx, size: f64, drawing: Option<&str>, w: usize, h: usize) -> Rc<RefCell<DabSession>> {
        let ui = cx.store.ui();
        let (block, _): (Block, Option<String>) = block_of(active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame), &cx.store.blobs, false);
        let mut sess = DabSession::new(w, h, size, Block { pixels: Arc::clone(&block.pixels), ..block });
        sess.replace_mode(drawing.unwrap_or("").to_string());
        Rc::new(RefCell::new(sess))
    }

    /// Sets the whole change (and the pivot), and shows it. `used` names what it was, for the undo step.
    pub(super) fn xf_set_frame(&mut self, m: Matrix, pivot: (f64, f64), used: Option<&'static str>) {
        let Some(s) = self.xf.s.as_mut() else { return };
        s.f.m = m;
        s.f.pivot = pivot;
        if let Some(u) = used {
            if !s.used.contains(&u) {
                s.used.push(u);
            }
        }
        self.xf_show_pixels();
        self.xf_sync_open();
        self.live_changed = true;
    }

    /// What the pixels would be with the change landed, and the selection that goes with them. The same as the landing makes.
    fn xf_pixels_after(p: &mut PixPart, art: &Matrix, how: Resample) -> Vec<u8> {
        let smooth = how == Resample::Crisp && !is_square(art);
        if smooth {
            if p.up_lifted.is_none() {
                p.up_lifted = Some(Upscaled::new(&p.lifted, p.b));
            }
            if p.up_mask.is_none() {
                p.up_mask = Some(Upscaled::new(&p.mask_img, p.b));
            }
        }
        let moved = resample_pixels(&p.lifted, p.b, art, how, p.up_lifted.as_ref());
        overlay_pixels(&p.base, &moved, p.w, p.h, 0, 0)
    }

    fn xf_mask_after(p: &mut PixPart, art: &Matrix, how: Resample) -> Mask {
        let moved = resample_pixels(&p.mask_img, p.b, art, how, p.up_mask.as_ref());
        mask_from_alpha(&moved, p.w, p.h)
    }

    /// The canvas shows the drawing with the pixels where the box has put them.
    fn xf_show_pixels(&mut self) {
        let Some(s) = self.xf.s.as_mut() else { return };
        let dirty = !is_identity(&s.f.m);
        let m = s.f.m;
        let Part::Pixel(p) = &mut s.part else { return };
        if !dirty {
            p.shown = false;
            p.shown_mask = None;
            return;
        }
        let art = to_art(&m, p.size);
        let how = p.how;
        let comp = Self::xf_pixels_after(p, &art, how);
        p.shown_mask = Some(Self::xf_mask_after(p, &art, how));
        let mut sess = p.live.borrow_mut();
        sess.reset();
        for y in 0..p.h {
            for x in 0..p.w {
                let i = (y * p.w + x) * 4;
                let px = [comp[i], comp[i + 1], comp[i + 2], comp[i + 3]];
                if sess.base_at(x, y) != px {
                    sess.put(x, y, px, None);
                }
            }
        }
        drop(sess);
        p.shown = true;
    }

    /// What a pixel session shows while it is open.
    pub(in crate::app::draw) fn xf_pixel_live(&self) -> Option<Rc<RefCell<DabSession>>> {
        match &self.xf.s.as_ref()?.part {
            Part::Pixel(p) if p.shown => Some(p.live.clone()),
            _ => None,
        }
    }

    /// The selection where the open change has put it, for the outline to follow (`setSelectionShownAs`).
    pub(in crate::app::draw) fn xf_shown_mask(&self) -> Option<Mask> {
        match &self.xf.s.as_ref()?.part {
            Part::Pixel(p) if p.shown => p.shown_mask.clone(),
            _ => None,
        }
    }

    /// What a vector session shows while it is open: the shapes as the box has put them.
    pub(in crate::app::draw) fn xf_live(&self, store: &fl_doc::store::Store) -> Option<Live> {
        let s = self.xf.s.as_ref()?;
        let Part::Vector(v) = &s.part else { return None };
        if !s.dirty() {
            return None;
        }
        let m = s.f.m;
        let moved: Vec<Value> = v.originals.iter().map(|o| transform_picked(store.doc(), &self.kinds, o, &m, &PartMap::new())).collect();
        let bounds: ShapeBox = shapes_bounds(store.doc(), &self.kinds, &moved)?;
        Some(Live::Moved { drawing_id: v.drawing_id.clone(), serial: v.serial, hide: v.hide.clone(), page: v.page.clone(), moved: Rc::new(moved), bounds, shift: None })
    }

    /// The shapes picked when the session began, for the box to draw a thin box round each.
    pub fn xf_picked(&self) -> Option<Rc<Vec<Value>>> {
        match &self.xf.s.as_ref()?.part {
            Part::Vector(v) => Some(v.originals.clone()),
            Part::Pixel(_) => None,
        }
    }

    /// Lets go of the session without landing it. `told` is for a change that happened behind its back.
    fn xf_drop(&mut self, told: bool) {
        let Some(s) = self.xf.s.take() else { return };
        self.live_changed = true;
        self.xf_sync_open();
        if told && s.dirty() {
            let m = "Transform put back: something else changed while it was open.".to_string();
            if self.xf.says {
                self.says.push(m);
            } else {
                self.hints.push(m);
            }
        }
    }

    /// Puts everything back as it was (Escape).
    pub(in crate::app::draw) fn xf_cancel(&mut self) {
        self.xf_drop(false);
    }

    /// Once a frame: a change behind the session's back puts it back, and putting the tool down lands it.
    pub(in crate::app::draw) fn xf_watch(&mut self, cx: &mut Cx) {
        // The command to put the pivot in the middle needs a box: the tool's own, or (in other tools) a selection that may have one.
        let boxed = self.xf.s.is_some() || !cx.store.ui().selection.is_empty() || self.px.sel.is_some();
        self.set_clip_flag(crate::app::draw::commands::XFORM_BOX, boxed);
        if self.xf.s.is_none() {
            self.xf.drag = None;
            self.xf_sync_open();
            return;
        }
        if !self.xf_still_here(cx) {
            self.xf.drag = None;
            return self.xf_drop(true);
        }
        if !self.xf_tool_active(cx.store) {
            self.xf.drag = None;
            self.xf_land(cx);
        }
        self.xf_sync_open();
    }

    /// Puts down what is still in the air (pixels being moved, a transform not yet applied, words being typed) as its own undo step, before
    /// something changes the layers, the frames or the artboards under it. What is selected stays selected.
    pub fn land_loose(&mut self, cx: &mut Cx) {
        if self.px.is_floating() {
            self.drop_floating(cx);
        }
        if self.xf_dirty() {
            self.xf_land(cx);
        }
        if self.text.active() {
            self.text_stop(cx);
        }
    }

    /// Is anything still in the air?
    pub fn is_loose(&self) -> bool {
        self.px.is_floating() || self.xf_dirty() || self.text.active()
    }

    /// A typed size, turn or place on the picked pixels, landed at once. `m` works on the page, from where the pixels are now.
    pub(in crate::app::draw) fn xf_number(&mut self, cx: &mut Cx, label: &'static str, key: &'static str, m: &Matrix) {
        let run = self.xf.run.take().filter(|r| r.key == key && r.doc_version == cx.store.doc_version && r.mask == self.px.sel && r.s.layer_id == cx.store.ui().active_layer_id.as_deref().unwrap_or_default() && r.s.frame == cx.store.ui().frame);
        let mut s = match run {
            Some(r) => r.s,
            None => {
                if self.xf_begin(cx).is_none() {
                    return;
                }
                self.xf.s.take().expect("just begun")
            }
        };
        self.live_changed = true;
        s.f.m = fl_geom::matrix::multiply(m, &s.f.m);
        let total = s.f.m;
        let Part::Pixel(p) = &mut s.part else { return };
        self.px.join_as = Some(format!("num-{key}"));
        let r = self.xf_land_pixels(cx, label, p, &total);
        self.px.join_as = None;
        if r.ok {
            self.xf.run = Some(NumRun { s, key, doc_version: cx.store.doc_version, mask: self.px.sel.clone() });
        }
    }

    /// Applies the session as one undo step. Nothing to land (the box was never changed) just ends it. What is selected stays selected, so the box
    /// is still there for another go.
    pub(super) fn xf_commit(&mut self, cx: &mut Cx) -> Landed {
        if self.xf.s.is_none() {
            return Landed { ok: true, lossy: false };
        }
        if !self.xf_dirty() {
            self.xf_drop(false);
            return Landed { ok: true, lossy: false };
        }
        if !self.xf_still_here(cx) {
            self.xf_drop(true);
            return Landed { ok: false, lossy: false };
        }
        let mut s = self.xf.s.take().expect("checked");
        self.live_changed = true;
        let label = s.label();
        let m = s.f.m;
        let r = match &mut s.part {
            Part::Vector(v) => {
                let originals = v.originals.clone();
                self.land_matrix(cx, label, &originals, MatrixFor::All(m), &PartMap::new(), None, true);
                Landed { ok: true, lossy: false }
            }
            Part::Pixel(p) => self.xf_land_pixels(cx, label, p, &m),
        };
        self.xf_sync_open();
        r
    }

    fn xf_land_pixels(&mut self, cx: &mut Cx, label: &str, p: &mut PixPart, m: &Matrix) -> Landed {
        let art = to_art(m, p.size);
        let how = Resample::of(cx.choices.current_choice(super::RESAMPLE_CHOICE).as_deref().unwrap_or("crisp"));
        let lossy = !is_lossless(&art, p.b);
        let ui = cx.store.ui().clone();
        let Some(d) = active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("pixel")) else {
            self.hints.push("There is nothing drawn on this frame yet.".into());
            return Landed { ok: false, lossy: false };
        };
        let _ = d;
        let pixels = Self::xf_pixels_after(p, &art, how);
        let mask = Self::xf_mask_after(p, &art, how);
        let placed = trim_pixels(pixels, p.w, p.h, 0, 0);
        self.commit_block(cx, label, placed, false, None);
        self.psel_follow(cx);
        self.px.sel = Some(mask);
        Landed { ok: true, lossy }
    }
}

/// What the tool says when nothing is picked on a vector layer, in the words `whyNot` uses.
pub const PICK_SHAPE_SELECT: &str = "Click a shape to transform it, or pick several with Select first.";
