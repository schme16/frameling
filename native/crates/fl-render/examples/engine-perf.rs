//! The engine's timings with an undo history behind a document, no window needed. Follows the app's own path: the drawings are opened
//! packed, the store keeps them packed, a stroke is one `append` into a drawing, the file is saved with its steps.
//!
//! ```text
//! cargo run --release -p fl-render --features mimalloc --example engine-perf -- make-history doc.frameling out.frameling [steps]
//! cargo run --release -p fl-render --features mimalloc --example engine-perf -- engine doc.frameling [runs] [deep]
//! ```
//!
//! The store has the app's settlers and guard on it (`ENGINE_PERF_NO_SETTLERS=1` takes them off, to see what they cost).
//!
//! `scrub DOC [passes]` plays the clip through frame by frame on a packed document, building each scene (the app's own cost, without the window).
//!
//! `make-history` opens the document, makes `steps` edits through the store (mostly strokes added to a drawing, some colour and
//! opacity changes, so steps are small and varied the way real work is), keeps up to the 2,000 steps the app can hold, and saves the
//! file with them. A given seed makes the same history every time.
//!
//! A file opens with only its newest 300 steps (`DEFAULT_HISTORY_STEPS`, a limit of the reader), so a history thousands of steps deep exists only
//! inside a session: `deep` makes that many edits first, in this process, before the rest is measured.
//!
//! `engine` reports, each as a median over `runs` (default 5): open (with the history in the file), a new stroke at the end of the
//! history, one undo and one redo (median, 95th percentile, worst over up to 200 steps), undoing the whole history and redoing it, the
//! steps handed over for a save, and saving with and without them.
use fl_doc::path;
use fl_doc::store::{Store, UpdateOpts};
use fl_format::history::HistorySource;
use fl_format::load::load_file_packed;
use fl_format::save::{save_file, SaveOptions};
use serde_json::{json, Value};
use std::time::Instant;

#[cfg(feature = "mimalloc")]
#[global_allocator]
static A: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() - 1) as f64 * p).round() as usize]
}

fn median(mut v: Vec<f64>) -> f64 {
    pct(&mut v, 0.5)
}

fn status(key: &str) -> f64 {
    std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_whitespace().nth(1).and_then(|x| x.parse::<f64>().ok()))).unwrap_or(0.0) / 1024.0
}

/// A small deterministic stream of numbers (no dependency): xorshift.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A stroke as the pen leaves it: 30 points along a wobbling line.
fn stroke(rng: &mut Rng, n: u64) -> Value {
    let (x, y) = (rng.unit() * 1100.0, rng.unit() * 650.0);
    let pts: Vec<Value> = (0..30).map(|k| json!({"x": x + k as f64 * 5.0, "y": y + (k as f64 / 3.0).sin() * 14.0, "p": 0.5})).collect();
    json!({"id": format!("hs{n}"), "type": "stroke", "color": format!("#{:06x}", rng.next() & 0xffffff), "opacity": 1, "brush": {"size": 6, "thinning": 0.6, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true}, "points": pts})
}

/// The drawing ids of the vector layers, in layer order, the first `per_layer` cels of each (the first cel is what shows at frame 1).
fn vector_drawings(doc: &Value, per_layer: usize) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (i, l) in doc["layers"].as_array().into_iter().flatten().enumerate() {
        if l["kind"] != "vector" {
            continue;
        }
        for c in l["cels"].as_array().into_iter().flatten().take(per_layer) {
            if let Some(d) = c["drawingId"].as_str() {
                // A packed drawing is a stub whose kind is not on show; the layer says it is a vector one.
                if doc["drawings"].get(d).is_some() {
                    out.push((i, d.to_string()));
                }
            }
        }
    }
    out
}

