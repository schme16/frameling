//! What is drawn over the page whatever the tool: the pixel grid, the square and isometric grids, the guide lines, the rulers along the
//! top and left with guides dragged out of them (`engine.ts` `drawOverlay`, `gridView.ts`, `guides.ts`, `Rulers.tsx`).
//!
//! The lines are painted straight on the window (on a layer of their own, so the pen and the canvas ignore them); the rulers are
//! windows of their own over the canvas, so a press on one never reaches the drawing underneath.
//!
//! The choices (which of these show) are `ViewOpts`: kept in `view.json` beside the other settings, as today's are in the browser's
//! storage, and changed by the View commands (`register`).

use super::ruler_ticks::{px_to, round_in, ruler_ticks, show_number, to_px, RULER, UNITS};
use super::through::{art_box, cell_lines, cell_shows, square_lines, PageQuad};
use super::CanvasView;
use crate::app::shell::theme::{font, Look, Palette};
use crate::app::shell::pointer::PointerExt;
use crate::app::shell::tip::TipExt;
use crate::app::snap::{guide_drop, with_guide};
use egui::{pos2, vec2, Area, Color32, Context, CornerRadius, Id, LayerId, Order, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind};
use fl_doc::store::Store;
use serde_json::{json, Value};
use std::cell::Cell;
use std::rc::Rc;

/// The pixel grid is only drawn when a cell is at least this many screen pixels across.
pub const GRID_MIN_CELL: f64 = 6.0;
/// How close (screen pixels) a press on a ruler has to be to a guide's marker to pick that guide up.
const GRAB_PX: f64 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grid {
    Off,
    Square,
    Iso,
}

/// Which of the overlays show (`viewSettings.ts`, the parts that are about looking).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewOpts {
    pub pixel_grid: bool,
    pub rulers: bool,
    pub guides: bool,
    pub lock_guides: bool,
    pub grid: Grid,
    pub grid_size: f64,
    /// Isometric slope: 2:1 (pixel art) when false, true isometric (30 degrees) when true.
    pub iso_30: bool,
    /// Tile mode: the page shown repeated on every side (not kept between sessions).
    pub tile_mode: bool,
    /// Show the document's perspective guides (the vanishing points and their rays).
    pub perspective: bool,
    /// Snapping (`View > Snapping`): the master switch, what the pen, pencil and brush do about it, how far it reaches, and the ticks.
    pub snap: bool,
    pub snap_draw: bool,
    pub snap_all_layers: bool,
    pub snap_distance: f64,
    pub snap_draw_distance: f64,
    pub snap_picks: crate::app::snap::SnapPicks,
}

impl Default for ViewOpts {
    fn default() -> Self {
        ViewOpts { pixel_grid: true, rulers: false, guides: true, lock_guides: false, grid: Grid::Off, grid_size: 32.0, iso_30: false, tile_mode: false, perspective: true, snap: true, snap_draw: true, snap_all_layers: true, snap_distance: crate::app::snap::SNAP_DISTANCE.2, snap_draw_distance: crate::app::snap::DRAW_DISTANCE.2, snap_picks: crate::app::snap::SnapPicks::default() }
    }
}

impl ViewOpts {
    /// Reads what was saved, keeping the default for anything missing or odd.
    pub fn from_json(v: &Value) -> ViewOpts {
        let d = ViewOpts::default();
        let flag = |k: &str, d: bool| v.get(k).and_then(Value::as_bool).unwrap_or(d);
        ViewOpts {
            pixel_grid: flag("pixelGrid", d.pixel_grid),
            rulers: flag("rulers", d.rulers),
            guides: flag("guides", d.guides),
            lock_guides: flag("lockGuides", d.lock_guides),
            grid: match v.get("grid").and_then(Value::as_str) {
                Some("square") => Grid::Square,
                Some("iso") => Grid::Iso,
                _ => Grid::Off,
            },
            grid_size: v.get("gridSize").and_then(Value::as_f64).filter(|s| s.is_finite() && (1.0..=4096.0).contains(s)).unwrap_or(d.grid_size),
            iso_30: v.get("isoStyle").and_then(Value::as_str) == Some("30"),
            // Not kept between sessions; a settings file may ask for it for a picture.
            tile_mode: flag("tileMode", false),
            perspective: flag("perspective", d.perspective),
            snap: flag("snap", d.snap),
            snap_draw: flag("snapDraw", d.snap_draw),
            snap_all_layers: flag("snapAllLayers", d.snap_all_layers),
            snap_distance: v.get("snapDistance").and_then(Value::as_f64).map_or(d.snap_distance, crate::app::snap::clamp_distance),
            snap_draw_distance: v.get("snapDrawDistance").and_then(Value::as_f64).map_or(d.snap_draw_distance, crate::app::snap::clamp_draw_distance),
            snap_picks: crate::app::snap::picks_from_json(v.get("snapPicks")),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "pixelGrid": self.pixel_grid, "rulers": self.rulers, "guides": self.guides, "lockGuides": self.lock_guides,
            "grid": match self.grid { Grid::Off => "off", Grid::Square => "square", Grid::Iso => "iso" },
            "gridSize": self.grid_size, "isoStyle": if self.iso_30 { "30" } else { "2:1" }, "perspective": self.perspective,
            "snap": self.snap, "snapDraw": self.snap_draw, "snapAllLayers": self.snap_all_layers, "snapDistance": self.snap_distance, "snapDrawDistance": self.snap_draw_distance,
            "snapPicks": crate::app::snap::picks_to_json(&self.snap_picks),
        })
    }

    /// How tall an isometric diamond is for its width.
    pub fn iso_ratio(&self) -> f64 {
        if self.iso_30 { (std::f64::consts::PI / 6.0).tan() } else { 0.5 }
    }
}

fn path() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("view.json"))
}

fn load() -> ViewOpts {
    path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map(|v| ViewOpts::from_json(&v)).unwrap_or_default()
}

fn save(o: &ViewOpts) {
    if let Some(p) = path() {
        let _ = std::fs::create_dir_all(p.parent().unwrap_or(std::path::Path::new(".")));
        let _ = std::fs::write(p, serde_json::to_vec(&o.to_json()).unwrap_or_default());
    }
}

/// How many grid cells to step per drawn line, so lines stay at least `min_px` apart on screen (`gridStep`).
pub fn grid_step(size: f64, zoom: f64, min_px: f64) -> f64 {
    let px = size * zoom;
    if px >= min_px { 1.0 } else { (min_px / px.max(1e-6)).ceil() }
}

type Pt = (f64, f64);
type Box4 = (f64, f64, f64, f64);

