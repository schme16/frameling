//! The sharer's stroke in progress, said to the reviewers while the pen is still down (`src/popout/ink.ts`, `mirror.ts`). A vector
//! line, a shape being dragged, a half-done move or rub-out, and every pixel brush (the dab brush, the pixel pencil, soft and dry media)
//! are all the one `Live` the canvas already draws; this reads it, and says it down the link.
//!
//! How it goes: a line or shape is sent whole each time (it is small), a pixel stroke only the rows that changed. A new message goes
//! no faster than `InkPace` allows (25 a second, and slower when a message is big), the newest replaces one still waiting, and what a
//! stroke needs to arrive (a move's setup, the blocks of pixels) is kept in order. When the stroke lands, its end goes with the patch.

use crate::app::draw::dab::session::{Session, TILE};
use crate::app::draw::Live;
use fl_share::ink::{InkPace, PixHead, Rect, pack_rects};
use fl_share::live::{LIVE_MAX, LiveHost};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// What a stroke is, so a different one is told from the same one still going on.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Key {
    Stroke,
    Erased,
    Moved(u64),
    Pixels(usize),
    /// A tile map being painted (not shared live).
    Cells,
}

fn key_of(l: &Live) -> Key {
    match l {
        Live::Stroke(_) | Live::Line(_) => Key::Stroke,
        Live::Erased { .. } => Key::Erased,
        Live::Moved { serial, .. } => Key::Moved(*serial),
        Live::Dab(s) => Key::Pixels(std::rc::Rc::as_ptr(s) as usize),
        Live::Cells { .. } | Live::TextOut { .. } => Key::Cells,
    }
}

pub struct InkOut {
    g: u64,
    key: Option<Key>,
    pace: InkPace,
    /// The picture of the stroke last said, so one that has not changed is not said again.
    said_ver: Option<u64>,
    /// Whether the setup of this move or rub-out has gone.
    setup: bool,
    /// A reviewer was too far behind: the pixels are said again from the start.
    again: bool,
    clock: Instant,
    /// What went, for the tests and the profile: messages and bytes.
    pub messages: u64,
    pub bytes: u64,
}

impl Default for InkOut {
    fn default() -> Self {
        InkOut { g: 0, key: None, pace: InkPace::new(), said_ver: None, setup: false, again: false, clock: Instant::now(), messages: 0, bytes: 0 }
    }
}

