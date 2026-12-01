//! How much memory the graphics card has and how much of it is in use, for the Performance page and the copied report (today's "Card
//! memory" row, `src/main/gpuFile.ts`, which only knew the total of an AMD card on Linux). wgpu says nothing about memory, so each
//! system is asked its own way:
//!
//! - Linux: an AMD card's numbers are files under `/sys/class/drm/card*/device` (`mem_info_vram_total`, `mem_info_vram_used`); an NVIDIA
//!   card is asked through NVML (`libnvidia-ml.so.1`, which the driver brings, loaded only when it is there). Intel says nothing.
//! - Windows: NVML for an NVIDIA card (`nvml.dll`), otherwise DXGI: the card's own memory and what Frameling has taken of it.
//! - macOS: Metal: the memory it recommends keeping to, and what Frameling has taken of it (the memory is shared with the processor on
//!   Apple silicon).
//!
//! Anything the system will not say stays unknown, and the page says so in words rather than showing a zero. The platform parts are
//! only asked while the Performance page is open, at most once a second, off the drawing thread after the first answer.

use super::report::bytes_text;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What is known about the card's memory, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CardMemory {
    pub total: Option<f64>,
    pub used: Option<f64>,
    /// `used` is what Frameling itself holds (Windows and macOS only count their own process), not everything on the card.
    pub ours: bool,
}

/// The two lines of the page and the report in plain words. `hardware` is false when the card is not drawing.
pub fn card_memory_text(m: &CardMemory, hardware: bool) -> String {
    if !hardware {
        return "not used".into();
    }
    match (m.total, m.used) {
        (Some(t), Some(u)) if m.ours => format!("Frameling holds {} of the card's {}", bytes_text(u), bytes_text(t)),
        (Some(t), Some(u)) => format!("{} used of {} on the card", bytes_text(u), bytes_text(t)),
        (Some(t), None) => format!("{} on the card", bytes_text(t)),
        (None, Some(u)) => format!("{} in use", bytes_text(u)),
        (None, None) => "your system does not say".into(),
    }
}

/// A number a system file or call gave, kept only when it can be true.
fn some(n: u64) -> Option<f64> {
    (n > 0).then_some(n as f64)
}

// ---------------------------------------------------------------- Linux: sysfs

/// A number file such as `mem_info_vram_total`: bytes, on one line.
pub fn parse_bytes(text: &str) -> Option<f64> {
    text.trim().parse::<u64>().ok().and_then(some)
}

/// A PCI id file such as `vendor` or `device`: `0x1002`.
pub fn parse_hex(text: &str) -> Option<u32> {
    u32::from_str_radix(text.trim().trim_start_matches("0x"), 16).ok()
}

/// What `/sys/class/drm` (or the folder given) says about the card with this vendor and device number; when only the vendor matches, the
/// biggest of that vendor's cards. Only AMD cards write these files; for anything else it is `None`, never another maker's card.
pub fn sysfs_memory(root: &std::path::Path, vendor: u32, device: u32) -> Option<CardMemory> {
    let mut best: Option<(bool, CardMemory)> = None;
    for e in std::fs::read_dir(root).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let digits = name.strip_prefix("card").map(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
        if digits != Some(true) {
            continue;
        }
        let dev = e.path().join("device");
        let read = |f: &str| std::fs::read_to_string(dev.join(f)).ok();
        let Some(total) = read("mem_info_vram_total").and_then(|t| parse_bytes(&t)) else { continue };
        let used = read("mem_info_vram_used").and_then(|t| parse_bytes(&t));
        if read("vendor").and_then(|t| parse_hex(&t)) != Some(vendor) {
            continue;
        }
        let same = read("device").and_then(|t| parse_hex(&t)) == Some(device);
        let m = CardMemory { total: Some(total), used, ours: false };
        let better = match &best {
            None => true,
            Some((was_same, b)) => (same && !was_same) || (same == *was_same && total > b.total.unwrap_or(0.0)),
        };
        if better {
            best = Some((same, m));
        }
    }
    best.map(|(_, m)| m)
}

