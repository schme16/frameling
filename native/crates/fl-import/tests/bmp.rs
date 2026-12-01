//! Bitmaps read to the pixels that were written into them (`native/goldens/import/bmp`): every layout the writer in the generator makes.

mod common;

use common::*;
use fl_import::bmp::decode_bmp;
use serde_json::Value;

#[test]
fn every_layout_reads_to_the_pixels_that_went_in() {
    let all: Value = serde_json::from_str(&std::fs::read_to_string(goldens("bmp").join("cases.json")).expect("run the generator: NATIVE_GOLDENS=1 npx vitest run test/native/imports.gen.test.ts")).unwrap();
    for (name, want) in all["cases"].as_object().unwrap() {
        let bytes = std::fs::read(goldens("bmp").join(format!("{name}.bmp"))).unwrap();
        let (w, h, px) = decode_bmp(&bytes).unwrap_or_else(|e| panic!("{name}: {}", e.0));
        assert_eq!((w as u64, h as u64), (want["w"].as_u64().unwrap(), want["h"].as_u64().unwrap()), "{name}: size");
        assert_eq!(px.len() as u64, want["bytes"].as_u64().unwrap(), "{name}: bytes");
        let first: Vec<u64> = px[..8].iter().map(|v| *v as u64).collect();
        let wf: Vec<u64> = want["first"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
        assert_eq!(first, wf, "{name}: first pixels");
        assert_eq!(fl_format::load::fnv1a(&px), want["fnv"].as_str().unwrap(), "{name}: pixels");
    }
}

#[test]
fn what_is_not_a_bitmap_says_so_and_never_crashes() {
    let all: Value = serde_json::from_str(&std::fs::read_to_string(goldens("bmp").join("cases.json")).unwrap()).unwrap();
    for name in all["bad"].as_array().unwrap() {
        let bytes = std::fs::read(goldens("bmp").join(format!("bad-{}.bmp", name.as_str().unwrap()))).unwrap();
        assert!(decode_bmp(&bytes).is_err(), "{name}");
    }
    // Every cut of a good one: an error or a picture, never a panic.
    let good = std::fs::read(goldens("bmp").join("bmp24.bmp")).unwrap();
    for n in 0..good.len() {
        let _ = decode_bmp(&good[..n]);
    }
    for k in 0..good.len() {
        let mut b = good.clone();
        b[k] ^= 0xff;
        let _ = decode_bmp(&b);
    }
}
