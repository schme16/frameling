//! One raw pen sample, and the queue every one of them goes through.
//!
//! The listeners (X11 on its own thread, Wayland's tablet protocol read on the window's thread, Windows and macOS from the window
//! system's own pen events, and the mouse and fingers from egui's events) all push the same `RawPen` here, one per hardware
//! report, with the pen's own clock and the moment the sample reached us. Nothing is dropped, merged or thinned on the way:
//! a frame takes every sample that came since the last one (the lesson of Umber and Barro: one reading a frame cuts every bend
//! of a fast stroke into straight lines). From Barro's `pen.rs` (`PenSample`, `queue_push`), grown to carry the position, the
//! twist, the buttons and the device.

use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Where a sample came from, which decides how much is known about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// X11 XInput2 raw events: pressure and tilt from the device; the position is asked for beside each one.
    X11,
    /// Wayland's tablet protocol: everything, with the position.
    Wayland,
    /// Windows' pointer messages (Windows Ink).
    WindowsInk,
    /// macOS tablet events.
    Mac,
    /// A mouse or trackpad, from the window's pointer events.
    Mouse,
    /// A finger, from the window's touch events.
    Touch,
}

impl Source {
    /// The pointer type this reads as to the stroke code.
    pub fn is_pen(self) -> bool {
        !matches!(self, Source::Mouse | Source::Touch)
    }
    pub fn name(self) -> &'static str {
        match self {
            Source::X11 => "X11",
            Source::Wayland => "Wayland",
            Source::WindowsInk => "Windows Ink",
            Source::Mac => "macOS",
            Source::Mouse => "mouse",
            Source::Touch => "touch",
        }
    }
}

/// The buttons, in the bits a browser uses for them (`PointerEvent.buttons`), so `fl-pen` reads a native pen exactly as it read
/// Chromium's: the tip, the barrel button nearest the tip, the other one, a third and fourth, and the eraser end.
pub mod bits {
    pub const TIP: u32 = 1;
    pub const BARREL1: u32 = 2;
    pub const BARREL2: u32 = 4;
    pub const BARREL3: u32 = 8;
    pub const BARREL4: u32 = 16;
    pub const ERASER: u32 = 32;
    /// A mouse's own buttons: left, right, middle.
    pub const LEFT: u32 = 1;
    pub const RIGHT: u32 = 2;
    pub const MIDDLE: u32 = 4;
}

/// One reading from a pen, mouse or finger.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawPen {
    /// When the system took it, in seconds on its own clock (0 when it does not say). Only differences mean anything: they give
    /// the rate, and which samples belong to which moment.
    pub t: f64,
    /// When we first had it (the listener's thread woke for it), in seconds on our own clock (`clock()`).
    pub arrived: f64,
    /// When it joined the queue, on the same clock. The gap from `arrived` is the listener's own time with it (for X11, asking where
    /// the pen is); the gap to the frame that takes it is the wait in the queue.
    pub queued: f64,
    /// How long it sat before we got it, in seconds, when the system's own clock lets us tell (X11's does: the gap between its time
    /// and ours, less the smallest gap seen). 0 when unknown.
    pub lag: f64,
    /// Where the pen says it is, in window points, when the listener can tell (Wayland's protocol does; X11's is asked for beside
    /// each sample). `None` is filled in from the window's pointer position (`pair.rs`).
    pub pos: Option<[f32; 2]>,
    /// 0 to 1, straight from the device (no curve applied).
    pub pressure: f32,
    /// Degrees from upright, -90 to 90, left to right then top to bottom. `None` when the pen does not say.
    pub tilt: Option<[f32; 2]>,
    /// Degrees about the barrel, 0 to 360. `None` when the pen does not say.
    pub twist: Option<f32>,
    /// The buttons down, in the browser's bits (see `bits`).
    pub buttons: u32,
    /// The tip is on the surface.
    pub touching: bool,
    /// The eraser end of the pen is the one in use.
    pub eraser: bool,
    /// The pen is near enough for the system to see it (hovering or touching). False for the sample that says it left.
    pub in_range: bool,
    /// Which physical device sent it, when the system says (X11 gives the eraser end a device of its own).
    pub device: Option<i64>,
    pub source: Source,
}

