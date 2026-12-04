//! Pure maths for laying the grid out (`src/timeline/geometry.ts`): which frame is under a pixel, which frames are on screen,
//! how zoom behaves, and the words the grid says.

use fl_doc::jv::to_fixed;
use fl_geom::js::{max, min, num_to_string, round};

/// The frame under an x (0 is the grid's left edge), kept between 0 and `max`.
pub fn frame_at_x(x: f64, cw: f64, max_frame: f64) -> f64 {
    max(0.0, min(max_frame, (x / cw).floor()))
}

/// First and last frame (inclusive) to draw for a scroll position, with `spare` frames either side.
pub fn visible_frames(scroll_left: f64, view_width: f64, cw: f64, spare: f64) -> (f64, f64) {
    (max(0.0, (scroll_left / cw).floor() - spare), ((scroll_left + view_width) / cw).ceil() + spare)
}

/// Frames between ruler numbers, so they never crowd.
pub fn label_step(cw: f64) -> f64 {
    if cw >= 18.0 {
        5.0
    } else if cw >= 10.0 {
        10.0
    } else if cw >= 7.0 {
        20.0
    } else if cw >= 3.0 {
        50.0
    } else if cw >= 1.2 {
        100.0
    } else if cw >= 0.5 {
        250.0
    } else {
        500.0
    }
}

/// The scroll position that keeps the frame under the pointer where it is while zooming.
pub fn zoom_scroll(scroll_left: f64, anchor_x: f64, old_cw: f64, new_cw: f64) -> f64 {
    let frame = (scroll_left + anchor_x) / old_cw;
    max(0.0, frame * new_cw - anchor_x)
}

/// Time of a frame in seconds, to two decimals ("0.17").
pub fn seconds(frame: f64, fps: f64) -> String {
    to_fixed(frame / fps, 2)
}

/// "1 / 24" style frame text. People count from 1, the data counts from 0.
pub fn frame_text(frame: f64, length: f64) -> String {
    format!("{} / {}", num_to_string(frame + 1.0), num_to_string(length))
}

/// A cel's key part and held tail, in frames: the key is always the first frame.
pub fn cel_parts(length: f64) -> (f64, f64) {
    (1.0, max(0.0, length - 1.0))
}

/// The words for a hold: 1 = "on ones", 2 = "on twos", up to fours, then a plain count.
pub fn hold_words(frames: f64) -> String {
    let on = [("", 0.0), ("ones", 1.0), ("twos", 2.0), ("threes", 3.0), ("fours", 4.0)].iter().find(|(w, n)| *n == frames && !w.is_empty()).map(|(w, _)| *w);
    match on {
        Some(w) => format!("{} frame{} (on {w})", num_to_string(frames), if frames == 1.0 { "" } else { "s" }),
        None => format!("{} frames", num_to_string(frames)),
    }
}

/// Where a drawing's name goes on its row (left, and how much room it has): from just after the key to the next drawing on
/// the row, or the end of its own hold when there is none.
pub fn cel_label_box(start: f64, length: f64, next_start: Option<f64>, cw: f64) -> (f64, f64) {
    let stop = match next_start {
        Some(n) => max(n, start + length),
        None => start + length,
    };
    ((start + 1.0) * cw + 3.0, max(0.0, (stop - start - 1.0) * cw - 10.0))
}

/// The least width a name is drawn in.
pub const MIN_LABEL_W: f64 = 28.0;

/// Under this many pixels wide a drawing is too small to draw by itself, so runs of them are drawn as one band.
pub const TINY_CEL: f64 = 4.0;

/// One thing to draw on a row: a single drawing, or (dense) a run of tiny ones drawn as one band.
#[derive(Clone, Debug, PartialEq)]
pub struct CelPiece {
    /// The first drawing it stands for, as an index into the list that was thinned.
    pub idx: usize,
    /// Pixels from the row's start, with no gap taken off.
    pub left: f64,
    pub right: f64,
    /// How many drawings the band stands for (1 for a single one).
    pub count: usize,
    pub dense: bool,
}

/// What to draw for a row of cels (`(start, length)`, in time order) at this zoom.
pub fn thin_cels(cels: &[(f64, f64)], cw: f64) -> Vec<CelPiece> {
    let mut out: Vec<CelPiece> = Vec::new();
    let mut run: Option<usize> = None;
    for (idx, &(start, length)) in cels.iter().enumerate() {
        let left = start * cw;
        let right = (start + length) * cw;
        if right - left >= TINY_CEL {
            run = None;
            out.push(CelPiece { idx, left, right, count: 1, dense: false });
        } else if let Some(r) = run.filter(|&r| left - out[r].right <= 1.0) {
            let p = &mut out[r];
            p.right = max(p.right, right);
            p.count += 1;
            p.dense = true;
        } else {
            out.push(CelPiece { idx, left, right, count: 1, dense: false });
            run = Some(out.len() - 1);
        }
    }
    // A band of one is just a thin drawing: keep it at least a pixel wide.
    for p in &mut out {
        if p.right - p.left < 1.0 {
            p.right = p.left + 1.0;
        }
    }
    out
}

/// The gap left between neighbouring drawings: 2 px when roomy, none when frames are tiny.
pub fn cel_gap(cw: f64) -> f64 {
    if cw >= 5.0 {
        2.0
    } else if cw >= 2.0 {
        1.0
    } else {
        0.0
    }
}

/// "Moved 3 right and 2 down from where it was drawn", in words.
pub fn moved_words(x: f64, y: f64) -> String {
    let mut bits: Vec<String> = Vec::new();
    if x != 0.0 && !x.is_nan() {
        bits.push(format!("{} {}", num_to_string(x.abs()), if x > 0.0 { "right" } else { "left" }));
    }
    if y != 0.0 && !y.is_nan() {
        bits.push(format!("{} {}", num_to_string(y.abs()), if y > 0.0 { "down" } else { "up" }));
    }
    format!("Moved {} from where it was drawn.", bits.join(" and "))
}

/// A frame number rounded the way the ruler counts (a whole number).
pub fn whole(frame: f64) -> f64 {
    round(frame)
}
