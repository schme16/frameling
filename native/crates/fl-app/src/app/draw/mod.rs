//! The drawing tools: the vector brush, the pencil and the eraser; the shapes (rectangle, ellipse, line, polygon, star); the selection
//! tools with their commands; and the paint bucket. What the pen sends (`PenInput::frame().outs`, already through the stabiliser and
//! the pen's settings) becomes a change in the document through the store, one undo step per gesture, on the same steps today's tools
//! make (`src/tools/`). The logic here is held to `native/goldens/draw` (`test/native/draw.serial.test.ts`): the document after every
//! action, and what Undo and Redo hold.
//!
//! One file per part: `edit.rs` is the one way the tools change a drawing and `pending.rs` the questions it asks first (held frame, tween,
//! shared drawing: the sheet over the window), `stroke.rs` a line in progress, `erase.rs` a rub-out, `hit.rs` and `shapes.rs` what the
//! eraser and the selection lean on, `shape_tool.rs` the shapes, `bucket.rs` the fill, `select.rs` with `pick.rs`, `handles.rs` and
//! `clip.rs` the selection, `marks.rs` what is drawn over the page (handles, marquee, ring), `live.rs` the picture of what is being
//! drawn, `commands.rs` the tools' commands.
//!
//! `dab/` is the pixel brush: the Brush on a pixel layer, and `pixel-brush`, drawn by the dab engine (`fl-dab`). Left for later waves: the pixel pencil, mirror drawing, Hold to
//! tidy, the pencil's clean line, gradient wells, the magnetic lasso, and the tips and effects that need the dry media.

pub mod across;
pub mod anywhere;
pub mod arrange_cmds;
pub mod bucket;
pub mod clip;
pub mod copy_out;
pub mod cut;
pub mod commands;
pub mod dab;
pub mod flatten;
pub mod media;
pub mod edit;
pub mod edit_cmds;
pub mod erase;
pub mod eyedropper;
pub mod gestures;
pub mod handles;
pub mod hit;
pub mod kinds;
pub mod magnetic;
pub mod mirror;
pub mod live;
pub mod marks;
pub mod pending;
pub mod pixel;
pub mod pick;
pub mod restyle;
pub mod select;
pub mod sel_menu;
pub mod sel_xf;
pub mod shape_tool;
pub mod shapes;
pub mod stroke;
pub mod clean_line;
pub mod pixel_text;
pub mod quick;
pub mod text;
pub mod text_commands;
pub mod text_panel;
pub mod text_look;
pub mod text_ops;
pub mod swap_ui;
pub mod tile;
pub mod transform;
pub mod turned;
pub mod many;
pub mod paste_in;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod camera_tests;

use crate::app::snap::{find_draw_snap, snap_line_end, snap_pt, SnapCx, SnapSettings, SnapShow};
use bucket::FillOptions;
use clip::{Clipboard, ToolCmd};
use edit::{active_drawing, active_layer, EditOpts, EditResult, Tracing};
use erase::{Done as ErasedDone, EraserWay, Gesture};
use fl_doc::choices::Choices;
use fl_doc::draft::Draft;
use fl_doc::jv::{list, s};
use fl_doc::path;
use fl_doc::shape_kinds::ShapeKinds;
use fl_doc::store::{Store, UiPatch};
use fl_geom::tip::brush_for_line;
use fl_pen::dynamics::{size_factor, VectorDynamics, VectorTool};
use fl_pen::settings::PenSettings;
use fl_pen::stream::{Out, ToolPointer};
use pending::{Done, Editor, Then};
use select::{Cursor, SelectState, Way};
use serde_json::Value;
use shape_tool::{Colours, Kind as ShapeKind, ShapeSettings};
use shapes::{with_env, ItemCache, Shapes};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use stroke::VectorStroke;

/// The drawing tools' own settings (`ToolSettings`: the ones that belong to a tool, not the document).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawSettings {
    /// Pencil: line width in document pixels.
    pub pencil_size: f64,
    /// Eraser: size in document pixels on vector layers.
    pub eraser_size: f64,
    /// Eyedropper: read only the layer you are on.
    pub pick_active_layer_only: bool,
    /// Hold to tidy: how long the pen stays still, in milliseconds.
    pub hold_ms: f64,
    /// Pencil on vector layers: false draws the hand-drawn outline, true a clean even line.
    pub pencil_clean: bool,
    /// Pencil on vector layers: the shape of its tip.
    pub pencil_tip: fl_doc::tool_options::PencilTip,
    /// Record a move: how closely the keys follow the hand, whether the move is kept as one path, and whether a path turns to face along it.
    pub record_detail: f64,
    pub record_path: bool,
    pub record_face: bool,
    /// Vector lines drawn with a mouse get thinner the faster you go, as a pen gets thinner the lighter you press (the preference
    /// "Mouse speed thins lines"). Off, a mouse line is as wide as its size all the way along.
    pub mouse_thins: bool,
}

impl Default for DrawSettings {
    fn default() -> Self {
        DrawSettings { pencil_size: 2.0, eraser_size: 16.0, pick_active_layer_only: false, hold_ms: quick::HOLD_MS_DEFAULT, pencil_clean: false, pencil_tip: fl_doc::tool_options::PencilTip::Round, record_detail: 0.5, record_path: false, record_face: false, mouse_thins: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Brush,
    Pencil,
    Eraser,
    Shape(ShapeKind),
    Select(Way),
    Fill,
    Eyedropper,
    /// The pixel brush: dabs on a pixel layer (`dab/`).
    Dab,
    /// The Slice tool: named rectangles on a pixel layer (`pixel/slices.rs`).
    Slice,
    /// The clone stamp: dabs that copy the picture from a spot you chose (`dab/retouch.rs`).
    Clone,
    /// The blur and sharpen brushes: dabs that soften or crisp up what is under them (`dab/retouch.rs`).
    Soften(fl_dab::retouch::RetouchKind),
    /// The Text tool (`text.rs`).
    Text,
    /// Pixel tools that have no vector side: shading, the dither brush and the spray (`pixel/`).
    Shade,
    Dither,
    Spray,
    /// Stirs the pixels under the brush about (`pixel/jumble.rs`).
    Jumble,
    /// The Gradient tool on a pixel layer (`pixel/gradient.rs`).
    Gradient,
    /// Lasso fill: a loop on a pixel layer whose inside fills with Paint (`pixel/lasso_fill.rs`).
    LassoFill,
    /// Select on a pixel layer: a box, a lasso, a polygon or the wand (`pixel/select.rs`).
    PixelSelect(pixel::select::Pick),
    /// The soft paint tools and the chalk and charcoal tool (`media/`).
    Media(media::MediaTool),
    /// The tile tools on a tilemap layer, and the Collision tool (`tile/`).
    Tile(tile::TileTool),
    /// The point-by-point tools: the pen, edit points and the rest (`gestures/`).
    Gesture(gestures::Kind),
    /// Transform: a box with handles round the selection (`transform/`).
    Transform,
}

/// The kind of layer a tool makes when it draws on a page that has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstLayer {
    Vector,
    Pixel,
    Tiles,
}

/// Which layer `t` makes on a page with no layers: None for the tools that only pick, select, move or rub out.
pub fn first_layer_kind(t: Tool) -> Option<FirstLayer> {
    use tile::TileTool;
    match t {
        Tool::Brush | Tool::Pencil | Tool::Shape(_) | Tool::Text | Tool::Fill | Tool::Gesture(gestures::Kind::Pen) => Some(FirstLayer::Vector),
        Tool::Dab | Tool::Shade | Tool::Dither | Tool::Spray | Tool::Gradient | Tool::LassoFill | Tool::Media(_) => Some(FirstLayer::Pixel),
        Tool::Tile(TileTool::Brush | TileTool::Rect | TileTool::Fill) => Some(FirstLayer::Tiles),
        _ => None,
    }
}

impl Tool {
    pub fn of(id: &str) -> Option<Tool> {
        match id {
            "brush" => Some(Tool::Brush),
            "pencil" => Some(Tool::Pencil),
            "eraser" => Some(Tool::Eraser),
            "fill" => Some(Tool::Fill),
            "eyedropper" => Some(Tool::Eyedropper),
            "text" => Some(Tool::Text),
            dab::TOOL_ID => Some(Tool::Dab),
            dab::retouch::TOOL => Some(Tool::Clone),
            id if fl_dab::retouch::RetouchKind::of_tool(id).is_some() => fl_dab::retouch::RetouchKind::of_tool(id).map(Tool::Soften),
            "slice" => Some(Tool::Slice),
            "transform" => Some(Tool::Transform),
            "shade" => Some(Tool::Shade),
            "dither" => Some(Tool::Dither),
            "spray" => Some(Tool::Spray),
            "jumble" => Some(Tool::Jumble),
            "gradient" => Some(Tool::Gradient),
            pixel::lasso_fill::TOOL => Some(Tool::LassoFill),
            id if pixel::select::Pick::of(id).is_some() => pixel::select::Pick::of(id).map(Tool::PixelSelect),
            id if media::MediaTool::of(id).is_some() => media::MediaTool::of(id).map(Tool::Media),
            id if tile::TileTool::of(id).is_some() => tile::TileTool::of(id).map(Tool::Tile),
            id if gestures::Kind::of(id).is_some() => gestures::Kind::of(id).map(Tool::Gesture),
            _ => ShapeKind::of(id).map(Tool::Shape).or_else(|| Way::of(id).map(Tool::Select)),
        }
    }

