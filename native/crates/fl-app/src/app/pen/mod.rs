//! Pen input: every raw sample a pen sends, queued, read once a frame, turned into the presses, moves and releases a tool reads,
//! and checked by eye with `--pen-debug`. The drawing tools (phase 5) read `PenInput::frame()`; nothing here draws.
//!
//! How it fits together, one piece per file:
//!
//! - **Listeners** push `RawPen` samples into one `Queue`, a sample per hardware report with its position, pressure, tilt, twist,
//!   buttons, eraser end and times (`sample.rs`): `x11.rs` (XInput2 raw events on a thread), `wayland.rs` (the tablet protocol,
//!   read on the window's thread), `win.rs` and `mac.rs` (the window system's own pen events, through `native.rs`), and `egui_in.rs`
//!   (the mouse and fingers, when no pen is in play). Barro's code, copied in and grown (each file says what it took).
//! - **A frame** (`PenInput::begin_frame`) takes the whole queue, gives a sample with no position one from egui's pointer (`pair.rs`),
//!   drops fingers that are palms (`fl_pen::touch`), and turns the samples into pointer events (`edges.rs`): down when the first button
//!   goes down, up when the last comes up, as a browser does.
//! - **`PenInput::process`** runs those through `fl_pen::stream::PenStream` (today's pen path: the pressure curve, the eraser end and the
//!   barrel buttons read through the settings, the stabiliser on every sample) and keeps what a tool is told in `frame().outs`.
//! - **Settings** are `pen.json` (`prefs.rs`). **Numbers** are in `meter.rs`, the **overlay** in `debug.rs`.
//!
//! Nothing is thinned: a fast stroke's every sample reaches the stroke code, and the frame never waits for the pen.

// What the drawing tools will read (the frame's events, the settings, the buttons) is not all called yet, and the Windows and macOS parts are
// built on every system for their tests but only used on theirs.
#![allow(dead_code)]

pub mod debug;
pub mod edges;
pub mod egui_in;
pub mod learned;
pub mod meter;
pub mod native;
pub mod pair;
pub mod prefs;
pub mod sample;

#[cfg(target_os = "linux")]
pub mod wayland;
#[cfg(target_os = "linux")]
pub mod x11;
#[cfg(target_os = "macos")]
pub mod mac;
#[cfg(windows)]
pub mod win;

use edges::{Edges, ScreenEvent};
use egui_in::MouseState;
use fl_pen::buttons::{PenHost, PointerType};
use fl_pen::effect::PenEffect;
use fl_pen::settings::{OneFinger, PenSettings};
use fl_pen::stream::{Context, Out, PenStream, PointerEvent};
use fl_pen::touch::PenTracker;
use meter::Meter;
use sample::{Buttons, PenButton, Queue, RawPen, SharedStatus, Source, Status, clock};

/// What the last frame held, for the tools and the overlay to read.
#[derive(Clone, Debug, Default)]
pub struct PenFrame {
    /// Every sample the frame took, oldest first (pens, then mouse and fingers when no pen was in play).
    pub raw: Vec<RawPen>,
    /// The presses, moves and releases they make, in window points.
    pub events: Vec<ScreenEvent>,
    /// What the stroke code made of them (after `process`): what a tool is told.
    pub outs: Vec<Out>,
    /// A pen, not a mouse, is the pointer now.
    pub pen_active: bool,
    /// Fingers on the screen now.
    pub touches: usize,
}

/// What `process` needs to know about the canvas this frame.
pub struct ProcessCtx<'a> {
    /// The tool picked in the rail.
    pub tool: &'a str,
    /// Screen pixels per document pixel.
    pub zoom: f64,
    pub effect: Option<&'a PenEffect>,
    pub hover_drag: bool,
    /// Right-click paints with colour B (the Pixel workspace).
    pub paint_wells: bool,
    /// The Hand tool, or Space held: the tip moves the page.
    pub hand: bool,
    /// What an Alt press does with this tool: wait to see if it turns the view, and pick a colour on a click.
    pub alt_press: fl_pen::stream::AltUse,
    pub modifiers: egui::Modifiers,
}

