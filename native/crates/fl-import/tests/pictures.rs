//! The picture readers against the repo's real fixtures (`test/fixtures/gif`, `apng`): files made by Pillow, ImageMagick and ffmpeg, with
//! what Pillow's own reader says each frame looks like beside them.

use fl_import::picture::*;
use serde_json::Value;
use std::path::PathBuf;

fn dir(d: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../test/fixtures").join(d)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn want(d: &str, name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(dir(d).join(format!("{name}.expected.json"))).unwrap()).unwrap()
}

/// Opaque pixels exactly (a soft pixel may differ by `soft`), see-through ones by being see-through; `tol` allows a decoder to differ.
fn compare(name: &str, got: &Picture, e: &Value, alpha_tol: i32, colour_tol: i32, delays: bool) {
    assert_eq!((got.width as u64, got.height as u64), (e["width"].as_u64().unwrap(), e["height"].as_u64().unwrap()), "{name}: size");
    let frames = e["frames"].as_array().unwrap();
    assert_eq!(got.frames.len(), frames.len(), "{name}: frame count");
    for (i, f) in got.frames.iter().enumerate() {
        if delays {
            assert_eq!(f.delay.unwrap_or(0.0), frames[i]["delay"].as_f64().unwrap(), "{name}: delay {i}");
        }
        let b = frames[i]["rgba"].as_str().unwrap();
        assert_eq!(hex(&f.pixels).len(), b.len(), "{name} frame {i}: length");
        for p in 0..f.pixels.len() / 4 {
            let a = &f.pixels[p * 4..p * 4 + 4];
            let w: Vec<u8> = (0..4).map(|k| u8::from_str_radix(&b[p * 8 + k * 2..p * 8 + k * 2 + 2], 16).unwrap()).collect();
            assert!((a[3] as i32 - w[3] as i32).abs() <= alpha_tol, "{name} frame {i} pixel {p} alpha {} vs {}", a[3], w[3]);
            if a[3] == 255 && w[3] == 255 {
                for k in 0..3 {
                    assert!((a[k] as i32 - w[k] as i32).abs() <= colour_tol, "{name} frame {i} pixel {p} channel {k}: {} vs {}", a[k], w[k]);
                }
            }
        }
    }
}

#[test]
fn gifs_match_pillow_frame_for_frame() {
    for name in ["disposal", "solid", "interlaced", "ffmpeg"] {
        let bytes = std::fs::read(dir("gif").join(format!("{name}.gif"))).unwrap();
        let g = decode_gif(&bytes).unwrap();
        compare(name, &g, &want("gif", name), 0, 0, true);
    }
    let g = decode_gif(&std::fs::read(dir("gif").join("disposal.gif")).unwrap()).unwrap();
    assert_eq!(g.loops, Some(3));
    assert_eq!(g.frames.iter().map(|f| f.delay.unwrap()).collect::<Vec<_>>(), vec![20.0, 50.0, 100.0, 30.0]);
    let solid = decode_gif(&std::fs::read(dir("gif").join("solid.gif")).unwrap()).unwrap();
    assert_eq!(solid.frames.iter().map(|f| f.delay.unwrap()).collect::<Vec<_>>(), vec![100.0, 100.0, 200.0]);
    assert_eq!(solid.loops, Some(0));
}

#[test]
fn animated_pngs_match_pillow_frame_for_frame() {
    for name in ["blocks", "dispose", "hidden", "ffmpeg"] {
        let bytes = std::fs::read(dir("apng").join(format!("{name}.png"))).unwrap();
        assert!(is_apng(&bytes), "{name}");
        let a = decode_apng(&bytes).unwrap();
        compare(name, &a, &want("apng", name), 1, 0, true);
    }
    assert_eq!(decode_apng(&std::fs::read(dir("apng").join("blocks.png")).unwrap()).unwrap().loops, Some(2));
    assert_eq!(decode_apng(&std::fs::read(dir("apng").join("dispose.png")).unwrap()).unwrap().loops, Some(0));
    let h = decode_apng(&std::fs::read(dir("apng").join("hidden.png")).unwrap()).unwrap();
    assert_eq!(h.frames.len(), 3);
    assert_eq!(h.frames[0].pixels[3], 255);
    assert_eq!(h.frames[0].pixels[5 * 4 + 3], 0);
    assert_eq!(apng_delay_ms(1, 10), 100.0);
    assert_eq!(apng_delay_ms(0, 0), 100.0);
    assert_eq!(apng_delay_ms(5, 0), 50.0);
}

#[test]
fn interlaced_pngs_read_as_still_pictures_the_same_as_pillow_reads_them() {
    for name in ["interlaced-rgba", "interlaced-pal", "interlaced-mono"] {
        let bytes = std::fs::read(dir("apng").join(format!("{name}.png"))).unwrap();
        let p = decode_picture(&bytes).unwrap();
        compare(name, &p, &want("apng", name), 0, 0, false);
    }
    let a = decode_picture(&std::fs::read(dir("apng").join("interlaced-gray16.png")).unwrap()).unwrap();
    let b = decode_picture(&std::fs::read(dir("apng").join("plain-gray16.png")).unwrap()).unwrap();
    assert_eq!(a.frames[0].pixels, b.frames[0].pixels);
    let i = decode_picture(&std::fs::read(dir("apng").join("interlaced.png")).unwrap()).unwrap();
    compare("interlaced", &i, &want("apng", "interlaced"), 1, 0, false);
}

#[test]
fn webp_stills_and_animations_read_within_a_small_tolerance_of_libwebp() {
    // The decoder here is not libwebp: a lossy picture may differ by a few levels in a colour, a lossless one must not.
    let bytes = std::fs::read(dir("apng").join("blocks.webp")).unwrap();
    let p = decode_picture(&bytes).unwrap();
    compare("blocks-webp", &p, &want("apng", "blocks-webp"), 0, 0, false);
    let bytes = std::fs::read(dir("apng").join("lossy.webp")).unwrap();
    let p = decode_picture(&bytes).unwrap();
    compare("lossy-webp", &p, &want("apng", "lossy-webp"), 2, 6, false);
}

#[test]
fn jpeg_reads_within_a_small_tolerance_of_what_was_written() {
    let (w, h) = (24usize, 16usize);
    let mut rgb = Vec::new();
    for y in 0..h {
        for x in 0..w {
            rgb.extend_from_slice(&[(x * 10) as u8, (y * 15) as u8, 128]);
        }
    }
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 95).encode(&rgb, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).unwrap();
    let p = decode_picture(&out).unwrap();
    assert_eq!((p.width, p.height, p.frames.len()), (w, h, 1));
    for i in 0..w * h {
        for k in 0..3 {
            assert!((p.frames[0].pixels[i * 4 + k] as i32 - rgb[i * 3 + k] as i32).abs() <= 12, "pixel {i} channel {k}");
        }
        assert_eq!(p.frames[0].pixels[i * 4 + 3], 255);
    }
}

#[test]
fn something_that_is_not_a_picture_says_so() {
    assert_eq!(decode_picture(b"hello there, not a picture").unwrap_err().0, "Frameling could not read that picture. It may be damaged, or not a picture.");
    assert_eq!(decode_gif(b"GIF89a12").unwrap_err().0, "That GIF is cut off before its picture starts.");
}
