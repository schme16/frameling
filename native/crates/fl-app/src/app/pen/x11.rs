//! Pen pressure, tilt, the barrel buttons and the eraser end on X11, through XInput2 raw events. From Barro's `pen.rs` (itself from
//! Umber's), with the position added.
//!
//! winit gives no pen pressure on X11, so a background thread opens its own X connection, finds every pointer device with an "Abs
//! Pressure" valuator, and listens for raw events on the root window. Raw events reach every client that asks for them, whatever window
//! the pointer is over and whoever holds a grab, so they never fight winit's own input. Each raw event is one report from the
//! tablet, and each becomes one `RawPen` in the queue: nothing is thinned, so a fast stroke keeps every sample it had.
//!
//! Raw events carry the device's own numbers (pressure, tilt) and no screen position, so beside each one the thread asks the server
//! where the pointer is in the window (`XIQueryPointer`, in physical pixels, with the fraction the tablet's resolution gives). That is
//! the position at the moment of asking, a hair after the report; while the thread keeps up (it does, at hundreds of reports a second)
//! it is the report's. Until the window's id is known the position is left out and the frame fills it in from egui's pointer.

use super::sample::{self, PenButton, Queue, RawPen, SharedStatus, Source, bits, clock};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _, DeviceClassData, DeviceType, Fp3232, XIEventMask};
use x11rb::protocol::xproto::{Atom, ConnectionExt as _};

/// What the main thread tells the listener: which window to ask about, and how many pixels a point is.
#[derive(Default)]
pub struct WindowInfo {
    /// The X window id (0 until the window exists).
    pub window: AtomicU32,
    /// Pixels per point, as the bits of an `f32`.
    pub ppp: AtomicU32,
}

