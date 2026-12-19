//! The timeline (phase 4b): the panel under the canvas. The pure parts are ported from `src/timeline` and held to goldens
//! written by today's TypeScript (`test/native/timeline.gen.test.ts`); the widget draws them with the shell's theme and icons.
//!
//! `TimelinePanel::ui` is a plain widget: it takes the `egui::Ui` it is to fill, the store and an [`Env`] (the theme, the icons
//! and a place to put the commands it wants run). Frames and playing go through the store's `ui` fields, so the canvas and the
//! timeline always agree. What it shows of the document is worked out once per change to the document (`Store::doc_version`),
//! and only the rows and frames in view are drawn, so scrubbing a long drawing with many layers stays cheap.
//!
//! Reading only, for now: pick a frame or a layer, scroll and zoom, fold the header, open a layer's property rows, see keys,
//! tweens, holds and the play range. Editing (moving keys, stretching holds, layer changes) comes with phase 5.

pub mod a11y;
pub mod clip_layout;
pub mod clip_panel;
pub mod edit;
pub mod fit_height;
pub mod geometry;
pub mod drag;
pub mod grid;
pub mod grid_edit;
pub mod header;
pub mod header_fold;
pub mod grid_menus;
pub mod hit;
pub mod layer_extras;
pub mod layer_marks;
pub mod layer_menu;
pub mod layer_parts;
pub mod layer_ui;
pub mod layers;
pub mod layout;
pub mod matters;
pub mod name_box;
pub mod offer_ui;
pub mod piece_row;
pub mod range;
pub mod rows;
pub mod shared;
pub mod slots;
pub mod state;
pub mod style;
pub mod tracks;
pub mod tween_offer;
pub mod walk;

#[cfg(test)]
mod grid_tests;
#[cfg(test)]
mod header_widths;
#[cfg(test)]
mod layer_tests;
#[cfg(test)]
mod perf_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) mod testutil;

use crate::app::canvas::playback;
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::pointer::{self, Pointer, PointerExt};
use crate::app::shell::popup;
use crate::app::shell::tip::TipExt;
use fl_doc::jv::{f, list, s, s_or_empty};
use fl_doc::store::{Store, UiPatch};
use grid::GridCtx;
use header::{HeaderOut, HeaderState};
use layout::{build_layout, row_at_y, row_of_layer_in, row_window, Layout, RowKind, Style};
use rows::timeline_rows;
use serde_json::Value;
use state::{TlState, MAX_CW, MIN_CW};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use style::*;

pub use style::Env;

use egui::{pos2, vec2, Align2, Rect, Sense, Stroke, Ui};

/// What a command asked of the timeline (commands run between frames, so they leave a note and the panel does it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    ZoomFit,
    ToggleProps,
    ToggleClean,
}

/// What the commands and the panel both see.
#[derive(Default)]
pub struct Shared {
    queue: RefCell<Vec<Act>>,
    clean: Cell<bool>,
    can_props: Cell<bool>,
}

/// What was worked out from the document, kept until the document changes.
struct Cache {
    key: (u64, u64, bool, BTreeSet<String>, BTreeSet<String>),
    layout: Layout,
    shared: BTreeMap<String, shared::DrawingUse>,
    content_end: f64,
    /// Each layer's property rows, kept so a change to one layer only works that layer out again.
    tracks: Vec<Vec<tracks::Track>>,
    layer_ids: Vec<String>,
    doc_version: u64,
    loads: u64,
}

/// What one change to the document touched, read off its patches: the layers whose property rows have to be worked out again,
/// and whether the drawings shown in more than one place can have changed. None when the change is too wide to tell (a layer
/// added, moved or removed, a symbol, a folder...): then everything is worked out again.
fn touched(doc: &Value, patches: &[fl_format::patch::Patch]) -> Option<(Vec<usize>, bool)> {
    let layers = list(doc, "layers");
    let mut dirty: Vec<usize> = Vec::new();
    let mut shared = false;
    for p in patches {
        let first = match p.path.first()? {
            fl_format::patch::Seg::Key(k) => k.as_str(),
            _ => return None,
        };
        match first {
            "layers" => {
                let i = p.path.get(1)?.index()?;
                if p.path.len() < 3 || i >= layers.len() {
                    return None;
                }
                if p.path[2].is_key("cels") {
                    shared = true;
                }
                if !dirty.contains(&i) {
                    dirty.push(i);
                }
            }
            "drawings" => {
                let id = p.path.get(1)?.as_key();
                for (i, l) in layers.iter().enumerate() {
                    if !dirty.contains(&i) && list(l, "cels").iter().any(|c| s(c, "drawingId") == Some(id.as_str())) {
                        dirty.push(i);
                    }
                }
            }
            "length" | "fps" | "markers" | "clips" | "inOut" | "name" | "swatches" | "background" => {}
            _ => return None,
        }
    }
    Some((dirty, shared))
}

