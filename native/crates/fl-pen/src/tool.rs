//! Which end of the pen is on the page, when the system does not say. From `src/tablet/tool.ts`.
//!
//! Windows, macOS and Wayland mark the eraser end with the eraser bit (buttons 32, button 5). Under X11 with libinput the eraser
//! end arrives as a plain pen touch, but it is a separate device to the system. So the first device a pen touches with is the
//! tip, and a touch from another device while no eraser bit has ever come is taken to be the eraser end.

use crate::buttons::PointerType;

#[derive(Clone, Copy, Debug)]
pub struct ToolLike {
    pub pointer_type: PointerType,
    /// A number per physical device, 0 or none when the system does not say.
    pub device_id: Option<i64>,
    pub button: i32,
    pub buttons: u32,
}

#[derive(Clone, Debug)]
pub struct ToolGuess {
    pub enabled: bool,
    /// The device the tip of the pen is on: the first one that touched down.
    pub tip: Option<i64>,
    /// Devices seen touching, in order.
    pub devices: Vec<i64>,
    /// The real eraser bit has come at least once, so nothing needs guessing.
    pub bit_seen: bool,
}

impl ToolGuess {
    pub fn new(enabled: bool) -> ToolGuess {
        ToolGuess { enabled, tip: None, devices: Vec::new(), bit_seen: false }
    }

    /// Learns from one pen event. Call it for every pen event, before asking `is_eraser`.
    pub fn observe(&mut self, e: &ToolLike) {
        if e.pointer_type != PointerType::Pen {
            return;
        }
        if e.button == 5 || (e.buttons & 32) != 0 {
            self.bit_seen = true;
            return;
        }
        let id = e.device_id.unwrap_or(0);
        if id <= 0 || (e.buttons & 1) == 0 {
            return;
        }
        if !self.devices.contains(&id) {
            self.devices.push(id);
        }
        if self.tip.is_none() {
            self.tip = Some(id);
        }
    }

    /// True when this event comes from the eraser end, worked out from the device.
    pub fn is_eraser(&self, e: &ToolLike) -> bool {
        if !self.enabled || self.bit_seen || e.pointer_type != PointerType::Pen {
            return false;
        }
        let id = e.device_id.unwrap_or(0);
        id > 0 && self.tip.is_some_and(|t| id != t)
    }

    /// Forgets what was learned (a new pen, or the tablet was unplugged and plugged back in).
    pub fn reset(&mut self) {
        self.tip = None;
        self.devices.clear();
        self.bit_seen = false;
    }
}