impl WindowInfo {
    pub fn set_ppp(&self, v: f32) {
        self.ppp.store(v.to_bits(), Ordering::Relaxed);
    }
    fn ppp(&self) -> f32 {
        let v = f32::from_bits(self.ppp.load(Ordering::Relaxed));
        if v > 0.0 { v } else { 1.0 }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Axis {
    pub number: u16,
    pub min: f64,
    pub max: f64,
}

impl Axis {
    /// Maps a raw value to 0..1.
    pub fn unit(&self, v: f64) -> f32 {
        let span = self.max - self.min;
        if span <= 0.0 { 0.0 } else { ((v - self.min) / span).clamp(0.0, 1.0) as f32 }
    }
}

#[derive(Clone, Debug)]
pub(super) struct PenDev {
    pub id: u16,
    pub name: String,
    /// The master pointer this tablet moves (what the position is asked of).
    pub master: u16,
    pub pressure: Axis,
    pub tilt: [Option<Axis>; 2],
    /// Rotation about the barrel ("Abs Rotary Z"), on pens that have it.
    pub twist: Option<Axis>,
    /// Last value of every valuator; raw events only carry the ones that changed.
    pub values: HashMap<u16, f64>,
    /// The tip's button (1) is down.
    pub tip: bool,
    /// The barrel buttons held, in the browser's bits.
    pub barrels: u32,
    /// A stand-in for a pen (see `TEST_DEVICE`): a pressure to report while the first button is down.
    pub stand_in_pressure: Option<f32>,
    /// A stand-in's first reports after a press, one pressure each (`TEST_RAMP`); every report after them is half strength.
    pub stand_in_ramp: Vec<f32>,
    /// How many reports this press has made so far.
    pub ramp_at: usize,
}

/// `FRAMELING_PEN_TEST_RAMP=0,0,0.116,0.231,0.32` gives the stand-in a press like a real tablet's under X11: the pressures it
/// reports for the press itself and the reports right after it, before it settles at half strength. For checking the first moments of a press.
pub const TEST_RAMP: &str = "FRAMELING_PEN_TEST_RAMP";

fn test_ramp() -> Vec<f32> {
    std::env::var(TEST_RAMP).ok().map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect()).unwrap_or_default()
}

/// `FRAMELING_PEN_TEST_DEVICE=XTEST` makes the listener treat any pointer whose name has these words in it as a pen, pressing at half
/// strength while its first button is down. It is how the real input path (the raw events, asking the server where the pointer is,
/// the queue, the frame) is driven and timed under Xvfb, where the only pointer is the test one `xdotool` moves. Not for use otherwise.
pub const TEST_DEVICE: &str = "FRAMELING_PEN_TEST_DEVICE";

#[derive(Default)]
pub(super) struct Devices {
    pub pens: HashMap<u16, PenDev>,
    /// Devices that move by relative motion: real mice and touchpads.
    pub mice: Vec<u16>,
    /// The tablet's own keys (a pad has buttons and no pressure).
    pub pads: HashSet<u16>,
    /// Whether the pen is over this window, so a press on another window (a screenshot tool's overlay) never draws here.
    pub gate: Gate,
}

impl Devices {
    /// Writes down that a real mouse moved, or that the pen pressed, so a frame can tell whose click the window was told of.
    fn note_use(&self, event: &Event, status: &SharedStatus, got: f64) {
        match event {
            Event::XinputRawMotion(e) if self.mice.contains(&e.sourceid) => status.update(|s| s.mouse_at = Some(got)),
            Event::XinputRawButtonPress(e) if self.pens.contains_key(&e.sourceid) => status.update(|s| s.pen_press_at = Some(got)),
            _ => {}
        }
    }
}

/// A mouse a tablet's driver makes up to send the pen's buttons through: what it does is the pen's doing.
fn made_up_mouse(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("opentabletdriver") || n.contains("tablet")
}

/// Raw events reach every client whatever window the pointer is over, so the pen's presses on a screenshot tool's overlay, a dialog or any other
/// window would arrive here as strokes. The gate keeps what the pen does over another window out. A press that starts over this window stays
/// ours until it lifts (a stroke runs on past the edge, as it does with the mouse); a press that starts elsewhere is never ours.
#[derive(Default)]
pub(super) struct Gate {
    /// This window's top level (the frame the window manager put it in), once looked up.
    top: u32,
    /// Whether the pen was over this window when last asked (unknown counts as over).
    over: Option<bool>,
    /// The press now held started over this window.
    engaged: bool,
    pressed: bool,
}

impl Gate {
    /// Takes one report: whether any button is held, and (only asked when it matters) whether the pen is over this window now. Says whether the
    /// report is this window's. `fresh` is true for the one report of a burst that asks where the pen is.
    pub(super) fn admit(&mut self, pressed: bool, fresh: bool, over_now: impl FnOnce(&mut u32) -> Option<bool>) -> bool {
        if pressed && !self.pressed {
            // A new press: where it starts decides whose it is.
            self.over = over_now(&mut self.top);
            self.engaged = self.over.unwrap_or(true);
        } else if !pressed && fresh {
            self.over = over_now(&mut self.top);
        }
        self.pressed = pressed;
        if !pressed {
            self.engaged = false;
        }
        if pressed { self.engaged } else { self.over.unwrap_or(true) }
    }
}

/// Is the pointer over this window? Looks at which top level window of the screen is under it, and compares with the one this window is in.
fn over_us(conn: &impl Connection, root: u32, win: &WindowInfo, master: u16, top: &mut u32) -> Option<bool> {
    let ours = win.window.load(Ordering::Relaxed);
    if ours == 0 {
        return None;
    }
    let under = conn.xinput_xi_query_pointer(root, master).ok()?.reply().ok()?.child;
    if *top == 0 || under != *top {
        // The window manager may have wrapped this window in a frame since the last look.
        let mut w = ours;
        for _ in 0..16 {
            let tree = conn.query_tree(w).ok()?.reply().ok()?;
            if tree.parent == root || tree.parent == 0 {
                break;
            }
            w = tree.parent;
        }
        *top = w;
    }
    Some(under == *top)
}

/// Marks a report as the pen being away (over another window) when the gate says so: no buttons, no contact, no position.
fn admit(conn: &impl Connection, root: u32, win: &WindowInfo, gate: &mut Gate, master: u16, s: &mut RawPen, fresh: bool) {
    let pressed = s.touching || s.buttons & !bits::ERASER != 0;
    if !gate.admit(pressed, fresh, |top| over_us(conn, root, win, master, top)) {
        s.in_range = false;
        s.buttons = 0;
        s.touching = false;
        s.pressure = 0.0;
        s.pos = None;
    }
}

impl PenDev {
    fn is_eraser(&self) -> bool {
        self.name.to_lowercase().contains("eraser")
    }

