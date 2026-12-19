//! A pointer event in, what the tool is told out: the path a pen stroke takes in `src/canvas/engine.ts` before a tool sees a
//! point (the press read through the pen's settings, the stabilizer on every sample, a release that never came, the lift).
//! The two decisions that were small enough to lift out of the engine are `src/tablet/stream.ts`.
//!
//! What is *not* here, because it is the canvas's and the tools' own: where a point lands in the document (the caller gives
//! document pixels), the Alt-turn wait, handles that work with any tool, and which layers a tool works on. `Out` says what the
//! press turned out to be (draw, pick, pan, paint with colour B) and the canvas does the rest.

use crate::buttons::{PenButtonSettings, PenHost, PointerType, PressLike, PressMeaning, meaning_of_press};
use crate::effect::PenEffect;
use crate::filter::PenFilter;
use crate::input::{PenFields, PointerLike, pen_fields};
use crate::settings::PenSettings;
use crate::stabilizer::Sample;
use crate::tool::{ToolGuess, ToolLike};

/// How long after a press that said 0 a move that still says 0 counts as the lightest touch (ms), before it is a pen without pressure.
pub const SETTLE_MS: f64 = 80.0;

/// What a tool is told about a point (`ToolPointer`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolPointer {
    /// Document pixels.
    pub x: f64,
    pub y: f64,
    /// 0 to 1. 0.5 for devices without pressure.
    pub pressure: f64,
    /// True when the device really reports pressure (pen).
    pub has_pressure: bool,
    pub shift: bool,
    pub alt: bool,
    pub modifier: bool,
    pub button: i32,
    pub pointer_type: PointerType,
    /// Milliseconds, for velocity.
    pub time: f64,
    /// Pen only: how far the pen leans, in degrees from upright, left to right and top to bottom (-90 to 90).
    pub tilt_x: Option<f64>,
    pub tilt_y: Option<f64>,
    /// Pen only: how far the pen is turned about its own barrel, in degrees (0 to 359).
    pub twist: Option<f64>,
}

impl ToolPointer {
    pub fn reading(&self) -> crate::dynamics::PenReading {
        crate::dynamics::PenReading { pressure: self.pressure, has_pressure: self.has_pressure, tilt_x: self.tilt_x, tilt_y: self.tilt_y }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Down,
    Move,
    Up,
    /// The system took the pointer away (a cancelled touch).
    Cancel,
    /// The window lost focus or the pointer capture: whatever is held ends where it was.
    Lost,
}

/// One pointer event, in document pixels.
#[derive(Clone, Debug)]
pub struct PointerEvent {
    pub kind: Kind,
    pub pointer_type: PointerType,
    pub button: i32,
    pub buttons: u32,
    pub pressure: f64,
    pub x: f64,
    pub y: f64,
    pub time: f64,
    pub tilt_x: Option<f64>,
    pub tilt_y: Option<f64>,
    pub twist: Option<f64>,
    /// Which physical device sent it (X11 gives the eraser end its own), when the system says.
    pub device_id: Option<i64>,
    pub shift: bool,
    pub alt: bool,
    pub modifier: bool,
    /// Every sample the system folded into this move, oldest first (empty when it did not).
    pub coalesced: Vec<PointerEvent>,
}

impl PointerEvent {
    fn pointer_like(&self, is_down: bool) -> PointerLike {
        PointerLike { is_down, pointer_type: self.pointer_type, pressure: self.pressure, buttons: self.buttons, tilt_x: self.tilt_x, tilt_y: self.tilt_y, twist: self.twist }
    }
    fn tool_like(&self) -> ToolLike {
        ToolLike { pointer_type: self.pointer_type, device_id: self.device_id, button: self.button, buttons: self.buttons }
    }
    fn press_like(&self) -> PressLike {
        PressLike { pointer_type: self.pointer_type, button: self.button, buttons: self.buttons }
    }
    fn to_pointer(&self, pen: &PenSettings, is_down: bool) -> ToolPointer {
        let f: PenFields = pen_fields(&self.pointer_like(is_down), &pen.pen);
        ToolPointer {
            x: self.x,
            y: self.y,
            pressure: f.pressure,
            has_pressure: f.has_pressure,
            shift: self.shift,
            alt: self.alt,
            modifier: self.modifier,
            button: self.button,
            pointer_type: self.pointer_type,
            time: self.time,
            tilt_x: f.tilt_x,
            tilt_y: f.tilt_y,
            twist: f.twist,
        }
    }
}

/// What the stream needs to know about the canvas right now, for each event.
#[derive(Clone, Copy, Debug)]
pub struct Context<'a> {
    pub pen: &'a PenSettings,
    pub host: PenHost,
    /// The tool picked in the rail.
    pub tool: &'a str,
    /// Screen pixels per document pixel.
    pub zoom: f64,
    /// The pen modifier on right now, if any.
    pub effect: Option<&'a PenEffect>,
    /// The tool is drawn by hovering, so no button and no pressure is not a missed release.
    pub hover_drag: bool,
    /// Right-click paints with colour B (the Pixel workspace).
    pub paint_wells: bool,
    /// The Hand tool, or Space held: the tip moves the page.
    pub hand: bool,
    /// Four numbers in 0 to 1 for this stroke's tremor.
    pub phases: [f64; 4],
    /// What an Alt press does with the tool in hand.
    pub alt_press: AltUse,
}

