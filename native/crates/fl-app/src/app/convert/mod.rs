//! Turn into pixels and Turn into shapes (`src/convert/`): the two halves of going between vector and pixel art. One window for both ways: it says
//! what you are about to lose, lets you set the few things that matter, shows this frame before and after, and then does it in one undo step.
//! `convert.toPixels` and `convert.toShapes` open it, and the Turn into section of Properties (`panel.rs`) has the same two buttons. The maths and the
//! document edits are `fl_pixel::convert`, held to goldens from today's TypeScript (`goldens/pixelrest3/convert.json.gz`).
//!
//! The clip you clicked on the timeline is the one "this clip" means (when it holds the frame), and a pixel selection is let go of when it was
//! turned into shapes in its place. The exact pixel size is a number box beside the size choices.

pub mod ops;
pub mod panel;
pub mod source;

use crate::app::ask::{Action, Kind, Queue, Request, ToastOpts};
use crate::app::controls::{self, SliderSpec, Skin};
use crate::app::edit::widgets::chip;
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, themed_scroll_fit};
use crate::app::shell::Shell;
use egui::{pos2, vec2, Color32, ColorImage, Context, Id, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions};
use fl_doc::jv::{f, f_or, list, s, s_or_empty};
use fl_doc::store::Store;
use fl_format::blobs::Blobs;
use fl_pixel::convert::apply::{apply_to_pixels, apply_to_shapes, done_words, Lands, Pic, ToPixels, ToShapes};
use fl_pixel::convert::scope::{bakes_for, covers_layer, picture_count, FramesWhere};
use fl_pixel::convert::shapes::{trace_advice, Edges, Layering, Split, MAX_TRACE_COLOURS, MIN_TRACE_COLOURS};
use fl_pixel::convert::size::{bytes_words, grid_bytes, grid_of, size_choices};
use fl_pixel::convert::Way;
use fl_pixel::mask::Mask;
use ops::{frames_open, make_pictures, make_shapes, start_pixels, start_shapes, turn_into_pixels, turn_into_shapes, PixelSettings, ShapeSettings};
use serde_json::{json, Value};
use source::{source_now, Source};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// The size the Now and After pictures are fitted into.
const PREVIEW: f32 = 260.0;
/// How long the controls sit still before the After picture is worked out again, so dragging a slider stays smooth.
const SETTLE: f64 = 0.12;
const WIDTH: f32 = 640.0;

/// The window, and what the commands ask of it.
pub struct Convert {
    store: Rc<RefCell<Store>>,
    asks: Queue,
    want: Cell<Option<Way>>,
    open: RefCell<Option<Form>>,
    /// The clip clicked on the timeline, asked for when the window opens.
    clicked: Rc<dyn Fn() -> Option<String>>,
    /// Set when a pixel selection was turned into shapes in its place: the host lets go of it.
    release: Cell<bool>,
}

struct Form {
    way: Way,
    src: Source,
    px: PixelSettings,
    sh: ShapeSettings,
    /// Until Edges is picked by hand it follows the pixel size (chunky pixels want hard edges).
    edges_picked: bool,
    doc: Value,
    blobs: Blobs,
    /// The part of the page the art covers, with a little room round it: x, y, width, height.
    area: (f64, f64, f64, f64),
    now_pic: Option<TextureHandle>,
    after_pic: Option<TextureHandle>,
    note: String,
    colours_note: String,
    warn: Option<(&'static str, String)>,
    made_for: Option<String>,
    moved_at: f64,
    drawn: bool,
    /// What is typed in the exact pixel size box, and in the colour limit's.
    size_text: String,
    limit_text: String,
    /// The shapes as pixels before any crushing, for this frame, kept while the colours slider moves: (pixel size and edges they were made for, pictures).
    raw: Option<(String, HashMap<String, crate::app::draw::dab::session::Placed>)>,
    /// How many colours this frame's pixels have before crushing: the top of the colours slider. 0 until worked out.
    colours_all: usize,
}

impl Convert {
    pub fn new(store: Rc<RefCell<Store>>, asks: Queue, clicked: Rc<dyn Fn() -> Option<String>>) -> Rc<Convert> {
        Rc::new(Convert { store, asks, want: Cell::new(None), open: RefCell::new(None), clicked, release: Cell::new(false) })
    }