    fn what(self) -> &'static str {
        match self {
            Tool::Brush => "The brush",
            Tool::Pencil => "The pencil",
            Tool::Eraser => "The eraser",
            Tool::Dab => "The pixel brush",
            Tool::Clone => "The clone stamp",
            Tool::Soften(fl_dab::retouch::RetouchKind::Sharpen) => "The sharpen brush",
            Tool::Soften(_) => "The blur brush",
            Tool::Slice => "The slice tool",
            Tool::Text => "The text tool",
            Tool::Shade => "Shading",
            Tool::Dither => "The dither brush",
            Tool::Spray => "The spray",
            Tool::Jumble => "Jumble",
            Tool::Gradient => "The gradient tool",
            Tool::LassoFill => "Lasso fill",
            Tool::PixelSelect(_) => "Select",
            Tool::Media(t) => t.what(),
            Tool::Tile(_) => "The tile tools",
            Tool::Gesture(k) => k.what(),
            Tool::Transform => "Transform",
            _ => "This tool",
        }
    }
}

/// What a tool needs from the app while it is told what the pen did.
pub struct Cx<'a> {
    pub store: &'a mut Store,
    pub choices: &'a Choices,
    pub pen: &'a PenSettings,
    /// Screen pixels per document pixel.
    pub zoom: f64,
    /// The page on screen is the camera's picture (the eyedropper reads what is shown).
    pub camera: bool,
}

/// Where the last stroke or rub-out ended, for Shift+click straight lines: one layer of one document.
#[derive(Clone, Debug, PartialEq)]
pub struct End {
    doc: String,
    layer: String,
    x: f64,
    y: f64,
}

/// What is being made right now, for the canvas to show on top of the picture.
pub enum Live {
    /// Kept pixel text being typed into: the page is drawn without it, as the Text tool draws it while it is typed.
    TextOut { drawing_id: String, text_id: String },
    /// The line (or shape) so far, as the shape it would be committed as, and its reflections when mirror drawing is on.
    Stroke(Vec<Value>),
    /// A plain brush line as its outline, for a long line that grows by a point at a time: the canvas lays it down as it is, with no
    /// shape made of it (`LiveLine::shapes` makes the shape when something wants one).
    Line(Rc<live::LiveLine>),
    /// The drawing the eraser or a move is working on, with its shapes as they will be after it.
    Erased { drawing_id: String, shapes: Vec<Value> },
    /// A move, resize or turn: the page without the shapes being moved (`hide`: the same for the whole move, so the page is drawn once) and those
    /// shapes as they are now, with the box they cover. A plain move (`shift`) leaves the shapes as they were picked, `moved` the same
    /// list for the whole move and `bounds` the box they covered then, and says how far they have gone: the canvas draws them once
    /// and slides that picture.
    Moved { drawing_id: String, serial: u64, hide: Rc<HashSet<String>>, page: Option<Rc<Vec<Value>>>, moved: Rc<Vec<Value>>, bounds: fl_doc::shape_kinds::ShapeBox, shift: Option<(f64, f64)> },
    /// A pixel brush stroke: the tiles it has reached and its own picture of them, drawn over the page by the card (`dab/`).
    Dab(dab::DabLive),
    /// A tile map as a tile tool has it so far: the drawing's cells in place of its own (`tile/`). `drawing_id` is None when the layer has no
    /// drawing here yet (the first stroke makes one).
    Cells { layer_id: String, drawing_id: Option<String>, frame: f64, columns: i64, rows: i64, cells: Rc<Vec<u32>> },
}

impl Live {
    /// The shapes a line or shape being drawn stands for, as the document would have them (for sharing the ink, and tests).
    pub fn stroke_shapes(&self) -> Option<Vec<Value>> {
        match self {
            Live::Stroke(shapes) => Some(shapes.clone()),
            Live::Line(line) => Some(line.shapes()),
            _ => None,
        }
    }
}

/// A shape being dragged out.
struct ShapeDrag {
    kind: ShapeKind,
    start: (f64, f64),
    cur: ToolPointer,
}

/// The little ring the bucket sends out where it poured.
#[derive(Clone, Debug, PartialEq)]
pub struct Pop {
    pub x: f64,
    pub y: f64,
    pub color: String,
    pub at: std::time::Instant,
}

pub struct Draw {
    /// The colour boxes' gradients, so a shape drawn with a gradient box gets its gradient laid across its own size.
    pub grad_wells: Option<crate::app::colours::gradients::Handle>,
    stroke: Option<(Tool, VectorStroke)>,
    erase: Option<Gesture>,
    drag: Option<ShapeDrag>,
    last_end: Option<End>,
    last_erase: Option<End>,
    pub settings: DrawSettings,
    /// The shape tools' settings (outline thickness, corner radius, sides and points, dashes and arrows).
    pub shape: ShapeSettings,
    /// The paint bucket's options.
    pub fill: FillOptions,
    /// How strongly the magnetic lasso clings to an edge, 1 (only right beside it) to 10 (from a good way off).
    pub cling: f64,
    /// Mirror drawing: the way and where the lines stand.
    pub mirror: mirror::MirrorSettings,
    /// What snaps to what (View > Snapping).
    pub snap: SnapSettings,
    /// What snapped last, for the canvas to draw.
    pub snap_show: SnapShow,
    /// Layers a new drawing was started on over the last one (the canvas keeps the ghost for them), and the frame that is for.
    pub tracing: Option<Tracing>,
    /// The friendly reasons a stroke did not happen, for the canvas to say.
    pub hints: Vec<String>,
    /// Notes for the toast at the bottom of the window (what the commands say when they cannot).
    pub says: Vec<String>,
    /// A brush made from the selection, for the options to take as the pixel brush: its picture and size.
    pub brush_made: Option<(serde_json::Value, usize)>,
    /// Panels to bring up (by id), after a repeat is made.
    pub requests: Vec<String>,
    /// Lines just tidied into shapes: what to say, and the history step to take back if the person keeps their line.
    pub tidied: Vec<String>,
    /// The kinds of layer each tool works on, by tool id (the registry's), for a stroke to find the layer it goes on.
    pub tool_layers: std::collections::HashMap<String, Vec<String>>,
    /// Something changed that the picture of the stroke needs drawing again for.
    pub live_changed: bool,
    /// The selection tool has something to get ready in a quiet frame (the host asks for one).
    pub prep_wanted: bool,
    /// The pixel brush in hand, and its stroke while the pen is down.
    pub dab: dab::Dab,
    /// The text being typed into (`text.rs`).
    pub text: text::TextState,
    /// The tile tools and the tile workspace's state (`tile/`).
    pub tile: tile::TileDraw,
    /// The pixel tools (pencil, eraser, shading, dither, spray, shapes and the bucket on a pixel layer).
    pub px: pixel::Pixel,
    /// The soft paint and chalk tools' options, and their stroke while the pen is down.
    pub media: media::Media,
    /// The Slice tool: which slice is picked, and a drag in progress.
    pub slice: pixel::slices::SliceTool,
    /// The pen, edit points and the other point tools (`gestures/`).
    pub gest: gestures::Gestures,
    /// The Transform tool's box and what it has done so far (`transform/`).
    pub xf: transform::Xform,
    /// Several picked layers being moved together (`many.rs`).
    pub many: many::Many,
    /// The page on screen is the camera's picture, as the last frame had it (for the pictures of half-made things).
    camera_now: bool,
    /// A button a message offers (its words and the command it runs), for the host to put on the toast.
    pub offers: Vec<(String, String)>,
    /// What the Zoom tool asked the canvas for, for the host to carry out.
    pub view_acts: Vec<gestures::zoom::ViewAct>,
    /// Lines drawn with the Path to follow tool, for the host to make the in-betweens follow.
    pub paths_drawn: Vec<Vec<Value>>,
    /// Where the Notes tool was clicked, for the host to start notes there.
    pub note_clicks: Vec<(f64, f64)>,
    /// The pen of the Marks tool (what it draws with, the stroke in hand), shared with the options, the commands and the canvas.
    pub marks: crate::app::marks::Shared,
    /// Marks the pen finished, for the host to keep (asking once where marks belong).
    pub marks_done: Vec<serde_json::Value>,
    /// Detail, Keep and Face as the recording in hand was made with (a change redoes it).
    pub rec_seen: (f64, bool, bool),
    /// The last recording is still the latest step: the commands to play it or record it again are on.
    pub rec_latest: Rc<std::cell::Cell<bool>>,
    /// What the Offset path card shows on the stage while it is open: the drawing and its shapes as they will be.
    pub offset_preview: crate::app::edit::offset_card::Preview,
    /// Commands a toast's button asked for, for the host to run (by id).
    pub asked_for: Rc<RefCell<Vec<String>>>,
    /// What the merge and the eraser made, so the next rub-out starts from the exact shapes.
    items: Rc<RefCell<ItemCache>>,
    seed: u64,
    editor: Editor,
    pub sel: SelectState,
    clip: Clipboard,
    /// A picture of what was just copied, for the host to put on the computer's clipboard.
    pub copied: Option<egui::ColorImage>,
    /// A picture from another app, held while the big picture question is answered.
    outside: Option<std::sync::Arc<egui::ColorImage>>,
    /// What Frameling copied last, so Paste takes the newer of shapes and pixels.
    last_copied: Option<paste_in::Copied>,
    kinds: ShapeKinds,
    /// Commands for the tools to run on the next frame (the shell's table puts them here).
    pub cmds: Rc<RefCell<Vec<ToolCmd>>>,
    /// Something is copied (the Paste command is greyed until it is).
    /// What the commands need to know about the clipboard and the selection (`commands::HAS_*`).
    pub clip_has: Rc<std::cell::Cell<u8>>,
    pub pop: Option<Pop>,
    /// The pixel bucket's run of fills on the same colour, for the one-time tip about Only touching.
    pub fill_streak: pixel::fill::Streak,
    /// Where the pointer is over the canvas with nothing pressed, for the brush ring and where a stroke would start.
    pub hover: Option<(f64, f64)>,
    hover_spot: Option<(f64, f64)>,
    pub cursor: Cursor,
    /// The pointer is drawn by the overlay (a pencil) this frame, so the system's is hidden over the canvas.
    pub hide_pointer: bool,
    live_gen: u64,
    /// Enter was pressed this frame (it closes a polygon or lasso left open).
    pub enter: bool,
    /// Enter is held down now (so the pen knows when a held key lets go).
    pub enter_down: bool,
    /// The eyedropper is down.
    picking: bool,
    /// Shift, Alt and Ctrl as the last press or move of the gesture had them.
    held_mods: Option<(bool, bool, bool)>,
    /// A press is in hand (a stroke, a drag, a marquee): Undo and Escape call it off before anything else.
    pub pressing: std::rc::Rc<std::cell::Cell<bool>>,
    /// The press was called off: the rest of it (its moves and its lift) is let go by, up to the next press.
    dropped: bool,
    /// A right press with the pencil or the brush, not yet moved far enough to be a drag: a drag rubs out, a click opens the menu.
    right_wait: Option<RightWait>,
    /// A right-click with the pencil or the brush ended without a drag: the host opens the right-click menu (taken when read).
    pub right_menu: bool,
    /// The other boards a pixel stroke has reached, while the press lasts (`across.rs`).
    pub(crate) across: across::Across,
    /// The colour the eyedropper ended on, for the host to put in the recent colours.
    pub picked: Option<String>,
}

