//! Select on a pixel layer (`src/select/pixel-tool.ts`, `pixel-state.ts`): pick pixels with a box, a lasso, a polygon or the magic wand, then
//! drag them to move them. Shift adds to the selection, Alt takes away (Alt+drag inside it copies the pixels instead). Once something is
//! selected, painting stays inside it, and the flips work on just that part.
//!
//! Moving lifts the pixels: the canvas shows the move (the edit's tiles, as every pixel tool does) and nothing in the document changes until
//! they are dropped (a new selection, another tool, frame or layer). The whole move, however many drags and nudges it took, lands as one undo
//! step. Saved selections are kept and brought back here too (`save_pixel_selection`, `load_pixel_selection`), and the magnetic lasso
//! clings to the edges of the drawing (`Pick::Magnetic`).

use super::fill::place_on_grid;
use crate::app::draw::magnetic::{MagneticTrace, PixelSource};
use super::words::{fresh, in_words, mask_with_words, put_words, with_words, word_at, words_here};
use super::Pixel;
use crate::app::draw::dab::session::{trim_pixels, Block, Session};
use crate::app::draw::dab::{block_of, pixel_grid};
use crate::app::draw::edit::{active_drawing_plain, active_layer};
use crate::app::draw::{Cx, Draw};
use fl_doc::colour::parse_hex;
use fl_doc::jv::{f_or, list, s};
use fl_pen::stream::ToolPointer;
use fl_pixel::mask::*;
use fl_pixel::px::doc_to_pixel;
use fl_pixel::transform::{flip_h, flip_v, flip_in_selection, Around};
use fl_text::pixel::KeptText;
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

thread_local! {
    /// The tone the Levels and Curves card left for `PixelOp::Tone` to apply (the op itself is a plain marker).
    static PENDING_TONE: RefCell<Option<fl_pixel::tone::Tone>> = const { RefCell::new(None) };
}

/// Leaves the tone for the next `PixelOp::Tone`.
pub fn set_pending_tone(t: fl_pixel::tone::Tone) {
    PENDING_TONE.with(|p| *p.borrow_mut() = Some(t));
}

/// A drag shorter than this (screen pixels) is a click.
const DRAG_PX: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Box,
    Lasso,
    Polygon,
    Magnetic,
    Wand,
}

impl Pick {
    pub fn of(tool: &str) -> Option<Pick> {
        Some(match tool {
            "pixel-select" => Pick::Box,
            "pixel-select-lasso" => Pick::Lasso,
            "pixel-select-polygon" => Pick::Polygon,
            "pixel-select-magnetic" => Pick::Magnetic,
            "pixel-select-wand" => Pick::Wand,
            _ => return None,
        })
    }
}

/// The options Select has on a pixel layer (`getSelectSettings`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectOpts {
    pub op: SelectOp,
    /// The wand: how different a colour can be, 0 to 100 percent, and whether only touching pixels count.
    pub tolerance: f64,
    pub contiguous: bool,
}

impl Default for SelectOpts {
    fn default() -> SelectOpts {
        SelectOpts { op: SelectOp::Replace, tolerance: 0.0, contiguous: true }
    }
}

/// What Copy took from a pixel layer: the pixels and the selection they came from, on the grid they came from (`PixelClip`).
#[derive(Clone)]
pub struct PixelClip {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    pub mask: Mask,
    /// Words that were in the selection: they paste as words.
    pub words: Vec<KeptText>,
    /// The selection was only words, not the pixels under them.
    pub only_words: bool,
    /// Page units to an art pixel on the layer they came from, so they paste on a vector layer at the size they were.
    pub pixel_size: f64,
}

/// Pixels lifted off the drawing while they are moved.
pub struct Floating {
    layer_id: String,
    /// The tool that was in hand when they were lifted: changing to another one lets them land.
    tool: String,
    frame: f64,
    width: usize,
    height: usize,
    /// The drawing with the lifted pixels taken out (or as it was, for a copy).
    base: Vec<u8>,
    /// The lifted pixels, where they started.
    src: Vec<u8>,
    /// The selection, where it started.
    mask: Mask,
    /// The words going with the pixels, where they started. For a copy they are new ones.
    words: Vec<KeptText>,
    /// Only words were picked, so the pixels under them stay.
    only_words: bool,
    pub dx: i64,
    pub dy: i64,
    label: String,
    /// A copy always lands, even if it was not moved.
    pasted: bool,
    /// What the canvas shows: the whole drawing as it is with the pixels where they are now.
    session: Rc<RefCell<Session>>,
    /// The selection before this started, for Undo to go back to.
    sel_before: Option<Mask>,
    /// The drawing's pixels when they were lifted, to notice anything else changing it meanwhile.
    from: Option<String>,
}

impl Floating {
    /// The undo label the lifted pixels will land with ("Paste", "Paste picture").
    pub fn label(&self) -> &str {
        &self.label
    }

    pub(super) fn has_words(&self) -> bool {
        !self.words.is_empty()
    }

    /// The selection where the lifted pixels and words are now.
    fn mask_now(&self) -> Mask {
        mask_with_words(shift_mask(&self.mask, self.dx, self.dy), &self.words, self.dx, self.dy)
    }
}

pub(in crate::app::draw) enum Gesture {
    Box { op: SelectOp, start: (f64, f64), cur: (f64, f64), size: f64 },
    /// `mag` is the Magnetic way's trace, whose fastened points are `pts`.
    Lasso { op: SelectOp, pts: Vec<(f64, f64)>, cur: (f64, f64), size: f64, open: bool, mag: Option<Box<MagneticTrace<PixelSource>>> },
    Move { start_cell: (i64, i64), from: (i64, i64), size: f64, lifted: bool, copy: bool },
}

/// What the canvas draws over the page for the selection tools.
pub struct SelectMarks {
    pub edges: Vec<(f64, f64, f64, f64)>,
    pub pixel_size: f64,
    pub marquee: Option<(f64, f64, f64, f64)>,
    pub lasso: Option<LassoMarks>,
}

/// The lasso as it stands: its points, the line from the last one to the pointer while it is left open (one or several points, a magnetic
/// trace's being the stretch along the edge it clings to), and the edge point a magnetic trace holds.
pub struct LassoMarks {
    pub pts: Vec<(f64, f64)>,
    pub rubber: Option<Vec<(f64, f64)>>,
    pub cling: Option<(f64, f64)>,
}

/// The selection before and after each undo step, by the step's id, so Undo and Redo bring the outline back along with the pixels.
#[derive(Default)]
pub struct History {
    marks: std::collections::HashMap<u64, (Option<Mask>, Option<Mask>)>,
    /// The selection as it stood after the last step or selection change.
    committed: Option<Mask>,
    /// Set while lifted pixels land, so their step remembers the selection from before they were lifted.
    landing_before: Option<Option<Mask>>,
    seen: (Option<u64>, Option<u64>),
    newest: u64,
    version: u64,
}

impl Pixel {
    /// The selection changed (not while pixels are lifted: then it is the lift that counts).
    fn changed(&mut self) {
        if self.float.is_none() {
            self.hist.committed = self.sel.clone();
        }
    }

    /// The pointer moved with nothing pressed: a polygon waiting for its next corner follows it.
    pub(in crate::app::draw) fn rubber_to(&mut self, at: (f64, f64), cling: f64, zoom: f64) {
        if let Some(Gesture::Lasso { cur, open: true, mag, pts, .. }) = self.sg.as_mut() {
            *cur = at;
            // The magnetic trace follows the pointer to the edge it is near.
            if let Some(m) = mag {
                m.move_to(at, reach_of(cling, zoom), zoom);
                *pts = m.pts.clone();
            }
        }
    }