    /// True once, after the pixel selection was turned into shapes in its place: it is let go of, as today's does.
    pub fn take_release(&self) -> bool {
        self.release.replace(false)
    }

    /// Asks for the window to open on a way (the commands and the panel do).
    pub fn ask(&self, way: Way) {
        self.want.set(Some(way));
    }

    fn said(&self, m: &str) {
        self.asks.toast(m, ToastOpts { kind: Some(Kind::Warn), ..Default::default() });
    }

    /// Draws the window when it is open. `mask` is the pixel selection, for turning only that part into shapes.
    pub fn show(&self, ctx: &Context, shell: &mut Shell, mask: Option<Mask>) {
        if let Some(way) = self.want.take() {
            let made = {
                let st = self.store.borrow();
                source_now(way, &st, mask, (self.clicked)().as_deref()).map(|src| Form::new(way, src, &st, &shell.prefs_win.choices))
            };
            match made {
                Ok(f) => *self.open.borrow_mut() = Some(f),
                Err(why) => self.said(&why),
            }
        }
        let Some(mut fm) = self.open.borrow_mut().take() else { return };
        let (pal, look) = (shell.palette().clone(), shell.look());
        let now = ctx.input(|i| i.time);
        fm.refresh(ctx, now);
        ui::raise(ctx, "convert");
        let mut go: Option<bool> = None;
        if ui::backdrop(ctx, &pal, "convert") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            go = Some(false);
        }
        let mut help = false;
        let screen_h = ctx.content_rect().height();
        let choices = shell.prefs_win.choices.clone();
        {
            let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
            ui::window(ctx, &mut cx, "convert", WIDTH, true, |ui, cx| body(ui, cx, &mut fm, &choices, screen_h, &mut go, &mut help));
        }
        if help {
            shell.asks.request(Request::Help { topic: if fm.way == Way::Pixels { "convert-to-pixels" } else { "convert-to-shapes" }.into(), anchor: None });
        }
        match go {
            Some(true) => self.apply(&fm, shell),
            Some(false) => {}
            None => *self.open.borrow_mut() = Some(fm),
        }
    }

    fn apply(&self, fm: &Form, shell: &mut Shell) {
        let choices = shell.prefs_win.choices.clone();
        // The few things that are a taste, not a one-off, are remembered for next time.
        match fm.way {
            Way::Pixels => choices.set_choice("convert.edges.pixels", Some(fm.px.edges)),
            Way::Shapes => {
                choices.set_choice("convert.edges.shapes", Some(if fm.sh.trace.edges == Edges::Hug { "hug" } else { "smooth" }));
                choices.set_choice("convert.layering", (fm.sh.trace.layering != Layering::Stacked).then_some("pieces"));
                choices.set_choice("convert.split", (fm.sh.trace.split != Split::Colour).then_some("blob"));
            }
        }
        let applied = {
            let mut st = self.store.borrow_mut();
            match fm.way {
                Way::Pixels => turn_into_pixels(&mut st, &fm.src, &fm.px),
                Way::Shapes => turn_into_shapes(&mut st, &fm.src, &fm.sh),
            }
        };
        if let Some(a) = applied {
            // Pixels turned into shapes in their place: the selection was of pixels that are gone, so let go of it.
            if lets_go_of_pixels(fm.way, fm.src.mask.is_some(), fm.sh.where_) {
                self.release.set(true);
            }
            let store = self.store.clone();
            self.asks.toast(&done_words(fm.way, &a), ToastOpts { kind: Some(Kind::Success), action: Some(Action::new("Undo", move || {
                if let Ok(mut s) = store.try_borrow_mut() {
                    s.undo();
                }
            })), ..Default::default() });
        }
    }
}

impl Form {
    fn new(way: Way, src: Source, st: &Store, choices: &fl_doc::choices::Choices) -> Form {
        let doc = st.doc().clone();
        let px = start_pixels(&src, &doc, choices);
        let sh = start_shapes(&src, &doc, &st.blobs, choices);
        let area = art_box(&doc, &src);
        Form { way, src, px, sh, edges_picked: false, doc, blobs: st.blobs.clone(), area, now_pic: None, after_pic: None, note: String::new(), colours_note: String::new(), warn: None, made_for: None, moved_at: 0.0, drawn: false, size_text: String::new(), limit_text: String::new(), raw: None, colours_all: 0 }
    }