impl Default for Draw {
    fn default() -> Self {
        Draw {
            stroke: None,
            erase: None,
            drag: None,
            last_end: None,
            last_erase: None,
            settings: DrawSettings::default(),
            shape: ShapeSettings::default(),
            fill: FillOptions::default(),
            cling: 5.0,
            mirror: Default::default(),
            snap: SnapSettings::default(),
            snap_show: SnapShow::default(),
            tracing: None,
            hints: Vec::new(),
            says: Vec::new(),
            brush_made: None,
            requests: Vec::new(),
            tidied: Vec::new(),
            tool_layers: Default::default(),
            live_changed: false,
            prep_wanted: false,
            dab: dab::Dab::default(),
            text: text::TextState::default(),
            tile: tile::TileDraw::default(),
            px: pixel::Pixel::default(),
            grad_wells: None,
            media: media::Media::default(),
            slice: Default::default(),
            gest: Default::default(),
            xf: Default::default(),
            many: Default::default(),
            camera_now: false,
            offers: Vec::new(),
            view_acts: Vec::new(),
            paths_drawn: Vec::new(),
            note_clicks: Vec::new(),
            marks: Rc::new(RefCell::new(crate::app::marks::load())),
            marks_done: Vec::new(),
            rec_seen: (0.5, false, false),
            rec_latest: Rc::default(),
            offset_preview: Rc::default(),
            asked_for: Rc::default(),
            items: Rc::default(),
            seed: 0,
            editor: Editor::default(),
            sel: SelectState::default(),
            clip: Clipboard::default(),
            copied: None,
            outside: None,
            last_copied: None,
            kinds: kinds::kinds(),
            cmds: Rc::default(),
            clip_has: Rc::default(),
            pop: None,
            fill_streak: Default::default(),
            hover: None,
            hover_spot: None,
            cursor: Cursor::Default,
            hide_pointer: false,
            live_gen: 0,
            enter: false,
            enter_down: false,
            picking: false,
            held_mods: None,
            pressing: std::rc::Rc::default(),
            dropped: false,
            right_wait: None,
            right_menu: false,
            across: Default::default(),
            picked: None,
        }
    }
}

fn key(store: &Store) -> (String, String) {
    (store.doc().get("id").and_then(Value::as_str).unwrap_or("").to_string(), store.ui().active_layer_id.clone().unwrap_or_default())
}

/// For the recorded sessions in the tests: they were made when a shape was filled with the fill box and outlined with the stroke box, and the
/// bucket poured the fill box. A and B now stand the other way round for those tools, so a test swaps them round the tool's press, which gives
/// the same pictures.
#[cfg(test)]
pub(crate) fn old_order_for(store: &mut Store, tool: &str, paint_wells: bool) -> bool {
    let swaps = !paint_wells && matches!(tool, "rect" | "ellipse" | "polygon" | "star" | "fill");
    if swaps {
        store.set_ui_with(fl_doc::colour::swap_colours);
    }
    swaps
}

/// What the colour boxes say shapes are drawn with: a shape is filled with colour A and outlined with colour B, and a line is drawn in A.
fn colours_of(store: &Store) -> Colours {
    let ui = store.ui();
    let (fill, stroke) = fl_doc::colour::shape_colours(ui);
    Colours { fill, stroke, line: ui.color.clone() }
}

/// `shapes.ts` and `polystar.ts` refuse a shape that would be invisible.
const INVISIBLE: &str = "Colour A and colour B are both set to none, so the shape would be invisible. Pick a colour for one of them.";

impl Draw {
    pub fn new() -> Draw {
        Draw::default()
    }

    /// True while a gesture is open.
    pub fn busy(&self) -> bool {
        self.stroke.is_some() || self.erase.is_some() || self.drag.is_some() || self.sel.busy() || self.dab.gesture.is_some() || self.media.gesture.is_some() || self.px.busy() || self.tile.busy() || self.slice.drag.is_some() || self.gest_pressed() || self.xf_pressed() || self.many.busy()
    }

    fn snap_cx<'a>(&'a self, store: &'a Store) -> SnapCx<'a> {
        SnapCx::new(store.doc(), store.ui().frame, &store.ui().selection, store.ui().active_layer_id.as_deref(), &self.snap).with_kinds(&self.kinds)
    }

    /// Tells the tools what the frame's pen events came to, in order.
    pub fn apply(&mut self, outs: &[Out], cx: &mut Cx) {
        for o in outs {
            self.apply_one(o, cx);
        }
    }

    fn apply_one(&mut self, o: &Out, cx: &mut Cx) {
        if self.dropped {
            if !matches!(o, Out::Down { .. }) {
                return;
            }
            self.dropped = false;
        }
        match o {
            Out::Down { ptr, tool, right_click, .. } => {
                self.held_mods = Some((ptr.shift, ptr.alt, ptr.modifier));
                // The pencil and the brush: a right press waits to see whether it is a drag (rub out) or a click (the menu).
                if *right_click && right_erases(tool) {
                    self.right_wait = Some(RightWait { at: *ptr, tool: tool.clone() });
                    return;
                }
                // A right-click in the Pixel workspace paints with colour B for that one stroke (B stands in for A, and goes back after).
                self.px.swapped = *right_click && self.px.opts.paint_wells && self.pixel_swap(tool, cx);
                // Colour B is none and a right-click erases: the eraser takes this one stroke.
                let tool = if std::mem::take(&mut self.px.erase_right) { "eraser" } else { tool.as_str() };
                if let Some(t) = Tool::of(tool) {
                    // A stroke goes on the layer of the kind it writes: the other half of the pair, made when it is not there.
                    if self.begin_stroke(tool, cx) {
                        self.down(t, ptr, cx);
                    }
                }
            }
            Out::Move { ptr, .. } => {
                self.held_mods = Some((ptr.shift, ptr.alt, ptr.modifier));
                if let Some(w) = &self.right_wait {
                    if !is_drag(w.at, *ptr, cx.zoom) {
                        return;
                    }
                    let w = self.right_wait.take().expect("checked");
                    self.right_erase_down(&w, cx);
                }
                self.move_to(ptr, cx)
            }
            // The keys are read once a frame, not with each sample, so a Shift or Alt let go in the same instant as the button (a quick
            // hand, or a test driver) would already be up when the last sample is handled. The press ends as the keys were held in it.
            Out::Up { ptr, .. } => {
                if self.right_wait.take().is_some() {
                    self.held_mods = None;
                    self.right_menu = true;
                    return;
                }
                self.px.erase_as = None;
                let mut p = *ptr;
                if let Some((shift, alt, modifier)) = self.held_mods.take() {
                    (p.shift, p.alt, p.modifier) = (shift, alt, modifier);
                }
                self.up(&p, cx);
                self.pixel_unswap(cx);
            }
            Out::Cancel { .. } => {
                self.right_wait = None;
                self.px.erase_as = None;
                self.cancel(cx);
                self.pixel_unswap(cx);
            }
            Out::Hover { ptr, .. } => self.hover_to(ptr, cx),
            _ => {}
        }
    }

