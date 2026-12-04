//! Where the monitors are, and keeping a floating window on one of them. A window left on a screen that has been unplugged since is put
//! back on a screen that is there. On X11 the monitors come from RandR. Wayland does not tell an app where its windows or the monitors
//! are, so there nothing is known and nothing is moved: the compositor places a new window, and only its size is remembered.

use egui::{Rect, pos2, vec2};

/// The monitors as rects on the desktop, in points. None when the desktop does not say (Wayland, or no display).
pub fn monitors(points_per_pixel: f32) -> Option<Vec<Rect>> {
    #[cfg(target_os = "linux")]
    {
        use x11rb::connection::Connection;
        use x11rb::protocol::randr::ConnectionExt;
        // A Wayland session says so: asking its X server (if it has one) would describe the wrong thing.
        if std::env::var_os("WAYLAND_DISPLAY").is_some() && std::env::var_os("WINIT_UNIX_BACKEND").is_none() && std::env::var("XDG_SESSION_TYPE").map_or(false, |t| t == "wayland") {
            return None;
        }
        let (conn, screen) = x11rb::rust_connection::RustConnection::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let reply = conn.randr_get_monitors(root, true).ok()?.reply().ok()?;
        let out: Vec<Rect> = reply.monitors.iter().map(|m| Rect::from_min_size(pos2(m.x as f32, m.y as f32) * points_per_pixel, vec2(m.width as f32, m.height as f32) * points_per_pixel)).collect();
        if out.is_empty() { None } else { Some(out) }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = points_per_pixel;
        None
    }
}

/// How much of a window's title bar has to be on a screen for the window to count as reachable.
const REACH: (f32, f32) = (120.0, 36.0);

/// True when enough of the window's top edge is on some monitor to grab it by.
pub fn reachable(win: Rect, monitors: &[Rect]) -> bool {
    let bar = Rect::from_min_size(win.min, vec2(win.width(), REACH.1.min(win.height())));
    monitors.iter().any(|m| {
        let i = bar.intersect(*m);
        i.width() >= REACH.0.min(win.width()) && i.height() >= REACH.1.min(bar.height()) - 0.5
    })
}

/// The monitor most of a window is on (or the one nearest), by index.
pub fn monitor_of(win: Rect, monitors: &[Rect]) -> usize {
    let mut best = (0, -1.0f32);
    for (i, m) in monitors.iter().enumerate() {
        let a = win.intersect(*m);
        let area = if a.is_positive() { a.width() * a.height() } else { -(m.center() - win.center()).length() };
        if area > best.1 || best.1 < 0.0 && area > best.1 {
            best = (i, area);
        }
    }
    best.0
}

/// The window brought onto the monitor `home` if it can't be reached where it is: its size kept (cut down to fit the monitor), its
/// place the same offset from the monitor's top left that it was from the top left of the screen it was on, as far as that fits.
pub fn bring_onto(win: Rect, monitors: &[Rect], home: usize) -> Rect {
    if monitors.is_empty() || reachable(win, monitors) {
        return win;
    }
    let m = monitors[home.min(monitors.len() - 1)];
    let size = vec2(win.width().min(m.width() - 40.0).max(220.0), win.height().min(m.height() - 80.0).max(140.0));
    let x = (m.left() + 60.0).min(m.right() - size.x.min(120.0));
    let y = (m.top() + 80.0).min(m.bottom() - REACH.1);
    Rect::from_min_size(pos2(x, y), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two() -> Vec<Rect> {
        vec![Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0)), Rect::from_min_size(pos2(1400.0, 0.0), vec2(1400.0, 900.0))]
    }

    #[test]
    fn a_window_on_the_second_screen_stays_there() {
        let w = Rect::from_min_size(pos2(1700.0, 200.0), vec2(360.0, 300.0));
        assert!(reachable(w, &two()));
        assert_eq!(bring_onto(w, &two(), 0), w);
        assert_eq!(monitor_of(w, &two()), 1);
    }

    #[test]
    fn a_window_left_on_a_screen_that_is_gone_comes_back() {
        let w = Rect::from_min_size(pos2(1700.0, 200.0), vec2(360.0, 300.0));
        let one = vec![two()[0]];
        assert!(!reachable(w, &one));
        let back = bring_onto(w, &one, 0);
        assert!(reachable(back, &one));
        assert_eq!(back.size(), w.size());
    }

    #[test]
    fn a_window_too_big_for_the_screen_it_comes_back_to_is_cut_down() {
        let w = Rect::from_min_size(pos2(5000.0, 5000.0), vec2(3000.0, 2000.0));
        let back = bring_onto(w, &two(), 1);
        assert!(back.width() <= 1360.0 && back.height() <= 820.0);
        assert!(two()[1].contains_rect(Rect::from_min_size(back.min, vec2(10.0, 10.0))));
    }

    #[test]
    fn only_the_title_bar_has_to_show() {
        // Mostly off the bottom of the screen, but the bar is in reach.
        let w = Rect::from_min_size(pos2(100.0, 880.0), vec2(360.0, 300.0));
        assert!(!reachable(w, &two()));
        let w = Rect::from_min_size(pos2(100.0, 860.0), vec2(360.0, 300.0));
        assert!(reachable(w, &two()));
        // Hanging off the left edge with a good strip showing is fine.
        let w = Rect::from_min_size(pos2(-200.0, 100.0), vec2(360.0, 300.0));
        assert!(reachable(w, &two()));
    }

    #[test]
    fn with_no_monitors_known_nothing_moves() {
        let w = Rect::from_min_size(pos2(9000.0, 9000.0), vec2(360.0, 300.0));
        assert_eq!(bring_onto(w, &[], 0), w);
    }
}