impl InkOut {
    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64() * 1000.0
    }

    /// Whoever is being given the whole drawing is told the stroke in progress again, from its start.
    pub fn restart(&mut self) {
        self.said_ver = None;
        self.setup = false;
        self.again = true;
    }

    /// Once a frame while somebody is in the review. Says what is new about the stroke, if the pace allows, and returns how long until
    /// it next could (so the window looks again then).
    pub fn tick(&mut self, live: Option<&Live>, ver: u64, frame: f64, host: &LiveHost) -> Option<Duration> {
        let key = live.map(key_of);
        if key != self.key {
            if self.key.is_some() {
                host.ink_end(self.g);
            }
            self.key = key.clone();
            self.said_ver = None;
            self.setup = false;
            self.again = false;
            self.pace.restart();
            if key.is_some() {
                self.g += 1;
            }
        }
        let live = live?;
        // A pixel stroke notes its changes for the review from the first look at it.
        if let Live::Dab(s) = live {
            s.borrow_mut().share_start();
        }
        let now = self.now();
        if !self.pace.ready(now) {
            return Some(Duration::from_millis(self.pace.wait_ms(now).ceil() as u64 + 1));
        }
        let (g, f) = (self.g, frame);
        match live {
            Live::Stroke(_) | Live::Line(_) => {
                if self.said_ver != Some(ver) {
                    let shapes = live.stroke_shapes().unwrap_or_default();
                    self.say(host, &json!({"t": "ink", "g": g, "f": f, "shapes": shapes}), ver);
                }
            }
            Live::Erased { drawing_id, shapes } => {
                if self.said_ver != Some(ver) {
                    self.say(host, &json!({"t": "ink", "g": g, "f": f, "swap": {"d": drawing_id, "shapes": shapes}}), ver);
                }
            }
            Live::Moved { drawing_id, hide, page, moved, shift, .. } => {
                // What the page looks like without the shapes being moved is the same for the whole move: it is said once, in order.
                if !self.setup {
                    let swap = match page {
                        Some(page) => json!({"d": drawing_id, "shapes": page.as_slice()}),
                        None => json!({"d": drawing_id, "hide": hide.iter().collect::<Vec<_>>()}),
                    };
                    let mut m = json!({"t": "ink", "g": g, "f": f, "swap": swap});
                    // A plain move slides the shapes as they were picked: they too are said once, and each message after it is the distance.
                    if page.is_none() && shift.is_some() {
                        m["over"] = json!(moved.as_slice());
                    }
                    match host.ink_setup(&m) {
                        Some(n) => {
                            self.setup = true;
                            self.sent(n);
                        }
                        None => return Some(Duration::from_millis(MAX_RETRY_MS)),
                    }
                }
                if self.said_ver != Some(ver) {
                    let m = match shift {
                        Some((dx, dy)) if page.is_none() => json!({"t": "ink", "g": g, "f": f, "shift": [dx, dy]}),
                        _ => json!({"t": "ink", "g": g, "f": f, "shapes": moved.as_slice()}),
                    };
                    self.say(host, &m, ver);
                }
            }
            Live::Dab(sess) => self.pixels(host, &mut sess.borrow_mut(), f),
            // The others see a tile map once the stroke lands.
            // Pixel text being typed shows on the page when it is kept, not while it is typed.
            Live::Cells { .. } | Live::TextOut { .. } => {}
        }
        None
    }

    fn say(&mut self, host: &LiveHost, m: &Value, ver: u64) {
        let now = self.now();
        match host.ink(m) {
            Some(n) => {
                self.said_ver = Some(ver);
                self.sent(n);
            }
            // Too big to send: this one waits for the stroke to land.
            None => {
                self.said_ver = Some(ver);
                self.pace.sent(now, TOO_BIG_COST);
            }
        }
    }

    fn sent(&mut self, bytes: usize) {
        self.pace.sent(self.now(), bytes);
        self.messages += 1;
        self.bytes += bytes as u64;
    }

    /// The rows of the pixel stroke that changed since last said, as blocks, in as few messages as fit.
    fn pixels(&mut self, host: &LiveHost, s: &mut Session, f: f64) {
        if std::mem::take(&mut self.again) {
            s.share_all();
        }
        let dirty = s.take_share_dirty();
        if dirty.is_empty() {
            return;
        }
        let head = PixHead { g: self.g, f, ps: s.pixel_size, w: s.width as u32, h: s.height as u32, hide: s.hide.clone() };
        let rects: Vec<Rect> = dirty
            .iter()
            .filter_map(|d| {
                let t = s.overlay(d.tile)?;
                let (gx, gy) = s.tile_origin(d.tile);
                let (w, h) = ((d.x1 - d.x0) as usize + 1, (d.y1 - d.y0) as usize + 1);
                let mut rgba = Vec::with_capacity(w * h * 4);
                for y in d.y0 as usize..=d.y1 as usize {
                    rgba.extend_from_slice(&t[(y * TILE + d.x0 as usize) * 4..(y * TILE + d.x0 as usize + w) * 4]);
                }
                Some(Rect { x: (gx + d.x0 as usize) as u32, y: (gy + d.y0 as usize) as u32, w: w as u32, h: h as u32, rgba })
            })
            .collect();
        let mut total = 0;
        let mut ok = true;
        for packed in pack_fitting(&head, rects) {
            total += packed.len();
            ok &= host.ink_pixels(&packed);
        }
        if !ok {
            self.again = true;
        }
        self.sent(total);
    }
}

/// Said again after this long when a message was too big to send at all.
const MAX_RETRY_MS: u64 = 400;
/// What a message too big to send costs the pace, in bytes: the next waits as for a big one.
pub const TOO_BIG_COST: usize = 64 * 1024;