/// Where a press may start a stroke: inside this part of the window, and not under a panel, a menu or a window that floats over it.
pub struct Gate {
    pub rect: egui::Rect,
    pub ctx: egui::Context,
}

impl Gate {
    pub fn accepts(&self, pos: egui::Pos2) -> bool {
        self.rect.contains(pos) && self.ctx.layer_id_at(pos).is_none_or(|l| l.order == egui::Order::Background)
    }
}

pub struct PenInput {
    /// Set each frame by whoever draws: presses outside it are left to the rest of the window (the strokes that began inside carry on).
    pub gate: Option<Gate>,
    /// When a pen was last in range (frame time, seconds): see `pen_near`.
    pen_seen_at: Option<f64>,
    /// The frame time of the last samples taken.
    pen_now: f64,
    /// The tool wheel is up (or only just away): presses are not the page's, and the ones that began are dropped to their end.
    pub suppress: bool,
    press_refused: bool,
    queue: Queue,
    status: SharedStatus,
    buttons: Buttons,
    ctx: egui::Context,
    #[cfg(target_os = "linux")]
    win: std::sync::Arc<x11::WindowInfo>,
    #[cfg(target_os = "linux")]
    wayland: Option<wayland::Wayland>,
    window_seen: bool,
    pub settings: PenSettings,
    /// Buttons that come as a key, a mouse button or a tablet button, and which are held now (`learned.rs`).
    learned: learned::Learned,
    learned_from: fl_pen::settings::LearnedButtons,
    held: learned::Held,
    held_applied: learned::Held,
    /// The last sample from a pen in range, as it came, for a button that changes while the pen is still.
    last_pen: Option<RawPen>,
    stream: PenStream,
    tracker: PenTracker,
    edges: Edges,
    mouse: MouseState,
    last_pointer: Option<[f32; 2]>,
    egui_events: Vec<egui::Event>,
    egui_time: f64,
    touches: std::collections::HashSet<i64>,
    frame: PenFrame,
    pub meter: Meter,
    trail: Option<debug::Trail>,
    frame_began: f64,
    last_report: f64,
    seed: u64,
}

impl PenInput {
    /// Starts listening. Never fails: if there is no pen input to be had, `status().problem` says why and the mouse still works.
    pub fn start(ctx: &egui::Context) -> PenInput {
        let queue = Queue::default();
        let status = SharedStatus::default();
        let buttons = Buttons::default();
        // Which listener runs depends on the window system the window is on, which is known once the window exists (`attach_window`).
        #[cfg(target_os = "linux")]
        let win = std::sync::Arc::new(x11::WindowInfo::default());
        #[cfg(target_os = "linux")]
        win.set_ppp(ctx.pixels_per_point());
        PenInput {
            gate: None,
            pen_seen_at: None,
            pen_now: 0.0,
            suppress: false,
            press_refused: false,
            queue,
            status,
            buttons,
            ctx: ctx.clone(),
            #[cfg(target_os = "linux")]
            win,
            #[cfg(target_os = "linux")]
            wayland: None,
            window_seen: false,
            settings: prefs::load(),
            learned: Default::default(),
            learned_from: Default::default(),
            held: Default::default(),
            held_applied: Default::default(),
            last_pen: None,
            stream: PenStream::new(false),
            tracker: PenTracker::default(),
            edges: Edges::default(),
            mouse: MouseState::default(),
            last_pointer: None,
            egui_events: Vec::new(),
            egui_time: 0.0,
            touches: Default::default(),
            frame: PenFrame::default(),
            meter: Meter::default(),
            trail: None,
            frame_began: clock(),
            last_report: 0.0,
            seed: 0x9E37_79B9_7F4A_7C15 ^ (clock().to_bits()),
        }
    }

