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

/// `widths` is how much room each option wants, in order of use (0 for one that has nothing to show just now, which takes no room and no
/// gap). `gap` is the space after each. `avail` is the room for all of it, More included. `more_w` is the More button's width. `extra` says
/// the tool has options the bar does not list, so More shows even when every listed option fits.
pub fn fit(widths: &[f32], gap: f32, avail: f32, more_w: f32, extra: bool) -> Fit {
    let step = |w: f32| if w > 0.0 { w + gap } else { 0.0 };
    let all: f32 = widths.iter().map(|w| step(*w)).sum();
    if all <= avail && !extra {
        return Fit { shown: widths.len(), more: false };
    }
    // More is in the bar: what is left is for the options.
    let room = (avail - more_w - gap).max(0.0);
    let mut used = 0.0;
    let mut shown = 0;
    for w in widths {
        if used + step(*w) > room {
            break;
        }
        used += step(*w);
        shown += 1;
    }
    Fit { shown, more: true }
}

/// What the bar has learnt about how wide its options really draw, for the tool in hand. An option's width is taken from the frame it was
/// drawn in (or a hidden trial draw, for one that has not had a turn yet), so the bar fits as many as there is room for instead of going by
/// a guess. It starts again when the tool, the layer's kind or the text size changes.
#[derive(Default)]
pub struct Measured {
    key: Option<(String, bool, u32)>,
    widths: Vec<Option<f32>>,
    /// How many options sat in the bar last frame (the rest waited in More).
    shown: usize,
}

impl Measured {
    /// Starts again when the tool, the kind of layer, the number of options or the text scale is not what the widths were learnt for.
    pub fn begin(&mut self, tool: &str, pixel: bool, count: usize, scale: f32) {
        let key = (tool.to_string(), pixel, scale.to_bits());
        if self.key.as_ref() != Some(&key) || self.widths.len() != count {
            self.key = Some(key);
            self.widths = vec![None; count];
            self.shown = 0;
        }
    }

    /// The options to try in a hidden draw: the ones never measured, and the ones in More that had nothing to show last time (they may now).
    pub fn to_try(&self) -> Vec<usize> {
        (0..self.widths.len()).filter(|&i| match self.widths[i] {
            None => true,
            Some(w) => w <= 0.0 && i >= self.shown,
        }).collect()
    }

    /// The measured width of option `i`, when there is one.
    pub fn get(&self, i: usize) -> Option<f32> {
        self.widths.get(i).copied().flatten()
    }

    pub fn set(&mut self, i: usize, width: f32) {
        if let Some(slot) = self.widths.get_mut(i) {
            *slot = Some(width.max(0.0));
        }
    }

    /// Notes how many options the bar held this frame.
    pub fn shown(&mut self, n: usize) {
        self.shown = n;
    }

    /// What each option wants: what was measured, or the guess for one that could not be.
    pub fn widths(&self, guess: &[f32]) -> Vec<f32> {
        guess.iter().enumerate().map(|(i, g)| self.widths.get(i).copied().flatten().unwrap_or(*g)).collect()
    }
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
    fn an_option_with_nothing_to_show_takes_no_room_and_no_gap() {
        // 200+20 and 100+20 need 340; the empty one between costs nothing.
        let f = fit(&[200.0, 0.0, 100.0], GAP, 340.0, MORE, false);
        assert_eq!(f, Fit { shown: 3, more: false });
        let f = fit(&[200.0, 0.0, 100.0], GAP, 339.0, MORE, false);
        assert!(f.more);
    }

    #[test]
    fn real_widths_fit_more_than_generous_guesses() {
        // Three options that really draw 100 wide, guessed at 225 each, in a 500 wide bar.
        let guessed = fit(&[225.0, 225.0, 225.0], GAP, 500.0, MORE, true);
        let real = fit(&[100.0, 100.0, 100.0], GAP, 500.0, MORE, true);
        assert_eq!(guessed.shown, 1);
        assert_eq!(real.shown, 3);
    }

    #[test]
    fn a_measured_width_replaces_the_guess_and_a_new_tool_starts_again() {
        let mut m = Measured::default();
        m.begin("brush", false, 3, 1.0);
        assert_eq!(m.to_try(), vec![0, 1, 2]);
        m.set(0, 250.0);
        m.set(1, 90.0);
        assert_eq!(m.widths(&[225.0, 225.0, 225.0]), vec![250.0, 90.0, 225.0]);
        assert_eq!(m.to_try(), vec![2]);
        // The same tool again keeps what it learnt.
        m.begin("brush", false, 3, 1.0);
        assert_eq!(m.widths(&[1.0, 1.0, 1.0]), vec![250.0, 90.0, 1.0]);
        // Another tool, another kind of layer or another text size starts over.
        m.begin("pencil", false, 3, 1.0);
        assert_eq!(m.to_try(), vec![0, 1, 2]);
        m.set(0, 10.0);
        m.begin("pencil", true, 3, 1.0);
        assert_eq!(m.to_try(), vec![0, 1, 2]);
        m.set(0, 10.0);
        m.begin("pencil", true, 3, 1.25);
        assert_eq!(m.to_try(), vec![0, 1, 2]);
    }

    #[test]
    fn an_option_in_more_that_had_nothing_to_show_is_tried_again() {
        let mut m = Measured::default();
        m.begin("rect", false, 3, 1.0);
        for i in 0..3 {
            m.set(i, 100.0);
        }
        m.set(2, 0.0);
        m.shown(2);
        assert_eq!(m.to_try(), vec![2]);
        // One that is in the bar is drawn every frame anyway, so it is not tried a second time.
        m.shown(3);
        assert!(m.to_try().is_empty());
    }

    #[test]
    fn nothing_listed_and_nothing_extra_shows_nothing() {
        assert_eq!(fit(&[], GAP, 500.0, MORE, false), Fit { shown: 0, more: false });
    }
}
