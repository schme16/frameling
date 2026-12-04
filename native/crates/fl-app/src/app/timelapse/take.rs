//! Taking one picture (`takePicture`/`draw` in `src/timelapse/recorder.ts`): the drawing at the frame being looked at, drawn into the
//! session's box (letterboxed when its size has changed since the first picture), fingerprinted so a change nobody can see makes no
//! picture, and kept as a lossy WebP. Runs on a worker thread; it only reads the copy it is given.

use crate::app::files::snapshot::Snapshot;
use fl_export::run::{draw_frames, Progress, RunCtx};
use fl_export::settings::{ExportSettings, RangeKind};
use fl_export::timelapse::{fit_in_box, pixel_hash, picture_box};
use std::sync::atomic::AtomicBool;

/// What one go at a picture came to.
pub struct Taken {
    /// The size of every picture of the session (worked out from the first).
    pub size: (u32, u32),
    pub hash: u32,
    /// The WebP, or None when nothing that shows has changed.
    pub webp: Option<Vec<u8>>,
}

fn page_colour(doc: &serde_json::Value) -> [u8; 4] {
    let hex = doc.get("background").and_then(|b| b.as_str()).and_then(|s| s.strip_prefix('#'));
    let p = |i: usize, len: usize| hex.and_then(|h| h.get(i..i + len)).and_then(|t| u8::from_str_radix(t, 16).ok());
    match hex.map(str::len) {
        Some(6) => [p(0, 2).unwrap_or(255), p(2, 2).unwrap_or(255), p(4, 2).unwrap_or(255), 255],
        Some(3) => [p(0, 1).map_or(255, |v| v * 17), p(1, 1).map_or(255, |v| v * 17), p(2, 1).map_or(255, |v| v * 17), 255],
        _ => [255, 255, 255, 255],
    }
}

pub fn take(snap: &Snapshot, size: Option<(u32, u32)>, last_hash: Option<u32>) -> Result<Taken, String> {
    let (dw, dh) = (fl_doc::jv::f_or(&snap.doc, "width", 1.0), fl_doc::jv::f_or(&snap.doc, "height", 1.0));
    let size = size.unwrap_or_else(|| {
        let b = picture_box(dw, dh);
        (b.width, b.height)
    });
    let fit = fit_in_box(dw, dh, size.0 as f64, size.1 as f64);
    let st = ExportSettings { format: "png".into(), range: RangeKind::Frame, scale: fit.scale, transparent: false, ..Default::default() };
    let cancel = AtomicBool::new(false);
    let none = |_: Progress| {};
    let ctx = RunCtx { doc: &snap.doc, blobs: &snap.blobs, settings: &st, current_frame: snap.frame.max(0.0) as usize, cancel: &cancel, progress: &none, threads: 2 };
    let (_, mut frames) = draw_frames(&ctx).map_err(|e| match e {
        fl_export::run::Stop::Problem(p) => p,
        fl_export::run::Stop::Cancelled => "stopped".into(),
    })?;
    let f = frames.pop().ok_or("nothing was drawn")?;
    let rgba = if (f.width, f.height) == size {
        f.rgba
    } else {
        // A different size from the first picture: placed in the middle of the box.
        let bg = page_colour(&snap.doc);
        let mut out: Vec<u8> = bg.iter().copied().cycle().take(size.0 as usize * size.1 as usize * 4).collect();
        let (ox, oy) = (fit.x.round() as i64, fit.y.round() as i64);
        for y in 0..f.height as i64 {
            let ty = y + oy;
            if ty < 0 || ty >= size.1 as i64 {
                continue;
            }
            for x in 0..f.width as i64 {
                let tx = x + ox;
                if tx < 0 || tx >= size.0 as i64 {
                    continue;
                }
                let (s, d) = (((y * f.width as i64 + x) * 4) as usize, ((ty * size.0 as i64 + tx) * 4) as usize);
                out[d..d + 4].copy_from_slice(&f.rgba[s..s + 4]);
            }
        }
        out
    };
    let hash = pixel_hash(&rgba);
    if Some(hash) == last_hash {
        return Ok(Taken { size, hash, webp: None });
    }
    let img = fl_render::golden::Image { width: size.0, height: size.1, rgba };
    let webp = fl_export::stills::encode_webp_still(&img, 80, false).map_err(|e| e.to_string())?;
    Ok(Taken { size, hash, webp: Some(webp) })
}