/// The part of y = m x + c inside the box, or None (`clipLine`).
fn clip_line(m: f64, c: f64, b: Box4) -> Option<(Pt, Pt)> {
    let (x0, y0, x1, y1) = b;
    let mut pts: Vec<Pt> = Vec::new();
    let mut add = |x: f64, y: f64| {
        if x >= x0 - 1e-6 && x <= x1 + 1e-6 && y >= y0 - 1e-6 && y <= y1 + 1e-6 && !pts.iter().any(|q| (q.0 - x).abs() < 1e-6 && (q.1 - y).abs() < 1e-6) {
            pts.push((x, y));
        }
    };
    add(x0, m * x0 + c);
    add(x1, m * x1 + c);
    if m != 0.0 {
        add((y0 - c) / m, y0);
        add((y1 - c) / m, y1);
    }
    if pts.len() < 2 {
        return None;
    }
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    Some((pts[0], pts[pts.len() - 1]))
}

/// One isometric grid across a box: the lines stay anchored at the origin, so a bigger box just shows more of the same grid (`isoLinesIn`).
pub fn iso_lines_in(size: f64, ratio: f64, b: Box4) -> Vec<(Pt, Pt)> {
    let mut out = Vec::new();
    if !(size > 0.0) {
        return out;
    }
    let t = size * ratio;
    let m = ratio;
    for sign in [1.0, -1.0] {
        let (a, c) = (sign * m * b.0, sign * m * b.2);
        let (lo, hi) = (a.min(c), a.max(c));
        let k_min = ((b.1 - hi) / t).floor() as i64 - 1;
        let k_max = ((b.3 - lo) / t).ceil() as i64 + 1;
        for k in k_min..=k_max {
            if let Some(seg) = clip_line(sign * m, k as f64 * t, b) {
                out.push(seg);
            }
        }
    }
    out
}

/// A guide being dragged out of a ruler, or picked up again.
#[derive(Clone, Debug)]
struct GuideDrag {
    guide: Value,
    /// Where it is now (page pixels), or None while it is over the ruler (letting go there takes it away).
    at: Option<f64>,
    existing: bool,
    axis_x: bool,
}

/// Things the commands ask the canvas for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Todo {
}

pub struct Overlays {
    pub opts: Rc<Cell<ViewOpts>>,
    /// What a command asked for, done at the next frame.
    pub todo: Rc<std::cell::RefCell<Vec<Todo>>>,
    /// Tile mode as the last frame had it, to fit again when it changes.
    last_tile: bool,
    drag: Option<GuideDrag>,
    readout: Option<(Pos2, String)>,
    pointer: Option<Pos2>,
    /// A vanishing point being dragged: which one, and the points as they are now (the document keeps the old ones until it is let go).
    vp_drag: Option<(usize, Vec<(f64, f64)>)>,
}

/// The View commands for these (`guides.ts`, `gridView.ts`, `viewSettings.ts`): a tick each, and what Clear all guides does.
pub fn register(commands: &mut crate::app::shell::commands::CommandTable, overlays: &Overlays, store: &Rc<std::cell::RefCell<Store>>) {
    let opts = &overlays.opts;
    use crate::app::shell::commands::Handler;
    let toggles: [(&str, fn(&ViewOpts) -> bool, fn(&mut ViewOpts)); 4] = [
        ("view.pixelGrid", |o| o.pixel_grid, |o| o.pixel_grid = !o.pixel_grid),
        ("view.rulers", |o| o.rulers, |o| o.rulers = !o.rulers),
        ("view.guides", |o| o.guides, |o| o.guides = !o.guides),
        ("view.lockGuides", |o| o.lock_guides, |o| o.lock_guides = !o.lock_guides),
    ];
    for (id, get, flip) in toggles {
        let (a, b) = (opts.clone(), opts.clone());
        commands.register(id, Handler::new(move || Overlays::set(&a, flip)).checked(move || get(&b.get())));
    }
    for (id, kind) in [("view.gridSquare", Grid::Square), ("view.gridIso", Grid::Iso)] {
        let (a, b) = (opts.clone(), opts.clone());
        commands.register(id, Handler::new(move || Overlays::set(&a, |o| o.grid = if o.grid == kind { Grid::Off } else { kind })).checked(move || b.get().grid == kind));
    }
    // Perspective guides: one point or two, shown or hidden, or taken off (`gridView.ts`).
    for (id, count) in [("view.perspective1", 1usize), ("view.perspective2", 2)] {
        let (o, st, o2, st2, ov) = (opts.clone(), store.clone(), opts.clone(), store.clone(), overlays.todo.clone());
        let _ = ov;
        commands.register(
            id,
            Handler::new(move || {
                if let Ok(mut s) = st.try_borrow_mut() {
                    set_perspective(&mut s, count);
                }
                Overlays::set(&o, |v| v.perspective = true);
            })
            .checked(move || o2.get().perspective && st2.try_borrow().map(|s| perspective_points(s.doc()).len() == count).unwrap_or(false)),
        );
    }
    let (o, o2, st) = (opts.clone(), opts.clone(), store.clone());
    let st2 = store.clone();
    commands.register(
        "view.showPerspective",
        Handler::new(move || Overlays::set(&o, |v| v.perspective = !v.perspective)).checked(move || o2.get().perspective).enabled(move || st.try_borrow().map(|s| s.doc().get("perspective").is_some()).unwrap_or(false)),
    );
    commands.register(
        "view.removePerspective",
        Handler::new({
            let st = st2.clone();
            move || {
                if let Ok(mut s) = st.try_borrow_mut() {
                    set_perspective(&mut s, 0);
                }
            }
        })
        .enabled(move || st2.try_borrow().map(|s| s.doc().get("perspective").is_some()).unwrap_or(false)),
    );
    // Tile mode: the page repeated on every side.
    let (a, b) = (opts.clone(), opts.clone());
    commands.register("tiles.tileMode", Handler::new(move || { let mut o = a.get(); o.tile_mode = !o.tile_mode; a.set(o); }).checked(move || b.get().tile_mode));
    let (a, b) = (store.clone(), store.clone());
    commands.register(
        "view.clearGuides",
        Handler::new(move || {
            let Ok(mut s) = a.try_borrow_mut() else { return };
            if s.doc().get("guides").and_then(Value::as_array).is_some_and(|g| !g.is_empty()) {
                s.update("Clear guides", |d| { d.put_key(&[], "guides", None); }, Default::default());
            }
        })
        .enabled(move || b.try_borrow().map(|s| s.doc().get("guides").and_then(Value::as_array).is_some_and(|g| !g.is_empty())).unwrap_or(false)),
    );
}

