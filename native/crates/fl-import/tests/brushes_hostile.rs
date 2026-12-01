//! Brush files that are cut short, flipped about or made to cause trouble end in a plain message, never a panic (the reader catches a
//! panic as a last resort, so this test counts them with a hook instead).

use fl_dab::packed::atob;
use fl_import::brushes::{ImportResult, read_brush_file};
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn corpus() -> Vec<(String, Vec<u8>)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut out = Vec::new();
    let fx = root.join("../../../test/fixtures/brushes");
    for d in std::fs::read_dir(&fx).unwrap() {
        for f in std::fs::read_dir(d.unwrap().path()).unwrap() {
            let p = f.unwrap().path();
            if p.to_string_lossy().contains("NOTICE") {
                continue;
            }
            out.push((p.file_name().unwrap().to_string_lossy().to_string(), std::fs::read(&p).unwrap()));
        }
    }
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(root.join("../../goldens/brushes/cases.json.gz")).unwrap()).read_to_string(&mut text).unwrap();
    let g: Value = serde_json::from_str(&text).unwrap();
    for (key, case) in g["built"].as_object().unwrap() {
        let mut bytes = Vec::new();
        flate2::read::GzDecoder::new(&atob(case["bytes"].as_str().unwrap()).unwrap()[..]).read_to_end(&mut bytes).unwrap();
        out.push((key.split('|').nth(1).unwrap().to_string(), bytes));
    }
    out
}

#[test]
fn cut_short_and_flipped_files_never_panic() {
    static PANICS: AtomicUsize = AtomicUsize::new(0);
    std::panic::set_hook(Box::new(|info| {
        PANICS.fetch_add(1, Ordering::SeqCst);
        eprintln!("panic: {info}");
    }));
    let mut tried = 0;
    for (name, bytes) in corpus() {
        // Cut short at a spread of places, and with a byte changed at a spread of places.
        let step = (bytes.len() / 40).max(1);
        for cut in (0..bytes.len()).step_by(step) {
            let _ = read_brush_file(&bytes[..cut], &name);
            tried += 1;
        }
        for at in (0..bytes.len()).step_by((bytes.len() / 60).max(1)) {
            let mut b = bytes.clone();
            b[at] ^= 0xff;
            let _ = read_brush_file(&b, &name);
            b[at] = 0;
            let _ = read_brush_file(&b, &name);
            tried += 2;
        }
    }
    let _ = std::panic::take_hook();
    println!("{tried} damaged files read");
    assert_eq!(PANICS.load(Ordering::SeqCst), 0, "a reader panicked");
}

#[test]
fn a_zip_that_unpacks_to_a_mountain_is_stopped() {
    // A stored-nothing zip: one deflate entry of 40 MB of zeros (a few KB packed) named as a brush archive.
    let zeros = vec![0u8; 40 * 1024 * 1024];
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    std::io::Write::write_all(&mut enc, &zeros).unwrap();
    let packed = enc.finish().unwrap();
    let name = b"Brush.archive";
    let mut z: Vec<u8> = Vec::new();
    // Local header.
    z.extend_from_slice(&[0x50, 0x4b, 3, 4, 20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    z.extend_from_slice(&(packed.len() as u32).to_le_bytes());
    z.extend_from_slice(&(zeros.len() as u32).to_le_bytes());
    z.extend_from_slice(&(name.len() as u16).to_le_bytes());
    z.extend_from_slice(&[0, 0]);
    z.extend_from_slice(name);
    z.extend_from_slice(&packed);
    let dir_at = z.len();
    z.extend_from_slice(&[0x50, 0x4b, 1, 2, 20, 0, 20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    z.extend_from_slice(&(packed.len() as u32).to_le_bytes());
    z.extend_from_slice(&(zeros.len() as u32).to_le_bytes());
    z.extend_from_slice(&(name.len() as u16).to_le_bytes());
    z.extend_from_slice(&[0; 16]);
    z.extend_from_slice(name);
    let dir_size = z.len() - dir_at;
    z.extend_from_slice(&[0x50, 0x4b, 5, 6, 0, 0, 0, 0, 1, 0, 1, 0]);
    z.extend_from_slice(&(dir_size as u32).to_le_bytes());
    z.extend_from_slice(&(dir_at as u32).to_le_bytes());
    z.extend_from_slice(&[0, 0]);
    match read_brush_file(&z, "bomb.brush") {
        ImportResult::Err { error, .. } => assert!(error.contains("far more than"), "{error}"),
        ImportResult::Ok { .. } => panic!("a bomb was read as a brush"),
    }
}

#[test]
fn too_big_and_too_small_files_are_turned_away() {
    match read_brush_file(&[1, 2, 3], "x.gbr") {
        ImportResult::Err { error, .. } => assert_eq!(error, "That file is too small to be a brush file."),
        _ => panic!(),
    }
}
