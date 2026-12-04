//! Reference pictures on the editing canvas (`src/reference/paint.ts`): a JPG or PNG put behind the drawing to trace or copy from. Only the
//! canvas asks for these: the scene that exports use never draws them, so a reference can't leak into a file. A layer's picture is the one
//! shot that starts at or before the frame (and has not run out), placed by its own x, y, scale and turn, and shown at the layer's fade.

use crate::pixels::Bitmap;
use crate::scene::{Op, View};
use fl_format::blobs::{Blobs, Bytes};
use kurbo::Affine;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use vello::peniko::BlendMode;

/// The most decoded pixels kept at once (4 bytes each): the least recently used picture is let go first.
pub const PICTURE_BUDGET_PIXELS: u64 = 120_000_000;

struct Entry {
    /// The bytes it was decoded from, held so their address stays this picture's.
    _bytes: Bytes,
    bitmap: Option<Arc<Bitmap>>,
    used: u64,
}

thread_local! {
    static CACHE: RefCell<(HashMap<usize, Entry>, u64)> = RefCell::new((HashMap::new(), 0));
}

/// A picture's pixels, straight RGBA, from the bytes of a JPG or PNG. None when they can't be read.
pub fn decode_reference(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if bytes.len() > 8 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] {
        let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut r = dec.read_info().ok()?;
        let mut buf = vec![0u8; r.output_buffer_size()?];
        let info = r.next_frame(&mut buf).ok()?;
        let n = (info.width * info.height) as usize;
        let src = &buf[..info.buffer_size()];
        let mut out = Vec::with_capacity(n * 4);
        match info.color_type {
            png::ColorType::Rgba => out.extend_from_slice(src),
            png::ColorType::Rgb => src.chunks_exact(3).for_each(|p| out.extend_from_slice(&[p[0], p[1], p[2], 255])),
            png::ColorType::Grayscale => src.iter().for_each(|g| out.extend_from_slice(&[*g, *g, *g, 255])),
            png::ColorType::GrayscaleAlpha => src.chunks_exact(2).for_each(|p| out.extend_from_slice(&[p[0], p[0], p[0], p[1]])),
            png::ColorType::Indexed => return None,
        }
        return Some((info.width, info.height, out));
    }
    use zune_jpeg::zune_core::{colorspace::ColorSpace, options::DecoderOptions};
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut dec = zune_jpeg::JpegDecoder::new_with_options(zune_jpeg::zune_core::bytestream::ZCursor::new(bytes), opts);
    let px = dec.decode().ok()?;
    let info = dec.info()?;
    Some((info.width as u32, info.height as u32, px))
}

/// The decoded picture for these bytes, decoded once and kept (up to the budget).
fn bitmap_for(bytes: &Bytes) -> Option<Arc<Bitmap>> {
    CACHE.with(|c| {
        let (map, clock) = &mut *c.borrow_mut();
        *clock += 1;
        let key = Arc::as_ptr(bytes) as usize;
        let now = *clock;
        let e = map.entry(key).or_insert_with(|| Entry { _bytes: bytes.clone(), bitmap: decode_reference(bytes).map(|(w, h, px)| Arc::new(Bitmap::new(w, h, px))), used: now });
        e.used = now;
        let got = e.bitmap.clone();
        let mut total: u64 = map.values().filter_map(|e| e.bitmap.as_ref()).map(|b| b.width as u64 * b.height as u64).sum();
        if total > PICTURE_BUDGET_PIXELS {
            let mut order: Vec<(u64, usize)> = map.iter().map(|(k, e)| (e.used, *k)).collect();
            order.sort();
            for (_, k) in order {
                if total <= PICTURE_BUDGET_PIXELS {
                    break;
                }
                if k == key {
                    continue;
                }
                if let Some(e) = map.remove(&k) {
                    total -= e.bitmap.map(|b| b.width as u64 * b.height as u64).unwrap_or(0);
                }
            }
        }
        got
    })
}

/// The shot of a layer's picture that shows on `frame` (`shotAt`): the last that starts at or before it, unless it has run out.
pub fn shot_at<'a>(picture: &'a Value, frame: f64) -> Option<&'a Value> {
    let mut hit: Option<&Value> = None;
    for s in picture.get("shots")?.as_array()? {
        if s.get("start").and_then(Value::as_f64).unwrap_or(0.0) > frame {
            break;
        }
        hit = Some(s);
    }
    let h = hit?;
    if let Some(len) = h.get("length").and_then(Value::as_f64) {
        if frame >= h.get("start").and_then(Value::as_f64).unwrap_or(0.0) + len {
            return None;
        }
    }
    Some(h)
}