#[derive(Clone, Debug)]
enum Drag {
    Scrub,
    Pan { from: egui::Pos2, scroll: (f32, f32) },
    /// An edit of the frames area (`grid_edit.rs` has what it is).
    Edit,
    ScrollX { grab: f32 },
    ScrollY { grab: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pop {
    None,
    Onion(egui::Pos2),
    Hold(egui::Pos2),
    More(egui::Pos2),
}

/// How long drawing the panel took, for the performance check.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub last_ms: f64,
    pub worst_ms: f64,
    pub frames: u64,
    pub rebuilds: u64,
    /// The longest the document-wide work took (rows, layout and property rows for every layer), which happens on a change to the
    /// document and never while scrubbing.
    pub rebuild_ms: f64,
    /// How many layers had their property rows worked out, all told: a change that touched one layer adds one, not every layer.
    pub layers_worked: u64,
}

pub struct TimelinePanel {
    pub tl: TlState,
    /// The pointer is over the timeline (so Copy, Cut and Paste mean the keys).
    pub frames_hot: bool,
    /// The clean look (plain blocks, no property rows) instead of the detailed one.
    pub clean: bool,
    scroll: (f32, f32),
    cache: Option<Cache>,
    header: HeaderState,
    drag: Option<Drag>,
    pop: Pop,
    shared: Rc<Shared>,
    grid_w: f32,
    last_frame: f64,
    space_held: bool,
    pub stats: Stats,
    /// How many px of layers are below the fold (what "Fit layers" grows the zone by).
    pub hidden_h: f64,
    /// What editing needs besides the document (see `edit`). None in the tests that only look.
    pub hub: Option<Rc<edit::Hub>>,
    /// The layer column's own state (menus, drags, name boxes).
    side: layer_ui::SideState,
    /// The look as the settings last had it, so a change from either side (the panel's button or Preferences) is told from the other.
    pub clean_synced: bool,
    /// What the frames area is editing with the pointer, and its menu and name box.
    pub ge: grid_edit::GridEdit,
    /// The sound rows pinned under the layers (`app/sound/rows.rs`); None until the sound part is plugged in.
    pub sounds: Option<Rc<RefCell<crate::app::sound::rows::Rows>>>,
}

impl Default for TimelinePanel {
    fn default() -> TimelinePanel {
        TimelinePanel::new()
    }
}

impl TimelinePanel {
    /// Is a drag along the ruler or the frames under way (the quick scrub setting leaves the extras out meanwhile)?
    pub fn scrubbing(&self) -> bool {
        matches!(self.drag, Some(Drag::Scrub))
    }

    pub fn new() -> TimelinePanel {
        TimelinePanel { sounds: None, ge: Default::default(), frames_hot: false, tl: TlState::default(), clean: false, scroll: (0.0, 0.0), cache: None, header: HeaderState::default(), drag: None, pop: Pop::None, shared: Rc::new(Shared::default()), grid_w: 800.0, last_frame: -1.0, space_held: false, stats: Stats::default(), hidden_h: 0.0, hub: None, side: Default::default(), clean_synced: false }
    }

    /// Hands the timeline's commands (the ones that only move the view) to the shell's table. The handlers leave a note for the
    /// panel, which does it on its next frame.
    pub fn register(&self, commands: &mut CommandTable) {
        let sh = self.shared.clone();
        let push = |act: Act, sh: &Rc<Shared>| {
            let sh = sh.clone();
            move || sh.queue.borrow_mut().push(act)
        };
        commands.register("timeline.zoomFit", Handler::new(push(Act::ZoomFit, &sh)));
        let (a, b) = (sh.clone(), sh.clone());
        commands.register("view.cleanTimeline", Handler::new(push(Act::ToggleClean, &sh)).checked(move || a.clean.get()));
        commands.register("timeline.toggleProperties", Handler::new(push(Act::ToggleProps, &sh)).enabled(move || b.can_props.get()));
    }

    /// Hands the panel what editing needs (the remembered answers, the toasts, what was copied).
    pub fn set_hub(&mut self, hub: Rc<edit::Hub>) {
        self.hub = Some(hub);
    }

    /// Does what an edit asked of the panel's own state: pick or let go of keys, open a name box, pick a clip.
    pub fn apply_wants(&mut self) {
        let Some(hub) = self.hub.clone() else { return };
        let w = std::mem::take(&mut *hub.wants.borrow_mut());
        if w.clear_keys {
            self.tl.clear_keys();
        }
        if let Some((refs, add)) = w.pick {
            self.tl.pick_keys(refs, add);
        }
        if let Some(e) = w.edit {
            self.tl.editing = Some(e);
        }
        if let Some(c) = w.clip {
            self.tl.clip_id = c;
        }
    }

    pub fn style(&self) -> Style {
        if self.clean { Style::Clean } else { Style::Detailed }
    }

    /// Runs what the commands asked for.
    fn take_acts(&mut self, store: &Store) {
        let acts: Vec<Act> = std::mem::take(&mut *self.shared.queue.borrow_mut());
        for a in acts {
            match a {
                Act::ZoomFit => self.zoom_fit(f(store.doc(), "length")),
                Act::ToggleClean => self.clean = !self.clean,
                Act::ToggleProps => {
                    if let Some(id) = store.ui().active_layer_id.clone().or_else(|| list(store.doc(), "layers").last().and_then(|l| s(l, "id")).map(str::to_string)) {
                        self.tl.toggle_open(&id, None);
                    }
                }
            }
        }
        self.shared.clean.set(self.clean);
    }

    /// Zooms the timeline so every frame of the animation fits across it.
    pub fn zoom_fit(&mut self, length: f64) {
        self.tl.set_cw((self.grid_w as f64 - 16.0) / (length + 1.0));
        self.scroll.0 = 0.0;
    }