/// What a press with Alt held does with the tool picked (`altTurnPress`, `altPicks`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AltUse {
    /// Alt is the tool's own (shapes draw from the middle, selections take away).
    #[default]
    Tool,
    /// A free tool: the press waits, a drag turns the view, a click is the tool's own press.
    Turn,
    /// A free tool on a pixel layer: as above, but the click picks a colour instead.
    Pick,
}

/// How far a mouse may wobble during a press and still be a click, in screen pixels.
pub const TURN_SLOP_MOUSE: f64 = 6.0;
/// The same for a pen: a hand holding a pen in the air above a tablet shakes a little more than a mouse does.
pub const TURN_SLOP_PEN: f64 = 9.0;

/// What happened, for the canvas to act on.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// A press that starts a stroke with `tool` (the eraser or the eyedropper when the pen's end or button said so).
    Down { ptr: ToolPointer, tool: String, restore: Option<String>, pick: bool, right_click: bool, filtered: bool, meaning: Option<PressMeaning> },
    /// A sample of the stroke, through the stabilizer. `catch_up` for the steps the brush walks after the pen lifts.
    Move { ptr: ToolPointer, catch_up: bool },
    /// The stroke ends.
    Up { ptr: ToolPointer, tool: String, restore: Option<String> },
    /// The stroke is thrown away.
    Cancel { tool: String, restore: Option<String> },
    PanStart { button: u8, meaning: Option<PressMeaning> },
    PanMove,
    PanEnd,
    /// No stroke is open: the pen or mouse hovering.
    Hover { ptr: ToolPointer, hover_eraser: bool },
    /// The release never came, and the stroke was ended where it last was.
    LostRelease,
    /// Nothing for the canvas to do, and why.
    Ignored(&'static str),
}

#[derive(Clone, Debug)]
enum Gesture {
    Tool { tool: String, restore: Option<String> },
    Pan,
    /// Alt is down on a free tool: the press is held back until it is a click or a turn (`altwait`).
    AltWait { down: PointerEvent },
    /// The wait became a turn of the view, which the canvas does; the tool never sees this press.
    AltTurn,
}

/// The state a stroke needs between events. One per canvas.
#[derive(Clone, Debug)]
pub struct PenStream {
    guess: ToolGuess,
    gesture: Option<Gesture>,
    filter: Option<PenFilter>,
    last: Option<ToolPointer>,
    pen_pressed: bool,
    /// When a pen press that said 0 went down (ms), until a real pressure arrives or the settling time is up: under X11 the press
    /// carries no pressure and the reading comes a few ms later, and a move in between that still says 0 is not "no pressure".
    zero_since: Option<f64>,
    /// An Alt press is being made again as a plain one.
    replaying: bool,
}

