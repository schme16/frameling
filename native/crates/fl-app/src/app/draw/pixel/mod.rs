//! The pixel tools on a pixel layer: the pencil, the eraser, shading, the dither brush and the spray, rectangles, ellipses and lines, and the
//! paint bucket (`src/pixel/tools.ts`, `src/tools/pixelStroke.ts`, `pixelSession.ts`, `fill.ts`). The pixel brush (dabs) is `dab/`.
//!
//! Every tool works on a `PixelEdit`: the tiles of the drawing it reaches, with mirror drawing, the palette lock and the selection applied to
//! each pixel. The canvas shows the edit through the dab tile overlay (the page's own picture of the drawing is left off while it does), and
//! when the pen lifts the drawing's block is written once, as one undo step on the same step names today's tools use.
//! Held to `native/goldens/pixel/scenes.json.gz` (`test/native/pixel.gen.test.ts`).

pub mod brush_cmds;
pub mod way_cmds;
pub mod commands;
pub mod cursor;
pub mod edit;
pub mod fill;
pub mod gradient;
pub mod lasso_fill;
pub mod select;
pub mod settings;
pub mod shapes;
pub mod slices;
pub mod slices_panel;
pub mod stroke;
pub mod words;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod jumble_tests;

use super::dab::session::Placed;

/// What a right-click does with a painting tool when colour B is none: `erase`, or `hint` (say to pick a colour B).
pub const RIGHT_NO_BACK: &str = "pixel.rightClickNoBack";
const NO_BACK_HINT: &str = "Colour B is set to none, so there is nothing to right-click paint with. Pick a colour B first.";
use super::edit::active_layer;
use super::{Cx, Draw, Tool};
use crate::app::draw::shape_tool::Kind as ShapeKind;
use edit::PixelEdit;
use fl_doc::colour::parse_hex;
use fl_doc::jv::{f_or, list, s};
use fl_pen::dynamics::{flow_factor, size_factor};
use fl_pen::js_round;
use fl_pen::settings::ToolPen;
use fl_pen::stream::ToolPointer;
use fl_pixel::ink::Ink;
use fl_pixel::jumble::{jumble, jumble_cells};
use fl_pixel::mask::Mask;
use fl_pixel::px::{doc_to_pixel, pixel_size_through_camera};
use fl_pixel::raster::Px;
use fl_pixel::spray::{seeded, spray_cells, Seeded, SPRAY_DENSITY};
use fl_pixel::thick::{outline_thickness, Thickness};
use serde_json::Value;
use settings::PixelOpts;
use shapes::{paint_pixel_shape, PixelShapeKind, ShapeColours};
use std::cell::RefCell;
use std::rc::Rc;
use stroke::PixelStroke;

pub const BAD_COLOUR: &str = "That colour isn't something I can paint with. Pick one from the Colours panel.";
pub const INVISIBLE: &str = "Colour A and colour B are both set to none, so the shape would be invisible. Pick a colour for one of them.";
const ONE_COLOUR: &str = "Shading steps along the palette, and this one has fewer than two colours. Add some in the Palette panel.";

/// Which pixel tool a tool is, when it is one of those that draw on pixels with ink.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inked {
    Pencil,
    Eraser,
    Shade,
    Dither,
}