fn open_store(bytes: &[u8]) -> anyhow::Result<Store> {
    let l = load_file_packed(bytes).map_err(|e| anyhow::anyhow!(e.message))?;
    let mut s = Store::new(Value::Null);
    s.enable_packing(fl_format::packed::MIN_PACK_BYTES);
    // The settlers and the guard the app puts on its store: a change is checked against them, which is part of what a stroke costs.
    if std::env::var_os("ENGINE_PERF_NO_SETTLERS").is_none() {
        fl_doc::settle::add_app_settlers(&mut s);
    }
    s.set_history_steps(2000.0);
    s.load(l.doc, l.blobs, None, l.history);
    Ok(s)
}

/// Makes `steps` edits through the store, the way a session of drawing does (see the top of the file). The same every time.
fn apply_edits(s: &mut Store, steps: usize) -> anyhow::Result<()> {
    // The drawings on show at frame 1: a person drawing stays on the frame in front of them, so these stay unpacked.
    let targets = vector_drawings(s.doc(), 1);
    anyhow::ensure!(!targets.is_empty(), "no vector drawing to draw on");
    let mut rng = Rng(0x9e3779b97f4a7c15);
    for n in 0..steps {
        let (layer, d) = &targets[rng.next() as usize % targets.len()];
        match rng.next() % 10 {
            0..=5 => {
                let sh = stroke(&mut rng, n as u64);
                s.update("Draw stroke", |dr| {
                    dr.append(&path!["drawings", d, "shapes"], sh);
                }, UpdateOpts::default());
            }
            6..=7 => {
                let c = format!("#{:06x}", rng.next() & 0xffffff);
                s.update("Change colour", |dr| {
                    if let Some(v) = dr.at(&path!["drawings", d, "shapes", 1usize, "color"]) {
                        *v = Value::String(c);
                    }
                }, UpdateOpts::default());
            }
            _ => {
                let o = 0.5 + rng.unit() * 0.5;
                s.update("Layer opacity", |dr| {
                    if let Some(v) = dr.at(&path!["layers", *layer, "opacity"]) {
                        *v = json!(o);
                    }
                }, UpdateOpts::default());
            }
        }
    }
    Ok(())
}

fn make_history(path: &str, out: &str, steps: usize) -> anyhow::Result<()> {
    let bytes = std::fs::read(path)?;
    let mut s = open_store(&bytes)?;
    let t = Instant::now();
    apply_edits(&mut s, steps)?;
    let made = ms(t);
    let (undo, redo) = s.history_for_save().ok_or_else(|| anyhow::anyhow!("no history"))?;
    let src = HistorySource { doc: s.doc(), undo: &undo, redo: &redo };
    let doc = s.root_doc().into_owned();
    let opts = SaveOptions { history: Some(&src), ..Default::default() };
    let (file, report) = fl_format::save::save_file_report(&doc, &s.blobs, "engine-perf", "2026-12-04T00:00:00.000Z", &opts).map_err(|e| anyhow::anyhow!(e.message))?;
    std::fs::write(out, &file)?;
    let kept = report.history.map(|h| (h.kept_undo, h.dropped));
    println!("{out}: {} edits in {made:.0} ms, {} undo steps in the store, the file kept {kept:?} (kept, dropped), {} KiB (was {} KiB)", steps, undo.len(), file.len() / 1024, bytes.len() / 1024);
    Ok(())
}