    /// Takes the last corner of an open polygon or magnetic trace back (Backspace). At the first one, it lets go of the whole thing. False
    /// when there was no such polygon.
    pub(in crate::app::draw) fn back_open(&mut self, cling: f64, zoom: f64) -> bool {
        let Some(Gesture::Lasso { open: true, pts, cur, mag, .. }) = self.sg.as_mut() else { return false };
        let keep = if let Some(m) = mag {
            let kept = m.back();
            if kept {
                m.move_to(*cur, reach_of(cling, zoom), zoom);
                *pts = m.pts.clone();
            }
            kept
        } else if pts.len() <= 1 {
            false
        } else {
            pts.pop();
            true
        };
        if !keep {
            self.sg = None;
        }
        true
    }

    /// The selection as painting sees it: where the lifted pixels are now, else the one that is set. None when it is not on this grid.
    pub fn selection(&self) -> Option<Mask> {
        if let Some(f) = &self.float {
            return Some(f.mask_now());
        }
        self.sel.clone()
    }

    /// Is anything selected (or lifted)?
    pub fn has_selection(&self) -> bool {
        self.float.is_some() || self.sel.is_some()
    }

    /// The box round the lifted pixels where they are now, in art pixels (x, y, w, h), also when part of it is off the page.
    pub fn float_box(&self) -> Option<(i64, i64, i64, i64)> {
        let f = self.float.as_ref()?;
        let b = mask_bounds(&f.mask)?;
        Some((b.x0 as i64 + f.dx, b.y0 as i64 + f.dy, b.x1 as i64 - b.x0 as i64 + 1, b.y1 as i64 - b.y0 as i64 + 1))
    }

    pub fn is_floating(&self) -> bool {
        self.float.is_some()
    }

    /// Floating pixels that would change the drawing when they land: a paste, or a lift that has moved. Undo takes these back first.
    pub fn float_changed(&self) -> bool {
        self.float.as_ref().is_some_and(|f| f.pasted || f.dx != 0 || f.dy != 0)
    }

    pub(in crate::app::draw) fn float_live(&self) -> Option<Rc<RefCell<Session>>> {
        self.float.as_ref().map(|f| f.session.clone())
    }
}

/// How far (document pixels) the magnetic lasso reaches for an edge, from the cling setting (`clingReach`).
fn reach_of(cling: f64, zoom: f64) -> f64 {
    (3.0 + cling.round().clamp(1.0, 10.0) * 3.0) / zoom
}

fn op_for(e: &ToolPointer, base: SelectOp) -> SelectOp {
    match (e.shift, e.alt) {
        (true, true) => SelectOp::Intersect,
        (true, false) => SelectOp::Add,
        (false, true) => SelectOp::Subtract,
        _ => base,
    }
}

fn cell_of(p: (f64, f64), size: f64) -> (i64, i64) {
    let c = doc_to_pixel(p.0, p.1, size);
    (c.x, c.y)
}

/// The key of the pixels of the drawing on this frame.
fn blob_key(cx: &Cx) -> Option<String> {
    let ui = cx.store.ui();
    active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame).and_then(|d| d.get("pixels")).and_then(|p| p.get("$blob")).and_then(Value::as_str).map(String::from)
}

/// The active pixel layer, with the grid it paints on.
fn grid_of(cx: &Cx) -> Option<(Value, usize, usize)> {
    let (li, problem) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
    if problem.is_some() {
        return None;
    }
    let layer = list(cx.store.doc(), "layers").get(li?)?.clone();
    (s(&layer, "kind") == Some("pixel")).then(|| {
        let (w, h) = pixel_grid(cx.store.doc(), &layer);
        (layer, w, h)
    })
}

/// The drawing on this frame as a whole grid of pixels (clear when there is none).
fn grid_pixels(cx: &Cx, w: usize, h: usize) -> (Vec<u8>, Option<String>) {
    let ui = cx.store.ui();
    match active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("pixel")) {
        Some(d) => (place_on_grid(&super::block_placed(d, &cx.store.blobs), w, h), s(d, "id").map(String::from)),
        None => (vec![0; w * h * 4], None),
    }
}

impl Draw {
    pub(in crate::app::draw) fn psel_down(&mut self, mode: Pick, e: &ToolPointer, cx: &mut Cx) {
        let Some((layer, w, h)) = grid_of(cx) else {
            let (_, problem) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
            return match problem {
                // Locked or hidden: a press on something on another layer goes there instead.
                Some(_) if self.leave_shut_layer(e, cx) => {}
                Some(p) => self.say(p),
                None => self.hints.push("Select works on pixel and vector layers. Pick one in the timeline first.".into()),
            };
        };
        self.live_changed = true;
        if mode == Pick::Box && self.select_double_pixel_text(&layer, e, cx) {
            return;
        }
        if let Some(Gesture::Lasso { open: true, .. }) = &self.px.sg {
            // A polygon waits for its next corner; back on the first one closes it.
            let zoom = cx.zoom;
            let reach = reach_of(self.cling, zoom);
            if let Some(Gesture::Lasso { pts, cur, open, mag, .. }) = self.px.sg.as_mut() {
                *cur = (e.x, e.y);
                let first = pts[0];
                if ((e.x - first.0).powi(2) + (e.y - first.1).powi(2)).sqrt() * zoom < 8.0 && pts.len() >= 3 {
                    return self.psel_finish_lasso(cx);
                }
                if let Some(m) = mag {
                    m.place((e.x, e.y), reach, zoom);
                    *pts = m.pts.clone();
                    return;
                }
                pts.push((e.x, e.y));
                *open = true;
            }
            return;
        }
        self.px.sg = None;
        let size = f_or(&layer, "pixelSize", 1.0).max(1.0);
        let cell = cell_of((e.x, e.y), size);
        let copy = e.alt && !e.shift && cx.choices.current_choice("select.altInside").as_deref() != Some("subtract");
        if let Some(sel) = self.px.selection() {
            if !e.shift && (!e.alt || copy) && (mask_has(&sel, cell.0, cell.1) || self.on_picked_words(&sel, cell, cx)) {
                // Copying pixels that are already lifted puts them down first, then copies them from there.
                if copy && self.px.is_floating() {
                    self.drop_floating(cx);
                }
                let from = self.px.float.as_ref().map(|f| (f.dx, f.dy)).unwrap_or((0, 0));
                self.px.sg = Some(Gesture::Move { start_cell: cell, from, size, lifted: self.px.is_floating(), copy });
                return;
            }
        }
        let op = op_for(e, self.px.select.op);
        if matches!(mode, Pick::Wand | Pick::Box) {
            if let Some(k) = word_at(cx.store, cell) {
                // Words under the pointer are picked whole. With Select they can be dragged off straight away, as a shape can.
                if mode == Pick::Wand || (op == SelectOp::Replace && !e.alt) {
                    self.pick_word(&k, (w, h), op, cx);
                    if mode == Pick::Box && self.px.sel.is_some() {
                        self.px.sg = Some(Gesture::Move { start_cell: cell, from: (0, 0), size, lifted: false, copy: false });
                    }
                    return;
                }
            }
        }
        if mode == Pick::Wand {
            if self.px.is_floating() {
                self.drop_floating(cx);
            }
            let (px, _) = grid_pixels(cx, w, h);
            let m = wand_mask(&px, w, h, cell.0, cell.1, self.px.select.tolerance / 100.0 * 255.0, self.px.select.contiguous);
            self.apply_mask(m, op, cx);
            return;
        }
        if self.px.is_floating() {
            self.drop_floating(cx);
        }
        self.px.sg = Some(match mode {
            Pick::Polygon => Gesture::Lasso { op, pts: vec![(e.x, e.y)], cur: (e.x, e.y), size, open: true, mag: None },
            Pick::Lasso => Gesture::Lasso { op, pts: vec![(e.x, e.y)], cur: (e.x, e.y), size, open: false, mag: None },
            Pick::Magnetic => {
                // The pixels as they are now: the edges to cling to are where their colour changes.
                let (pixels, _) = grid_pixels(cx, w, h);
                let mut m = MagneticTrace::new(PixelSource { edges: fl_pixel::edges::PixelEdges::new(pixels, w, h), size });
                m.begin((e.x, e.y), reach_of(self.cling, cx.zoom));
                Gesture::Lasso { op, pts: m.pts.clone(), cur: (e.x, e.y), size, open: true, mag: Some(Box::new(m)) }
            }
            _ => Gesture::Box { op, start: (e.x, e.y), cur: (e.x, e.y), size },
        });
    }

