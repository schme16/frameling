//! The canvas: opening a file, drawing the current frame on the GPU, the view (pan, zoom, turn), the backdrop and page, the onion
//! skin and playing. One file per part; `main.rs` only wires it in.
//!
//! `CanvasView` is the part that sits in a window: give it the area and the store and it handles the wheel, the pointer and the
//! keys, keeps the view where the person put it, and shows the picture. The commands it answers to are in `commands.rs`.

// The canvas's parts are used by the rest of the app as it arrives (the palette, the menus, the timeline), so some are not called yet.
#![allow(dead_code)]

pub mod args;
pub mod backdrop;
pub mod boards;
pub mod chip;
pub mod commands;
pub mod compose;
pub mod ctl;
pub mod dab_overlay;
pub mod extras;
pub mod grid_settings;
pub mod keys;
pub mod live_blend;
pub mod load;
pub mod perf_doc;
pub mod onion;
pub mod overlays;
pub mod playback;
pub mod ruler_ticks;
pub mod surface;
pub mod surround;
pub mod through;
pub mod turn;
pub mod view;
pub mod wheel;
pub mod zoom_hold;

#[cfg(test)]
mod testutil;

use backdrop::CanvasColours;
use commands::{Act, Queue, Shared};
use compose::{build_canvas_scene, CanvasFrame, ViewSettings};
use ctl::{DocSize, ViewCtl, Viewport};
use crate::app::draw::Live;
use fl_doc::store::{LightTable, Store, UiPatch};
use fl_render::Leave;
use playback::{PlayState, Playback};
use std::collections::HashSet;
use std::rc::Rc;
use surface::Surface;
use turn::{box_offset, drag_angle, flipped, is_turned, turn_angle_for, turn_box, turned_by, unturn_vector, window_to_box, Turn, NO_TURN};
use view::{zoom_about, Pt, View};
use zoom_hold::ZoomHold;
use wheel::{alt_press_moved, AltPress, NotchLearner, SpaceTap, WheelCtrl, WheelEventLike, WheelIntent, WheelLike, WheelMode, WheelStream, ZoomSpeed};

/// A drag that is in progress.
#[derive(Clone, Copy, Debug)]
enum Gesture {
    /// Moving the page: where the pointer started and where the pan was.
    Pan { button: egui::PointerButton, start: egui::Pos2, pan_x: f64, pan_y: f64 },
    /// Turning the view about the middle of the window.
    Turn { button: egui::PointerButton, from: f64, swung: f64, start: Turn },
    /// Alt is down on a free tool: it turns the view once the pointer has gone past the slop (until then it could be a click).
    AltWait { start: egui::Pos2 },
}

/// What one picture of the canvas depended on, so it is only drawn again when one of them changes.
#[derive(Clone, Debug, PartialEq)]
struct DrawKey {
    version: u64,
    loads: u64,
    size: (u32, u32),
    dpr: u32,
    turn: (u64, bool),
    settings: ViewSettings,
    colours: CanvasColours,
    traced: Vec<String>,
    /// While the eraser is at work: which picture of its shapes this is (0 otherwise).
    erased: u64,
    grey: bool,
}

/// How the last draws went, for the stats line and for measuring.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    /// Building the ops, in ms.
    pub scene_ms: f64,
    /// Encoding and submitting them to the card, in ms.
    pub draw_ms: f64,
    /// Pictures drawn so far.
    pub drawn: u64,
    /// Operations in the last picture's scene.
    pub ops: usize,
    /// How long after the canvas was made its first picture was on the card, in ms (starting the renderer is most of it).
    pub first_ms: f64,
    /// The live stroke's picture: building its ops and drawing them, in ms, and how many times it was drawn.
    pub live_scene_ms: f64,
    pub live_draw_ms: f64,
    pub live_drawn: u64,
    /// Making the live shapes from the pen's points, in ms (set by the host as the line grows; for `FRAMELING_LIVE_TRACE`).
    pub live_make_ms: f64,
}

/// `FRAMELING_LIVE_TRACE=1` with `--stats`: one line per live picture with the stroke's length and what making it took.
fn live_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("FRAMELING_LIVE_TRACE").is_some())
}

/// The matrix the tool in hand works through (`CanvasView::lens`): the camera's, when the canvas looks through one, after the picked
/// layer's placement, unless the tool works on the page as a whole (`stage`).
pub fn tool_lens(store: &Store, through: bool, stage: bool) -> Option<fl_doc::symbols::Mat> {
    let ui = store.ui();
    let layer = ui.active_layer_id.as_deref();
    let camera = fl_doc::camera::tool_camera(store.doc(), ui.frame, layer, &ui.tool, through);
    with_placement(camera, if stage { None } else { fl_doc::rig::overlay_matrix(store.doc(), layer, ui.frame, &ui.tool) })
}

/// The tool's matrix with the picked layer's placement (a drawing moved with Ctrl+Alt+arrows, or carried by a bone) taken in first, so the
/// pen lands on the art where you see it and the tool's marks sit on it (`overlayMatrix` in the old app).
pub fn with_placement(camera: Option<fl_doc::symbols::Mat>, placement: Option<fl_doc::symbols::Mat>) -> Option<fl_doc::symbols::Mat> {
    match (camera, placement) {
        (Some(c), Some(p)) => Some(fl_doc::symbols::mul(&c, &p)),
        (None, p) => p,
        (c, None) => c,
    }
}

pub struct CanvasView {
    pub ctl: ViewCtl,
    pub turn: Turn,
    pub settings: ViewSettings,
    pub colours: CanvasColours,
    /// Layers a drawing is being started on over the ghost (the empty frame ghost stays for them).
    pub traced: HashSet<String>,
    /// The matrix that carries the picked layer's art to where the page shows it: the layer's own placement (moved with Ctrl+Alt+arrows, or
    /// carried by a bone), then the camera when the canvas looks through one (`tool_lens`).
    /// The pen's points go back through it (`window_to_art`) and the tools' marks forward (`art_to_window`). The host sets it each frame.
    pub lens: Option<fl_doc::symbols::Mat>,
    /// The picked layer's own camera (`camera::canvas_layer_camera`), which the pixel grid goes through: the same as `lens` except for the
    /// stage tools, which take the plain camera for their marks while the grid stays on the layer.
    pub layer_lens: Option<fl_doc::symbols::Mat>,
    /// The tool in hand works on the page as a whole this frame, not on the picked layer's art (several layers moved together), so a
    /// moved layer's placement stays out of `lens`. The host sets it each frame.
    pub stage: bool,
    /// Left drag moves the page (the Hand tool). Until the tools are here there is nothing else for it to do.
    pub hand_tool: bool,
    pub wheel_mode: WheelMode,
    pub wheel_ctrl: WheelCtrl,
    pub zoom_speed: ZoomSpeed,
    /// A quick tap of Space plays or pauses (the `canvas.spaceTap` answer `play`); off, only holding it to pan does anything.
    pub space_tap_plays: bool,
    /// A tool has something open that Enter finishes (a lasso, a pen path), so Enter is not Play this frame.
    pub enter_held: bool,
    /// A text box had the keyboard when the frame began: a key it finishes with (Enter in a search box) is still the box's, even though
    /// the box has let go by the time the canvas looks. Set by the host at the start of each frame.
    pub typing_at_start: bool,
    /// A question, a dialog, the palette or a menu is open over the page (the shell's `overlay_up`): the keys are its own, so Enter on
    /// a question's OK does not also play the animation. The canvas is drawn before the sheet, so it can't wait for the sheet to take
    /// the key. Set by the host each frame.
    pub overlay_up: bool,
    /// A pen is at the tablet: a middle-button press is its button's copy, which the pen's own settings already act on, so it doesn't
    /// pan as well (it panned and picked a colour at once).
    pub pen_near: bool,
    /// The person's own shortcuts, over the defaults.
    pub overrides: fl_doc::keys::Overrides,
    pub stats: Stats,
    /// Asked for the Open dialog: the host shows it.
    pub wants_open: bool,
    /// What the picture could not draw yet, in plain words (effects, text and particles come later).
    pub unsupported: Vec<String>,
    /// Paper tooth pictures were put off to a later frame (`fl_render::tooth`), so the picture is drawn again until they are sharp.
    tooth_settling: bool,
    /// While the zoom moves and the sharp pictures catch up, the whole overview stays up and is swapped for the sharp pictures in one
    /// frame (`fl_render::tooth::set_hold`), so lines do not pop in a few at a time.
    zoom_hold: ZoomHold,
    /// Show the drawing times in the corner.
    pub stats_visible: bool,
    /// The clip picked in the timeline: playing, and First and Last frame, keep to it. The host sets it each frame.
    pub clip_id: Option<String>,
    shared: Rc<Shared>,
    queue: Queue,
    wheel: WheelStream,
    gesture: Option<Gesture>,
    space: SpaceTap,
    space_down: bool,
    playback: Playback,
    /// The performance settings (the frame rate limit lives here) and when playback last put a new frame up.
    perf: crate::app::perf::PerfSettings,
    shown_at: f64,
    surface: Option<Surface>,
    problem: Option<String>,
    drawn: Option<DrawKey>,
    /// The window's size (points) and where the turn box sits against it, as the last layout left them.
    win: (f64, f64),
    box_off: Pt,
    last_dpr: f64,
    last_turn: Turn,
    doc_id: String,
    loads: u64,
    hint: Option<(String, f64)>,
    now_ms: f64,
    made: std::time::Instant,
    /// What is being drawn right now (`set_live`), and which picture of it this is.
    live: Option<Live>,
    live_ver: u64,
    live_key: Option<(u64, u64, (u32, u32))>,
    /// The document with the eraser's shapes in it, made once for a rub-out.
    erased_doc: Option<serde_json::Value>,
    /// The Go greyscale dare is on: the picture is drawn through a grey filter.
    grey: bool,
    /// Which move the picked part's page (`erased_doc`) was made for.
    moved_gen: Option<u64>,
    /// What the spare picture of the page (the page without the shapes a move is about to carry, drawn ahead) was made for.
    spare_key: Option<DrawKey>,
    /// Frames shown so far, and the one the page was last drawn in (ahead-of-time work waits for a frame the page was not drawn in).
    frame_no: u64,
    page_built_at: u64,
    /// A move just let go: its slid picture stays one more frame, so the frame of the release has the edit to do and not the whole page too.
    hold_left: u8,
    /// The document's version when the move began, to tell a landing from a cancel.
    moved_at: u64,
    /// When the newest pen sample behind what is on screen arrived (`pen::sample::clock`), and what it came to once the card had it.
    pub live_latency: Option<LiveLatency>,
    pen_arrived: Option<f64>,
    live_tex: Option<egui::TextureId>,
    /// The pixel brush's stroke on the card, tile by tile.
    pub dab_overlay: dab_overlay::DabOverlay,
    /// A pixel stroke that has run onto other boards: each part's tiles, and how far its board is from the open one (`set_extra_live`).
    extras: Vec<(crate::app::draw::dab::DabLive, (f64, f64))>,
    extra_key: u64,
    extra_overlays: Vec<dab_overlay::DabOverlay>,
    /// Where the live picture sits in the window's picture (its corner, in device pixels) and how big that picture is.
    live_at: ((i32, i32), (u32, u32)),
    live_size: (u32, u32),
}