fn engine(path: &str, runs: usize, deep: usize) -> anyhow::Result<()> {
    let bytes = std::fs::read(path)?;
    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default().split(' ').next().unwrap_or("?").to_string();
    println!("{path}: {} KiB on disk, load {load}", bytes.len() / 1024);
    let mut open = vec![];
    let mut store = None;
    for _ in 0..runs {
        let t = Instant::now();
        let s = open_store(&bytes)?;
        open.push(ms(t));
        store = Some(s);
    }
    let mut s = store.unwrap();
    let (undo_n, redo_n) = { let (u, r) = s.history_list(); (u.len(), r.len()) };
    println!("open (+history, packed)       {:>9.1} ms   {undo_n} undo steps, {redo_n} redo   rss {:.0} MB", median(open), status("VmRSS:"));

    if deep > 0 {
        let t = Instant::now();
        apply_edits(&mut s, deep)?;
        println!("made {deep} edits in this session: {:.0} ms ({:.3} ms each), {} undo steps held, history weighs {} MB, rss {:.0} MB", ms(t), ms(t) / deep as f64, s.history_list().0.len(), s.history_weight() >> 20, status("VmRSS:"));
    }
    // A new stroke at the end of the history.
    for (what, per_layer) in [("on the shown drawing", 1usize), ("on one not showing", 6)] {
        let mut targets = vector_drawings(s.doc(), per_layer);
        if per_layer > 1 {
            // Only the cels after the first: the drawings that are packed while another frame is on show.
            let shown: std::collections::HashSet<_> = vector_drawings(s.doc(), 1).into_iter().collect();
            targets.retain(|t| !shown.contains(t));
        }
        if targets.is_empty() {
            continue;
        }
        let mut rng = Rng(42);
        let mut v = vec![];
        // The canvas has drawn the drawings on show before anyone draws on them, which leaves them open in the packed cache.
        if std::env::var_os("ENGINE_PERF_SHOWN").is_some() {
            for (_, d) in &targets {
                if let Some(x) = fl_format::packed::drawing(s.doc(), d) {
                    std::hint::black_box(x.get("shapes").is_some());
                }
            }
        }
        for n in 0..60u64 {
            let (_, d) = &targets[(n as usize * 7) % targets.len()];
            let sh = stroke(&mut rng, 1_000_000 + n);
            let t = Instant::now();
            s.update("Draw stroke", |dr| {
                dr.append(&path!["drawings", d, "shapes"], sh);
            }, UpdateOpts::default());
            v.push(ms(t));
        }
        println!("new stroke {what:<21}{:>9.3} ms median   p95 {:.3}   worst {:.3}   first {:.3}", median(v.clone()), pct(&mut v.clone(), 0.95), pct(&mut v.clone(), 1.0), v[0]);
    }

    // One undo, one redo.
    let k = s.history_list().0.len().min(200);
    let (mut un, mut re) = (vec![], vec![]);
    for _ in 0..k {
        let t = Instant::now();
        s.undo();
        un.push(ms(t));
    }
    for _ in 0..k {
        let t = Instant::now();
        s.redo();
        re.push(ms(t));
    }
    if k > 0 {
        println!("undo one step (x{k:<3})         {:>9.3} ms median   p95 {:.3}   worst {:.3}", median(un.clone()), pct(&mut un.clone(), 0.95), pct(&mut un, 1.0));
        println!("redo one step (x{k:<3})         {:>9.3} ms median   p95 {:.3}   worst {:.3}", median(re.clone()), pct(&mut re.clone(), 0.95), pct(&mut re, 1.0));
    }
    // The whole history, one step at a time, and back.
    let total = s.history_list().0.len();
    let t = Instant::now();
    while s.can_undo() {
        s.undo();
    }
    let all_undo = ms(t);
    let t = Instant::now();
    while s.can_redo() {
        s.redo();
    }
    let all_redo = ms(t);
    println!("undo all {total:<5} steps one by one {all_undo:>9.1} ms   redo all {all_redo:.1} ms");
    let t = Instant::now();
    s.jump_to_step(None);
    let jump = ms(t);
    let t = Instant::now();
    let last = s.history_ids().0;
    s.jump_to_step(last);
    println!("jump to the start, then back  {jump:>9.1} ms   back {:.1} ms", ms(t));

    // What a save costs, with the steps and without.
    let (mut hs, mut sv, mut sn) = (vec![], vec![], vec![]);
    let (mut size_h, mut size_n) = (0, 0);
    for _ in 0..runs.min(5) {
        let t = Instant::now();
        let h = s.history_for_save();
        hs.push(ms(t));
        let t = Instant::now();
        let root = s.root_doc().into_owned();
        if let Some((u, r)) = &h {
            let src = HistorySource { doc: s.doc(), undo: u, redo: r };
            let o = SaveOptions { history: Some(&src), ..Default::default() };
            size_h = save_file(&root, &s.blobs, "engine-perf", "2026-12-04T00:00:00.000Z", &o).map_err(|e| anyhow::anyhow!(e.message))?.len();
        }
        sv.push(ms(t));
        let t = Instant::now();
        size_n = save_file(&root, &s.blobs, "engine-perf", "2026-12-04T00:00:00.000Z", &SaveOptions::default()).map_err(|e| anyhow::anyhow!(e.message))?.len();
        sn.push(ms(t));
    }
    println!("history_for_save (clones)     {:>9.1} ms", median(hs));
    println!("save with history             {:>9.1} ms   {} KiB", median(sv), size_h / 1024);
    println!("save without history          {:>9.1} ms   {} KiB   peak rss {:.0} MB", median(sn), size_n / 1024, status("VmHWM:"));
    Ok(())
}