enum Gesture {
    Ink { stroke: Box<PixelStroke>, label: &'static str, adds: bool },
    Shape { edit: Box<PixelEdit>, kind: PixelShapeKind, start: Px, size: f64, label: &'static str },
    Spray(Box<SprayState>),
    Jumble(Box<JumbleState>),
    Gradient { edit: Box<PixelEdit>, drag: gradient::Drag, big: bool, pixel_size: f64 },
}

/// A jumble in progress: the edit, and how it stirs.
pub struct JumbleState {
    pub edit: Box<PixelEdit>,
    /// What the stirring is seeded from, so the part on another board stirs the same way.
    seed: u32,
    rng: Seeded,
    last: Option<Px>,
    size: f64,
    strength: f64,
    empty: bool,
}

/// A spray in progress: the edit, and what the cloud is made of.
pub struct SprayState {
    pub edit: Box<PixelEdit>,
    ink: Ink,
    /// What the cloud is seeded from, so the part on another board scatters the same way.
    seed: u32,
    rng: Seeded,
    last: Option<Px>,
    radius: f64,
    density: f64,
}

/// The part of a shape on another board (`across.rs`): its edit, and where the press was in that board's own pixels.
pub struct ShapePart {
    pub edit: Box<PixelEdit>,
    kind: PixelShapeKind,
    start: Px,
    size: f64,
    /// Where that board sits on the page: the vanishing points are the open board's, so they are shifted by this.
    offset: (f64, f64),
}

pub use gradient::GradientPart;

/// Where the last stroke ended, for Shift+click straight lines: one layer of one document.
#[derive(Clone, Debug, PartialEq)]
struct LastEnd {
    doc: String,
    layer: String,
    at: Px,
}

#[derive(Default)]
pub struct Pixel {
    pub opts: PixelOpts,
    gesture: Option<Gesture>,
    last_end: Option<LastEnd>,
    /// The pixel selection: painting stays inside it (`selection()` is what painting sees, with lifted pixels where they are now).
    pub sel: Option<Mask>,
    /// Selections made by clicking words, which take the words and not the pixels under them (`words.rs`).
    letters: Vec<words::Letters>,
    pub(in crate::app::draw) float: Option<select::Floating>,
    /// The next block landed joins the last undo step of this name when it follows straight on (a number box stepped with the arrows).
    pub(in crate::app::draw) join_as: Option<String>,
    pub(in crate::app::draw) sg: Option<select::Gesture>,
    pub(in crate::app::draw) hist: select::History,
    /// What a new pick does, and the wand's settings.
    pub select: select::SelectOpts,
    /// What Copy took from a pixel layer, for Paste.
    pub clip: Option<select::PixelClip>,
    /// A pixel copy has been made (the commands read this to know Paste is on).
    pub clip_set: bool,
    /// This stroke paints with colour B (a right-click in the Pixel workspace): A and B are swapped until it ends.
    pub swapped: bool,
    /// This right-click stroke erases, because colour B is none (and the remembered answer says to).
    pub erase_right: bool,
    /// A right drag with the pencil or the brush rubs out at this size (the tool's own), not the eraser's.
    pub erase_as: Option<f64>,
    /// The lasso being drawn is lasso fill's: closing it paints the inside rather than selecting it (`lasso_fill.rs`).
    pub fill_loop: bool,
    /// The clock the spray seeds itself from (milliseconds); tests set it, otherwise the real one is read.
    pub clock_ms: Option<f64>,
    /// Pasted or moved pixels are still floating: Undo puts them back before it reaches the drawing's own steps.
    pub float_open: std::rc::Rc<std::cell::Cell<bool>>,
}

/// How much a pixel brush size is scaled to come out the size you see (`cameraSizeFactor`, `src/tools/view-size.ts`): 1 unless the canvas is
/// looking through a camera that is zoomed, and then the layer's own camera matrix decides, since a layer at another depth moves at another speed.
/// The pen modifier's size factor (`pen_size_factor`) multiplies it once pen modifiers are there to ask.
/// How many page pixels wide one art pixel of the layer is (1 for a layer that isn't pixels).
pub fn layer_pixel_size(doc: &Value, layer_id: Option<&str>) -> f64 {
    fl_doc::doc::find_layer(doc, layer_id).filter(|l| l.get("kind").and_then(Value::as_str) == Some("pixel")).map_or(1.0, |l| f_or(l, "pixelSize", 1.0).max(1.0))
}

pub fn camera_size_factor(doc: &Value, frame: f64, layer_id: Option<&str>, through: bool) -> f64 {
    if !through || !list(doc, "editing").is_empty() {
        return 1.0;
    }
    let Some(cam) = fl_doc::camera::camera_layer_of(doc).filter(|c| fl_doc::jv::has(c, "visible")) else { return 1.0 };
    let Some(view) = fl_doc::camera::camera_view_on(doc, cam, frame) else { return 1.0 };
    let m = match fl_doc::doc::find_layer(doc, layer_id) {
        Some(l) => fl_doc::camera::layer_camera_matrix(doc, l, Some(&view)),
        None => Some(fl_doc::camera::camera_matrix(doc, &view, 1.0)),
    };
    fl_doc::camera::size_through_camera(m.as_ref()) * crate::app::stream::pen::size_factor()
}

impl Pixel {
    pub fn busy(&self) -> bool {
        self.gesture.is_some() || self.sg.is_some()
    }

    /// The selection, when it is on this grid.
    pub(super) fn mask_for(&self, w: usize, h: usize) -> Option<Mask> {
        self.selection().filter(|m| m.width == w && m.height == h)
    }

    fn view_size(&self, size: f64) -> f64 {
        pixel_size_through_camera(size, self.opts.view_factor) as f64
    }

    /// The tile picture of the edit in progress, for the canvas to show.
    pub(super) fn live(&self) -> Option<Rc<RefCell<super::dab::session::Session>>> {
        match self.gesture.as_ref() {
            Some(Gesture::Ink { stroke, .. }) => Some(stroke.edit.session.clone()),
            Some(Gesture::Shape { edit, .. } | Gesture::Gradient { edit, big: false, .. }) => Some(edit.session.clone()),
            Some(Gesture::Jumble(st)) => Some(st.edit.session.clone()),
            Some(Gesture::Spray(st)) => Some(st.edit.session.clone()),
            Some(Gesture::Gradient { .. }) => None,
            None => self.float_live(),
        }
    }
}

/// The block of a pixel drawing, as placed pixels.
/// A pixel drawing's bytes as the store holds them: shared, not copied (a big layer is tens of megabytes).
pub fn block_shared(d: &Value, blobs: &fl_format::load::Blobs) -> std::sync::Arc<Vec<u8>> {
    super::dab::block_of(Some(d), blobs, false).0.pixels
}

pub fn block_placed(d: &Value, blobs: &fl_format::load::Blobs) -> Placed {
    let (b, _) = super::dab::block_of(Some(d), blobs, false);
    Placed { x: b.x, y: b.y, width: b.width, height: b.height, pixels: b.pixels.as_ref().clone(), changed: None }
}

fn pencil_tool_id(t: Tool) -> &'static str {
    match t {
        Tool::Eraser => "eraser",
        Tool::Shade => "shade",
        Tool::Dither => "dither",
        Tool::Spray => "spray",
        Tool::Jumble => "jumble",
        _ => "pencil",
    }
}

impl Draw {
    /// The pen came down with a pixel tool on a pixel layer. Returns false when the tool is not one that works on pixels here (the vector
    /// side takes it), true when this took the gesture or said why it could not.
    pub(super) fn pixel_down(&mut self, t: Tool, e: &ToolPointer, cx: &mut Cx) -> bool {
        let pixel_only = matches!(t, Tool::Shade | Tool::Dither | Tool::Spray | Tool::Jumble | Tool::Gradient);
        let drawable = matches!(t, Tool::Pencil | Tool::Eraser | Tool::Shade | Tool::Dither | Tool::Spray | Tool::Jumble | Tool::Gradient | Tool::Shape(ShapeKind::Rect | ShapeKind::Ellipse | ShapeKind::Line));
        if !drawable {
            return false;
        }
        let (li, problem) = active_layer(cx.store.doc(), cx.store.ui().active_layer_id.as_deref());
        let layer = li.map(|i| list(cx.store.doc(), "layers")[i].clone());
        let on_pixel = layer.as_ref().is_some_and(|l| s(l, "kind") == Some("pixel"));
        if !on_pixel && !pixel_only {
            return false;
        }
        if let Some(p) = problem {
            self.say(p);
            return true;
        }
        let Some(layer) = layer.filter(|_| on_pixel) else {
            let what = match t {
                Tool::Shade => "Shading",
                Tool::Dither => "The dither brush",
                Tool::Gradient => "The gradient tool",
                Tool::Jumble => "Jumble",
                _ => "The spray",
            };
            self.hints.push(format!("{what} works on pixel layers. Pick a pixel layer in the timeline first."));
            return true;
        };
        self.live_changed = true;
        match t {
            Tool::Pencil | Tool::Eraser | Tool::Shade | Tool::Dither => self.ink_down(t, &layer, e, cx),
            Tool::Spray => self.spray_down(&layer, e, cx),
            Tool::Jumble => self.jumble_down(&layer, e, cx),
            Tool::Gradient => self.gradient_down(&layer, e, cx),
            Tool::Shape(k) => self.px_shape_down(k, &layer, e, cx),
            _ => {}
        }
        true
    }

