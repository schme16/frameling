//! Ink in progress: what a live review sends while the sharer's pen is still down, so a reviewer sees each mark grow as it is drawn
//! (`src/popout/ink.ts`, `mirror.ts` and `pace.ts` are today's). Two things live here and nothing of the drawing itself: how often
//! a message may go (`InkPace`), and how the rows of a pixel brush's stroke are packed to go down the link (`pack_rects`).
//!
//! What is said about shapes (vector strokes, shapes being dragged, a half-done move or rub-out) is plain JSON, read in the app; this
//! file only keeps the pace and the pixels.

use serde_json::{Value, json};
use std::io::{Read, Write};

/// The fewest milliseconds between two messages about the same stroke: 25 a second is smooth to look at and far under what a link takes.
pub const MIN_GAP_MS: f64 = 40.0;
/// About how much a stroke may send each second (bytes as they go down the link, after packing). A big message earns itself a longer wait.
pub const BYTES_PER_SEC: f64 = 192.0 * 1024.0;
/// The longest a message can make the next one wait. A stroke is never more than this far behind, however much there is to say.
pub const MAX_GAP_MS: f64 = 400.0;
/// The biggest message sent at all (a packed frame is at most `live::LIVE_MAX`). A bigger one waits for the stroke to land as a patch.
pub const MAX_MESSAGE: usize = 56 * 1024;

/// Decides when the next message about a stroke in progress may go. Pure: it is told the time, so it is tested without waiting.
#[derive(Clone, Debug, Default)]
pub struct InkPace {
    /// When a message may next go (ms on the caller's clock); None means right now.
    next_ms: Option<f64>,
}

impl InkPace {
    pub fn new() -> InkPace {
        InkPace::default()
    }

    /// Whether a message may go at `now_ms`.
    pub fn ready(&self, now_ms: f64) -> bool {
        self.next_ms.is_none_or(|t| now_ms >= t)
    }

    /// How long until it may, in ms (0 when it may now).
    pub fn wait_ms(&self, now_ms: f64) -> f64 {
        self.next_ms.map_or(0.0, |t| (t - now_ms).max(0.0))
    }

    /// A message of `bytes` went at `now_ms`: the next waits at least `MIN_GAP_MS`, and longer for a big one.
    pub fn sent(&mut self, now_ms: f64, bytes: usize) {
        let by_size = bytes as f64 / BYTES_PER_SEC * 1000.0;
        self.next_ms = Some(now_ms + by_size.clamp(MIN_GAP_MS, MAX_GAP_MS));
    }

    /// A new stroke starts: its first message goes at once, so the line starts growing under the pen and not a beat after.
    pub fn restart(&mut self) {
        self.next_ms = None;
    }
}

// ----------------------------------------------------------------------------------------------------------------- pixels

/// The most pixels one rectangle may hold, and the most across the grid they are placed on: a message that claims more is not believed.
pub const MAX_RECT_PIXELS: usize = 256 * 256;
pub const MAX_GRID: u32 = 1 << 15;
/// The most rectangles in one message.
pub const MAX_RECTS: usize = 4096;

/// One block of a stroke's own picture: where it sits on the layer's pixel grid and its pixels (premultiplied RGBA, row by row).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// What a pixel message says about the stroke besides the blocks.
#[derive(Clone, Debug, PartialEq)]
pub struct PixHead {
    /// Which stroke (the sharer counts them), so a message from one that is over is not taken for the next.
    pub g: u64,
    /// The frame it is on.
    pub f: f64,
    /// Document pixels to a pixel of the grid.
    pub ps: f64,
    /// The grid's size.
    pub w: u32,
    pub h: u32,
    /// The drawing the blocks replace, when the stroke shows the whole drawing (the pencil, the eraser): it is left off the page meanwhile.
    pub hide: Option<String>,
}

