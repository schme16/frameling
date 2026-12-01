//! Events a version 2 plugin can hear about: a short summary of what happened, never the drawing itself (a plugin that wants more asks for
//! it with `document.get()`, which needs its own permission). Delivery is rate-limited here (`src/plugins/events.ts`).

use std::collections::HashMap;

use serde_json::{json, Value};

pub const EVENT_NAMES: [&str; 5] = ["document.changed", "selection.changed", "frame.changed", "export.started", "export.finished"];

/// The fewest milliseconds between two of the same event. Changes in between are folded into one, sent at the end.
pub fn event_gap(name: &str) -> f64 {
    match name {
        "document.changed" => 300.0,
        "selection.changed" => 100.0,
        "frame.changed" => 80.0,
        _ => 0.0,
    }
}

/// Most events of all kinds sent to one plugin in a second. More are dropped.
pub const MAX_EVENTS_PER_SECOND: u32 = 40;
/// Events sent that the plugin has not finished with. Past this it is stuck, and gets no more.
pub const MAX_UNANSWERED: u32 = 200;

/// Counts, no content: `{ label, frame, length, layers, drawings, shapes }`.
pub fn summarize(doc: &Value, frame: f64, label: Option<&str>) -> Value {
    let mut shapes = 0usize;
    let mut drawings = 0usize;
    if let Some(ds) = doc.get("drawings").and_then(Value::as_object) {
        for d in ds.values() {
            drawings += 1;
            if d.get("kind").and_then(Value::as_str) == Some("vector") {
                shapes += d.get("shapes").and_then(Value::as_array).map_or(0, Vec::len);
            }
        }
    }
    json!({
        "label": label.unwrap_or(""), "frame": frame, "length": doc.get("length").cloned().unwrap_or(Value::Null),
        "layers": doc.get("layers").and_then(Value::as_array).map_or(0, Vec::len), "drawings": drawings, "shapes": shapes,
    })
}

/// Sends events on, at most one per gap for each kind (the latest wins), and never more than a budget a second. The clock is passed in;
/// `tick` delivers what was held back when its gap is over.
pub struct EventGate<T = Value> {
    last: HashMap<String, f64>,
    held: HashMap<String, T>,
    due: HashMap<String, f64>,
    window_start: f64,
    sent: u32,
    pub dropped: u32,
}

impl<T> Default for EventGate<T> {
    fn default() -> Self {
        EventGate { last: HashMap::new(), held: HashMap::new(), due: HashMap::new(), window_start: 0.0, sent: 0, dropped: 0 }
    }
}

impl<T> EventGate<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Offers an event. Returns the payload to send now, if it may go.
    pub fn offer(&mut self, name: &str, payload: T, now: f64) -> Option<(String, T)> {
        let gap = event_gap(name);
        let since = now - self.last.get(name).copied().unwrap_or(f64::NEG_INFINITY);
        if gap > 0.0 && since < gap {
            // Too soon: keep only the newest and send it when the gap is over.
            self.held.insert(name.to_string(), payload);
            self.due.entry(name.to_string()).or_insert(now + (gap - since));
            return None;
        }
        self.held.remove(name);
        if now - self.window_start >= 1000.0 {
            self.window_start = now;
            self.sent = 0;
        }
        if self.sent >= MAX_EVENTS_PER_SECOND {
            self.dropped += 1;
            return None;
        }
        self.sent += 1;
        self.last.insert(name.to_string(), now);
        Some((name.to_string(), payload))
    }

    /// Events whose held gap is over, ready to send.
    pub fn tick(&mut self, now: f64) -> Vec<(String, T)> {
        let ready: Vec<String> = self.due.iter().filter(|(_, at)| **at <= now).map(|(k, _)| k.clone()).collect();
        let mut out = Vec::new();
        for name in ready {
            self.due.remove(&name);
            if let Some(p) = self.held.remove(&name) {
                if let Some(x) = self.offer(&name, p, now) {
                    out.push(x);
                }
            }
        }
        out
    }

    /// When the next held event is due (so the caller knows when to look again).
    pub fn next_due(&self) -> Option<f64> {
        self.due.values().copied().reduce(f64::min)
    }

    pub fn stop(&mut self) {
        self.held.clear();
        self.due.clear();
    }
}