/// How long the pen took to reach the card: from a sample arriving in the queue to the live picture being on the card, in ms.
#[derive(Clone, Copy, Debug, Default)]
pub struct LiveLatency {
    pub ms: f64,
    pub worst_ms: f64,
    pub frames: u64,
    pub total_ms: f64,
}

impl Default for CanvasView {
    fn default() -> Self {
        CanvasView::new()
    }
}

impl CanvasView {
    pub fn new() -> CanvasView {
        CanvasView {
            ctl: ViewCtl::default(),
            turn: NO_TURN,
            settings: ViewSettings::default(),
            colours: CanvasColours::default(),
            traced: HashSet::new(),
            lens: None,
            layer_lens: None,
            stage: false,
            hand_tool: true,
            wheel_mode: WheelMode::Zoom,
            wheel_ctrl: WheelCtrl::Same,
            zoom_speed: ZoomSpeed::Normal,
            space_tap_plays: true,
            enter_held: false,
            typing_at_start: false,
            overlay_up: false,
            pen_near: false,
            overrides: Default::default(),
            stats: Stats::default(),
            wants_open: false,
            unsupported: Vec::new(),
            tooth_settling: false,
            zoom_hold: ZoomHold::default(),
            stats_visible: false,
            clip_id: None,
            shared: Rc::new(Shared::default()),
            queue: Default::default(),
            wheel: WheelStream::new(NotchLearner::default()),
            gesture: None,
            space: SpaceTap::default(),
            space_down: false,
            playback: Playback::default(),
            perf: Default::default(),
            shown_at: 0.0,
            surface: None,
            problem: None,
            drawn: None,
            win: (0.0, 0.0),
            box_off: Pt::default(),
            last_dpr: 0.0,
            last_turn: NO_TURN,
            doc_id: String::new(),
            loads: u64::MAX,
            hint: None,
            now_ms: 0.0,
            made: std::time::Instant::now(),
            live: None,
            live_ver: 0,
            live_key: None,
            erased_doc: None,
            grey: false,
            moved_gen: None,
            spare_key: None,
            frame_no: 0,
            page_built_at: 0,
            hold_left: 0,
            moved_at: 0,
            live_latency: None,
            pen_arrived: None,
            live_tex: None,
            dab_overlay: Default::default(),
            extras: Vec::new(),
            extra_key: 0,
            extra_overlays: Vec::new(),
            live_at: ((0, 0), (1, 1)),
            live_size: (1, 1),
        }
    }

    /// Puts the canvas's commands in the registry, so the palette and the menus have them.
    pub fn register(&self, reg: &fl_doc::registry::Registry) {
        commands::register(reg, &self.queue, &self.shared);
    }

    /// The things the camera commands need of the canvas: where to leave what they ask, and what they read their ticks from.
    pub fn handles(&self) -> (commands::Queue, Rc<commands::Shared>) {
        (self.queue.clone(), self.shared.clone())
    }

    /// Asks for a command to be carried out on the next frame (what a palette or menu does through the registry).
    pub fn run(&self, act: Act) {
        self.queue.borrow_mut().push(act);
    }

    /// What is being drawn right now, and which picture of it this is (for a live review to mirror).
    pub fn live_ink(&self) -> (Option<&Live>, u64) {
        (self.live.as_ref(), self.live_ver)
    }

    /// A repeating clip came round to its start again on the last tick (the clip flow takes its "at the end" arrows then).
    pub fn came_round(&self) -> bool {
        self.playback.came_round
    }

    /// The performance settings (from Preferences), and whether a quick scrub is under way right now.
    pub fn set_perf(&mut self, p: crate::app::perf::PerfSettings, scrubbing: bool) {
        self.perf = p;
        let rough = p.quick_scrub && scrubbing;
        if self.settings.rough != rough {
            self.settings.rough = rough;
        }
    }

    pub fn adapter(&self) -> Option<&str> {
        self.surface.as_ref().map(Surface::adapter)
    }

    /// A short friendly message near the canvas.
    pub fn hint(&mut self, text: impl Into<String>) {
        self.hint = Some((text.into(), self.now_ms + 3200.0));
    }

    /// A hint that stays up long enough to read a sentence or two.
    pub fn hint_long(&mut self, text: impl Into<String>) {
        self.hint = Some((text.into(), self.now_ms + 8000.0));
    }

    /// The parts of a pixel stroke that have run onto other boards, shown over those boards as the open board's own part is. Set before `set_live`.
    pub fn set_extra_live(&mut self, extras: Vec<(crate::app::draw::dab::DabLive, (f64, f64))>) {
        self.extra_key = extras.iter().fold(0u64, |k, (s, _)| k.wrapping_mul(31).wrapping_add(std::rc::Rc::as_ptr(s) as usize as u64 & 0xffff_ffff));
        self.extras = extras;
    }

