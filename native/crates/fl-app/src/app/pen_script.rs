//! A scripted hand for pictures and clips (`FRAMELING_PEN_SCRIPT=steps.json`, with `FRAMELING_PEN_SHOTS=folder`): the same kind of steps
//! `scripts/shoot.cjs` takes for the Electron app, in window coordinates, so a gesture can be shot in both and set side by side. The real
//! tools take what it does, so every step is what a person's pen would have done. After the last step the window closes.
//!
//! Steps: `{"tool": "pen"}`, `{"down": [x, y]}`, `{"move": [x, y]}`, `{"up": [x, y]}`, `{"hover": [x, y]}` (each with `"mods": ["shift", "alt"]`
//! if wanted), `{"cmd": "tween.drawPath"}` (a command by id), `{"enter": true}`, `{"realtime": true}`, `{"wait": frames}` and `{"shot": "name"}`. For Check my pen: `{"rawpen": {"x": 400, "y": 500, "pressure": 0.6,
//! "tilt": [10, -5], "twist": 30, "buttons": 2, "touching": true, "eraser": false}}` is a made-up pen reading, and `{"key": "Ctrl+Z"}`, `{"scroll": "up"}` and
//! `{"pad": 3}` are a key, a dial turn and a tablet button.

use fl_pen::buttons::PointerType;
use fl_pen::stream::{Out, ToolPointer};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::Arc;

pub struct PenScript {
    pub steps: Vec<Value>,
    pub at: usize,
    pub wait: u32,
    pub dir: PathBuf,
    pub saved: Arc<AtomicUsize>,
    pub asked: usize,
    pub clock: f64,
    /// Set by a `{"realtime": true}` step: the pen's times are the wall clock's from then on (Record a move listens to time).
    pub real: Option<std::time::Instant>,
}

impl PenScript {
    /// The script the environment asks for, if any.
    pub fn from_env() -> Option<PenScript> {
        let path = std::env::var("FRAMELING_PEN_SCRIPT").ok()?;
        let steps: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
        let dir = PathBuf::from(std::env::var("FRAMELING_PEN_SHOTS").unwrap_or_else(|_| "pen-shots".into()));
        let _ = std::fs::create_dir_all(&dir);
        Some(PenScript { steps, at: 0, wait: 30, dir, saved: Arc::new(AtomicUsize::new(0)), asked: 0, clock: 0.0, real: None })
    }
}

/// The pointer a step names, in the page's pixels.
pub fn pointer(x: f64, y: f64, mods: &Value, time: f64) -> ToolPointer {
    let has = |m: &str| mods.as_array().is_some_and(|a| a.iter().any(|v| v == m));
    ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: has("shift"), alt: has("alt"), modifier: has("control"), button: 0, pointer_type: PointerType::Mouse, time, tilt_x: None, tilt_y: None, twist: None }
}

pub fn event(kind: &str, ptr: ToolPointer, tool: &str) -> Option<Out> {
    Some(match kind {
        "down" => Out::Down { ptr, tool: tool.to_string(), restore: None, pick: false, right_click: false, filtered: false, meaning: None },
        "move" => Out::Move { ptr, catch_up: false },
        "up" => Out::Up { ptr, tool: tool.to_string(), restore: None },
        "hover" => Out::Hover { ptr, hover_eraser: false },
        _ => return None,
    })
}
