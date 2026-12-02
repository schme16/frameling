//! What opening a big document costs in memory (the most resident while it opens, and what is left after), and what saving it costs
//! the first time and the second, run as its own process so the high-water mark is this open's alone. On the app's allocator.
//!
//! ```text
//! cargo run --release -p fl-render --features mimalloc --example open-peak -- doc.frameling [open|save|both]
//! ```
use fl_format::load::load_file_packed;
use fl_format::save::{save_file, SaveOptions};
use std::time::Instant;

#[cfg(feature = "mimalloc")]
#[global_allocator]
static A: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn status(key: &str) -> f64 {
    std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_whitespace().nth(1).and_then(|x| x.parse::<f64>().ok()))).unwrap_or(0.0) / 1024.0
}

fn release() {
    #[cfg(feature = "mimalloc")]
    unsafe {
        libmimalloc_sys::mi_collect(true)
    };
}

fn main() -> anyhow::Result<()> {
    fl_format::packed::set_release_hook(release);
    let args: Vec<String> = std::env::args().collect();
    let path = &args[1];
    let what = args.get(2).map(String::as_str).unwrap_or("both");
    let bytes = std::fs::read(path)?;
    let (rss0, load0) = (status("VmRSS:"), std::fs::read_to_string("/proc/loadavg").unwrap_or_default().split(' ').next().unwrap_or("?").to_string());
    let t = Instant::now();
    let l = load_file_packed(&bytes).map_err(|e| anyhow::anyhow!(e.message))?;
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    #[cfg(feature = "mimalloc")]
    unsafe {
        libmimalloc_sys::mi_collect(true)
    };
    println!("open: {ms:.0} ms   peak {:.0} MB   resident after {:.0} MB (before {rss0:.0} MB, file {} KiB)   load {load0}", status("VmHWM:"), status("VmRSS:"), bytes.len() / 1024);
    if what != "open" {
        let opts = SaveOptions { preview: None, history: None };
        for n in 1..=3 {
            let t = Instant::now();
            let out = save_file(&l.doc, &l.blobs, "perf", "2026-12-02T00:00:00.000Z", &opts).map_err(|e| anyhow::anyhow!(e.message))?;
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let (peak, rss) = (status("VmHWM:"), status("VmRSS:"));
            // What the app does a few seconds after: lets go of the drawings nobody has looked at.
            let (held, weight, _, _) = fl_format::packed::cache_stats();
            fl_format::packed::trim_idle(std::time::Duration::ZERO);
            release();
            fl_format::reuse::release_on_pool();
            let again = status("VmRSS:");
            println!("  (a second release: {again:.0} MB)");
            println!("save {n}: {ms:.0} ms   {} KiB   peak {peak:.0} MB   resident right after {rss:.0} MB, after the idle trim ({held} drawings kept open, {} MB) {:.0} MB", out.len() / 1024, weight >> 20, status("VmRSS:"));
        }
    }
    Ok(())
}