    /// Keeps what is worked out from the document until the document changes.
    fn refresh(&mut self, store: &Store) {
        let key = (store.doc_version, store.loads, self.clean, self.tl.open.clone(), self.tl.shut.clone());
        if self.cache.as_ref().is_some_and(|c| c.key == key) {
            return;
        }
        let t0 = std::time::Instant::now();
        let doc = store.doc();
        let rows = timeline_rows(doc, &self.tl.shut);
        let layers = list(doc, "layers");
        let style = self.style();
        let layer_ids: Vec<String> = layers.iter().map(|l| s_or_empty(l, "id").to_string()).collect();
        // One change to the document, with the layers the same ones as before: only what it touched is worked out again.
        let prev = self.cache.take();
        let reuse = prev.as_ref().filter(|c| c.loads == store.loads && c.doc_version + 1 == store.doc_version && c.layer_ids == layer_ids).and_then(|c| touched(doc, store.last_patches()).map(|t| (c, t)));
        let (tracks, shared) = match reuse {
            Some((c, (dirty, shared_changed))) => {
                let mut tr = c.tracks.clone();
                for (i, t) in dirty.iter().zip(tracks::tracks_of_layers(doc, layers, &dirty)) {
                    tr[*i] = t;
                    self.stats.layers_worked += 1;
                }
                (tr, if shared_changed { shared::shared_drawings(doc) } else { c.shared.clone() })
            }
            None => {
                self.stats.layers_worked += layers.len() as u64;
                (tracks::tracks_of_layers(doc, layers, &(0..layers.len()).collect::<Vec<_>>()), shared::shared_drawings(doc))
            }
        };
        let layout = build_layout(doc, &rows, style, &self.tl.open, &mut |i| tracks[i].clone());
        let content_end = layers.iter().map(|l| list(l, "cels").last().map_or(0.0, |c| f(c, "start") + f(c, "length"))).fold(0.0, f64::max);
        self.cache = Some(Cache { key, layout, shared, content_end, tracks, layer_ids, doc_version: store.doc_version, loads: store.loads });
        self.stats.rebuilds += 1;
        self.stats.rebuild_ms = self.stats.rebuild_ms.max(t0.elapsed().as_secs_f64() * 1000.0);
    }

    /// The layout as it is now (after a frame has been drawn), for tests and the perf run.
    pub fn layout(&self) -> Option<&Layout> {
        self.cache.as_ref().map(|c| &c.layout)
    }

    fn can_open_props(&self, store: &Store) -> bool {
        let Some(c) = &self.cache else { return false };
        if self.clean {
            return false;
        }
        let doc = store.doc();
        let id = store.ui().active_layer_id.clone().or_else(|| list(doc, "layers").last().and_then(|l| s(l, "id")).map(str::to_string));
        let Some(id) = id else { return false };
        row_of_layer_in(doc, &c.layout, Some(&id)).is_some_and(|i| matches!(&c.layout.rows[i].kind, RowKind::Layer { tracks, .. } if !tracks.is_empty()))
    }

    /// Picks a frame, and pauses: the same as stepping on the canvas.
    fn go_to(store: &mut Store, frame: f64) {
        let fr = playback::go_to(store.doc(), frame);
        if fr != store.ui().frame || store.ui().playing {
            store.set_ui(UiPatch { frame: Some(fr), playing: Some(false), ..Default::default() });
        }
    }

    fn pick_layer(store: &mut Store, id: &str, frame: Option<f64>) {
        let ui = store.ui();
        let same = ui.active_layer_id.as_deref() == Some(id);
        let fr = frame.map(|f| playback::go_to(store.doc(), f));
        if same && fr.is_none_or(|f| f == ui.frame) {
            return;
        }
        store.set_ui(UiPatch { frame: fr, active_layer_id: Some(Some(id.to_string())), playing: fr.map(|_| false), ..Default::default() });
    }