    /// Sets the size factor from the camera and the layer's pixels, so a pixel tool comes out the size it looks: a size counts page
    /// pixels, as a vector tool's does, so 16 is 2 art pixels on a layer whose pixels are 8 wide (whole pixels, never less than 1).
    pub(super) fn sync_view_factor(&mut self, cx: &Cx) {
        let (doc, ui) = (cx.store.doc(), cx.store.ui());
        let layer = ui.active_layer_id.as_deref();
        self.px.opts.view_factor = camera_size_factor(doc, ui.frame, layer, cx.camera) / layer_pixel_size(doc, layer);
    }

    fn tool_pen(&self, cx: &Cx, id: &str) -> ToolPen {
        cx.pen.tool(id).copied().unwrap_or_else(ToolPen::plain)
    }

    fn ink_down(&mut self, t: Tool, layer: &Value, e: &ToolPointer, cx: &mut Cx) {
        let Some((mut stroke, label, adds)) = self.ink_make(t, layer, e, cx, None) else { return };
        let here = stroke.cell(e.x, e.y);
        let from = if e.shift { self.last_pixel_end(cx.store, layer) } else { None };
        match from {
            Some(f) => stroke.begin_line(f, here),
            None => stroke.begin(here),
        }
        let size = match t {
            Tool::Eraser => self.px.erase_as.unwrap_or(self.px.opts.eraser_size),
            Tool::Dither => self.px.opts.dither_size,
            _ => self.px.opts.brush_size,
        };
        self.px.gesture = Some(Gesture::Ink { stroke, label, adds });
        self.across_begin(super::across::Kind::Ink(t), size, adds, layer, e, cx);
    }