    /// Turns on the overlay and the log line (`--pen-debug`).
    pub fn set_debug(&mut self, on: bool) {
        self.trail = on.then(debug::Trail::default);
    }
    pub fn debug_on(&self) -> bool {
        self.trail.is_some()
    }

    pub fn status(&self) -> Status {
        self.status.get()
    }
    pub fn frame(&self) -> &PenFrame {
        &self.frame
    }
    /// The barrel buttons and the tablet's keys that went down since the last call, and the ones down now. Call once a frame.
    pub fn take_buttons(&self) -> (Vec<PenButton>, Vec<PenButton>) {
        self.buttons.take()
    }
    /// Adds a sample as if the pen had sent it (the throughput check and the tests play strokes this way).
    pub fn push_sample(&self, s: RawPen) {
        self.status.update(|st| st.active = s.source.is_pen());
        self.queue.push(s);
    }
    /// Writes the settings to `pen.json`.
    pub fn save_settings(&self) {
        prefs::save(&self.settings);
    }

    /// Called from `eframe::App::raw_input_hook` with the frame's input before egui reads it: keeps the mouse and finger events,
    /// each of which is a sample of its own.
    pub fn raw_input_hook(&mut self, raw: &egui::RawInput) {
        self.egui_time = raw.time.unwrap_or(self.egui_time);
        self.egui_events.extend(raw.events.iter().filter(|e| matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. } | egui::Event::PointerGone | egui::Event::WindowFocused(false) | egui::Event::Touch { .. })).cloned());
    }

    /// The mouse is in hand: it moved since the pen last pressed, and the pen isn't pressing now. A pen set down on or beside the tablet
    /// can go on sending hovers for as long as it lies there, so how lately the pen was seen says nothing about whose click this is.
    fn mouse_in_hand(&self) -> bool {
        !self.edges.pen_pressed() && self.status.get().mouse_last()
    }

    /// Under X11 the window can hear of the pen's press a moment before the listener does. With a pen right there, give the listener a few
    /// milliseconds to say so before the press is taken for the mouse's.
    fn settle_press(&self, raw: &egui::RawInput) {
        let pressed = raw.events.iter().any(|e| matches!(e, egui::Event::PointerButton { pressed: true, .. }));
        let from = clock();
        if !pressed || self.status.get().via != Some("X11 raw events") || !pen_near_at(self.pen_seen_at, from) {
            return;
        }
        while self.mouse_in_hand() && clock() - from < 0.004 {
            std::thread::sleep(std::time::Duration::from_micros(250));
        }
    }

    /// A pen is at the tablet, so a key or click that stands for its button is its button: in range now, or seen within the last few seconds
    /// and not gone; and nobody has picked up the mouse (it is moving, or the pen has gone quiet and it has moved since).
    pub fn pen_present(&self) -> bool {
        let now = clock();
        let moving = self.status.get().mouse_at.is_some_and(|t| now - t < 1.0);
        self.pen_present_lately() && !(self.mouse_in_hand() && (moving || !pen_near_at(self.pen_seen_at, now)))
    }

    fn pen_present_lately(&self) -> bool {
        self.pen_seen_at.is_some_and(|t| self.pen_now - t <= learned::PRESENT_FOR)
    }

    /// Called from `raw_input_hook` before anything else reads the events: the keys, mouse buttons and tablet buttons that are really a
    /// pen's buttons (Pen and tablet, or Check my pen, found them) are taken out of the frame's input and kept as held buttons, which
    /// ride on the pen's samples as its own button bits. `off` leaves everything alone (Check my pen is open and needs to see it all).
    pub fn take_learned(&mut self, raw: &mut egui::RawInput, pad_down: &[u8], off: bool) {
        if self.learned_from != self.settings.learned {
            self.learned_from = self.settings.learned.clone();
            self.learned.set(&self.learned_from);
        }
        self.settle_press(raw);
        let present = self.pen_present();
        self.held = self.learned.filter(&mut raw.events, pad_down, present, !off);
    }

    /// A learned tablet button that is held: the tablet page's own bindings must not also run it.
    pub fn learned_pad_taken(&self, n: u8) -> bool {
        self.learned.pad_taken(n)
    }

    /// Once the window exists, start the listeners that need it. Only the first call does anything.
    fn attach_window(&mut self, window: &(impl raw_window_handle::HasDisplayHandle + raw_window_handle::HasWindowHandle)) {
        if self.window_seen {
            return;
        }
        self.window_seen = true;
        #[cfg(target_os = "linux")]
        {
            use raw_window_handle::RawWindowHandle;
            let x_window = match window.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Xlib(h)) => Some(h.window as u32),
                Ok(RawWindowHandle::Xcb(h)) => Some(h.window.get()),
                _ => None,
            };
            if let Some(id) = x_window {
                // On X11: the raw-event thread, which asks the server where the pen is in this window.
                self.win.window.store(id, std::sync::atomic::Ordering::Relaxed);
                x11::start(self.queue.clone(), self.status.clone(), self.buttons.clone(), self.win.clone(), self.ctx.clone());
            } else {
                self.wayland = wayland::Wayland::attach(window, &self.status);
                if self.wayland.is_none() && self.status.get().problem.is_none() {
                    self.status.update(|s| s.problem = Some("no pen input on this window system, so the mouse is all there is".into()));
                }
            }
        }
        // Windows and macOS: listen to the window system's own pen events, now there's a window to listen on.
        #[cfg(any(windows, target_os = "macos"))]
        {
            let (source, name) = if cfg!(windows) { (Source::WindowsInk, "Pen") } else { (Source::Mac, "Pen") };
            let sink = native::Sink::new(self.status.clone(), self.queue.clone(), self.buttons.clone(), source, name);
            #[cfg(windows)]
            let ok = match window.window_handle().map(|h| h.as_raw()) {
                Ok(raw_window_handle::RawWindowHandle::Win32(h)) => win::attach(h.hwnd.get(), sink),
                _ => false,
            };
            #[cfg(target_os = "macos")]
            let ok = {
                let _ = window;
                mac::attach(sink)
            };
            if ok {
                log::info!("pen input: the window system's pen events");
                self.status.update(|s| s.via = Some("the window system's pen events"));
            } else {
                log::warn!("pen input: could not listen for the window system's pen events");
                self.status.update(|s| s.problem = Some("could not listen for the window system's pen events".into()));
            }
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        let _ = window;
    }

    /// Start of a frame: take everything the pen (and the mouse and fingers) sent since the last, and make presses, moves and
    /// releases of it. Call once, before anything reads `frame()`.
    pub fn begin_frame(&mut self, ctx: &egui::Context, window: &(impl raw_window_handle::HasDisplayHandle + raw_window_handle::HasWindowHandle)) {
        self.attach_window(window);
        #[cfg(target_os = "linux")]
        {
            self.win.set_ppp(ctx.pixels_per_point());
            if let Some(w) = &mut self.wayland {
                w.pump(&self.queue, &self.status, &self.buttons);
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = ctx;
        self.take_frame(clock());
    }

    /// The frame's work, once the listeners have had their say (`begin_frame` without the window; the tests play frames through it).
    fn take_frame(&mut self, now: f64) {
        self.frame_began = now;
        self.meter.began(now);
        let events = std::mem::take(&mut self.egui_events);
        let samples = self.take_samples(&events, now);
        self.meter.feed(&samples, now);
        let pen_active = self.status.get().active || samples.iter().any(|s| s.source.is_pen());
        let mut screen = Vec::new();
        for s in &samples {
            screen.extend(self.edges.feed(s));
        }
        self.frame = PenFrame { raw: samples, events: screen, outs: Vec::new(), pen_active, touches: self.touches.len() };
        if self.trail.is_some() && now - self.last_report > 2.0 && self.meter.samples > 0 {
            self.last_report = now;
            eprintln!("{}", self.meter.line(now));
        }
    }

    /// A pen is at the tablet (in range, or seen a moment ago): its buttons are the pen's (Preferences, Pen), and the mouse button
    /// the system also reports for them (a pen's lower button often comes as the middle button) is only a copy, not a second press.
    pub fn pen_near(&self) -> bool {
        pen_near_at(self.pen_seen_at, self.pen_now) && !self.mouse_in_hand()
    }

    /// End of the frame: how long its work took counts against the 20 ms a frame is allowed under a pen.
    pub fn end_frame(&mut self) {
        let secs = clock() - self.frame_began;
        self.meter.frame_took(secs);
    }

    /// Everything that came in since the last frame, in order, with every sample placed.
    fn take_samples(&mut self, events: &[egui::Event], now: f64) -> Vec<RawPen> {
        let mut pen = self.queue.take();
        let path = egui_in::pointer_path(events);
        let status = self.status.get();
        // A pen in range now, or one seen a moment ago (its hover samples come in bursts). The listener's own "active" is only a hint:
        // it is cleared by a mouse moving, so a mouse that clicks without moving found every click thrown away as the pen's copy.
        let here = pen.iter().any(|s| s.source.is_pen() && s.in_range);
        self.pen_now = now;
        if here || (status.active && self.pen_seen_at.is_none() && !pen.is_empty()) {
            self.pen_seen_at = Some(now);
        } else if pen.iter().any(|s| s.source.is_pen() && !s.in_range) {
            self.pen_seen_at = None;
        }
        // The pen's own samples, as they came, so a learned button that changes while the pen is still has one to ride on.
        if let Some(l) = pen.iter().rev().find(|s| s.source.is_pen()) {
            self.last_pen = l.in_range.then_some(*l);
        }
        let held_bits = learned::bits_for(self.held, self.settings.pen.swap_buttons);
        learned::inject(&mut pen, self.last_pen.as_ref(), held_bits, self.held != self.held_applied, now);
        self.held_applied = self.held;
        // Unless the mouse is what the hand is on: then its samples are its own, and a pen lying there hovering doesn't end its drags.
        let pressing = self.edges.pen_pressed() || pen.iter().any(|s| s.source.is_pen() && s.in_range && (s.touching || s.buttons & !sample::bits::ERASER != 0));
        let mouse = !pressing && status.mouse_last();
        let pen_in_play = !mouse && (here || pen_near_at(self.pen_seen_at, now));
        for s in &pen {
            let ms = s.arrived * 1000.0;
            if s.in_range {
                if s.touching {
                    self.tracker.down(ms);
                } else {
                    self.tracker.seen(ms);
                }
            } else {
                self.tracker.left(ms);
            }
        }
        let mut other = egui_in::samples(events, self.egui_time, now, &mut self.mouse);
        // The pen drives the pointer too, so while it is in play the mouse's copy of it is dropped.
        other.retain(|s| match s.source {
            Source::Mouse => !pen_in_play,
            Source::Touch => self.settings.touch.one_finger != OneFinger::Off && !self.tracker.rejects_touch(self.settings.touch.palm_rejection, now * 1000.0),
            _ => true,
        });
        for s in &other {
            if s.source == Source::Touch {
                let id = s.device.unwrap_or(0);
                if s.touching { self.touches.insert(id) } else { self.touches.remove(&id) };
            }
        }
        self.last_pointer = pair::fill_positions(&mut pen, &path, self.last_pointer);
        if mouse && (self.edges.mouse_pressed() || status.mouse_at.is_some_and(|t| now - t < 1.0)) {
            pen.retain(|s| !s.source.is_pen());
        }
        let mut all = pen;
        all.extend(other);
        // Stable: samples that arrived together keep the order they came in.
        all.sort_by(|a, b| a.arrived.partial_cmp(&b.arrived).unwrap_or(std::cmp::Ordering::Equal));
        all
    }

    fn next_phases(&mut self) -> [f64; 4] {
        let mut next = || {
            // xorshift64*: only has to look random.
            self.seed ^= self.seed >> 12;
            self.seed ^= self.seed << 25;
            self.seed ^= self.seed >> 27;
            (self.seed.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
        };
        [next(), next(), next(), next()]
    }

    /// Runs the frame's events through today's pen path and keeps what a tool is told in `frame().outs`. `to_doc` turns a window
    /// point into a document pixel. Call once a frame, after `begin_frame`.
    pub fn process(&mut self, p: &ProcessCtx, to_doc: &dyn Fn(egui::Pos2) -> (f64, f64)) -> &[Out] {
        let phases = self.next_phases();
        let host = PenHost::default();
        let mut outs = Vec::new();
        let cx = Context { pen: &self.settings, host, tool: p.tool, zoom: p.zoom, effect: p.effect, hover_drag: p.hover_drag, paint_wells: p.paint_wells, hand: p.hand, phases, alt_press: p.alt_press };
        for e in &self.frame.events {
            let Some(pos) = e.raw.pos else { continue };
            // A press the gate refuses, and the moves and the lift that go with it, never reach the strokes.
            if e.kind == fl_pen::stream::Kind::Down {
                self.press_refused = self.suppress || self.gate.as_ref().is_some_and(|g| !g.accepts(egui::pos2(pos[0], pos[1])));
            }
            // With the wheel up, hovering moves and the like are not the page's either.
            if self.suppress && !self.press_refused {
                continue;
            }
            if self.press_refused {
                if matches!(e.kind, fl_pen::stream::Kind::Up | fl_pen::stream::Kind::Cancel | fl_pen::stream::Kind::Lost) {
                    self.press_refused = false;
                }
                continue;
            }
            let (x, y) = to_doc(egui::pos2(pos[0], pos[1]));
            let ev = pointer_event(e, x, y, p.modifiers);
            outs.extend(self.stream.event(&ev, &cx));
        }
        if let Some(t) = &mut self.trail {
            t.update(&self.frame.raw, &outs, clock());
        }
        self.frame.outs = outs;
        &self.frame.outs
    }

    /// The overlay for `--pen-debug`: dots where the pen was, rings where the brush goes. `to_window` turns a document point into a
    /// window point.
    pub fn paint_debug(&self, painter: &egui::Painter, rect: egui::Rect, to_window: &dyn Fn([f64; 2]) -> egui::Pos2) {
        if let Some(t) = &self.trail {
            t.paint(painter, rect, clock(), &self.status.get(), &self.meter, to_window);
            if !self.frame.raw.is_empty() || self.status.get().active {
                painter.ctx().request_repaint();
            }
        }
    }
}

/// A press, move or release as the stroke code reads it.
pub fn pointer_event(e: &ScreenEvent, x: f64, y: f64, m: egui::Modifiers) -> PointerEvent {
    let s = &e.raw;
    PointerEvent {
        kind: e.kind,
        pointer_type: match s.source {
            Source::Mouse => PointerType::Mouse,
            Source::Touch => PointerType::Touch,
            _ => PointerType::Pen,
        },
        button: e.button,
        buttons: e.buttons,
        pressure: s.pressure as f64,
        x,
        y,
        // The pen's own clock when it gives one, so the rate between samples is real.
        time: if s.t > 0.0 { s.t * 1000.0 } else { s.arrived * 1000.0 },
        tilt_x: s.tilt.map(|t| t[0] as f64),
        tilt_y: s.tilt.map(|t| t[1] as f64),
        twist: s.twist.map(|t| t as f64),
        device_id: s.device,
        shift: m.shift,
        alt: m.alt,
        modifier: m.ctrl || m.command,
        coalesced: Vec::new(),
    }
}

#[cfg(test)]
mod tests;

/// A pen seen at `seen` is still near at `now`: within half a second, so the hover samples between frames keep it so.
pub fn pen_near_at(seen: Option<f64>, now: f64) -> bool {
    seen.is_some_and(|t| now - t <= 0.5)
}
