//! What the app found out about how it draws, in plain words (`src/gpu/describe.ts`, made for wgpu): the card, the way it talks to it
//! (Vulkan, Metal, Direct3D, OpenGL), whether that is good, and what to try when it isn't. Nothing here is a measured speed.

use crate::app::shell::prefs::config_dir;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawMode {
    /// The card draws.
    Card,
    /// Switched off, by the person (the setting, the gpu-off file or FRAMELING_GPU=off).
    Off,
    /// On, but no card could be used.
    Software,
}

/// What the graphics system said at start, and what is set now.
#[derive(Clone, Debug, Default)]
pub struct GpuReport {
    pub card: String,
    pub driver: String,
    pub backend: String,
    /// The adapter is the CPU in disguise (software Vulkan, a software GL).
    pub software: bool,
    /// Was the drawing started with hardware drawing off?
    pub started_off: bool,
    pub off_file: bool,
    pub off_env: bool,
    pub off_path: String,
    /// The adapter's PCI numbers, to find its memory (`vram.rs`).
    pub vendor: u32,
    pub device: u32,
}

/// Set when Restart now was pressed: `main` starts the app again once this one has closed.
pub static RESTART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Was this run started with hardware drawing off (the file or the variable were there at start)? Read once.
pub fn started_off() -> bool {
    static STARTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *STARTED.get_or_init(off_now)
}

pub fn off_file_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("gpu-off"))
}

pub fn env_off() -> bool {
    std::env::var("FRAMELING_GPU").map(|v| v.eq_ignore_ascii_case("off")).unwrap_or(false)
}

/// Is hardware drawing switched off right now, by the file or the variable?
pub fn off_now() -> bool {
    off_file_path().is_some_and(|p| p.exists()) || env_off()
}

/// Makes or removes the `gpu-off` file (the Hardware drawing switch). Takes a restart.
pub fn set_hardware(on: bool) -> Result<(), String> {
    let Some(p) = off_file_path() else { return Err("Frameling could not find its settings folder.".into()) };
    if on {
        match std::fs::remove_file(&p) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Could not turn it on: {e}")),
        }
    } else {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        std::fs::write(&p, b"").map_err(|e| format!("Could not turn it off: {e}"))
    }
}

impl GpuReport {
    /// From the adapter eframe started with.
    pub fn from_adapter(i: &wgpu::AdapterInfo, started_off: bool) -> GpuReport {
        let mut driver = i.driver.clone();
        if !i.driver_info.is_empty() {
            if !driver.is_empty() {
                driver.push(' ');
            }
            driver.push_str(&i.driver_info);
        }
        GpuReport {
            card: i.name.clone(),
            driver,
            backend: backend_name(i.backend).into(),
            software: i.device_type == wgpu::DeviceType::Cpu,
            vendor: i.vendor,
            device: i.device,
            started_off,
            ..Default::default()
        }
        .with_switches()
    }

    /// Reads the file and the variable again (the page asks each frame it is open; both are a path check).
    pub fn with_switches(mut self) -> GpuReport {
        self.off_file = off_file_path().is_some_and(|p| p.exists());
        self.off_env = env_off();
        self.off_path = off_file_path().map(|p| p.display().to_string()).unwrap_or_default();
        self
    }

    /// Has the on or off choice changed since the app started? Then it needs a restart before it does anything.
    pub fn restart_needed(&self) -> bool {
        self.started_off != (self.off_file || self.off_env)
    }

    pub fn hardware_on(&self) -> bool {
        !(self.off_file || self.off_env)
    }

    pub fn mode(&self) -> DrawMode {
        if self.started_off {
            DrawMode::Off
        } else if self.software {
            DrawMode::Software
        } else {
            DrawMode::Card
        }
    }
}

pub fn backend_name(b: wgpu::Backend) -> &'static str {
    match b {
        wgpu::Backend::Vulkan => "Vulkan",
        wgpu::Backend::Metal => "Metal",
        wgpu::Backend::Dx12 => "Direct3D",
        wgpu::Backend::Gl => "OpenGL",
        _ => "Software",
    }
}

