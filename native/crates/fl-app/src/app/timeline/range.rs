//! The play range ends (`src/timeline/range.ts`): the first and last frame that play.

use fl_geom::js::round;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    In,
    Out,
}

/// The range after setting one end at `frame`. Setting the start past the end (or the end before the start) moves the other
/// end along with it, so the range is never back to front. `None` means no range (it covers everything).
pub fn with_end(cur: Option<(f64, f64)>, length: f64, end: End, frame: f64) -> Option<(f64, f64)> {
    let last = (length - 1.0).max(0.0);
    let f = 0.0f64.max(last.min(round(frame)));
    let (mut start, mut stop) = cur.unwrap_or((0.0, last));
    match end {
        End::In => {
            start = f;
            if stop < f {
                stop = last;
            }
        }
        End::Out => {
            stop = f;
            if start > f {
                start = 0.0;
            }
        }
    }
    if start == 0.0 && stop == last { None } else { Some((start, stop)) }
}
