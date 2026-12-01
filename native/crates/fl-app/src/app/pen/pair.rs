//! Giving a sample a position when its listener could not. X11 asks the server beside each report, Wayland's protocol carries
//! the position, but Windows and macOS hand the pen over as pressure only, and the position is what the window's own pointer says.
//!
//! egui gives every pointer position of a frame, in order, and the pen's samples of the frame are in order too, so the two are laid
//! side by side: the last sample gets the last position, the first sample the first, the rest spread between. A frame with no
//! pointer movement at all (a pen pressing harder while still) takes the last place the pointer was.

use super::sample::RawPen;

/// Fills the `pos` of every sample that has none from `path` (the pointer positions of this frame, oldest first), or `last` (the
/// pointer's place before this frame) when the frame has none. Returns the pointer's place after the frame.
pub fn fill_positions(samples: &mut [RawPen], path: &[[f32; 2]], last: Option<[f32; 2]>) -> Option<[f32; 2]> {
    let missing: Vec<usize> = samples.iter().enumerate().filter(|(_, s)| s.pos.is_none()).map(|(i, _)| i).collect();
    let n = missing.len();
    let m = path.len();
    for (k, i) in missing.into_iter().enumerate() {
        samples[i].pos = if m == 0 { last } else { Some(path[((k + 1) * m).div_ceil(n).saturating_sub(1).min(m - 1)]) };
    }
    path.last().copied().or(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(pos: Option<[f32; 2]>) -> RawPen {
        RawPen { pos, ..Default::default() }
    }

    #[test]
    fn samples_spread_along_the_pointers_path_and_the_ends_line_up() {
        let mut v: Vec<RawPen> = (0..4).map(|_| s(None)).collect();
        let path = [[1.0, 0.0], [2.0, 0.0], [3.0, 0.0], [4.0, 0.0]];
        let after = fill_positions(&mut v, &path, None);
        assert_eq!(v.iter().map(|s| s.pos.unwrap()[0]).collect::<Vec<_>>(), vec![1.0, 2.0, 3.0, 4.0]);
        assert_eq!(after, Some([4.0, 0.0]));
    }

    #[test]
    fn more_samples_than_positions_share_them_and_the_last_still_gets_the_last() {
        let mut v: Vec<RawPen> = (0..6).map(|_| s(None)).collect();
        fill_positions(&mut v, &[[10.0, 0.0], [20.0, 0.0]], None);
        let xs: Vec<f32> = v.iter().map(|s| s.pos.unwrap()[0]).collect();
        assert_eq!(xs, vec![10.0, 10.0, 10.0, 20.0, 20.0, 20.0]);
        assert_eq!(*xs.last().unwrap(), 20.0);
    }

    #[test]
    fn more_positions_than_samples_keep_the_end_of_the_path() {
        let mut v: Vec<RawPen> = (0..2).map(|_| s(None)).collect();
        fill_positions(&mut v, &[[1.0, 0.0], [2.0, 0.0], [3.0, 0.0], [4.0, 0.0]], None);
        assert_eq!(v[1].pos, Some([4.0, 0.0]));
        assert_eq!(v[0].pos, Some([2.0, 0.0]));
    }

    #[test]
    fn a_frame_with_no_movement_takes_the_last_place() {
        let mut v = vec![s(None), s(None)];
        let after = fill_positions(&mut v, &[], Some([7.0, 8.0]));
        assert!(v.iter().all(|s| s.pos == Some([7.0, 8.0])));
        assert_eq!(after, Some([7.0, 8.0]));
    }

    #[test]
    fn a_sample_that_knows_where_it_is_is_left_alone() {
        let mut v = vec![s(Some([5.0, 5.0])), s(None)];
        fill_positions(&mut v, &[[1.0, 1.0]], None);
        assert_eq!(v[0].pos, Some([5.0, 5.0]));
        assert_eq!(v[1].pos, Some([1.0, 1.0]));
    }

    #[test]
    fn nothing_to_pair_is_fine() {
        let mut v: Vec<RawPen> = Vec::new();
        assert_eq!(fill_positions(&mut v, &[], None), None);
    }
}