pub fn bytes_text(b: f64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    if b >= GB {
        format!("{:.*} GB", if b >= 10.0 * GB { 0 } else { 1 }, b / GB)
    } else {
        format!("{} MB", ((b / (1024.0 * 1024.0)).round() as i64).max(1))
    }
}

/// The rows of the page and the lines of the copied report.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub mode: DrawMode,
    pub headline: String,
    pub advice: Vec<String>,
    pub card: String,
    pub driver: String,
    pub path: String,
    /// The card's memory in words (`vram.rs`).
    pub card_memory: String,
    pub holding: String,
}

/// `kept`: the bytes the picture cache holds now; `app`: the bytes the whole app holds, when the system says.
pub fn read(r: &GpuReport, kept: usize, app: Option<f64>, memory: &super::vram::CardMemory) -> Reading {
    let mode = r.mode();
    let linux = cfg!(target_os = "linux");
    let mut advice = Vec::new();
    let headline = match mode {
        DrawMode::Card => "Your card is doing the drawing.".to_string(),
        DrawMode::Off => {
            advice.push(if r.off_env { "It is off because FRAMELING_GPU=off is set. Start Frameling without it, then restart.".into() } else { "Turn Hardware drawing on below, then restart.".to_string() });
            "Frameling is drawing in software, which is slower, because hardware drawing is switched off.".into()
        }
        DrawMode::Software => {
            advice.push("Update your graphics driver, then restart Frameling.".into());
            if linux {
                advice.push("Check that a Vulkan driver for your card is installed (vulkaninfo lists them).".into());
            }
            advice.push("On a remote desktop or in a virtual machine there is often no card to use. That is fine, it just draws slower.".into());
            "Frameling is drawing in software, which is slower. Here is what to try.".into()
        }
    };
    let hardware = mode == DrawMode::Card;
    let card = if hardware { r.card.clone() } else if r.card.is_empty() { "None found".to_string() } else { format!("None used (this computer has {})", r.card) };
    let driver = if hardware { if r.driver.is_empty() { "not reported".to_string() } else { r.driver.clone() } } else { "none (software)".to_string() };
    let path = if hardware { r.backend.clone() } else { "Software".to_string() };
    let mut parts = vec![app.map_or("an amount the system does not say".to_string(), |a| format!("about {} in all", bytes_text(a)))];
    if kept > 0 {
        parts.push(format!("{} of it kept drawings", bytes_text(kept as f64)));
    }
    Reading { mode, headline, advice, card, driver, path, card_memory: super::vram::card_memory_text(memory, hardware), holding: format!("Frameling is holding {}.", parts.join(", ")) }
}

/// The memory the whole app holds, when the system says (Linux reads it from `/proc`).
pub fn app_bytes() -> Option<f64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = s.lines().find(|l| l.starts_with("VmRSS:"))?;
    let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024.0)
}

/// Everything, as plain text to paste into a bug report (`reportText`).
pub fn report_text(r: &GpuReport, kept: usize, s: &super::PerfSettings, version: &str) -> String {
    let x = read(r, kept, app_bytes(), &super::vram::current(r.vendor, r.device));
    let mode = match x.mode {
        DrawMode::Card => "card",
        DrawMode::Off => "off",
        DrawMode::Software => "software",
    };
    [
        format!("Frameling drawing report (Frameling {version})"),
        format!("Result: {}", x.headline),
        format!("Mode: {mode}"),
        format!("Card in use: {}", x.card),
        format!("Driver: {}", x.driver),
        format!("Drawing path: {}", x.path),
        format!("Card memory: {}", x.card_memory),
        format!("Memory: {}", x.holding),
        format!("System: {} {}", std::env::consts::OS, std::env::consts::ARCH),
        format!("Hardware drawing setting: {} (gpu-off file {}, FRAMELING_GPU={}) at {}", if r.hardware_on() { "on" } else { "off" }, if r.off_file { "present" } else { "absent" }, if r.off_env { "off" } else { "unset" }, r.off_path),
        format!("Performance settings: kept drawings {} MB, scrubbing {}, playback cap {}", s.cache_mb, if s.quick_scrub { "quick" } else { "full" }, if s.fps_cap > 0 { s.fps_cap.to_string() } else { "none".into() }),
    ]
    .join("\n")
}
