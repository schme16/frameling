//! The brush file readers (GIMP, Photoshop, Krita, Procreate) held to today's TypeScript (`native/goldens/brushes`): the same brushes as
//! saved JSON, the same notes about what came across and what did not, and the same messages for a file that cannot be read. The
//! sample files are the repo's own (`test/fixtures/brushes`) and a set built by the generator (`test/native/brushImport.gen.test.ts`);
//! the user's own Procreate brushes are checked too when their folder is on this machine (results only, nothing of theirs is kept).

mod common;

use common::first_diff;
use fl_dab::packed::{atob, decode_bytes, unpack_bytes};
use fl_format::load::fnv1a;
use fl_import::brushes::{ImportResult, read_brush_file};
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;

fn goldens(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/brushes").join(name);
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&p).expect("run the generator: NATIVE_GOLDENS=1 npx vitest run test/native/brushImport.gen.test.ts")).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// `UPDATE_BRUSH_GOLDENS=1 cargo test -p fl-import --test brushes` rewrites the expected result of every case that differs to what the
/// native reader gives now, and lists them. For when the native Procreate reader moves on from today's TypeScript on purpose
/// (the lab's measurements, `docs/brush-import.md`): read the list, it should hold only what was meant to change.
fn updating() -> bool {
    std::env::var("UPDATE_BRUSH_GOLDENS").is_ok()
}

fn save_goldens(name: &str, g: &Value) {
    use std::io::Write;
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/brushes").join(name);
    let mut z = flate2::write::GzEncoder::new(std::fs::File::create(&p).unwrap(), flate2::Compression::best());
    z.write_all(serde_json::to_string(g).unwrap().as_bytes()).unwrap();
    z.finish().unwrap();
}

fn gunzip(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(b).read_to_end(&mut out).unwrap();
    out
}

/// The saved JSON with every picture's bytes folded to { n, fnv }, as the generator does.
fn fold(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(fold).collect()),
        Value::Object(o) => {
            if let (Some(w), Some(h), Some(_), Some(cells)) = (o.get("w").and_then(Value::as_u64), o.get("h").and_then(Value::as_u64), o.get("colours"), o.get("cells")) {
                let nums: Vec<String> = match cells {
                    Value::String(s) => unpack_bytes(s, (w * h) as usize).unwrap_or_default().iter().map(|b| b.to_string()).collect(),
                    Value::Array(a) => a.iter().map(|c| c.as_i64().unwrap_or(-1).to_string()).collect(),
                    _ => vec![],
                };
                let mut out = o.clone();
                out.insert("cells".into(), json!({ "n": nums.len(), "fnv": fnv1a(nums.join(",").as_bytes()) }));
                return Value::Object(out);
            }
            if let (Some(side), Some(Value::String(data))) = (o.get("side").and_then(Value::as_u64), o.get("data")) {
                let bytes = decode_bytes(data, (side * side) as usize);
                return json!({ "side": side, "data": { "n": bytes.as_ref().map_or(-1, |b| b.len() as i64), "fnv": bytes.map(|b| fnv1a(&b)).unwrap_or_default() } });
            }
            Value::Object(o.iter().map(|(k, x)| (k.clone(), fold(x))).collect())
        }
        other => other.clone(),
    }
}

fn outcome(bytes: &[u8], name: &str) -> Value {
    match read_brush_file(bytes, name) {
        ImportResult::Err { format, error } => json!({ "ok": false, "format": format.map(|f| f.id()), "error": error }),
        ImportResult::Ok { format, set_name, brushes, notes } => json!({
            "ok": true,
            "format": format.id(),
            "setName": set_name,
            "notes": notes,
            "brushes": brushes.iter().map(|b| json!({ "name": b.name, "dropped": b.dropped, "changed": b.changed, "dab": fold(&b.dab) })).collect::<Vec<_>>(),
        }),
    }
}

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../test/fixtures/brushes")
}

#[test]
fn every_sample_file_reads_the_way_today_reads_it() {
    let mut g = goldens("cases.json.gz");
    let mut moved: Vec<String> = Vec::new();
    let mut n = 0;
    let mut failures: Vec<String> = Vec::new();
    for (path, want) in g["fixtures"].as_object().unwrap() {
        let bytes = std::fs::read(fixtures_dir().join(path)).unwrap();
        let name = path.rsplit('/').next().unwrap();
        let got = outcome(&bytes, name);
        if let Some(d) = first_diff(&got, want, path) {
            failures.push(d);
            moved.push(format!("fixtures|{path}"));
        }
        n += 1;
    }
    assert!(n >= 16, "{n} sample files");
    let built = g["built"].as_object().unwrap();
    for (key, case) in built {
        let file_name = key.split('|').nth(1).unwrap();
        let bytes = gunzip(&atob(case["bytes"].as_str().unwrap()).unwrap());
        if let Some(d) = first_diff(&outcome(&bytes, file_name), &case["result"], key) {
            failures.push(d);
            moved.push(format!("built|{key}"));
        }
        n += 1;
    }
    if updating() && !moved.is_empty() {
        for m in &moved {
            let (kind, key) = m.split_once('|').unwrap();
            let (bytes, name) = if kind == "fixtures" {
                (std::fs::read(fixtures_dir().join(key)).unwrap(), key.rsplit('/').next().unwrap().to_string())
            } else {
                (gunzip(&atob(g["built"][key]["bytes"].as_str().unwrap()).unwrap()), key.split('|').nth(1).unwrap().to_string())
            };
            let got = outcome(&bytes, &name);
            if kind == "fixtures" { g["fixtures"][key] = got } else { g["built"][key]["result"] = got }
            println!("goldens moved: {m}");
        }
        save_goldens("cases.json.gz", &g);
        failures.clear();
    }
    println!("{n} brush files held to today's readers");
    assert!(failures.is_empty(), "{} of {n} differ:\n{}", failures.len(), failures.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn the_users_own_procreate_brushes_read_the_way_today_reads_them() {
    let lab = PathBuf::from("/mnt/109313D2109313D2/projects/frameling-wt/procreate-lab");
    let mut g = goldens("lab.json.gz");
    let mut moved: Vec<String> = Vec::new();
    let mut n = 0;
    let mut failures: Vec<String> = Vec::new();
    for (path, want) in g["files"].as_object().unwrap() {
        let Ok(bytes) = std::fs::read(lab.join(path)) else { continue };
        if fnv1a(&bytes) != want["fnv"].as_str().unwrap() {
            continue;
        }
        let name = path.rsplit('/').next().unwrap();
        if let Some(d) = first_diff(&outcome(&bytes, name), &want["result"], path) {
            failures.push(d);
            moved.push(path.clone());
        }
        n += 1;
    }
    if updating() && !moved.is_empty() {
        for path in &moved {
            let bytes = std::fs::read(lab.join(path)).unwrap();
            g["files"][path]["result"] = outcome(&bytes, path.rsplit('/').next().unwrap());
            println!("lab goldens moved: {path}");
        }
        save_goldens("lab.json.gz", &g);
        failures.clear();
    }
    println!("{n} of the user's brush files held to today's reader");
    assert!(failures.is_empty(), "{} of {n} differ:\n{}", failures.len(), failures.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}