/// Scrubs the clip the way the app does: a packed document in a store, the playhead moved a frame at a time, the scene built each time
/// from the store's own document (stubs and all), the drawings the frame needs coming out of the packed cache. `passes` times through.
fn scrub(path: &str, passes: usize) -> anyhow::Result<()> {
    use fl_render::{build_scene_blobs, RenderOptions, View};
    use fl_doc::store::UiPatch;
    let bytes = std::fs::read(path)?;
    let mut s = open_store(&bytes)?;
    let (w, h) = (s.doc()["width"].as_f64().unwrap_or(1280.0), s.doc()["height"].as_f64().unwrap_or(720.0));
    let len = s.doc()["length"].as_f64().unwrap_or(1.0) as usize;
    let view = View::window(1400, 760, (w / 2.0, h / 2.0), (1400.0 / w).min(760.0 / h), 1.0);
    let opts = RenderOptions { background: true, ..RenderOptions::default() };
    for pass in 0..passes {
        let mut v = Vec::with_capacity(len);
        let t0 = Instant::now();
        for f in 0..len {
            let t = Instant::now();
            s.set_ui(UiPatch { frame: Some(f as f64), ..Default::default() });
            s.compact();
            let sc = build_scene_blobs(s.doc(), &s.blobs, f as f64, &opts, &view);
            std::hint::black_box(sc.ops.len());
            v.push(ms(t));
        }
        let (held, weight, hits, misses) = fl_format::packed::cache_stats();
        println!("scrub pass {} ({len} frames): {:>8.1} ms in all, per frame mean {:.2} ms, p95 {:.2}, worst {:.2}   cache {held} drawings, {} MB, {hits} hits, {misses} misses   rss {:.0} MB", pass + 1, ms(t0), v.iter().sum::<f64>() / len as f64, pct(&mut v.clone(), 0.95), pct(&mut v, 1.0), weight >> 20, status("VmRSS:"));
    }
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("make-history") if a.len() >= 4 => make_history(&a[2], &a[3], a.get(4).and_then(|s| s.parse().ok()).unwrap_or(2000)),
        Some("engine") if a.len() >= 3 => engine(&a[2], a.get(3).and_then(|s| s.parse().ok()).unwrap_or(5), a.get(4).and_then(|s| s.parse().ok()).unwrap_or(0)),
        Some("scrub") if a.len() >= 3 => scrub(&a[2], a.get(3).and_then(|s| s.parse().ok()).unwrap_or(3)),
        _ => {
            eprintln!("engine-perf make-history DOC OUT [steps] | engine DOC [runs] [deep] | scrub DOC [passes]");
            std::process::exit(2);
        }
    }
}
