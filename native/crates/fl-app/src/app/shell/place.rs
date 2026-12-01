//! Where a pop-up menu goes, for every menu in the app (today's `Floating` in `timeline/Menu.tsx`, and the `.ui-menu` rules). One
//! function so no menu is ever cut off: it opens where it was asked for, hangs below its button and flips above when there's no room
//! beneath, pins to the window's edge when neither side has room, and when it's taller than the window it gets the window's height and
//! scrolls (`themed_scroll`) instead of running off the screen.

use egui::{pos2, vec2, Pos2, Rect, Vec2};

/// How near the window's edge a menu may get (`Math.max(4, ...)` in `Floating`).
pub const EDGE: f32 = 4.0;

/// Where a menu ended up, and whether it needs a scroll bar to show all its rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub rect: Rect,
    /// The menu is taller than the room, so its rows go in a scroll area of this height.
    pub scrolls: bool,
}

/// The size a menu of this size gets in this window: never bigger than the window less its edges.
fn fitted(size: Vec2, screen: Rect, margin: f32) -> (Vec2, bool) {
    let room = vec2((screen.width() - margin * 2.0).max(40.0), (screen.height() - margin * 2.0).max(40.0));
    (vec2(size.x.min(room.x), size.y.min(room.y)), size.y > room.y)
}

fn pin_x(x: f32, w: f32, screen: Rect, margin: f32) -> f32 {
    x.min(screen.right() - w - margin).max(screen.left() + margin)
}

fn pin_y(y: f32, h: f32, screen: Rect, margin: f32) -> f32 {
    y.min(screen.bottom() - h - margin).max(screen.top() + margin)
}

/// A menu opened at a point (a right-click): its top left corner goes there, pinned to the window's edges when it would stick out.
pub fn place_at(at: Pos2, size: Vec2, screen: Rect, margin: f32) -> Placed {
    let (size, scrolls) = fitted(size, screen, margin);
    let min = pos2(pin_x(at.x, size.x, screen, margin), pin_y(at.y, size.y, screen, margin));
    Placed { rect: Rect::from_min_size(min, size), scrolls }
}

/// A menu hanging from a button: below it, or above when there is no room below and more above, or pinned to the edge when neither
/// has room. `right_aligned` lines the menu's right edge up with the button's (a menu at the right of a bar).
pub fn place_from(anchor: Rect, gap: f32, size: Vec2, screen: Rect, margin: f32, right_aligned: bool) -> Placed {
    let (size, scrolls) = fitted(size, screen, margin);
    let x = if right_aligned { anchor.right() - size.x } else { anchor.left() };
    let x = pin_x(x, size.x, screen, margin);
    let below = anchor.bottom() + gap;
    let above = anchor.top() - gap - size.y;
    let room_below = screen.bottom() - margin - below - size.y;
    let room_above = above - (screen.top() + margin);
    let y = if room_below >= 0.0 {
        below
    } else if room_above >= 0.0 {
        above
    } else {
        pin_y(below, size.y, screen, margin)
    };
    Placed { rect: Rect::from_min_size(pos2(x, pin_y(y, size.y, screen, margin)), size), scrolls }
}

