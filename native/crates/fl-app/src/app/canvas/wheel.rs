//! What the wheel, a trackpad pinch, Space and Alt mean on the canvas: the decisions from `src/canvas/input.ts`,
//! `wheelStream.ts`, `wheelNotch.ts` and `altPress.ts`, kept apart from the window so they can be tested.

use super::view::{js_round, wheel_pixels, wheel_zoom_factor, WheelKind, ZoomStep};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelMode {
    Zoom,
    Scroll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelCtrl {
    Same,
    Bigger,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WheelIntent {
    Zoom { factor_delta: f64, step: ZoomStep },
    Pan { dx: f64, dy: f64 },
}

/// A wheel event as the web calls it: `delta_mode` 0 pixels, 1 lines, 2 pages; a positive `delta_y` is down.
#[derive(Clone, Copy, Debug, Default)]
pub struct WheelLike {
    pub delta_x: f64,
    pub delta_y: f64,
    pub delta_mode: u8,
    pub ctrl: bool,
    pub meta: bool,
    pub shift: bool,
    pub alt: bool,
}

/// Three sizes of zoom step. **Alt** always takes small careful steps. A **Ctrl** that isn't needed to zoom in the first place
/// takes big ones: with the wheel set to zoom that is plain Ctrl, and with it set to scroll (where Ctrl is what starts the zoom)
/// it is Ctrl and Shift. A trackpad pinch is left alone, since its own steps are already small. With the wheel already on zoom,
/// `ctrl_big` `Same` turns the plain-Ctrl big steps off; Ctrl and Shift still takes big steps either way.
pub fn zoom_step(e: &WheelLike, mode: WheelMode, ctrl_big: WheelCtrl) -> ZoomStep {
    if e.alt {
        return ZoomStep::Fine;
    }
    let ctrl = e.ctrl || e.meta;
    if ctrl && ((mode == WheelMode::Zoom && (ctrl_big == WheelCtrl::Bigger || e.shift)) || (mode == WheelMode::Scroll && e.shift)) {
        return ZoomStep::Coarse;
    }
    ZoomStep::Normal
}

/// Ctrl (and a trackpad pinch) always zooms. Otherwise 'zoom' mode zooms with the wheel and sends Shift+wheel sideways; 'scroll'
/// mode pans. Two-finger trackpad scrolling carries sideways movement, so it pans in either mode instead of zooming under the
/// person's fingers.
pub fn wheel_intent(e: &WheelLike, mode: WheelMode, ctrl_big: WheelCtrl) -> WheelIntent {
    let scale = match e.delta_mode {
        1 => 16.0,
        2 => 400.0,
        _ => 1.0,
    };
    let mut dx = e.delta_x * scale;
    let mut dy = e.delta_y * scale;
    if e.ctrl || e.meta {
        return WheelIntent::Zoom { factor_delta: e.delta_y, step: zoom_step(e, mode, ctrl_big) };
    }
    if e.shift && dx == 0.0 {
        dx = dy;
        dy = 0.0;
    }
    let sideways = e.shift || dx != 0.0;
    if mode == WheelMode::Zoom && !sideways {
        return WheelIntent::Zoom { factor_delta: e.delta_y, step: zoom_step(e, mode, ctrl_big) };
    }
    WheelIntent::Pan { dx, dy }
}

// ---------------------------------------------------------------- the wheel's notch

/// What a notch is taken to be until we have seen better: the usual wheel.
pub const DEFAULT_NOTCH: f64 = 100.0;
/// Smaller than this is a high-resolution wheel's small step or a trackpad's scroll, not a notch.
pub const MIN_NOTCH: f64 = 30.0;
/// Bigger than this is not a notch either (a fast fling, or a mouse with its own acceleration).
pub const MAX_NOTCH: f64 = 160.0;
/// How many recent events are compared.
pub const NOTCH_WINDOW: usize = 12;
/// How many of them have to be the same size before that size is the notch.
pub const NOTCH_AGREE: usize = 3;
/// Within this many pixels counts as the same size.
const SAME: f64 = 0.5;

/// The size that most of the recent events agree on, or None when no size has enough of them (or none is a notch).
pub fn agreed_notch(recent: &[f64]) -> Option<f64> {
    let mut best: Option<(f64, usize)> = None;
    for &a in recent {
        if a < MIN_NOTCH || a > MAX_NOTCH {
            continue;
        }
        let same: Vec<f64> = recent.iter().copied().filter(|b| (a - b).abs() <= SAME).collect();
        if same.len() >= NOTCH_AGREE && best.is_none_or(|(_, n)| same.len() > n) {
            best = Some((same.iter().sum::<f64>() / same.len() as f64, same.len()));
        }
    }
    best.map(|(size, _)| js_round(size * 10.0) / 10.0)
}

/// Whether a notch is far enough from 100 to be worth pointing out.
pub fn is_unusual_notch(notch: f64) -> bool {
    (notch - DEFAULT_NOTCH).abs() > 5.0
}

/// Learning what one notch of this machine's mouse wheel says. A notch should zoom the same quarter on a wheel that says 45 as
/// on one that says 100, so we watch the plain wheel events and take the size that keeps turning up as the notch.
#[derive(Clone, Debug)]
pub struct NotchLearner {
    recent: Vec<f64>,
    current: f64,
    /// True once this run has seen enough events to agree on a size (as against only trusting the remembered one).
    pub settled: bool,
}

impl NotchLearner {
    pub fn new(seed: f64) -> NotchLearner {
        NotchLearner { recent: Vec::new(), current: if (MIN_NOTCH..=MAX_NOTCH).contains(&seed) { seed } else { DEFAULT_NOTCH }, settled: false }
    }

    pub fn notch(&self) -> f64 {
        self.current
    }

    /// Take what one plain wheel event said, in pixels (sign does not matter). Returns the new notch when it changed.
    pub fn see(&mut self, px: f64) -> Option<f64> {
        let a = px.abs();
        if a.is_nan() || a <= 0.0 {
            return None;
        }
        self.recent.push(a);
        if self.recent.len() > NOTCH_WINDOW {
            self.recent.remove(0);
        }
        let size = agreed_notch(&self.recent)?;
        self.settled = true;
        if (size - self.current).abs() > SAME {
            self.current = size;
            return Some(size);
        }
        None
    }

    pub fn reset(&mut self) {
        self.recent.clear();
        self.settled = false;
    }
}

impl Default for NotchLearner {
    fn default() -> Self {
        NotchLearner::new(DEFAULT_NOTCH)
    }
}

// ---------------------------------------------------------------- telling a wheel from a pinch

/// How far back the stream looks.
pub const STREAM_WINDOW_MS: f64 = 250.0;

/// Whole numbers, give or take rounding.
pub fn is_whole(n: f64) -> bool {
    (n - js_round(n)).abs() < 0.01
}

/// Zoom speed multipliers for the Zoom speed preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomSpeed {
    Slow,
    Normal,
    Fast,
}

impl ZoomSpeed {
    pub fn scale(self) -> f64 {
        match self {
            ZoomSpeed::Slow => 0.6,
            ZoomSpeed::Normal => 1.0,
            ZoomSpeed::Fast => 1.6,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WheelEventLike {
    pub delta_y: f64,
    pub delta_mode: u8,
    pub ctrl: bool,
    pub meta: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelReading {
    pub kind: WheelKind,
    pub factor: f64,
    /// Events in the window, this one included.
    pub burst: usize,
    /// How many pixels this wheel says for one notch, as learned so far.
    pub notch: f64,
}

/// Telling a mouse wheel from a trackpad pinch by watching the run of events, not by how big one of them is. A real pinch arrives
/// as Ctrl+wheel with fractional deltas, so that is what counts. It also lets a `NotchLearner` hear the plain wheel events.
/// Nothing here adds events up: the zoom is e to the power of the distance turned, so a burst of small events multiplies out to
/// the same zoom as one big one.
#[derive(Clone, Debug, Default)]
pub struct WheelStream {
    seen: Vec<(f64, bool)>,
    pub learner: NotchLearner,
}

impl WheelStream {
    pub fn new(learner: NotchLearner) -> WheelStream {
        WheelStream { seen: Vec::new(), learner }
    }

    /// Take one event, returning what it is and how much it zooms. `dpr` is the screen scaling, `t` the time in ms.
    pub fn read(&mut self, e: &WheelEventLike, t: f64, step: ZoomStep, dpr: f64, speed: f64) -> WheelReading {
        // Whole either as sent or once the screen scaling is divided out: a plain wheel is one or the other.
        let fractional = e.delta_mode == 0 && !is_whole(e.delta_y) && !is_whole(wheel_pixels(e.delta_y, 0, dpr));
        self.seen.retain(|s| t - s.0 < STREAM_WINDOW_MS);
        self.seen.push((t, fractional));
        let ctrl = e.ctrl || e.meta;
        let kind = if ctrl && e.delta_mode == 0 && self.seen.iter().any(|s| s.1) { WheelKind::Pinch } else { WheelKind::Wheel };
        // Only a plain wheel teaches the notch: not a pinch, and not a fractional trackpad scroll.
        if kind == WheelKind::Wheel && !fractional {
            self.learner.see(wheel_pixels(e.delta_y, e.delta_mode, dpr));
        }
        let notch = self.learner.notch();
        WheelReading { kind, factor: wheel_zoom_factor(e.delta_y, e.delta_mode, step, kind, dpr, speed, notch), burst: self.seen.len(), notch }
    }

    pub fn reset(&mut self) {
        self.seen.clear();
    }
}

// ---------------------------------------------------------------- Space and Alt

/// A press of Space released within this long, without a drag, is a tap.
pub const SPACE_TAP_MS: f64 = 200.0;

/// Tracks one Space press. A pointer press while it's held (a pan) or another key spoils the tap.
#[derive(Clone, Debug, Default)]
pub struct SpaceTap {
    down: Option<f64>,
    spoiled: bool,
}

impl SpaceTap {
    /// Space went down (repeats from holding it don't restart the clock).
    pub fn press(&mut self, now: f64) {
        if self.down.is_none() {
            self.down = Some(now);
            self.spoiled = false;
        }
    }

    /// A drag, another key or anything else that means Space is being used as a modifier.
    pub fn spoil(&mut self) {
        self.spoiled = true;
    }

    /// Space came up: was that a tap?
    pub fn release(&mut self, now: f64) -> bool {
        let d = self.down.take();
        d.is_some_and(|d| !self.spoiled && now - d <= SPACE_TAP_MS)
    }

    pub fn reset(&mut self) {
        self.down = None;
    }
}

pub use fl_pen::stream::{TURN_SLOP_MOUSE, TURN_SLOP_PEN};

pub fn turn_slop(pointer_type: &str) -> f64 {
    if pointer_type == "pen" { TURN_SLOP_PEN } else { TURN_SLOP_MOUSE }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AltPress {
    Waiting,
    Turning,
}

/// The state of an Alt press after the pointer has moved by (dx, dy) from where it went down: a press is a pick until the pointer
/// has travelled further than a small distance from where it went down, and a turn for good after that.
pub fn alt_press_moved(state: AltPress, dx: f64, dy: f64, pointer_type: &str) -> AltPress {
    if state == AltPress::Turning {
        return AltPress::Turning;
    }
    let slop = turn_slop(pointer_type);
    if dx * dx + dy * dy > slop * slop { AltPress::Turning } else { AltPress::Waiting }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AltRelease {
    Pick,
    Nothing,
}

/// What letting go does: a press that never became a turn is a pick (or the plain click of the tool).
pub fn alt_press_released(state: AltPress) -> AltRelease {
    if state == AltPress::Waiting { AltRelease::Pick } else { AltRelease::Nothing }
}

/// The tools whose Alt press is free to turn the view.
pub const ALT_TURN_TOOLS: [&str; 15] = ["pencil", "brush", "eraser", "fill", "shade", "dither", "spray", "gradient", "soft-brush", "airbrush", "highlighter", "soft-eraser", "smudge", "charcoal", "pixel-brush"];

/// Does this press start the pick-or-turn wait? Alt on its own (no Shift, Ctrl or Cmd), the main button, a free tool.
pub fn alt_turn_press(alt: bool, shift: bool, modifier: bool, button: i32, tool: &str, pointer_type: &str) -> bool {
    alt && !shift && !modifier && button == 0 && pointer_type != "touch" && ALT_TURN_TOOLS.contains(&tool)
}

/// The painting tools where Alt on a pixel layer picks a colour instead of painting (`ALT_PICK_TOOLS`; the gradient tool keeps its press).
pub const ALT_PICK_TOOLS: [&str; 14] = ["pencil", "brush", "eraser", "fill", "shade", "dither", "spray", "soft-brush", "airbrush", "highlighter", "soft-eraser", "smudge", "charcoal", "pixel-brush"];

/// What an Alt press does with `tool` on a layer of this kind (`altTurnPress` and `altPicks`, as the pen path needs them).
pub fn alt_use(tool: &str, layer_kind: Option<&str>) -> fl_pen::stream::AltUse {
    use fl_pen::stream::AltUse;
    if layer_kind == Some("pixel") && ALT_PICK_TOOLS.contains(&tool) {
        AltUse::Pick
    } else if ALT_TURN_TOOLS.contains(&tool) {
        AltUse::Turn
    } else {
        AltUse::Tool
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::canvas::testutil::*;
    use serde_json::Value;

    fn mode_of(v: &Value) -> WheelMode {
        if v == "scroll" { WheelMode::Scroll } else { WheelMode::Zoom }
    }
    fn ctrl_of(v: &Value) -> WheelCtrl {
        if v == "bigger" { WheelCtrl::Bigger } else { WheelCtrl::Same }
    }
    fn like(e: &Value) -> WheelLike {
        let b = |k: &str| e[k].as_bool().unwrap_or(false);
        WheelLike { delta_x: n(&e["deltaX"]), delta_y: n(&e["deltaY"]), delta_mode: n(&e["deltaMode"]) as u8, ctrl: b("ctrlKey"), meta: b("metaKey"), shift: b("shiftKey"), alt: b("altKey") }
    }

    #[test]
    fn matches_the_wheel_goldens() {
        let cases = golden("wheel");
        assert!(cases.len() > 700);
        for (i, c) in cases.iter().enumerate() {
            let e = like(&c["e"]);
            let (mode, ctrl_big) = (mode_of(&c["mode"]), ctrl_of(&c["ctrlBig"]));
            match c["fn"].as_str().unwrap() {
                "zoomStep" => assert_eq!(zoom_step(&e, mode, ctrl_big).name(), c["out"].as_str().unwrap(), "case {i}"),
                "wheelIntent" => {
                    let got = wheel_intent(&e, mode, ctrl_big);
                    let out = &c["out"];
                    match got {
                        WheelIntent::Zoom { factor_delta, step } => {
                            assert_eq!(out["kind"], "zoom", "case {i}");
                            assert_eq!(factor_delta, n(&out["factorDelta"]), "case {i}");
                            assert_eq!(step.name(), out["step"].as_str().unwrap(), "case {i}");
                        }
                        WheelIntent::Pan { dx, dy } => {
                            assert_eq!(out["kind"], "pan", "case {i}");
                            assert_eq!((dx, dy), (n(&out["dx"]), n(&out["dy"])), "case {i}");
                        }
                    }
                }
                other => panic!("unknown {other}"),
            }
        }
    }

    #[test]
    fn matches_the_notch_and_stream_goldens() {
        for (i, c) in golden("wheel-notch").iter().enumerate() {
            match c["fn"].as_str().unwrap() {
                "agreedNotch" => {
                    let recent: Vec<f64> = c["recent"].as_array().unwrap().iter().map(n).collect();
                    let got = agreed_notch(&recent);
                    match (&c["out"], got) {
                        (Value::Null, None) => {}
                        (v, Some(g)) => assert_eq!(n(v), g, "case {i}"),
                        (v, g) => panic!("case {i}: want {v}, got {g:?}"),
                    }
                }
                "learner" => {
                    let mut l = NotchLearner::new(n(&c["seed"]));
                    for (k, px) in c["seen"].as_array().unwrap().iter().enumerate() {
                        l.see(n(px));
                        let want = &c["out"][k];
                        assert_eq!(l.notch(), n(&want["notch"]), "case {i} step {k}");
                        assert_eq!(l.settled, want["settled"].as_bool().unwrap(), "case {i} step {k}");
                    }
                }
                "stream" => {
                    let mut s = WheelStream::new(NotchLearner::default());
                    let dpr = n(&c["dpr"]);
                    for (k, ev) in c["events"].as_array().unwrap().iter().enumerate() {
                        let e = WheelEventLike { delta_y: n(&ev["e"]["deltaY"]), delta_mode: n(&ev["e"]["deltaMode"]) as u8, ctrl: ev["e"]["ctrlKey"].as_bool().unwrap(), meta: false };
                        let got = s.read(&e, n(&ev["t"]), ZoomStep::from_name(ev["step"].as_str().unwrap()), dpr, n(&ev["speed"]));
                        let want = &ev["out"];
                        let at = format!("stream {i} event {k}");
                        assert_eq!(if got.kind == WheelKind::Pinch { "pinch" } else { "wheel" }, want["kind"].as_str().unwrap(), "{at}");
                        assert_close(&at, got.factor, n(&want["factor"]), 1e-12);
                        assert_eq!(got.burst as f64, n(&want["burst"]), "{at}");
                        assert_eq!(got.notch, n(&want["notch"]), "{at}");
                    }
                }
                "isWhole" => assert_eq!(is_whole(n(&c["n"])), c["out"].as_bool().unwrap(), "case {i}"),
                other => panic!("unknown {other}"),
            }
        }
    }

    #[test]
    fn matches_the_input_goldens() {
        for (i, c) in golden("input").iter().enumerate() {
            match c["fn"].as_str().unwrap() {
                "spaceTap" => {
                    let mut st = SpaceTap::default();
                    for step in c["script"].as_array().unwrap() {
                        match step["op"].as_str().unwrap() {
                            "press" => st.press(n(&step["t"])),
                            "release" => assert_eq!(st.release(n(&step["t"])), step["out"].as_bool().unwrap(), "case {i}"),
                            "spoil" => st.spoil(),
                            _ => st.reset(),
                        }
                    }
                }
                "turnSlop" => assert_eq!(turn_slop(c["pointerType"].as_str().unwrap()), n(&c["out"]), "case {i}"),
                "altPressMoved" => {
                    let state = if c["state"] == "turning" { AltPress::Turning } else { AltPress::Waiting };
                    let got = alt_press_moved(state, n(&c["dx"]), n(&c["dy"]), c["pointerType"].as_str().unwrap());
                    assert_eq!(if got == AltPress::Turning { "turning" } else { "waiting" }, c["out"].as_str().unwrap(), "case {i}");
                }
                "altPressReleased" => {
                    let state = if c["state"] == "turning" { AltPress::Turning } else { AltPress::Waiting };
                    assert_eq!(if alt_press_released(state) == AltRelease::Pick { "pick" } else { "nothing" }, c["out"].as_str().unwrap(), "case {i}");
                }
                "altTurnPress" => {
                    let o = &c["o"];
                    let b = |k: &str| o[k].as_bool().unwrap();
                    assert_eq!(alt_turn_press(b("alt"), b("shift"), b("mod"), n(&o["button"]) as i32, o["tool"].as_str().unwrap(), o["pointerType"].as_str().unwrap()), c["out"].as_bool().unwrap(), "case {i}");
                }
                other => panic!("unknown {other}"),
            }
        }
    }

    #[test]
    fn alt_picks_on_pixel_layers_and_turns_on_free_tools_only() {
        use fl_pen::stream::AltUse;
        assert_eq!(alt_use("pencil", Some("pixel")), AltUse::Pick);
        assert_eq!(alt_use("pencil", Some("vector")), AltUse::Turn);
        assert_eq!(alt_use("pixel-brush", Some("pixel")), AltUse::Pick);
        // The gradient tool turns but never picks; shapes and selections keep Alt for themselves.
        assert_eq!(alt_use("gradient", Some("pixel")), AltUse::Turn);
        assert_eq!(alt_use("rectangle", Some("pixel")), AltUse::Tool);
        assert_eq!(alt_use("select", None), AltUse::Tool);
    }
}
