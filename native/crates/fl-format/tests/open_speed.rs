//! How long opening a file takes, the way the app opens one (`load_file_packed`) and the plain way (`load_file`). Not a test: a
//! number to take before and after a change to the readers.
//!
//!     FRAMELING_BENCH_FILES=a.frameling:b.frameling cargo test --release -p fl-format --test open_speed -- --ignored --nocapture
//!
//! `native/scripts/perf-docs.py OUTDIR` makes heavy files to name.

use std::time::Instant;

fn median_of(mut ms: Vec<f64>) -> (f64, f64, f64) {
    ms.sort_by(f64::total_cmp);
    (ms[ms.len() / 2], ms[0], ms[ms.len() - 1])
}

#[test]
#[ignore = "a timing, not a test: see the top of the file"]
fn how_long_an_open_takes() {
    let Some(files) = std::env::var_os("FRAMELING_BENCH_FILES") else { return eprintln!("skipped: name files in FRAMELING_BENCH_FILES") };
    const RUNS: usize = 9;
    for path in std::env::split_paths(&files) {
        let bytes = std::fs::read(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let packed = median_of(
            (0..RUNS)
                .map(|_| {
                    let t = Instant::now();
                    let l = fl_format::load::load_file_packed(&bytes).unwrap();
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    drop(l);
                    fl_format::packed::clear_cache();
                    ms
                })
                .collect(),
        );
        let plain = median_of(
            (0..RUNS)
                .map(|_| {
                    let t = Instant::now();
                    let l = fl_format::load::load_file(&bytes).unwrap();
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    drop(l);
                    ms
                })
                .collect(),
        );
        eprintln!("{name}: the app's open {:.1} ms (best {:.1}, worst {:.1}); the plain open {:.1} ms (best {:.1}, worst {:.1}); {RUNS} opens each", packed.0, packed.1, packed.2, plain.0, plain.1, plain.2);
    }
}