    /// A right drag with the pencil or the brush: the same tool rubs out, as wide as it paints. On a pixel layer the pixel eraser takes the
    /// stroke at the tool's own size; on a vector layer the eraser does. Whatever colour B is.
    fn right_erase_down(&mut self, w: &RightWait, cx: &mut Cx) {
        if on_pixel_layer(cx.store) {
            self.px.erase_as = Some(match w.tool.as_str() {
                "pencil" => self.px.opts.brush_size,
                _ => self.dab.brush.size.max(1.0),
            });
        }
        if self.begin_stroke("eraser", cx) {
            self.down(Tool::Eraser, &w.at, cx);
        }
    }

    /// `beginStroke`: moves you to the layer the stroke should go on, making it first when it is not there. False when the stroke can't go
    /// ahead, with the reason said where the pen is.
    fn begin_stroke(&mut self, tool: &str, cx: &mut Cx) -> bool {
        let Some(layers) = self.tool_layers.get(tool) else { return true };
        let begun = anywhere::begin_stroke(cx.store, cx.choices, tool, layers);
        for s in begun.says {
            self.says.push(s.text);
        }
        match begun.refused {
            Some(why) => {
                self.hints.push(why);
                false
            }
            None => true,
        }
    }

    /// The tool in hand wants the Enter that is coming, so the shell does not take it for Play.
    pub fn takes_enter(&self, store: &Store) -> bool {
        self.pen_wants_enter(&store.ui().tool)
    }

    /// Is something open that Enter is there to finish (a lasso, polygon or magnetic lasso between clicks, a pen path, a tile shape, a Transform change)? Then
    /// Enter is that tool's, and it does not also play the animation.
    pub fn holds_enter(&self) -> bool {
        self.lasso_open() || self.psel_open() || self.gest.pen.path.is_some() || self.tile.shape.draft.len() >= 3 || self.xf_dirty()
    }

    /// Once a frame: the commands the shell queued, the answers that came, and a tool's pointer.
    pub fn frame(&mut self, cx: &mut Cx) {
        self.camera_now = cx.camera;
        self.sync_select_prefs(cx.choices);
        self.gest_left(cx);
        let done = self.editor.pump(cx.store, cx.choices, &mut self.tracing);
        for d in done {
            self.live_changed = true;
            self.finish(d, cx.store);
        }
        self.many_pump(cx);
        self.pump_select(cx);
        self.text_look_take();
        self.text_frame(cx);
        self.text_look_tell();
        self.psel_watch(cx);
        self.tsel_watch(cx);
        self.psel_follow(cx);
        self.xf_watch(cx);
        self.sync_clip_flags();
        if !self.enter_down {
            self.gest.pen.enter_held = false;
        }
        if std::mem::take(&mut self.enter) && (self.close_open_lasso(cx) || self.psel_close_open(cx) || (cx.store.ui().tool == "tile-shape" && self.tile_key("Enter", cx)) || self.pen_end_open(cx) || self.xf_enter(cx) || self.pen_enter_after_close(&cx.store.ui().tool.clone(), self.enter_down)) {
            self.live_changed = true;
        }
        self.run_cmds(cx);
        self.px.float_open.set(self.px.float_changed());
        self.pressing.set(self.busy());
        // What a command changed behind an open transform's back puts it back now, not a frame later.
        self.xf_watch(cx);
        self.record_tick(cx);
        self.record_retune(cx);
        self.rec_latest.set(self.record_latest(cx.store));
        self.hold_tick();
        self.media_tick();
        self.prep_wanted = matches!(Tool::of(&cx.store.ui().tool), Some(Tool::Select(_))) && self.prep_select(cx);
        if self.pop.as_ref().is_some_and(|p| p.at.elapsed().as_millis() > 420) {
            self.pop = None;
            self.live_changed = true;
        }
    }

    fn say(&mut self, r: EditResult) {
        if let Some(h) = r.hint() {
            self.hints.push(h.to_string());
        }
    }

    /// What an edit that went through (or did not) leaves behind.
    fn finish(&mut self, d: Done, store: &mut Store) {
        if d.result != EditResult::Ok {
            return self.say(d.result);
        }
        match d.then {
            Then::Nothing => {}
            Then::StrokeEnd(e) => self.last_end = Some(e),
            Then::Select(ids) => store.set_ui(UiPatch { selection: Some(ids), ..Default::default() }),
            Then::Pasted(ids) => {
                self.note_pasted(store);
                store.set_ui(UiPatch { selection: Some(ids), ..Default::default() });
            }
            Then::Pop { x, y, color } => self.pop = Some(Pop { x, y, color, at: std::time::Instant::now() }),
        }
    }

    /// `editActiveDrawing`: changes the active drawing in one undo step, asking first (the sheet) when the frame needs a question answered.
    pub(super) fn edit(&mut self, cx: &mut Cx, label: &str, opts: EditOpts, then: Then, recipe: impl FnOnce(&mut Draft, &edit::Target) + 'static) {
        let _p = crate::app::prof::span("edit.submit");
        let done = self.editor.submit(cx.store, cx.choices, &mut self.tracing, label, opts, Box::new(recipe), then);
        drop(_p);
        if let Some(d) = done {
            let _p = crate::app::prof::span("edit.finish");
            self.finish(d, cx.store);
        }
    }

    pub(super) fn edit_with(&mut self, cx: &mut Cx, label: &str, coalesce: Option<String>, then: Then, recipe: impl FnOnce(&mut Draft, &edit::Target) + 'static) {
        let opts = EditOpts { coalesce: coalesce.as_deref(), adds: false, ..Default::default() };
        let _p = crate::app::prof::span("edit.submit");
        let done = self.editor.submit(cx.store, cx.choices, &mut self.tracing, label, opts, Box::new(recipe), then);
        drop(_p);
        if let Some(d) = done {
            let _p = crate::app::prof::span("edit.finish");
            self.finish(d, cx.store);
        }
    }

    /// Drawing on a page with no layers makes the layer the tool draws on first, rather than asking you to.
    fn make_first_layer(&mut self, t: Tool, cx: &mut Cx) {
        if !list(cx.store.doc(), "layers").is_empty() {
            return;
        }
        match first_layer_kind(t) {
            Some(FirstLayer::Vector) => {
                fl_doc::tl::ops::Ops::new(cx.store, fl_doc::tl::ops::Behave::from_choices(cx.choices)).add_vector_layer(Some(None));
            }
            Some(FirstLayer::Pixel) => {
                fl_doc::tl::ops::Ops::new(cx.store, fl_doc::tl::ops::Behave::from_choices(cx.choices)).add_raster_layer(Some(None));
            }
            Some(FirstLayer::Tiles) => {
                // Adding a tilemap picks the tile brush; keep the tile tool in hand.
                let tool = cx.store.ui().tool.clone();
                self.tile.tiles.borrow_mut().add_tilemap_layer(cx.store, Some(None));
                cx.store.set_ui(UiPatch { tool: Some(tool), ..Default::default() });
            }
            None => {}
        }
    }

    /// `canEdit`: the layer can take this kind of edit, or the reason why not is said.
    fn can_edit(&mut self, store: &Store, t: Tool) -> bool {
        let (li, problem) = active_layer(store.doc(), store.ui().active_layer_id.as_deref());
        if let Some(p) = problem {
            self.say(p);
            return false;
        }
        let kind = li.and_then(|i| s(&list(store.doc(), "layers")[i], "kind"));
        if kind != Some("vector") {
            self.hints.push(match t {
                Tool::Shape(k) => format!("{} draw on vector layers. Pick a vector layer in the timeline first.", k.what()),
                _ => format!("{} draws on vector layers for now. Pick a vector layer in the timeline first.", t.what()),
            });
            return false;
        }
        true
    }