    /// Draws the timeline into what is left of `ui`.
    pub fn ui(&mut self, ui: &mut Ui, store: &mut Store, env: &mut Env) {
        crate::app::host::structure_panel(ui);
        let started = std::time::Instant::now();
        let rebuilt_before = self.stats.rebuilds;
        let size = ui.available_size();
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let ctx = ui.ctx().clone();
        let p = ui.painter_at(rect);
        let pal = env.pal;
        p.rect_filled(rect, 0.0, pal.panel);
        let animated = store.doc().get("animated").and_then(Value::as_bool).unwrap_or_else(|| f(store.doc(), "length") > 1.0);
        if !animated {
            paint_card(env, ui, rect);
            return;
        }
        self.take_acts(store);
        self.refresh(store);
        self.shared.can_props.set(self.can_open_props(store));
        // The header.
        let header_rect = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER_H));
        let out: HeaderOut = header::show(env, ui, header_rect, store, &mut self.header, self.clean, self.tl.cw);
        if out.toggle_clean {
            self.clean = !self.clean;
            self.refresh(store);
        }
        if out.fit {
            self.zoom_fit(f(store.doc(), "length"));
        }
        if let Some(cw) = out.zoom_to {
            let old = self.tl.cw;
            self.tl.set_cw(cw);
            self.scroll.0 = geometry::zoom_scroll(self.scroll.0 as f64, (self.grid_w / 2.0) as f64, old, self.tl.cw) as f32;
        }
        if let Some(fr) = out.go_to {
            store.set_ui(fl_doc::store::UiPatch { frame: Some(fr), ..Default::default() });
        }
        if let Some(o) = out.light_opacity {
            store.set_ui_with(|u| {
                if let Some(lt) = u.light_table.as_mut() {
                    lt.opacity = o;
                }
            });
        }
        if out.clear_range {
            env.requests.push("timeline.clearInOut".into());
        }
        if let Some(at) = out.open_onion {
            self.pop = if matches!(self.pop, Pop::Onion(_)) { Pop::None } else { Pop::Onion(at) };
        }
        if let Some(at) = out.open_hold {
            self.pop = if matches!(self.pop, Pop::Hold(_)) { Pop::None } else { Pop::Hold(at) };
        }
        if let Some(at) = out.open_more {
            self.pop = if matches!(self.pop, Pop::More(_)) { Pop::None } else { Pop::More(at) };
        }
        let body = Rect::from_min_max(pos2(rect.left(), rect.top() + HEADER_H), rect.right_bottom());
        // The sound rows sit under the layers, pinned to the bottom.
        if let Some(rows) = &self.sounds {
            let row_h = if self.clean { layout::CLEAN_ROW_H } else { layout::DETAIL_ROW_H } as f32;
            rows.borrow_mut().note(store.doc(), body.height(), row_h);
        }
        let sound_h = if self.sounds.is_some() { crate::app::sound::rows::height(store.doc()).min((body.height() - Sizes::of(!self.clean).head_h() - 24.0).max(0.0)) } else { 0.0 };
        let sound_rect = Rect::from_min_max(pos2(body.left(), body.bottom() - sound_h), body.right_bottom());
        let body = Rect::from_min_max(body.min, pos2(body.right(), body.bottom() - sound_h));
        self.body(env, ui, body, store);
        if let Some(rows) = self.sounds.clone().filter(|_| sound_h > 0.0) {
            let g = crate::app::sound::rows::Geo { rect: sound_rect, side_w: Sizes::of(!self.clean).side_w, cw: self.tl.cw as f32, scroll_x: self.scroll.0, fps: f(store.doc(), "fps").max(1.0), length: f(store.doc(), "length") };
            rows.borrow_mut().show(ui, env, store, g);
        }
        self.popups(&ctx, env, store);
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        self.stats.last_ms = ms;
        if self.stats.rebuilds == rebuilt_before {
            self.stats.worst_ms = self.stats.worst_ms.max(ms);
        }
        self.stats.frames += 1;
    }

    fn body(&mut self, env: &mut Env, ui: &mut Ui, body: Rect, store: &mut Store) {
        let pal = env.pal;
        let detailed = !self.clean;
        let sizes = Sizes::of(detailed);
        let head_h = sizes.head_h();
        let (doc_length, fps) = (f(store.doc(), "length"), f(store.doc(), "fps").max(1.0));
        let cw = self.tl.cw as f32;
        let side_w = sizes.side_w;
        let grid_left = body.left() + side_w;
        let grid_w = (body.width() - side_w).max(40.0);
        self.grid_w = grid_w;
        let rows_top = body.top() + head_h;
        let view_h = (body.height() - head_h).max(0.0);
        let cache = self.cache.as_ref().expect("the cache is made before the body");
        let total = doc_length.max(cache.content_end) + SLACK;
        let content_w = (total as f32) * cw;
        let max_x = (content_w - grid_w).max(0.0);
        let max_y = (cache.layout.height as f32 - view_h).max(0.0);
        self.hidden_h = fit_height::hidden_height(cache.layout.height as f64, view_h as f64);

        // ---- the pointer: scrolling, zooming, pressing and dragging
        let ctx = ui.ctx().clone();
        let hover = ctx.input(|i| i.pointer.hover_pos()).filter(|h| body.contains(*h) && self.pop == Pop::None && !self.side.blocks());
        let over_grid = hover.is_some_and(|h| h.x >= grid_left);
        self.frames_hot = hover.is_some();
        if let Some(h) = hover {
            let (zoom, scroll) = ctx.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
            if zoom != 1.0 && over_grid {
                let old = self.tl.cw;
                let next = (old * zoom as f64).clamp(MIN_CW, MAX_CW);
                if next != old {
                    self.scroll.0 = geometry::zoom_scroll(self.scroll.0 as f64, ((h.x - grid_left).max(0.0)) as f64, old, next) as f32;
                    self.tl.set_cw(next);
                }
            } else {
                self.scroll.0 -= scroll.x;
                self.scroll.1 -= scroll.y;
            }
        }
        self.scroll.0 = self.scroll.0.clamp(0.0, max_x);
        self.scroll.1 = self.scroll.1.clamp(0.0, max_y);
        let cw = self.tl.cw as f32;

        // Keep the playhead on screen (not while something is being dragged, or the view would run away from the pointer).
        let frame_now = store.ui().frame;
        if frame_now != self.last_frame {
            self.last_frame = frame_now;
            if self.drag.is_none() {
                let (lo, hi) = (frame_now as f32 * cw, (frame_now as f32 + 1.0) * cw);
                if lo < self.scroll.0 || hi > self.scroll.0 + grid_w {
                    self.scroll.0 = (lo - grid_w * 0.25).clamp(0.0, max_x);
                }
            }
        }

        // ---- pressing
        let ruler_rect = Rect::from_min_size(pos2(grid_left, body.top()), vec2(grid_w, sizes.ruler_h));
        let rows_grid = Rect::from_min_size(pos2(grid_left, rows_top), vec2(grid_w, view_h));
        let side_rows = Rect::from_min_size(pos2(body.left(), rows_top), vec2(side_w, view_h));
        let corner = Rect::from_min_size(body.min, vec2(side_w, head_h));
        let ox = grid_left - self.scroll.0;
        let oy = rows_top - self.scroll.1;
        let (pressed, down, released, middle, shift, sp) = ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released(), i.pointer.middle_down(), i.modifiers.shift, i.key_down(egui::Key::Space)));
        let alt = ctx.input(|i| i.modifiers.alt);
        let ggeo = grid_edit::Geo { ox: grid_left - self.scroll.0, oy: rows_top - self.scroll.1, top: body.top(), rows_grid: Rect::from_min_size(pos2(grid_left, rows_top), vec2(grid_w, view_h)), sizes, cw, detailed, length: doc_length };
        self.space_held = sp;
        let pos = ctx.input(|i| i.pointer.interact_pos());
        let active_id: Option<String> = store.ui().active_layer_id.clone().or_else(|| list(store.doc(), "layers").last().and_then(|l| s(l, "id")).map(str::to_string));
        let frame_at = |x: f32, clamp: bool| -> f64 { geometry::frame_at_x((x - ox) as f64, cw as f64, if clamp { doc_length - 1.0 } else { f64::INFINITY }) };
        let gridctx_for_hit = |store: &Store| -> (Vec<(usize, f64)>, ()) { (Vec::new(), { let _ = store; }) };
        let _ = gridctx_for_hit;

        // Scroll bars: the thumbs can be dragged.
        let vbar_rect = Rect::from_min_size(pos2(body.right() - 9.0, rows_top), vec2(9.0, view_h));
        let hbar_rect = Rect::from_min_size(pos2(grid_left, body.bottom() - 9.0), vec2(grid_w, 9.0));
        let thumb_y = thumb(max_y, view_h, cache.layout.height as f32, self.scroll.1, vbar_rect.height());
        let thumb_x = thumb(max_x, grid_w, content_w, self.scroll.0, hbar_rect.width());

        if pressed {
            // A card over the timeline (the quest card) takes the press; this reads the raw pointer, so it has to ask.
            if let Some(pt) = pos.filter(|p| body.contains(*p) && self.pop == Pop::None && !self.side.blocks() && ctx.layer_id_at(*p).is_none_or(|l| l.order != egui::Order::Foreground)) {
                if middle || (sp && over_grid) {
                    self.drag = Some(Drag::Pan { from: pt, scroll: self.scroll });
                } else if max_y > 0.0 && vbar_rect.contains(pt) {
                    let (t0, t1) = thumb_y;
                    let top = vbar_rect.top() + t0;
                    self.drag = Some(Drag::ScrollY { grab: if pt.y >= top && pt.y <= top + (t1 - t0) { pt.y - top } else { (t1 - t0) / 2.0 } });
                } else if max_x > 0.0 && hbar_rect.contains(pt) {
                    let (t0, t1) = thumb_x;
                    let left = hbar_rect.left() + t0;
                    self.drag = Some(Drag::ScrollX { grab: if pt.x >= left && pt.x <= left + (t1 - t0) { pt.x - left } else { (t1 - t0) / 2.0 } });
                } else if (pt.y < rows_top && pt.x >= grid_left || rows_grid.contains(pt)) && self.ge_press(env, ui, store, ggeo, pt, shift, alt) {
                    // The frames area has taken it.
                } else if ruler_rect.contains(pt) {
                    Self::go_to(store, frame_at(pt.x, true));
                    self.drag = Some(Drag::Scrub);
                } else if rows_grid.contains(pt) {
                    self.press_row(store, pt.y - oy, frame_at(pt.x, true), shift);
                    self.drag = Some(Drag::Scrub);
                } else if side_rows.contains(pt) {
                    self.press_side(store, layer_ui::Geo { origin: pos2(body.left(), oy), side_w, view: side_rows }, pt, ctx.input(|i| i.time));
                }
            }
        } else if down {
            match self.drag.clone() {
                Some(Drag::Scrub) => {
                    if let Some(pt) = pos {
                        Self::go_to(store, frame_at(pt.x, true));
                    }
                }
                Some(Drag::Edit) => {
                    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.ge_cancel();
                    } else if let Some(pt) = pos {
                        self.ge_drag(store, ggeo, pt, alt);
                    }
                }
                Some(Drag::Pan { from, scroll }) => {
                    if let Some(pt) = pos {
                        self.scroll = ((scroll.0 - (pt.x - from.x)).clamp(0.0, max_x), (scroll.1 - (pt.y - from.y)).clamp(0.0, max_y));
                    }
                }
                Some(Drag::ScrollY { grab }) => {
                    if let Some(pt) = pos {
                        let (t0, t1) = thumb_y;
                        let room = (vbar_rect.height() - (t1 - t0)).max(1.0);
                        self.scroll.1 = (((pt.y - vbar_rect.top() - grab) / room) * max_y).clamp(0.0, max_y);
                    }
                }
                Some(Drag::ScrollX { grab }) => {
                    if let Some(pt) = pos {
                        let (t0, t1) = thumb_x;
                        let room = (hbar_rect.width() - (t1 - t0)).max(1.0);
                        self.scroll.0 = (((pt.x - hbar_rect.left() - grab) / room) * max_x).clamp(0.0, max_x);
                    }
                }
                None => {}
            }
        }
        // The pointer's shape over the frames area, unless a menu or something over it has the pointer.
        if let Some(pt) = hover.or(pos).filter(|p| (p.y < rows_top && p.x >= grid_left) || rows_grid.contains(*p)) {
            let free = self.pop == Pop::None && !self.side.blocks() && !self.ge_menu_open() && ctx.layer_id_at(pt).is_none_or(|l| l == ui.layer_id());
            if free {
                let hv = self.ge_hover(env, ui, store, ggeo, pt);
                if let Some(shape) = hv.pointer {
                    pointer::set(&ctx, shape);
                }
                if let Some((rect, words)) = hv.tip {
                    ui.interact(rect.intersect(rows_grid.union(Rect::from_min_max(pos2(grid_left, body.top()), pos2(rows_grid.right(), rows_top)))), ui.scope_id().with(("tl-grid-tip", rect.min.x as i32, rect.min.y as i32)), Sense::hover()).tip(words);
                }
            }
        } else if matches!(self.drag, Some(Drag::Pan { .. })) {
            pointer::set(&ctx, Pointer::Grabbing);
        }
        if released || (!down && !pressed) {
            if matches!(self.drag, Some(Drag::Edit | Drag::Scrub)) {
                if let Some(pt) = pos.or(hover) {
                    self.ge_clicked(store, pt);
                }
            }
            if matches!(self.drag, Some(Drag::Edit)) {
                if let Some(pt) = pos.or(hover) {
                    self.ge_release(store, ggeo, pt, alt);
                }
                self.ge.edit = None;
                self.ge.ghost = None;
            }
            self.drag = None;
        }
        // Double and right clicks in the frames area.
        if let (Some(pt), false) = (hover.filter(|h| (h.y < rows_top && h.x >= grid_left) || rows_grid.contains(*h)), self.side.blocks()) {
            let (dbl, ctx_click) = ctx.input(|i| (i.pointer.button_double_clicked(egui::PointerButton::Primary), i.pointer.button_clicked(egui::PointerButton::Secondary)));
            if dbl {
                self.ge_double(env, ui, store, ggeo, pt);
            } else if ctx_click {
                self.ge_context(store, ggeo, pt);
            }
        }

        // The layer column: releases, drags, right-clicks, F2.
        let side_geo = layer_ui::Geo { origin: pos2(body.left(), oy), side_w, view: side_rows };
        self.side_pre(&ctx, store, side_geo, hover);
        // A row's own menu is open under this right-click: the dock's panel menu stays shut.
        if (self.side.menu_open() || self.ge_menu_open()) && ctx.input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary)) {
            crate::app::dock::ui::claim_right_click(&ctx);
        }

        // ---- the picture
        // A drop above may have changed the layers (moved one to another artboard): the rows are worked out again first.
        self.refresh(store);
        let cache = self.cache.as_ref().unwrap();
        let (from, to) = geometry::visible_frames(self.scroll.0 as f64, grid_w as f64, cw as f64, 6.0);
        let win = row_window(&cache.layout, self.scroll.1 as f64 - ROW_SPARE, self.scroll.1 as f64 + view_h as f64 + ROW_SPARE);
        let picked = self.tl.keys.clone();
        let ui_state = store.ui();
        let clip = self.tl.clip_id.as_deref().and_then(|id| list(store.doc(), "clips").iter().find(|c| s(c, "id") == Some(id))).map(|c| (f(c, "start"), f(c, "end")));
        let c = GridCtx { doc: store.doc(), ui: ui_state, layout: &cache.layout, shared: &cache.shared, picked: &picked, cw, from, to, detailed, sizes, active_id: active_id.as_deref(), total, fps, length: doc_length, clip };
        let painter = ui.painter_at(body);
        painter.rect_filled(body, 0.0, pal.panel_2);
        // The rows of the grid, with the playhead's column and the ring over its row.
        let gp = ui.painter_at(rows_grid);
        grid::paint_rows(env, &gp, &c, ox, oy, win);
        if detailed {
            grid::paint_marker_lines(&gp, &c, pal, ox, rows_top, rows_top + view_h);
        }
        grid::paint_beyond(&gp, &c, pal, ox, rows_top, rows_top + view_h, rows_grid.right());
        let cursor_row = row_of_layer_in(c.doc, &cache.layout, active_id.as_deref()).map(|i| &cache.layout.rows[i]);
        grid::paint_playhead(env, &gp, &c, ox, rows_top, rows_top + view_h, rows_top, false);
        if let Some(r) = cursor_row {
            grid::paint_cursor(&gp, &c, pal, ox, oy + r.y as f32, r.h as f32);
        }
        // The layer column.
        let sp_ = ui.painter_at(side_rows);
        let side_hover = hover.filter(|h| side_rows.contains(*h));
        layers::paint_side(env, &sp_, &c, body.left(), oy, win, &self.side_view(side_hover));
        // The top: the ruler, the markers and the clips, over the rows.
        let top_rect = Rect::from_min_size(pos2(grid_left, body.top()), vec2(grid_w, head_h));
        let tp = ui.painter_at(top_rect);
        grid::paint_ruler(env, &tp, &c, ox, body.top(), top_rect.right());
        if detailed || true {
            grid::paint_markers(env, &tp, &c, ox, body.top() + sizes.ruler_h, top_rect.right());
            grid::paint_clips(env, &tp, &c, ox, body.top() + sizes.ruler_h + sizes.marks_h, top_rect.right(), self.tl.clip_id.as_deref());
        }
        grid::paint_playhead(env, &tp, &c, ox, body.top(), body.top() + head_h, body.top(), true);
        self.ge_paint(env, &gp, &tp, store, ggeo);
        self.offer_ui(env, ui, store, ggeo);
        hbar(&tp, top_rect.left(), top_rect.right(), body.top() + head_h - 1.0, 1.0, pal.line);
        // The corner.
        let cp = ui.painter_at(corner);
        let btns = layers::corner_buttons(env, &cp, corner);
        let mut marked = Vec::new();
        for b in btns {
            let id = ui.scope_id().with(("tl-corner", b.id.as_str()));
            let off = layers::corner_off(store.doc(), active_id.as_deref(), &b.id);
            let raw = ui.interact(b.rect, id, if off.is_some() { Sense::hover() } else { Sense::click() });
            let raw = match &off {
                Some(why) => raw.tip(*why),
                None => raw.tip_cmd(b.cmd.unwrap_or(""), b.tip.clone()).hand(),
            };
            let resp = a11y::button(raw, b.tip.clone());
            if resp.clicked() && !self.side.blocks() {
                if let Some(cmd) = b.cmd {
                    env.requests.push(cmd.to_string());
                }
            }
            marked.push((b, resp.hovered(), resp.is_pointer_button_down_on(), off.is_some()));
        }
        layers::paint_corner(env, &cp, corner, &marked, list(store.doc(), "layers").len());
        // Scroll bars, only when there is somewhere to go.
        if max_y > 0.0 {
            paint_thumb(&painter, vbar_rect, thumb_y, true, pal.faint);
        }
        if max_x > 0.0 {
            paint_thumb(&painter, hbar_rect, thumb_x, false, pal.faint);
        }
        painter.line_segment([pos2(body.left(), body.top() + head_h - 0.5), pos2(body.left() + side_w, body.top() + head_h - 0.5)], Stroke::new(1.0, pal.line));
        let _ = Align2::CENTER_CENTER;
        // What the layer column puts over the rows: tips, the drag, the name box, the menu.
        self.side_post(ui, env, store, side_geo, hover.filter(|h| side_rows.contains(*h)));
        let over_grid_area = hover.is_some_and(|h| h.x >= grid_left);
        self.ge_post(ui, env, store, ggeo, over_grid_area);
    }

    /// A press in the grid's rows: pick the layer and the frame, or the key under it.
    fn press_row(&mut self, store: &mut Store, y: f32, frame: f64, shift: bool) {
        let cache = self.cache.as_ref().unwrap();
        let Some(i) = row_at_y(&cache.layout, y as f64).filter(|_| y >= 0.0 && (y as f64) <= cache.layout.height) else { return };
        let row = &cache.layout.rows[i];
        let doc = store.doc();
        let layers = list(doc, "layers");
        let (layer_i, key): (usize, Option<(String, f64)>) = match &row.kind {
            RowKind::Folder { .. } => return,
            RowKind::Prop { layer, track, .. } => (*layer, track.keys.iter().find(|k| k.frame == frame).map(|k| (k.r#ref.clone(), k.frame))),
            RowKind::Layer { layer, tracks, open, .. } => {
                let l = &layers[*layer];
                let id = s_or_empty(l, "id");
                let own = list(l, "cels").iter().find(|c| f(c, "start") == frame).map(|c| (tracks::cel_ref(id, s_or_empty(c, "id")), frame));
                let fx = if *open { None } else { tracks.iter().filter(|t| t.id.starts_with("fx-")).flat_map(|t| t.keys.iter()).find(|k| k.frame == frame).map(|k| (k.r#ref.clone(), k.frame)) };
                (*layer, if self.clean { None } else { own.or(fx) })
            }
        };
        let id = s_or_empty(&layers[layer_i], "id").to_string();
        match key {
            Some((r, at)) => {
                if shift {
                    if self.tl.keys.contains(&r) {
                        self.tl.keys.remove(&r);
                    } else {
                        self.tl.keys.insert(r);
                    }
                } else if !self.tl.keys.contains(&r) {
                    self.tl.pick_keys([r], false);
                }
                Self::pick_layer(store, &id, Some(at));
            }
            None => {
                if !shift {
                    self.tl.clear_keys();
                }
                Self::pick_layer(store, &id, Some(frame));
            }
        }
    }

    /// The pop-ups: onion skin settings, the hold menu and the "more" menu. Each opens where it was asked for and is never cut off
    /// (`shell/popup.rs`).
    fn popups(&mut self, ctx: &egui::Context, env: &mut Env, store: &mut Store) {
        let at = match self.pop {
            Pop::None => return,
            Pop::Onion(a) | Pop::Hold(a) | Pop::More(a) => a,
        };
        let kind = self.pop;
        let mut close = false;
        let pal = env.pal;
        let m = env.look.metrics();
        let held = header::hold_of(store.doc(), store.ui());
        let id = egui::Id::unique(("tl-popup", match kind { Pop::Onion(_) => 0, Pop::Hold(_) => 1, _ => 2 }));
        let style = popup::Style { radius: m.radius, margin: if matches!(kind, Pop::Hold(_)) { 10 } else { 8 }, min_width: if matches!(kind, Pop::Hold(_)) { 180.0 } else { 220.0 }, fill: None };
        let area = popup::show(ctx, id, popup::Anchor::At(at), pal, style, |ui| match kind {
            Pop::Onion(_) => onion_popup(ui, store),
            Pop::Hold(_) => {
                ui.label(egui::RichText::new("Hold for").strong());
                ui.add_space(2.0);
                for (n, words) in [(1usize, "on ones"), (2, "on twos"), (3, "on threes"), (4, "on fours")] {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(180.0), 28.0), Sense::click());
                    let resp = resp.hand();
                    let picked = held == Some(n as f64);
                    if picked {
                        ui.painter().rect_filled(r, env.radius(), pal.chosen_bg);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, env.radius(), pal.hover_bg);
                    }
                    let fg = if picked { pal.chosen_fg } else { pal.text };
                    let soft = if picked { pal.chosen_fg } else { pal.muted };
                    let num = ui.painter().layout_no_wrap(n.to_string(), env.font(700, env.small()), fg);
                    let rest = ui.painter().layout_no_wrap(format!(" frame{}", if n == 1 { "" } else { "s" }), env.font(400, env.small()), fg);
                    let right = ui.painter().layout_no_wrap(words.to_string(), env.font(400, env.small()), soft);
                    let y = r.center().y;
                    ui.painter().galley(pos2(r.left() + 8.0, y - num.size().y / 2.0), num.clone(), egui::Color32::PLACEHOLDER);
                    ui.painter().galley(pos2(r.left() + 8.0 + num.size().x, y - rest.size().y / 2.0), rest, egui::Color32::PLACEHOLDER);
                    ui.painter().galley(pos2(r.right() - 8.0 - right.size().x, y - right.size().y / 2.0), right, egui::Color32::PLACEHOLDER);
                    if resp.clicked() {
                        env.requests.push(format!("timeline.hold{n}"));
                        close = true;
                    }
                }
            }
            Pop::More(_) => {
                for (cmd, words) in header::overflow_commands(self.header.level) {
                    let on = match cmd {
                        "timeline.togglePingPong" => store.ui().ping_pong == Some(true),
                        "view.cleanTimeline" => self.clean,
                        "timeline.toggleOnion" => store.ui().onion.enabled,
                        _ => false,
                    };
                    if ui.add(egui::Button::new(words).selected(on)).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        if cmd == "view.cleanTimeline" {
                            self.clean = !self.clean;
                        } else if cmd == "timeline.zoomFit" {
                            self.zoom_fit(f(store.doc(), "length"));
                        } else {
                            env.requests.push(cmd.to_string());
                        }
                        close = true;
                    }
                }
            }
            Pop::None => {}
        });
        // A press outside shuts it.
        if ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                if !area.response.rect.contains(pos) && !close {
                    close = true;
                }
            }
        }
        if close {
            popup::forget(ctx, id);
            self.pop = Pop::None;
        }
    }
}