    /// Folds one raw event's changed valuators in, and gives the sample it makes. `mask` is a bitset of valuator numbers; `values`
    /// come in the same order. `tip` is the tip button's change when the event was one.
    pub fn sample(&mut self, mask: &[u32], values: &[f64], tip: Option<bool>) -> RawPen {
        let mut it = values.iter();
        for (word_i, word) in mask.iter().enumerate() {
            for bit in 0..32 {
                if word & (1 << bit) != 0
                    && let Some(v) = it.next()
                {
                    self.values.insert((word_i * 32 + bit) as u16, *v);
                }
            }
        }
        match tip {
            // Some drivers leave the last pressure in place after lift-off.
            Some(false) => {
                self.values.insert(self.pressure.number, self.pressure.min);
                self.tip = false;
            }
            Some(true) => self.tip = true,
            None => {}
        }
        let get = |axis: &Axis| self.values.get(&axis.number).map(|v| axis.unit(*v));
        let pressure = get(&self.pressure).unwrap_or(0.0);
        // Pressure can arrive a moment before the tip-down button, so it counts as contact too.
        let touching = self.tip || (tip.is_none() && pressure > 0.0);
        let tilt = if self.tilt[0].is_some() || self.tilt[1].is_some() { Some(self.tilt.map(|a| a.and_then(|a| get(&a)).map_or(0.0, |u| (u * 2.0 - 1.0) * 90.0))) } else { None };
        let eraser = self.is_eraser();
        RawPen {
            pressure: match self.stand_in_pressure {
                Some(p) => {
                    if !touching {
                        self.ramp_at = 0;
                        0.0
                    } else {
                        let at = self.ramp_at;
                        self.ramp_at += 1;
                        self.stand_in_ramp.get(at).copied().unwrap_or(p)
                    }
                }
                None => pressure,
            },
            tilt,
            twist: self.twist.and_then(|a| get(&a)).map(|u| u * 360.0),
            buttons: (if touching { bits::TIP } else { 0 }) | self.barrels | (if eraser { bits::ERASER } else { 0 }),
            touching,
            eraser,
            in_range: true,
            device: Some(self.id as i64),
            source: Source::X11,
            ..Default::default()
        }
    }

    /// A barrel button went down or came up on this pen.
    pub fn barrel(&mut self, n: u8, pressed: bool) {
        let bit = sample::barrel_bit(n);
        if pressed {
            self.barrels |= bit;
        } else {
            self.barrels &= !bit;
        }
    }
}

fn fp(v: Fp3232) -> f64 {
    v.integral as f64 + v.frac as f64 / 4_294_967_296.0
}

struct Atoms {
    pressure: Atom,
    tilt_x: Atom,
    tilt_y: Atom,
    twist: Atom,
    rel_x: Atom,
}

/// Starts the listener thread. Never fails: if X11 or XInput2 is missing, the status says so.
pub fn start(queue: Queue, status: SharedStatus, buttons: sample::Buttons, win: Arc<WindowInfo>, ctx: egui::Context) {
    let s = status.clone();
    let spawned = std::thread::Builder::new().name("pen-xi2".into()).spawn(move || {
        if let Err(e) = run(&queue, &status, &buttons, &win, &ctx) {
            log::warn!("pen input stopped: {e:#}");
            status.update(|s| s.problem = Some(format!("{e:#}")));
        }
    });
    if let Err(e) = spawned {
        s.update(|s| s.problem = Some(format!("could not start the pen thread: {e}")));
    }
}

fn run(queue: &Queue, status: &SharedStatus, buttons: &sample::Buttons, win: &WindowInfo, ctx: &egui::Context) -> anyhow::Result<()> {
    if std::env::var_os("DISPLAY").is_none() {
        anyhow::bail!("no X11 display, so no pen pressure from X11");
    }
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let ver = conn.xinput_xi_query_version(2, 2)?.reply()?;
    if (ver.major_version, ver.minor_version) < (2, 1) {
        anyhow::bail!("the X server has XInput {}.{}; raw events need 2.1", ver.major_version, ver.minor_version);
    }

    let intern = |name: &str| -> anyhow::Result<Atom> { Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom) };
    let atoms = Atoms { pressure: intern("Abs Pressure")?, tilt_x: intern("Abs Tilt X")?, tilt_y: intern("Abs Tilt Y")?, twist: intern("Abs Rotary Z")?, rel_x: intern("Rel X")? };