/// The blocks packed into as few frames as will each fit what a frame carries; a block too big for one frame by itself is cut in half
/// (by rows) until it fits.
pub fn pack_fitting(head: &PixHead, rects: Vec<Rect>) -> Vec<Vec<u8>> {
    const BUDGET: usize = LIVE_MAX - 4096;
    let mut out = Vec::new();
    let mut batch: Vec<Rect> = Vec::new();
    let mut raw = 0usize;
    let mut work: Vec<Rect> = rects.into_iter().rev().collect();
    while let Some(r) = work.pop() {
        let size = r.w as usize * r.h as usize * 4;
        // Deflate rarely does worse than half on a brush stroke, but a photo of noise would: measure what is not clearly small.
        if size > 16 * 1024 {
            let one = pack_rects(head, std::slice::from_ref(&r));
            if one.len() > BUDGET {
                if r.h > 1 {
                    let top = r.h / 2;
                    let cut = (top as usize) * r.w as usize * 4;
                    work.push(Rect { x: r.x, y: r.y + top, w: r.w, h: r.h - top, rgba: r.rgba[cut..].to_vec() });
                    work.push(Rect { x: r.x, y: r.y, w: r.w, h: top, rgba: r.rgba[..cut].to_vec() });
                }
                continue;
            }
            if !batch.is_empty() {
                out.push(pack_rects(head, &batch));
                batch.clear();
                raw = 0;
            }
            out.push(one);
            continue;
        }
        if raw + size > 64 * 1024 && !batch.is_empty() {
            out.push(pack_rects(head, &batch));
            batch.clear();
            raw = 0;
        }
        raw += size;
        batch.push(r);
    }
    if !batch.is_empty() {
        out.push(pack_rects(head, &batch));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head() -> PixHead {
        PixHead { g: 1, f: 0.0, ps: 1.0, w: 512, h: 512, hide: None }
    }

    #[test]
    fn blocks_are_packed_into_frames_that_fit() {
        // Noise does not deflate: a full tile of it is cut up until each piece fits a frame.
        let mut x = 0x9e3779b9u32;
        let noise: Vec<u8> = (0..256u32 * 256 * 4).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect();
        let big = Rect { x: 0, y: 0, w: 256, h: 256, rgba: noise };
        let small = Rect { x: 300, y: 3, w: 4, h: 4, rgba: vec![9; 64] };
        let frames = pack_fitting(&head(), vec![small.clone(), big.clone()]);
        assert!(frames.len() > 2);
        assert!(frames.iter().all(|f| f.len() <= LIVE_MAX), "{:?}", frames.iter().map(Vec::len).collect::<Vec<_>>());
        // Every pixel arrives, in a piece or another.
        let mut got = vec![0u8; 256 * 256 * 4];
        let mut saw_small = false;
        for f in &frames {
            let (_, rects) = fl_share::ink::unpack_rects(f).unwrap();
            for r in rects {
                if r.x == 300 {
                    saw_small = r == small;
                    continue;
                }
                for y in 0..r.h as usize {
                    let to = ((r.y as usize + y) * 256 + r.x as usize) * 4;
                    got[to..to + r.w as usize * 4].copy_from_slice(&r.rgba[y * r.w as usize * 4..(y + 1) * r.w as usize * 4]);
                }
            }
        }
        assert!(saw_small && got == big.rgba);
    }

    fn host() -> LiveHost {
        LiveHost::new(fl_share::live::HostOptions::new([0u8; 32]), |_| {})
    }

    #[test]
    fn a_line_is_said_at_the_pace_and_a_new_one_starts_at_once() {
        let (host, mut out) = (host(), InkOut::default());
        let line = |n: usize| Live::Stroke(vec![json!({"n": n})]);
        // The first message of a stroke goes at once; the next waits for the pace.
        assert!(out.tick(Some(&line(1)), 1, 0.0, &host).is_none());
        let wait = out.tick(Some(&line(2)), 2, 0.0, &host).expect("it has to wait");
        assert!(wait <= Duration::from_millis(60), "{wait:?}");
        assert_eq!(out.messages, 1);
        // A picture that has not changed is not said again, however often the window looks.
        std::thread::sleep(Duration::from_millis(60));
        assert!(out.tick(Some(&line(2)), 2, 0.0, &host).is_none());
        assert_eq!(out.messages, 2);
        std::thread::sleep(Duration::from_millis(60));
        out.tick(Some(&line(2)), 2, 0.0, &host);
        assert_eq!(out.messages, 2);
        // The pen lifts, and the next stroke is a new one whose first message is at once.
        assert!(out.tick(None, 3, 0.0, &host).is_none());
        let g = out.g;
        assert!(out.tick(Some(&line(1)), 4, 0.0, &host).is_none());
        assert_eq!((out.g, out.messages), (g + 1, 3));
    }

    #[test]
    fn a_plain_move_says_its_setup_once_and_then_only_the_distance() {
        use std::collections::HashSet;
        use std::rc::Rc;
        let (host, mut out) = (host(), InkOut::default());
        let mv = |dx: f64| Live::Moved {
            drawing_id: "d1".into(),
            serial: 7,
            hide: Rc::new(HashSet::from(["b".to_string()])),
            page: None,
            moved: Rc::new(vec![json!({"id": "b"})]),
            bounds: fl_doc::shape_kinds::ShapeBox { x: 0.0, y: 0.0, w: 1.0, h: 1.0 },
            shift: Some((dx, 0.0)),
        };
        out.tick(Some(&mv(1.0)), 1, 0.0, &host);
        assert!(out.setup);
        let after_setup = out.messages;
        std::thread::sleep(Duration::from_millis(60));
        out.tick(Some(&mv(2.0)), 2, 0.0, &host);
        assert_eq!(out.messages, after_setup + 1);
        assert!(out.setup, "the setup is not said again at every step");
    }

    #[test]
    fn a_brush_stroke_is_one_small_frame() {
        let r = Rect { x: 10, y: 10, w: 20, h: 20, rgba: vec![80; 20 * 20 * 4] };
        assert_eq!(pack_fitting(&head(), vec![r.clone(), r]).len(), 1);
    }
}