    fn frames(&self) -> FramesWhere {
        if self.way == Way::Pixels { self.px.frames } else { self.sh.frames }
    }

    fn where_(&self) -> Lands {
        if self.way == Way::Pixels { self.px.where_ } else { self.sh.where_ }
    }

    /// What the settings are, as one string, to know when the preview needs making again.
    fn key(&self) -> String {
        match self.way {
            Way::Pixels => format!("{:?}", self.px),
            Way::Shapes => format!("{:?}", self.sh),
        }
    }

    /// Works the preview out a moment after the last change, so dragging a slider stays smooth.
    fn refresh(&mut self, ctx: &Context, now: f64) {
        let key = self.key();
        if self.made_for.as_deref() != Some(key.as_str()) {
            self.made_for = Some(key);
            self.moved_at = now;
            self.drawn = false;
        }
        if self.now_pic.is_none() {
            self.now_pic = render(ctx, "convert-now", &self.doc, &self.blobs, self.src.frame, self.area);
        }
        if !self.drawn {
            if now - self.moved_at >= SETTLE || self.after_pic.is_none() {
                self.work_out(ctx);
                self.drawn = true;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
    }

    fn work_out(&mut self, ctx: &Context) {
        let one = bakes_for(&self.src.layer, FramesWhere::This, self.src.frame, self.src.clip);
        let bakes = bakes_for(&self.src.layer, self.frames(), self.src.frame, self.src.clip);
        let pictures = picture_count(&bakes);
        let whole = !self.src.has_pick() && covers_layer(&self.src.layer, &bakes);
        let layer_id = s_or_empty(&self.src.layer, "id").to_string();
        let mut doc = self.doc.clone();
        let mut blobs = self.blobs.clone();
        self.warn = None;
        self.colours_note.clear();
        let applied = if self.way == Way::Pixels {
            let rk = format!("{}/{}", self.px.pixel_size, self.px.edges);
            if self.raw.as_ref().is_none_or(|r| r.0 != rk) {
                self.raw = Some((rk, make_pictures(&self.doc, &self.blobs, &self.src, &one, &self.px)));
            }
            let mut made = self.raw.as_ref().map(|r| r.1.clone()).unwrap_or_default();
            self.colours_all = ops::crush_made(&mut made, self.px.colours);
            let pics: HashMap<String, Pic> = made
                .into_iter()
                .map(|(k, p)| {
                    let key = format!("convert-preview:{k}");
                    blobs.insert(key.clone(), Arc::new(p.pixels));
                    (k, Pic { x: p.x as f64, y: p.y as f64, width: p.width as f64, height: p.height as f64, pixels: json!({"$blob": key}) })
                })
                .collect();
            let a = apply_to_pixels(&mut doc, &ToPixels { layer_id: &layer_id, bakes: &one, where_: self.px.where_, pixel_size: self.px.pixel_size, pictures: &pics, shape_ids: &self.src.selection, whole: Some(whole) });
            let (gw, gh) = grid_of(f(&self.doc, "width"), f(&self.doc, "height"), self.px.pixel_size);
            let bytes = grid_bytes(gw, gh, pictures as f64);
            self.note = format!("Makes a grid of {} by {} pixels{}.", group(gw as usize), group(gh as usize), if pictures > 1 { format!(" for each of {}", plural(pictures, "drawing")) } else { String::new() });
            self.warn = if bytes > 400.0 * 1024.0 * 1024.0 {
                Some(("heavy", format!("That is a lot of pixels: about {} of memory. A bigger pixel size, or fewer frames, will be much quicker.", bytes_words(bytes))))
            } else if gw * gh > 2_000_000.0 {
                Some(("heavy", format!("{:.1} million pixels in every drawing is slow to paint on. A bigger pixel size makes it lighter.", gw * gh / 1e6)))
            } else if pictures > 60 {
                Some(("heavy", format!("{} will take a little while.", plural(pictures, "drawing"))))
            } else {
                None
            };
            a
        } else {
            let (traced, stats) = make_shapes(&self.doc, &self.blobs, &self.src, &one, &self.sh.trace);
            let empty = Pic { x: 0.0, y: 0.0, width: 0.0, height: 0.0, pixels: Value::String(String::new()) };
            let none = HashMap::new();
            let a = apply_to_shapes(&mut doc, &ToShapes { layer_id: &layer_id, bakes: &one, where_: self.sh.where_, traced: &traced, cleared: &none, masked: self.src.mask.is_some(), empty: &empty, whole: Some(whole) });
            self.warn = trace_advice(stats.distinct, stats.exact, stats.points, stats.shapes);
            self.note = format!("{} with {}{}.", plural(stats.shapes, "shape"), plural(stats.points, "point"), if pictures > 1 { format!(" on this frame, and {} in all", plural(pictures, "drawing")) } else { String::new() });
            self.colours_note = if stats.exact { format!("All {}, as drawn", plural(stats.distinct, "colour")) } else { format!("Picked from about {}", group(stats.distinct)) };
            a
        };
        self.after_pic = applied.and_then(|_| render(ctx, "convert-after", &doc, &blobs, self.src.frame, self.area));
        if self.after_pic.is_none() && self.way == Way::Shapes {
            self.note = "Nothing came out of that. Try more colours, or leave fewer bits out.".to_string();
        }
    }
}

/// The part of the page the art covers, with a little room round it, so a small sprite is not a speck on a big page.
fn art_box(doc: &Value, src: &Source) -> (f64, f64, f64, f64) {
    let (dw, dh) = (f(doc, "width"), f(doc, "height"));
    let whole = (0.0, 0.0, dw, dh);
    if s(&src.layer, "kind") != Some("pixel") {
        return whole;
    }
    let ps = f_or(&src.layer, "pixelSize", 1.0);
    let cel = fl_doc::doc::cel_at(&src.layer, src.frame).and_then(|i| list(&src.layer, "cels").get(i));
    let Some(d) = cel.and_then(|c| fl_format::packed::drawing(doc, s_or_empty(c, "drawingId"))) else { return whole };
    let d = &*d;
    let (x0, y0, x1, y1) = (f(d, "x") * ps, f(d, "y") * ps, (f(d, "x") + f(d, "width")) * ps, (f(d, "y") + f(d, "height")) * ps);
    if !(x1 > x0 && y1 > y0) {
        return whole;
    }
    let pad = 2f64.max((x1 - x0).max(y1 - y0) * 0.06);
    let (x0, y0, x1, y1) = ((x0 - pad).max(0.0), (y0 - pad).max(0.0), (x1 + pad).min(dw), (y1 + pad).min(dh));
    if x1 - x0 < 4.0 || y1 - y0 < 4.0 { whole } else { (x0, y0, x1 - x0, y1 - y0) }
}

/// A frame of a document, the box of it fitted into the preview square (small pictures grow by whole steps so pixels stay crisp).
fn render(ctx: &Context, name: &str, doc: &Value, blobs: &Blobs, frame: f64, area: (f64, f64, f64, f64)) -> Option<TextureHandle> {
    let (x, y, w, h) = area;
    let fit = (PREVIEW as f64 / w).min(PREVIEW as f64 / h);
    let k = if fit >= 1.0 { fit.floor() } else { fit };
    let view = fl_render::View { width: (w * k).round().max(1.0) as u32, height: (h * k).round().max(1.0) as u32, transform: [k, 0.0, 0.0, k, -x * k, -y * k] };
    let opts = fl_render::RenderOptions::default();
    let scene = fl_render::build_scene_blobs(doc, blobs, frame, &opts, &view);
    let img = fl_render::render_cpu(&scene, fl_render::CpuOptions::default()).ok()?;
    let color = ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
    Some(ctx.load_texture(name, color, TextureOptions::NEAREST))
}

fn plural(n: usize, one: &str) -> String {
    format!("{} {}{}", group(n), one, if n == 1 { "" } else { "s" })
}

/// 12345 as 12,345.
fn group(n: usize) -> String {
    let t = n.to_string();
    let mut out = String::new();
    for (i, ch) in t.chars().enumerate() {
        if i > 0 && (t.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// A row of chips to pick from: the words, whether it is open, and why not.
fn seg<T: Copy + PartialEq>(ui: &mut egui::Ui, sk: Skin, id: &str, label: &str, value: T, options: &[(T, String, bool, Option<&'static str>)]) -> Option<T> {
    controls::head(ui, sk, label, None);
    ui.add_space(4.0);
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (i, (v, text, open, why)) in options.iter().enumerate() {
            let resp = chip(ui, sk, Id::unique((id, i)), text, value == *v, *open);
            let resp = match why {
                Some(w) => resp.on_hover_text(*w),
                None => resp,
            };
            if resp.clicked() && *open {
                out = Some(*v);
            }
        }
    });
    ui.add_space(8.0);
    out
}

fn body(ui: &mut egui::Ui, cx: &mut Cx, fm: &mut Form, choices: &fl_doc::choices::Choices, screen_h: f32, go: &mut Option<bool>, help: &mut bool) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let sk = Skin::new(&pal, look);
    let inner = WIDTH - 44.0;
    let way = fm.way;
    let verb = if way == Way::Pixels { "Turn into pixels" } else { "Turn into shapes" };
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 4 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, &format!("{verb} ({})", if way == Way::Pixels { "rasterize" } else { "trace" }), 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 4.0);
        let lose = if way == Way::Pixels {
            "Your shapes become a grid of coloured squares. You can then paint them like pixel art, but you can no longer reshape them, and they will not stay sharp when you zoom in or resize."
        } else {
            "Your pixels become flat-colour shapes you can reshape and resize without going blocky. In return, soft shading and tiny details are simplified, and a busy picture makes a lot of shapes."
        };
        ui::words(ui, lose, 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 10.0);
    });
    let room = (screen_h - 260.0).max(240.0);
    themed_scroll_fit(ui, &pal, "convert-body", room, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 0, bottom: 6 }).show(ui, |ui| {
            ui.set_width(inner);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let pick = fm.src.has_pick();
            // Where it goes.
            let lands = [
                (Lands::Beside, "A new layer beside it".to_string(), true, Some("The original stays. It is hidden when all of it was turned.")),
                (Lands::Replace, "In its place".to_string(), true, Some(if way == Way::Pixels { "The shapes you turned come out of the original, and the pixels take their place." } else { "The pixels you turned come out of the original, and the shapes take their place." })),
            ];
            if let Some(w) = seg(ui, sk, "convert-where", "Where it goes", fm.where_(), &lands) {
                if way == Way::Pixels { fm.px.where_ = w } else { fm.sh.where_ = w }
                choices.set_choice("convert.where", (w != Lands::Beside).then(|| w.id()));
            }
            // How many frames.
            let open = frames_open(&fm.src);
            let label = |w: FramesWhere, words: &str| {
                let o = &open.iter().find(|o| o.0 == w).expect("each range is listed").1;
                if o.open { format!("{words} ({})", o.drawings) } else { words.to_string() }
            };
            let frames = [
                (FramesWhere::This, label(FramesWhere::This, "This drawing"), open[0].1.open, open[0].1.why),
                (FramesWhere::Clip, label(FramesWhere::Clip, "This clip"), open[1].1.open, open[1].1.why),
                (FramesWhere::All, label(FramesWhere::All, "Every frame"), open[2].1.open, open[2].1.why.or(Some("Every drawing on this layer. Slow for a long animation."))),
            ];
            if let Some(w) = seg(ui, sk, "convert-frames", "How many frames", fm.frames(), &frames) {
                if way == Way::Pixels { fm.px.frames = w } else { fm.sh.frames = w }
                choices.set_choice("convert.frames", (w != FramesWhere::This).then(|| w.id()));
            }
            if pick {
                controls::tip(ui, sk, &if way == Way::Pixels { format!("Just the {} you picked.", plural(fm.src.selection.len(), "shape")) } else { "Just the pixels you selected.".to_string() });
                ui.add_space(6.0);
            }
            if way == Way::Pixels {
                let (dw, dh) = (f(&fm.doc, "width"), f(&fm.doc, "height"));
                let sizes: Vec<(f64, String, bool, Option<&'static str>)> = size_choices(dw, dh).into_iter().map(|n| (n, if n == 1.0 { "Finest".to_string() } else { format!("{n}×") }, true, None)).collect();
                if let Some(n) = size_row(ui, sk, fm, &sizes) {
                    set_size(fm, n, choices);
                }
                ui.add_space(8.0);
                let edges = [(true, "Hard".to_string(), true, Some("Every pixel is fully painted or empty: the pixel art look")), (false, "Soft".to_string(), true, Some("Edge pixels are partly see-through, so shapes look smooth"))];
                if let Some(h) = seg(ui, sk, "convert-edges-px", "Edges", fm.px.edges == "hard", &edges) {
                    fm.edges_picked = true;
                    fm.px.edges = if h { "hard" } else { "smooth" };
                }
                limit_row(ui, sk, fm);
                colours_row(ui, sk, fm);
            } else {
                let o = controls::slider(ui, sk, "convert-colours", "Colours", fm.sh.trace.colours as f64, &SliderSpec::new(MIN_TRACE_COLOURS as f64, MAX_TRACE_COLOURS as f64).step(1.0), &if fm.colours_note.is_empty() { fm.sh.trace.colours.to_string() } else { format!("{} ({})", fm.sh.trace.colours, fm.colours_note) }, true);
                if let Some(v) = o.value {
                    fm.sh.trace.colours = v.round() as usize;
                }
                ui.add_space(8.0);
                let edges = [(Edges::Hug, "Keep the pixel steps".to_string(), true, Some("Straight edges exactly where the pixels were: right for pixel art")), (Edges::Smooth, "Round into curves".to_string(), true, Some("The steps are rounded off, with far fewer points: right for a scanned drawing"))];
                if let Some(e) = seg(ui, sk, "convert-edges-sh", "Edges", fm.sh.trace.edges, &edges) {
                    fm.sh.trace.edges = e;
                }
                if fm.sh.trace.edges == Edges::Smooth {
                    let words = if fm.sh.trace.smooth < 0.34 { "Close to the pixels" } else if fm.sh.trace.smooth < 0.67 { "Balanced" } else { "Very smooth" };
                    let o = controls::slider(ui, sk, "convert-smooth", "Smoothness", (fm.sh.trace.smooth * 100.0).round(), &SliderSpec::new(0.0, 100.0).step(1.0), words, true);
                    if let Some(v) = o.value {
                        fm.sh.trace.smooth = v.round() / 100.0;
                    }
                    ui.add_space(8.0);
                }
                controls::fold(ui, sk, "convert-more", "More ways to tune it", "", |ui| {
                    let lay = [(Layering::Stacked, "Stacked, no gaps".to_string(), true, Some("Each colour also sits under the ones above it, so there are no thin gaps")), (Layering::Pieces, "Side by side".to_string(), true, Some("Each shape is only its own colour"))];
                    if let Some(l) = seg(ui, sk, "convert-layering", "Stacking", fm.sh.trace.layering, &lay) {
                        fm.sh.trace.layering = l;
                    }
                    let spl = [(Split::Colour, "Each colour".to_string(), true, None), (Split::Blob, "Each blob".to_string(), true, Some("Every separate piece is its own shape"))];
                    if let Some(p) = seg(ui, sk, "convert-split", "One shape for", fm.sh.trace.split, &spl) {
                        fm.sh.trace.split = p;
                    }
                    let o = controls::slider(ui, sk, "convert-speck", "Leave out bits smaller than", fm.sh.trace.speck, &SliderSpec::new(1.0, 64.0).step(1.0), &plural(fm.sh.trace.speck as usize, "pixel"), true);
                    if let Some(v) = o.value {
                        fm.sh.trace.speck = v.round();
                    }
                });
                ui.add_space(8.0);
            }
            // Before and after.
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                for (label, tex) in [("Now", &fm.now_pic), ("After", &fm.after_pic)] {
                    ui.vertical(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(PREVIEW, PREVIEW), Sense::hover());
                        ui.painter().rect_filled(r, crate::app::shell::theme::control_radius(), pal.raised);
                        if let Some(t) = tex {
                            let sz = t.size_vec2() / ui.ctx().pixels_per_point();
                            ui.painter().image(t.id(), Rect::from_center_size(r.center(), sz), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        ui.painter().rect_stroke(r, crate::app::shell::theme::control_radius(), Stroke::new(1.0, pal.line), StrokeKind::Inside);
                        ui.add_space(4.0);
                        let g = layout(ui.painter(), label, font(look, 600, m.fs_small), pal.muted);
                        let (lr, _) = ui.allocate_exact_size(vec2(PREVIEW, g.size().y), Sense::hover());
                        ui.painter().galley(pos2(lr.center().x - g.size().x / 2.0, lr.top()), g, Color32::PLACEHOLDER);
                    });
                }
            });
            ui.add_space(8.0);
            controls::tip(ui, sk, if fm.drawn { &fm.note } else { "Working out the preview..." });
            if let Some((level, words)) = fm.warn.as_ref().filter(|_| fm.drawn) {
                ui.add_space(4.0);
                let colour = if *level == "mess" { pal.danger } else { pal.muted };
                ui::words(ui, words, 600, m.fs_small, colour, look, inner);
            }
            ui.add_space(4.0);
            controls::tip(ui, sk, "One undo puts it all back.");
        });
    });
    ui::line(ui, &pal, WIDTH);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        let can = fm.drawn && (way == Way::Pixels || fm.after_pic.is_some());
        let label = if fm.warn.as_ref().is_some_and(|w| w.0 == "mess") { format!("{verb} anyway") } else { verb.to_string() };
        ui::right_aligned(ui, inner, 36.0, |ui| {
            if ui::io_btn(ui, cx, Id::unique("convert-go"), &label, true, false) && can {
                *go = Some(true);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("convert-cancel"), "Cancel", false, false) {
                *go = Some(false);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("convert-help"), "How this works", false, false) {
                *help = true;
            }
        });
    });
}

