//! Draws every dab brush in a starters file (`native/data/starters/pixel.json`) along one fixed wavy stroke, smooth and crisp, and prints a hash of
//! the pixels per brush: `cargo run --release -p fl-dab --example starters_hash -- native/data/starters/pixel.json > hashes.txt`. Run it before and after
//! a change and diff the two files to prove Frameling's own brushes drew the same.
use fl_dab::dynamics::Sense;
use fl_dab::path::Pt;
use fl_dab::soft::EdgeMode;
use fl_dab::spec::DabBrush;
use fl_dab::stroke::{BufferSurface, DabParams, DabStroke};
use serde_json::Value;

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

fn main() {
    let path = std::env::args().nth(1).expect("a starters json file");
    let d: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (w, h) = (300usize, 120usize);
    for s in d["starters"].as_array().unwrap() {
        let px = &s["pixel"];
        if px["kind"] != "dab" {
            continue;
        }
        for (edge, name) in [(EdgeMode::Smooth, "smooth"), (EdgeMode::Crisp, "crisp")] {
            let brush = DabBrush::clean(&px["dab"]);
            let size = brush.size;
            let mut p = DabParams::new(brush, [20, 30, 40, 255], edge);
            p.seed = Some(3.0);
            let mut st = DabStroke::new(BufferSurface::new(vec![0; w * h * 4], w, h), p);
            let n = 120;
            for i in 0..=n {
                let t = i as f64;
                let pr = 0.3 + 0.7 * (t / 30.0).sin().abs();
                st.move_to(Pt { x: 20.0 + 260.0 * t / n as f64, y: 60.0 + 30.0 * (t / 12.0).sin() }, size, 1.0, &Sense { pressure: Some(pr), speed: Some(0.2), ..Sense::default() });
            }
            st.finish();
            println!("{}:{name} {:016x}", s["id"].as_str().unwrap(), fnv(&st.into_surface().pixels));
        }
    }
}