    pub fn down(&mut self, t: Tool, e: &ToolPointer, cx: &mut Cx) {
        self.make_first_layer(t, cx);
        // The pencil on the pointer's marks follows it through a stroke too, not only while nothing is pressed.
        self.hover = Some((e.x, e.y));
        self.sync_view_factor(cx);
        match t {
            // Select says its own reason for a layer it cannot work on.
            Tool::PixelSelect(mode) => return self.psel_down(mode, e, cx),
            Tool::Select(way) => {
                self.sync_select_prefs(cx.choices);
                // A double click on text types into it, before the handles the first click put round it can take the press: on small
                // words they cover most of it.
                if way == select::Way::Box && self.select_double_text(e, cx) {
                    return;
                }
                // With several layers picked, a press on the art of any of them picks them all up.
                if self.many_down(t, e, cx) {
                    return;
                }
                // A press on a Transform handle is the Transform code's (the options of the selection tool).
                if self.select_xf_down(e, cx) {
                    return;
                }
                self.select_down(way, e, cx);
                return self.prime_move(cx);
            }
            // The bucket says its own reasons too.
            Tool::Fill => return self.bucket_down(e, cx),
            // Lasso fill says its own reasons too.
            Tool::LassoFill => return self.lasso_fill_down(e, cx),
            // So does the eyedropper: it reads the page, so any layer will do.
            Tool::Eyedropper => return self.pick_down(e, cx),
            // The text tool opens or moves the caret, on vector layers (it says its own reason for others).
            Tool::Text => return self.text_down(e, cx),
            // The soft paint and chalk tools say their own reasons too.
            Tool::Media(t) => return self.media_down(t, e, cx),
            // The tile tools say their own reasons too.
            Tool::Tile(t) => return self.tile_down(t, e, cx),
            // The slice tool says its own reason.
            Tool::Slice => return self.slice_down(e, cx),
            // The clone stamp says its own reasons.
            Tool::Clone => return self.clone_down(e, cx),
            // The pen and the other point tools say their own reasons too.
            Tool::Gesture(k) => return self.gest_down(k, e, cx),
            // Transform says its own reasons too.
            Tool::Transform => {
                if !self.many_down(t, e, cx) {
                    self.xf_down(e, cx);
                }
                return;
            }
            Tool::Soften(k) => return self.soften_down(k, e, cx),
            _ => {}
        }
        // The pixel tools take the pen on a pixel layer.
        if self.pixel_down(t, e, cx) {
            return;
        }
        // The pixel brush, and the Brush on a pixel layer, paint dabs.
        if t == Tool::Dab || (t == Tool::Brush && on_pixel_layer(cx.store)) {
            return self.dab_down(e, cx);
        }
        if !self.can_edit(cx.store, t) {
            return;
        }
        self.live_changed = true;
        if let Tool::Shape(k) = t {
            return self.shape_down(k, e, cx);
        }
        if t == Tool::Eraser {
            return self.erase_down(e, cx);
        }
        let ui = cx.store.ui();
        let (tool_id, vt, size) = match t {
            Tool::Brush => ("brush", VectorTool::Brush, ui.brush.size),
            _ => ("pencil", VectorTool::Pencil, self.settings.pencil_size),
        };
        let mut brush = match t {
            Tool::Brush => ui.brush.clone(),
            _ => pencil_brush_tipped(size, self.settings.pencil_tip),
        };
        brush.size = size;
        let tp = cx.pen.tool(tool_id).copied().unwrap_or_else(fl_pen::settings::ToolPen::plain);
        let dynamics = VectorDynamics::new(vt, &tp, cx.pen.pen.tilt_amount, brush.thinning, Some(&e.reading()));
        brush.thinning = dynamics.thinning;
        // A stamp line gets a seed of its own, so its jitter is the same every time it is drawn.
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15) ^ (e.time.to_bits());
        let brush = if t == Tool::Brush { brush_for_line(&brush, 1.0 + (self.seed % (1 << 30)) as f64) } else { brush };
        let color = ui.color.clone();
        let from = self.last_end.as_ref().filter(|l| (l.doc.as_str(), l.layer.as_str()) == (key(cx.store).0.as_str(), key(cx.store).1.as_str())).map(|l| (l.x, l.y));
        let sc = SnapCx::new(cx.store.doc(), cx.store.ui().frame, &cx.store.ui().selection, cx.store.ui().active_layer_id.as_deref(), &self.snap).with_kinds(&self.kinds);
        let mut stroke = VectorStroke::new(brush, &color, dynamics, &sc);
        stroke.sheet_paper = self.media.dry.paper;
        stroke.even = !self.settings.mouse_thins;
        // Hold to tidy: watched only where it can work (not on a merge layer, not with mirror drawing).
        let possible = !is_merge(cx.store) && self.mirror.active(cx.store).is_none();
        if t == Tool::Pencil && self.settings.pencil_clean && self.settings.pencil_tip != fl_doc::tool_options::PencilTip::Chisel {
            // Clean line: the hand's path is fitted with a few curves when the pen lifts. A square tip gives it square ends and sharp corners.
            stroke.clean = Some(size);
            stroke.clean_square = self.settings.pencil_tip == fl_doc::tool_options::PencilTip::Square;
        } else if let Some(mode) = quick::mode_for(possible, cx.choices.remembered_choice(quick::TIDY_CHOICE).as_deref()) {
            stroke.hold = Some(quick::QuickHold::new(mode, cx.zoom, self.settings.hold_ms));
        }
        stroke.start_from_last(e, from, cx.zoom, &sc);
        self.snap_show = stroke.snap.show.clone();
        self.hover_spot = None;
        self.stroke = Some((t, stroke));
    }

    pub fn move_to(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.hover = Some((e.x, e.y));
        if self.many.busy() {
            self.many_move(e, cx);
        } else if self.xf_pressed() {
            self.xf_move(e, cx);
        } else if self.gest_pressed() {
            self.gest_move(e, cx);
        } else if self.text.dragging() {
            self.text_move(e, cx);
        } else if self.tile.busy() {
            self.tile_move(e, cx);
        } else if self.px.sg.is_some() {
            self.psel_move(e, cx);
        } else if self.px.busy() {
            self.pixel_move(e, cx);
        } else if self.slice.drag.is_some() {
            self.slice_move(e, cx);
        } else if self.dab.gesture.is_some() {
            self.dab_move(e, cx);
        } else if self.media.gesture.is_some() {
            self.media_move(e, cx);
        } else if self.stroke.is_some() {
            let sc = SnapCx::new(cx.store.doc(), cx.store.ui().frame, &cx.store.ui().selection, cx.store.ui().active_layer_id.as_deref(), &self.snap).with_kinds(&self.kinds);
            let (_, st) = self.stroke.as_mut().expect("checked");
            st.add(e, cx.zoom, &sc);
            self.snap_show = st.snap.show.clone();
            self.live_changed = true;
        } else if self.erase.is_some() {
            self.erase_sweep(e, cx);
        } else if self.drag.is_some() {
            self.shape_move(e, cx);
        } else if self.sel.busy() {
            self.select_move(e, cx);
        } else if self.picking {
            self.pick_move(e, cx);
        }
    }

    pub fn up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.hover = Some((e.x, e.y));
        self.live_changed = true;
        if self.many.busy() {
            self.many_up(e, cx);
        } else if self.xf_pressed() {
            self.xf_up(e, cx);
        } else if self.gest_pressed() {
            self.gest_up(e, cx);
        } else if self.text.dragging() {
            self.text_up();
        } else if self.tile.busy() {
            self.tile_up(e, cx);
        } else if self.px.sg.is_some() {
            self.psel_up(e, cx);
        } else if self.px.busy() {
            self.pixel_up(e, cx);
        } else if self.slice.drag.is_some() {
            self.slice_up(cx);
        } else if self.dab.gesture.is_some() {
            self.dab_up(e, cx);
        } else if self.media.gesture.is_some() {
            self.media_up(e, cx);
        } else if let Some((_, mut st)) = self.stroke.take() {
            let sc = SnapCx::new(cx.store.doc(), cx.store.ui().frame, &cx.store.ui().selection, cx.store.ui().active_layer_id.as_deref(), &self.snap).with_kinds(&self.kinds);
            st.finish(e, cx.zoom, &sc);
            self.snap_show = SnapShow::default();
            self.commit_stroke(st, cx);
        } else if self.erase.is_some() {
            self.erase_up(e, cx);
        } else if self.drag.is_some() {
            self.shape_up(e, cx);
        } else if self.sel.busy() {
            self.select_up(e, cx);
        } else if self.picking {
            self.pick_up(cx);
        }
    }

    /// Undo or Escape in the middle of a press: what the press was doing is called off, as if it never started, and the rest of it is
    /// let go by. False when no press is in hand.
    pub fn cancel_press(&mut self, cx: &mut Cx) -> bool {
        if !self.busy() {
            return false;
        }
        self.cancel(cx);
        self.pixel_unswap(cx);
        self.dropped = true;
        self.live_changed = true;
        self.pressing.set(false);
        true
    }

    pub fn cancel(&mut self, cx: &mut Cx) {
        if self.busy() {
            self.live_changed = true;
        }
        self.gest_cancel();
        self.many_cancel(cx);
        if self.xf_pressed() {
            self.xf_cancel_drag();
        }
        self.stroke = None;
        self.erase = None;
        self.drag = None;
        self.picking = false;
        self.dab.gesture = None;
        self.across = Default::default();
        self.slice.drag = None;
        self.pixel_cancel();
        self.psel_cancel();
        self.tile_cancel();
        self.media.gesture = None;
        self.snap_show = SnapShow::default();
        self.select_cancel(cx);
        self.text_up();
    }

    /// The pointer over the canvas with nothing pressed: the ring, where a stroke would start, and what the selection tool is over.
    pub fn hover_to(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let tool = Tool::of(&cx.store.ui().tool);
        let was = self.hover;
        self.sync_view_factor(cx);
        self.hover = Some((e.x, e.y));
        if self.tile.alt_held != e.alt {
            self.tile.alt_held = e.alt;
            self.live_changed = true;
        }
        // A polygon waiting for its next corner follows the pointer.
        self.px.rubber_to((e.x, e.y), self.cling, cx.zoom);
        self.cursor = Cursor::Default;
        match tool {
            Some(Tool::Brush | Tool::Pencil) => {
                self.cursor = Cursor::Crosshair;
                // Where the next stroke would start, when that is not under the pointer.
                let on_vector = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref()).0.is_some_and(|i| s(&list(cx.store.doc(), "layers")[i], "kind") == Some("vector"));
                let sc = self.snap_cx(cx.store);
                let hit = (on_vector && crate::app::snap::draw_snap_on(&sc)).then(|| find_draw_snap(&sc, (e.x, e.y), cx.zoom, e.modifier, None)).flatten();
                self.snap_show = hit.as_ref().map(|h| h.show()).unwrap_or_default();
                self.hover_spot = hit.map(|h| h.pt);
            }
            Some(Tool::Gesture(k)) => {
                self.cursor = Cursor::Crosshair;
                self.gest_hover(k, e, cx);
            }
            Some(t @ Tool::Transform) => self.cursor = self.many_hover(t, e, cx).unwrap_or_else(|| self.xf_hover(e, cx)),
            Some(Tool::Eraser | Tool::Dab | Tool::Clone | Tool::Soften(_)) => self.cursor = Cursor::Crosshair,
            Some(t @ Tool::Select(_)) => {
                self.sync_select_prefs(cx.choices);
                self.cursor = match self.many_hover(t, e, cx).or_else(|| self.select_xf_hover(e, cx)) {
                    Some(c) => c,
                    None => self.select_hover(e, cx),
                };
            }
            Some(_) => self.cursor = Cursor::Crosshair,
            None => {}
        }
        if was != self.hover {
            self.live_changed = true;
        }
    }

    /// The pointer left the canvas.
    pub fn hover_gone(&mut self) {
        if self.hover.take().is_some() {
            self.hover_spot = None;
            self.snap_show = SnapShow::default();
            self.live_changed = true;
        }
    }

    pub fn hover_spot(&self) -> Option<(f64, f64)> {
        self.hover_spot
    }

    // ---------------------------------------------------------------- strokes

    /// Hold to tidy: the pen may have stayed still long enough since the last frame. A frame is asked for when the wait is over.
    fn hold_tick(&mut self) {
        let now = quick::now();
        let Some((_, st)) = self.stroke.as_mut() else { return };
        if st.poll_hold(now) {
            self.live_changed = true;
            if let Some(q) = st.hold.as_ref().and_then(|h| h.shape.as_ref()) {
                self.hints.push(format!("{}. Drag to change it, lift to keep it.", quick::label(q)));
            }
        }
    }

    /// How long until the pen has stayed still long enough to tidy the line, if one is being waited for.
    pub fn hold_wait(&self) -> Option<std::time::Duration> {
        let (_, st) = self.stroke.as_ref()?;
        st.hold.as_ref()?.waiting(quick::now()).map(|s| std::time::Duration::from_secs_f64(s + 0.02))
    }

    fn commit_stroke(&mut self, st: VectorStroke, cx: &mut Cx) {
        let Some(shape) = st.commit_shape() else { return };
        let (hold_shape, peeked) = st.hold.as_ref().map(|h| (h.shape.clone(), h.peeked.clone())).unwrap_or_default();
        let stroke_value = shape.clone();
        let then = match st.end() {
            Some((x, y)) => {
                let (doc, layer) = key(cx.store);
                Then::StrokeEnd(End { doc, layer, x, y })
            }
            None => Then::Nothing,
        };
        let shapes = self.with_mirrors(cx.store, vec![shape]);
        let mirror = self.mirror.active(cx.store);
        st.seed_renderer(&shapes, mirror.as_ref().map(|m| (m, cx.store.doc(), &self.kinds)));
        self.add_drawn_then(cx, if st.clean.is_some() { "Draw clean line" } else { "Draw stroke" }, shapes, then);
        let Some(id) = stroke_value.get("id").and_then(Value::as_str).map(String::from) else { return };
        if let Some(q) = hold_shape {
            // The pen held and the clean shape was showing: the line is swapped for it, as a step of its own.
            self.tidy_by_id(cx, &id, &q);
        } else if let Some(q) = peeked {
            // Nobody has said yes or no yet and the pen held on a clear shape: ask, gently (the line stays as drawn).
            if cx.choices.remembered_choice(quick::TIDY_CHOICE).is_none() {
                let q2 = self.cmds.clone();
                let id2 = id.clone();
                let opts = fl_doc::choices::AskOpts { matters: None, gently: Some(fl_doc::choices::Gently::Undo(None)) };
                let shape = q.clone();
                let _ = cx.choices.with_choice(
                    quick::TIDY_CHOICE,
                    move |v| {
                        if v == "on" {
                            q2.borrow_mut().push(clip::ToolCmd::Edit(crate::app::edit::cmds::EditCmd::TidyStroke { id: id2.clone(), shape: shape.clone() }));
                        }
                    },
                    &opts,
                );
            }
        }
    }

    /// Swaps the stroke with this id for the clean shape, as one undo step of its own (so undoing the tidy gives the line back).
    pub(super) fn tidy_by_id(&mut self, cx: &mut Cx, id: &str, q: &fl_geom::quickshape::QuickShape) -> bool {
        let before = active_shapes(cx.store);
        let Some(i) = before.iter().position(|v| s(v, "id") == Some(id) && s(v, "type") == Some("stroke")) else { return false };
        let mut next = before;
        next[i] = quick::stroke_to_shape(&next[i], q);
        self.set_shapes(cx, "Tidy into a shape", next, Then::Nothing);
        self.tidied.push(format!("Tidied into {}.", fl_geom::quickshape::quick_name(q)));
        true
    }

    /// Tidies every picked brush line that clearly is a shape. How many were.
    pub(super) fn tidy_selected(&mut self, cx: &mut Cx) -> usize {
        let picked: Vec<Value> = clip::selected_shapes(cx.store).into_iter().filter(|v| s(v, "type") == Some("stroke")).collect();
        let made: Vec<(String, fl_geom::quickshape::QuickShape)> = picked.iter().filter_map(|v| Some((s(v, "id")?.to_string(), fl_geom::quickshape::recognise_shape(&quick::points_of(v), cx.zoom)?))).collect();
        if made.is_empty() {
            return 0;
        }
        let next: Vec<Value> = active_shapes(cx.store).into_iter().map(|v| match made.iter().find(|(id, _)| s(&v, "id") == Some(id.as_str()) && s(&v, "type") == Some("stroke")) {
            Some((_, q)) => quick::stroke_to_shape(&v, q),
            None => v,
        }).collect();
        self.set_shapes(cx, "Tidy into a shape", next, Then::Nothing);
        made.len()
    }

    /// What was drawn and, when mirror drawing is on, its reflections (`addDrawn`).
    fn with_mirrors(&self, store: &Store, shapes: Vec<Value>) -> Vec<Value> {
        let Some(m) = self.mirror.active(store) else { return shapes };
        let copies = m.reflect(store.doc(), &self.kinds, &shapes, false);
        [shapes, copies].concat()
    }

    /// The shapes being drawn and their reflections, for the picture over the page (`withMirror`).
    fn live_with_mirrors(&self, store: &Store, shape: Value) -> Vec<Value> {
        match self.mirror.active(store) {
            Some(m) => {
                let copies = m.reflect(store.doc(), &self.kinds, std::slice::from_ref(&shape), true);
                [vec![shape], copies].concat()
            }
            None => vec![shape],
        }
    }

    /// Adds what was drawn: pushed on top on a normal layer, merged in on a merge layer (`addShapes`).
    pub(super) fn add_drawn_then(&mut self, cx: &mut Cx, label: &str, shapes: Vec<Value>, then: Then) {
        if !is_merge(cx.store) {
            return self.edit(cx, label, EditOpts { adds: true, ..Default::default() }, then, move |d, t| {
                // Only the new shapes are put in, so a drawing of thousands costs what the one stroke does.
                for sh in shapes {
                    d.append(&path!["drawings", &t.drawing_id, "shapes"], sh);
                }
            });
        }
        let before = active_shapes(cx.store);
        let next = {
            let cache = self.items.borrow();
            match (Shapes::read(&before, &cache), Shapes::read(&shapes, &cache)) {
                (Some(have), Some(incoming)) => {
                    let r = with_env(|env| fl_geom::merge::merge_shapes(&have.items, &incoming.items, &fl_geom::merge::MergeOptions::default(), env));
                    drop(cache);
                    let next = merge_values(&have, &incoming, &r.shapes, &mut self.items.borrow_mut());
                    Some((next, r.added.iter().map(|i| i.to_string()).collect::<Vec<String>>()))
                }
                _ => None,
            }
        };
        let Some((next, added)) = (match next { Some(n) => Some(n), None => return self.say(EditResult::WrongKind) }) else { return };
        // What gets selected is the shapes that hold the new paint.
        let then = match then {
            Then::Select(_) => Then::Select(added),
            Then::Pasted(_) => Then::Pasted(added),
            other => other,
        };
        self.set_shapes(cx, label, next, then);
    }

    /// `editActiveDrawing(label, 'vector', d => d.shapes = next)`.
    pub(super) fn set_shapes(&mut self, cx: &mut Cx, label: &str, next: Vec<Value>, then: Then) {
        self.set_shapes_with(cx, label, next, then, None)
    }

    pub(super) fn set_shapes_with(&mut self, cx: &mut Cx, label: &str, next: Vec<Value>, then: Then, coalesce: Option<&str>) {
        self.edit_with(cx, label, coalesce.map(String::from), then, move |d, t| {
            if let Some(slot) = d.at(&path!["drawings", &t.drawing_id, "shapes"]) {
                *slot = Value::Array(next);
            }
        });
    }

    // ---------------------------------------------------------------- the shapes

    fn shape_down(&mut self, kind: ShapeKind, e: &ToolPointer, cx: &mut Cx) {
        let ui = cx.store.ui();
        if kind != ShapeKind::Line && fl_doc::colour::shape_colours(ui) == (None, None) {
            self.hints.push(INVISIBLE.into());
            return;
        }
        let sc = self.snap_cx(cx.store);
        let (start, show) = snap_pt(&sc, (e.x, e.y), cx.zoom, e.modifier, false, None);
        self.snap_show = show;
        self.snap_show = SnapShow::default();
        self.drag = Some(ShapeDrag { kind, start, cur: *e });
    }

    /// Where the drag ends: a line's end can follow the guides (and Shift picks from their directions too).
    fn end_at(&mut self, start: (f64, f64), kind: ShapeKind, e: &ToolPointer, cx: &Cx) -> ToolPointer {
        let sc = self.snap_cx(cx.store);
        let (mut out, show) = (*e, SnapShow::default());
        let _ = show;
        match kind {
            ShapeKind::Line => {
                let (p, constrained, show) = snap_line_end(&sc, start, (e.x, e.y), cx.zoom, e.modifier, e.shift);
                out.x = p.0;
                out.y = p.1;
                if constrained {
                    out.shift = false;
                }
                self.snap_show = show;
            }
            // The polygon and the star snap their corner without knowing where they started.
            ShapeKind::Polygon | ShapeKind::Star => {
                let (p, show) = snap_pt(&sc, (e.x, e.y), cx.zoom, e.modifier, false, None);
                out.x = p.0;
                out.y = p.1;
                self.snap_show = show;
            }
            _ => {
                let (p, show) = snap_pt(&sc, (e.x, e.y), cx.zoom, e.modifier, false, Some(start));
                out.x = p.0;
                out.y = p.1;
                self.snap_show = show;
            }
        }
        out
    }

    fn shape_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(d) = &self.drag else { return };
        let (start, kind) = (d.start, d.kind);
        let cur = self.end_at(start, kind, e, cx);
        if let Some(d) = &mut self.drag {
            d.cur = cur;
        }
        self.live_changed = true;
    }

    /// The shape tools' settings with the vanishing points they follow now: the document's, while the perspective guides show and the
    /// perspective snap target is on (Ctrl lets go of them).
    fn shape_cfg(&self, store: &Store, bypass: bool) -> ShapeSettings {
        let mut cfg = self.shape.clone();
        let sc = self.snap_cx(store);
        cfg.vps = crate::app::snap::vanishing_points(&sc, bypass);
        cfg
    }

    /// A newly drawn shape with the colour boxes' gradients on it, when they hold gradients (`withWellGradients`).
    pub(super) fn with_well_gradients(&self, store: &Store, shape: &mut Value) {
        let Some(w) = &self.grad_wells else { return };
        let ui = store.ui();
        let w = w.borrow();
        // The inside takes box A's gradient and the outline box B's.
        let (a, b) = fl_doc::colour::shape_colours(ui);
        let fill = w.stroke.as_ref().filter(|_| a.is_some());
        let stroke = w.fill.as_ref().filter(|_| b.is_some());
        if fill.is_some() || stroke.is_some() {
            crate::app::colours::gradients::with_well_gradients(shape, fill, stroke);
        }
    }

    fn shape_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(d) = self.drag.take() else { return };
        let cur = self.end_at(d.start, d.kind, e, cx);
        self.snap_show = SnapShow::default();
        let colours = colours_of(cx.store);
        let cfg = self.shape_cfg(cx.store, cur.modifier);
        let shape = shape_tool::make_shape(d.kind, d.start, (cur.x, cur.y), cur.shift, cur.alt, &colours, &cfg, None);
        if let Some(mut shape) = shape {
            self.with_well_gradients(cx.store, &mut shape);
            let label = format!("Draw {}", d.kind.label().to_lowercase());
            let shapes = self.with_mirrors(cx.store, vec![shape]);
            self.add_drawn_then(cx, &label, shapes, Then::Nothing);
        }
    }

    // ---------------------------------------------------------------- the eraser

    fn eraser_pen(&self, e: &ToolPointer, cx: &Cx) -> f64 {
        let tp = cx.pen.tool("eraser").copied().unwrap_or_else(fl_pen::settings::ToolPen::plain);
        size_factor(&tp, cx.pen.pen.tilt_amount, &e.reading())
    }

    /// Half the eraser size (more or less with a pen's pressure or tilt), but never so small it's hard to hit a thin line.
    pub fn reach(&self, zoom: f64, pen: f64) -> f64 {
        (self.settings.eraser_size * pen / 2.0).max(3.0 / zoom)
    }

    fn erase_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let ui = cx.store.ui();
        let (li, _) = active_layer(cx.store.doc(), ui.active_layer_id.as_deref());
        let lid = li.and_then(|i| s(&list(cx.store.doc(), "layers")[i], "id")).unwrap_or("").to_string();
        let drawing = active_drawing(cx.store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("vector"));
        let shapes: Option<Vec<Value>> = drawing.as_deref().map(|d| list(d, "shapes").to_vec()).filter(|s| !s.is_empty());
        let way = if cx.choices.current_choice("eraser.vectorWay").as_deref() == Some("whole") { EraserWay::Whole } else { EraserWay::Bit };
        let Some(shapes) = shapes else {
            // Nothing on this frame to erase. A gesture with no drawing just does nothing.
            self.erase = Some(Gesture::start(&lid, None, false, EraserWay::Bit, Vec::new(), &self.items.borrow(), cx.store.doc(), &self.kinds));
            return;
        };
        let (doc, _) = key(cx.store);
        // Shift+click rubs out in a straight line from where the last rub ended: the sweep walks the whole way there.
        let mirror = self.mirror.active(cx.store);
        let lasts = match (&self.last_erase, e.shift) {
            (Some(l), true) if l.doc == doc && l.layer == lid => mirror.map_or_else(|| vec![(l.x, l.y)], |m| m.spots(l.x, l.y)).into_iter().map(Some).collect(),
            _ => Vec::new(),
        };
        let mut g = Gesture::start(&lid, Some(&shapes), is_merge(cx.store), way, lasts, &self.items.borrow(), cx.store.doc(), &self.kinds);
        let reach = self.reach(cx.zoom, self.eraser_pen(e, cx));
        for (i, p) in mirror.map_or_else(|| vec![(e.x, e.y)], |m| m.spots(e.x, e.y)).into_iter().enumerate() {
            g.sweep(i, p.0, p.1, reach, cx.store.doc(), &self.kinds);
        }
        self.last_erase = Some(End { doc, layer: lid, x: e.x, y: e.y });
        self.erase = Some(g);
    }

    fn erase_sweep(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let reach = self.reach(cx.zoom, self.eraser_pen(e, cx));
        let mirror = self.mirror.active(cx.store);
        let Some(g) = &mut self.erase else { return };
        for (i, p) in mirror.map_or_else(|| vec![(e.x, e.y)], |m| m.spots(e.x, e.y)).into_iter().enumerate() {
            if g.sweep(i, p.0, p.1, reach, cx.store.doc(), &self.kinds) {
                self.live_changed = true;
            }
        }
        let (doc, _) = key(cx.store);
        self.last_erase = Some(End { doc, layer: g.layer_id.clone(), x: e.x, y: e.y });
    }

    fn erase_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.erase_sweep(e, cx);
        let Some(g) = self.erase.take() else { return };
        let done = g.done(&mut self.items.borrow_mut());
        match done {
            ErasedDone::Shapes(shapes, label) => self.set_shapes(cx, label, shapes, Then::Nothing),
            ErasedDone::Lines(gone) => {
                // The shapes as the edit finds them, so a new key made first (a held frame) is taken out of too.
                self.edit_with(cx, "Erase lines", None, Then::Nothing, move |d, t| {
                    if let Some(Value::Array(shapes)) = d.at(&path!["drawings", &t.drawing_id, "shapes"]) {
                        shapes.retain(|v| !gone.contains(s(v, "id").unwrap_or("")));
                    }
                });
            }
            ErasedDone::Nothing => {}
        }
    }

    // ---------------------------------------------------------------- what is showing

    /// What is being made, for the canvas to draw over (or, for the eraser, in place of) the picture.
    #[cfg(test)]
    pub fn live(&self, store: &Store) -> Option<Live> {
        self.live_with(store, &|_| true)
    }

    /// `live`, where `fits` says whether the canvas can show a box of the page as a picture to slide (a move then costs nothing to
    /// draw again); where it cannot, the shapes are made again as they go.
    pub fn live_with(&self, store: &Store, fits: &dyn Fn(&fl_doc::shape_kinds::ShapeBox) -> bool) -> Option<Live> {
        if let Some(d) = self.dab_live().or_else(|| self.px.live()).or_else(|| self.xf_pixel_live()).or_else(|| self.media_live()) {
            return Some(Live::Dab(d));
        }
        if let Some(l) = self.tile_live(store) {
            return Some(l);
        }
        if let Some(l) = self.text_try_live(store) {
            return Some(l);
        }
        if let Some(l) = self.pixel_text_live() {
            return Some(l);
        }
        if let Some(l) = self.gest_live(store, self.camera_now) {
            return Some(l);
        }
        if let Some((drawing_id, shapes)) = self.offset_preview.borrow().clone() {
            return Some(Live::Erased { drawing_id, shapes });
        }
        if let Some((_, st)) = &self.stroke {
            // A plain line is drawn from its outline, and so is each of its reflections when mirror drawing is on.
            let mirror = self.mirror.active(store);
            if let Some(line) = st.live_lines(mirror.as_ref().map(|m| (m, store.doc(), &self.kinds))) {
                return Some(Live::Line(line));
            }
            return st.live_shape().map(|sh| Live::Stroke(self.live_with_mirrors(store, sh)));
        }
        if let Some(d) = &self.drag {
            let colours = colours_of(store);
            let cfg = self.shape_cfg(store, d.cur.modifier);
            return shape_tool::make_shape(d.kind, d.start, (d.cur.x, d.cur.y), d.cur.shift, d.cur.alt, &colours, &cfg, Some("live")).map(|sh| Live::Stroke(self.live_with_mirrors(store, sh)));
        }
        if let Some(l) = self.select_live(store, fits) {
            return Some(l);
        }
        if let Some(l) = self.xf_live(store) {
            return Some(l);
        }
        let g = self.erase.as_ref()?;
        let shapes = g.live_shapes()?;
        let ui = store.ui();
        let d = active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame)?;
        let d = &*d;
        Some(Live::Erased { drawing_id: s(d, "id")?.to_string(), shapes })
    }

    /// The layers drawn over the ghost on this frame (forgotten once you go to another frame).
    pub fn tracing_at(&mut self, frame: f64) -> HashSet<String> {
        if self.tracing.as_ref().is_some_and(|t| t.frame != frame) {
            self.tracing = None;
        }
        self.tracing.as_ref().map(|t| t.layers.clone()).unwrap_or_default()
    }
}

