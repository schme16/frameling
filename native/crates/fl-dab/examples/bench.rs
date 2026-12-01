//! How long the engine takes for a long fast stroke with a big soft brush on a big page, one 60 Hz frame of pen events at a time:
//! `cargo run --release -p fl-dab --example bench -- native/scripts/dab-demo/perf-4k.json` (made by `make.cjs`). No window, no card.

use fl_dab::dynamics::Sense;
use fl_dab::path::Pt;
use fl_dab::soft::EdgeMode;
use fl_dab::spec::DabBrush;
use fl_dab::stroke::{BufferSurface, DabParams, DabStroke};
use serde_json::Value;
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).expect("a script from make.cjs");
    let s: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (w, h) = (s["doc"]["width"].as_f64().unwrap() as usize, s["doc"]["height"].as_f64().unwrap() as usize);
    let brush = DabBrush::clean(&s["brush"]);
    let pts: Vec<[f64; 3]> = s["strokes"][0]["path"].as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap(), p[2].as_f64().unwrap()]).collect();
    let speed = s["strokes"][0]["speed"].as_f64().unwrap();
    // The pen's samples every 4 ms along the path at `speed` pixels a millisecond.
    let seg: Vec<f64> = pts.windows(2).map(|q| (q[1][0] - q[0][0]).hypot(q[1][1] - q[0][1])).collect();
    let total: f64 = seg.iter().sum();
    let at = |mut d: f64| {
        for (i, l) in seg.iter().enumerate() {
            if d <= *l || i == seg.len() - 1 {
                let k = (d / l).clamp(0.0, 1.0);
                return [pts[i][0] + (pts[i + 1][0] - pts[i][0]) * k, pts[i][1] + (pts[i + 1][1] - pts[i][1]) * k, pts[i][2] + (pts[i + 1][2] - pts[i][2]) * k];
            }
            d -= l;
        }
        pts[pts.len() - 1]
    };
    let mut p = DabParams::new(brush.clone(), [0x3b, 0x6f, 0xd8, 255], EdgeMode::Smooth);
    p.seed = Some(1.0);
    let t0 = Instant::now();
    let surface = BufferSurface::new(vec![255; w * h * 4], w, h);
    println!("page of {w} x {h} made in {:.1} ms", t0.elapsed().as_secs_f64() * 1000.0);
    let mut stroke = DabStroke::new(surface, p);
    let (mut frames, mut t, mut ms_in_frame) = (Vec::new(), 0.0, 0.0);
    let dur = total / speed;
    let mut next_frame = 1000.0 / 60.0;
    while t < dur {
        let q = at(t * speed);
        let sense = Sense { pressure: Some(q[2]), speed: Some(0.6), ..Sense::default() };
        let t1 = Instant::now();
        stroke.move_to(Pt { x: q[0], y: q[1] }, brush.size, brush.flow, &sense);
        ms_in_frame += t1.elapsed().as_secs_f64() * 1000.0;
        t += 4.0;
        if t >= next_frame {
            frames.push(ms_in_frame);
            ms_in_frame = 0.0;
            next_frame += 1000.0 / 60.0;
        }
    }
    let t1 = Instant::now();
    stroke.finish();
    let fin = t1.elapsed().as_secs_f64() * 1000.0;
    frames.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let q = |k: f64| frames[((frames.len() - 1) as f64 * k) as usize];
    println!("{} frames of events ({:.0} px of line in {:.0} ms): engine time per frame: median {:.2} ms, p95 {:.2} ms, max {:.2} ms; finish {:.2} ms", frames.len(), total, dur, q(0.5), q(0.95), q(1.0), fin);
}