impl PenStream {
    /// `guess_eraser`: work out the eraser end from the device when no eraser bit comes (X11).
    pub fn new(guess_eraser: bool) -> PenStream {
        PenStream { guess: ToolGuess::new(guess_eraser), gesture: None, filter: None, last: None, pen_pressed: false, zero_since: None, replaying: false }
    }

    pub fn set_guess(&mut self, on: bool) {
        self.guess.enabled = on;
    }
    pub fn guess_mut(&mut self) -> &mut ToolGuess {
        &mut self.guess
    }
    /// A stroke is open.
    pub fn busy(&self) -> bool {
        self.gesture.is_some()
    }
    /// Where the brush is now, for drawing the string.
    pub fn last(&self) -> Option<&ToolPointer> {
        self.last.as_ref()
    }

    /// Takes one event. Gives what the canvas should do about it, oldest first.
    pub fn event(&mut self, e: &PointerEvent, cx: &Context) -> Vec<Out> {
        let mut out = Vec::new();
        match e.kind {
            Kind::Down => self.down(e, cx, &mut out),
            Kind::Move => self.mv(e, cx, &mut out),
            Kind::Up => {
                if self.gesture.is_some() {
                    self.finish(Some(e), cx, &mut out);
                }
            }
            Kind::Cancel => {
                if let Some(g) = self.gesture.take() {
                    self.filter = None;
                    self.last = None;
                    if let Gesture::Tool { tool, restore } = g {
                        out.push(Out::Cancel { tool, restore });
                    }
                }
            }
            Kind::Lost => {
                if self.gesture.is_some() {
                    self.finish(None, cx, &mut out);
                }
            }
        }
        out
    }

    fn down(&mut self, e: &PointerEvent, cx: &Context, out: &mut Vec<Out>) {
        let pen = e.pointer_type == PointerType::Pen;
        if pen {
            self.guess.observe(&e.tool_like());
        }
        if self.gesture.is_some() {
            out.push(Out::Ignored("busy"));
            return;
        }
        self.pen_pressed = pen && e.pressure > 0.0;
        self.zero_since = (pen && e.pressure == 0.0 && e.buttons != 0).then_some(e.time);
        // A pen's presses are read through its settings: the eraser end, and what each barrel button does.
        let meaning = pen.then(|| meaning_of_press(&e.press_like(), &cx.pen.pen.buttons(), self.guess.is_eraser(&e.tool_like()), &PenHost { user_swap: cx.pen.pen.swap_buttons, ..cx.host }));
        let button = meaning.map_or(e.button, |m| m.button as i32);
        let pen_eraser = meaning.is_some_and(|m| m.eraser);
        let pick = meaning.is_some_and(|m| m.pick);
        if button == 1 || (button == 0 && cx.hand && !pen_eraser && !pick) {
            self.gesture = Some(Gesture::Pan);
            out.push(Out::PanStart { button: button as u8, meaning });
            return;
        }
        let right_click = button == 2 && !pen_eraser && cx.paint_wells;
        if button != 0 && !pen_eraser && !right_click {
            out.push(Out::Ignored("button"));
            return;
        }
        if !self.replaying && !pen_eraser && !pick && !right_click && cx.alt_press != AltUse::Tool && e.alt && !e.shift && !e.modifier && button == 0 && e.pointer_type != PointerType::Touch {
            self.gesture = Some(Gesture::AltWait { down: e.clone() });
            out.push(Out::Ignored("alt wait"));
            return;
        }
        let tool = if pen_eraser {
            "eraser".to_string()
        } else if pick {
            "eyedropper".to_string()
        } else {
            cx.tool.to_string()
        };
        let restore = (pen_eraser && cx.tool != "eraser").then(|| cx.tool.to_string());
        let ptr = e.to_pointer(cx.pen, true);
        self.last = Some(ptr);
        self.filter = None;
        let tp = if !pick && !right_click { cx.pen.tool(&tool) } else { None };
        if let Some(tp) = tp {
            let f = PenFilter::new(tp, cx.zoom, Sample { x: ptr.x, y: ptr.y, pressure: ptr.pressure }, cx.effect, cx.phases);
            if f.active() {
                self.filter = Some(f);
            }
        }
        self.gesture = Some(Gesture::Tool { tool: tool.clone(), restore: restore.clone() });
        out.push(Out::Down { ptr, tool, restore, pick, right_click, filtered: self.filter.is_some(), meaning });
    }