/// Pixels that were picked and then turned into shapes in their place are gone, so the selection of them goes too (`ops.ts`).
pub fn lets_go_of_pixels(way: Way, picked: bool, lands: Lands) -> bool {
    way == Way::Shapes && picked && lands == Lands::Replace
}

/// The pixel size: the usual sizes as chips, and the exact number in a box beside them (typing "1" on the way to "12" is allowed; a number that
/// is not a whole size clamps to the nearest one when you leave the box). Returns the size when it changed.
fn size_row(ui: &mut egui::Ui, sk: Skin, fm: &mut Form, sizes: &[(f64, String, bool, Option<&'static str>)]) -> Option<f64> {
    controls::head(ui, sk, "Pixel size", None);
    ui.add_space(4.0);
    let mut out = None;
    let id = Id::unique("convert-size-number");
    let focused = ui.memory(|m| m.has_focus(id));
    let now = fm.px.pixel_size;
    if !focused && fm.size_text.parse::<f64>().ok() != Some(now) {
        fm.size_text = format!("{now}");
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (i, (v, text, open, why)) in sizes.iter().enumerate() {
            let resp = chip(ui, sk, Id::unique(("convert-size", i)), text, now == *v, *open);
            let resp = match why {
                Some(w) => resp.on_hover_text(*w),
                None => resp,
            };
            if resp.clicked() && *open {
                out = Some(*v);
            }
        }
        let mut text = fm.size_text.clone();
        let r = controls::text_box(ui, sk, id, &mut text, 64.0, false, false, true).on_hover_text("The exact pixel size, in page pixels");
        if r.changed() {
            if let Some(n) = text.trim().parse::<f64>().ok().filter(|n| n.is_finite()) {
                let n = fl_pixel::convert::size::clamp_pixel_size(Some(n), now);
                if n != now {
                    out = Some(n);
                }
            }
        }
        fm.size_text = text;
    });
    ui.add_space(8.0);
    out
}

/// What the colours slider says beside its name: every colour at the top end, black at one, else the number.
pub fn colours_words(now: Option<usize>, all: usize) -> String {
    match now.filter(|k| *k < all) {
        None => if all == 1 { "1 colour".to_string() } else { format!("All {} colours", group(all)) },
        Some(1) => "1 colour (black)".to_string(),
        Some(k) => format!("{k} colours"),
    }
}

/// The limits with a button of their own: the sizes of palette old machines and pixel artists use.
const LIMITS: [usize; 6] = [2, 4, 8, 16, 32, 64];

/// What was typed as a colour limit: a whole number from 1 up, or nothing for no limit. None when it isn't one.
pub fn typed_limit(text: &str) -> Option<Option<usize>> {
    let t = text.trim();
    if t.is_empty() {
        return Some(None);
    }
    t.parse::<usize>().ok().filter(|k| *k >= 1).map(Some)
}

/// The colour limit: the usual ones as chips, and the exact number in a box beside them. The slider below it sets the same thing.
fn limit_row(ui: &mut egui::Ui, sk: Skin, fm: &mut Form) {
    ui.add_space(8.0);
    controls::head(ui, sk, "Colour limit", None);
    ui.add_space(4.0);
    let id = Id::unique("convert-limit-number");
    let now = fm.px.colours;
    if !ui.memory(|m| m.has_focus(id)) && typed_limit(&fm.limit_text) != Some(now) {
        fm.limit_text = now.map(|k| k.to_string()).unwrap_or_default();
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if chip(ui, sk, Id::unique("convert-limit-none"), "No limit", now.is_none(), true).on_hover_text("Keep every colour the shapes have").clicked() {
            fm.px.colours = None;
        }
        for k in LIMITS {
            if chip(ui, sk, Id::unique(("convert-limit", k)), &k.to_string(), now == Some(k), true).on_hover_text(format!("At most {k} colours")).clicked() {
                fm.px.colours = Some(k);
            }
        }
        let mut text = fm.limit_text.clone();
        let r = controls::text_box(ui, sk, id, &mut text, 64.0, false, false, true).on_hover_text("The most colours the pixels may have. Empty is no limit.");
        if r.changed() {
            if let Some(k) = typed_limit(&text) {
                fm.px.colours = k;
            }
        }
        fm.limit_text = text;
    });
}