/// The document's vanishing points, as the points it holds them.
pub fn perspective_points(doc: &Value) -> Vec<(f64, f64)> {
    doc.get("perspective").and_then(|p| p.get("points")).and_then(Value::as_array).map(|a| a.iter().filter_map(|p| Some((p.get("x")?.as_f64()?, p.get("y")?.as_f64()?))).collect()).unwrap_or_default()
}

/// Where new vanishing points go: one in the middle, or two on the horizon near the page's sides (`defaultVanishing`).
pub fn default_vanishing(count: usize, w: f64, h: f64) -> Vec<(f64, f64)> {
    let y = (h * 0.42 + 0.5).floor();
    let r = |v: f64| (v + 0.5).floor();
    if count == 1 { vec![(r(w / 2.0), y)] } else { vec![(r(w * 0.08), y), (r(w * 0.92), y)] }
}

/// `setPerspective`: one or two vanishing points (going from one to two keeps the horizon where it was), or none (taken off). One undo step.
pub fn set_perspective(store: &mut Store, count: usize) {
    let cur = perspective_points(store.doc());
    if count == 0 {
        if store.doc().get("perspective").is_some() {
            store.update("Remove perspective guides", |d| { d.put_key(&[], "perspective", None); }, Default::default());
        }
        return;
    }
    if cur.len() == count {
        return;
    }
    let (w, h) = (store.doc().get("width").and_then(Value::as_f64).unwrap_or(1.0), store.doc().get("height").and_then(Value::as_f64).unwrap_or(1.0));
    let mut points = default_vanishing(count, w, h);
    if let Some(first) = cur.first() {
        points = if count == 1 { vec![*first] } else { points.into_iter().map(|p| (p.0, first.1)).collect() };
    }
    let value = json!({"points": points.iter().map(|p| json!({"x": p.0, "y": p.1})).collect::<Vec<_>>()});
    store.update(if count == 1 { "One point perspective" } else { "Two point perspective" }, |d| { d.put_key(&[], "perspective", Some(value.clone())); }, Default::default());
}

/// Which vanishing point a click lands on, if any: the first within the handle and a little more (`pointAt`).
pub fn point_at(pts: &[(f64, f64)], p: (f64, f64), zoom: f64) -> Option<usize> {
    let r = (f64::from(HANDLE_PX) + 3.0) / zoom;
    pts.iter().position(|q| (q.0 - p.0).hypot(q.1 - p.1) <= r)
}

/// `moveVanishing`: one point moved to `to`; the others keep to the same horizon (follow it up and down) unless `free` (Shift) tilts it.
pub fn move_vanishing(points: &[(f64, f64)], index: usize, to: (f64, f64), free: bool) -> Vec<(f64, f64)> {
    points.iter().enumerate().map(|(i, p)| if i == index { to } else if free { *p } else { (p.0, to.1) }).collect()
}

/// How many rays leave each vanishing point, and how big its handle is.
const RAYS: usize = 28;
const HANDLE_PX: f32 = 7.0;

/// The least room worth writing an artboard's name in.
const NAME_LEAST: f32 = 18.0;

/// Points around the page's edge, evenly spaced, that the rays from a vanishing point aim at, starting at the top left corner and going
/// clockwise (`rayTargets`).
pub fn ray_targets(w: f64, h: f64, count: usize) -> Vec<(f64, f64)> {
    let per = 2.0 * (w + h);
    (0..count)
        .map(|i| {
            let mut d = i as f64 / count as f64 * per;
            if d < w {
                return (d, 0.0);
            }
            d -= w;
            if d < h {
                return (w, d);
            }
            d -= h;
            if d < w {
                return (w - d, h);
            }
            d -= w;
            (0.0, h - d)
        })
        .collect()
}

/// What the overlays ask the host to do.
#[derive(Default)]
pub struct Out {
    /// The corner button was pressed: show the next unit.
    pub next_unit: Option<String>,
}

fn guide_ink(dark: bool) -> Color32 {
    // `--guide`: a clear cyan that isn't any tool's colour, a deeper one on light themes.
    if dark { Color32::from_rgb(0x2f, 0xc4, 0xe8) } else { Color32::from_rgb(0x11, 0x7d, 0x98) }
}

fn faded(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0).round() as u8)
}

impl Overlays {
    pub fn new() -> Overlays {
        Overlays { opts: Rc::new(Cell::new(load())), todo: Default::default(), last_tile: false, drag: None, readout: None, pointer: None, vp_drag: None }
    }

    /// The vanishing points while one is being dragged (`gridView.ts`): a handle can be grabbed when the guides show and are not locked, and
    /// the pen events for that gesture are taken out of `outs`, so the tool under it never sees them. Letting go moves the point, one undo
    /// step. Shift lets the points go their own way; without it they stay on one horizon.
    pub fn grab_perspective(&mut self, outs: &mut Vec<fl_pen::stream::Out>, store: &mut Store, zoom: f64) {
        use fl_pen::stream::Out;
        let o = self.opts.get();
        let active = o.perspective && !o.lock_guides && !store.ui().playing;
        if !active && self.vp_drag.is_none() {
            return;
        }
        let mut kept = Vec::with_capacity(outs.len());
        for out in outs.drain(..) {
            match &out {
                Out::Down { ptr, .. } if active && self.vp_drag.is_none() => {
                    let pts = perspective_points(store.doc());
                    if let Some(i) = point_at(&pts, (ptr.x, ptr.y), zoom) {
                        self.vp_drag = Some((i, pts));
                        continue;
                    }
                }
                Out::Move { ptr, .. } if self.vp_drag.is_some() => {
                    let base = perspective_points(store.doc());
                    let index = self.vp_drag.as_ref().map_or(0, |d| d.0);
                    self.vp_drag = Some((index, move_vanishing(&base, index, ((ptr.x + 0.5).floor(), (ptr.y + 0.5).floor()), ptr.shift)));
                    continue;
                }
                Out::Up { .. } if self.vp_drag.is_some() => {
                    if let Some((_, points)) = self.vp_drag.take() {
                        let before = perspective_points(store.doc());
                        if points != before {
                            let value = json!({"points": points.iter().map(|p| json!({"x": p.0, "y": p.1})).collect::<Vec<_>>()});
                            store.update("Move vanishing point", |d| { d.put_key(&[], "perspective", Some(value.clone())); }, Default::default());
                        }
                    }
                    continue;
                }
                Out::Cancel { .. } if self.vp_drag.is_some() => {
                    self.vp_drag = None;
                    continue;
                }
                _ => {}
            }
            kept.push(out);
        }
        *outs = kept;
    }