// ---------------------------------------------------------------- NVML (Linux and Windows)

#[cfg(any(target_os = "linux", target_os = "windows"))]
mod nvml {
    use super::{CardMemory, some};
    use std::os::raw::{c_char, c_int, c_uint, c_void};

    #[repr(C)]
    struct PciInfo {
        bus_id_legacy: [c_char; 16],
        domain: c_uint,
        bus: c_uint,
        device: c_uint,
        /// The device number in the top half, the vendor in the bottom.
        pci_device_id: c_uint,
        pci_sub_system_id: c_uint,
        bus_id: [c_char; 32],
    }

    #[repr(C)]
    #[derive(Default)]
    struct Memory {
        total: u64,
        free: u64,
        used: u64,
    }

    #[cfg(target_os = "linux")]
    const LIBS: [&str; 2] = ["libnvidia-ml.so.1", "libnvidia-ml.so"];
    #[cfg(target_os = "windows")]
    const LIBS: [&str; 1] = ["nvml.dll"];

    /// The memory of the NVIDIA card with this device number (the first when none matches), or `None` when there is no NVIDIA driver.
    pub fn memory(device: u32) -> Option<CardMemory> {
        // SAFETY: the library is the driver's own; each call is given the types NVML documents, and the library stays loaded until
        // every handle taken from it is done with.
        unsafe {
            let lib = LIBS.iter().find_map(|n| libloading::Library::new(n).ok())?;
            let init: libloading::Symbol<unsafe extern "C" fn() -> c_int> = lib.get(b"nvmlInit_v2\0").ok()?;
            let shutdown: libloading::Symbol<unsafe extern "C" fn() -> c_int> = lib.get(b"nvmlShutdown\0").ok()?;
            let count: libloading::Symbol<unsafe extern "C" fn(*mut c_uint) -> c_int> = lib.get(b"nvmlDeviceGetCount_v2\0").ok()?;
            let handle: libloading::Symbol<unsafe extern "C" fn(c_uint, *mut *mut c_void) -> c_int> = lib.get(b"nvmlDeviceGetHandleByIndex_v2\0").ok()?;
            let pci: libloading::Symbol<unsafe extern "C" fn(*mut c_void, *mut PciInfo) -> c_int> = lib.get(b"nvmlDeviceGetPciInfo_v3\0").ok()?;
            let mem: libloading::Symbol<unsafe extern "C" fn(*mut c_void, *mut Memory) -> c_int> = lib.get(b"nvmlDeviceGetMemoryInfo\0").ok()?;
            if init() != 0 {
                return None;
            }
            let mut found = None;
            let mut n: c_uint = 0;
            if count(&mut n) == 0 {
                let mut first = None;
                for i in 0..n {
                    let mut h: *mut c_void = std::ptr::null_mut();
                    if handle(i, &mut h) != 0 {
                        continue;
                    }
                    let mut m = Memory::default();
                    if mem(h, &mut m) != 0 {
                        continue;
                    }
                    let got = CardMemory { total: some(m.total), used: Some(m.used as f64), ours: false };
                    first.get_or_insert(got);
                    let mut p: PciInfo = std::mem::zeroed();
                    if pci(h, &mut p) == 0 && p.pci_device_id >> 16 == device {
                        found = Some(got);
                        break;
                    }
                }
                found = found.or(first);
            }
            shutdown();
            found
        }
    }
}

// ---------------------------------------------------------------- Windows: DXGI