    /// What the tools are drawing right now, for the canvas to show over the page (`version` moves when it changed). `arrived` is when
    /// the newest pen sample behind it reached the queue, for measuring how long the pen takes to show.
    pub fn set_live(&mut self, live: Option<Live>, version: u64, store: &Store, arrived: Option<f64>) {
        match &live {
            Some(Live::Erased { drawing_id, shapes }) => {
                if version != self.live_ver || self.erased_doc.is_none() {
                    let doc = self.erased_doc.get_or_insert_with(|| store.doc().clone());
                    if let Some(d) = fl_format::packed::drawing_mut(doc, drawing_id.as_str()) {
                        d["shapes"] = serde_json::Value::Array(shapes.clone());
                    }
                }
            }
            // Kept pixel text being typed into: the page without it, made again only when the document changes.
            Some(Live::TextOut { drawing_id, text_id }) => {
                let key = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    (store.doc_version, drawing_id, text_id).hash(&mut h);
                    h.finish()
                };
                if self.moved_gen != Some(key) || self.erased_doc.is_none() {
                    let mut doc = store.doc().clone();
                    if let Some(serde_json::Value::Array(texts)) = fl_format::packed::drawing_mut(&mut doc, drawing_id.as_str()).and_then(|d| d.get_mut("texts")) {
                        texts.retain(|t| t.get("id").and_then(serde_json::Value::as_str) != Some(text_id.as_str()));
                    }
                    self.erased_doc = Some(doc);
                    self.moved_gen = Some(key);
                }
            }
            // A tile map being painted: the page with the map's cells as the tool has them so far.
            Some(Live::Cells { layer_id, drawing_id, frame, columns, rows, cells }) => {
                if version != self.live_ver || self.erased_doc.is_none() {
                    let mut doc = store.doc().clone();
                    live_cells(&mut doc, layer_id, drawing_id.as_deref(), *frame, *columns, *rows, cells);
                    self.erased_doc = Some(doc);
                }
            }
            // A picked part of a merged shape being moved: the drawing as it is once the part is lifted out, made once for the move.
            Some(Live::Moved { drawing_id, serial, page: Some(page), .. }) => {
                if self.moved_gen != Some(*serial) || self.erased_doc.is_none() {
                    let mut doc = store.doc().clone();
                    if let Some(d) = fl_format::packed::drawing_mut(&mut doc, drawing_id.as_str()) {
                        d["shapes"] = serde_json::Value::Array(page.to_vec());
                    }
                    self.erased_doc = Some(doc);
                    self.moved_gen = Some(*serial);
                }
            }
            // A pixel edit that replaces pixels shows the whole drawing itself (its tiles), so the page is made once without that drawing.
            Some(Live::Dab(sess)) if sess.borrow().hide.is_some() => {
                let key = (std::rc::Rc::as_ptr(sess) as usize as u64).wrapping_add(self.extra_key);
                if self.moved_gen != Some(key) || self.erased_doc.is_none() {
                    let mut doc = store.doc().clone();
                    for (hide, words) in std::iter::once(sess).chain(self.extras.iter().map(|(x, _)| x)).filter_map(|x| x.borrow().hide.clone().map(|h| (h, x.borrow().words_out.clone()))) {
                        if let Some(d) = fl_format::packed::drawing_mut(&mut doc, hide.as_str()) {
                            d["width"] = serde_json::json!(0);
                            d["height"] = serde_json::json!(0);
                            // Words being moved are in the tiles, where they are now.
                            if let Some(serde_json::Value::Array(texts)) = d.get_mut("texts").filter(|_| !words.is_empty()) {
                                texts.retain(|t| !t.get("id").and_then(serde_json::Value::as_str).is_some_and(|i| words.iter().any(|w| w == i)));
                            }
                        }
                    }
                    self.erased_doc = Some(doc);
                    self.moved_gen = Some(key);
                }
            }
            _ => {
                // A move needs no copy of the document: the page is drawn leaving its shapes out (`picture`), once for the whole move.
                self.erased_doc = None;
                self.moved_gen = None;
            }
        }
        // A plain move let go (and landed): keep its slid picture on show for one more frame, so this frame does the edit and the next
        // draws the whole page again, where one frame did both.
        let landed = matches!(&self.live, Some(Live::Moved { shift: Some(_), page: None, .. })) && live.is_none() && store.doc_version != self.moved_at;
        if matches!(&live, Some(Live::Moved { .. })) && !matches!(&self.live, Some(Live::Moved { .. })) {
            self.moved_at = store.doc_version;
        }
        if landed && self.surface.is_some() {
            self.hold_left = 1;
            self.live_ver = version;
            return;
        }
        self.hold_left = 0;
        if version != self.live_ver {
            self.pen_arrived = arrived.or(self.pen_arrived);
        }
        self.live = live;
        self.live_ver = version;
    }

    // ---------------------------------------------------------------- the view, kept in the store

    fn doc_size(store: &Store) -> DocSize {
        DocSize::of(store.doc())
    }

    /// Writes the view to the store when it moved, so everything that reads `ui.zoom` and the pan sees it.
    fn push_view(&self, store: &mut Store) {
        let ui = store.ui();
        let v = self.ctl.view;
        if ui.zoom != v.zoom || ui.pan_x != v.pan_x || ui.pan_y != v.pan_y {
            store.set_ui(UiPatch { zoom: Some(v.zoom), pan_x: Some(v.pan_x), pan_y: Some(v.pan_y), ..Default::default() });
        }
    }

    fn pull_view(&mut self, store: &Store) {
        let ui = store.ui();
        self.ctl.view = View { zoom: ui.zoom, pan_x: ui.pan_x, pan_y: ui.pan_y };
    }

    /// The window changed size or scale, or the view was turned: lays out the box the picture is in. A turn keeps the zoom (as
    /// turning a sheet on a desk would) rather than refitting.
    fn relayout(&mut self, store: &mut Store, turning: bool) {
        let t = self.turn;
        let bx = turn_box(self.win.0, self.win.1, &t);
        let off = box_offset(self.win.0, self.win.1, &t);
        // A turn or a flip keeps the picture where it is: the box grew or shrank about its centre, so the pan follows.
        let keep = Pt { x: off.x - self.box_off.x, y: off.y - self.box_off.y };
        self.box_off = off;
        self.ctl.vp = Viewport { w: bx.0, h: bx.1, dpr: self.last_dpr, room: is_turned(&t).then_some(view::TurnRoom { w: self.win.0, h: self.win.1, angle: t.angle }) };
        self.pull_view(store);
        if keep.x != 0.0 || keep.y != 0.0 {
            self.ctl.view.pan_x += keep.x;
            self.ctl.view.pan_y += keep.y;
        }
        if self.ctl.is_auto_fit() && !turning {
            let doc = Self::doc_size(store);
            self.ctl.fit(true, &doc);
        }
        self.push_view(store);
    }

    /// For the audience dares (`stream/view.rs`): turn the page, between frames.
    pub fn dare_turn(&mut self, store: &mut Store, t: Turn) {
        self.set_turn(store, t);
    }

    /// For the audience dares: drain the colour from the drawing area (the page and the stroke being drawn), or give it back. The
    /// panels are left alone, as today's `grayscale` filter on the drawing area leaves them.
    pub fn dare_grey(&mut self, on: bool) {
        if self.grey != on {
            self.grey = on;
            self.drawn = None;
            self.spare_key = None;
            self.live_key = None;
        }
    }

    /// Looks through the camera, or stops (the canvas shows what the camera sees, and every tool works through it).
    pub fn set_through_camera(&mut self, on: bool) {
        if self.settings.through_camera != on {
            self.settings.through_camera = on;
            self.shared.settings.set(self.settings);
        }
    }

    /// Whether the dare has the drawing area in greys.
    pub fn is_grey(&self) -> bool {
        self.grey
    }

    /// For the audience dares: change the zoom and pan, between frames.
    pub fn dare_view(&mut self, store: &mut Store, f: impl FnOnce(&mut ViewCtl, &DocSize)) {
        self.pull_view(store);
        let doc = Self::doc_size(store);
        f(&mut self.ctl, &doc);
        self.push_view(store);
    }

    fn set_turn(&mut self, store: &mut Store, t: Turn) {
        let next = Turn { angle: turn::norm_angle(t.angle), flip: t.flip };
        if next == self.turn {
            return;
        }
        self.turn = next;
        self.shared.turn.set(next);
        self.relayout(store, true);
    }

    /// Takes the camera's matrices for what is picked now: the tool's (`lens`) and the layer's (`layer_lens`). Both are none unless the canvas
    /// looks through the camera.
    pub fn sync_lens(&mut self, store: &Store) {
        let ui = store.ui();
        let through = compose::through_camera(&self.settings, ui.playing);
        let layer = ui.active_layer_id.as_deref();
        self.lens = tool_lens(store, through, self.stage);
        self.layer_lens = fl_doc::camera::canvas_layer_camera(store.doc(), ui.frame, layer, through);
    }

    /// A window position to the document's own pixels, as a tool sees it (the pen's samples come this way). `rect` is the canvas's
    /// area in the window.
    pub fn window_to_doc(&self, p: egui::Pos2, rect: egui::Rect) -> (f64, f64) {
        let q = self.rel(p, rect);
        let d = view::screen_to_doc(&self.ctl.view, q.x, q.y);
        (d.x, d.y)
    }

    /// Which of tile mode's eight copies round the drawing a window position is in (1 to 9 like the 3 x 3 view, never 5): none when tile
    /// mode is off, while looking through a camera, or in the middle tile.
    pub fn tile_slot_at(&self, store: &Store, p: egui::Pos2, rect: egui::Rect) -> Option<u8> {
        if !self.ctl.tile || compose::through_camera(&self.settings, store.ui().playing) {
            return None;
        }
        let d = self.window_to_doc(p, rect);
        let doc = store.doc();
        fl_doc::tiles::slots::slot_of_point(d.0, d.1, fl_doc::jv::f_or(doc, "width", 0.0), fl_doc::jv::f_or(doc, "height", 0.0))
    }

    /// A window position to the picked layer's art, as a tool sees the pen: the page point under it, taken back through the camera
    /// when the canvas looks through one (`engine.toDocPoint`, with `overlayCamera`). The same as `window_to_doc` with no camera.
    pub fn window_to_art(&self, p: egui::Pos2, rect: egui::Rect) -> (f64, f64) {
        let d = self.window_to_doc(p, rect);
        art_of_page(self.lens.as_ref(), d)
    }

    /// A point of the picked layer's art to where it is in the window: the other way round, for the marks a tool draws over the page.
    pub fn art_to_window(&self, art: (f64, f64), rect: egui::Rect) -> egui::Pos2 {
        self.doc_to_window(page_of_art(self.lens.as_ref(), art), rect)
    }

    /// A document point to where it is in the window: the other way round.
    pub fn doc_to_window(&self, doc: (f64, f64), rect: egui::Rect) -> egui::Pos2 {
        let b = view::doc_to_screen(&self.ctl.view, doc.0, doc.1);
        let (bw, bh) = turn_box(self.win.0, self.win.1, &self.turn);
        let v = turn::turn_vector(&self.turn, b.x - bw / 2.0, b.y - bh / 2.0);
        egui::pos2(rect.min.x + (self.win.0 / 2.0 + v.x) as f32, rect.min.y + (self.win.1 / 2.0 + v.y) as f32)
    }

    /// Space is held: the pen moves the page instead of drawing.
    pub fn space_held(&self) -> bool {
        self.space_down
    }

    /// Screen pixels per document pixel.
    pub fn zoom(&self) -> f64 {
        self.ctl.view.zoom
    }

    /// A pointer position in the window to the turn box's own frame, which the pan and zoom use.
    fn rel(&self, p: egui::Pos2, rect: egui::Rect) -> Pt {
        window_to_box(&self.turn, self.win.0, self.win.1, (p.x - rect.min.x) as f64, (p.y - rect.min.y) as f64)
    }

    fn pointer_angle(&self, p: egui::Pos2, rect: egui::Rect) -> f64 {
        let c = rect.center();
        ((p.y - c.y) as f64).atan2((p.x - c.x) as f64) * 180.0 / std::f64::consts::PI
    }

    /// Turns the view to an angle (for a screenshot run and for the commands).
    pub fn turn_to(&mut self, store: &mut Store, angle: f64) {
        self.set_turn(store, Turn { angle, flip: self.turn.flip });
    }

    /// Zooms to an exact level about the middle, the page staying centred (what opening at a zoom means).
    pub fn zoom_to_at_open(&mut self, store: &mut Store, zoom: f64) {
        let doc = Self::doc_size(store);
        self.pull_view(store);
        self.ctl.zoom_to(zoom, None);
        self.ctl.center(&doc);
        self.push_view(store);
    }

    // ---------------------------------------------------------------- commands

    fn go_to(&mut self, store: &mut Store, frame: f64) {
        let f = playback::go_to(store.doc(), frame);
        store.set_ui(UiPatch { frame: Some(f), playing: Some(false), ..Default::default() });
    }

    fn act(&mut self, store: &mut Store, act: Act) {
        let doc = Self::doc_size(store);
        self.pull_view(store);
        match act {
            Act::Open => self.wants_open = true,
            Act::ZoomIn => drop(self.ctl.zoom_step(1, None)),
            Act::ZoomOut => drop(self.ctl.zoom_step(-1, None)),
            Act::Fit => drop(self.ctl.fit(false, &doc)),
            Act::Zoom100 => drop(self.ctl.zoom100(&doc)),
            Act::PixelZoom(i) => {
                let px = commands::art_pixel_now(store.doc());
                if px > 0.0 {
                    let percent = fl_pixel::px::ART_ZOOM_PRESETS[(i as usize).min(5)] as f64;
                    let _ = self.ctl.zoom_to(fl_pixel::px::zoom_for_art_percent(percent, px), None);
                }
            }
            Act::Center => drop(self.ctl.center(&doc)),
            Act::Flip => self.set_turn(store, flipped(&self.turn)),
            Act::TurnLeft => self.set_turn(store, turned_by(&self.turn, -1)),
            Act::TurnRight => self.set_turn(store, turned_by(&self.turn, 1)),
            Act::ResetTurn => self.set_turn(store, NO_TURN),
            Act::LookThrough => self.set_through_camera(!self.settings.through_camera),
            Act::CameraWhilePlaying => {
                self.settings.camera_while_playing = !self.settings.camera_while_playing;
                self.shared.settings.set(self.settings);
            }
            Act::Play => store.set_ui(UiPatch { playing: Some(!store.ui().playing), ..Default::default() }),
            Act::PrevFrame => self.go_to(store, store.ui().frame - 1.0),
            Act::NextFrame => self.go_to(store, store.ui().frame + 1.0),
            Act::FirstFrame => {
                let r = playback::play_range(store.doc(), self.clip_id.as_deref());
                self.go_to(store, r.start);
            }
            Act::LastFrame => {
                let r = playback::play_range(store.doc(), self.clip_id.as_deref());
                self.go_to(store, r.end);
            }
            Act::PrevKey | Act::NextKey => {
                let ui = store.ui();
                if let Some(to) = playback::step_key(store.doc(), ui.active_layer_id.as_deref(), ui.frame, act == Act::NextKey) {
                    self.go_to(store, to);
                }
            }
            Act::ToggleLoop => store.set_ui_with(|ui| ui.loop_playback = !ui.loop_playback),
            Act::TogglePingPong => store.set_ui_with(|ui| ui.ping_pong = Some(ui.ping_pong != Some(true))),
            Act::ToggleOnion => store.set_ui_with(|ui| ui.onion.enabled = !ui.onion.enabled),
            Act::OnionKeysOnly => store.set_ui_with(|ui| ui.onion.keys_only = Some(ui.onion.keys_only != Some(true))),
            Act::OnionAcrossClips => store.set_ui_with(|ui| ui.onion.across_clips = Some(ui.onion.across_clips != Some(true))),
            Act::EmptyGhost => {
                self.settings.empty_ghost = !self.settings.empty_ghost;
                self.shared.settings.set(self.settings);
            }
            Act::LightTable => {
                let ui = store.ui();
                if ui.light_table.is_some() {
                    store.set_ui_with(|ui| ui.light_table = None);
                } else {
                    let frame = ui.frame;
                    store.set_ui_with(|ui| ui.light_table = Some(LightTable { frame, layer_id: None, opacity: onion::LIGHT_TABLE_OPACITY }));
                    self.hint(format!("Frame {} is on the light table. Go to another frame and trace over it.", frame + 1.0));
                }
            }
            Act::LightTableDrawing => {
                let ui = store.ui();
                if let Some(id) = ui.active_layer_id.clone() {
                    let (frame, opacity) = (ui.frame, ui.light_table.as_ref().map_or(onion::LIGHT_TABLE_OPACITY, |l| l.opacity));
                    store.set_ui_with(|ui| ui.light_table = Some(LightTable { frame, layer_id: Some(id), opacity }));
                }
            }
            Act::ClearLightTable => store.set_ui_with(|ui| ui.light_table = None),
        }
        self.push_view(store);
    }

    // ---------------------------------------------------------------- input

    fn handle_wheel(&mut self, store: &mut Store, rect: egui::Rect, pos: egui::Pos2, unit: egui::MouseWheelUnit, delta: egui::Vec2, m: egui::Modifiers) {
        // The web's wheel says positive going down; egui's moves the content, so the sign turns. A notch is 100 pixels there, and
        // egui counts a notch as a line.
        let (dx, dy, mode) = match unit {
            egui::MouseWheelUnit::Line => (-delta.x as f64 * 100.0, -delta.y as f64 * 100.0, 0),
            egui::MouseWheelUnit::Page => (-delta.x as f64, -delta.y as f64, 2),
            egui::MouseWheelUnit::Point => (-delta.x as f64, -delta.y as f64, 0),
        };
        let e = WheelLike { delta_x: dx, delta_y: dy, delta_mode: mode, ctrl: m.ctrl, meta: m.mac_cmd, shift: m.shift, alt: m.alt };
        self.pull_view(store);
        let q = self.rel(pos, rect);
        match wheel::wheel_intent(&e, self.wheel_mode, self.wheel_ctrl) {
            WheelIntent::Zoom { step, .. } => {
                let ev = WheelEventLike { delta_y: dy, delta_mode: mode, ctrl: m.ctrl, meta: m.mac_cmd };
                let read = self.wheel.read(&ev, self.now_ms, step, 1.0, self.zoom_speed.scale());
                let v = zoom_about(&self.ctl.view, self.ctl.view.zoom * read.factor, q.x, q.y);
                self.ctl.set_view(v, true);
            }
            WheelIntent::Pan { dx, dy } => {
                let d = unturn_vector(&self.turn, dx, dy);
                let v = View { zoom: self.ctl.view.zoom, pan_x: self.ctl.view.pan_x - d.x, pan_y: self.ctl.view.pan_y - d.y };
                self.ctl.set_view(v, true);
            }
        }
        self.push_view(store);
    }

    fn start_gesture(&mut self, store: &Store, button: egui::PointerButton, pos: egui::Pos2, rect: egui::Rect, m: egui::Modifiers) {
        if self.gesture.is_some() {
            return;
        }
        self.space.spoil();
        let pan = Gesture::Pan { button, start: pos, pan_x: store.ui().pan_x, pan_y: store.ui().pan_y };
        self.gesture = if button == egui::PointerButton::Primary && self.space_down && m.shift {
            // Shift and Space together, then drag: turn the view about the middle of the window, in 15 degree steps.
            Some(Gesture::Turn { button, from: self.pointer_angle(pos, rect), swung: 0.0, start: self.turn })
        } else if button == egui::PointerButton::Primary && m.alt && !m.shift && !m.ctrl && !m.mac_cmd && wheel::ALT_TURN_TOOLS.contains(&store.ui().tool.as_str()) {
            // Alt on a free tool: a click is the tool's own, a drag turns.
            Some(Gesture::AltWait { start: pos })
        } else if (button == egui::PointerButton::Middle && !self.pen_near) || (button == egui::PointerButton::Primary && (self.space_down || self.hand_tool)) {
            Some(pan)
        } else {
            None
        };
    }

    fn move_gesture(&mut self, store: &mut Store, pos: egui::Pos2, rect: egui::Rect, shift: bool) {
        match self.gesture {
            Some(Gesture::AltWait { start }) => {
                let d = pos - start;
                if alt_press_moved(AltPress::Waiting, d.x as f64, d.y as f64, "mouse") == AltPress::Turning {
                    self.gesture = Some(Gesture::Turn { button: egui::PointerButton::Primary, from: self.pointer_angle(pos, rect), swung: 0.0, start: self.turn });
                }
            }
            Some(Gesture::Turn { button, mut from, mut swung, start }) => {
                // A mirrored view turns the other way on screen, so the drag reverses to keep the page following the pointer.
                // Any angle, settling straight near a quarter turn; Shift while dragging gives 15 degree steps instead.
                let now = self.pointer_angle(pos, rect);
                swung += turn_angle_for(from, now);
                from = now;
                self.gesture = Some(Gesture::Turn { button, from, swung, start });
                self.set_turn(store, Turn { angle: drag_angle(start.angle, swung, start.flip, shift), flip: start.flip });
            }
            Some(Gesture::Pan { start, pan_x, pan_y, .. }) => {
                let d = unturn_vector(&self.turn, (pos.x - start.x) as f64, (pos.y - start.y) as f64);
                self.ctl.view = View { zoom: store.ui().zoom, pan_x: store.ui().pan_x, pan_y: store.ui().pan_y };
                self.ctl.set_view(View { zoom: self.ctl.view.zoom, pan_x: pan_x + d.x, pan_y: pan_y + d.y }, true);
                self.push_view(store);
            }
            None => {}
        }
    }

    fn input(&mut self, ui: &egui::Ui, store: &mut Store, rect: egui::Rect, hovered: bool) {
        let events = ui.input(|i| i.events.clone());
        let typing = ui.ctx().egui_wants_keyboard_input() || self.typing_at_start;
        let mac = cfg!(target_os = "macos");
        for ev in events {
            match ev {
                egui::Event::MouseWheel { unit, delta, modifiers, .. } if hovered => {
                    let at = ui.input(|i| i.pointer.hover_pos()).unwrap_or(rect.center());
                    self.handle_wheel(store, rect, at, unit, delta, modifiers);
                }
                egui::Event::Zoom(factor) if hovered => {
                    // A trackpad pinch: its own size, already as fine as a finger can be.
                    self.pull_view(store);
                    let at = ui.input(|i| i.pointer.hover_pos()).unwrap_or(rect.center());
                    let q = self.rel(at, rect);
                    let v = zoom_about(&self.ctl.view, self.ctl.view.zoom * factor as f64, q.x, q.y);
                    self.ctl.set_view(v, true);
                    self.push_view(store);
                }
                egui::Event::PointerButton { pos, button, pressed: true, modifiers } if rect.contains(pos) && hovered => self.start_gesture(store, button, pos, rect, modifiers),
                egui::Event::PointerButton { button, pressed: false, .. } => {
                    let ends = match self.gesture {
                        Some(Gesture::Pan { button: b, .. }) | Some(Gesture::Turn { button: b, .. }) => b == button,
                        Some(Gesture::AltWait { .. }) => button == egui::PointerButton::Primary,
                        None => false,
                    };
                    if ends {
                        self.gesture = None;
                    }
                }
                egui::Event::PointerMoved(pos) if self.gesture.is_some() => {
                    let shift = ui.input(|i| i.modifiers.shift);
                    self.move_gesture(store, pos, rect, shift);
                }
                egui::Event::Key { key: egui::Key::Space, pressed, repeat, modifiers, .. } if !typing => {
                    if pressed && !modifiers.ctrl && !modifiers.mac_cmd && !modifiers.alt {
                        if !repeat && !self.space_down && !self.overlay_up {
                            self.space_down = true;
                            self.space.press(self.now_ms);
                        }
                    } else if !pressed && self.space_down {
                        self.space_down = false;
                        // A quick tap of Space plays or pauses; holding it and dragging only moves the page.
                        if self.space.release(self.now_ms) && self.gesture.is_none() && self.space_tap_plays && !self.overlay_up {
                            self.run(Act::Play);
                        }
                    }
                }
                egui::Event::Key { key, pressed: true, repeat, modifiers, .. } if !typing && !self.overlay_up => {
                    if self.space_down {
                        self.space.spoil();
                    }
                    if let Some(k) = keys::key_event(key, modifiers) {
                        if let Some(act) = commands::act_for_event(&k, mac, &self.overrides).filter(|a| !(*a == Act::Play && key == egui::Key::Enter && self.enter_held)) {
                            // Held keys step through frames; a command that flips something only runs once per press.
                            let repeats = commands::repeats(act);
                            if !repeat || repeats {
                                self.run(act);
                            }
                        }
                    }
                }
                egui::Event::WindowFocused(false) => {
                    self.gesture = None;
                    self.space_down = false;
                    self.space.reset();
                }
                _ => {}
            }
        }
    }

    // ---------------------------------------------------------------- playing

    fn play(&mut self, ui: &egui::Ui, store: &mut Store) {
        let s = store.ui();
        let (playing, loop_playback, ping_pong, frame) = (s.playing, s.loop_playback, s.ping_pong == Some(true), s.frame);
        if !playing {
            self.playback.stop();
            return;
        }
        // The document was swapped under it: stop.
        if self.loads != store.loads {
            self.playback.stop();
            store.set_ui(UiPatch { playing: Some(false), ..Default::default() });
            return;
        }
        let doc = store.doc().clone_for_play();
        let st = PlayState { doc: &doc, clip_id: self.clip_id.as_deref(), loop_playback, ping_pong, frame };
        let u = if self.playback.is_running() { self.playback.tick(&st, self.now_ms) } else { self.playback.begin(&st, self.now_ms) };
        // With a limit, a new frame waits until it is due; the clock still decides which one, so nothing slows down.
        let held = u.frame.is_some() && !u.stopped && !crate::app::perf::settings::frame_due(self.now_ms, self.shown_at, self.perf.fps_cap as f64);
        if held {
            self.playback.unshow(frame);
        } else if u.frame.is_some() || u.stopped {
            if u.frame.is_some() {
                self.shown_at = self.now_ms;
            }
            store.set_ui(UiPatch { frame: u.frame, playing: u.stopped.then_some(false), ..Default::default() });
        }
        if !u.stopped {
            // Wake in time for the next frame of the animation: a quarter of a frame's length, so one is never late.
            let fps = store.doc().get("fps").and_then(serde_json::Value::as_f64).unwrap_or(12.0).max(1.0);
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((1.0 / fps / 4.0).clamp(0.004, 0.016)));
        }
    }

    // ---------------------------------------------------------------- drawing

    fn draw_key(&self, store: &Store, size: (u32, u32), dpr: f64) -> DrawKey {
        let erased = match &self.live {
            Some(Live::Erased { .. } | Live::Cells { .. }) => self.live_ver.max(1),
            Some(Live::Moved { serial, .. }) => moved_page_name(*serial),
            // The page without the words being typed into has a name of its own, or the old picture stays up with the old words under the new.
            Some(Live::TextOut { .. }) => (1 << 42) + (self.moved_gen.unwrap_or(0) & 0xffff_ffff),
            Some(Live::Dab(sess)) if sess.borrow().hide.is_some() => (1 << 41) + ((std::rc::Rc::as_ptr(sess) as usize as u64).wrapping_add(self.extra_key) & 0xffff_ffff),
            _ => 0,
        };
        self.key_with(store, size, dpr, erased)
    }

    fn key_with(&self, store: &Store, size: (u32, u32), dpr: f64, erased: u64) -> DrawKey {
        let mut traced: Vec<String> = self.traced.iter().cloned().collect();
        traced.sort();
        DrawKey { version: store.version, loads: store.loads, size, dpr: (dpr * 1000.0) as u32, turn: (self.turn.angle.to_bits(), self.turn.flip), settings: self.settings, colours: self.colours, traced, erased, grey: self.grey }
    }

    /// Draws the page without the shapes a move would carry, into the spare picture, while nothing else is going on (a quiet frame, the
    /// page itself already up to date): the first frame of the move then has nothing to build. `ahead` is the drawing, the shapes left out
    /// and the name `Live::Moved` will give that page. True when it wants another frame to do it in.
    pub fn page_ahead(&mut self, store: &Store, ahead: Option<(String, std::rc::Rc<std::collections::HashSet<String>>, u64)>) -> bool {
        let Some((drawing, hide, serial)) = ahead else {
            self.spare_key = None;
            return false;
        };
        if self.live.is_some() || self.surface.is_none() || self.hold_left > 0 {
            return false;
        }
        let dpr = self.last_dpr;
        let size = compose::target_size(self.win, dpr);
        if self.drawn.as_ref() != Some(&self.draw_key(store, size, dpr)) {
            return false;
        }
        let want = self.key_with(store, size, dpr, moved_page_name(serial));
        if self.spare_key.as_ref() == Some(&want) {
            return false;
        }
        // The page was drawn in this very frame: leave the next for this.
        if self.frame_no <= self.page_built_at {
            return true;
        }
        let _p = crate::app::prof::span("page.ahead");
        let ui = store.ui();
        let frame = CanvasFrame {
            doc: store.doc(),
            blobs: &store.blobs,
            frame: ui.frame,
            view: View { zoom: ui.zoom, pan_x: ui.pan_x, pan_y: ui.pan_y },
            turn: self.turn,
            window: self.win,
            dpr,
            playing: ui.playing,
            onion: &ui.onion,
            light_table: ui.light_table.as_ref(),
            settings: self.settings,
            colours: &self.colours,
            traced: &self.traced,
            leave: Some(Leave { drawing: &drawing, shapes: &hide }),
        };
        // The document is the store's own, as it stands, so a bent drawing's picture needn't be checked against the drawing.
        let _stamp = fl_render::mesh::doc_stamp(store.stamp());
        let mut scene = build_canvas_scene(&frame);
        drop(_stamp);
        if self.grey {
            fl_render::filter::greyscale(&mut scene);
        }
        let Some(surface) = self.surface.as_mut() else { return false };
        // A scene that put pictures off is not kept: it would be sharper next time.
        if fl_render::tooth::take_pending() > 0 {
            return false;
        }
        match surface.draw_spare(&scene) {
            Ok(()) => self.spare_key = Some(want),
            Err(_) => self.spare_key = None,
        }
        false
    }

    /// Draws the picture if anything it depends on changed. Returns the texture to show.
    fn picture(&mut self, store: &Store, state: Option<&eframe::egui_wgpu::RenderState>, dpr: f64) -> Option<egui::TextureId> {
        if self.surface.is_none() && self.problem.is_none() {
            match state.map(Surface::new) {
                Some(Ok(s)) => self.surface = Some(s),
                Some(Err(e)) => self.problem = Some(format!("The canvas could not start on this graphics card ({e})")),
                None => self.problem = Some("The canvas needs the GPU renderer, and this window has none.".into()),
            }
        }
        let size = compose::target_size(self.win, dpr);
        let key = self.draw_key(store, size, dpr);
        let surface = self.surface.as_mut()?;
        self.zoom_hold.card = !surface.software;
        if self.drawn.as_ref() == Some(&key) || self.hold_left > 0 {
            return surface.texture_id();
        }
        // The page for a move was drawn ahead: show it as it stands.
        if self.spare_key.as_ref() == Some(&key) && surface.promote_spare() {
            self.spare_key = None;
            self.drawn = Some(key);
            self.page_built_at = self.frame_no;
            return surface.texture_id();
        }
        let _p = crate::app::prof::span("picture.rebuild");
        let t0 = std::time::Instant::now();
        let ui = store.ui();
        self.zoom_hold.begin(ui.zoom, (self.turn.angle.to_bits(), self.turn.flip), self.now_ms);
        let frame = CanvasFrame {
            doc: self.erased_doc.as_ref().unwrap_or_else(|| store.doc()),
            blobs: &store.blobs,
            frame: ui.frame,
            view: View { zoom: ui.zoom, pan_x: ui.pan_x, pan_y: ui.pan_y },
            turn: self.turn,
            window: self.win,
            dpr,
            playing: ui.playing,
            onion: &ui.onion,
            light_table: ui.light_table.as_ref(),
            settings: self.settings,
            colours: &self.colours,
            traced: &self.traced,
            leave: match &self.live {
                Some(Live::Moved { drawing_id, hide, .. }) => Some(Leave { drawing: drawing_id, shapes: hide }),
                _ => None,
            },
        };
        let _s = crate::app::prof::span("picture.scene");
        // With the store's own document (not the copy a gesture has taken shapes out of) its stamp names the drawings as they are, so a
        // bent drawing's picture needn't be checked against the drawing every frame.
        let _stamp = self.erased_doc.is_none().then(|| fl_render::mesh::doc_stamp(store.stamp()));
        let mut scene = build_canvas_scene(&frame);
        drop(_stamp);
        if self.grey {
            fl_render::filter::greyscale(&mut scene);
        }
        drop(_s);
        self.zoom_hold.end();
        self.stats.scene_ms = t0.elapsed().as_secs_f64() * 1000.0;
        self.stats.ops = scene.ops.len();
        self.unsupported = scene.unsupported.iter().cloned().collect();
        self.tooth_settling = self.zoom_hold.after(fl_render::tooth::take_pending(), fl_render::tooth::take_held());
        let _s = crate::app::prof::span("picture.draw");
        let drawn = surface.draw(&scene);
        drop(_s);
        match drawn {
            Ok(id) => {
                self.stats.draw_ms = surface.last_ms;
                self.stats.drawn += 1;
                if self.stats_visible {
                    crate::app::prof::picture_after_open();
                }
                if self.stats.drawn == 1 {
                    self.stats.first_ms = self.made.elapsed().as_secs_f64() * 1000.0;
                    if self.stats_visible {
                        eprintln!("adapter: {}", surface.adapter());
                        eprintln!("first picture {:.0} ms after launch", crate::app::prof::since_launch_ms());
                    }
                }
                // A frame that put pictures off is drawn again next time, sharper.
                self.drawn = if self.tooth_settling { None } else { Some(key) };
                self.page_built_at = self.frame_no;
                Some(id)
            }
            Err(e) => {
                self.problem = Some(format!("The canvas could not draw ({e})"));
                None
            }
        }
    }

    /// The whole canvas: fills what is left of `ui`, handles input, and shows the picture.
    pub fn show(&mut self, ui: &mut egui::Ui, store: &mut Store, state: Option<&eframe::egui_wgpu::RenderState>) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let dpr = ui.ctx().pixels_per_point() as f64;
        self.now_ms = ui.input(|i| i.time) * 1000.0;
        let win = (rect.width() as f64, rect.height() as f64);

        // A new or opened document gets its whole page in view, even when it is the same file as before.
        let id = store.doc().get("id").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        if id != self.doc_id || store.loads != self.loads {
            // A drawing brought back from behind another (a tab) keeps the zoom and pan it was left with; any other gets its page fitted.
            let restored = store.take_restored_view();
            self.doc_id = id;
            self.turn = NO_TURN;
            self.shared.turn.set(NO_TURN);
            self.win = win;
            self.last_dpr = dpr;
            self.box_off = Pt::default();
            self.relayout(store, restored);
            let doc = Self::doc_size(store);
            if restored {
                self.ctl.restore(self.ctl.view, &doc);
            } else {
                self.ctl.fit(true, &doc);
            }
            self.push_view(store);
            self.playback.stop();
            self.loads = store.loads;
            self.drawn = None;
        } else if win != self.win || dpr != self.last_dpr {
            self.win = win;
            self.last_dpr = dpr;
            self.relayout(store, false);
        }
        self.shared.settings.set(self.settings);
        self.frame_no += 1;
        match self.hold_left {
            1 => {
                self.hold_left = 2;
                ui.ctx().request_repaint();
            }
            2 => {
                self.hold_left = 0;
                self.live = None;
                self.live_key = None;
            }
            _ => {}
        }

        self.input(ui, store, rect, response.hovered() || self.gesture.is_some());
        let acts: Vec<Act> = self.queue.borrow_mut().drain(..).collect();
        for a in acts {
            self.act(store, a);
        }
        self.play(ui, store);
        self.pull_view(store);

        if let Some(g) = &self.gesture {
            ui.ctx().set_cursor_icon(if matches!(g, Gesture::Pan { .. } | Gesture::Turn { .. }) { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Default });
        } else if response.hovered() && (self.space_down || self.hand_tool) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        let tex = self.picture(store, state, dpr);
        if self.tooth_settling {
            ui.ctx().request_repaint();
        }
        if let Some(tex) = tex {
            ui.painter().image(tex, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        } else {
            ui.painter().rect_filled(rect, 0.0, egui::Color32::from_rgb(self.colours.canvas_bg[0], self.colours.canvas_bg[1], self.colours.canvas_bg[2]));
        }
        self.paint_live(ui, store, rect, dpr, state);
        self.chrome(ui, store, rect);
        self.last_turn = self.turn;
    }

    /// The stroke being drawn, on a transparent picture of its own over the page's: only this is drawn again as the line grows, the
    /// page's picture stays as it was. (The eraser has no picture of its own: its shapes are in the page's.)
    fn paint_live(&mut self, ui: &egui::Ui, store: &Store, rect: egui::Rect, dpr: f64, state: Option<&eframe::egui_wgpu::RenderState>) {
        // A pixel brush stroke is its own tiles on the card, over the page: only the rows that changed are sent.
        if let (Some(Live::Dab(session)), Some(state)) = (&self.live, state) {
            let session = session.clone();
            let mut s = session.borrow_mut();
            self.dab_overlay.sync(state, &mut s, std::rc::Rc::as_ptr(&session) as usize);
            self.live_key = None;
            let map = |d: (f64, f64)| self.doc_to_window(d, rect);
            self.dab_overlay.paint(ui.painter(), &s, &map);
            // Tile mode: the copies round the tile show the same stroke as it goes down (the page under them leaves the drawing out
            // while its pixels are being replaced, so without this they would go blank until the lift).
            if let Some(alpha) = self.settings.tile_copy_alpha {
                for (off, flip, clip) in tile_copy_places(store.doc()) {
                    let place = |d: (f64, f64)| {
                        let x = if flip.0 { clip.0 - d.0 } else { d.0 };
                        let y = if flip.1 { clip.1 - d.1 } else { d.1 };
                        self.doc_to_window((x + off.0, y + off.1), rect)
                    };
                    let (a, b) = (self.doc_to_window(off, rect), self.doc_to_window((off.0 + clip.0, off.1 + clip.1), rect));
                    let painter = ui.painter().with_clip_rect(egui::Rect::from_two_pos(a, b).intersect(rect));
                    self.dab_overlay.paint_faded(&painter, &s, &place, alpha as f32);
                }
            }
            drop(s);
            // The parts of the stroke on other boards, each moved over to its own board.
            while self.extra_overlays.len() < self.extras.len() {
                self.extra_overlays.push(Default::default());
            }
            for (o, (x, _)) in self.extra_overlays.iter_mut().zip(&self.extras) {
                o.sync(state, &mut x.borrow_mut(), std::rc::Rc::as_ptr(x) as usize);
            }
            for (o, (x, off)) in self.extra_overlays.iter().zip(&self.extras) {
                let map = |d: (f64, f64)| self.doc_to_window((d.0 + off.0, d.1 + off.1), rect);
                o.paint(ui.painter(), &x.borrow(), &map);
            }
            for o in self.extra_overlays.iter_mut().skip(self.extras.len()) {
                o.clear(state);
            }
            return;
        }
        if !self.dab_overlay.is_empty() {
            if let Some(state) = state {
                self.dab_overlay.clear(state);
            }
        }
        if let Some(state) = state {
            for o in self.extra_overlays.iter_mut().filter(|o| !o.is_empty()) {
                o.clear(state);
            }
        }
        let (live_shapes, bounds, shift) = match &self.live {
            Some(Live::Stroke(shapes)) => (std::rc::Rc::new(shapes.clone()), None, None),
            // A plain line comes as its outline: no shapes to make, the picture is laid from the outline.
            Some(Live::Line(_)) => (std::rc::Rc::new(Vec::new()), None, None),
            Some(Live::Moved { moved, bounds, shift, .. }) => (moved.clone(), Some(*bounds), *shift),
            _ => {
                self.live_key = None;
                return;
            }
        };
        let line = match &self.live {
            Some(Live::Line(l)) => Some(l.clone()),
            _ => None,
        };
        let size = compose::target_size(self.win, dpr);
        // A slid picture is made once for the whole move: its key is the move's, not the frame's.
        let key = match (&self.live, shift) {
            (Some(Live::Moved { serial, .. }), Some(_)) => ((1 << 41) + serial, self.stats.drawn, size),
            _ => (self.live_ver, self.stats.drawn, size),
        };
        let Some(surface) = self.surface.as_mut() else { return };
        if self.live_key != Some(key) {
            let _p = crate::app::prof::span("live.rebuild");
            let t0 = std::time::Instant::now();
            let s = store.ui();
            let frame = CanvasFrame {
                doc: store.doc(),
                blobs: &store.blobs,
                frame: s.frame,
                view: View { zoom: s.zoom, pan_x: s.pan_x, pan_y: s.pan_y },
                turn: self.turn,
                window: self.win,
                dpr,
                playing: s.playing,
                onion: &s.onion,
                light_table: s.light_table.as_ref(),
                settings: self.settings,
                colours: &self.colours,
                traced: &self.traced,
                leave: None,
            };
            let live_doc = if line.is_some() { serde_json::Value::Null } else { crate::app::draw::live::shapes_doc(store.doc(), live_shapes.to_vec()) };
            let xy = |p: &serde_json::Value| Some((p["x"].as_f64()?, p["y"].as_f64()?));
            let (pts, reach): (Vec<(f64, f64)>, f64) = match (&self.live, bounds) {
                (_, Some(b)) => (vec![(b.x, b.y), (b.x + b.w, b.y), (b.x + b.w, b.y + b.h), (b.x, b.y + b.h)], 0.0),
                // The box of the points: the same region the points themselves would give, or a little more when the page is turned.
                (Some(Live::Line(l)), None) => {
                    let (x0, y0, x1, y1) = l.bounds;
                    (vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)], l.reach)
                }
                (Some(Live::Stroke(shapes)), None) => {
                    // The lines' points, or the shapes' (corners and curve handles), the reflections included.
                    let mut pts: Vec<(f64, f64)> = Vec::new();
                    let mut reach: f64 = 0.0;
                    for shape in shapes {
                        pts.extend(shape["points"].as_array().into_iter().flatten().filter_map(xy));
                        for sp in shape["paths"].as_array().into_iter().flatten() {
                            for p in sp["points"].as_array().into_iter().flatten() {
                                pts.extend([xy(p), xy(&p["c1"]), xy(&p["c2"])].into_iter().flatten());
                            }
                        }
                        reach = reach.max(if shape["paths"].is_array() { shape["stroke"]["width"].as_f64().unwrap_or(0.0) * 2.0 + 4.0 } else { shape["brush"]["size"].as_f64().unwrap_or(8.0) * 2.0 + shape["brush"]["tip"]["size"].as_f64().unwrap_or(0.0) });
                    }
                    (pts, reach)
                }
                _ => return,
            };
            // Looking through the camera, the art is where the camera carries it.
            let pts: Vec<(f64, f64)> = pts.into_iter().map(|p| page_of_art(self.lens.as_ref(), p)).collect();
            let slid = shift.and_then(|_| compose::slide_region(&compose::doc_to_window(&frame).0, &pts, reach));
            let ((ox, oy), size) = slid.unwrap_or_else(|| {
                let (o, s) = compose::live_region(&frame, &pts, reach);
                ((o.0 as i32, o.1 as i32), s)
            });
            let origin = (ox, oy);
            let mut scene = match &line {
                Some(l) => compose::build_live_line_scene(&frame, l, origin, size, self.lens.as_ref()),
                None => compose::build_live_scene_through(&frame, &live_doc, origin, size, shift.is_none(), self.lens.as_ref()),
            };
            if self.grey {
                fl_render::filter::greyscale(&mut scene);
            }
            self.live_at = (origin, compose::target_size(self.win, dpr));
            self.stats.live_scene_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let drawn = surface.draw_live(&scene);
            if self.stats_visible && live_trace() {
                let n = match &line {
                    Some(l) => l.input.len(),
                    None => live_shapes.first().and_then(|sh| sh["points"].as_array().map(Vec::len)).unwrap_or(0),
                };
                eprintln!("livetrace: n={n} make={:.3} scene={:.3} draw={:.3} region={}x{}", self.stats.live_make_ms, self.stats.live_scene_ms, surface.live_ms, size.0, size.1);
            }
            match drawn {
                Ok(id) => {
                    self.live_tex = Some(id);
                    self.live_size = (scene.width, scene.height);
                    self.stats.live_draw_ms = surface.live_ms;
                    self.stats.live_drawn += 1;
                    self.live_key = Some(key);
                    if let Some(at) = self.pen_arrived.take() {
                        // From the sample reaching the queue to the picture being on the card.
                        let ms = (crate::app::pen::sample::clock() - at) * 1000.0;
                        let l = self.live_latency.get_or_insert_with(LiveLatency::default);
                        l.ms = ms;
                        l.worst_ms = l.worst_ms.max(ms);
                        l.frames += 1;
                        l.total_ms += ms;
                    }
                }
                Err(e) => self.problem = Some(format!("The canvas could not draw the line ({e})")),
            }
        }
        if let Some(tex) = self.live_tex {
            // The window's picture is `whole` device pixels shown over `rect`; the live one is a corner of it.
            let (origin, whole) = self.live_at;
            let (sx, sy) = (rect.width() / whole.0.max(1) as f32, rect.height() / whole.1.max(1) as f32);
            let mut at = egui::Rect::from_min_size(rect.min + egui::vec2(origin.0 as f32 * sx, origin.1 as f32 * sy), egui::vec2(self.live_size.0 as f32 * sx, self.live_size.1 as f32 * sy));
            let mut painter = ui.painter().clone();
            if let Some((dx, dy)) = shift {
                // A move: the picture made once is slid by whole device pixels, and cut to the page here (it was made without the cut).
                let (m, page, _) = self.window_matrix(store, dpr);
                let (o, p) = (page_of_art(self.lens.as_ref(), (0.0, 0.0)), page_of_art(self.lens.as_ref(), (dx, dy)));
                let (o, p) = (m * kurbo::Point::new(o.0, o.1), m * kurbo::Point::new(p.0, p.1));
                at = at.translate(egui::vec2(((p.x - o.x).round() * sx as f64) as f32, ((p.y - o.y).round() * sy as f64) as f32));
                let to_win = |x: f64, y: f64| rect.min + egui::vec2(x as f32 * sx, y as f32 * sy);
                painter.set_clip_rect(egui::Rect::from_min_max(to_win(page.x0, page.y0), to_win(page.x1, page.y1)).intersect(rect));
            }
            // Laid with the blend straight alpha needs: egui's own image draw would brighten anything see-through (`live_blend`).
            // A picture that reaches past the screen (a box zoomed in far) is laid over the part that is on it, with the matching piece of
            // the picture, since egui cuts the rectangle to the screen and would squeeze the whole picture into what is left.
            let (at, part) = live_blend::visible_part(at, ui.ctx().content_rect()).unwrap_or((at, live_blend::WHOLE));
            match self.surface.as_ref().and_then(|s| s.live_draw(part)) {
                Some(draw) => {
                    painter.add(live_blend::shape(at, draw));
                }
                None => {
                    let uv = egui::Rect::from_min_size(egui::pos2(part[0], part[1]), egui::vec2(part[2], part[3]));
                    painter.image(tex, at, uv, egui::Color32::WHITE);
                }
            }
        }
    }

    fn window_matrix(&self, store: &Store, dpr: f64) -> (kurbo::Affine, kurbo::Rect, kurbo::Affine) {
        let n = |k: &str| store.doc().get(k).and_then(serde_json::Value::as_f64).unwrap_or(1.0);
        let s = store.ui();
        compose::window_matrix((n("width"), n("height")), self.win, dpr, &self.turn, &View { zoom: s.zoom, pan_x: s.pan_x, pan_y: s.pan_y })
    }

    /// Can the box of shapes be drawn once and slid about? Only on a page that is not turned, and when the picture is not too big to make.
    pub fn can_slide(&self, store: &Store, b: &fl_doc::shape_kinds::ShapeBox) -> bool {
        if is_turned(&self.turn) || self.surface.is_none() {
            return false;
        }
        let dpr = self.last_dpr;
        let (m, ..) = self.window_matrix(store, dpr);
        compose::slide_region(&m, &[(b.x, b.y), (b.x + b.w, b.y + b.h)], 0.0).is_some()
    }

    /// What the turn chip says, when the view is turned or flipped (the host draws it in the theme's look, with the icons).
    pub fn turn_chip(&self) -> Option<chip::ChipInfo> {
        is_turned(&self.turn).then(|| chip::ChipInfo { what: turn::describe_turn(&self.turn), flipped: self.turn.flip, turned: self.turn.angle != 0.0 })
    }

    /// The little notes over the canvas: a hint, and anything that went wrong.
    fn chrome(&mut self, ui: &mut egui::Ui, store: &mut Store, rect: egui::Rect) {
        if let Some((text, until)) = self.hint.clone() {
            if self.now_ms < until {
                egui::Area::new(egui::Id::unique("canvas hint")).fade_in(false).fixed_pos(rect.center_bottom() - egui::vec2(0.0, 18.0)).pivot(egui::Align2::CENTER_BOTTOM).show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).inner_margin(egui::Margin::symmetric(20, 14)).show(ui, |ui| ui.label(text));
                });
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            } else {
                self.hint = None;
            }
        }
        if let Some(p) = &self.problem {
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, p, egui::FontId::proportional(15.0), egui::Color32::from_rgb(255, 123, 123));
        }
        if self.stats_visible {
            let st = self.stats;
            let live = if st.live_drawn > 0 { format!(", line {:.1}+{:.1} ms", st.live_scene_ms, st.live_draw_ms) } else { String::new() };
            let line = format!("{} drawn, ops {}, build {:.1} ms, draw {:.1} ms{live}{}", st.drawn, st.ops, st.scene_ms, st.draw_ms, if self.unsupported.is_empty() { String::new() } else { format!(", not drawn yet: {}", self.unsupported.join(", ")) });
            ui.painter().text(rect.left_bottom() + egui::vec2(8.0, -8.0), egui::Align2::LEFT_BOTTOM, line, egui::FontId::monospace(12.0), egui::Color32::from_gray(200));
        }
        let _ = store;
    }
}