    let mask = XIEventMask::RAW_MOTION | XIEventMask::RAW_BUTTON_PRESS | XIEventMask::RAW_BUTTON_RELEASE | XIEventMask::HIERARCHY;
    conn.xinput_xi_select_events(root, &[xinput::EventMask { deviceid: 0, mask: vec![mask] }])?.check()?;

    let mut devices = scan(&conn, &atoms)?;
    publish_devices(status, &devices);
    // Smallest gap seen between the server's clock and ours: what the gap would be with no delay at all.
    let mut offset = f64::INFINITY;

    loop {
        // Everything the server has sent so far, read in one go: when the thread is behind (a burst, a busy machine) the position the
        // server gives is where the pointer is *now*, which is right for the last of them only. The earlier ones are left without
        // a position and the frame lays them along the window's own pointer path (`pair.rs`).
        let mut batch = vec![(conn.wait_for_event()?, clock())];
        while let Some(e) = conn.poll_for_event()? {
            batch.push((e, clock()));
        }
        let mut changed = false;
        // The server sends each report twice (see `own` below), so the last event is usually the copy that is skipped: the position is asked
        // of the last report that is read.
        let last = batch.iter().rposition(|(e, _)| is_own(e)).unwrap_or(0);
        for (i, (event, got)) in batch.into_iter().enumerate() {
            let ask = i == last;
            let got = got;
            let lag_of = |time_ms: u32, offset: &mut f64| {
                let gap = got - time_ms as f64 / 1000.0;
                *offset = offset.min(gap);
                (gap - *offset).max(0.0)
            };
            // The server sends a raw event twice, once for the tablet itself and once for the master pointer it moves (the same
            // `sourceid`, a different `deviceid`). Only the tablet's own is read, or every sample would be in the queue twice.
            if !is_own(&event) {
                continue;
            }
            devices.note_use(&event, status, got);
            changed |= match event {
                Event::XinputRawMotion(e) => {
                    let lag = lag_of(e.time, &mut offset);
                    on_raw(&conn, root, queue, status, win, &mut devices, e.sourceid, &e.valuator_mask, &e.axisvalues, None, e.time, got, lag, ask)
                }
                Event::XinputRawButtonPress(e) if e.detail == 1 && !devices.pads.contains(&e.sourceid) => {
                    let lag = lag_of(e.time, &mut offset);
                    on_raw(&conn, root, queue, status, win, &mut devices, e.sourceid, &e.valuator_mask, &e.axisvalues, Some(true), e.time, got, lag, ask)
                }
                Event::XinputRawButtonRelease(e) if e.detail == 1 && !devices.pads.contains(&e.sourceid) => {
                    let lag = lag_of(e.time, &mut offset);
                    on_raw(&conn, root, queue, status, win, &mut devices, e.sourceid, &e.valuator_mask, &e.axisvalues, Some(false), e.time, got, lag, ask)
                }
                // The barrel's buttons come from the pen's own device, the tablet's keys from its pad.
                Event::XinputRawButtonPress(e) => other_button(&conn, root, queue, win, &mut devices, buttons, e.sourceid, e.detail, true, e.time, got, ask),
                Event::XinputRawButtonRelease(e) => other_button(&conn, root, queue, win, &mut devices, buttons, e.sourceid, e.detail, false, e.time, got, ask),
                Event::XinputHierarchy(_) => {
                    devices = scan(&conn, &atoms)?;
                    publish_devices(status, &devices);
                    true
                }
                _ => false,
            };
        }
        if changed {
            ctx.request_repaint();
        }
    }
}

