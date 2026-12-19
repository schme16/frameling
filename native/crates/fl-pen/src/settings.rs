//! Pen and tablet settings, read and repaired the way `cleanPen` does (`src/tablet/settings.ts`). The Electron app keeps them in
//! the browser's storage under `frameling.pen.v1`; the native app keeps the same JSON in `pen.json` beside the other settings
//! (`app/pen/prefs.rs`), with the same field names.

use crate::buttons::{BarrelAction, PenButtonSettings};
use crate::curve::{Curve, NORMAL, clean_curve, clean_range};
use crate::js_round;
use serde_json::{Map, Value, json};

/// Tools that draw by dragging, and so can use a pen's pressure and tilt and the stabilizer.
pub const PEN_TOOLS: [&str; 13] = ["brush", "pencil", "eraser", "spray", "shade", "dither", "soft-brush", "airbrush", "highlighter", "soft-eraser", "smudge", "charcoal", "pixel-brush"];

/// A light steadying on every tool to start with: enough to take the wobble out of a slow line, not enough to feel like the line
/// is lagging behind the pen.
pub const DEFAULT_STABILIZER: f64 = 12.0;

/// How the stabilizer steadies the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StabMode {
    /// The brush hangs on a rope and trails behind the pointer ("lazy mouse").
    String,
    /// The brush sits at the average of the last few pointer positions.
    Average,
}