/// A menu hanging beside a row (a submenu): to its right, or to its left when the right has no room, level with the row's top.
pub fn place_beside(row: Rect, gap: f32, size: Vec2, screen: Rect, margin: f32) -> Placed {
    let (size, scrolls) = fitted(size, screen, margin);
    let right = row.right() + gap;
    let x = if right + size.x <= screen.right() - margin { right } else { (row.left() - size.x - gap).max(screen.left() + margin) };
    Placed { rect: Rect::from_min_size(pos2(x, pin_y(row.top(), size.y, screen, margin)), size), scrolls }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))
    }

    #[test]
    fn a_menu_that_fits_opens_where_it_was_asked() {
        let p = place_at(pos2(300.0, 200.0), vec2(200.0, 300.0), screen(), EDGE);
        assert_eq!(p.rect.min, pos2(300.0, 200.0));
        assert!(!p.scrolls);
    }

    #[test]
    fn near_the_bottom_and_right_edges_it_is_pinned_inside() {
        let p = place_at(pos2(980.0, 690.0), vec2(200.0, 300.0), screen(), EDGE);
        assert_eq!(p.rect.max, pos2(996.0, 696.0));
        assert!(!p.scrolls);
    }

    #[test]
    fn a_menu_taller_than_the_window_gets_the_window_and_scrolls() {
        let p = place_at(pos2(100.0, -50.0), vec2(220.0, 1200.0), screen(), EDGE);
        assert!(p.scrolls);
        assert_eq!(p.rect.top(), 4.0);
        assert_eq!(p.rect.height(), 692.0);
        assert!(screen().contains_rect(p.rect));
    }

    #[test]
    fn above_the_top_is_pulled_down() {
        let p = place_at(pos2(-30.0, -30.0), vec2(200.0, 100.0), screen(), EDGE);
        assert_eq!(p.rect.min, pos2(4.0, 4.0));
    }

    #[test]
    fn a_menu_from_a_button_hangs_below_when_it_fits() {
        let b = Rect::from_min_size(pos2(100.0, 50.0), vec2(80.0, 28.0));
        let p = place_from(b, 4.0, vec2(250.0, 300.0), screen(), EDGE, false);
        assert_eq!(p.rect.min, pos2(100.0, 82.0));
    }

    #[test]
    fn and_flips_above_when_there_is_no_room_below() {
        let b = Rect::from_min_size(pos2(100.0, 640.0), vec2(80.0, 28.0));
        let p = place_from(b, 4.0, vec2(250.0, 300.0), screen(), EDGE, false);
        assert_eq!(p.rect.bottom(), 636.0);
        assert!(!p.scrolls);
    }

    #[test]
    fn and_pins_to_the_edge_when_neither_side_has_room() {
        let b = Rect::from_min_size(pos2(100.0, 340.0), vec2(80.0, 28.0));
        let p = place_from(b, 4.0, vec2(250.0, 500.0), screen(), EDGE, false);
        assert_eq!(p.rect.bottom(), 696.0);
        assert!(!p.scrolls);
    }

    #[test]
    fn right_aligned_lines_up_with_the_buttons_right_edge() {
        let b = Rect::from_min_size(pos2(900.0, 10.0), vec2(40.0, 28.0));
        let p = place_from(b, 4.0, vec2(190.0, 100.0), screen(), EDGE, true);
        assert_eq!(p.rect.right(), 940.0);
    }

    #[test]
    fn a_submenu_goes_left_when_the_right_has_no_room() {
        let row = Rect::from_min_size(pos2(800.0, 100.0), vec2(190.0, 30.0));
        let p = place_beside(row, 2.0, vec2(220.0, 200.0), screen(), EDGE);
        assert_eq!(p.rect.right(), 798.0);
        let row = Rect::from_min_size(pos2(100.0, 100.0), vec2(190.0, 30.0));
        let p = place_beside(row, 2.0, vec2(220.0, 200.0), screen(), EDGE);
        assert_eq!(p.rect.left(), 292.0);
    }

    #[test]
    fn nothing_ever_ends_up_off_screen() {
        for (x, y, w, h) in [(0.0, 0.0, 300.0, 900.0), (990.0, 695.0, 400.0, 50.0), (500.0, 350.0, 1200.0, 1200.0), (-50.0, 800.0, 10.0, 10.0)] {
            let p = place_at(pos2(x, y), vec2(w, h), screen(), EDGE);
            assert!(screen().contains_rect(p.rect), "{x} {y} {w} {h} gave {:?}", p.rect);
            let b = Rect::from_min_size(pos2(x, y), vec2(30.0, 28.0));
            let q = place_from(b, 4.0, vec2(w, h), screen(), EDGE, false);
            assert!(screen().contains_rect(q.rect), "from {x} {y} {w} {h} gave {:?}", q.rect);
        }
    }
}