/// Whether a raw event is the tablet's own report and not the copy the server sends for the master pointer it moves.
fn is_own(event: &Event) -> bool {
    match event {
        Event::XinputRawMotion(e) => e.deviceid == e.sourceid,
        Event::XinputRawButtonPress(e) | Event::XinputRawButtonRelease(e) => e.deviceid == e.sourceid,
        _ => true,
    }
}

/// Asks the server where a master pointer is in the window, in points. `None` while the window is unknown or the question fails.
fn where_is(conn: &impl Connection, win: &WindowInfo, master: u16) -> Option<[f32; 2]> {
    let window = win.window.load(Ordering::Relaxed);
    if window == 0 {
        return None;
    }
    let r = conn.xinput_xi_query_pointer(window, master).ok()?.reply().ok()?;
    let ppp = win.ppp();
    Some([r.win_x as f32 / 65536.0 / ppp, r.win_y as f32 / 65536.0 / ppp])
}

/// A button other than the tip: one on the pen's barrel or on the tablet's pad. True when it was one of those.
#[allow(clippy::too_many_arguments)]
fn other_button(conn: &impl Connection, root: u32, queue: &Queue, win: &WindowInfo, devices: &mut Devices, buttons: &sample::Buttons, source: u16, detail: u32, pressed: bool, time_ms: u32, got: f64, ask: bool) -> bool {
    if devices.pads.contains(&source) {
        return sample::express_from_x11(detail).is_some_and(|b| {
            buttons.set(b, pressed);
            true
        });
    }
    let Some(b) = sample::barrel_from_x11(detail) else { return false };
    let Some(pen) = devices.pens.get_mut(&source) else { return false };
    buttons.set(b, pressed);
    if let PenButton::Barrel(n) = b {
        pen.barrel(n, pressed);
    }
    // A barrel button is a change of the pen's state: a sample says so, with the position it happened at.
    let mut s = pen.sample(&[], &[], None);
    s.t = time_ms as f64 / 1000.0;
    s.arrived = got;
    admit(conn, root, win, &mut devices.gate, pen.master, &mut s, ask);
    s.pos = if ask && s.in_range { where_is(conn, win, pen.master) } else { None };
    queue.push(s);
    true
}