/// The document to play from, cloned only for what the loop reads (the frame rate, the length, the clips and the layers' cels).
trait ForPlay {
    fn clone_for_play(&self) -> serde_json::Value;
}

impl ForPlay for serde_json::Value {
    fn clone_for_play(&self) -> serde_json::Value {
        let mut o = serde_json::Map::new();
        for k in ["length", "fps", "clips", "inOut"] {
            if let Some(v) = self.get(k) {
                o.insert(k.into(), v.clone());
            }
        }
        serde_json::Value::Object(o)
    }
}

/// What the page of a move is called in a picture's key: the shapes it leaves out, named by the number the move gives it.
fn moved_page_name(serial: u64) -> u64 {
    serial.wrapping_add(1 << 40)
}

/// The art point under a page point: back through the camera's matrix (`lens`), or as it is with none.
pub fn art_of_page(lens: Option<&fl_doc::symbols::Mat>, p: (f64, f64)) -> (f64, f64) {
    lens.map_or(p, |m| fl_doc::symbols::apply_mat(&fl_doc::symbols::invert(m), p.0, p.1))
}

/// Where an art point shows on the page: through the camera's matrix, or as it is with none.
pub fn page_of_art(lens: Option<&fl_doc::symbols::Mat>, a: (f64, f64)) -> (f64, f64) {
    lens.map_or(a, |m| fl_doc::symbols::apply_mat(m, a.0, a.1))
}

