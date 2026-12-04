//! The three settings (`src/gpu/settings.ts`): how they are repaired, how big a cache they mean, when a capped playback shows a
//! new frame, and what a cap does to an animation in words.

use crate::app::shell::prefs::{config_dir, write_atomic};
use serde_json::{json, Value};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PerfSettings {
    /// Memory for keeping drawings ready to paint, in megabytes (millions of bytes).
    pub cache_mb: u32,
    /// While you drag along the timeline: leave the onion skins, ghosts and light table out until you let go.
    pub quick_scrub: bool,
    /// Most frames a second playback shows; 0 means no cap.
    pub fps_cap: u32,
    /// The most a brush file's paper picture is kept at across when you bring brushes in (512 or 1024). Native only.
    pub grain_side: u32,
}

/// What the cache held before this was a setting: 40 million pixels at 4 bytes each.
pub const DEFAULT_CACHE_MB: u32 = 160;
/// The paper picture sizes on offer, and the usual: 1024 is as sharp as the paper in a Procreate brush gets, 512 is a quarter of the memory.
pub const GRAIN_SIDES: [(u32, &str); 2] = [(512, "512"), (1024, "1024")];
pub const DEFAULT_GRAIN_SIDE: u32 = 1024;
pub const DEFAULT: PerfSettings = PerfSettings { cache_mb: DEFAULT_CACHE_MB, quick_scrub: false, fps_cap: 0, grain_side: DEFAULT_GRAIN_SIDE };
pub const CACHE_CHOICES: [(u32, &str); 4] = [(80, "Small"), (160, "Usual"), (320, "Large"), (640, "Huge")];
pub const FPS_CAPS: [u32; 5] = [0, 30, 24, 15, 12];

impl Default for PerfSettings {
    fn default() -> Self {
        DEFAULT
    }
}

/// The settings, shared by the page, the commands, the canvas and playback. Never borrowed: it is a `Cell` of a small `Copy` value.
pub type PerfHandle = Rc<Cell<PerfSettings>>;

fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// Saved settings made safe: anything missing or odd falls back to the default (`cleanPerf`).
pub fn clean(raw: &Value) -> PerfSettings {
    let num = |k: &str| raw.get(k).and_then(Value::as_f64).filter(|n| n.is_finite());
    let cache_mb = num("cacheMb").map_or(DEFAULT.cache_mb, |n| js_round(n.clamp(40.0, 2048.0)) as u32);
    let cap = num("fpsCap").map_or(0.0, js_round);
    let grain_side = num("grainSide").map(|n| n as u32).filter(|n| GRAIN_SIDES.iter().any(|(s, _)| s == n)).unwrap_or(DEFAULT_GRAIN_SIDE);
    PerfSettings { cache_mb, quick_scrub: raw.get("scrub").and_then(Value::as_str) == Some("quick"), fps_cap: if cap >= 1.0 { cap.min(240.0) as u32 } else { 0 }, grain_side }
}

impl PerfSettings {
    /// The saved form, as the Electron app writes it.
    pub fn to_json(&self) -> Value {
        let mut v = json!({ "cacheMb": self.cache_mb, "scrub": if self.quick_scrub { "quick" } else { "full" }, "fpsCap": self.fps_cap });
        // Only this app has it, so the file stays what today's app writes until it is changed.
        if self.grain_side != DEFAULT_GRAIN_SIDE {
            v["grainSide"] = json!(self.grain_side);
        }
        v
    }

    /// Tells the brush importer how much of a paper picture to keep.
    pub fn apply_grain_side(&self) {
        fl_import::brushes::procreate::set_file_texture_side(self.grain_side as usize);
    }

    pub fn is_default(&self) -> bool {
        *self == DEFAULT
    }

    /// The bytes the native picture cache may hold. Today's cache is 40 million pixels at the usual setting; the native one keeps
    /// pictures (the drawing's shapes and bitmaps) and holds 256 MiB at that setting, so the setting scales it.
    pub fn cache_bytes(&self) -> usize {
        (fl_render::cache::DEFAULT_BUDGET as f64 * self.cache_mb as f64 / DEFAULT_CACHE_MB as f64) as usize
    }
}

/// How many pixels of kept drawings a cache size means in today's cache (`cachePixels`); the native cache counts bytes of pictures.
#[cfg(test)]
pub fn cache_pixels(mb: f64) -> u64 {
    js_round(mb * 1_000_000.0 / 4.0) as u64
}

/// Is it time to show another frame? With a cap of 12 a frame stays up at least 1000 / 12 ms, so a 24 frame animation shows every
/// other frame, in time. A little give, because the screen refreshes in steps (`frameDue`).
pub fn frame_due(now: f64, last_shown: f64, cap: f64) -> bool {
    if cap <= 0.0 {
        return true;
    }
    now - last_shown >= 1000.0 / cap - 2.0
}

/// What a cap does to an animation, in plain words (`capEffect`).
pub fn cap_effect(cap: f64, fps: f64) -> String {
    if cap <= 0.0 || cap >= fps {
        return "changes nothing for this animation".into();
    }
    let keep = cap / fps;
    if (keep - 0.5).abs() < 0.04 {
        return "shows every other frame".into();
    }
    format!("shows about {} of every {} frames", js_round(cap), js_round(fps))
}

pub fn path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("performance.json"))
}

pub fn load() -> PerfSettings {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str::<Value>(&s).ok()).map(|v| clean(&v)).unwrap_or_default()
}

pub fn save(p: &PerfSettings) {
    let Some(path) = path() else { return };
    write_atomic(&path, &serde_json::to_vec_pretty(&p.to_json()).unwrap_or_default());
}