    pub(in crate::app::draw) fn psel_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.live_changed = true;
        let Some(g) = self.px.sg.as_mut() else { return };
        match g {
            Gesture::Box { cur, .. } => *cur = (e.x, e.y),
            Gesture::Lasso { pts, cur, open, mag, .. } => {
                *cur = (e.x, e.y);
                if let Some(m) = mag {
                    m.move_to((e.x, e.y), reach_of(self.cling, cx.zoom), cx.zoom);
                    *pts = m.pts.clone();
                } else if !*open {
                    let last = *pts.last().expect("a lasso has a first point");
                    if ((e.x - last.0).powi(2) + (e.y - last.1).powi(2)).sqrt() * cx.zoom >= 3.0 {
                        pts.push((e.x, e.y));
                    }
                }
            }
            Gesture::Move { start_cell, from, size, lifted, copy, .. } => {
                let c = cell_of((e.x, e.y), *size);
                let (dx, dy) = (c.0 - start_cell.0, c.1 - start_cell.1);
                let (from, lifted_now, copy) = (*from, *lifted, *copy);
                if !lifted_now {
                    if dx == 0 && dy == 0 {
                        return;
                    }
                    if !self.lift(copy, cx) {
                        self.px.sg = None;
                        return;
                    }
                    if let Some(Gesture::Move { lifted, .. }) = self.px.sg.as_mut() {
                        *lifted = true;
                    }
                }
                // Shift keeps the move straight across or straight up and down.
                let (mut mx, mut my) = (dx, dy);
                if e.shift {
                    if mx.abs() > my.abs() {
                        my = 0;
                    } else {
                        mx = 0;
                    }
                }
                self.move_floating(from.0 + mx, from.1 + my);
            }
        }
    }

    pub(in crate::app::draw) fn psel_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.live_changed = true;
        match self.px.sg.as_ref() {
            Some(Gesture::Move { .. }) => {
                self.psel_move(e, cx);
                self.px.sg = None;
            }
            Some(Gesture::Lasso { open, .. }) => {
                // A polygon is built from clicks, so letting go of one does nothing at all.
                if *open {
                    return;
                }
                if let Some(Gesture::Lasso { pts, .. }) = self.px.sg.as_mut() {
                    pts.push((e.x, e.y));
                }
                self.psel_finish_lasso(cx);
            }
            Some(Gesture::Box { .. }) => {
                let Some(Gesture::Box { op, start, size, .. }) = self.px.sg.take() else { return };
                let Some((_, w, h)) = grid_of(cx) else { return };
                let clicked = ((e.x - start.0).powi(2) + (e.y - start.1).powi(2)).sqrt() * cx.zoom < DRAG_PX;
                if clicked {
                    // A plain click picks what you can see there, on whichever layer (when that option is on).
                    if !e.shift && !e.alt && self.pixel_click_pick(e, op, cx) {
                        return;
                    }
                    // Shift adds the words clicked to the selection, Alt takes them out.
                    if let Some(k) = word_at(cx.store, cell_of((e.x, e.y), size)) {
                        return self.pick_word(&k, (w, h), op, cx);
                    }
                    // A click off the selection lets go of it.
                    if op == SelectOp::Replace {
                        self.set_pixel_selection(None, cx);
                    }
                    return;
                }
                self.selection_stays_here(&[start, (e.x, e.y)], cx);
                let (p, q) = (cell_of(start, size), cell_of((e.x, e.y), size));
                self.apply_mask(rect_mask(w, h, p.0, p.1, q.0, q.1), op, cx);
                self.say_words_whole(cx);
            }
            None => {}
        }
    }

    /// Closes a lasso or polygon and picks what it covers.
    pub(in crate::app::draw) fn psel_finish_lasso(&mut self, cx: &mut Cx) {
        let Some(Gesture::Lasso { op, pts, size, mag, .. }) = self.px.sg.take() else { return };
        let Some((_, w, h)) = grid_of(cx) else { return };
        let pts = match &mag {
            Some(m) => m.outline(),
            None => pts,
        };
        if !self.px.fill_loop {
            self.selection_stays_here(&pts, cx);
        }
        let pts: Vec<(f64, f64)> = pts.iter().map(|p| (p.0 / size, p.1 / size)).collect();
        if std::mem::take(&mut self.px.fill_loop) {
            self.live_changed = true;
            return self.lasso_fill_finish(&pts, cx);
        }
        if pts.len() < 3 {
            if op == SelectOp::Replace {
                self.set_pixel_selection(None, cx);
            }
        } else {
            self.apply_mask(polygon_mask(w, h, &pts), op, cx);
            self.say_words_whole(cx);
        }
        self.live_changed = true;
    }

    /// Enter closes a polygon or lasso left open. True when there was one.
    /// Is a pixel lasso, polygon or magnetic lasso left open, waiting for Enter?
    pub(in crate::app::draw) fn psel_open(&self) -> bool {
        matches!(self.px.sg, Some(Gesture::Lasso { open: true, .. }))
    }

    pub(in crate::app::draw) fn psel_close_open(&mut self, cx: &mut Cx) -> bool {
        if matches!(self.px.sg, Some(Gesture::Lasso { open: true, .. })) {
            self.psel_finish_lasso(cx);
            return true;
        }
        false
    }

    pub(in crate::app::draw) fn psel_cancel(&mut self) {
        self.px.fill_loop = false;
        // A drag that already lifted pixels keeps them lifted where they were before it; anything else is dropped.
        if let Some(Gesture::Move { from, lifted: true, .. }) = self.px.sg.take() {
            self.move_floating(from.0, from.1);
        }
    }

    /// Picks the pixels you can see at the pointer on the active pixel layer: all of them, or just the piece touching the one clicked.
    pub(in crate::app::draw) fn pick_pixels_here(&mut self, e: &ToolPointer, op: SelectOp, whole: bool, cx: &mut Cx) {
        let Some((layer, w, h)) = grid_of(cx) else { return };
        let cell = cell_of((e.x, e.y), f_or(&layer, "pixelSize", 1.0).max(1.0));
        if let Some(k) = word_at(cx.store, cell) {
            return self.pick_word(&k, (w, h), op, cx);
        }
        let (px, _) = grid_pixels(cx, w, h);
        let m = if whole { seen_mask(&px, w, h) } else { piece_mask(&px, w, h, cell.0, cell.1) };
        self.selection_stays_here(&[(e.x, e.y)], cx);
        self.apply_mask(m, op, cx);
    }

    /// Is the pointer on words that are picked (or being moved)? Anywhere in their box counts, not only on a letter.
    fn on_picked_words(&self, sel: &Mask, cell: (i64, i64), cx: &Cx) -> bool {
        match &self.px.float {
            Some(f) => in_words(&f.words, cell, f.dx, f.dy),
            None => in_words(&self.picked_words(cx.store, sel).0, cell, 0, 0),
        }
    }

    fn apply_mask(&mut self, m: Mask, op: SelectOp, cx: &mut Cx) {
        let combined = combine_masks(self.px.selection().as_ref(), m, op);
        self.set_pixel_selection(Some(combined), cx);
    }

    /// Replaces the selection (none or an empty mask = nothing selected). Drops lifted pixels first.
    pub fn set_pixel_selection(&mut self, m: Option<Mask>, cx: &mut Cx) {
        if self.px.is_floating() {
            self.drop_floating(cx);
        }
        self.px.sel = m.filter(|m| !mask_empty(Some(m)));
        self.px.changed();
        self.live_changed = true;
    }

    /// The drawing on this frame as a whole grid, and how wide it is.
    #[cfg(test)]
    pub fn grid_now(&self, store: &fl_doc::store::Store) -> (Vec<u8>, usize) {
        let ui = store.ui();
        let layer = fl_doc::doc::find_layer(store.doc(), ui.active_layer_id.as_deref()).or_else(|| list(store.doc(), "layers").last()).expect("a layer");
        let (w, h) = pixel_grid(store.doc(), layer);
        let d = active_drawing_plain(store.doc(), ui.active_layer_id.as_deref(), ui.frame).expect("a drawing");
        (place_on_grid(&super::block_placed(d, &store.blobs), w, h), w)
    }

    /// Lifts the selected pixels off the drawing so they can be moved. `copy` leaves the originals where they are.
    fn lift(&mut self, copy: bool, cx: &mut Cx) -> bool {
        self.lift_as(copy, if copy { "Copy pixels" } else { "Move pixels" }, cx)
    }

    fn lift_as(&mut self, copy: bool, label: &str, cx: &mut Cx) -> bool {
        if self.px.float.is_some() {
            return true;
        }
        let Some(m) = self.px.sel.clone() else { return false };
        let Some((layer, w, h)) = grid_of(cx) else { return false };
        if m.width != w || m.height != h {
            return false;
        }
        let ui = cx.store.ui().clone();
        let (pixels, drawing) = grid_pixels(cx, w, h);
        let session = self.float_session(cx, &layer, drawing.as_deref(), w, h);
        let (words, part) = self.picked_words(cx.store, &m);
        let only_words = !words.is_empty() && mask_empty(Some(&part));
        let label = if only_words { label.replace("pixels", "text") } else { label.to_string() };
        // Words that move are left off the page and shown with the lifted pixels; a copy leaves them and takes new ones.
        if !copy {
            session.borrow_mut().words_out = words.iter().map(|k| k.id.clone()).collect();
        }
        let words = if copy { fresh(words) } else { words };
        let base = if copy { pixels.clone() } else { clear_pixels(&pixels, &part) };
        let src = extract_pixels(&pixels, &part);
        let from = blob_key(cx);
        let sel_before = self.px.sel.clone();
        self.px.float = Some(Floating { layer_id: s(&layer, "id").unwrap_or("").into(), tool: ui.tool.clone(), frame: ui.frame, width: w, height: h, base, src, mask: m, words, only_words, dx: 0, dy: 0, label, pasted: copy, session, sel_before, from });
        self.show_float();
        true
    }

    fn float_session(&self, cx: &Cx, layer: &Value, drawing: Option<&str>, w: usize, h: usize) -> Rc<RefCell<Session>> {
        let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
        let ui = cx.store.ui();
        let (block, _): (Block, Option<String>) = block_of(active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame), &cx.store.blobs, false);
        let mut sess = Session::new(w, h, ps, Block { pixels: Arc::clone(&block.pixels), ..block });
        sess.replace_mode(drawing.unwrap_or("").to_string());
        Rc::new(RefCell::new(sess))
    }

    /// The canvas shows the drawing with the lifted pixels where they are now.
    fn show_float(&mut self) {
        let Some(f) = &self.px.float else { return };
        let comp = with_words(overlay_pixels(&f.base, &f.src, f.width, f.height, f.dx, f.dy), &f.words, f.width, f.height, f.dx, f.dy);
        let mut sess = f.session.borrow_mut();
        sess.reset();
        for y in 0..f.height {
            for x in 0..f.width {
                let i = (y * f.width + x) * 4;
                let px = [comp[i], comp[i + 1], comp[i + 2], comp[i + 3]];
                if sess.base_at(x, y) != px {
                    sess.put(x, y, px, None);
                }
            }
        }
        self.live_changed = true;
    }

    fn move_floating(&mut self, dx: i64, dy: i64) {
        let Some(f) = self.px.float.as_mut() else { return };
        if f.dx == dx && f.dy == dy {
            return;
        }
        f.dx = dx;
        f.dy = dy;
        self.show_float();
    }

    /// Nudges the selected pixels (lifting them first). Every nudge before they drop is part of one undo step.
    pub fn nudge_pixels(&mut self, dx: i64, dy: i64, cx: &mut Cx) -> bool {
        if self.px.float.is_none() && !self.lift(false, cx) {
            return false;
        }
        let Some(f) = self.px.float.as_ref() else { return false };
        self.move_floating(f.dx + dx, f.dy + dy);
        true
    }

    /// Puts the lifted pixels down where they are, as one undo step. The selection moves with them.
    pub fn drop_floating(&mut self, cx: &mut Cx) {
        let Some(f) = self.px.float.take() else { return };
        let out = overlay_pixels(&f.base, &f.src, f.width, f.height, f.dx, f.dy);
        let moved = f.mask_now();
        if f.only_words {
            self.px.note_letters(moved.clone(), moved.clone());
        }
        self.px.sel = if mask_empty(Some(&moved)) { None } else { Some(moved) };
        self.live_changed = true;
        if f.dx == 0 && f.dy == 0 && !f.pasted {
            self.px.changed();
            return;
        }
        let ui = cx.store.ui();
        if ui.active_layer_id.as_deref() == Some(f.layer_id.as_str()) && ui.frame == f.frame {
            let placed = trim_pixels(out, f.width, f.height, 0, 0);
            self.px.hist.landing_before = Some(f.sel_before.clone());
            let (words, dx, dy) = (f.words, f.dx, f.dy);
            self.commit_block_then(cx, &f.label, placed, false, None, move |o| put_words(o, &[], &words, dx, dy));
            self.psel_follow(cx);
        } else {
            self.hints.push("The moved pixels were let go of, because the frame they were on changed.".into());
        }
        self.px.changed();
    }

    /// Puts lifted pixels back where they came from, without changing anything (Undo on a paste or a move).
    pub fn cancel_floating(&mut self) {
        if let Some(f) = self.px.float.take() {
            self.px.float_open.set(false);
            // A paste that is undone leaves nothing selected; anything else goes back to the selection it came from.
            self.px.sel = if f.pasted && f.label == "Paste" { None } else { Some(f.mask) };
            self.px.changed();
            self.live_changed = true;
        }
    }

    /// Pixels being moved land when the tool, the frame or the layer changes.
    pub(in crate::app::draw) fn psel_watch(&mut self, cx: &mut Cx) {
        let Some(f) = &self.px.float else { return };
        let ui = cx.store.ui();
        // Changing to another tool lets them land; changing to Select itself does not (`watch`).
        let off_tool = ui.tool != f.tool && ui.tool != "pixel-select";
        let gone = ui.active_layer_id.as_deref() != Some(f.layer_id.as_str()) || ui.frame != f.frame || off_tool;
        if gone && !matches!(self.px.sg, Some(Gesture::Move { .. })) {
            self.drop_floating(cx);
        } else if ui.tool != f.tool {
            let tool = ui.tool.clone();
            if let Some(f) = self.px.float.as_mut() {
                f.tool = tool;
            }
        }
    }

    /// The pixel selection's commands on a pixel layer. True when this took the command.
    pub(in crate::app::draw) fn pixel_cmd(&mut self, c: &super::super::clip::ToolCmd, cx: &mut Cx) -> bool {
        use super::super::clip::ToolCmd;
        let Some((layer, w, h)) = grid_of(cx) else { return false };
        match c {
            ToolCmd::SelectAll => self.set_pixel_selection(Some(Mask::full(w, h)), cx),
            ToolCmd::SelectNone => {
                if self.px.is_floating() {
                    self.drop_floating(cx);
                }
                self.set_pixel_selection(None, cx);
            }
            ToolCmd::Nudge { dx, dy } => {
                if self.px.sel.is_some() || self.px.float.is_some() {
                    self.nudge_pixels(*dx as i64, *dy as i64, cx);
                }
            }
            ToolCmd::Flip { horizontal } => return self.flip_pixels(*horizontal, cx),
            ToolCmd::PixelOp(op) => return self.pixel_op(*op, cx),
            ToolCmd::Delete => self.delete_pixels(cx, "Delete pixels"),
            ToolCmd::Invert => self.invert_selection(cx),
            ToolCmd::Copy => {
                self.copy_pixels(cx);
            }
            ToolCmd::Cut => {
                if self.copy_pixels(cx) {
                    self.delete_pixels(cx, "Cut pixels");
                }
            }
            ToolCmd::Paste => {
                // Shapes copied after the pixels paste as pixels.
                use crate::app::draw::paste_in::{decide, PasteUse};
                if decide(self.last_copied, self.clip.has_shapes(), self.px.clip.is_some()) == PasteUse::Shapes {
                    self.paste_shapes_as_pixels(cx);
                } else {
                    self.paste_pixels(cx);
                }
            }
            ToolCmd::Duplicate => {
                self.duplicate_pixels(cx);
            }
            ToolCmd::PutBackPixels => self.cancel_floating(),
            _ => return false,
        }
        let _ = layer;
        true
    }

    /// Invert selection.
    /// Makes a brush from the selected pixels (`makePixelBrush`): a small picture the pixel brush paints with. More than one colour in it asks
    /// once whether it keeps them, then remembers.
    pub fn make_pixel_brush(&mut self, cx: &mut Cx) {
        let (layer, _) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        let kind = layer.and_then(|i| list(cx.store.doc(), "layers").get(i)).and_then(|l| s(l, "kind")).map(String::from);
        match kind.as_deref() {
            None => return self.says.push("Pick a layer with something selected on it first.".into()),
            Some("pixel") => {}
            // On a drawing layer the shapes become a stamp: that is `brush.fromSelection` in `brushes/commands.rs`, which never comes here.
            Some("vector") => return self.says.push("On a drawing layer, Brush from selection turns the shapes you picked into a stamp. Here, select some pixels and make the brush from them.".into()),
            Some(_) => return self.says.push("Brushes can be made from a drawing layer or a pixel layer.".into()),
        }
        let Some(first) = self.pixel_stamp_now(cx, false) else { return };
        let q = self.cmds.clone();
        let opts = fl_doc::choices::AskOpts { matters: Some(first.0.colours.len() > 1), gently: None };
        let _ = cx.choices.with_choice("brush.pixelStampColours", move |v| q.borrow_mut().push(super::super::clip::ToolCmd::Edit(crate::app::edit::cmds::EditCmd::BrushStampKeep(v == "own"))), &opts);
    }

    /// The selected pixels as a brush picture, or None with the plain words for why not.
    fn pixel_stamp_now(&mut self, cx: &mut Cx, keep: bool) -> Option<(fl_dab::stamp::PixelStamp, usize)> {
        let Some((_, w, h)) = grid_of(cx) else {
            self.says.push("Select some pixels first (the Select tool), then make the brush.".into());
            return None;
        };
        let Some(m) = self.px.selection().filter(|m| m.width == w && m.height == h) else {
            self.says.push("Select some pixels first (the Select tool), then make the brush.".into());
            return None;
        };
        let (pixels, _) = grid_pixels(cx, w, h);
        let pixels = with_words(pixels, &words_here(cx.store), w, h, 0, 0);
        match fl_pixel::stamp_from::pixel_stamp_from(&pixels, w, &m, keep) {
            Ok(r) => Some(r),
            Err(fl_pixel::stamp_from::NoStamp::Big) => {
                self.says.push(format!("That selection is too big for a brush. Brushes can be up to {0} by {0} pixels.", fl_dab::stamp::MAX_STAMP));
                None
            }
            Err(fl_pixel::stamp_from::NoStamp::Empty) => {
                self.says.push("Nothing is drawn in that selection, so there is no brush to make. Select some pixels with colour in them.".into());
                None
            }
        }
    }

    /// Hands the pixel brush its new picture (`dabFromPencil`: the usual brush with this picture, as big as the picture, side by side).
    pub fn finish_pixel_brush(&mut self, cx: &mut Cx, keep: bool) {
        let Some((st, _)) = self.pixel_stamp_now(cx, keep) else { return };
        self.brush_made = Some((fl_pixel::stamp_from::stamp_json(&st), st.w.max(st.h)));
        cx.store.set_ui(fl_doc::store::UiPatch { tool: Some("brush".into()), ..Default::default() });
        // The selection was only where the brush came from: left on, it would hold every stamp inside it and the brush would seem to do nothing.
        self.set_pixel_selection(None, cx);
        self.requests.push("tool-options".into());
        self.says.push(if st.keep { "Made a brush from your selection. Click to stamp it; drag to lay copies side by side." } else { "Made a brush from your selection, painting in your colour." }.into());
    }

    /// Keeps the pixel selection under a name (`saveSelection`, the pixel half). One undo step on the document, since the list is saved.
    pub fn save_pixel_selection(&mut self, cx: &mut Cx, name: &str) {
        let list = crate::app::edit::saved::saved_list(cx.store.doc());
        if list.len() >= crate::app::edit::saved::MAX_SAVED {
            return self.says.push(format!("A document keeps up to {} saved selections. Delete one you don't need first.", crate::app::edit::saved::MAX_SAVED));
        }
        let Some(m) = self.px.selection() else {
            return self.says.push("Select something first (pixels with the Select tool, or shapes on a vector layer), then save it.".into());
        };
        let taken: Vec<String> = list.iter().filter_map(|e| s(e, "name").map(String::from)).collect();
        let nm = crate::app::edit::saved::free_name(&taken, if name.trim().is_empty() { "" } else { name });
        let entry = fl_pixel::saved::save_pixels(&fl_doc::doc::uid("sel"), &nm, &m);
        crate::app::edit::saved::push_saved(cx.store, entry);
        self.says.push(format!("Saved the selection as \"{nm}\"."));
    }

    /// Brings a saved pixel selection back, instead of, added to or taken from the one there now (`loadSelection`, the pixel half).
    pub fn load_pixel_selection(&mut self, cx: &mut Cx, id: &str, how: crate::app::edit::saved::How) {
        use crate::app::edit::saved::How;
        let Some(saved) = crate::app::edit::saved::saved_list(cx.store.doc()).into_iter().find(|e| s(e, "id") == Some(id)) else {
            return self.says.push("That selection is not in this document any more.".into());
        };
        let Some((_, w, h)) = grid_of(cx) else {
            return self.says.push("Pick a pixel layer first: this selection is made of pixels.".into());
        };
        let Some(m) = fl_pixel::saved::mask_of(&saved) else {
            return self.says.push("That saved selection could not be read.".into());
        };
        let fitted = resize_mask(&m, w, h);
        if self.px.is_floating() {
            self.drop_floating(cx);
        }
        let op = match how {
            How::Replace => SelectOp::Replace,
            How::Add => SelectOp::Add,
            How::Subtract => SelectOp::Subtract,
        };
        let next = combine_masks(self.px.sel.as_ref(), fitted, op);
        if mask_count(&next) == 0 {
            self.set_pixel_selection(None, cx);
            return self.says.push("Nothing is left selected.".into());
        }
        self.set_pixel_selection(Some(next), cx);
        if (m.width, m.height) != (w, h) {
            self.says.push(format!("It was saved on a {} x {} drawing and this one is {w} x {h}, so it sits at the top left.", m.width, m.height));
        }
    }

    pub fn invert_selection(&mut self, cx: &mut Cx) {
        let Some((_, w, h)) = grid_of(cx) else { return };
        if self.px.is_floating() {
            self.drop_floating(cx);
        }
        let m = self.px.selection().unwrap_or_else(|| Mask::empty(w, h));
        self.set_pixel_selection(Some(invert_mask(&m)), cx);
    }

    /// Flip left-right or up-down: the selected pixels around the middle of the selection, else the whole drawing around what is drawn.
    pub fn flip_pixels(&mut self, horizontal: bool, cx: &mut Cx) -> bool {
        if let Some(why) = self.words_in_the_way(cx.store) {
            self.says.push(why.into());
            return true;
        }
        if self.px.is_floating() {
            self.drop_floating(cx);
        }
        let Some((_, w, h)) = grid_of(cx) else { return false };
        let ui = cx.store.ui().clone();
        let Some(d) = active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("pixel")).cloned() else {
            self.hints.push("There is nothing drawn on this frame yet.".into());
            return true;
        };
        let pixels = place_on_grid(&super::block_placed(&d, &cx.store.blobs), w, h);
        let sel = self.px.selection().filter(|m| m.width == w && m.height == h);
        let (out, mask) = match &sel {
            Some(m) => match flip_in_selection(&pixels, m, horizontal) {
                Some((p, m)) => (p, Some(m)),
                None => return true,
            },
            None => (if horizontal { flip_h(&pixels, w, h, Around::Content) } else { flip_v(&pixels, w, h, Around::Content) }, None),
        };
        let placed = trim_pixels(out, w, h, 0, 0);
        self.commit_block(cx, if horizontal { "Flip left to right" } else { "Flip upside down" }, placed, false, None);
        self.psel_follow(cx);
        if let Some(m) = mask {
            self.px.sel = Some(m);
        }
        true
    }

    /// Turns the drawing (or just the selected pixels) by a quarter or any angle, or outlines it (`editPixels` in `src/pixel/commands.ts`).
    pub fn pixel_op(&mut self, op: super::super::clip::PixelOp, cx: &mut Cx) -> bool {
        use fl_pixel::tone;
        use super::super::clip::PixelOp;
        use fl_pixel::transform::{apply_in_selection, outline, rotate_quarter, rotate_smooth, Around, OutlineWhere, SelectionKind};
        if self.px.is_floating() {
            self.drop_floating(cx);
        }
        let Some((layer, w, h)) = grid_of(cx) else { return false };
        let ui = cx.store.ui().clone();
        let Some(d) = active_drawing_plain(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("pixel")).cloned() else {
            self.hints.push("There is nothing drawn on this frame yet.".into());
            return true;
        };
        let pixels = place_on_grid(&super::block_placed(&d, &cx.store.blobs), w, h);
        let around = |b: Option<fl_pixel::mask::Box4>| b.map_or(Around::Content, Around::Box);
        let (label, kind): (String, SelectionKind) = match op {
            PixelOp::Quarter(1) => ("Turn right".into(), SelectionKind::Transform),
            PixelOp::Quarter(3) => ("Turn left".into(), SelectionKind::Transform),
            PixelOp::Quarter(_) => ("Turn round".into(), SelectionKind::Transform),
            PixelOp::Angle(a) => (format!("Turn {}°", if a.fract() == 0.0 { format!("{}", a as i64) } else { format!("{a}") }), SelectionKind::Transform),
            PixelOp::Outline { inside } => (if inside { "Add inside outline" } else { "Add outline" }.into(), SelectionKind::Outline),
            PixelOp::Tone => {
                let (levels, curves) = PENDING_TONE.with(|t| t.borrow().as_ref().map(tone::what_changed)).unwrap_or((true, false));
                (if levels && curves { "Levels and curves" } else if curves { "Curves" } else { "Levels" }.into(), SelectionKind::Clip)
            }
            PixelOp::AutoLevels => ("Auto levels".into(), SelectionKind::Clip),
        };
        if matches!(kind, SelectionKind::Transform) {
            if let Some(why) = self.words_in_the_way(cx.store) {
                self.says.push(why.into());
                return true;
            }
        }
        // Levels and Curves: the tables, and for Auto levels the tables the picture's own histogram asks for.
        let sel_now = self.px.selection().filter(|m| m.width == w && m.height == h);
        let luts = match op {
            PixelOp::Tone => PENDING_TONE.with(|t| t.borrow_mut().take()).map(|t| tone::tone_luts(&t)),
            PixelOp::AutoLevels => {
                let hist = tone::histograms(&pixels, sel_now.as_ref().map(|m| m.bits.as_slice()));
                match tone::auto_points(&hist[0], tone::AUTO_CLIP) {
                    Some((b, wt)) => {
                        let mut t = tone::neutral_tone();
                        t.levels[0] = tone::clean_levels(b, wt, 1.0);
                        Some(tone::tone_luts(&t))
                    }
                    None => {
                        self.hints.push("There is nothing to stretch here: the picture has one tone, or nothing painted.".into());
                        return true;
                    }
                }
            }
            _ => None,
        };
        let palette_lock = fl_doc::jv::has(&layer, "paletteLock").then(|| crate::app::palette::ops::doc_palette(cx.store.doc()));
        let colour = match op {
            PixelOp::Outline { .. } => {
                let Some(c) = parse_hex(&ui.color) else { return true };
                let locked = fl_doc::jv::has(&layer, "paletteLock");
                let p = crate::app::palette::ops::doc_palette(cx.store.doc());
                Some(if locked && !p.colors.is_empty() {
                    let r = fl_pixel::palette::reduce_to_palette(&[c[0], c[1], c[2], 255], &fl_pixel::palette::palette_rgb(&p.colors), None).0;
                    [r[0], r[1], r[2], 255]
                } else {
                    c
                })
            }
            _ => None,
        };
        let nothing = std::cell::Cell::new(false);
        let run = |px: &[u8], b: Option<fl_pixel::mask::Box4>| -> Option<Vec<u8>> {
            Some(match op {
                PixelOp::Quarter(n) => rotate_quarter(px, w, h, n, around(b)),
                PixelOp::Angle(a) => rotate_smooth(px, w, h, a, around(b)),
                PixelOp::Tone | PixelOp::AutoLevels => {
                    let out = tone::apply_luts(px, luts.as_ref()?);
                    match &palette_lock {
                        Some(p) if !p.colors.is_empty() => fl_pixel::palette::reduce_to_palette(&out, &fl_pixel::palette::palette_rgb(&p.colors), Some(&fl_pixel::palette::palette_alpha(&p.colors))).0,
                        _ => out,
                    }
                }
                PixelOp::Outline { inside } => {
                    let (out, changed) = outline(px, w, h, colour?, if inside { OutlineWhere::Inside } else { OutlineWhere::Outside }, false);
                    if changed == 0 {
                        nothing.set(true);
                        return None;
                    }
                    out
                }
            })
        };
        let sel = self.px.selection().filter(|m| m.width == w && m.height == h);
        let (out, mask) = match &sel {
            Some(m) => match apply_in_selection(&pixels, m, kind, &run) {
                Some(a) => (a.pixels, Some(a.mask)),
                None => {
                    if nothing.get() {
                        self.hints.push("Nothing to outline here. Draw something first, or it already has that outline.".into());
                    }
                    return true;
                }
            },
            None => match run(&pixels, None) {
                Some(p) => (p, None),
                None => {
                    if nothing.get() {
                        self.hints.push("Nothing to outline here. Draw something first, or it already has that outline.".into());
                    }
                    return true;
                }
            },
        };
        let placed = trim_pixels(out, w, h, 0, 0);
        self.commit_block(cx, &label, placed, false, None);
        self.psel_follow(cx);
        if let Some(m) = mask {
            self.px.sel = Some(m);
        }
        true
    }

    /// Grow, shrink or feather the pixel selection (`applyEdge`). True when the active layer is a pixel layer, whether or not something was selected.
    pub fn pixel_edge(&mut self, cx: &mut Cx, way: crate::app::edit::cmds::EdgeWay, n: f64) -> bool {
        use crate::app::edit::cmds::EdgeWay;
        if grid_of(cx).is_none() {
            return false;
        }
        if self.px.is_floating() {
            self.drop_floating(cx);
        }
        let Some(m) = self.px.sel.clone() else {
            self.says.push("Select some pixels first, then grow, shrink or feather the selection.".into());
            return true;
        };
        let out = match way {
            EdgeWay::Grow => grow_mask(&m, n),
            EdgeWay::Shrink => grow_mask(&m, -n),
            EdgeWay::Feather => feather_mask(&m, n),
        };
        if way == EdgeWay::Shrink && mask_count(&out) == 0 {
            self.says.push(format!("Shrinking by {} px would take the whole selection away. Try a smaller number.", n));
            return true;
        }
        let count = mask_count(&out);
        self.set_pixel_selection(Some(out), cx);
        self.says.push(match way {
            EdgeWay::Grow => format!("Grew the selection by {n} px. It now holds {count} pixel{}.", if count == 1 { "" } else { "s" }),
            EdgeWay::Shrink => format!("Shrank the selection by {n} px. It now holds {count} pixel{}.", if count == 1 { "" } else { "s" }),
            EdgeWay::Feather => format!("Feathered the edge by {n} px. Paint, fill, delete and copy now fade out along it."),
        });
        true
    }

    /// What the Turn by any angle card needs: the picture on this frame and the pixel selection. None off a pixel layer.
    pub fn rotate_source(&self, cx: &Cx) -> Option<crate::app::edit::rotate_card::RotateSource> {
        let (_, w, h) = grid_of(cx)?;
        let mask = self.px.selection().filter(|m| m.width == w && m.height == h);
        Some(crate::app::edit::rotate_card::RotateSource { width: w, height: h, base: grid_pixels(cx, w, h).0, mask })
    }

    /// What the Grow, shrink and feather card needs for its live look: the pixel selection and the picture under it. None on shapes.
    pub fn edge_source(&self, cx: &Cx) -> Option<crate::app::edit::edge_card::EdgeSource> {
        let (_, w, h) = grid_of(cx)?;
        let mask = self.px.sel.clone()?;
        Some(crate::app::edit::edge_card::EdgeSource { width: w, height: h, base: grid_pixels(cx, w, h).0, mask })
    }

    /// Copies the selected pixels (or the lifted ones, where they are now). False when nothing is selected.
    pub fn copy_pixels(&mut self, cx: &mut Cx) -> bool {
        if let Some(f) = &self.px.float {
            let empty = vec![0u8; f.src.len()];
            let pixels = overlay_pixels(&empty, &f.src, f.width, f.height, f.dx, f.dy);
            let size = grid_of(cx).map_or(1.0, |(l, ..)| f_or(&l, "pixelSize", 1.0));
            self.copied = crate::app::draw::copy_out::pixels_picture(pixels.clone(), f.width, f.height, size);
            self.px.clip = Some(PixelClip { width: f.width, height: f.height, pixels, mask: f.mask_now(), words: f.words.iter().map(|k| KeptText { x: k.x + f.dx, y: k.y + f.dy, ..k.clone() }).collect(), only_words: f.only_words, pixel_size: size });
            self.px.clip_set = true;
            self.last_copied = Some(crate::app::draw::paste_in::Copied::Pixels);
            return true;
        }
        let Some((layer, w, h)) = grid_of(cx) else { return false };
        let Some(m) = self.px.sel.clone().filter(|m| m.width == w && m.height == h) else { return false };
        let (grid, drawing) = grid_pixels(cx, w, h);
        // The picture for other apps has the letters of any words in it, as they show.
        self.copied = crate::app::draw::copy_out::pixels_picture(extract_pixels(&grid, &m), w, h, f_or(&layer, "pixelSize", 1.0));
        let (words, part) = self.picked_words(cx.store, &m);
        let only_words = !words.is_empty() && mask_empty(Some(&part));
        let pixels = if drawing.is_some() { extract_pixels(&grid, &part) } else { vec![0; w * h * 4] };
        self.px.clip = Some(PixelClip { width: w, height: h, pixels, mask: m, words, only_words, pixel_size: f_or(&layer, "pixelSize", 1.0) });
        self.px.clip_set = true;
        self.last_copied = Some(crate::app::draw::paste_in::Copied::Pixels);
        true
    }

    /// Pastes the copied pixels in the same place, lifted, so they can be dragged into position.
    pub fn paste_pixels(&mut self, cx: &mut Cx) -> bool {
        let Some(c) = self.px.clip.clone() else { return false };
        let Some((_, w, h)) = grid_of(cx) else { return false };
        // Another layer with a different pixel size: same art pixels, kept at the top left.
        let pixels = resize_pixels(&c.pixels, c.width, c.height, w, h);
        let mask = resize_mask(&c.mask, w, h);
        if mask_empty(Some(&mask)) {
            self.hints.push("What you copied would land off the edge of this layer.".into());
            return false;
        }
        if !cx.store.ui().tool.starts_with("pixel-select") {
            cx.store.set_ui(fl_doc::store::UiPatch { tool: Some("pixel-select".into()), ..Default::default() });
        }
        if !self.float_pixels(pixels, mask, "Paste", cx) {
            return false;
        }
        if let Some(f) = self.px.float.as_mut().filter(|_| !c.words.is_empty()) {
            f.words = fresh(c.words);
            f.only_words = c.only_words;
            self.show_float();
        }
        true
    }

    /// Puts pixels down as floating, ready to move: a paste (`floatPixels`). `src` and `mask` are the size of the active layer's grid.
    pub fn float_pixels(&mut self, src: Vec<u8>, mask: Mask, label: &str, cx: &mut Cx) -> bool {
        if self.px.float.is_some() {
            self.drop_floating(cx);
        }
        let Some((layer, w, h)) = grid_of(cx) else { return false };
        if mask.width != w || mask.height != h {
            return false;
        }
        let ui = cx.store.ui().clone();
        let (base, drawing) = grid_pixels(cx, w, h);
        let session = self.float_session(cx, &layer, drawing.as_deref(), w, h);
        let from = blob_key(cx);
        let sel_before = self.px.sel.clone();
        self.px.float = Some(Floating { layer_id: s(&layer, "id").unwrap_or("").into(), tool: ui.tool.clone(), frame: ui.frame, width: w, height: h, base, src, mask: mask.clone(), words: Vec::new(), only_words: false, dx: 0, dy: 0, label: label.into(), pasted: true, session, sel_before, from });
        self.px.sel = Some(mask);
        self.show_float();
        self.px.changed();
        true
    }

    /// Duplicate (Ctrl+D): a copy of the selected pixels, lifted and set one pixel down and right, ready to drag. The originals stay.
    pub fn duplicate_pixels(&mut self, cx: &mut Cx) -> bool {
        if self.px.float.is_some() {
            self.drop_floating(cx);
        }
        if !self.lift_as(true, "Duplicate pixels", cx) {
            return false;
        }
        self.move_floating(1, 1);
        true
    }

    /// Delete on a selection: clears the selected pixels.
    fn delete_pixels(&mut self, cx: &mut Cx, label: &str) {
        if let Some(f) = self.px.float.take() {
            // Throws the lifted pixels away, keeping the hole they left.
            self.px.sel = Some(f.mask_now()).filter(|m| !f.only_words && !mask_empty(Some(m)));
            self.px.changed();
            self.px.hist.landing_before = Some(f.sel_before.clone());
            self.live_changed = true;
            let placed = trim_pixels(f.base, f.width, f.height, 0, 0);
            let off: Vec<String> = f.words.into_iter().map(|k| k.id).collect();
            self.commit_block_then(cx, label, placed, false, None, move |o| put_words(o, &off, &[], 0, 0));
            self.psel_follow(cx);
            return;
        }
        let Some((_, w, h)) = grid_of(cx) else { return };
        let Some(m) = self.px.sel.clone().filter(|m| m.width == w && m.height == h) else { return };
        let (pixels, _) = grid_pixels(cx, w, h);
        let (words, part) = self.picked_words(cx.store, &m);
        let out = clear_pixels(&pixels, &part);
        if out == pixels && words.is_empty() {
            return;
        }
        // Nothing is left to show a selection round once words go.
        let only_words = !words.is_empty() && mask_empty(Some(&part));
        if only_words {
            self.px.sel = None;
        }
        let label = if only_words { label.replace("pixels", "text") } else { label.to_string() };
        let placed = trim_pixels(out, w, h, 0, 0);
        let off: Vec<String> = words.into_iter().map(|k| k.id).collect();
        self.commit_block_then(cx, &label, placed, false, None, move |o| put_words(o, &off, &[], 0, 0));
        self.psel_follow(cx);
    }

    /// What the canvas draws for the selection tools: the outline of the selection, the box or the lasso being made.
    pub fn select_marks(&self, store: &fl_doc::store::Store) -> Option<SelectMarks> {
        let layer = fl_doc::doc::find_layer(store.doc(), store.ui().active_layer_id.as_deref()).or_else(|| list(store.doc(), "layers").last())?;
        if s(layer, "kind") != Some("pixel") {
            return None;
        }
        let ps = f_or(layer, "pixelSize", 1.0).max(1.0);
        let (w, h) = pixel_grid(store.doc(), layer);
        let edges = self.xf_shown_mask().or_else(|| self.px.selection()).filter(|m| m.width == w && m.height == h).map(|m| mask_edges(&m)).unwrap_or_default();
        let (mut marquee, mut lasso) = (None, None);
        match &self.px.sg {
            Some(Gesture::Box { start, cur, size, .. }) => {
                let (p, q) = (cell_of(*start, *size), cell_of(*cur, *size));
                let (x, y) = (p.0.min(q.0) as f64 * size, p.1.min(q.1) as f64 * size);
                marquee = Some((x, y, (p.0.max(q.0) - p.0.min(q.0) + 1) as f64 * size, (p.1.max(q.1) - p.1.min(q.1) + 1) as f64 * size));
            }
            Some(Gesture::Lasso { pts, cur, open, mag, .. }) => {
                let rubber = match (mag, open) {
                    (_, false) => None,
                    (Some(m), true) if m.target.is_some() => Some(m.tail.clone()),
                    (_, true) => Some(vec![*cur]),
                };
                lasso = Some(LassoMarks { pts: pts.clone(), rubber, cling: mag.as_ref().and_then(|m| m.target) });
            }
            _ => {}
        }
        (!edges.is_empty() || marquee.is_some() || lasso.is_some()).then_some(SelectMarks { edges, pixel_size: ps, marquee, lasso })
    }
}