    fn mv(&mut self, e: &PointerEvent, cx: &Context, out: &mut Vec<Out>) {
        if e.pointer_type == PointerType::Pen {
            self.guess.observe(&e.tool_like());
        }
        match &self.gesture {
            None => {
                out.push(self.hover(e, cx));
                return;
            }
            Some(g) => {
                let is_tool = matches!(g, Gesture::Tool { .. });
                let (missing, pressed) = release_went_missing(e.pointer_type, e.pressure, e.buttons, self.pen_pressed, is_tool && cx.hover_drag);
                self.pen_pressed = pressed;
                if missing {
                    // The release never came (a button let go outside the window, a tip lifted with a barrel button held): end
                    // the stroke where it last was, as a normal release would, then take this move as a hover.
                    self.finish(None, cx, out);
                    out.push(Out::LostRelease);
                    out.push(self.hover(e, cx));
                    return;
                }
                if let Gesture::AltWait { down } = g {
                    // Not yet a drag: the first move past the small distance makes it one, and the tool never hears of it.
                    let slop = if e.pointer_type == PointerType::Pen { TURN_SLOP_PEN } else { TURN_SLOP_MOUSE };
                    let turned = (e.x - down.x).hypot(e.y - down.y) * cx.zoom > slop;
                    if turned {
                        self.gesture = Some(Gesture::AltTurn);
                    }
                    out.push(Out::Ignored("alt wait"));
                    return;
                }
                if matches!(self.gesture, Some(Gesture::AltTurn)) {
                    out.push(Out::Ignored("alt turn"));
                    return;
                }
                if !is_tool {
                    out.push(Out::PanMove);
                    return;
                }
            }
        }
        let list: Vec<&PointerEvent> = if e.coalesced.is_empty() { vec![e] } else { e.coalesced.iter().collect() };
        let mut ptr = self.last.unwrap_or_else(|| e.to_pointer(cx.pen, false));
        for ce in list {
            // A move that still says 0 just after a press that said 0 is the same lightest touch, not a pen with no pressure.
            let settling = ce.pointer_type == PointerType::Pen && ce.buttons != 0 && ce.pressure == 0.0 && self.zero_since.is_some_and(|t| ce.time - t < SETTLE_MS);
            if ce.pressure > 0.0 {
                self.zero_since = None;
            }
            ptr = self.steady(ce.to_pointer(cx.pen, settling));
            out.push(Out::Move { ptr, catch_up: false });
        }
        self.last = Some(ptr);
    }

    fn hover(&self, e: &PointerEvent, cx: &Context) -> Out {
        if e.buttons != 0 && e.pointer_type != PointerType::Pen {
            return Out::Ignored("hover buttons");
        }
        if e.pointer_type == PointerType::Touch {
            return Out::Ignored("touch");
        }
        let hover_eraser = e.pointer_type == PointerType::Pen && cx.pen.pen.eraser_end && ((e.buttons & 32) != 0 || self.guess.is_eraser(&e.tool_like()));
        Out::Hover { ptr: e.to_pointer(cx.pen, false), hover_eraser }
    }

    /// The pointer sample as the stabilizer's brush sees it (unchanged when the stabilizer is off).
    fn steady(&mut self, p: ToolPointer) -> ToolPointer {
        match &mut self.filter {
            None => p,
            Some(f) => {
                let s = f.push(Sample { x: p.x, y: p.y, pressure: p.pressure });
                ToolPointer { x: s.x, y: s.y, pressure: s.pressure, ..p }
            }
        }
    }