#[cfg(target_os = "windows")]
mod dxgi {
    use super::{CardMemory, some};
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3, IDXGIFactory1};
    use windows::core::Interface;

    /// The card's own memory and what Frameling has taken of it, for the adapter with this vendor and device number.
    pub fn memory(vendor: u32, device: u32) -> Option<CardMemory> {
        // SAFETY: plain DXGI calls with the types the API documents; every interface is released when it goes out of scope.
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            let mut i = 0;
            let mut first = None;
            while let Ok(a) = factory.EnumAdapters1(i) {
                i += 1;
                let Ok(desc) = a.GetDesc1() else { continue };
                let total = some(desc.DedicatedVideoMemory as u64);
                let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                let used = a.cast::<IDXGIAdapter3>().ok().and_then(|a3| a3.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info).ok().map(|_| info.CurrentUsage as f64));
                let got = CardMemory { total, used, ours: true };
                if desc.VendorId == vendor && desc.DeviceId == device {
                    return Some(got);
                }
                first.get_or_insert(got);
            }
            first
        }
    }
}

// ---------------------------------------------------------------- macOS: Metal

#[cfg(target_os = "macos")]
mod metal {
    use super::{CardMemory, some};
    use objc2_metal::{MTLCreateSystemDefaultDevice, MTLDevice};

    /// The memory Metal recommends keeping to, and what Frameling has taken of it.
    pub fn memory() -> Option<CardMemory> {
        let d = MTLCreateSystemDefaultDevice()?;
        Some(CardMemory { total: some(d.recommendedMaxWorkingSetSize()), used: Some(d.currentAllocatedSize() as f64), ours: true })
    }
}

// ---------------------------------------------------------------- asking