/// The colours slider (bit crushing): from every colour the pixels have, which changes nothing, down to one colour. Returns nothing; it sets the form.
fn colours_row(ui: &mut egui::Ui, sk: Skin, fm: &mut Form) {
    ui.add_space(8.0);
    let all = fm.colours_all;
    if all < 2 {
        let words = if all == 0 { "Working out the colours..." } else { "Colours (bit crushing): there is only one colour to start with." };
        controls::tip(ui, sk, words);
        return;
    }
    let now = fm.px.colours.map_or(all, |k| k.min(all)).max(1);
    let mut spec = SliderSpec::new(1.0, all as f64).step(1.0);
    if all > 48 {
        spec = spec.curved(all as f64);
    }
    let o = controls::slider(ui, sk, "convert-colours-px", "Colours (bit crushing)", now as f64, &spec, &colours_words(fm.px.colours, all), true);
    if let Some(v) = o.value {
        let k = (v.round() as usize).clamp(1, all);
        fm.px.colours = if k >= all { None } else { Some(k) };
    }
    ui.add_space(8.0);
}

fn set_size(fm: &mut Form, n: f64, choices: &fl_doc::choices::Choices) {
    fm.px.pixel_size = n;
    if !fm.edges_picked {
        fm.px.edges = fl_pixel::convert::size::edges_for_pixels(&fm.doc, n, choices.current_choice("convert.edges.pixels").as_deref().unwrap_or("follow"));
    }
}

