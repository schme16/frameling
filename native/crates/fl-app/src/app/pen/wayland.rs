//! Pen input on Wayland, from the compositor's tablet protocol through `octotablet`. From Barro's `pen.rs`.
//!
//! There is no X11 to ask on Wayland, so the protocol is read on the window's own thread, once a frame (`pump`). Unlike X11 it
//! says where the pen is (in points from the window's corner) and the twist, and stamps each frame of reports with the
//! compositor's time. Every pose, down and up is a sample of its own, so a stroke gets each one's pressure.

use super::sample::{self, Buttons, PenButton, Queue, RawPen, SharedStatus, Source, bits};
use octotablet::events::{Event, FrameTimestamp, PadEvent, ToolEvent};

pub struct Wayland {
    manager: octotablet::Manager,
    /// What the pen is doing now: each pose changes some of it, and every sample is a copy.
    state: RawPen,
    barrels: u32,
}

impl Wayland {
    /// Starts listening on the window. `None` when the compositor has no tablet protocol (or this is not Wayland).
    pub fn attach(window: &(impl raw_window_handle::HasDisplayHandle + raw_window_handle::HasWindowHandle), status: &SharedStatus) -> Option<Wayland> {
        let display = window.display_handle().ok()?;
        if !matches!(display.as_raw(), raw_window_handle::RawDisplayHandle::Wayland(_)) {
            return None;
        }
        // Safety: the window lives as long as the app, and so as long as this listener.
        match unsafe { octotablet::Builder::new().build_raw(window) } {
            Ok(manager) => {
                log::info!("pen input: Wayland tablet protocol");
                status.update(|s| {
                    s.problem = None;
                    s.via = Some("the Wayland tablet protocol");
                });
                Some(Wayland { manager, state: RawPen { source: Source::Wayland, ..Default::default() }, barrels: 0 })
            }
            Err(e) => {
                log::warn!("pen input on Wayland: {e}");
                status.update(|s| s.problem = Some(format!("Wayland has no tablet protocol here: {e}")));
                None
            }
        }
    }

    /// Reads what the protocol sent since last frame into the queue. Call once a frame.
    pub fn pump(&mut self, queue: &Queue, status: &SharedStatus, buttons: &Buttons) {
        let got = sample::clock();
        let Wayland { manager, state, barrels } = self;
        let Ok(events) = manager.pump() else { return };
        // The samples of the frame being read, which take the compositor's time for it when its closing event arrives (all the
        // poses in a frame happened together).
        let mut batch: Vec<RawPen> = Vec::new();
        for e in events {
            if let Event::Pad { event: PadEvent::Button { button_idx, pressed, .. }, .. } = &e
                && let Some(b) = sample::express_from_index(*button_idx)
            {
                buttons.set(b, *pressed);
                continue;
            }
            let Event::Tool { tool, event } = e else { continue };
            // Every pose, down and up is a sample, so the stroke gets each one's pressure.
            let reading = matches!(event, ToolEvent::Pose(_) | ToolEvent::Down | ToolEvent::Up | ToolEvent::Button { .. });
            match event {
                ToolEvent::In { .. } => {
                    state.in_range = true;
                    state.eraser = tool.tool_type == Some(octotablet::tool::Type::Eraser);
                    let name = tool.name.clone().unwrap_or_else(|| "Pen".to_owned());
                    status.update(|s| {
                        s.active = true;
                        s.device = Some(name);
                        s.levels = s.levels.max(65536);
                    });
                    batch.push(snapshot(state, *barrels));
                }
                ToolEvent::Out => {
                    state.in_range = false;
                    state.touching = false;
                    state.pressure = 0.0;
                    status.update(|s| s.active = false);
                    buttons.release_all();
                    *barrels = 0;
                    batch.push(snapshot(state, *barrels));
                    state.pos = None;
                    continue;
                }
                ToolEvent::Button { button_id, pressed } => {
                    // The button's number is the system's input code (BTN_STYLUS and its neighbours), which prints as plain digits.
                    if let Some(b) = format!("{button_id:?}").trim().parse::<u32>().ok().and_then(sample::barrel_from_evdev) {
                        buttons.set(b, pressed);
                        if let PenButton::Barrel(n) = b {
                            if pressed {
                                *barrels |= sample::barrel_bit(n);
                            } else {
                                *barrels &= !sample::barrel_bit(n);
                            }
                        }
                    }
                }
                ToolEvent::Down => state.touching = true,
                ToolEvent::Up => {
                    state.touching = false;
                    state.pressure = 0.0;
                }
                ToolEvent::Frame(stamp) => {
                    let t = stamp.map(|s| (s - FrameTimestamp::epoch()).as_secs_f64());
                    for mut r in batch.drain(..) {
                        if let Some(t) = t {
                            // Never zero, which means "not stamped yet".
                            r.t = t.max(1e-9);
                        }
                        queue.push(r);
                    }
                }
                ToolEvent::Pose(p) => {
                    state.pos = Some(p.position);
                    if let Some(f) = p.pressure.get() {
                        state.pressure = f.clamp(0.0, 1.0);
                    }
                    if let Some([x, y]) = p.tilt {
                        // Radians from upright, to degrees.
                        state.tilt = Some([x.to_degrees().clamp(-90.0, 90.0), y.to_degrees().clamp(-90.0, 90.0)]);
                    }
                    if let Some(r) = p.roll.get() {
                        state.twist = Some(r.to_degrees().rem_euclid(360.0));
                    }
                }
                _ => {}
            }
            if reading {
                batch.push(snapshot(state, *barrels));
            }
        }
        // A frame the pump cut off in the middle is stamped as it arrives.
        for mut r in batch {
            r.arrived = got;
            queue.push(r);
        }
    }

}

/// The pen as it is now, as a sample.
fn snapshot(state: &RawPen, barrels: u32) -> RawPen {
    let mut s = *state;
    s.arrived = sample::clock();
    s.buttons = (if s.touching { bits::TIP } else { 0 }) | barrels | (if s.eraser { bits::ERASER } else { 0 });
    s
}
