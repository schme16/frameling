//! The second window and the capture view (`src/popout/`): your drawing big in a window of its own, to put on a second screen (it follows
//! what you draw and plays along when you play, and you can't draw in it), and the same window with no title bar on a flat colour, for OBS
//! or another streaming program to capture. The window is an extra egui window (a "viewport"); the picture in it is the page drawn by the
//! same renderer that exports, on a thread of its own, so the drawing window never waits for it.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};

use egui::{pos2, vec2, Color32, ColorImage, Context, Rect, TextureHandle, TextureOptions, ViewportBuilder, ViewportCommand, ViewportId};
use fl_doc::choices::{AskOpts, Choices};
use fl_doc::jv::{f, list, s_or_empty};
use fl_doc::store::Store;
use fl_format::blobs::Blobs;
use serde_json::Value;

use crate::app::shell::commands::{CommandTable, Handler};

/// What the capture view is called: a fixed name on purpose, since the drawing's name in a title would show in the window list of any
/// capture program, and on stream.
pub const CAPTURE_TITLE: &str = "Frameling capture";

/// The sizes streamers ask for, in pixels: id, width, height and the words.
pub const CAPTURE_SIZES: [(&str, u32, u32, &str); 6] = [
    ("1920x1080", 1920, 1080, "1920 x 1080 (full HD)"),
    ("1280x720", 1280, 720, "1280 x 720 (HD)"),
    ("2560x1440", 2560, 1440, "2560 x 1440 (QHD)"),
    ("3840x2160", 3840, 2160, "3840 x 2160 (4K)"),
    ("1080x1080", 1080, 1080, "1080 x 1080 (1:1)"),
    ("1080x1920", 1080, 1920, "1080 x 1920 (tall, for phones)"),
];

/// The colour behind the drawing, for what was chosen. An unknown answer gives the key green rather than nothing.
pub fn background_of(choice: &str) -> Color32 {
    match choice {
        "blue" => Color32::from_rgb(0x00, 0x47, 0xbb),
        "magenta" => Color32::from_rgb(0xff, 0x00, 0xff),
        "dark" => Color32::from_rgb(0x12, 0x10, 0x19),
        "black" => Color32::BLACK,
        "white" => Color32::WHITE,
        _ => Color32::from_rgb(0x00, 0xb1, 0x40),
    }
}

/// The size a remembered answer means, or none for "free" (drag the window to any size) and for anything unknown.
pub fn size_of(choice: &str) -> Option<(u32, u32)> {
    CAPTURE_SIZES.iter().find(|s| s.0 == choice).map(|s| (s.1, s.2))
}

/// Where the page sits in a window of this size (pixels), as big as it will go with a thin margin: `(x, y, w, h)`.
pub fn page_in(window: (f32, f32), page: (f32, f32), margin: f32) -> (f32, f32, f32, f32) {
    let (aw, ah) = ((window.0 - margin * 2.0).max(1.0), (window.1 - margin * 2.0).max(1.0));
    let k = (aw / page.0.max(1.0)).min(ah / page.1.max(1.0));
    let (w, h) = (page.0 * k, page.1 * k);
    ((window.0 - w) / 2.0, (window.1 - h) / 2.0, w, h)
}

/// The frame the window shows: the playhead, or (inside a symbol) the playhead outside it.
pub fn shown_frame(doc: &Value, frame: f64) -> f64 {
    let outer = list(doc, "editing").first().map_or(frame, |e| f(e, "frame"));
    outer.min((f(doc, "length") - 1.0).max(0.0)).max(0.0)
}