/// Asks the system now, for the adapter with this vendor and device number.
pub fn query(vendor: u32, device: u32) -> CardMemory {
    platform(vendor, device).unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn platform(vendor: u32, device: u32) -> Option<CardMemory> {
    sysfs_memory(std::path::Path::new("/sys/class/drm"), vendor, device).or_else(|| if vendor == 0x10de { nvml::memory(device) } else { None })
}

#[cfg(target_os = "windows")]
fn platform(vendor: u32, device: u32) -> Option<CardMemory> {
    (if vendor == 0x10de { nvml::memory(device) } else { None }).or_else(|| dxgi::memory(vendor, device))
}

#[cfg(target_os = "macos")]
fn platform(_vendor: u32, _device: u32) -> Option<CardMemory> {
    metal::memory()
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn platform(_vendor: u32, _device: u32) -> Option<CardMemory> {
    None
}

struct Last {
    at: Instant,
    key: (u32, u32),
    value: CardMemory,
}

static LAST: Mutex<Option<Last>> = Mutex::new(None);
static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The latest answer for this adapter: the first call asks and waits, later ones return what was last found and, when it is over a
/// second old, ask again on a thread of its own, so the page never waits on the card.
pub fn current(vendor: u32, device: u32) -> CardMemory {
    use std::sync::atomic::Ordering::SeqCst;
    let key = (vendor, device);
    let stale = {
        let last = LAST.lock().unwrap();
        match &*last {
            Some(l) if l.key == key => {
                if l.at.elapsed() < Duration::from_secs(1) {
                    return l.value;
                }
                Some(l.value)
            }
            _ => None,
        }
    };
    let Some(old) = stale else {
        let value = query(vendor, device);
        *LAST.lock().unwrap() = Some(Last { at: Instant::now(), key, value });
        return value;
    };
    if !BUSY.swap(true, SeqCst) {
        std::thread::spawn(move || {
            let value = query(vendor, device);
            *LAST.lock().unwrap() = Some(Last { at: Instant::now(), key, value });
            BUSY.store(false, SeqCst);
        });
    }
    old
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(dir: &std::path::Path, name: &str, files: &[(&str, &str)]) {
        let d = dir.join(name).join("device");
        std::fs::create_dir_all(&d).unwrap();
        for (f, t) in files {
            std::fs::write(d.join(f), t).unwrap();
        }
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("frameling-vram-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn the_words_say_what_is_known() {
        let gb = 1024.0 * 1024.0 * 1024.0;
        let both = CardMemory { total: Some(8.0 * gb), used: Some(2.5 * gb), ours: false };
        assert_eq!(card_memory_text(&both, true), "2.5 GB used of 8.0 GB on the card");
        assert_eq!(card_memory_text(&CardMemory { ours: true, ..both }, true), "Frameling holds 2.5 GB of the card's 8.0 GB");
        assert_eq!(card_memory_text(&CardMemory { used: None, ..both }, true), "8.0 GB on the card");
        assert_eq!(card_memory_text(&CardMemory { total: None, ..both }, true), "2.5 GB in use");
        assert_eq!(card_memory_text(&CardMemory { total: Some(512.0 * 1024.0 * 1024.0), used: Some(100.0 * 1024.0 * 1024.0), ours: false }, true), "100 MB used of 512 MB on the card");
        assert_eq!(card_memory_text(&CardMemory { total: Some(24.0 * gb), used: Some(3.0 * gb), ours: false }, true), "3.0 GB used of 24 GB on the card");
        assert_eq!(card_memory_text(&CardMemory::default(), true), "your system does not say");
        assert_eq!(card_memory_text(&both, false), "not used");
    }

    #[test]
    fn numbers_from_files_are_read_or_left_out() {
        assert_eq!(parse_bytes("8573157376\n"), Some(8573157376.0));
        assert_eq!(parse_bytes("0"), None);
        assert_eq!(parse_bytes("lots"), None);
        assert_eq!(parse_bytes(""), None);
        assert_eq!(parse_hex("0x1002\n"), Some(0x1002));
        assert_eq!(parse_hex("10de"), Some(0x10de));
        assert_eq!(parse_hex("zz"), None);
    }

    #[test]
    fn an_amd_card_in_sysfs_gives_its_total_and_used() {
        let root = scratch("amd");
        card(&root, "card0", &[("vendor", "0x8086\n"), ("device", "0x9a49\n")]);
        card(&root, "card1", &[("vendor", "0x1002\n"), ("device", "0x744c\n"), ("mem_info_vram_total", "25753026560\n"), ("mem_info_vram_used", "1073741824\n")]);
        // A folder that is not a card is not looked at.
        card(&root, "card1-DP-1", &[("mem_info_vram_total", "1\n")]);
        let m = sysfs_memory(&root, 0x1002, 0x744c).unwrap();
        assert_eq!(m, CardMemory { total: Some(25753026560.0), used: Some(1073741824.0), ours: false });
        // Intel and the like write no such files, and another maker's numbers are never shown for them.
        assert_eq!(sysfs_memory(&root, 0x8086, 0x9a49), None);
        let none = scratch("none");
        card(&none, "card0", &[("vendor", "0x8086\n")]);
        assert_eq!(sysfs_memory(&none, 0x8086, 0x9a49), None);
        assert_eq!(sysfs_memory(&none.join("nope"), 1, 1), None);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&none);
    }

    #[test]
    fn two_cards_are_told_apart_by_their_numbers() {
        let root = scratch("two");
        card(&root, "card0", &[("vendor", "0x1002\n"), ("device", "0x1111\n"), ("mem_info_vram_total", "536870912\n"), ("mem_info_vram_used", "1000000\n")]);
        card(&root, "card1", &[("vendor", "0x1002\n"), ("device", "0x2222\n"), ("mem_info_vram_total", "17179869184\n")]);
        assert_eq!(sysfs_memory(&root, 0x1002, 0x1111).unwrap().total, Some(536870912.0));
        assert_eq!(sysfs_memory(&root, 0x1002, 0x2222).unwrap().used, None);
        assert_eq!(sysfs_memory(&root, 0x1002, 0x9999).unwrap().total, Some(17179869184.0), "the maker matches, the model does not: the biggest of theirs");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Asks this computer for real (`cargo test -p fl-app --bin frameling vram -- --ignored --nocapture`): prints what each card says.
    #[test]
    #[ignore]
    fn this_computer_says() {
        for (vendor, device) in [(0x10de, 0x2702), (0x1002, 0x164e), (0x8086, 0x1234)] {
            let m = query(vendor, device);
            println!("{vendor:#x}/{device:#x}: {:?} -> {}", m, card_memory_text(&m, true));
        }
    }
}