/// The ops for every reference layer of the document on `frame`, back layer first, in `view`.
pub fn reference_ops(doc: &Value, blobs: &Blobs, frame: f64, view: &View) -> Vec<Op> {
    let mut out = Vec::new();
    let Some(layers) = doc.get("layers").and_then(Value::as_array) else { return out };
    let pictures = doc.get("pictures").and_then(Value::as_array);
    let truthy = |l: &Value, k: &str| l.get(k).is_some_and(|v| !matches!(v, Value::Null | Value::Bool(false)));
    for l in layers {
        if !truthy(l, "reference") || !truthy(l, "visible") {
            continue;
        }
        let Some(lp) = l.get("picture").filter(|p| p.is_object()) else { continue };
        let Some(shot) = shot_at(lp, frame) else { continue };
        let id = shot.get("picture").and_then(Value::as_str).unwrap_or("");
        let Some(pic) = pictures.and_then(|ps| ps.iter().find(|p| p.get("id").and_then(Value::as_str) == Some(id))) else { continue };
        let Some(key) = pic.get("data").and_then(|d| d.get("$blob")).and_then(Value::as_str) else { continue };
        let Some(bytes) = blobs.get_shared(key) else { continue };
        let Some(bm) = bitmap_for(bytes) else { continue };
        let f = |k: &str, d: f64| lp.get(k).and_then(Value::as_f64).unwrap_or(d);
        // The picture's middle goes to (x, y), turned and scaled about it.
        let local = Affine::translate((f("x", 0.0), f("y", 0.0))) * Affine::rotate(f("turn", 0.0).to_radians()) * Affine::scale(f("scale", 1.0)) * Affine::translate((-(bm.width as f64) / 2.0, -(bm.height as f64) / 2.0));
        let t = view.transform;
        let transform = Affine::new(t) * local;
        let alpha = l.get("opacity").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.0, 1.0) as f32;
        out.push(Op::PushLayer { clip: None, blend: BlendMode::default(), alpha });
        out.push(Op::Image { image: bm, transform, smooth: true });
        out.push(Op::PopLayer);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_shot_that_shows_is_the_last_to_have_started_unless_it_ran_out() {
        let p = json!({"shots": [{"picture": "a", "start": 0}, {"picture": "b", "start": 5, "length": 3}]});
        assert_eq!(shot_at(&p, 0.0).unwrap()["picture"], "a");
        assert_eq!(shot_at(&p, 4.0).unwrap()["picture"], "a");
        assert_eq!(shot_at(&p, 5.0).unwrap()["picture"], "b");
        assert_eq!(shot_at(&p, 7.0).unwrap()["picture"], "b");
        assert!(shot_at(&p, 8.0).is_none());
        assert!(shot_at(&json!({"shots": [{"picture": "a", "start": 3}]}), 2.0).is_none());
    }

    #[test]
    fn a_reference_picture_is_one_image_op_in_a_layer_at_its_fade() {
        let rgba: Vec<u8> = (0..4 * 3 * 4).map(|i| (i * 7) as u8).collect();
        let mut jpg = Vec::new();
        let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        jpeg_encoder::Encoder::new(&mut jpg, 90).encode(&rgb, 4, 3, jpeg_encoder::ColorType::Rgb).unwrap();
        let mut blobs = Blobs::new();
        blobs.insert("pictures/p1.jpg".into(), jpg);
        let doc = json!({"width": 100, "height": 50, "pictures": [{"id": "p1", "name": "x", "data": {"$blob": "pictures/p1.jpg"}, "mime": "image/jpeg", "width": 4, "height": 3}],
            "layers": [{"id": "l1", "kind": "vector", "visible": true, "opacity": 0.6, "reference": true, "picture": {"x": 50, "y": 25, "scale": 2, "turn": 0, "shots": [{"picture": "p1", "start": 0}]}, "cels": []}]});
        let ops = reference_ops(&doc, &blobs, 0.0, &View { width: 100, height: 50, transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] });
        assert_eq!(ops.len(), 3);
        let Op::PushLayer { alpha, .. } = &ops[0] else { panic!("a layer first") };
        assert!((*alpha - 0.6).abs() < 1e-6);
        let Op::Image { image, transform, smooth } = &ops[1] else { panic!("then the picture") };
        assert_eq!((image.width, image.height, *smooth), (4, 3, true));
        // The picture's middle (2, 1.5) lands on (50, 25).
        let p = *transform * kurbo::Point::new(2.0, 1.5);
        assert!((p.x - 50.0).abs() < 1e-9 && (p.y - 25.0).abs() < 1e-9, "{p:?}");
        // A hidden layer shows nothing, and so does a frame with no shot.
        let mut hidden = doc.clone();
        hidden["layers"][0]["visible"] = json!(false);
        assert!(reference_ops(&hidden, &blobs, 0.0, &View { width: 100, height: 50, transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] }).is_empty());
    }
}