fn onion_popup(ui: &mut Ui, store: &mut Store) {
    ui.label(egui::RichText::new("Onion skin").strong());
    ui.label("Faint ghosts of the frames around this one, to help you line up your next drawing.");
    ui.add_space(4.0);
    let o = store.ui().onion.clone();
    let mut before = o.before as i32;
    let mut after = o.after as i32;
    let mut strength = (o.opacity * 100.0).round() as i32;
    let (mut tint, mut keys) = (o.tint, o.keys_only == Some(true));
    for (label, v) in [("Frames before", &mut before), ("Frames after", &mut after)] {
        ui.horizontal(|ui| {
            ui.label(label);
            if ui.small_button("-").clicked() {
                *v = (*v - 1).max(0);
            }
            ui.label(v.to_string());
            if ui.small_button("+").clicked() {
                *v = (*v + 1).min(8);
            }
        });
    }
    ui.horizontal(|ui| {
        ui.label("Strength");
        ui.add(egui::Slider::new(&mut strength, 5..=100).suffix("%"));
    });
    ui.checkbox(&mut tint, "Tint the ghosts (so before and after look different)");
    ui.checkbox(&mut keys, "Only show keys (skip held frames)");
    if before != o.before as i32 || after != o.after as i32 || strength != (o.opacity * 100.0).round() as i32 || tint != o.tint || keys != (o.keys_only == Some(true)) {
        store.set_ui_with(|ui| {
            ui.onion.before = before as f64;
            ui.onion.after = after as f64;
            ui.onion.opacity = strength as f64 / 100.0;
            ui.onion.tint = tint;
            ui.onion.keys_only = Some(keys);
        });
    }
}

