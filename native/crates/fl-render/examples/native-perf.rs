//! Counts the work of opening, saving, scrubbing and drawing a document, for before-and-after runs on a busy machine: for each
//! step the median wall time, the CPU time (user plus system, every thread) and how many allocations and bytes it took. CPU time
//! and allocation counts hold still when the machine is loaded; wall time does not.
//!
//! ```text
//! cargo run --release -p fl-render --example native-perf -- doc.frameling [open|save|scrub|zoom|cpu|all] [runs]
//! ```
use fl_format::load::load_file;
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, RenderOptions, View};
use serde_json::Value;
use std::alloc::{GlobalAlloc, Layout};
#[cfg(feature = "mimalloc")]
use mimalloc::MiMalloc as Inner;
#[cfg(not(feature = "mimalloc"))]
use std::alloc::System as Inner;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

struct Counting;
static ZOOMS: AtomicU64 = AtomicU64::new(100);
static SAMPLE_EVERY: AtomicU64 = AtomicU64::new(3);
static SAMPLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
thread_local! { static IN_SAMPLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
static SAMPLES: std::sync::Mutex<Vec<(usize, std::backtrace::Backtrace)>> = std::sync::Mutex::new(Vec::new());
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let n = ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(l.size() as u64, Ordering::Relaxed);
        if SAMPLING.load(Ordering::Relaxed) && n % SAMPLE_EVERY.load(Ordering::Relaxed) == 0 && l.size() >= 48 && !IN_SAMPLE.with(|c| c.replace(true)) {
            let bt = std::backtrace::Backtrace::force_capture();
            if let Ok(mut v) = SAMPLES.lock() {
                if v.len() < 6000 {
                    v.push((l.size(), bt));
                }
            }
            IN_SAMPLE.with(|c| c.set(false));
        }
        unsafe { Inner.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { Inner.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(n as u64, Ordering::Relaxed);
        unsafe { Inner.realloc(p, l, n) }
    }
}
#[global_allocator]
static A: Counting = Counting;

#[cfg(unix)]
unsafe extern "C" {
    fn getrusage(who: i32, usage: *mut [i64; 18]) -> i32;
}
/// CPU seconds this process has used so far (user plus system, all threads). 0 where there's no getrusage (Windows).
fn cpu() -> f64 {
    #[cfg(unix)]
    {
        let mut u = [0i64; 18];
        unsafe { getrusage(0, &mut u) };
        (u[0] + u[2]) as f64 + (u[1] + u[3]) as f64 / 1e6
    }
    #[cfg(not(unix))]
    0.0
}
fn rss_mb() -> f64 {
    std::fs::read_to_string("/proc/self/statm").ok().and_then(|s| s.split_whitespace().nth(1).and_then(|x| x.parse::<f64>().ok())).unwrap_or(0.0) * 4096.0 / 1048576.0
}

/// The most memory this process has had resident so far, in MB (the kernel's own high-water mark).
fn peak_mb() -> f64 {
    std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmHWM:")).and_then(|l| l.split_whitespace().nth(1).and_then(|x| x.parse::<f64>().ok()))).unwrap_or(0.0) / 1024.0
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

/// Runs `f` `runs` times; reports the median wall ms and CPU ms, and the allocations and MB of the last run.
fn step(name: &str, runs: usize, mut f: impl FnMut() -> String) {
    let (mut wall, mut cpus) = (vec![], vec![]);
    let (mut allocs, mut bytes, mut note) = (0, 0, String::new());
    for _ in 0..runs {
        let (a0, b0, c0, t0) = (ALLOCS.load(Ordering::Relaxed), BYTES.load(Ordering::Relaxed), cpu(), Instant::now());
        note = f();
        wall.push(t0.elapsed().as_secs_f64() * 1000.0);
        cpus.push((cpu() - c0) * 1000.0);
        allocs = ALLOCS.load(Ordering::Relaxed) - a0;
        bytes = BYTES.load(Ordering::Relaxed) - b0;
    }
    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default().split(' ').next().unwrap_or("?").to_string();
    println!("{name:<28} wall {:>9.1} ms  cpu {:>9.1} ms  allocs {:>9}  alloc MB {:>9.1}  rss {:>7.0} MB  peak {:>7.0} MB  load {load}  {note}", median(wall), median(cpus), allocs, bytes as f64 / 1048576.0, rss_mb(), peak_mb());
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let path = &args[1];
    let what = args.get(2).map(String::as_str).unwrap_or("all");
    let runs: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(5);
    let want = |n: &str| what == "all" || what == n;
    // NATIVE_PERF_BUDGET_MB sets the picture cache's size, to see what a bigger one would buy.
    if let Some(mb) = std::env::var("NATIVE_PERF_BUDGET_MB").ok().and_then(|v| v.parse::<usize>().ok()) {
        fl_render::cache::set_budget(mb << 20);
    }
    let bytes = std::fs::read(path)?;
    println!("{path}: {} KiB on disk, rss at start {:.0} MB", bytes.len() / 1024, rss_mb());
    let mut loaded = None;
    let mut note = String::new();
    step("open (unzip+parse+repair)", runs, || {
        let mut l = load_file(&bytes).expect("load");
        // NATIVE_PERF_PACK=1: keep the drawings packed, as the app does once a document is open.
        if std::env::var_os("NATIVE_PERF_PACK").is_some() {
            eprintln!("loaded: rss {:.0}", rss_mb());
            let n = fl_format::packed::pack_all(&mut l.doc, fl_format::packed::MIN_PACK_BYTES);
            eprintln!("packed: rss {:.0}", rss_mb());
            // What is left is small and scattered among the pages the big tree freed: copy it into pages of its own.
            l.doc = l.doc.clone();
            l.blobs = l.blobs.clone();
            #[cfg(feature = "mimalloc")]
            unsafe { libmimalloc_sys::mi_collect(true) };
            eprintln!("collected: rss {:.0}", rss_mb());
            note = format!("{n} drawings packed");
        }
        loaded = Some(l);
        note.clone()
    });
    let l = loaded.unwrap();
    let (doc, blobs) = (&l.doc, &l.blobs);
    println!("  after open: rss {:.0} MB", rss_mb());
    let w = doc.get("width").and_then(Value::as_f64).unwrap_or(1280.0);
    let h = doc.get("height").and_then(Value::as_f64).unwrap_or(720.0);
    let len = doc.get("length").and_then(Value::as_f64).unwrap_or(1.0) as usize;
    if what == "shape" {
        // Where the memory of the open document's tree goes, by kind of node and by the key a value hangs under.
        #[derive(Default)]
        struct T { objs: usize, entries: usize, key_bytes: usize, arrs: usize, elems: usize, strs: usize, str_bytes: usize, nums: usize, others: usize }
        fn walk(v: &Value, t: &mut T, by_key: &mut std::collections::HashMap<String, (usize, usize)>, key: &str) {
            let mine = by_key.entry(key.to_string()).or_default();
            mine.0 += 1;
            match v {
                Value::Object(o) => {
                    t.objs += 1;
                    t.entries += o.len();
                    for (k, c) in o {
                        t.key_bytes += k.len();
                        walk(c, t, by_key, k);
                    }
                }
                Value::Array(a) => {
                    t.arrs += 1;
                    t.elems += a.len();
                    mine.1 += a.len();
                    for c in a {
                        walk(c, t, by_key, key);
                    }
                }
                Value::String(s) => {
                    t.strs += 1;
                    t.str_bytes += s.len();
                }
                Value::Number(_) => t.nums += 1,
                _ => t.others += 1,
            }
        }
        let (mut t, mut by_key) = (T::default(), std::collections::HashMap::new());
        walk(doc, &mut t, &mut by_key, "");
        // Per node: 32 bytes for the Value itself (in its parent), a map is 56 plus 8 + 24 + 32 + about 9 for the hash table per entry
        // plus each key's own heap block (at least 16), an array 24 plus 32 an element (capacity may be more), a string 16 at least.
        let obj_b = t.objs * 56 + t.entries * (8 + 24 + 32 + 9) + t.entries * 16.max(0);
        let arr_b = t.arrs * 24 + t.elems * 32;
        let str_b = t.strs * 16 + t.str_bytes;
        println!("size of a Value: {} bytes", std::mem::size_of::<Value>());
        println!("objects {} ({} entries, {} key bytes), arrays {} ({} elements), strings {} ({} bytes), numbers {}, other {}", t.objs, t.entries, t.key_bytes, t.arrs, t.elems, t.strs, t.str_bytes, t.nums, t.others);
        println!("estimated: maps {:.0} MB, arrays {:.0} MB, strings {:.0} MB, numbers in place {:.0} MB; keys: every entry a 1 to 8 byte String of its own", obj_b as f64 / 1048576.0, arr_b as f64 / 1048576.0, str_b as f64 / 1048576.0, t.nums as f64 * 32.0 / 1048576.0);
        let mut rows: Vec<_> = by_key.into_iter().collect();
        rows.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
        for (k, (n, e)) in rows.iter().take(12) {
            println!("  under {k:<12} {n:>9} nodes {e:>9} array elements");
        }
    }
    if want("clone") {
        // What Save copies for its worker, in one go (the app does it a slice a frame).
        step("clone the document", runs.min(3), || {
            let c = doc.clone();
            format!("{} top-level fields", c.as_object().map_or(0, |o| o.len()))
        });
    }
    if want("save") {
        let opts = fl_format::save::SaveOptions { preview: None, history: None };
        step("save (pack+zip)", runs.min(3), || {
            let out = fl_format::save::save_file(doc, blobs, "perf", "2026-12-02T00:00:00.000Z", &opts).expect("save");
            format!("{} KiB", out.len() / 1024)
        });
    }
    if what == "save-again" {
        save_again(doc, blobs, runs.min(3));
    }
    // The editor's view: a 860 x 578 canvas, the page fitted.
    let z = (860.0 / w).min(578.0 / h);
    let view = View::window(860, 578, (w / 2.0, h / 2.0), z, 1.0);
    let opts = RenderOptions { background: true, ..RenderOptions::default() };
    if want("scrub") {
        let frames: Vec<usize> = (0..len).step_by((len / 60).max(1)).collect();
        step("scrub (scene per frame)", runs, || {
            let mut ops = 0;
            for &f in &frames {
                ops += build_scene_blobs(doc, blobs, f as f64, &opts, &view).ops.len();
            }
            format!("{} frames, {} ops, per frame: see /{}", frames.len(), ops, frames.len())
        });
        step("scene, one held frame", runs * 4, || format!("{} ops", build_scene_blobs(doc, blobs, 0.0, &opts, &view).ops.len()));
    }
    if what == "sites" {
        if let Some(n) = args.get(4).and_then(|s| s.parse().ok()) { SAMPLE_EVERY.store(n, Ordering::Relaxed); }
        // Where the bytes of one warm frame are allocated: a sample of the allocations, grouped by the first few frames of the stack
        // that belong to the app's own crates.
        let target = args.get(3).map(String::as_str).unwrap_or("scene");
        let so = fl_format::save::SaveOptions { preview: None, history: None };
        let go = || match target {
            "save" => drop(fl_format::save::save_file(doc, blobs, "perf", "2026-12-02T00:00:00.000Z", &so)),
            "open" => drop(load_file(&bytes)),
            "cpu" => {
                let v = View::export(w, h, 1.0);
                let sc = build_scene_blobs(doc, blobs, 0.0, &opts, &v);
                drop(render_cpu(&sc, CpuOptions::default()));
            }
            "zoom" => {
                ZOOMS.fetch_add(1, Ordering::Relaxed);
                let i = ZOOMS.load(Ordering::Relaxed) as f64;
                drop(build_scene_blobs(doc, blobs, 0.0, &opts, &View::window(860, 578, (w / 2.0 + i * 7.0, h / 2.0), z * (1.0 + i * 0.04), 1.0)));
            }
            _ => drop(build_scene_blobs(doc, blobs, 0.0, &opts, &view)),
        };
        go();
        SAMPLING.store(true, Ordering::Relaxed);
        go();
        SAMPLING.store(false, Ordering::Relaxed);
        let samples = std::mem::take(&mut *SAMPLES.lock().unwrap());
        let mut by: std::collections::HashMap<String, (usize, usize)> = Default::default();
        for (size, bt) in &samples {
            let text = format!("{bt}");
            let frames: Vec<&str> = text.lines().filter(|l| l.contains("::") && !l.trim_start().starts_with("at ")).map(|l| l.trim()).filter(|l| l.contains("fl_") || l.contains("serde_json") || l.contains("zip") || l.contains("flate")).skip_while(|l| !l.contains("fl_")).take(3).collect();
            let key = frames.join(" <- ");
            let e = by.entry(key).or_default();
            e.0 += size;
            e.1 += 1;
        }
        let mut rows: Vec<_> = by.into_iter().collect();
        rows.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
        for (k, (b, n)) in rows.iter().take(14) {
            println!("{:>8} B sampled in {:>5} allocs: {}", b, n, k);
        }
    }
    if want("zoom") {
        // A pan and zoom around a held frame: the content cache is warm, the view changes.
        let views: Vec<View> = (0..20).map(|i| View::window(860, 578, (w / 2.0 + i as f64 * 7.0, h / 2.0 + i as f64 * 3.0), z * (1.0 + i as f64 * 0.04), 1.0)).collect();
        step("pan+zoom (scene x20 views)", runs, || {
            let ops: usize = views.iter().map(|v| build_scene_blobs(doc, blobs, 0.0, &opts, v).ops.len()).sum();
            format!("{ops} ops")
        });
    }
    if want("cpu") {
        let v = View::export(w, h, 1.0);
        step("export frame (scene+cpu)", runs.min(3), || {
            let s = build_scene_blobs(doc, blobs, 0.0, &opts, &v);
            let img = render_cpu(&s, CpuOptions::default()).expect("draw");
            format!("{}x{}", img.width, img.height)
        });
    }
    Ok(())
}

/// What a second save of the same drawing does after one small change, against a first save with nothing kept: each save's pack and
/// zip timed on their own, the bytes made, and how much of it is the same bytes as the first save.
/// `native-perf doc.frameling save-again [runs]`.
fn save_again(doc: &Value, blobs: &fl_format::load::Blobs, runs: usize) {
    use fl_format::reuse::SaveCache;
    use fl_format::save::{files_to_save, zip_entries, SaveOptions, SavedEntry};
    let opts = SaveOptions { preview: None, history: None };
    let when = "2026-12-02T00:00:00.000Z";
    let kib = |n: usize| format!("{:.0} KiB", n as f64 / 1024.0);
    let cache = SaveCache::global();
    let load = || std::fs::read_to_string("/proc/loadavg").unwrap_or_default().split(' ').next().unwrap_or("?").to_string();

    // One small change: a point moved by one, or one pixel of one picture flipped.
    let mut doc2 = doc.clone();
    let mut blobs2 = blobs.clone();
    let mut what = String::from("nothing found to change");
    if let Some(drawings) = doc2.get_mut("drawings").and_then(Value::as_object_mut) {
        for (id, d) in drawings.iter_mut() {
            let key = d.get("pixels").and_then(|p| p.get("$blob")).and_then(Value::as_str).map(str::to_string);
            if let Some(k) = key {
                let mut b = blobs2.get(&k).cloned().unwrap_or_default();
                if let Some(i) = (0..b.len() / 4).find(|i| b[i * 4 + 3] != 0) {
                    b[i * 4] ^= 0x40;
                    blobs2.insert(k, b);
                    what = format!("one pixel of {id}");
                    break;
                }
            } else if let Some(x) = first_x(d) {
                *x = Value::from(x.as_f64().unwrap_or(0.0) + 1.0);
                what = format!("one point of {id}");
                break;
            }
        }
    }
    println!("  the change: {what}");

    // Each round: forget everything kept, save (nothing kept), change, save again (what the first save kept).
    let (mut p1, mut z1, mut p2, mut z2) = (vec![], vec![], vec![], vec![]);
    let (mut c1, mut c2) = (vec![], vec![]);
    let (mut first, mut second) = (Vec::new(), Vec::new());
    let (mut zip1, mut zip2) = (Vec::new(), Vec::new());
    let (mut a1, mut a2) = (0u64, 0u64);
    let (mut held1, mut held2) = ((0, 0), (0, 0));
    for _ in 0..runs {
        cache.forget_all();
        let (b0, t0, c0) = (BYTES.load(Ordering::Relaxed), Instant::now(), cpu());
        first = files_to_save(doc, blobs, "perf", when, &opts).expect("pack");
        p1.push(t0.elapsed().as_secs_f64() * 1000.0);
        let t1 = Instant::now();
        zip1 = zip_entries(&first, when).expect("zip");
        z1.push(t1.elapsed().as_secs_f64() * 1000.0);
        c1.push((cpu() - c0) * 1000.0);
        a1 = BYTES.load(Ordering::Relaxed) - b0;
        held1 = cache.held();
        let (b0, t0, c0) = (BYTES.load(Ordering::Relaxed), Instant::now(), cpu());
        second = files_to_save(&doc2, &blobs2, "perf", when, &opts).expect("pack");
        p2.push(t0.elapsed().as_secs_f64() * 1000.0);
        let t1 = Instant::now();
        zip2 = zip_entries(&second, when).expect("zip");
        z2.push(t1.elapsed().as_secs_f64() * 1000.0);
        c2.push((cpu() - c0) * 1000.0);
        a2 = BYTES.load(Ordering::Relaxed) - b0;
        held2 = cache.held();
    }
    let (m_p1, m_z1, m_p2, m_z2) = (median(p1), median(z1), median(p2), median(z2));
    println!("save 1 (nothing kept)        pack {m_p1:>8.1} ms  zip {m_z1:>8.1} ms  total {:>8.1} ms  cpu {:>8.1} ms  alloc MB {:>7.1}  file {}  load {}", m_p1 + m_z1, median(c1), a1 as f64 / 1048576.0, kib(zip1.len()), load());
    println!("save 2 (after the change)    pack {m_p2:>8.1} ms  zip {m_z2:>8.1} ms  total {:>8.1} ms  cpu {:>8.1} ms  alloc MB {:>7.1}  file {}  load {}", m_p2 + m_z2, median(c2), a2 as f64 / 1048576.0, kib(zip2.len()), load());
    println!(
        "  kept after save 1: {} pictures, {} squeezed pieces; save 2 made {} new pictures and {} new pieces",
        held1.0,
        held1.1,
        held2.0.saturating_sub(held1.0),
        held2.1.saturating_sub(held1.1)
    );

    let (stored, squeezed): (Vec<&SavedEntry>, Vec<&SavedEntry>) = first.iter().partition(|e| e.stored);
    let (sb, qb): (usize, usize) = (stored.iter().map(|e| e.bytes.len()).sum(), squeezed.iter().map(|e| e.bytes.len()).sum());
    println!("  entries: {} kept as they are (PNGs, sounds) {}; {} squeezed {}", stored.len(), kib(sb), squeezed.len(), kib(qb));
    let (mut same, mut same_bytes, mut diff, mut diff_bytes, mut same_squeezed_bytes) = (0, 0, 0, 0, 0);
    let by_name: std::collections::HashMap<&str, &SavedEntry> = first.iter().map(|e| (e.name.as_str(), e)).collect();
    for e in &second {
        if by_name.get(e.name.as_str()).is_some_and(|f| f.bytes == e.bytes) {
            same += 1;
            same_bytes += e.bytes.len();
            if !e.stored {
                same_squeezed_bytes += e.bytes.len();
            }
        } else {
            diff += 1;
            diff_bytes += e.bytes.len();
            println!("    changed: {} {}", e.name, kib(e.bytes.len()));
        }
    }
    let total = same_bytes + diff_bytes;
    println!(
        "  second save against the first: {same} entries identical ({}, {:.1}% of the bytes made), {diff} changed ({}); {} of the identical bytes are squeezed entries",
        kib(same_bytes),
        same_bytes as f64 * 100.0 / total.max(1) as f64,
        kib(diff_bytes),
        kib(same_squeezed_bytes)
    );
}

/// The first "x" number found anywhere under `v`.
fn first_x(v: &mut Value) -> Option<&mut Value> {
    match v {
        Value::Object(o) => {
            if o.get("x").is_some_and(Value::is_number) {
                return o.get_mut("x");
            }
            o.values_mut().find_map(first_x)
        }
        Value::Array(a) => a.iter_mut().find_map(first_x),
        _ => None,
    }
}