fn scan(conn: &impl Connection, atoms: &Atoms) -> anyhow::Result<Devices> {
    let reply = conn.xinput_xi_query_device(0u16)?.reply()?;
    let mut out = Devices::default();
    for info in reply.infos {
        if info.type_ != DeviceType::SLAVE_POINTER || !info.enabled {
            continue;
        }
        let mut pressure = None;
        let mut tilt = [None, None];
        let mut twist = None;
        let mut relative = false;
        for class in &info.classes {
            if let DeviceClassData::Valuator(v) = &class.data {
                let axis = Axis { number: v.number, min: fp(v.min), max: fp(v.max) };
                match v.label {
                    l if l == atoms.pressure => pressure = Some(axis),
                    l if l == atoms.tilt_x => tilt[0] = Some(axis),
                    l if l == atoms.tilt_y => tilt[1] = Some(axis),
                    l if l == atoms.twist => twist = Some(axis),
                    l if l == atoms.rel_x => relative = true,
                    _ => {}
                }
            }
        }
        let name = String::from_utf8_lossy(&info.name).into_owned();
        let stand_in = std::env::var(TEST_DEVICE).ok().filter(|w| !w.is_empty() && name.contains(w.as_str())).is_some();
        if pressure.is_none() && stand_in {
            log::info!("pen: {name} (id {}) stands in for a pen", info.deviceid);
            let axis = Axis { number: 60000, min: 0.0, max: 1.0 };
            out.pens.insert(info.deviceid, PenDev { id: info.deviceid, name, master: info.attachment, pressure: axis, tilt: [None, None], twist: None, values: HashMap::new(), tip: false, barrels: 0, stand_in_pressure: Some(0.5), stand_in_ramp: test_ramp(), ramp_at: 0 });
        } else if let Some(pressure) = pressure {
            log::info!("pen: {name} (id {}), {} pressure levels, tilt {}, twist {}", info.deviceid, (pressure.max - pressure.min) as u32 + 1, if tilt[0].is_some() { "yes" } else { "no" }, if twist.is_some() { "yes" } else { "no" });
            out.pens.insert(info.deviceid, PenDev { id: info.deviceid, name, master: info.attachment, pressure, tilt, twist, values: HashMap::new(), tip: false, barrels: 0, stand_in_pressure: None, stand_in_ramp: Vec::new(), ramp_at: 0 });
        } else if relative && !made_up_mouse(&name) {
            out.mice.push(info.deviceid);
        } else if name.to_lowercase().contains("pad") {
            out.pads.insert(info.deviceid);
        }
    }
    Ok(out)
}

fn publish_devices(status: &SharedStatus, devices: &Devices) {
    status.update(|s| {
        // Keep the current pen if it is still there; otherwise name any pen we have.
        let still_there = s.device.as_ref().is_some_and(|n| devices.pens.values().any(|p| &p.name == n));
        if !still_there {
            match devices.pens.values().next() {
                Some(p) => {
                    s.device = Some(p.name.clone());
                    s.levels = (p.pressure.max - p.pressure.min) as u32 + 1;
                }
                None => {
                    s.device = None;
                    s.levels = 0;
                    s.active = false;
                }
            }
        }
        s.via = Some("X11 raw events");
        s.problem = if devices.pens.is_empty() { Some("no pen tablet found".into()) } else { None };
    });
}