    /// Changes the options, and keeps them.
    pub fn set(opts: &Rc<Cell<ViewOpts>>, f: impl FnOnce(&mut ViewOpts)) {
        let mut o = opts.get();
        f(&mut o);
        opts.set(o);
        save(&o);
    }

    /// Draws the overlays over the canvas `rect`, and reads the rulers. Call it right after the canvas is shown.
    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ctx: &Context, rect: Rect, canvas: &mut CanvasView, store: &mut Store, pal: &Palette, look: Look, units: &str, dark: bool, fade_tiles: bool) -> Out {
        let mut out = Out::default();
        let o = self.opts.get();
        // Tile mode shows a copy of the page on every side, and the fit takes in all nine.
        canvas.settings.tile_copy_alpha = o.tile_mode.then_some(if fade_tiles { 0.45 } else { 1.0 });
        canvas.ctl.tile = o.tile_mode;
        if o.tile_mode != self.last_tile {
            self.last_tile = o.tile_mode;
            canvas.refit_if_following(store);
        }
        for t in std::mem::take(&mut *self.todo.borrow_mut()) {
            match t {
            }
        }
        let (dw, dh) = (store.doc().get("width").and_then(Value::as_f64).unwrap_or(1.0), store.doc().get("height").and_then(Value::as_f64).unwrap_or(1.0));
        let zoom = canvas.zoom();
        let turned = canvas.turn_chip().is_some();
        if store.ui().playing {
            return out;
        }
        // Looking through the camera, these lines belong to the picked layer's art and go through its matrix; the page stays where the view has it.
        canvas.sync_lens(store);
        let p = ctx.layer_painter(LayerId::new(Order::Middle, Id::unique("canvas overlays"))).with_clip_rect(rect);
        let to_win = |c: &CanvasView, x: f64, y: f64| c.art_to_window((x, y), rect);
        let ppp = ctx.pixels_per_point();
        let quad = PageQuad::new([canvas.doc_to_window((0.0, 0.0), rect), canvas.doc_to_window((dw, 0.0), rect), canvas.doc_to_window((dw, dh), rect), canvas.doc_to_window((0.0, dh), rect)]);
        let art = art_box(canvas.lens.as_ref(), dw, dh);

        // The pixel grid: lines between the cells of a pixel layer, when they are big enough to be worth it.
        if o.pixel_grid {
            if let Some(cell) = active_pixel_size(store) {
                if cell_shows(cell, zoom, canvas.layer_lens.as_ref(), GRID_MIN_CELL) {
                    self.pixel_grid(&p, canvas, rect, &quad, (dw, dh), cell, zoom, ppp, pal.faint, turned);
                }
            }
        }
        // The grid.
        if o.grid != Grid::Off {
            let stroke = Stroke::new(1.0, faded(pal.faint, 0.55));
            match o.grid {
                Grid::Square => {
                    let step = o.grid_size * grid_step(o.grid_size, zoom, 6.0);
                    for (a, b) in square_lines(step, art) {
                        if let Some([a, b]) = quad.clip(to_win(canvas, a.0, a.1), to_win(canvas, b.0, b.1)) {
                            p.line_segment(crisp(a, b, ppp), stroke);
                        }
                    }
                }
                _ => {
                    let k = grid_step(o.grid_size / 2.0, zoom, 5.0);
                    for (a, b) in iso_lines_in(o.grid_size * k, o.iso_ratio(), art) {
                        if let Some([a, b]) = quad.clip(to_win(canvas, a.0, a.1), to_win(canvas, b.0, b.1)) {
                            p.line_segment([a, b], stroke);
                        }
                    }
                }
            }
        }
        // The guides, and the one being dragged out of a ruler.
        let ink = guide_ink(dark);
        if o.guides {
            let drag_id = self.drag.as_ref().filter(|d| d.existing).map(|d| d.guide.get("id").cloned());
            let alpha = if o.lock_guides { 0.6 } else { 0.9 };
            for g in store.doc().get("guides").and_then(Value::as_array).into_iter().flatten() {
                if drag_id.as_ref().is_some_and(|id| g.get("id") == id.as_ref()) {
                    continue;
                }
                let (x, at) = (g.get("axis").and_then(Value::as_str) == Some("x"), g.get("at").and_then(Value::as_f64).unwrap_or(0.0));
                guide_line(&p, canvas, rect, x, at, (dw, dh), Stroke::new(1.0, faded(ink, alpha)), false);
            }
        }
        if let Some(d) = &self.drag {
            if let Some(at) = d.at {
                guide_line(&p, canvas, rect, d.axis_x, at, (dw, dh), Stroke::new(1.0, ink), true);
            }
        }

        // The perspective guides: rays from each vanishing point across the page, the horizon, and the round handles.
        if o.perspective {
            self.perspective(&p, canvas, rect, &quad, store, pal, (dw, dh), zoom);
        }

        // Tile mode: a dashed frame round the real page, so you can tell it from its copies.
        if o.tile_mode {
            let corners = [to_win(canvas, 0.0, 0.0), to_win(canvas, dw, 0.0), to_win(canvas, dw, dh), to_win(canvas, 0.0, dh), to_win(canvas, 0.0, 0.0)];
            p.add(Shape::dashed_line(&corners, Stroke::new(1.0, faded(pal.accent, 0.9)), 4.0, 3.0));
        }
        // The artboards' names, above each board's top left corner.
        if !o.tile_mode && super::boards::has_artboards(store.doc()) && !store.doc().get("editing").and_then(Value::as_array).is_some_and(|e| !e.is_empty()) {
            self.board_names(&p, canvas, rect, store, pal, look);
        }
        // The rulers step aside while the view is turned or flipped: they measure the straight page.
        if o.rulers && !turned {
            out = self.rulers(ctx, rect, canvas, store, pal, look, units, dark, (dw, dh));
        } else if self.drag.is_some() {
            self.drag = None;
        }
        out
    }

    /// The perspective guides (`drawPerspective`): 28 rays from each vanishing point, kept inside the page, the horizon right across, and a round
    /// handle on each point.
    #[allow(clippy::too_many_arguments)]
    fn perspective(&self, p: &Painter, canvas: &CanvasView, rect: Rect, quad: &PageQuad, store: &Store, pal: &Palette, doc: (f64, f64), zoom: f64) {
        let pts = self.vp_drag.as_ref().map_or_else(|| perspective_points(store.doc()), |d| d.1.clone());
        if pts.is_empty() {
            return;
        }
        let (w, h) = doc;
        let colours = [pal.sky, pal.rose];
        let reach = (w + h) * 4.0;
        for (i, vp) in pts.iter().enumerate() {
            let stroke = Stroke::new(1.0, faded(colours[i % 2], 0.4));
            for t in ray_targets(w, h, RAYS) {
                let (dx, dy) = (t.0 - vp.0, t.1 - vp.1);
                let len = dx.hypot(dy).max(1e-9);
                let a = canvas.art_to_window((vp.0, vp.1), rect);
                let b = canvas.art_to_window((vp.0 + dx / len * reach, vp.1 + dy / len * reach), rect);
                if let Some([a, b]) = quad.clip(a, b) {
                    p.line_segment([a, b], stroke);
                }
            }
        }
        let far = (w + h) * 40.0;
        let horizon = if pts.len() == 1 {
            ((-far, pts[0].1), (far, pts[0].1))
        } else {
            let (a, b) = (pts[0], pts[1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx.hypot(dy).max(1e-9);
            ((a.0 - dx / len * far, a.1 - dy / len * far), (a.0 + dx / len * far, a.1 + dy / len * far))
        };
        p.line_segment([canvas.art_to_window(horizon.0, rect), canvas.art_to_window(horizon.1, rect)], Stroke::new(1.5, faded(pal.sunny, 0.9)));
        for (i, vp) in pts.iter().enumerate() {
            let c = canvas.art_to_window(*vp, rect);
            p.circle(c, HANDLE_PX, colours[i % 2], Stroke::new(2.0, Color32::WHITE));
        }
        let _ = zoom;
    }

    /// Each artboard's name on one line above its top left corner, cut short with an ellipsis where the next board starts, so names never
    /// run into each other however far out you zoom. Pointing at a name shows all of it. The open board's is in the theme's gold, the
    /// others muted (both moved only as far as they need to read on the pasteboard).
    fn board_names(&self, p: &Painter, canvas: &CanvasView, rect: Rect, store: &Store, pal: &Palette, look: Look) {
        let list = super::boards::boards(store.doc());
        let Some(open) = list.iter().find(|b| b.open) else { return };
        let (muted, gold) = (crate::app::shell::contrast::ensure_contrast(pal.muted, pal.canvas_bg, 4.5), crate::app::shell::contrast::ensure_contrast(pal.chosen_bg, pal.canvas_bg, 4.5));
        let to_win = |x: f64, y: f64| canvas.doc_to_window((x - open.x, y - open.y), rect);
        let boxes: Vec<Rect> = list.iter().map(|b| Rect::from_points(&[to_win(b.x, b.y), to_win(b.x + b.w, b.y), to_win(b.x, b.y + b.h), to_win(b.x + b.w, b.y + b.h)])).collect();
        let high = fl_doc::boards::LABEL_PX as f32;
        let rooms = super::boards::name_rooms(&boxes, high);
        let pointer = p.ctx().pointer_latest_pos().filter(|at| rect.contains(*at));
        let mut pointed = None;
        for ((b, bx), room) in list.iter().zip(&boxes).zip(rooms) {
            let colour = if b.open { gold } else { muted };
            let text = if b.variation { format!("{} (variation)", b.name) } else { b.name.clone() };
            let strip = Rect::from_min_max(pos2(bx.left(), bx.top() - high), pos2(bx.right(), bx.top()));
            if pointer.is_some_and(|at| strip.contains(at)) {
                pointed = Some((text.clone(), colour, bx.left_top()));
            }
            // Too narrow for a letter and the dots: pointing at it still says which it is.
            if room < NAME_LEAST {
                continue;
            }
            let g = crate::app::shell::widgets::layout_fit(p, &text, font(look, 600, 12.0), colour, room, false);
            p.galley(pos2(bx.left(), bx.top() - 4.0 - g.size().y), g, colour);
        }
        if let Some((text, colour, at)) = pointed {
            let g = p.layout_no_wrap(text, font(look, 600, 12.0), colour);
            let r = Rect::from_min_size(pos2(at.x, at.y - 4.0 - g.size().y), g.size());
            p.rect_filled(r.expand2(vec2(4.0, 1.0)), 4.0, pal.canvas_bg);
            p.galley(r.min, g, colour);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pixel_grid(&self, p: &Painter, canvas: &CanvasView, rect: Rect, quad: &PageQuad, doc: (f64, f64), cell: f64, zoom: f64, ppp: f32, faint: Color32, turned: bool) {
        let (cols, rows) = ((doc.0 / cell).ceil() as i64, (doc.1 / cell).ceil() as i64);
        let stroke = Stroke::new(1.0, faded(faint, 0.4));
        // Turned, or looking through a camera: the lines turn and scale with the picture so they sit on the cells, cut to the page.
        if turned || canvas.layer_lens.is_some() {
            let lens = canvas.layer_lens.as_ref();
            let to_win = |a: (f64, f64)| canvas.doc_to_window(super::page_of_art(lens, a), rect);
            for (a, b) in cell_lines(cell, cols, rows) {
                if let Some([a, b]) = quad.clip(to_win(a), to_win(b)) {
                    p.line_segment([a, b], stroke);
                }
            }
            return;
        }
        // Straight: the lines sit on whole device pixels, only the part that shows.
        let origin = canvas.doc_to_window((0.0, 0.0), rect);
        let c = cell * zoom;
        let (i0, i1) = (((rect.left() - origin.x) as f64 / c).floor().max(0.0) as i64, (((rect.right() - origin.x) as f64 / c).ceil() as i64).min(cols));
        let (j0, j1) = (((rect.top() - origin.y) as f64 / c).floor().max(0.0) as i64, (((rect.bottom() - origin.y) as f64 / c).ceil() as i64).min(rows));
        let snap = |v: f32| ((v * ppp).round() + 0.5) / ppp;
        let (y0, y1, x0, x1) = (origin.y + (j0 as f64 * c) as f32, origin.y + (j1 as f64 * c) as f32, origin.x + (i0 as f64 * c) as f32, origin.x + (i1 as f64 * c) as f32);
        for i in i0..=i1 {
            let x = snap(origin.x + (i as f64 * c) as f32);
            p.line_segment([pos2(x, y0), pos2(x, y1)], stroke);
        }
        for j in j0..=j1 {
            let y = snap(origin.y + (j as f64 * c) as f32);
            p.line_segment([pos2(x0, y), pos2(x1, y)], stroke);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rulers(&mut self, ctx: &Context, rect: Rect, canvas: &mut CanvasView, store: &mut Store, pal: &Palette, look: Look, units: &str, dark: bool, doc: (f64, f64)) -> Out {
        let mut out = Out::default();
        let o = self.opts.get();
        let zoom = canvas.zoom();
        let dpi = store.doc().get("dpi").and_then(Value::as_f64).unwrap_or(96.0);
        let ink = guide_ink(dark);
        let origin = canvas.doc_to_window((0.0, 0.0), rect);
        // Where the pointer is, in the canvas's own points (None when it's away).
        self.pointer = ctx.pointer_latest_pos().filter(|p| rect.contains(*p));
        let guides: Vec<(bool, f64, Value)> = store.doc().get("guides").and_then(Value::as_array).into_iter().flatten().map(|g| (g.get("axis").and_then(Value::as_str) == Some("x"), g.get("at").and_then(Value::as_f64).unwrap_or(0.0), g.clone())).collect();
        let mut started: Option<(bool, Pos2)> = None;
        let mut moved: Option<Pos2> = None;
        let mut released = false;
        let m = look.metrics();
        for top in [true, false] {
            let r = if top { Rect::from_min_size(rect.min + vec2(RULER as f32, 0.0), vec2(rect.width() - RULER as f32, RULER as f32)) } else { Rect::from_min_size(rect.min + vec2(0.0, RULER as f32), vec2(RULER as f32, rect.height() - RULER as f32)) };
            if r.width() <= 0.0 || r.height() <= 0.0 {
                continue;
            }
            Area::new(Id::unique(if top { "ruler-top" } else { "ruler-left" })).order(Order::Middle).fixed_pos(r.min).constrain(false).show(ctx, |ui| {
                ui.set_clip_rect(r);
                let (_, resp) = ui.allocate_exact_size(r.size(), Sense::click_and_drag());
                let resp = resp.on_hover_cursor(if top { egui::CursorIcon::ResizeVertical } else { egui::CursorIcon::ResizeHorizontal });
                let resp = if self.drag.is_none() { resp.tip_full("Ruler", Some(if top { "Drag down from here to add a sideways guide. Drag a guide's marker back here to remove it." } else { "Drag across from here to add an up-and-down guide. Drag a guide's marker back here to remove it." }), &[]) } else { resp };
                let p = ui.painter().clone();
                p.rect_filled(r, 0.0, pal.panel);
                // The line between the ruler and the page.
                if top {
                    p.line_segment([pos2(r.left(), r.bottom() - 0.5), pos2(r.right(), r.bottom() - 0.5)], Stroke::new(1.0, pal.line));
                } else {
                    p.line_segment([pos2(r.right() - 0.5, r.top()), pos2(r.right() - 0.5, r.bottom())], Stroke::new(1.0, pal.line));
                }
                // Everything is worked out along the ruler: `at(v)` is where page position `v` falls, from the ruler's start.
                let (pan, len, extent) = if top { ((origin.x - rect.left()) as f64, r.width() as f64, doc.0) } else { ((origin.y - rect.top()) as f64, r.height() as f64, doc.1) };
                let at = |v: f64| pan + v * zoom - RULER;
                let (from, to) = ((RULER - pan) / zoom, (RULER + len - pan) / zoom);
                let ticks = ruler_ticks(from, to, zoom, units, dpi);
                // The page's own stretch, lightly marked.
                let (s0, s1) = (at(0.0).max(0.0), at(extent).min(len));
                let place = |along: f64, across: f64| if top { pos2(r.left() + along as f32, r.top() + across as f32) } else { pos2(r.left() + across as f32, r.top() + along as f32) };
                if s1 > s0 {
                    let band = if top { Rect::from_min_max(place(s0, 0.0), place(s1, RULER)) } else { Rect::from_min_max(place(s0, 0.0), place(s1, RULER)) };
                    p.rect_filled(band, 0.0, faded(pal.faint, 0.14));
                }
                let tick = |v: f64, from: f64, to: f64, c: Color32| {
                    let x = at(v).round() + 0.5;
                    p.line_segment([place(x, from), place(x, to)], Stroke::new(1.0, c));
                };
                for (v, half) in &ticks.minor {
                    tick(*v, RULER, RULER - if *half { 7.0 } else { 4.0 }, faded(pal.muted, 0.7));
                }
                for (v, _) in &ticks.major {
                    tick(*v, RULER, 2.0, pal.muted);
                }
                let f = font(look, 600, 9.5);
                for (v, label) in &ticks.major {
                    let x = at(*v).round();
                    let g = ctx.fonts_mut(|fonts| fonts.layout_no_wrap(label.clone(), f.clone(), pal.muted));
                    if top {
                        p.galley(place(x + 3.0, 2.0), g, pal.muted);
                    } else {
                        // Read bottom to top, like every left ruler.
                        let w = g.size().x;
                        p.add(egui::epaint::TextShape::new(place(x + 3.0 + w as f64, 2.0), g, pal.muted).with_angle(-std::f32::consts::FRAC_PI_2));
                    }
                }
                // Guide markers: little triangles where each guide crosses this ruler.
                if o.guides {
                    let drag = self.drag.clone();
                    let marker = |v: f64| {
                        let x = at(v);
                        let tri = vec![place(x - 4.0, RULER - 7.0), place(x + 4.0, RULER - 7.0), place(x, RULER)];
                        p.add(Shape::convex_polygon(tri, ink, Stroke::NONE));
                    };
                    for (is_x, v, g) in &guides {
                        if *is_x != top {
                            continue;
                        }
                        let v = match &drag {
                            Some(d) if d.existing && d.guide.get("id") == g.get("id") => d.at,
                            _ => Some(*v),
                        };
                        if let Some(v) = v {
                            marker(v);
                        }
                    }
                    if let Some(d) = &drag {
                        if !d.existing && d.axis_x == top {
                            if let Some(v) = d.at {
                                marker(v);
                            }
                        }
                    }
                }
                // Where the pointer is.
                if let Some(pt) = self.pointer {
                    let x = ((if top { pt.x - rect.left() } else { pt.y - rect.top() }) - RULER as f32).round() + 0.5;
                    p.line_segment([place(x as f64, 0.0), place(x as f64, RULER)], Stroke::new(1.0, pal.accent));
                }
                if resp.drag_started() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        started = Some((top, pos));
                    }
                }
                if resp.dragged() {
                    moved = ctx.pointer_latest_pos();
                }
                if resp.drag_stopped() {
                    released = true;
                }
            });
        }
        // The corner: the units, and a press for the next.
        let corner = Rect::from_min_size(rect.min, vec2(RULER as f32, RULER as f32));
        Area::new(Id::unique("ruler-corner")).order(Order::Middle).fixed_pos(corner.min).constrain(false).show(ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(corner.size(), Sense::click());
            let resp = resp.hand();
            let next = UNITS[(UNITS.iter().position(|u| u.0 == units).unwrap_or(0) + 1) % UNITS.len()];
            let label = UNITS.iter().find(|u| u.0 == units).map_or("Pixels", |u| u.1);
            let resp = resp.tip_full(&format!("Units: {label}"), Some(&format!("Press to show {} instead.", next.1.to_lowercase())), &[]);
            let p = ui.painter();
            p.rect_filled(corner, 0.0, if resp.hovered() { pal.hover_bg } else { pal.panel });
            p.line_segment([pos2(corner.right() - 0.5, corner.top()), pos2(corner.right() - 0.5, corner.bottom())], Stroke::new(1.0, pal.line));
            p.line_segment([pos2(corner.left(), corner.bottom() - 0.5), pos2(corner.right(), corner.bottom() - 0.5)], Stroke::new(1.0, pal.line));
            let g = ctx.fonts_mut(|f| f.layout_no_wrap(units.to_string(), font(look, 700, 9.0), if resp.hovered() { pal.text } else { pal.muted }));
            p.galley(corner.center() - g.size() / 2.0, g, pal.muted);
            if resp.clicked() {
                out.next_unit = Some(next.0.to_string());
            }
        });
        let _ = m;

        // Dragging guides out of (and back into) the rulers.
        let hit_at = |top: bool, pos: Pos2| -> Option<(bool, f64, Value)> {
            let along = if top { (pos.x - rect.left()) as f64 } else { (pos.y - rect.top()) as f64 };
            let pan = if top { (origin.x - rect.left()) as f64 } else { (origin.y - rect.top()) as f64 };
            let mut best = GRAB_PX;
            let mut hit = None;
            if o.guides {
                for (is_x, v, g) in &guides {
                    let d = (pan + v * zoom - along).abs();
                    if *is_x == top && d <= best {
                        best = d;
                        hit = Some((*is_x, *v, g.clone()));
                    }
                }
            }
            hit
        };
        if let Some((top, pos)) = started {
            if o.lock_guides {
                canvas.hint("Guides are locked. Unlock them from View > Guides, grids and perspective > Lock guides.");
            } else {
                let hit = hit_at(top, pos);
                if !o.guides {
                    Overlays::set(&self.opts, |v| v.guides = true);
                }
                let (axis_x, guide, at, existing) = match hit {
                    Some((axis_x, v, g)) => (axis_x, g, Some(v), true),
                    None => (!top, json!({"id": format!("g_{:x}", (ctx.input(|i| i.time) * 1e6) as u64), "axis": if top { "y" } else { "x" }, "at": 0}), None, false),
                };
                let label = match (&at, axis_x) {
                    (Some(v), x) => guide_label(x, Some(*v), units, dpi),
                    _ => "Drag onto the page to add a guide".to_string(),
                };
                self.drag = Some(GuideDrag { guide, at, existing, axis_x });
                self.readout = Some((pos, label));
            }
        }
        if let (Some(pos), Some(d)) = (moved, self.drag.as_mut()) {
            let local = pos - rect.min;
            let v = if local.x < RULER as f32 || local.y < RULER as f32 {
                None
            } else {
                let q = canvas.window_to_doc(pos, rect);
                let raw = if d.axis_x { q.0 } else { q.1 };
                // Tidied to what the unit shows, with the page's edges and middle pulling the guide onto them.
                let tidy = if units == "px" { raw.round() } else { to_px(round_in(px_to(raw, units, dpi), units), units, dpi) };
                let ext = if d.axis_x { [0.0, doc.0 / 2.0, doc.0] } else { [0.0, doc.1 / 2.0, doc.1] };
                let tol = 8.0 / zoom;
                Some(ext.iter().copied().filter(|e| (e - tidy).abs() <= tol).min_by(|a, b| (a - tidy).abs().partial_cmp(&(b - tidy).abs()).unwrap()).unwrap_or(tidy))
            };
            d.at = v;
            self.readout = Some((pos, guide_label(d.axis_x, v, units, dpi)));
        }
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if esc && self.drag.is_some() {
            self.drag = None;
            self.readout = None;
        } else if released {
            if let Some(d) = self.drag.take() {
                land(store, &d);
            }
            self.readout = None;
        }
        if let Some((pos, text)) = &self.readout {
            Area::new(Id::unique("ruler-readout")).order(Order::Foreground).fixed_pos(*pos + vec2(14.0, 14.0)).interactable(false).show(ctx, |ui| {
                let g = ctx.fonts_mut(|f| f.layout_no_wrap(text.clone(), font(look, 700, look.metrics().fs_small), pal.text));
                let r = Rect::from_min_size(ui.cursor().min, g.size() + vec2(16.0, 6.0));
                ui.allocate_rect(r, Sense::hover());
                let p = ui.painter();
                p.add(crate::app::shell::widgets::shadow_shape(r, r.height() / 2.0, &pal.shadow_small));
                p.rect_filled(r, CornerRadius::same((r.height() / 2.0).round() as u8), pal.raised);
                p.rect_stroke(r, CornerRadius::same((r.height() / 2.0).round() as u8), Stroke::new(1.0, pal.line), StrokeKind::Inside);
                p.galley(r.min + vec2(8.0, 3.0), g, pal.text);
            });
            ctx.request_repaint();
        }
        out
    }
}

fn guide_label(axis_x: bool, v: Option<f64>, units: &str, dpi: f64) -> String {
    match v {
        None => "Let go to remove".to_string(),
        Some(v) => format!("{} {} {}", if axis_x { "Across" } else { "Down" }, show_number(px_to(v, units, dpi), units), units),
    }
}

/// Lands the dragged guide: added, moved, or (dropped on a ruler) removed. One undo step (`endGuideDrag`).
fn land(store: &mut Store, d: &GuideDrag) {
    if !d.existing && d.at.is_none() {
        return;
    }
    let old = d.guide.get("at").and_then(Value::as_f64);
    let at = d.at.and_then(|a| guide_drop(a, false));
    if d.existing && d.at.is_some() && at == old {
        return;
    }
    let label = if d.at.is_none() { "Remove guide" } else if d.existing { "Move guide" } else { "Add guide" };
    let current: Vec<Value> = store.doc().get("guides").and_then(Value::as_array).cloned().unwrap_or_default();
    let next = with_guide(&current, &d.guide, at);
    store.update(label, |draft| {
        draft.put_key(&[], "guides", if next.is_empty() { None } else { Some(Value::Array(next.clone())) });
    }, Default::default());
}

/// A line between two window points with an axis-aligned one put on a whole device pixel, so it is one crisp pixel wide and not two faint ones.
fn crisp(a: Pos2, b: Pos2, ppp: f32) -> [Pos2; 2] {
    let snap = |v: f32| ((v * ppp).floor() + 0.5) / ppp;
    if (a.x - b.x).abs() < 1e-3 {
        let x = snap(a.x);
        [pos2(x, a.y), pos2(x, b.y)]
    } else if (a.y - b.y).abs() < 1e-3 {
        let y = snap(a.y);
        [pos2(a.x, y), pos2(b.x, y)]
    } else {
        [a, b]
    }
}

/// A guide runs on past the page, as far as the window's edges at any sensible zoom, through the view's turn and the camera.
#[allow(clippy::too_many_arguments)]
fn guide_line(p: &Painter, canvas: &CanvasView, rect: Rect, axis_x: bool, at: f64, doc: (f64, f64), stroke: Stroke, dashed: bool) {
    let (a, b) = super::through::guide_ends(axis_x, at, doc.0, doc.1);
    let [a, b] = crisp(canvas.art_to_window(a, rect), canvas.art_to_window(b, rect), p.ctx().pixels_per_point());
    if dashed {
        p.add(Shape::dashed_line(&[a, b], stroke, 4.0, 3.0));
    } else {
        p.line_segment([a, b], stroke);
    }
}

/// The size of a pixel cell on the picked layer, if it is a pixel layer.
fn active_pixel_size(store: &Store) -> Option<f64> {
    let id = store.ui().active_layer_id.as_deref()?;
    let l = store.doc().get("layers")?.as_array()?.iter().find(|l| l.get("id").and_then(Value::as_str) == Some(id))?;
    if l.get("kind").and_then(Value::as_str) != Some("pixel") {
        return None;
    }
    l.get("pixelSize").and_then(Value::as_f64).filter(|s| *s >= 1.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_boards_name_stops_where_the_next_one_starts() {
        use crate::app::canvas::boards::name_rooms;
        let r = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), vec2(48.0, 48.0));
        // Two level, one far below, and one whose picture sits beside the first two's names.
        assert_eq!(name_rooms(&[r(0.0, 100.0), r(52.0, 100.0), r(20.0, 300.0)], 22.0), vec![46.0, f32::INFINITY, f32::INFINITY]);
        assert_eq!(name_rooms(&[r(0.0, 100.0), r(200.0, 60.0)], 22.0), vec![194.0, f32::INFINITY]);
        // Listed in any order, and never less than nothing.
        assert_eq!(name_rooms(&[r(3.0, 0.0), r(0.0, 0.0)], 22.0), vec![f32::INFINITY, 0.0]);
    }

    #[test]
    fn a_vanishing_point_is_grabbed_by_its_handle_and_a_bit_more() {
        let pts = [(100.0, 50.0), (300.0, 50.0)];
        assert_eq!(point_at(&pts, (104.0, 52.0), 1.0), Some(0));
        assert_eq!(point_at(&pts, (300.0, 59.0), 1.0), Some(1));
        assert_eq!(point_at(&pts, (200.0, 50.0), 1.0), None);
        // Zoomed in the handle is as big on screen, so it covers less of the page.
        assert_eq!(point_at(&pts, (104.0, 50.0), 4.0), None);
    }

    #[test]
    fn the_other_point_follows_the_horizon_unless_shift_tilts_it() {
        let pts = [(100.0, 50.0), (300.0, 50.0)];
        assert_eq!(move_vanishing(&pts, 0, (120.0, 70.0), false), vec![(120.0, 70.0), (300.0, 70.0)]);
        assert_eq!(move_vanishing(&pts, 1, (310.0, 20.0), true), vec![(100.0, 50.0), (310.0, 20.0)]);
        assert_eq!(move_vanishing(&pts[..1], 0, (5.0, 6.0), false), vec![(5.0, 6.0)]);
    }

    use super::*;

    #[test]
    fn the_options_round_trip_and_repair() {
        let o = ViewOpts { rulers: true, grid: Grid::Iso, grid_size: 24.0, iso_30: true, guides: false, lock_guides: true, pixel_grid: false, tile_mode: false, perspective: true, ..Default::default() };
        assert_eq!(ViewOpts::from_json(&o.to_json()), o);
        assert_eq!(ViewOpts::from_json(&json!({"grid": "nonsense", "gridSize": 99999, "rulers": "yes"})), ViewOpts::default());
    }

    #[test]
    fn grid_steps_keep_lines_apart() {
        assert_eq!(grid_step(32.0, 1.0, 6.0), 1.0);
        assert_eq!(grid_step(2.0, 1.0, 6.0), 3.0);
        assert!(grid_step(0.0, 1.0, 6.0) > 1000.0);
    }

    #[test]
    fn an_iso_grid_covers_the_box_with_lines_that_stay_inside() {
        let lines = iso_lines_in(32.0, 0.5, (0.0, 0.0, 200.0, 100.0));
        assert!(lines.len() > 10);
        for ((ax, ay), (bx, by)) in &lines {
            assert!(*ax >= -1e-6 && *bx <= 200.0 + 1e-6 && *ay >= -1e-6 && *by <= 100.0 + 1e-6 && *ay <= 100.0 + 1e-6 && *by >= -1e-6, "{lines:?}");
        }
        assert!(iso_lines_in(0.0, 0.5, (0.0, 0.0, 10.0, 10.0)).is_empty());
    }

    #[test]
    fn a_guide_lands_as_one_step() {
        let mut st = Store::new(json!({"id": "d", "width": 100, "height": 100, "layers": [], "drawings": {}}));
        let d = GuideDrag { guide: json!({"id": "g1", "axis": "x", "at": 0}), at: Some(40.0), existing: false, axis_x: true };
        land(&mut st, &d);
        assert_eq!(st.doc()["guides"].as_array().unwrap().len(), 1);
        assert_eq!(st.doc()["guides"][0]["at"].as_f64(), Some(40.0));
        // Moved, then dropped back on the ruler.
        land(&mut st, &GuideDrag { guide: json!({"id": "g1", "axis": "x", "at": 40.0}), at: Some(55.0), existing: true, axis_x: true });
        assert_eq!(st.doc()["guides"][0]["at"].as_f64(), Some(55.0));
        land(&mut st, &GuideDrag { guide: json!({"id": "g1", "axis": "x", "at": 55.0}), at: None, existing: true, axis_x: true });
        assert!(st.doc().get("guides").is_none());
    }
}