/// A scroll bar thumb: where it starts and ends along the track.
fn thumb(max_scroll: f32, view: f32, content: f32, scroll: f32, track: f32) -> (f32, f32) {
    if max_scroll <= 0.0 || content <= 0.0 || track <= 0.0 {
        return (0.0, track.max(0.0));
    }
    // At least 24 pixels long so it can be grabbed, unless the track itself is shorter (a timeline dragged nearly shut).
    let len = (track * view / content).max(24.0).min(track);
    let at = (track - len) * (scroll / max_scroll);
    (at, at + len)
}

fn paint_thumb(p: &egui::Painter, track: Rect, t: (f32, f32), vertical: bool, colour: egui::Color32) {
    let r = if vertical {
        Rect::from_min_max(pos2(track.right() - 6.0, track.top() + t.0), pos2(track.right() - 2.0, track.top() + t.1))
    } else {
        Rect::from_min_max(pos2(track.left() + t.0, track.bottom() - 6.0), pos2(track.left() + t.1, track.bottom() - 2.0))
    };
    p.rect_filled(r, 2.0, crate::app::shell::widgets::with_alpha(colour, 0.7));
}

/// What stands where the timeline goes on a drawing with no animation: one friendly card with one button.
fn paint_card(env: &mut Env, ui: &mut Ui, rect: Rect) {
    let pal = env.pal;
    let p = ui.painter_at(rect);
    let c = rect.center();
    env.icon(&p, "film", pos2(c.x - 170.0, c.y), 28.0, pal.muted);
    p.text(pos2(c.x - 140.0, c.y - 9.0), Align2::LEFT_CENTER, "This drawing is a still picture.", env.font(700, env.small() + 1.0), pal.text);
    p.text(pos2(c.x - 140.0, c.y + 9.0), Align2::LEFT_CENTER, "Add animation to give it frames, a timeline, playback and onion skin.", env.font(400, env.small()), pal.muted);
    let b = Rect::from_center_size(pos2(c.x + 230.0, c.y), vec2(110.0, 30.0));
    let resp = a11y::button(ui.interact(b, ui.scope_id().with("tl-add-animation"), Sense::click()).hand(), "Add animation");
    p.rect_filled(b, env.radius(), if resp.hovered() { pal.accent } else { pal.chosen_bg });
    p.text(b.center(), Align2::CENTER_CENTER, "Add animation", env.font(700, env.small()), pal.chosen_fg);
    if resp.clicked() {
        env.requests.push("animation.add".into());
    }
}
