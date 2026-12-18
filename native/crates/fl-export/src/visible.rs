//! "Trim to what's visible": the smallest box around the pixels that are not fully see-through, for one picture, and the one box that
//! fits every frame of an animation. Pure maths on RGBA buffers.

use crate::sheet::Rect;
use fl_render::golden::Image;

/// The smallest box holding every pixel whose alpha is above zero, or None when the picture is empty.
pub fn visible_box(width: u32, height: u32, rgba: &[u8]) -> Option<Rect> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return None;
    }
    let (mut x0, mut x1) = (usize::MAX, 0usize);
    let (mut y0, mut y1) = (usize::MAX, 0usize);
    for y in 0..h {
        let row = &rgba[y * w * 4..(y + 1) * w * 4];
        let Some(first) = row.chunks_exact(4).position(|p| p[3] != 0) else { continue };
        let last = row.chunks_exact(4).rposition(|p| p[3] != 0).unwrap_or(first);
        x0 = x0.min(first);
        x1 = x1.max(last);
        y0 = y0.min(y);
        y1 = y;
    }
    if y0 == usize::MAX {
        return None;
    }
    Some(Rect { x: x0 as u32, y: y0 as u32, w: (x1 - x0 + 1) as u32, h: (y1 - y0 + 1) as u32 })
}

pub fn visible_box_of(img: &Image) -> Option<Rect> {
    visible_box(img.width, img.height, &img.rgba)
}

/// The smallest box holding both. None means nothing is visible, so it is whatever the other is.
pub fn union(a: Option<Rect>, b: Option<Rect>) -> Option<Rect> {
    match (a, b) {
        (Some(a), Some(b)) => {
            let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
            let (x1, y1) = ((a.x + a.w).max(b.x + b.w), (a.y + a.h).max(b.y + b.h));
            Some(Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
        }
        (a, None) => a,
        (None, b) => b,
    }
}

/// What an empty picture is cut to: one pixel in the corner.
pub const CORNER: Rect = Rect { x: 0, y: 0, w: 1, h: 1 };

/// The box with its edges moved out to even numbers (inside a picture of `width` x `height`), for the video formats that need an even size.
pub fn even_box(r: Rect, width: u32, height: u32) -> Rect {
    let (x0, y0) = (r.x & !1, r.y & !1);
    let x1 = ((r.x + r.w + 1) & !1).min(width & !1).max(x0 + 2);
    let y1 = ((r.y + r.h + 1) & !1).min(height & !1).max(y0 + 2);
    Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pic(w: u32, h: u32, dots: &[(u32, u32, u8)]) -> Vec<u8> {
        let mut v = vec![0u8; (w * h * 4) as usize];
        for (x, y, a) in dots {
            let i = ((y * w + x) * 4) as usize;
            v[i..i + 4].copy_from_slice(&[10, 20, 30, *a]);
        }
        v
    }

    #[test]
    fn the_box_holds_every_visible_pixel_and_nothing_else() {
        let p = pic(10, 8, &[(3, 2, 255), (6, 5, 1)]);
        assert_eq!(visible_box(10, 8, &p), Some(Rect { x: 3, y: 2, w: 4, h: 4 }));
    }

    #[test]
    fn a_nearly_see_through_pixel_still_counts_but_a_fully_see_through_one_does_not() {
        let mut p = pic(4, 4, &[(1, 1, 1)]);
        // Colour with no opacity is not visible.
        p[(3 * 4 + 3) * 4..(3 * 4 + 3) * 4 + 4].copy_from_slice(&[255, 0, 0, 0]);
        assert_eq!(visible_box(4, 4, &p), Some(Rect { x: 1, y: 1, w: 1, h: 1 }));
    }

    #[test]
    fn a_picture_that_is_all_see_through_has_no_box() {
        assert_eq!(visible_box(5, 5, &pic(5, 5, &[])), None);
        assert_eq!(visible_box(0, 0, &[]), None);
    }

    #[test]
    fn a_full_picture_keeps_its_whole_size() {
        let p = pic(3, 2, &[(0, 0, 255), (2, 1, 255)]);
        assert_eq!(visible_box(3, 2, &p), Some(Rect { x: 0, y: 0, w: 3, h: 2 }));
    }

    #[test]
    fn a_box_that_fits_every_frame_of_an_animation() {
        let frames = [pic(20, 20, &[(2, 3, 255)]), pic(20, 20, &[(10, 4, 255), (11, 9, 255)]), pic(20, 20, &[])];
        let all = frames.iter().fold(None, |acc, f| union(acc, visible_box(20, 20, f)));
        assert_eq!(all, Some(Rect { x: 2, y: 3, w: 10, h: 7 }));
        // Frames with nothing in them do not widen it.
        assert_eq!(union(None, None), None);
        assert_eq!(union(None, Some(CORNER)), Some(CORNER));
    }

    #[test]
    fn video_boxes_have_even_sizes_and_stay_inside_the_picture() {
        let r = even_box(Rect { x: 3, y: 5, w: 4, h: 2 }, 20, 20);
        assert_eq!(r, Rect { x: 2, y: 4, w: 6, h: 4 });
        let edge = even_box(Rect { x: 17, y: 17, w: 3, h: 3 }, 20, 20);
        assert_eq!(edge, Rect { x: 16, y: 16, w: 4, h: 4 });
        let tiny = even_box(CORNER, 20, 20);
        assert_eq!((tiny.w % 2, tiny.h % 2, tiny.w, tiny.h), (0, 0, 2, 2));
    }
}
