//! Holds the Rust port of polygon-clipping to the reference outputs in native/goldens/geom/clip: every case is run and
//! must give the very same MultiPolygon (every ring, every vertex, same starting vertex, exact f64 equality), or the
//! same failure when the package threw. Regenerate the goldens with
//! `NATIVE_GOLDENS=1 npx vitest run test/native/geom-clip.gen.test.ts`.

use fl_geom::clip::{self, MultiPolygon, Op};
use serde_json::Value;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/geom/clip")
}

fn geom(v: &Value) -> MultiPolygon {
    v.as_array()
        .unwrap()
        .iter()
        .map(|poly| poly.as_array().unwrap().iter().map(|ring| ring.as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()]).collect()).collect())
        .collect()
}

/// A description of the first difference, or None when the two are identical.
fn first_diff(got: &MultiPolygon, want: &MultiPolygon) -> Option<String> {
    if got.len() != want.len() {
        return Some(format!("polygon count: rust {} vs golden {}", got.len(), want.len()));
    }
    for (pi, (g, w)) in got.iter().zip(want).enumerate() {
        if g.len() != w.len() {
            return Some(format!("poly {pi}: ring count rust {} vs golden {}", g.len(), w.len()));
        }
        for (ri, (gr, wr)) in g.iter().zip(w).enumerate() {
            if gr.len() != wr.len() {
                return Some(format!("poly {pi} ring {ri}: vertex count rust {} vs golden {}", gr.len(), wr.len()));
            }
            for (vi, (gv, wv)) in gr.iter().zip(wr).enumerate() {
                if gv[0] != wv[0] || gv[1] != wv[1] {
                    return Some(format!("poly {pi} ring {ri} vertex {vi}: rust {gv:?} vs golden {wv:?}"));
                }
            }
        }
    }
    None
}

#[test]
fn clip_matches_polygon_clipping() {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir()).expect("goldens/geom/clip is missing: run the generator").map(|e| e.unwrap().path()).filter(|p| p.to_string_lossy().ends_with(".json.gz")).collect();
    files.sort();
    assert!(!files.is_empty(), "no golden files");
    let mut total = 0;
    let mut errors_matched = 0;
    let mut failures: Vec<String> = Vec::new();
    for file in &files {
        let cases: Vec<Value> = {
            use std::io::Read;
            let mut text = String::new();
            flate2::read::GzDecoder::new(std::fs::File::open(file).unwrap()).read_to_string(&mut text).unwrap();
            serde_json::from_str(&text).unwrap()
        };
        for case in &cases {
            total += 1;
            let name = case["name"].as_str().unwrap();
            let op = match case["op"].as_str().unwrap() {
                "union" => Op::Union,
                "intersection" => Op::Intersection,
                "xor" => Op::Xor,
                "difference" => Op::Difference,
                o => panic!("unknown op {o}"),
            };
            let args: Vec<MultiPolygon> = case["args"].as_array().unwrap().iter().map(geom).collect();
            let got = clip::run(op, &args[0], &args[1..]);
            let tag = format!("{}: {name}", file.file_name().unwrap().to_string_lossy());
            if case.get("error").is_some() {
                match got {
                    Err(_) => errors_matched += 1,
                    Ok(_) => failures.push(format!("{tag}: golden threw, rust returned a result")),
                }
                continue;
            }
            let want = geom(&case["out"]);
            match got {
                Err(e) => failures.push(format!("{tag}: rust failed ({e}), golden returned a result")),
                Ok(g) => {
                    if let Some(d) = first_diff(&g, &want) {
                        failures.push(format!("{tag}: {d}"));
                    }
                }
            }
        }
    }
    eprintln!("clip goldens: {total} cases, {errors_matched} where the package throws and so does the port, {} mismatches", failures.len());
    if !failures.is_empty() {
        for f in failures.iter().take(25) {
            eprintln!("  {f}");
        }
        panic!("{} of {total} cases differ from polygon-clipping", failures.len());
    }
}

#[test]
fn two_squares_union_and_failure_cases() {
    let sq = |x: f64, y: f64, s: f64| -> MultiPolygon { vec![vec![vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s], [x, y]]]] };
    let u = clip::union(&sq(0.0, 0.0, 10.0), &[sq(5.0, 5.0, 10.0)]).unwrap();
    assert_eq!(u.len(), 1);
    assert_eq!(u[0].len(), 1);
    assert_eq!(u[0][0].len(), 9);
    assert_eq!(u[0][0].first(), u[0][0].last());
    // a ring with no points is refused, as the package refuses it
    assert!(clip::union(&vec![vec![vec![]]], &[]).is_err());
    // nothing in, nothing out
    assert_eq!(clip::union(&vec![], &[]).unwrap(), Vec::<Vec<Vec<[f64; 2]>>>::new());
}