impl StabMode {
    pub fn id(self) -> &'static str {
        match self {
            StabMode::String => "string",
            StabMode::Average => "average",
        }
    }
    pub fn from_id(s: &str) -> Option<StabMode> {
        match s {
            "string" => Some(StabMode::String),
            "average" => Some(StabMode::Average),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolPen {
    /// Pressing harder makes the mark bigger.
    pub size: bool,
    /// Pressing harder makes the mark darker (a whole line, on a vector layer).
    pub opacity: bool,
    /// Pressing harder lays down more paint (the spray).
    pub flow: bool,
    /// Leaning the pen makes the mark bigger, like the side of a pencil.
    pub tilt: bool,
    /// How much the stabilizer steadies the line, 0 (off) to 100.
    pub stabilizer: f64,
    pub stab_mode: StabMode,
    /// The stabilizer was set by the person, so the number is theirs and stays.
    pub stab_set: bool,
}

impl ToolPen {
    pub fn plain() -> ToolPen {
        ToolPen { size: false, opacity: false, flow: false, tilt: false, stabilizer: DEFAULT_STABILIZER, stab_mode: StabMode::String, stab_set: false }
    }
    pub fn to_json(&self) -> Value {
        json!({ "size": self.size, "opacity": self.opacity, "flow": self.flow, "tilt": self.tilt, "stabilizer": self.stabilizer, "stabMode": self.stab_mode.id(), "stabSet": self.stab_set })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PenDevice {
    pub curve: Curve,
    pub min: f64,
    pub max: f64,
    /// How much leaning changes a mark, 0 to 100.
    pub tilt_amount: f64,
    /// The eraser end of the pen erases while it is down.
    pub eraser_end: bool,
    pub barrel1: BarrelAction,
    pub barrel2: BarrelAction,
    /// The two barrel buttons come through the other way round on this tablet, so swap what they do.
    pub swap_buttons: bool,
}

impl PenDevice {
    pub fn buttons(&self) -> PenButtonSettings {
        PenButtonSettings { eraser_end: self.eraser_end, barrel1: self.barrel1, barrel2: self.barrel2 }
    }
    pub fn shape(&self) -> crate::curve::PressureShape {
        crate::curve::PressureShape { curve: self.curve, min: self.min, max: self.max }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OneFinger {
    Draw,
    Pan,
    Off,
}

impl OneFinger {
    pub fn id(self) -> &'static str {
        match self {
            OneFinger::Draw => "draw",
            OneFinger::Pan => "pan",
            OneFinger::Off => "off",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TouchDevice {
    /// What one finger does.
    pub one_finger: OneFinger,
    /// Two fingers pan and zoom the page.
    pub two_fingers: bool,
    /// Ignore fingers and palms while a pen is near the screen.
    pub palm_rejection: bool,
}

/// Pen buttons that reach the app as something other than the pen's own button bits: a key or key combination, a mouse button, a
/// button on the tablet. Written as the short text the tablet page keeps (`key:Ctrl+Z`, `mouse:right`, `pad:3`); the pen check finds
/// them and the pen path treats them as the pen's first and second button. Optional in the file; none means the pen's own bits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LearnedButtons {
    /// What the button nearest the tip sends.
    pub button1: Option<String>,
    /// What the other button sends.
    pub button2: Option<String>,
}

impl LearnedButtons {
    pub fn is_empty(&self) -> bool {
        self.button1.is_none() && self.button2.is_none()
    }
    /// Reads `{"button1": "key:Alt", "button2": "mouse:right"}`; anything else comes out as none.
    pub fn clean(raw: Option<&Value>) -> LearnedButtons {
        let get = |k: &str| raw.and_then(|r| r.get(k)).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty() && t.len() <= 60).map(String::from);
        LearnedButtons { button1: get("button1"), button2: get("button2") }
    }
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        if let Some(b) = &self.button1 {
            m.insert("button1".into(), json!(b));
        }
        if let Some(b) = &self.button2 {
            m.insert("button2".into(), json!(b));
        }
        Value::Object(m)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PenSettings {
    pub pen: PenDevice,
    /// Pen buttons that come as a key, a mouse button or a tablet button (see `LearnedButtons`).
    pub learned: LearnedButtons,
    pub touch: TouchDevice,
    /// One per tool in `PEN_TOOLS`, in that order.
    pub tools: Vec<ToolPen>,
    /// A pen has been seen at least once, so the tool options show the pen section.
    pub seen: bool,
}

impl Default for PenSettings {
    fn default() -> PenSettings {
        let t = ToolPen::plain;
        let tools = PEN_TOOLS
            .iter()
            .map(|id| match *id {
                "spray" | "charcoal" => ToolPen { flow: true, ..t() },
                "soft-brush" | "airbrush" | "pixel-brush" | "soft-eraser" => ToolPen { size: true, flow: true, ..t() },
                "smudge" => ToolPen { size: true, ..t() },
                _ => t(),
            })
            .collect();
        PenSettings {
            pen: PenDevice { curve: NORMAL, min: 0.0, max: 1.0, tilt_amount: 60.0, eraser_end: true, barrel1: BarrelAction::Eyedropper, barrel2: BarrelAction::Pan, swap_buttons: false },
            learned: LearnedButtons::default(),
            touch: TouchDevice { one_finger: OneFinger::Draw, two_fingers: true, palm_rejection: true },
            tools,
            seen: false,
        }
    }
}

fn boolean(v: Option<&Value>, d: bool) -> bool {
    v.and_then(Value::as_bool).unwrap_or(d)
}

fn num(v: Option<&Value>, d: f64, lo: f64, hi: f64) -> f64 {
    v.and_then(Value::as_f64).filter(|x| x.is_finite()).map(|x| hi.min(lo.max(x))).unwrap_or(d)
}

/// The stabilizer a tool should have, from what was saved for it.
/// - Flagged as set by the person: their number, whatever it is (0 means they turned it off).
/// - Flagged as not set: the start amount.
/// - No flag (saved before the flag existed): a 0 there is the old start and not a choice, and takes the new start. Any other
///   number can only have been set by the person, so it stays.
pub fn stabilizer_for(saved: Option<&Value>, flag: Option<&Value>) -> (f64, bool) {
    let n = saved.and_then(Value::as_f64).filter(|x| x.is_finite()).map(|x| js_round(100f64.min(0f64.max(x))));
    match flag.and_then(Value::as_bool) {
        Some(true) => (n.unwrap_or(DEFAULT_STABILIZER), true),
        Some(false) => (DEFAULT_STABILIZER, false),
        None => match n {
            None => (DEFAULT_STABILIZER, false),
            Some(x) if x == 0.0 => (DEFAULT_STABILIZER, false),
            Some(x) => (x, true),
        },
    }
}

impl PenSettings {
    pub fn tool(&self, id: &str) -> Option<&ToolPen> {
        PEN_TOOLS.iter().position(|t| *t == id).map(|i| &self.tools[i])
    }
    pub fn tool_mut(&mut self, id: &str) -> Option<&mut ToolPen> {
        PEN_TOOLS.iter().position(|t| *t == id).map(|i| &mut self.tools[i])
    }

    /// Saved settings made safe: anything missing or odd falls back to the default (`cleanPen`).
    pub fn clean(raw: &Value) -> PenSettings {
        let d = PenSettings::default();
        let p = raw.get("pen").filter(|v| v.is_object());
        let t = raw.get("touch").filter(|v| v.is_object());
        let rt = raw.get("tools").filter(|v| v.is_object());
        let pget = |k: &str| p.and_then(|p| p.get(k));
        let (min, max) = clean_range(pget("min").unwrap_or(&Value::Null), pget("max").unwrap_or(&Value::Null));
        let action = |k: &str, dflt: BarrelAction| pget(k).and_then(Value::as_str).and_then(BarrelAction::from_id).unwrap_or(dflt);
        let tools = PEN_TOOLS
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let s = rt.and_then(|r| r.get(*id)).filter(|v| v.is_object());
                let g = |k: &str| s.and_then(|s| s.get(k));
                let def = d.tools[i];
                let (stabilizer, stab_set) = stabilizer_for(g("stabilizer"), g("stabSet"));
                ToolPen {
                    size: boolean(g("size"), def.size),
                    opacity: boolean(g("opacity"), def.opacity),
                    flow: boolean(g("flow"), def.flow),
                    tilt: boolean(g("tilt"), def.tilt),
                    stabilizer,
                    stab_mode: g("stabMode").and_then(Value::as_str).and_then(StabMode::from_id).unwrap_or(def.stab_mode),
                    stab_set,
                }
            })
            .collect();
        let tget = |k: &str| t.and_then(|t| t.get(k));
        PenSettings {
            pen: PenDevice {
                curve: clean_curve(pget("curve").unwrap_or(&Value::Null), d.pen.curve),
                min,
                max,
                tilt_amount: js_round(num(pget("tiltAmount"), d.pen.tilt_amount, 0.0, 100.0)),
                eraser_end: boolean(pget("eraserEnd"), d.pen.eraser_end),
                barrel1: action("barrel1", d.pen.barrel1),
                barrel2: action("barrel2", d.pen.barrel2),
                swap_buttons: boolean(pget("swapButtons"), d.pen.swap_buttons),
            },
            learned: LearnedButtons::clean(raw.get("learned")),
            touch: TouchDevice {
                one_finger: match tget("oneFinger").and_then(Value::as_str) {
                    Some("pan") => OneFinger::Pan,
                    Some("off") => OneFinger::Off,
                    Some("draw") => OneFinger::Draw,
                    _ => d.touch.one_finger,
                },
                two_fingers: boolean(tget("twoFingers"), d.touch.two_fingers),
                palm_rejection: boolean(tget("palmRejection"), d.touch.palm_rejection),
            },
            tools,
            seen: raw.get("seen").and_then(Value::as_bool).unwrap_or(false),
        }
    }

    /// The JSON the settings are saved as (`pen.json`, and what the Electron app keeps in `frameling.pen.v1`).
    pub fn to_json(&self) -> Value {
        let mut tools = Map::new();
        for (id, t) in PEN_TOOLS.iter().zip(&self.tools) {
            tools.insert((*id).to_string(), t.to_json());
        }
        let mut out = json!({
            "pen": {
                "curve": self.pen.curve.to_json(), "min": self.pen.min, "max": self.pen.max, "tiltAmount": self.pen.tilt_amount,
                "eraserEnd": self.pen.eraser_end, "barrel1": self.pen.barrel1.id(), "barrel2": self.pen.barrel2.id(), "swapButtons": self.pen.swap_buttons,
            },
            "touch": { "oneFinger": self.touch.one_finger.id(), "twoFingers": self.touch.two_fingers, "palmRejection": self.touch.palm_rejection },
            "tools": Value::Object(tools),
            "seen": self.seen,
        });
        // Only written when there is something learned, so a file from before this still reads and writes back the same.
        if !self.learned.is_empty() {
            out["learned"] = self.learned.to_json();
        }
        out
    }

    /// Choosing a stabilizer amount, even 0, is a choice: from here on the number is theirs (`setToolPen`).
    pub fn set_stabilizer(&mut self, tool: &str, amount: f64) {
        if let Some(t) = self.tool_mut(tool) {
            t.stabilizer = js_round(100f64.min(0f64.max(amount)));
            t.stab_set = true;
        }
    }
}