/// `pencilBrush`: thin, even and close to the hand.
pub fn pencil_brush(size: f64) -> fl_format::types::BrushSettings {
    serde_json::from_value(serde_json::json!({"size": size, "thinning": 0.1, "smoothing": 0.4, "streamline": 0.4, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true})).expect("the pencil's brush reads")
}

/// How thin the chisel is next to its length, and the angle it is held at (degrees, counting up from flat).
const CHISEL_THIN: f64 = 0.25;
const CHISEL_ANGLE: f64 = 45.0;

/// The pencil's brush with the tip the user picked: round is the plain line, the others are a flat pen nib (`tip.flat`) swept along the
/// line, upright on the page: a square one, or a thin chisel at 45 degrees.
pub fn pencil_brush_tipped(size: f64, tip: fl_doc::tool_options::PencilTip) -> fl_format::types::BrushSettings {
    use fl_doc::tool_options::PencilTip;
    let mut b = pencil_brush(size);
    let nib = match tip {
        PencilTip::Round => return b,
        PencilTip::Square => serde_json::json!({"kind": "nib", "flat": true, "roundness": 1, "nibAngle": 0, "angle": "upright"}),
        PencilTip::Chisel => serde_json::json!({"kind": "nib", "flat": true, "roundness": CHISEL_THIN, "nibAngle": CHISEL_ANGLE, "angle": "upright"}),
    };
    b.tip = Some(serde_json::from_value(nib).expect("the pencil's tip reads"));
    b
}