/// Whether to look through the camera. With a camera that shows, "the camera" always does (it is what an export shows), and "same" does
/// what the drawing window does at that moment. No camera, or a hidden one: never.
pub fn through_camera(choice: &str, page: &Value, main_looks_through: bool) -> bool {
    let cam = fl_doc::camera::camera_layer_of(page);
    match cam {
        Some(c) if fl_doc::jv::truthy(c.get("visible")) || c.get("visible").is_none() => choice != "same" || main_looks_through,
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Plain,
    Capture,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Req {
    Toggle,
    Front,
    Capture,
    Background,
    Cursor,
}

/// What is wanted of the picture, and what it was last made for.
#[derive(Clone, PartialEq)]
struct Want {
    version: u64,
    frame: i64,
    w: u32,
    h: u32,
    camera: bool,
}

pub struct Popout {
    store: Rc<RefCell<Store>>,
    choices: Choices,
    /// 0 closed, 1 plain, 2 capture: read by the commands' ticks.
    open: Rc<Cell<u8>>,
    reqs: Rc<RefCell<Vec<Req>>>,
    sizes: Rc<RefCell<Vec<String>>>,
    /// The questions to put before opening (the choice, whether it matters), and the one being waited on.
    questions: VecDeque<(String, bool)>,
    waiting: Option<Rc<Cell<bool>>>,
    opening: Option<Mode>,
    mode: Option<Mode>,
    sent_size: Option<(u32, u32)>,
    tex: Option<TextureHandle>,
    made: Option<Want>,
    asked: Option<Want>,
    rx: Option<Receiver<(Want, ColorImage)>>,
    /// Whether the drawing window is looking through the camera now (the host tells us).
    pub main_through: Rc<Cell<bool>>,
    /// The Marks pen: whether marks show in the drawing window (they show here only when it does and you said yes).
    pub marks: Option<crate::app::marks::Shared>,
}

impl Popout {
    pub fn new(store: Rc<RefCell<Store>>, choices: Choices) -> Popout {
        Popout { store, choices, open: Rc::default(), reqs: Rc::default(), sizes: Rc::default(), questions: VecDeque::new(), waiting: None, opening: None, mode: None, sent_size: None, tex: None, made: None, asked: None, rx: None, main_through: Rc::default(), marks: None }
    }

    pub fn register(&self, table: &mut CommandTable) {
        let ask = |r: Req| {
            let q = self.reqs.clone();
            move || q.borrow_mut().push(r)
        };
        let (o1, o2, o3) = (self.open.clone(), self.open.clone(), self.open.clone());
        table.register("popout.toggle", Handler::new(ask(Req::Toggle)).checked(move || o1.get() == 1));
        table.register("popout.front", Handler::new(ask(Req::Front)).enabled(move || o2.get() != 0));
        table.register("capture.toggle", Handler::new(ask(Req::Capture)).checked(move || o3.get() == 2));
        table.register("capture.background", Handler::new(ask(Req::Background)));
        let ch = self.choices.clone();
        table.register("capture.cursor", Handler::new(ask(Req::Cursor)).checked(move || ch.current_choice("popout.captureCursor").as_deref() == Some("hide")));
        for id in std::iter::once("free").chain(CAPTURE_SIZES.iter().map(|s| s.0)) {
            let (sizes, ch) = (self.sizes.clone(), self.choices.clone());
            let id_owned = id.to_string();
            let id2 = id.to_string();
            table.register(&format!("capture.size.{id}"), Handler::new(move || sizes.borrow_mut().push(id_owned.clone())).checked(move || ch.current_choice("popout.captureSize").as_deref().unwrap_or("free") == id2));
        }
    }

    /// Puts the questions to the person one at a time (each only once, and only when it matters), then opens the window.
    fn begin(&mut self, mode: Mode) {
        self.questions.clear();
        self.waiting = None;
        let (has_camera, has_marks) = {
            let Ok(s) = self.store.try_borrow() else { return };
            let page = s.root_doc();
            (fl_doc::camera::camera_layer_of(&page).is_some_and(|c| c.get("visible").is_none() || fl_doc::jv::truthy(c.get("visible"))), !list(&page, "marks").is_empty())
        };
        if mode == Mode::Capture {
            self.questions.push_back(("popout.captureBackground".into(), true));
        }
        self.questions.push_back(("popout.camera".into(), has_camera));
        self.questions.push_back(("popout.marks".into(), has_marks));
        self.opening = Some(mode);
    }

    fn step_questions(&mut self) {
        if self.opening.is_none() {
            return;
        }
        if let Some(w) = &self.waiting {
            if !w.get() {
                return;
            }
            self.waiting = None;
        }
        if let Some((id, matters)) = self.questions.pop_front() {
            let done = Rc::new(Cell::new(false));
            let d = done.clone();
            let _ = self.choices.with_choice(&id, move |_| d.set(true), &AskOpts { matters: Some(matters), gently: None });
            if !done.get() {
                self.waiting = Some(done);
            }
            return self.step_questions();
        }
        let mode = self.opening.take();
        self.mode = mode;
        self.open.set(match mode {
            Some(Mode::Plain) => 1,
            Some(Mode::Capture) => 2,
            None => 0,
        });
        self.sent_size = None;
        self.made = None;
        self.asked = None;
    }

    fn close(&mut self) {
        self.mode = None;
        self.open.set(0);
        self.opening = None;
        self.tex = None;
    }

    /// Each frame: what the commands asked, and the window itself.
    pub fn frame(&mut self, ctx: &Context, main_through: bool) {
        self.main_through.set(main_through);
        let reqs: Vec<Req> = self.reqs.borrow_mut().drain(..).collect();
        for r in reqs {
            match r {
                Req::Toggle => {
                    if self.mode == Some(Mode::Plain) {
                        self.close();
                    } else {
                        self.begin(Mode::Plain);
                    }
                }
                Req::Capture => {
                    if self.mode == Some(Mode::Capture) {
                        self.close();
                    } else {
                        self.begin(Mode::Capture);
                    }
                }
                Req::Front => match self.mode {
                    Some(m) => {
                        let _ = m;
                        ctx.send_viewport_cmd_to(viewport(), ViewportCommand::Focus);
                    }
                    None => self.begin(Mode::Plain),
                },
                Req::Background => {
                    let ch = self.choices.clone();
                    let now = self.choices.current_choice("popout.captureBackground");
                    self.choices.ask_again("popout.captureBackground", now.as_deref(), None, move |a| {
                        if let Some(a) = a {
                            ch.set_choice("popout.captureBackground", Some(&a.value));
                        }
                    });
                }
                Req::Cursor => {
                    let hide = self.choices.current_choice("popout.captureCursor").as_deref() == Some("hide");
                    self.choices.set_choice("popout.captureCursor", Some(if hide { "show" } else { "hide" }));
                }
            }
        }
        let sizes: Vec<String> = self.sizes.borrow_mut().drain(..).collect();
        for id in sizes {
            self.choices.set_choice("popout.captureSize", Some(&id));
            self.sent_size = None;
        }
        self.step_questions();
        let Some(mode) = self.mode else { return };
        // The picture that was being made.
        if let Some(rx) = &self.rx {
            while let Ok((want, img)) = rx.try_recv() {
                let pixel_art = self.store.try_borrow().map(|s| list(&s.root_doc(), "layers").iter().any(|l| s_or_empty(l, "kind") == "pixel")).unwrap_or(false);
                let opts = if pixel_art { TextureOptions::NEAREST } else { TextureOptions::LINEAR };
                self.tex = Some(ctx.load_texture("second-window", img, opts));
                self.made = Some(want);
            }
        }
        let capture = mode == Mode::Capture;
        let bg = if capture { background_of(&self.choices.current_choice("popout.captureBackground").unwrap_or_else(|| "green".into())) } else { Color32::from_rgb(0x12, 0x10, 0x19) };
        let hide_cursor = capture && self.choices.current_choice("popout.captureCursor").as_deref() != Some("show");
        let fixed = if capture { size_of(&self.choices.current_choice("popout.captureSize").unwrap_or_else(|| "free".into())) } else { None };
        let title = if capture {
            CAPTURE_TITLE.to_string()
        } else {
            let name = self.store.try_borrow().map(|s| s_or_empty(&s.root_doc(), "name").to_string()).unwrap_or_default();
            format!("{} - second window", if name.is_empty() { "Untitled" } else { &name })
        };
        let mut b = ViewportBuilder::default().with_title(title.clone()).with_inner_size(match fixed {
            Some((w, h)) => [w as f32, h as f32],
            None => [960.0, 600.0],
        });
        if capture {
            b = b.with_decorations(false);
        }
        if fixed.is_some() {
            b = b.with_resizable(false);
        }
        // A size chosen after it opened reaches a window that is already open.
        if self.sent_size != fixed.or(Some((0, 0))) {
            if let Some((w, h)) = fixed {
                ctx.send_viewport_cmd_to(viewport(), ViewportCommand::Resizable(false));
                ctx.send_viewport_cmd_to(viewport(), ViewportCommand::InnerSize(vec2(w as f32, h as f32)));
            } else if self.sent_size.is_some() {
                ctx.send_viewport_cmd_to(viewport(), ViewportCommand::Resizable(true));
            }
            self.sent_size = fixed.or(Some((0, 0)));
        }
        ctx.send_viewport_cmd_to(viewport(), ViewportCommand::Title(title));
        // What it should show now.
        let (page, blobs, version, frame) = match self.store.try_borrow() {
            Ok(s) => {
                let page = s.root_doc().into_owned();
                let frame = shown_frame(&s.doc().clone(), s.ui().frame);
                (page, s.blobs.clone(), s.doc_version, frame)
            }
            Err(_) => return,
        };
        let camera = through_camera(&self.choices.current_choice("popout.camera").unwrap_or_else(|| "camera".into()), &page, self.main_through.get());
        // The marks that go on top of the picture: when you said so, while it is still and not through the camera (an export would not have them).
        let marks_on = self.choices.current_choice("popout.marks").as_deref() == Some("show");
        let shown_marks: Vec<Value> = match (&self.marks, self.store.try_borrow()) {
            (Some(m), Ok(s)) if marks_on && m.try_borrow().map(|p| p.show).unwrap_or(false) && !crate::app::marks::quiet(s.ui().playing, camera) => fl_doc::marks::visible_marks(&page, frame),
            _ => Vec::new(),
        };
        let mut closed = false;
        let mut win_px = (0.0f32, 0.0f32);
        let tex = self.tex.clone();
        let page_size = (f(&page, "width") as f32, f(&page, "height") as f32);
        ctx.show_viewport_immediate(viewport(), b, |ui, _class| {
            if ui.input(|i| i.viewport().close_requested()) {
                closed = true;
            }
            let ppp = ui.ctx().pixels_per_point();
            let rect = ui.ctx().content_rect();
            win_px = (rect.width() * ppp, rect.height() * ppp);
            egui::CentralPanel::default().frame(egui::Frame::new().fill(bg)).show(ui, |ui| {
                let r = ui.max_rect();
                let (x, y, w, h) = page_in((r.width(), r.height()), page_size, if capture { 0.0 } else { 12.0 });
                if let Some(t) = &tex {
                    ui.painter().image(t.id(), Rect::from_min_size(pos2(r.left() + x, r.top() + y), vec2(w, h)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                if !shown_marks.is_empty() && page_size.0 > 0.0 {
                    let (ox, oy, scale) = (r.left() + x, r.top() + y, (w / page_size.0) as f64);
                    let to = move |d: [f64; 2]| pos2(ox + (d[0] * scale) as f32, oy + (d[1] * scale) as f32);
                    crate::app::marks::paint::all(&ui.painter().with_clip_rect(Rect::from_min_size(pos2(ox, oy), vec2(w, h))), &shown_marks, &to, scale, false);
                }
            });
            if hide_cursor {
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            }
        });
        if closed {
            self.close();
            return;
        }
        // Make the picture again when what is shown (or how big it is shown) has changed.
        let (dw, dh) = (page_size.0.max(1.0), page_size.1.max(1.0));
        let (_, _, pw, ph) = page_in(win_px, (dw, dh), if capture { 0.0 } else { 12.0 * ctx.pixels_per_point() });
        let want = Want { version, frame: frame as i64, w: (pw.round() as u32).max(1), h: (ph.round() as u32).max(1), camera };
        let busy = self.rx.is_some() && self.asked != self.made;
        if self.made.as_ref() != Some(&want) && self.asked.as_ref() != Some(&want) && !busy {
            self.asked = Some(want.clone());
            let (tx, rx) = channel();
            self.rx = Some(rx);
            let wake = ctx.clone();
            std::thread::spawn(move || {
                let img = draw(&page, &blobs, &want);
                if let Some(img) = img {
                    let _ = tx.send((want, img));
                }
                wake.request_repaint();
            });
        } else if self.made.as_ref() != Some(&want) {
            // Still drawing the last one: look again soon.
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

}

fn viewport() -> ViewportId {
    ViewportId::from_hash_of("frameling-second-window")
}

/// The page at this size, as the exporter would draw it (looking through the camera when asked and there is one).
fn draw(page: &Value, blobs: &Blobs, want: &Want) -> Option<ColorImage> {
    let (dw, dh) = (f(page, "width").max(1.0), f(page, "height").max(1.0));
    let doc = fl_doc::pose::without_notes(page);
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let opts = fl_render::RenderOptions { camera: want.camera, ..Default::default() };
        let scene = fl_render::build_scene_blobs(&doc, blobs, want.frame as f64, &opts, &fl_render::View { width: want.w, height: want.h, transform: [want.w as f64 / dw, 0.0, 0.0, want.h as f64 / dh, 0.0, 0.0] });
        fl_render::render_cpu(&scene, fl_render::CpuOptions { threads: 0, quality: false }).ok()
    }))
    .ok()
    .flatten()
    .map(|img| ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_page_sits_in_the_window_as_big_as_it_goes() {
        assert_eq!(page_in((1000.0, 500.0), (200.0, 100.0), 0.0), (0.0, 0.0, 1000.0, 500.0));
        let (x, y, w, h) = page_in((1000.0, 1000.0), (200.0, 100.0), 10.0);
        assert_eq!((x, w, h), (10.0, 980.0, 490.0));
        assert!((y - 255.0).abs() < 1e-3);
    }

    #[test]
    fn sizes_and_colours_mean_what_the_words_say() {
        assert_eq!(size_of("1920x1080"), Some((1920, 1080)));
        assert_eq!(size_of("free"), None);
        assert_eq!(size_of("nonsense"), None);
        assert_eq!(background_of("blue"), Color32::from_rgb(0, 0x47, 0xbb));
        assert_eq!(background_of("nonsense"), Color32::from_rgb(0, 0xb1, 0x40));
        assert_eq!(CAPTURE_SIZES.len(), 6);
    }

    #[test]
    fn the_camera_is_looked_through_only_when_there_is_one_that_shows() {
        let cam = |visible: bool| json!({"layers": [{"id": "C", "kind": "camera", "visible": visible, "cels": []}, {"id": "L", "kind": "vector", "visible": true, "cels": []}]});
        assert!(through_camera("camera", &cam(true), false));
        assert!(!through_camera("same", &cam(true), false));
        assert!(through_camera("same", &cam(true), true));
        assert!(!through_camera("camera", &cam(false), true));
        assert!(!through_camera("camera", &json!({"layers": []}), true));
    }

    #[test]
    fn inside_a_symbol_the_window_keeps_the_outer_playhead() {
        let doc = json!({"length": 10, "editing": [{"frame": 7}]});
        assert_eq!(shown_frame(&doc, 2.0), 7.0);
        assert_eq!(shown_frame(&json!({"length": 10}), 25.0), 9.0);
        assert_eq!(shown_frame(&json!({"length": 10}), -3.0), 0.0);
    }
}