impl Default for RawPen {
    fn default() -> RawPen {
        RawPen { t: 0.0, arrived: 0.0, queued: 0.0, lag: 0.0, pos: None, pressure: 0.0, tilt: None, twist: None, buttons: 0, touching: false, eraser: false, in_range: true, device: None, source: Source::X11 }
    }
}

/// Seconds since the first reading anywhere, on one clock for every thread.
pub fn clock() -> f64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// The queue never holds more than this (a pen hovering for a long while, with no frame taking them); the oldest go.
pub const QUEUE_MAX: usize = 4096;

/// Shared between a listener and the frame that reads it. Cloning gives another handle to the same queue.
#[derive(Clone, Default)]
pub struct Queue(Arc<Mutex<Vec<RawPen>>>);

impl Queue {
    /// Adds a sample, stamping the moment it arrived. Never blocks for long: the lock is held for a push and nothing else.
    pub fn push(&self, mut s: RawPen) {
        s.queued = clock();
        if s.arrived == 0.0 {
            s.arrived = s.queued;
        }
        let mut q = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() >= QUEUE_MAX {
            q.drain(..QUEUE_MAX / 2);
        }
        q.push(s);
    }

    /// Everything since the last call, oldest first. Call once a frame.
    pub fn take(&self) -> Vec<RawPen> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn len(&self) -> usize {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

/// What the listeners know about the pen as a device, for the pen check and for choosing between a pen and a mouse.
#[derive(Clone, Debug, Default)]
pub struct Status {
    /// Name of the last pen that sent anything, or the first one found.
    pub device: Option<String>,
    /// Pressure levels the device reports.
    pub levels: u32,
    /// The pen, not a mouse, moved the pointer last.
    pub active: bool,
    /// Why there is no pen input, when there is none.
    pub problem: Option<String>,
    /// Where the pen input comes from.
    pub via: Option<&'static str>,
    /// When a real mouse last moved, and when the pen last pressed (our clock), where the listener can tell one from the other. Both drive
    /// the one pointer, so without this a click of the mouse looks like the pen's copy of it. Only moving counts for the mouse: a tablet's
    /// driver can send a pen button as a mouse click, and that is not a hand on the mouse.
    pub mouse_at: Option<f64>,
    pub pen_press_at: Option<f64>,
}

impl Status {
    /// The mouse, not the pen, was the last one used on purpose. A pen lying on the tablet goes on sending hovers, which say nothing.
    pub fn mouse_last(&self) -> bool {
        self.mouse_at.is_some_and(|m| self.pen_press_at.is_none_or(|p| m > p))
    }
}

#[derive(Clone, Default)]
pub struct SharedStatus(Arc<Mutex<Status>>);

impl SharedStatus {
    pub fn get(&self) -> Status {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn update(&self, f: impl FnOnce(&mut Status)) {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()));
    }
}

/// A tablet key or a barrel button for the key table, as Barro keeps them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PenButton {
    /// A button on the pen's barrel, counted from the tip.
    Barrel(u8),
    /// One of the tablet's own keys.
    Express(u8),
}

#[derive(Default)]
struct ButtonState {
    presses: Vec<PenButton>,
    down: Vec<PenButton>,
}

/// The buttons on the pen's barrel and the tablet's own keys. A press is kept until a frame reads it, so a quick tap between two
/// frames isn't lost, and what is held now is kept beside it for the actions you hold (Barro's `penbuttons.rs`).
#[derive(Clone, Default)]
pub struct Buttons(Arc<Mutex<ButtonState>>);

impl Buttons {
    pub fn set(&self, button: PenButton, pressed: bool) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if pressed {
            if !s.down.contains(&button) {
                s.down.push(button);
                s.presses.push(button);
            }
        } else {
            s.down.retain(|b| *b != button);
        }
    }

    /// The buttons that went down since the last call, and the ones down now. Call once a frame.
    pub fn take(&self) -> (Vec<PenButton>, Vec<PenButton>) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        (std::mem::take(&mut s.presses), s.down.clone())
    }

    /// Lets go of everything (the pen left, or its device went).
    pub fn release_all(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).down.clear();
    }
}

/// The barrel button an X11 pen button number is: 2 and 3 are the two on a Wacom-style barrel, 8 and 9 the next two (4 to 7 are the
/// wheel, and 1 is the tip).
pub fn barrel_from_x11(detail: u32) -> Option<PenButton> {
    Some(PenButton::Barrel(match detail {
        2 => 1,
        3 => 2,
        8 => 3,
        9 => 4,
        _ => return None,
    }))
}