/// A message's frame bytes: a four byte length and the header as JSON, then every block's pixels deflated together.
pub fn pack_rects(head: &PixHead, rects: &[Rect]) -> Vec<u8> {
    let r: Vec<Value> = rects.iter().map(|r| json!([r.x, r.y, r.w, r.h])).collect();
    let mut h = json!({"g": head.g, "f": head.f, "ps": head.ps, "w": head.w, "h": head.h, "r": r});
    if let Some(id) = &head.hide {
        h["hide"] = json!(id);
    }
    let h = serde_json::to_vec(&h).unwrap_or_default();
    let mut out = (h.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(&h);
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    for r in rects {
        let _ = e.write_all(&r.rgba);
    }
    out.extend(e.finish().unwrap_or_default());
    out
}

/// The other end: None for anything that is not a well made message (it is dropped, and the stroke carries on without it).
pub fn unpack_rects(b: &[u8]) -> Option<(PixHead, Vec<Rect>)> {
    let hl = u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize;
    let h: Value = serde_json::from_slice(b.get(4..4 + hl)?).ok()?;
    let head = PixHead {
        g: h.get("g")?.as_u64()?,
        f: h.get("f").and_then(Value::as_f64).unwrap_or(0.0),
        ps: h.get("ps")?.as_f64().filter(|p| p.is_finite() && *p > 0.0)?,
        w: u32::try_from(h.get("w")?.as_u64()?).ok().filter(|w| (1..=MAX_GRID).contains(w))?,
        h: u32::try_from(h.get("h")?.as_u64()?).ok().filter(|w| (1..=MAX_GRID).contains(w))?,
        hide: h.get("hide").and_then(Value::as_str).map(str::to_string),
    };
    let list = h.get("r")?.as_array()?;
    if list.len() > MAX_RECTS {
        return None;
    }
    let mut spec = Vec::with_capacity(list.len());
    let mut total = 0usize;
    for r in list {
        let a = r.as_array()?;
        let n = |i: usize| a.get(i).and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok());
        let (x, y, w, hh) = (n(0)?, n(1)?, n(2)?, n(3)?);
        if w == 0 || hh == 0 || w as usize * hh as usize > MAX_RECT_PIXELS || x.checked_add(w)? > head.w || y.checked_add(hh)? > head.h {
            return None;
        }
        total += w as usize * hh as usize * 4;
        spec.push((x, y, w, hh));
    }
    let mut raw = Vec::with_capacity(total);
    flate2::read::DeflateDecoder::new(b.get(4 + hl..)?).take(total as u64 + 1).read_to_end(&mut raw).ok()?;
    if raw.len() != total {
        return None;
    }
    let mut at = 0;
    let rects = spec
        .into_iter()
        .map(|(x, y, w, h)| {
            let n = w as usize * h as usize * 4;
            let r = Rect { x, y, w, h, rgba: raw[at..at + n].to_vec() };
            at += n;
            r
        })
        .collect();
    Some((head, rects))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pace_is_quick_for_small_messages_and_slower_for_big_ones() {
        let mut p = InkPace::new();
        assert!(p.ready(0.0));
        p.sent(0.0, 500);
        assert!(!p.ready(39.0));
        assert!(p.ready(40.0));
        p.sent(100.0, 96 * 1024);
        // 96 KB at 192 KB a second is half a second, held to the cap.
        assert!(!p.ready(100.0 + 399.0));
        assert!(p.ready(100.0 + MAX_GAP_MS));
        p.restart();
        assert!(p.ready(0.0));
    }

    #[test]
    fn a_stroke_sent_for_a_second_is_far_under_the_link() {
        let mut p = InkPace::new();
        let (mut now, mut sent) = (0.0, 0);
        while now < 1000.0 {
            if p.ready(now) {
                p.sent(now, 4000);
                sent += 1;
            }
            now += 1.0;
        }
        assert!((20..=26).contains(&sent), "{sent} messages in a second");
    }

    fn rect(x: u32, y: u32, w: u32, h: u32, v: u8) -> Rect {
        Rect { x, y, w, h, rgba: (0..w * h * 4).map(|i| (i as u8).wrapping_add(v)).collect() }
    }

    #[test]
    fn pixels_pack_and_unpack() {
        let head = PixHead { g: 7, f: 3.0, ps: 4.0, w: 512, h: 300, hide: Some("d1".into()) };
        let rects = vec![rect(0, 0, 10, 5, 1), rect(300, 20, 7, 7, 9)];
        let (h, r) = unpack_rects(&pack_rects(&head, &rects)).unwrap();
        assert_eq!(h, head);
        assert_eq!(r, rects);
    }

    #[test]
    fn odd_pixel_messages_are_dropped() {
        let head = PixHead { g: 1, f: 0.0, ps: 1.0, w: 64, h: 64, hide: None };
        let good = pack_rects(&head, &[rect(0, 0, 4, 4, 0)]);
        assert!(unpack_rects(&good).is_some());
        assert!(unpack_rects(&good[..good.len() - 3]).is_none());
        assert!(unpack_rects(&[0, 0, 0, 9]).is_none());
        // A block off the grid, and one too big to be a tile.
        assert!(unpack_rects(&pack_rects(&head, &[rect(62, 0, 4, 4, 0)])).is_none());
        let big = PixHead { w: 4000, h: 4000, ..head.clone() };
        assert!(unpack_rects(&pack_rects(&big, &[rect(0, 0, 300, 300, 0)])).is_none());
        // Pixels that do not add up to the blocks.
        let mut short = pack_rects(&head, &[rect(0, 0, 4, 4, 0)]);
        short.truncate(short.len() - 1);
        assert!(unpack_rects(&short).is_none());
    }
}
