//! A tablet's buttons, keys and dials (`kamvas-buttons-and-dials`). Many tablets (Huion's driver, and Wacom's in some modes) send their
//! controls as things the computer already knows: a key press with modifiers, a scroll, a mouse button. Frameling can't know which
//! in advance, so the Pen and tablet page teaches it: press **Learn** on a row, press the button or turn the dial, and what arrived
//! is kept. Each learned control is given an action from a short list. A tablet's own pad buttons (the ones X11 reports apart from
//! the pen) are found the same way.
//!
//! Everything here is plain data over egui's events, so it is the same on Linux, Windows and macOS (winit gives each their keys,
//! scrolls and mouse buttons) and is tested with made-up events. The live part is [`Tablet::intercept`], which the window calls on
//! each frame's raw events before anything else sees them.

pub mod trigger;

use serde_json::{json, Value};
use std::collections::HashSet;
use trigger::{seen_in, Seen, Trigger};

/// The actions a control can be given: plain names, and the command each runs.
pub const ACTIONS: &[(&str, &str)] = &[
    ("edit.undo", "Undo"),
    ("edit.redo", "Redo"),
    ("file.save", "Save"),
    ("tools.brush", "Brush"),
    ("tools.pencil", "Pencil"),
    ("tools.eraser", "Eraser"),
    ("tools.eyedropper", "Eyedropper"),
    ("tools.fill", "Paint bucket"),
    ("tools.select", "Select"),
    ("tools.hand", "Hand (move the page)"),
    ("tools.zoom", "Zoom tool"),
    ("tools.jumble", "Jumble"),
    ("view.toolWheel", "Tool wheel (opens, then tap a place)"),
    ("view.colourWheel", "Colour wheel (opens, then tap a colour)"),
    ("pixel.sizeUp", "Bigger brush"),
    ("pixel.sizeDown", "Smaller brush"),
    ("view.zoomIn", "Zoom in"),
    ("view.zoomOut", "Zoom out"),
    ("view.zoom100", "Zoom to 100%"),
    ("view.turnLeft", "Turn the view left"),
    ("view.turnRight", "Turn the view right"),
    ("view.resetTurn", "Turn the view back"),
    ("view.flip", "Flip the view"),
    ("timeline.play", "Play or pause"),
    ("timeline.nextFrame", "Next frame"),
    ("timeline.prevFrame", "Previous frame"),
    ("timeline.nextKey", "Next drawing"),
    ("timeline.prevKey", "Previous drawing"),
    ("colors.swap", "Swap colours A and B"),
    ("pixel.swapPaintBack", "Swap colours A and B (pixels)"),
    ("edit.copy", "Copy"),
    ("edit.paste", "Paste"),
    ("select.all", "Select all"),
    ("layers.addVector", "New vector layer"),
    ("layers.addPixel", "New pixel layer"),
    ("timers.startPause", "Start or pause the timer"),
    ("timers.split", "Take a split"),
];

/// What a row of the page is for: the control on the tablet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    pub id: String,
    pub label: String,
    pub group: &'static str,
}

/// A control with what it was learned to send, and what it does.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Binding {
    pub control: String,
    pub trigger: Option<Trigger>,
    pub command: Option<String>,
}

/// The rows, in the order the page shows them: the pen's buttons, the tablet's keys, the dials.
pub fn controls(extra_keys: u8) -> Vec<Control> {
    let mut v = Vec::new();
    for n in 1..=3 {
        v.push(Control { id: format!("pen{n}"), label: format!("Pen button {n}"), group: "Pen" });
    }
    for n in 1..=(5 + extra_keys as usize) {
        v.push(Control { id: format!("key{n}"), label: format!("Key {n}"), group: "Keys" });
    }
    for (d, name) in [(1, "Dial 1"), (2, "Dial 2")] {
        v.push(Control { id: format!("dial{d}-up"), label: format!("{name}, one way"), group: "Dials" });
        v.push(Control { id: format!("dial{d}-down"), label: format!("{name}, the other way"), group: "Dials" });
    }
    v
}

/// What the Learn button is waiting for, and what came of the last one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Learn {
    /// The control waiting for a press or a turn.
    pub waiting: Option<String>,
    /// The last thing that arrived, in words, whether or not anyone was waiting: so the page can say what the tablet is sending.
    pub last: Option<String>,
}

/// The map, what is held down, and the learn step.
#[derive(Clone, Debug, Default)]
pub struct Tablet {
    pub bindings: Vec<Binding>,
    /// How many keys beyond five the page shows rows for.
    pub extra_keys: u8,
    /// Also do what a learned key normally does (off: the tablet's key does only what you chose).
    pub also_usual: bool,
    pub learn: Learn,
    /// Triggers pressed and swallowed whose release has not come yet, so the release is swallowed too.
    held: HashSet<Trigger>,
    /// Something changed that should be saved.
    pub dirty: bool,
}

impl Tablet {
    pub fn binding(&self, control: &str) -> Option<&Binding> {
        self.bindings.iter().find(|b| b.control == control)
    }

    fn slot(&mut self, control: &str) -> &mut Binding {
        if let Some(i) = self.bindings.iter().position(|b| b.control == control) {
            return &mut self.bindings[i];
        }
        self.bindings.push(Binding { control: control.to_string(), ..Default::default() });
        self.bindings.last_mut().expect("just added")
    }

    pub fn set_command(&mut self, control: &str, command: Option<String>) {
        self.slot(control).command = command;
        self.dirty = true;
    }

    /// Forgets what a control sent and what it does.
    pub fn clear(&mut self, control: &str) {
        self.bindings.retain(|b| b.control != control);
        if self.learn.waiting.as_deref() == Some(control) {
            self.learn.waiting = None;
        }
        self.dirty = true;
    }