    /// The stroke a pixel tool paints with, not yet begun. `over` is a board that is not the open one, when this is the part of a stroke that
    /// has run onto it (`across.rs`); the stroke is then on that board's own drawing and grid.
    fn ink_make(&mut self, t: Tool, layer: &Value, e: &ToolPointer, cx: &mut Cx, over: Option<&super::across::Target>) -> Option<(Box<PixelStroke>, &'static str, bool)> {
        let inked = match t {
            Tool::Eraser => Inked::Eraser,
            Tool::Shade => Inked::Shade,
            Tool::Dither => Inked::Dither,
            _ => Inked::Pencil,
        };
        let ui = cx.store.ui().clone();
        let o = self.px.opts.clone();
        let (colour, size, perfect, ink, label): ([u8; 4], f64, bool, Option<Ink>, &'static str) = match inked {
            Inked::Pencil => {
                let Some(c) = parse_hex(&ui.color) else {
                    self.hints.push(BAD_COLOUR.into());
                    return None;
                };
                (c, self.px.view_size(o.brush_size), o.perfect, None, "Draw pixels")
            }
            Inked::Eraser => ([0, 0, 0, 0], self.px.view_size(self.px.erase_as.unwrap_or(o.eraser_size)), false, None, "Erase pixels"),
            Inked::Shade => {
                let p = edit::doc_palette(cx.store.doc());
                if p.colors.len() < 2 {
                    self.hints.push(ONE_COLOUR.into());
                    return None;
                }
                ([0, 0, 0, 255], self.px.view_size(o.brush_size), o.perfect, Some(Ink::shade(&p, o.shade_lighter)), "Shade pixels")
            }
            Inked::Dither => {
                let Some(a) = parse_hex(&ui.color) else {
                    self.hints.push(BAD_COLOUR.into());
                    return None;
                };
                let b = ui.fill_color.as_deref().and_then(parse_hex);
                ([0, 0, 0, 255], self.px.view_size(o.dither_size), false, Some(Ink::dither(o.dither_pattern, a, b)), "Dither pixels")
            }
        };
        let adds = ink.is_none() && colour[3] > 0;
        let pe = match over {
            Some(target) => PixelEdit::on_board(cx.store, target, &o),
            None => PixelEdit::new(cx.store, layer, &o, self.px.selection().as_ref(), adds),
        };
        let mut stroke = Box::new(PixelStroke::new(pe, colour, size, o.brush_shape, perfect, ink).anchored(o.even_anchor));
        let tp = self.tool_pen(cx, pencil_tool_id(t));
        stroke.scale(size_factor(&tp, cx.pen.pen.tilt_amount, &e.reading()));
        Some((stroke, label, adds))
    }

    /// The part of a pixel stroke on another board: begun where the path began and brought up to the pointer (`trail`, in the open board's
    /// space; `offset` is how far this board's corner is from the open board's).
    pub(super) fn ink_part(&mut self, t: Tool, target: &super::across::Target, trail: &[ToolPointer], offset: (f64, f64), cx: &mut Cx) -> Option<super::across::Body> {
        let first = super::across::Across::shifted(trail.first()?, offset);
        let (mut stroke, _, _) = self.ink_make(t, &target.layer, &first, cx, Some(target))?;
        let here = stroke.cell(first.x, first.y);
        stroke.begin(here);
        for e in &trail[1..] {
            ink_feed(t, &mut stroke, &super::across::Across::shifted(e, offset), cx);
        }
        Some(super::across::Body::Ink(stroke))
    }

    fn last_pixel_end(&self, store: &fl_doc::store::Store, layer: &Value) -> Option<Px> {
        let l = self.px.last_end.as_ref()?;
        (Some(l.doc.as_str()) == s(store.doc(), "id") && Some(l.layer.as_str()) == s(layer, "id")).then_some(l.at)
    }