/// The corners of the pencil's tip around a point, `r` out from the middle, for the ring that shows where the line would land. None for
/// the round tip (a circle is drawn for that).
pub fn pencil_tip_corners(tip: fl_doc::tool_options::PencilTip, x: f64, y: f64, r: f64) -> Option<Vec<[f64; 2]>> {
    use fl_doc::tool_options::PencilTip;
    match tip {
        PencilTip::Round => None,
        PencilTip::Square => Some(fl_geom::tip_ribbon::flat_rect(x, y, r, r, 0.0)),
        PencilTip::Chisel => Some(fl_geom::tip_ribbon::flat_rect(x, y, r, r * CHISEL_THIN, -CHISEL_ANGLE.to_radians())),
    }
}

/// The active layer is a pixel layer, so the Brush paints dabs on it.
pub(crate) fn on_pixel_layer(store: &Store) -> bool {
    active_layer(store.doc(), store.ui().active_layer_id.as_deref()).0.is_some_and(|i| s(&list(store.doc(), "layers")[i], "kind") == Some("pixel"))
}

/// The active layer is a tilemap layer, so the Select tool picks cells.
pub(super) fn on_tile_layer(store: &Store) -> bool {
    active_layer(store.doc(), store.ui().active_layer_id.as_deref()).0.is_some_and(|i| s(&list(store.doc(), "layers")[i], "kind") == Some("tilemap"))
}

