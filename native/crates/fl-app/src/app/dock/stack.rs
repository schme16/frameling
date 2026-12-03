//! Moving a panel up or down a stack of panels by dragging its header (Barro's `stack_lifts`, `src/layout.rs`). The panel follows the
//! pointer, and the others close up round the place it would land in: it goes before the first panel whose middle is below the
//! middle of the dragged header. Pure maths, nothing here touches the screen.

/// Where the panels of a stack sit, and where a dragged one would land.
#[derive(Clone, PartialEq, Debug)]
pub struct Lifts {
    /// Each panel's top from the top of the stack, indexed as the panels were given (the dragged one at the place it would land).
    pub tops: Vec<f32>,
    /// The panels in their new order, as indices.
    pub order: Vec<usize>,
    /// Where the dragged panel lands among the others (its place once it is taken out), when one is dragged.
    pub slot: Option<usize>,
}

/// `order` is the panels top to bottom (indices into `heights`), `heights` how tall each was last frame, `gap` the space between
/// them. `drag` is the dragged panel and where the middle of its header is now, measured from the top of the stack.
pub fn stack_lifts(order: &[usize], heights: &[f32], gap: f32, drag: Option<(usize, f32)>) -> Lifts {
    let mut new: Vec<usize> = order.to_vec();
    let mut slot = None;
    if let Some((dragged, middle)) = drag {
        let rest: Vec<usize> = order.iter().copied().filter(|&c| c != dragged).collect();
        let mut at = 0.0;
        let mut put = rest.len();
        for (i, &c) in rest.iter().enumerate() {
            let h = heights[c];
            if at + h / 2.0 > middle {
                put = i;
                break;
            }
            at += h + gap;
        }
        new = rest;
        new.insert(put, dragged);
        slot = Some(put);
    }
    let mut tops = vec![0.0; heights.len()];
    let mut at = 0.0;
    for &c in &new {
        tops[c] = at;
        at += heights[c] + gap;
    }
    Lifts { tops, order: new, slot }
}

/// Where each of `rest` would sit with the dragged panel taken out and the others packed (top and bottom, from the stack's top). A
/// drop decides its place by these, not by where the others have moved to, so the place a drop lands in doesn't flicker as the gap opens.
pub fn packed_spans(heights: &[f32], gap: f32) -> Vec<(f32, f32)> {
    let mut at = 0.0;
    heights
        .iter()
        .map(|h| {
            let s = (at, at + h);
            at += h + gap;
            s
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: [f32; 4] = [100.0, 40.0, 200.0, 60.0];

    #[test]
    fn with_nothing_dragged_the_panels_pack_in_order() {
        let l = stack_lifts(&[0, 1, 2, 3], &H, 10.0, None);
        assert_eq!(l.tops, vec![0.0, 110.0, 160.0, 370.0]);
        assert_eq!(l.order, vec![0, 1, 2, 3]);
        assert_eq!(l.slot, None);
    }

    #[test]
    fn a_dragged_panel_goes_before_the_first_whose_middle_is_below_its_header() {
        // With panel 0 taken out the rest pack as 1: 0..40 (middle 20), 2: 50..250 (middle 150), 3: 260..320 (middle 290).
        let l = stack_lifts(&[0, 1, 2, 3], &H, 10.0, Some((0, 140.0)));
        assert_eq!(l.order, vec![1, 0, 2, 3]);
        assert_eq!(l.slot, Some(1));
        // The dragged one sits where it would land: after panel 1.
        assert_eq!(l.tops[1], 0.0);
        assert_eq!(l.tops[0], 50.0);
        assert_eq!(l.tops[2], 160.0);
    }

    #[test]
    fn pulled_above_everything_it_leads_and_below_everything_it_ends() {
        assert_eq!(stack_lifts(&[0, 1, 2, 3], &H, 10.0, Some((2, -50.0))).order, vec![2, 0, 1, 3]);
        assert_eq!(stack_lifts(&[0, 1, 2, 3], &H, 10.0, Some((1, 900.0))).order, vec![0, 2, 3, 1]);
        assert_eq!(stack_lifts(&[0, 1, 2, 3], &H, 10.0, Some((1, 900.0))).slot, Some(3));
    }

    #[test]
    fn held_where_it_started_it_stays_put() {
        // Panel 2's header middle is at 160 + 19 when it is picked up.
        for p in 0..4 {
            let start = stack_lifts(&[0, 1, 2, 3], &H, 10.0, None).tops[p] + 19.0;
            assert_eq!(stack_lifts(&[0, 1, 2, 3], &H, 10.0, Some((p, start))).order, vec![0, 1, 2, 3], "panel {p}");
        }
    }

    #[test]
    fn no_gap_is_fine_too() {
        let l = stack_lifts(&[0, 1, 2], &[38.0, 38.0, 38.0], 0.0, Some((0, 50.0)));
        assert_eq!(l.order, vec![1, 0, 2]);
        assert_eq!(l.tops, vec![38.0, 0.0, 76.0]);
    }

    #[test]
    fn packed_spans_leave_the_dragged_one_out() {
        assert_eq!(packed_spans(&[40.0, 200.0], 0.0), vec![(0.0, 40.0), (40.0, 240.0)]);
    }
}