/// The tablet key an X11 pad button number is: 1 to 3, then 8 and up with the wheel's 4 to 7 left out so the keys count on without gaps.
pub fn express_from_x11(detail: u32) -> Option<PenButton> {
    match detail {
        1..=3 => Some(PenButton::Express(detail as u8)),
        8..=35 => Some(PenButton::Express((detail - 4) as u8)),
        _ => None,
    }
}

/// The barrel button a Linux input button code is (BTN_STYLUS, BTN_STYLUS2 and BTN_STYLUS3, which are what the tablet protocol on Wayland reports).
pub fn barrel_from_evdev(code: u32) -> Option<PenButton> {
    Some(PenButton::Barrel(match code {
        0x14b => 1,
        0x14c => 2,
        0x149 => 3,
        _ => return None,
    }))
}

/// A tablet key from the Wayland protocol's zero-based count.
pub fn express_from_index(index: u32) -> Option<PenButton> {
    (index < 32).then(|| PenButton::Express(index as u8 + 1))
}

/// A barrel button as its bit in `bits` (1 is the one nearest the tip).
pub fn barrel_bit(n: u8) -> u32 {
    match n {
        1 => bits::BARREL1,
        2 => bits::BARREL2,
        3 => bits::BARREL3,
        4 => bits::BARREL4,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_queue_keeps_every_sample_in_order_and_stamps_when_each_came() {
        let q = Queue::default();
        for i in 0..10 {
            q.push(RawPen { pressure: i as f32 / 10.0, ..Default::default() });
        }
        let got = q.take();
        assert_eq!(got.len(), 10);
        assert!(got.windows(2).all(|w| w[0].pressure < w[1].pressure && w[0].arrived <= w[1].arrived));
        assert!(got.iter().all(|s| s.arrived > 0.0));
        assert!(q.take().is_empty());
    }

    #[test]
    fn a_pen_left_hovering_never_grows_the_queue_without_end() {
        let q = Queue::default();
        for i in 0..(QUEUE_MAX * 3) {
            q.push(RawPen { pressure: (i % 100) as f32, ..Default::default() });
        }
        assert!(q.len() <= QUEUE_MAX);
        // The newest are the ones kept.
        let last = q.take().last().copied().unwrap();
        assert_eq!(last.pressure, ((QUEUE_MAX * 3 - 1) % 100) as f32);
    }

    #[test]
    fn a_tap_between_two_frames_is_still_read_once_and_a_held_button_is_held() {
        let b = Buttons::default();
        b.set(PenButton::Barrel(1), true);
        b.set(PenButton::Barrel(1), false);
        let (presses, down) = b.take();
        assert_eq!(presses, vec![PenButton::Barrel(1)]);
        assert!(down.is_empty());
        b.set(PenButton::Barrel(2), true);
        b.set(PenButton::Barrel(2), true);
        let (presses, down) = b.take();
        assert_eq!((presses, down), (vec![PenButton::Barrel(2)], vec![PenButton::Barrel(2)]));
        let (presses, down) = b.take();
        assert!(presses.is_empty());
        assert_eq!(down, vec![PenButton::Barrel(2)]);
        b.release_all();
        assert!(b.take().1.is_empty());
    }

    #[test]
    fn the_numbers_the_systems_use_become_barrel_buttons_and_tablet_keys() {
        assert_eq!(barrel_from_x11(2), Some(PenButton::Barrel(1)));
        assert_eq!(barrel_from_x11(3), Some(PenButton::Barrel(2)));
        assert_eq!(barrel_from_x11(1), None);
        assert_eq!(barrel_from_x11(4), None);
        assert_eq!(barrel_from_evdev(0x14b), Some(PenButton::Barrel(1)));
        assert_eq!(barrel_from_evdev(0x14c), Some(PenButton::Barrel(2)));
        assert_eq!(express_from_x11(3), Some(PenButton::Express(3)));
        assert_eq!(express_from_x11(5), None);
        assert_eq!(express_from_x11(8), Some(PenButton::Express(4)));
        assert_eq!(express_from_index(0), Some(PenButton::Express(1)));
        assert_eq!(express_from_index(40), None);
        assert_eq!(barrel_bit(1), bits::BARREL1);
        assert_eq!(barrel_bit(2), bits::BARREL2);
    }
}