/// Puts a tile map's cells, as a tile tool has them so far, in a copy of the document: in the drawing the layer shows at `frame`, or in a new one
/// (with a cel to show it) when the layer has none there yet.
/// Where the copies of the open tile sit round it in tile mode: each one's offset in document pixels, whether it is flipped across and
/// down, and the page size (what a copy is clipped to and flipped within). Copies showing another board are left out.
fn tile_copy_places(doc: &serde_json::Value) -> Vec<((f64, f64), (bool, bool), (f64, f64))> {
    let size = |k: &str| doc.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
    let (w, h) = (size("width"), size("height"));
    let layout = fl_doc::tiles::slots::layout_of(doc);
    fl_doc::tiles::slots::NUMBERS
        .iter()
        .filter_map(|&n| {
            let (i, j) = fl_doc::tiles::slots::offset(n)?;
            let slot = &layout[n as usize - 1];
            slot.board.is_none().then_some(((i as f64 * w, j as f64 * h), (slot.flip_x, slot.flip_y), (w, h)))
        })
        .collect()
}

fn live_cells(doc: &mut serde_json::Value, layer_id: &str, drawing_id: Option<&str>, frame: f64, columns: i64, rows: i64, cells: &[u32]) {
    use serde_json::json;
    let cells_v = serde_json::Value::Array(cells.iter().map(|c| json!(c)).collect());
    if let Some(d) = drawing_id.and_then(|id| fl_format::packed::drawing_mut(doc, id)) {
        d["columns"] = json!(columns);
        d["rows"] = json!(rows);
        d["cells"] = cells_v;
        return;
    }
    let id = format!("live-{layer_id}");
    if let Some(ds) = doc.get_mut("drawings").and_then(serde_json::Value::as_object_mut) {
        ds.insert(id.clone(), json!({"id": id, "kind": "tilemap", "columns": columns, "rows": rows, "cells": cells_v}));
    }
    if let Some(l) = doc.get_mut("layers").and_then(serde_json::Value::as_array_mut).and_then(|ls| ls.iter_mut().find(|l| l.get("id").and_then(serde_json::Value::as_str) == Some(layer_id))) {
        if let Some(cs) = l.get_mut("cels").and_then(serde_json::Value::as_array_mut) {
            cs.push(json!({"id": "live-cel", "start": frame, "length": 1, "drawingId": id}));
            cs.sort_by(|a, b| a["start"].as_f64().partial_cmp(&b["start"].as_f64()).unwrap_or(std::cmp::Ordering::Equal));
        }
    }
}

