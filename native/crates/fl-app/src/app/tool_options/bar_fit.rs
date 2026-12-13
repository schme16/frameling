//! How the tool bar decides what fits. The bar is one row and never clips or wraps: the options go in, in order of use, as long as they
//! fit, and the rest wait in the "More" dropdown at the bar's end. This is the sums only, so they can be tested without a window.

/// What goes where at one width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fit {
    /// How many of the options (from the first) sit in the bar.
    pub shown: usize,
    /// Whether the More button is at the bar's end.
    pub more: bool,
}

/// `widths` is how much room each option wants, in order of use. `gap` is the space after each. `avail` is the room for all of it, More
/// included. `more_w` is the More button's width. `extra` says the tool has options the bar does not list, so More shows even when
/// every listed option fits.
pub fn fit(widths: &[f32], gap: f32, avail: f32, more_w: f32, extra: bool) -> Fit {
    let all: f32 = widths.iter().map(|w| w + gap).sum();
    if all <= avail && !extra {
        return Fit { shown: widths.len(), more: false };
    }
    // More is in the bar: what is left is for the options.
    let room = (avail - more_w - gap).max(0.0);
    let mut used = 0.0;
    let mut shown = 0;
    for w in widths {
        if used + w + gap > room {
            break;
        }
        used += w + gap;
        shown += 1;
    }
    Fit { shown, more: true }
}

/// The options that wait in More (the ones the bar left out), by position.
pub fn waiting(total: usize, f: Fit) -> std::ops::Range<usize> {
    f.shown.min(total)..total
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAP: f32 = 20.0;
    const MORE: f32 = 70.0;

    #[test]
    fn everything_fits_in_a_wide_bar_and_no_more_button_shows() {
        let f = fit(&[200.0, 150.0, 100.0], GAP, 1200.0, MORE, false);
        assert_eq!(f, Fit { shown: 3, more: false });
    }

    #[test]
    fn a_tool_with_more_than_the_bar_lists_always_has_the_more_button() {
        let f = fit(&[200.0, 150.0], GAP, 1200.0, MORE, true);
        assert_eq!(f, Fit { shown: 2, more: true });
    }

    #[test]
    fn a_narrow_bar_drops_the_last_options_into_more_never_the_first() {
        // 200+20, 150+20, 100+20 = 510. With More (70+20) in 400: room 310, so two fit (370)? no: 220+170 = 390 > 310, one fits.
        let f = fit(&[200.0, 150.0, 100.0], GAP, 400.0, MORE, false);
        assert_eq!(f, Fit { shown: 1, more: true });
        assert_eq!(waiting(3, f), 1..3);
    }

    #[test]
    fn an_option_that_would_be_cut_in_half_waits_instead() {
        let f = fit(&[300.0, 300.0], GAP, 450.0, MORE, false);
        assert_eq!(f.shown, 1);
        assert!(f.more);
    }

    #[test]
    fn a_bar_with_no_room_at_all_puts_everything_in_more() {
        let f = fit(&[200.0, 150.0], GAP, 60.0, MORE, false);
        assert_eq!(f, Fit { shown: 0, more: true });
        assert_eq!(waiting(2, f), 0..2);
    }

    #[test]
    fn options_that_just_fit_without_more_stay_without_it() {
        let f = fit(&[200.0, 150.0], GAP, 390.0, MORE, false);
        assert_eq!(f, Fit { shown: 2, more: false });
        // One pixel less and the last one moves to More.
        let f = fit(&[200.0, 150.0], GAP, 389.0, MORE, false);
        assert!(f.more);
        assert_eq!(f.shown, 1);
    }

    #[test]
    fn a_wider_window_never_shows_fewer_options() {
        let widths = [230.0, 190.0, 150.0, 250.0, 150.0];
        let mut last = 0;
        for avail in (0..2000).step_by(10) {
            let f = fit(&widths, GAP, avail as f32, MORE, true);
            assert!(f.shown >= last, "width {avail}");
            last = f.shown;
        }
        assert_eq!(last, widths.len());
    }

    #[test]
    fn nothing_listed_and_nothing_extra_shows_nothing() {
        assert_eq!(fit(&[], GAP, 500.0, MORE, false), Fit { shown: 0, more: false });
    }
}