/// `convert.toPixels` and `convert.toShapes`: each opens the window on its way, or says why it cannot.
pub fn register(table: &mut CommandTable, c: &Rc<Convert>) {
    for way in [Way::Pixels, Way::Shapes] {
        let (cv, cv2) = (c.clone(), c.clone());
        let id = if way == Way::Pixels { "convert.toPixels" } else { "convert.toShapes" };
        table.register(id, Handler::new(move || cv.ask(way)).enabled(move || cv2.store.try_borrow().map(|s| source_now(way, &s, None, (cv2.clicked)().as_deref()).is_ok()).unwrap_or(false)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_colour_limit_is_a_whole_number_or_none() {
        assert_eq!(typed_limit(" 12 "), Some(Some(12)));
        assert_eq!(typed_limit(""), Some(None), "nothing typed is no limit");
        assert_eq!((typed_limit("0"), typed_limit("lots")), (None, None));
    }

    #[test]
    fn the_pixel_selection_is_let_go_of_only_when_picked_pixels_were_turned_in_their_place() {
        assert!(lets_go_of_pixels(Way::Shapes, true, Lands::Replace));
        assert!(!lets_go_of_pixels(Way::Shapes, true, Lands::Beside), "beside leaves the pixels, so the selection stays");
        assert!(!lets_go_of_pixels(Way::Shapes, false, Lands::Replace), "nothing was picked");
        assert!(!lets_go_of_pixels(Way::Pixels, true, Lands::Replace), "shapes into pixels never touches a pixel selection");
    }
}