    fn spray_down(&mut self, layer: &Value, e: &ToolPointer, cx: &mut Cx) {
        let Some(rgba) = parse_hex(&cx.store.ui().color) else { return self.hints.push(BAD_COLOUR.into()) };
        let o = self.px.opts.clone();
        let edit = Box::new(PixelEdit::new(cx.store, layer, &o, self.px.selection().as_ref(), true));
        let now = self.px.clock_ms.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0));
        let mut st = Box::new(Self::spray_state(edit, rgba, ((now as u64) & 0xffff) as u32 + 1, &o));
        self.spray_step(&mut st, e, true, cx);
        self.px.gesture = Some(Gesture::Spray(st));
        self.across_begin(super::across::Kind::Spray, o.spray_size, true, layer, e, cx);
    }

    fn spray_state(edit: Box<PixelEdit>, rgba: [u8; 4], seed: u32, o: &PixelOpts) -> SprayState {
        let ink = edit.lock(Ink::solid(rgba));
        SprayState { edit, ink, seed, rng: seeded(seed), last: None, radius: pixel_size_through_camera(o.spray_size, o.view_factor) as f64 / 2.0, density: SPRAY_DENSITY }
    }

    fn spray_go(&mut self, e: &ToolPointer, cx: &Cx) {
        let Some(Gesture::Spray(mut st)) = self.px.gesture.take() else { return };
        self.spray_step(&mut st, e, false, cx);
        self.px.gesture = Some(Gesture::Spray(st));
    }

    /// One more place the spray reaches (on this board or, shifted, on another).
    pub(super) fn spray_step(&self, st: &mut SprayState, e: &ToolPointer, first: bool, cx: &Cx) {
        let tp = self.tool_pen(cx, "spray");
        let (size, spray_size) = (size_factor(&tp, cx.pen.pen.tilt_amount, &e.reading()), self.px.opts.spray_size);
        let flow = flow_factor(&tp, &e.reading());
        let SprayState { edit, ink, rng, last, radius, density, .. } = st;
        // A pen: pressure and tilt change the size of the cloud, and how thick it is.
        *radius = (self.px.view_size(spray_size) / 2.0) * size;
        *density = 1f64.min(SPRAY_DENSITY * flow);
        let at = doc_to_pixel(e.x, e.y, edit.pixel_size);
        // Along the way too, so a fast drag still sprays an even trail.
        let from = if first { at } else { last.unwrap_or(at) };
        let steps = 1.max((at.x - from.x).abs().max((at.y - from.y).abs()));
        for i in (if first { 0 } else { 1 })..=steps {
            let (fx, fy) = (from.x as f64 + ((at.x - from.x) as f64 * i as f64) / steps as f64, from.y as f64 + ((at.y - from.y) as f64 * i as f64) / steps as f64);
            for c in spray_cells(js_round(fx) as i64, js_round(fy) as i64, *radius, *density, rng) {
                edit.paint(c.x, c.y, ink);
            }
        }
        *last = Some(at);
    }

    /// The part of a spray on another board: begun where the press began and brought up to the pointer (`trail`).
    pub(super) fn spray_part(&mut self, target: &super::across::Target, trail: &[ToolPointer], offset: (f64, f64), cx: &mut Cx) -> Option<super::across::Body> {
        let rgba = parse_hex(&cx.store.ui().color)?;
        let seed = match &self.px.gesture {
            Some(Gesture::Spray(st)) => st.seed,
            _ => 1,
        };
        let o = self.px.opts.clone();
        let mut st = Box::new(Self::spray_state(Box::new(PixelEdit::on_board(cx.store, target, &o)), rgba, seed, &o));
        for (i, e) in trail.iter().enumerate() {
            self.spray_step(&mut st, &super::across::Across::shifted(e, offset), i == 0, cx);
        }
        Some(super::across::Body::Spray(st))
    }

    /// Jumble goes down: it only moves the pixels that are there, so it adds nothing and a held frame is left as one drawing.
    fn jumble_down(&mut self, layer: &Value, e: &ToolPointer, cx: &mut Cx) {
        let o = self.px.opts.clone();
        let edit = Box::new(PixelEdit::new(cx.store, layer, &o, self.px.selection().as_ref(), false));
        let now = self.px.clock_ms.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0));
        let mut st = Box::new(Self::jumble_state(edit, ((now as u64) & 0xffff) as u32 + 1, &o));
        self.jumble_step(&mut st, e, true, cx);
        self.px.gesture = Some(Gesture::Jumble(st));
        self.across_begin(super::across::Kind::Jumble, o.jumble_size, false, layer, e, cx);
    }

    fn jumble_state(edit: Box<PixelEdit>, seed: u32, o: &PixelOpts) -> JumbleState {
        JumbleState { edit, seed, rng: seeded(seed), last: None, size: (pixel_size_through_camera(o.jumble_size, o.view_factor) as f64).min(fl_pixel::jumble::MAX_SIZE), strength: o.jumble_strength, empty: o.jumble_empty }
    }

    fn jumble_go(&mut self, e: &ToolPointer, cx: &Cx) {
        let Some(Gesture::Jumble(mut st)) = self.px.gesture.take() else { return };
        self.jumble_step(&mut st, e, false, cx);
        self.px.gesture = Some(Gesture::Jumble(st));
    }

    /// The part of a jumble on another board: stirred the same way from the start of the press, in that board's space.
    pub(super) fn jumble_part(&mut self, target: &super::across::Target, trail: &[ToolPointer], offset: (f64, f64), cx: &mut Cx) -> Option<super::across::Body> {
        let seed = match &self.px.gesture {
            Some(Gesture::Jumble(st)) => st.seed,
            _ => 1,
        };
        let o = self.px.opts.clone();
        let mut st = Box::new(Self::jumble_state(Box::new(PixelEdit::on_board(cx.store, target, &o)), seed, &o));
        for (i, e) in trail.iter().enumerate() {
            self.jumble_step(&mut st, &super::across::Across::shifted(e, offset), i == 0, cx);
        }
        Some(super::across::Body::Jumble(st))
    }

    /// Stirs the pixels under the brush, and along the way from the last place so a quick drag mixes an even trail. A pen: pressure makes the
    /// brush bigger and the stirring stronger. On this board or, shifted, on another.
    pub(super) fn jumble_step(&self, st: &mut JumbleState, e: &ToolPointer, first: bool, cx: &Cx) {
        let tp = self.tool_pen(cx, "jumble");
        let (grow, flow) = (size_factor(&tp, cx.pen.pen.tilt_amount, &e.reading()), flow_factor(&tp, &e.reading()));
        let JumbleState { edit, rng, last, size, strength, empty, .. } = st;
        let (across, how_much) = ((*size * grow).max(1.0), (*strength * flow).clamp(1.0, 100.0));
        let at = doc_to_pixel(e.x, e.y, edit.pixel_size);
        let from = if first { at } else { last.unwrap_or(at) };
        // One stir every few pixels of the drag, so the amount is how far you go and not how fast the pen reports.
        let stride = 1.max((across / 3.0).round() as i64);
        let steps = 1.max((at.x - from.x).abs().max((at.y - from.y).abs()));
        let mut i = if first { 0 } else { stride.min(steps) };
        loop {
            let (fx, fy) = (from.x as f64 + ((at.x - from.x) as f64 * i as f64) / steps as f64, from.y as f64 + ((at.y - from.y) as f64 * i as f64) / steps as f64);
            let cells: Vec<Px> = jumble_cells(js_round(fx) as i64, js_round(fy) as i64, across).into_iter().filter(|c| edit.allows(c.x, c.y) && (*empty || edit.now(c.x, c.y)[3] != 0)).collect();
            let before: Vec<[u8; 4]> = cells.iter().map(|c| edit.now(c.x, c.y)).collect();
            let after = jumble(&before, how_much, rng);
            for ((c, was), now) in cells.iter().zip(&before).zip(&after) {
                if was != now {
                    edit.set(c.x, c.y, *now);
                }
            }
            if i >= steps {
                break;
            }
            i = (i + stride).min(steps);
        }
        *last = Some(at);
    }

    fn px_shape_down(&mut self, k: ShapeKind, layer: &Value, e: &ToolPointer, cx: &mut Cx) {
        let kind = match k {
            ShapeKind::Rect => PixelShapeKind::Rect,
            ShapeKind::Ellipse => PixelShapeKind::Ellipse,
            _ => PixelShapeKind::Line,
        };
        let colours = self.shape_colours(cx.store);
        if kind != PixelShapeKind::Line && colours.fill.is_none() && colours.stroke.is_none() {
            return self.hints.push(INVISIBLE.into());
        }
        let o = self.px.opts.clone();
        let edit = Box::new(PixelEdit::new(cx.store, layer, &o, self.px.selection().as_ref(), true));
        let size = f_or(layer, "pixelSize", 1.0).max(1.0);
        let start = doc_to_pixel(e.x, e.y, size);
        let label = match kind {
            PixelShapeKind::Rect => "Draw rectangle",
            PixelShapeKind::Ellipse => "Draw ellipse",
            PixelShapeKind::Line => "Draw line",
        };
        self.px.gesture = Some(Gesture::Shape { edit, kind, start, size, label });
        self.px_shape_draw(e, cx);
        let outline = self.px.opts.outline_width;
        self.across_begin(super::across::Kind::Shape(k), outline, true, layer, e, cx);
    }

    /// The part of a shape on another board: its edit on that board's drawing, starting where the press was in that board's pixels.
    pub(super) fn shape_part(&mut self, k: ShapeKind, target: &super::across::Target, press: &[ToolPointer], offset: (f64, f64), cx: &mut Cx) -> Option<super::across::Body> {
        let kind = match k {
            ShapeKind::Rect => PixelShapeKind::Rect,
            ShapeKind::Ellipse => PixelShapeKind::Ellipse,
            _ => PixelShapeKind::Line,
        };
        let o = self.px.opts.clone();
        let edit = Box::new(PixelEdit::on_board(cx.store, target, &o));
        let size = f_or(&target.layer, "pixelSize", 1.0).max(1.0);
        let first = super::across::Across::shifted(press.first()?, offset);
        let start = doc_to_pixel(first.x, first.y, size);
        Some(super::across::Body::Shape(Box::new(ShapePart { edit, kind, start, size, offset })))
    }

    /// The shape as the drag has it now, on another board (`e` is the pointer in that board's space). A board the drag no longer reaches
    /// is put back to how it was.
    pub(super) fn shape_step(&self, sp: &mut ShapePart, e: &ToolPointer, reached: bool, cx: &Cx) {
        if !reached {
            if sp.edit.changed() {
                sp.edit.reset();
            }
            return;
        }
        let colours = self.shape_colours(cx.store);
        let thick = self.outline_thick();
        let angles = crate::app::snap::angle_steps(&self.snap_cx(cx.store));
        let here = doc_to_pixel(e.x, e.y, sp.size);
        // The perspective guides shape this part as they do the open board's, from the same vanishing points in this board's space.
        let vps = crate::app::snap::vanishing_points(&self.snap_cx(cx.store), e.modifier).into_iter().map(|(x, y)| (x - sp.offset.0, y - sp.offset.1)).collect();
        let persp = super::pixel::shapes::PixelPerspective { vps, plane: self.shape.plane };
        let persp = (sp.kind != PixelShapeKind::Line).then_some(&persp);
        paint_pixel_shape(&mut sp.edit, sp.kind, sp.start, here, e.shift, e.alt, angles, &colours, thick, persp);
    }

    /// The fill, stroke and line colours shapes are drawn with (`shapeColors`).
    pub(super) fn shape_colours(&self, store: &fl_doc::store::Store) -> ShapeColours {
        let ui = store.ui();
        // The same in the Pixel workspace as in the others: filled with colour A and outlined with colour B (either can be none).
        let (fill, stroke) = fl_doc::colour::shape_colours(ui);
        ShapeColours { fill, stroke, line: ui.color.clone() }
    }

    fn outline_thick(&self) -> Option<Thickness> {
        let o = &self.px.opts;
        o.thick_outlines.then(|| outline_thickness(true, self.px.view_size(o.outline_width), o.brush_shape)).flatten()
    }

    fn px_shape_draw(&mut self, e: &ToolPointer, cx: &Cx) {
        let colours = self.shape_colours(cx.store);
        let thick = self.outline_thick();
        let angles = crate::app::snap::angle_steps(&self.snap_cx(cx.store));
        let vps = crate::app::snap::vanishing_points(&self.snap_cx(cx.store), e.modifier);
        let persp = super::pixel::shapes::PixelPerspective { vps, plane: self.shape.plane };
        let Some(Gesture::Shape { edit, kind, start, size, .. }) = self.px.gesture.as_mut() else { return };
        let here = doc_to_pixel(e.x, e.y, *size);
        let persp = (*kind != PixelShapeKind::Line).then_some(&persp);
        paint_pixel_shape(edit, *kind, *start, here, e.shift, e.alt, angles, &colours, thick, persp);
    }

    pub(super) fn pixel_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.live_changed = true;
        match self.px.gesture.as_mut() {
            Some(Gesture::Ink { stroke, .. }) => {
                let Some(t) = Tool::of(&cx.store.ui().tool) else { return };
                let tp = cx.pen.tool(pencil_tool_id(t)).copied().unwrap_or_else(ToolPen::plain);
                stroke.scale(size_factor(&tp, cx.pen.pen.tilt_amount, &e.reading()));
                let p = stroke.cell(e.x, e.y);
                stroke.move_to(p);
                self.across_follow(e, cx);
            }
            Some(Gesture::Shape { .. }) => {
                self.px_shape_draw(e, cx);
                self.across_follow(e, cx);
            }
            Some(Gesture::Spray(_)) => {
                self.spray_go(e, cx);
                self.across_follow(e, cx);
            }
            Some(Gesture::Jumble(_)) => {
                self.jumble_go(e, cx);
                self.across_follow(e, cx);
            }
            Some(Gesture::Gradient { .. }) => {
                self.gradient_move(e, cx);
                self.across_follow(e, cx);
            }
            None => {}
        }
    }

    pub(super) fn pixel_up(&mut self, e: &ToolPointer, cx: &mut Cx) {
        self.live_changed = true;
        if matches!(self.px.gesture, Some(Gesture::Gradient { .. })) {
            return self.gradient_up(e, cx);
        }
        match self.px.gesture.as_mut() {
            Some(Gesture::Ink { stroke, .. }) => {
                let p = stroke.cell(e.x, e.y);
                stroke.move_to(p);
                self.across_follow(e, cx);
            }
            Some(Gesture::Shape { .. }) => {
                self.px_shape_draw(e, cx);
                self.across_follow(e, cx);
            }
            Some(Gesture::Spray(_)) => {
                self.spray_go(e, cx);
                self.across_follow(e, cx);
            }
            Some(Gesture::Jumble(_)) => {
                self.jumble_go(e, cx);
                self.across_follow(e, cx);
            }
            Some(Gesture::Gradient { .. }) | None => {}
        }
        let Some(g) = self.px.gesture.take() else { return };
        // The parts of this stroke on other boards (none for the tools that stay on the open one).
        let parts = self.across.finish();
        let (edit, label, adds, end): (PixelEdit, &str, bool, Option<Px>) = match g {
            Gesture::Ink { stroke, label, adds } => {
                let (edit, end) = stroke.into_parts();
                (edit, label, adds, end)
            }
            Gesture::Shape { edit, label, .. } => (*edit, label, true, None),
            Gesture::Spray(st) => (*st.edit, "Spray pixels", true, None),
            Gesture::Jumble(st) => (*st.edit, "Jumble pixels", false, None),
            Gesture::Gradient { .. } => return,
        };
        if let Some(at) = end {
            let l = LastEnd { doc: s(cx.store.doc(), "id").unwrap_or("").to_string(), layer: cx.store.ui().active_layer_id.clone().unwrap_or_default(), at };
            self.px.last_end = Some(l);
        }
        let others = super::across::written(parts);
        if !others.is_empty() {
            // Every board the stroke reached is written in one go, with the open board's part: one undo step for the whole stroke.
            let own = edit.changed().then(|| (edit.finish(), edit.from.clone()));
            self.commit_with_parts(cx, label, adds, own, others);
            return;
        }
        if !edit.changed() {
            return;
        }
        let from = edit.from.clone();
        let placed = edit.finish();
        self.commit_block(cx, label, placed, adds, from);
    }

    /// A right-click press with a tool that paints: A and B trade places for the stroke. False when B is none or the tool does not paint.
    pub(super) fn pixel_swap(&mut self, tool: &str, cx: &mut Cx) -> bool {
        const PAINTS: [&str; 16] = ["pencil", "brush", "fill", "shade", "dither", "spray", "soft-brush", "airbrush", "highlighter", "charcoal", "pixel-brush", "line", "rect", "ellipse", "polygon", "star"];
        if !PAINTS.contains(&tool) || !super::on_pixel_layer(cx.store) {
            return false;
        }
        let Some(back) = cx.store.ui().fill_color.clone().filter(|c| !c.is_empty()) else {
            // B is none: erase (as in Aseprite) or keep the hint, asked gently the first time.
            let erase = std::rc::Rc::new(std::cell::Cell::new(false));
            let e = erase.clone();
            let gently = fl_doc::choices::Gently::Undo(Some(std::rc::Rc::new(|| {})));
            let _ = cx.choices.with_choice(RIGHT_NO_BACK, move |v| e.set(v == "erase"), &fl_doc::choices::AskOpts { gently: Some(gently), ..Default::default() });
            if erase.get() {
                self.px.erase_right = true;
            } else {
                self.hints.push(NO_BACK_HINT.into());
            }
            return false;
        };
        let paint = cx.store.ui().color.clone();
        cx.store.set_ui_with(|ui| {
            ui.color = back;
            ui.fill_color = Some(paint);
            ui.stroke_on = true;
        });
        true
    }

    /// The stroke is over: A and B go back.
    pub(super) fn pixel_unswap(&mut self, cx: &mut Cx) {
        if !std::mem::take(&mut self.px.swapped) {
            return;
        }
        let ui = cx.store.ui();
        let (back, paint) = (ui.color.clone(), ui.fill_color.clone().unwrap_or_default());
        cx.store.set_ui_with(|ui| {
            ui.color = paint;
            ui.fill_color = Some(back);
        });
    }

    pub(super) fn pixel_cancel(&mut self) {
        self.px.gesture = None;
    }
}


/// One more pointer position for the part of a stroke on another board.
pub(super) fn ink_feed(t: Tool, stroke: &mut PixelStroke, e: &ToolPointer, cx: &Cx) {
    let tp = cx.pen.tool(pencil_tool_id(t)).copied().unwrap_or_else(ToolPen::plain);
    stroke.scale(size_factor(&tp, cx.pen.pen.tilt_amount, &e.reading()));
    let p = stroke.cell(e.x, e.y);
    stroke.move_to(p);
}