    pub fn start_learning(&mut self, control: &str) {
        self.learn.waiting = Some(control.to_string());
    }

    pub fn stop_learning(&mut self) {
        self.learn.waiting = None;
    }

    pub fn add_key_row(&mut self) {
        self.extra_keys = (self.extra_keys + 1).min(11);
        self.dirty = true;
    }

    /// Takes a trigger for a control. A trigger can only belong to one control, so the one that had it lets it go.
    fn learned(&mut self, control: &str, t: Trigger) {
        for b in self.bindings.iter_mut().filter(|b| b.trigger.as_ref() == Some(&t) && b.control != control) {
            b.trigger = None;
        }
        self.slot(control).trigger = Some(t);
        self.dirty = true;
    }

    /// The commands the tablet's controls run for `seen`, and the events to take away so nothing else reacts to them.
    fn route(&mut self, seen: &[Seen]) -> (Vec<String>, Vec<usize>) {
        let (mut run, mut take) = (Vec::new(), Vec::new());
        for s in seen {
            let bound = self.bindings.iter().find(|b| b.trigger.as_ref() == Some(&s.trigger) && b.command.is_some());
            let Some(b) = bound else {
                // A release of something that was taken goes too, whatever it is bound to now.
                if !s.pressed && self.held.remove(&s.trigger) {
                    take.push(s.index);
                }
                continue;
            };
            let usual = self.also_usual;
            if s.pressed {
                if !s.repeat {
                    run.push(b.command.clone().unwrap_or_default());
                }
                if !usual {
                    take.extend(s.owns.iter().copied());
                    take.push(s.index);
                    if s.trigger.has_release() {
                        self.held.insert(s.trigger.clone());
                    }
                }
            } else if !usual {
                self.held.remove(&s.trigger);
                take.push(s.index);
            }
        }
        (run, take)
    }

    /// One frame's raw events (and the tablet's own pad buttons): returns the commands to run, and takes away what a learned control
    /// made so a key does not also type, a scroll does not also zoom. While a Learn is waiting, the first control that arrives is
    /// learned and everything it sent is taken away.
    pub fn intercept(&mut self, events: &mut Vec<egui::Event>, pad: &[u8]) -> Vec<String> {
        let mut seen = seen_in(events);
        for n in pad {
            seen.push(Seen { trigger: Trigger::Pad(*n), pressed: true, repeat: false, index: usize::MAX, owns: Vec::new() });
        }
        if let Some(s) = seen.iter().find(|s| s.pressed && s.trigger.learnable()) {
            self.learn.last = Some(s.trigger.words());
        }
        if let Some(control) = self.learn.waiting.clone() {
            if let Some(first) = seen.iter().find(|s| s.pressed && s.trigger.learnable()).cloned() {
                self.learned(&control, first.trigger.clone());
                self.learn.waiting = None;
                // What it sent, and its release, are for Frameling alone this time.
                let mut gone: Vec<usize> = Vec::new();
                for s in seen.iter().filter(|s| s.trigger == first.trigger) {
                    gone.extend(s.owns.iter().copied());
                    gone.push(s.index);
                    if s.pressed && first.trigger.has_release() {
                        self.held.insert(first.trigger.clone());
                    }
                }
                remove_indices(events, gone);
            }
            // Nothing else gets through while waiting: the button that normally undoes won't undo.
            let all: Vec<usize> = seen.iter().filter(|s| s.trigger.learnable()).flat_map(|s| s.owns.iter().copied().chain([s.index])).collect();
            remove_indices(events, all);
            return Vec::new();
        }
        if self.bindings.is_empty() && self.held.is_empty() {
            return Vec::new();
        }
        let (run, take) = self.route(&seen);
        remove_indices(events, take);
        run
    }

    pub fn to_json(&self) -> Value {
        json!({
            "alsoUsual": self.also_usual,
            "extraKeys": self.extra_keys,
            "controls": self.bindings.iter().filter(|b| b.trigger.is_some() || b.command.is_some()).map(|b| json!({"control": b.control, "sends": b.trigger.as_ref().map(Trigger::to_text), "does": b.command})).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(v: &Value) -> Tablet {
        let mut t = Tablet { also_usual: v.get("alsoUsual").and_then(Value::as_bool).unwrap_or(false), extra_keys: v.get("extraKeys").and_then(Value::as_u64).unwrap_or(0).min(11) as u8, ..Default::default() };
        for c in v.get("controls").and_then(Value::as_array).into_iter().flatten() {
            let Some(control) = c.get("control").and_then(Value::as_str) else { continue };
            let trigger = c.get("sends").and_then(Value::as_str).and_then(Trigger::from_text);
            // An action that is not on the list any more (a command taken away) is dropped; the learned trigger stays.
            let command = c.get("does").and_then(Value::as_str).filter(|d| ACTIONS.iter().any(|(id, _)| id == d)).map(String::from);
            if trigger.is_some() || command.is_some() {
                t.bindings.push(Binding { control: control.to_string(), trigger, command });
            }
        }
        t
    }
}

fn remove_indices(events: &mut Vec<egui::Event>, mut at: Vec<usize>) {
    at.sort_unstable();
    at.dedup();
    let mut n = 0;
    events.retain(|_| {
        let keep = at.binary_search(&n).is_err();
        n += 1;
        keep
    });
}

pub fn path() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("tablet.json"))
}

pub fn load() -> Tablet {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| Tablet::from_json(&v)).unwrap_or_default()
}

pub fn save(t: &Tablet) {
    if let Some(p) = path() {
        crate::app::shell::prefs::write_atomic(&p, &serde_json::to_vec_pretty(&t.to_json()).unwrap_or_default());
    }
}

#[cfg(test)]
mod tests;