#[cfg(test)]
mod tile_copy_tests {
    // While a pixel is being replaced in tile mode the live stroke is drawn into every copy of the open tile, one page along in each way.
    #[test]
    fn every_copy_of_the_open_tile_gets_the_live_stroke() {
        let doc = serde_json::json!({"width": 10, "height": 8, "layers": [], "drawings": {}});
        let places = super::tile_copy_places(&doc);
        assert_eq!(places.len(), 8, "the eight copies round the middle");
        assert!(places.iter().all(|(_, flip, size)| *flip == (false, false) && *size == (10.0, 8.0)));
        for want in [(-10.0, -8.0), (0.0, -8.0), (10.0, 8.0), (-10.0, 0.0)] {
            assert!(places.iter().any(|(o, _, _)| *o == want), "a copy at {want:?}");
        }
        assert!(!places.iter().any(|(o, _, _)| *o == (0.0, 0.0)), "the middle is the tile itself");
    }
}

#[cfg(test)]
mod text_out_tests {
    use super::*;

    // Words on a pixel layer being typed into are left off the page: that page has a name of its own, so it is drawn again. Without one the
    // old picture stayed up, with the old words under the new ones.
    #[test]
    fn words_being_typed_into_make_the_page_draw_again_without_them() {
        let doc = serde_json::json!({"id": "d", "width": 10, "height": 10, "layers": [], "drawings": {"d1": {"id": "d1", "kind": "pixel", "width": 0, "height": 0, "texts": [{"id": "t1", "text": "Hi"}, {"id": "t2", "text": "Yo"}]}}});
        let store = Store::new(doc);
        let mut view = CanvasView::new();
        let plain = view.draw_key(&store, (10, 10), 1.0);
        let out = |t: &str| Some(Live::TextOut { drawing_id: "d1".into(), text_id: t.into() });
        view.set_live(out("t1"), 1, &store, None);
        let without = view.draw_key(&store, (10, 10), 1.0);
        assert!(without != plain, "the page without the words is another picture");
        assert_eq!(view.erased_doc.as_ref().unwrap()["drawings"]["d1"]["texts"].as_array().unwrap().len(), 1);
        view.set_live(out("t2"), 2, &store, None);
        assert!(view.draw_key(&store, (10, 10), 1.0) != without, "and so is the page without other words");
        view.set_live(None, 3, &store, None);
        assert!(view.draw_key(&store, (10, 10), 1.0) == plain, "done typing, the whole page is back");
    }
}