/// Returns true when anything the UI shows changed.
#[allow(clippy::too_many_arguments)]
fn on_raw(conn: &impl Connection, root: u32, queue: &Queue, status: &SharedStatus, win: &WindowInfo, devices: &mut Devices, source: u16, mask: &[u32], values: &[Fp3232], tip: Option<bool>, time_ms: u32, got: f64, lag: f64, ask: bool) -> bool {
    let Some(pen) = devices.pens.get_mut(&source) else {
        // A mouse moved: pressure no longer applies to the pointer.
        if devices.mice.contains(&source) {
            let mut changed = false;
            status.update(|s| {
                if s.active {
                    s.active = false;
                    changed = true;
                }
            });
            return changed;
        }
        return false;
    };
    let values: Vec<f64> = values.iter().map(|v| fp(*v)).collect();
    let mut s = pen.sample(mask, &values, tip);
    s.t = time_ms as f64 / 1000.0;
    s.arrived = got;
    s.lag = lag;
    admit(conn, root, win, &mut devices.gate, pen.master, &mut s, ask);
    s.pos = if ask && s.in_range { where_is(conn, win, pen.master) } else { None };
    let (name, levels) = (pen.name.clone(), (pen.pressure.max - pen.pressure.min) as u32 + 1);
    status.update(|st| {
        if st.device.as_deref() != Some(name.as_str()) {
            st.device = Some(name);
            st.levels = levels;
        }
        st.active = true;
    });
    queue.push(s);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn must_not_ask(_: &mut u32) -> Option<bool> {
        panic!("a held press is not asked about again");
    }

    #[test]
    fn a_press_that_starts_over_another_window_is_never_this_windows() {
        let mut g = Gate::default();
        // The pen hovers over the screenshot tool's overlay, presses, drags and lifts: none of it is ours.
        assert!(!g.admit(false, true, |_| Some(false)));
        assert!(!g.admit(true, true, |_| Some(false)));
        assert!(!g.admit(true, true, must_not_ask));
        assert!(!g.admit(true, false, must_not_ask));
        assert!(!g.admit(false, true, |_| Some(false)));
        // Back over this window, the pen is ours again.
        assert!(g.admit(false, true, |_| Some(true)));
        assert!(g.admit(true, true, |_| Some(true)));
    }

    #[test]
    fn a_stroke_that_starts_here_runs_on_past_the_window_edge() {
        let mut g = Gate::default();
        assert!(g.admit(true, true, |_| Some(true)));
        // The pen is over another window now, but the press began here, so the stroke is still this window's until it lifts.
        assert!(g.admit(true, true, must_not_ask));
        assert!(g.admit(true, false, must_not_ask));
        // Lifted over the other window: that report says the pen is away, which ends the stroke where it last was.
        assert!(!g.admit(false, true, |_| Some(false)));
    }

    #[test]
    fn when_nobody_can_say_where_the_pen_is_it_counts_as_here() {
        let mut g = Gate::default();
        assert!(g.admit(true, true, |_| None));
        assert!(g.admit(false, true, |_| None));
    }

    fn pen() -> PenDev {
        PenDev {
            id: 11,
            name: "Huion Tablet Pen".into(),
            master: 2,
            pressure: Axis { number: 2, min: 0.0, max: 8191.0 },
            tilt: [Some(Axis { number: 3, min: -64.0, max: 63.0 }), Some(Axis { number: 4, min: -64.0, max: 63.0 })],
            twist: None,
            values: HashMap::new(),
            tip: false,
            barrels: 0,
            stand_in_pressure: None,
            stand_in_ramp: Vec::new(),
            ramp_at: 0,
        }
    }

    /// The mask for valuators 2, 3 and 4 (pressure, tilt x, tilt y).
    const MASK: [u32; 1] = [0b11100];

    #[test]
    fn fixed_point() {
        assert_eq!(fp(Fp3232 { integral: 3, frac: 1 << 31 }), 3.5);
        assert_eq!(fp(Fp3232 { integral: -64, frac: 0 }), -64.0);
    }

    #[test]
    fn pressure_and_tilt_are_read_from_the_valuators_the_mask_names() {
        let mut p = pen();
        let s = p.sample(&MASK, &[4095.5, 0.0, 63.0], None);
        assert!((s.pressure - 0.5).abs() < 1e-3, "{}", s.pressure);
        // Tilt x: the axis runs -64..63, so 0 is just above the middle; tilt y at the top of its range is fully over.
        let t = s.tilt.unwrap();
        assert!((t[0] - 0.7).abs() < 1.0, "{t:?}");
        assert!((t[1] - 90.0).abs() < 1e-4);
        // Pressure with no tip button counts as contact (the pressure can arrive before the button).
        assert!(s.touching);
        assert_eq!(s.buttons & bits::TIP, bits::TIP);
        assert_eq!(s.device, Some(11));
        assert_eq!(s.source, Source::X11);
    }

    #[test]
    fn a_raw_event_only_carries_what_changed_and_the_rest_stays() {
        let mut p = pen();
        p.sample(&MASK, &[8191.0, 63.0, -64.0], Some(true));
        // Only pressure changed: tilt is what it was.
        let s = p.sample(&[0b100], &[1000.0], None);
        let t = s.tilt.unwrap();
        assert!((t[0] - 90.0).abs() < 1e-4 && (t[1] + 90.0).abs() < 1e-4, "{t:?}");
        assert!((s.pressure - 1000.0 / 8191.0).abs() < 1e-5);
    }

    #[test]
    fn the_tip_going_up_zeroes_the_pressure_a_driver_leaves_behind() {
        let mut p = pen();
        p.sample(&MASK, &[5000.0, 0.0, 0.0], Some(true));
        let up = p.sample(&[], &[], Some(false));
        assert!(!up.touching);
        assert_eq!(up.pressure, 0.0);
        assert_eq!(up.buttons & bits::TIP, 0);
        // And the hover that follows has no pressure either.
        let hover = p.sample(&[0b1000], &[10.0], None);
        assert!(!hover.touching && hover.pressure == 0.0);
    }

    #[test]
    fn a_press_with_no_pressure_yet_is_touching_all_the_same() {
        let mut p = pen();
        let s = p.sample(&MASK, &[0.0, 0.0, 0.0], Some(true));
        assert!(s.touching);
        assert_eq!(s.pressure, 0.0);
    }

    #[test]
    fn barrel_buttons_ride_along_with_the_sample() {
        let mut p = pen();
        p.barrel(1, true);
        let s = p.sample(&[], &[], None);
        assert_eq!(s.buttons, bits::BARREL1);
        p.barrel(2, true);
        p.sample(&MASK, &[100.0, 0.0, 0.0], Some(true));
        let s = p.sample(&[], &[], None);
        assert_eq!(s.buttons, bits::TIP | bits::BARREL1 | bits::BARREL2);
        p.barrel(1, false);
        assert_eq!(p.sample(&[], &[], None).buttons, bits::TIP | bits::BARREL2);
    }

    #[test]
    fn the_eraser_end_is_the_device_called_eraser() {
        let mut p = pen();
        p.name = "Wacom Intuos Pro M Pen eraser".into();
        let s = p.sample(&MASK, &[100.0, 0.0, 0.0], Some(true));
        assert!(s.eraser);
        assert_eq!(s.buttons & bits::ERASER, bits::ERASER);
    }

    #[test]
    fn a_pen_with_no_tilt_axes_says_so() {
        let mut p = pen();
        p.tilt = [None, None];
        assert!(p.sample(&[0b100], &[100.0], None).tilt.is_none());
    }

    /// Against a real X server (the hidden Xvfb the harnesses run in; skipped where there is no display): the pointer's place in
    /// a window comes back in points, with the scale applied.
    #[test]
    fn the_server_says_where_the_pointer_is_in_the_window() {
        use x11rb::protocol::xproto::{CreateWindowAux, WindowClass};
        use x11rb::wrapper::ConnectionExt as _;
        let Ok((conn, screen)) = x11rb::connect(None) else { return };
        let Ok(v) = conn.xinput_xi_query_version(2, 2).and_then(|c| Ok(c.reply())) else { return };
        if v.is_err() {
            return;
        }
        let root = conn.setup().roots[screen].root;
        let win = conn.generate_id().unwrap();
        conn.create_window(0, win, root, 50, 60, 300, 200, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new()).unwrap();
        conn.map_window(win).unwrap();
        conn.warp_pointer(x11rb::NONE, win, 0, 0, 0, 0, 30, 40).unwrap();
        conn.sync().unwrap();
        let info = WindowInfo::default();
        info.window.store(win, Ordering::Relaxed);
        // No scale told yet: a pixel is a point.
        let p = where_is(&conn, &info, 2).unwrap();
        assert!((p[0] - 30.0).abs() < 0.01 && (p[1] - 40.0).abs() < 0.01, "{p:?}");
        // On a screen that has two pixels to the point, the same place is half as far.
        info.set_ppp(2.0);
        let p = where_is(&conn, &info, 2).unwrap();
        assert!((p[0] - 15.0).abs() < 0.01 && (p[1] - 20.0).abs() < 0.01, "{p:?}");
        // Until the window is known there is no position, and the frame uses egui's.
        info.window.store(0, Ordering::Relaxed);
        assert!(where_is(&conn, &info, 2).is_none());
        conn.destroy_window(win).unwrap();
        conn.sync().unwrap();
    }

    #[test]
    fn a_pen_with_a_rotary_axis_reports_its_twist() {
        let mut p = pen();
        p.twist = Some(Axis { number: 5, min: 0.0, max: 1.0 });
        let s = p.sample(&[0b100000], &[0.25], None);
        assert!((s.twist.unwrap() - 90.0).abs() < 1e-4);
    }
}