impl Draw {
    /// Called every frame: notes the selection for new undo steps, puts it back on Undo and Redo, and lets go of lifted pixels when the drawing
    /// changed under them (`followHistory` and `watch`).
    pub(in crate::app::draw) fn psel_follow(&mut self, cx: &mut Cx) {
        let (done, undone) = cx.store.history_list();
        let now = (done.last().map(|e| e.id), undone.first().map(|e| e.id));
        let was = std::mem::replace(&mut self.px.hist.seen, now);
        let changed = std::mem::replace(&mut self.px.hist.version, cx.store.version) != cx.store.version;
        if !changed {
            return;
        }
        let h = &mut self.px.hist;
        let sel = self.px.sel.clone();
        if let Some(u) = now.0.filter(|u| *u > h.newest) {
            h.newest = u;
            let before = h.landing_before.take().unwrap_or_else(|| h.committed.clone());
            h.marks.insert(u, (before, sel.clone()));
            if h.marks.len() > 400 {
                if let Some(k) = h.marks.keys().min().copied() {
                    h.marks.remove(&k);
                }
            }
            h.committed = sel;
            return;
        }
        if now.0.is_some() && now.0 == was.0 && now.1.is_none() {
            // More of the same step (a drag that keeps going).
            if let Some(m) = now.0.and_then(|u| h.marks.get_mut(&u)) {
                m.1 = sel;
            }
            return;
        }
        let to: Option<Option<Mask>> = if now.1.is_some() && now.1 == was.0 && now.1 != was.1 {
            now.1.and_then(|r| h.marks.get(&r)).map(|m| m.0.clone())
        } else if now.0.is_some() && now.0 == was.1 && now.0 != was.0 {
            now.0.and_then(|u| h.marks.get(&u)).map(|m| m.1.clone())
        } else {
            None
        };
        if let Some(to) = to {
            if self.px.float.is_none() && to != self.px.sel {
                self.px.sel = to;
                self.px.changed();
                self.live_changed = true;
            }
        }
        // Something else changed the drawing underneath the lifted pixels: let go and put them back.
        if let Some(f) = &self.px.float {
            if blob_key(cx) != f.from {
                self.cancel_floating();
            }
        }
    }
}