pub(super) fn is_merge(store: &Store) -> bool {
    let (li, _) = active_layer(store.doc(), store.ui().active_layer_id.as_deref());
    li.is_some_and(|i| {
        let l = &list(store.doc(), "layers")[i];
        s(l, "kind") == Some("vector") && s(l, "drawMode") == Some("merge")
    })
}

pub(super) fn active_shapes(store: &Store) -> Vec<Value> {
    let ui = store.ui();
    active_drawing(store.doc(), ui.active_layer_id.as_deref(), ui.frame).as_deref().filter(|d| s(d, "kind") == Some("vector")).map(|d| list(d, "shapes").to_vec()).unwrap_or_default()
}

/// The merged list as values: shapes that came through as they were keep their values, new ones are written out.
pub(super) fn merge_values(have: &Shapes, incoming: &Shapes, merged: &[fl_geom::merge::Item], cache: &mut ItemCache) -> Vec<Value> {
    // `settle` writes anything it does not know out afresh; the incoming stroke is known to `incoming`.
    let first = have.settle(merged, cache);
    merged.iter().zip(first).map(|(it, v)| if incoming.items.iter().any(|x| Rc::ptr_eq(x, it)) { incoming.values(std::slice::from_ref(it)).remove(0) } else { v }).collect()
}

/// A right press with the pencil or the brush, held until it moves.
struct RightWait {
    at: ToolPointer,
    tool: String,
}

/// The tools whose right drag rubs out (and whose right-click opens the menu).
pub fn right_erases(tool: &str) -> bool {
    matches!(tool, "pencil" | "brush" | "pixel-brush")
}

/// Has the press moved far enough to be a drag? About 4 screen pixels, whatever the zoom.
fn is_drag(from: ToolPointer, to: ToolPointer, zoom: f64) -> bool {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    (dx * dx + dy * dy).sqrt() * zoom.max(1e-6) >= 4.0
}