    /// Makes a waiting Alt press as the plain press it was: down at the first point, up at the release. A pick says so with the
    /// eyedropper, and without Alt, which is what asked for the pick and not "this layer only".
    fn replay(&mut self, down: &PointerEvent, up: &PointerEvent, cx: &Context, out: &mut Vec<Out>) {
        self.replaying = true;
        let (mut d, mut u, mut c) = (down.clone(), up.clone(), *cx);
        if cx.alt_press == AltUse::Pick {
            (d.alt, u.alt, c.tool) = (false, false, "eyedropper");
        }
        self.down(&d, &c, out);
        if self.gesture.is_some() {
            self.finish(Some(&u), &c, out);
        }
        self.replaying = false;
    }

    /// Ends the open gesture the way a release does, so what was drawn is kept. `e` is the release; without one (the release
    /// never came) the stroke ends where the last sample was.
    fn finish(&mut self, e: Option<&PointerEvent>, cx: &Context, out: &mut Vec<Out>) {
        let Some(g) = self.gesture.take() else { return };
        match g {
            Gesture::Tool { tool, restore } => {
                let last = self.last;
                let raw = match e {
                    Some(e) => Some(e.to_pointer(cx.pen, false)),
                    None => last,
                };
                let up = match (raw, last) {
                    (Some(raw), Some(last)) => Some(lift_pointer(raw, last, e.is_none_or(|e| e.pointer_type == PointerType::Pen))),
                    (raw, _) => raw,
                };
                match up {
                    Some(up) => {
                        let mut lift = up;
                        if let Some(f) = &mut self.filter {
                            // The brush walks the rest of the way to where the pen lifted.
                            let (before, end) = f.finish(Sample { x: up.x, y: up.y, pressure: up.pressure });
                            for s in before {
                                out.push(Out::Move { ptr: ToolPointer { x: s.x, y: s.y, pressure: s.pressure, ..up }, catch_up: true });
                            }
                            lift = ToolPointer { x: end.x, y: end.y, ..up };
                        }
                        out.push(Out::Up { ptr: lift, tool, restore });
                    }
                    None => out.push(Out::Cancel { tool, restore }),
                }
                self.filter = None;
            }
            Gesture::Pan => out.push(Out::PanEnd),
            Gesture::AltTurn => {}
            Gesture::AltWait { down } => {
                // Let go without moving far: not a turn after all, so the press is made as the tool would have taken it (a pick on a
                // pixel layer). One that never got its release does nothing.
                if let Some(up) = e {
                    self.replay(&down, up, cx, out);
                }
            }
        }
        self.last = None;
    }
}

/// A move with no release before it: the button is no longer down, or a pen's tip has lifted but a barrel button is held.
/// `pen_pressed` is whether this stroke's pen has reported a real pressure yet (a pressure of 0 only counts as a lift after that:
/// the first sample of a press may read 0). Gives the answer and the new `pen_pressed` (`releaseWentMissing`).
pub fn release_went_missing(pointer_type: PointerType, pressure: f64, buttons: u32, pen_pressed: bool, hover_drag: bool) -> (bool, bool) {
    let pressed = pen_pressed || (pointer_type == PointerType::Pen && pressure > 0.0);
    if pointer_type != PointerType::Pen && pointer_type != PointerType::Mouse {
        return (false, pressed);
    }
    // A tool that is drawn by hovering carries on with no button and no pressure.
    if hover_drag {
        return (false, pressed);
    }
    if buttons == 0 {
        return (true, pressed);
    }
    (pointer_type == PointerType::Pen && pressure == 0.0 && pressed, pressed)
}

/// The pointer a stroke ends with. A lifted pen reports no pressure, so the last real sample's pen fields stand for it.
pub fn lift_pointer(raw: ToolPointer, last: ToolPointer, from_pen: bool) -> ToolPointer {
    if from_pen { ToolPointer { pressure: last.pressure, has_pressure: last.has_pressure, tilt_x: last.tilt_x, tilt_y: last.tilt_y, twist: last.twist, ..raw } } else { raw }
}

/// For a canvas that wants the settings' button part without the rest.
pub fn buttons_of(pen: &PenSettings) -> PenButtonSettings {
    pen.pen.buttons()
}
