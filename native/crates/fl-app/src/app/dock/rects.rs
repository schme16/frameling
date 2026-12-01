//! Where the zones and the canvas go in the window (`.ui-body`, `.ui-center` and the zones' own rules in `ui.css`, with the fitting of
//! `dockFit.ts`): a pure sum from the layout, the window's room and the look's gaps, so it can be tested without a screen.

use egui::{Rect, pos2};

use super::fit::{CANVAS_LEAST, FitZone, Folds, folds_for};
use super::model::{Layout, Zone, ZONES, zone_tabs};

/// What a folded side takes (its rail of icons), across.
pub const RAIL: f32 = 40.0;

#[derive(Clone, Copy, Debug)]
pub struct Gaps {
    /// The gap between the zones and the canvas, and the padding round the work area.
    pub gap: f32,
    pub pad: f32,
    pub tab_h: f32,
    /// What the right side's own rail takes across (the Properties style), or nothing for the tabs style.
    pub right_rail: f32,
}

#[derive(Clone, Debug)]
pub struct Rects {
    /// Where each zone is (None: it has no panels, or the panels are put away).
    pub zone: [Option<Rect>; 4],
    /// A zone shown as its rail (folded by hand or for lack of room).
    pub folded: [bool; 4],
    pub canvas: Rect,
    /// The line to pull to change a zone's size.
    pub splitter: [Option<Rect>; 4],
    /// Where a docked tool rail goes (None: it floats, or is not wanted).
    pub rail: Option<Rect>,
    /// The whole work area, and the middle column of it (what the tool rail's drop bands are measured on).
    pub body: Rect,
    pub centre: Rect,
}

impl Rects {
    pub fn of(&self, z: Zone) -> Option<Rect> {
        self.zone[z.idx()]
    }
}

/// How much room a zone asks for across (width for the sides, height for the top and bottom): its size, or its rail when folded.
fn wants(z: Zone, l: &Layout, folded: bool, g: &Gaps) -> f32 {
    let rail = if z == Zone::Right { g.right_rail } else { 0.0 };
    if folded {
        return if z.horizontal() { g.tab_h + 4.0 } else if rail > 0.0 { rail } else { RAIL };
    }
    l[z].size as f32 + rail
}

/// What a zone gives way down to, folded or not.
fn least(z: Zone, folded: bool, g: &Gaps) -> f32 {
    let rail = if z == Zone::Right { g.right_rail } else { 0.0 };
    if folded { if rail > 0.0 { rail } else { RAIL } } else { z.min_size() as f32 + rail }
}

/// Takes `deficit` off the zones in proportion to what they ask, each down to its least.
fn shrink(sizes: &mut [(f32, f32)], mut deficit: f32) {
    for _ in 0..4 {
        if deficit <= 0.5 {
            return;
        }
        let room: f32 = sizes.iter().map(|(s, min)| (s - min).max(0.0)).sum();
        if room <= 0.0 {
            return;
        }
        let take = deficit.min(room);
        for (s, min) in sizes.iter_mut() {
            let share = (*s - *min).max(0.0) / room;
            *s -= take * share;
        }
        deficit -= take;
    }
}

pub fn compute(avail: Rect, l: &Layout, g: &Gaps, away: bool, was_x: Folds, was_y: Folds) -> (Rects, Folds, Folds) {
    compute_with_rail(avail, l, g, away, was_x, was_y, None)
}

/// `compute`, with room for the tool rail on a side: `rail` says which side it is docked on and how much room it asks across (its
/// width on the left and right, its height along the top and bottom).
pub fn compute_with_rail(avail: Rect, l: &Layout, g: &Gaps, away: bool, was_x: Folds, was_y: Folds, rail: Option<(Zone, f32)>) -> (Rects, Folds, Folds) {
    let present = |z: Zone| !away && !zone_tabs(&l[z]).is_empty();
    let full = Rect::from_min_max(pos2(avail.left() + g.pad, avail.top()), pos2(avail.right() - g.pad, avail.bottom() - g.pad));
    // The rail on the left or right is the first or last thing across, with a gap beside it.
    let (rail_l, rail_r) = match rail {
        Some((Zone::Left, w)) => (w + g.gap, 0.0),
        Some((Zone::Right, w)) => (0.0, w + g.gap),
        _ => (0.0, 0.0),
    };
    let body = Rect::from_min_max(pos2(full.left() + rail_l, full.top()), pos2(full.right() - rail_r, full.bottom()));
    let (rail_t, rail_b) = match rail {
        Some((Zone::Top, h)) => (h + g.gap, 0.0),
        Some((Zone::Bottom, h)) => (0.0, h + g.gap),
        _ => (0.0, 0.0),
    };
    let mut out = Rects { zone: [None; 4], folded: [false; 4], canvas: body, splitter: [None; 4], rail: None, body: full, centre: full };

    // Across: the left side, the middle, the right side.
    let fz = |z: Zone| FitZone { present: present(z) && !l[z].collapsed, min: least(z, false, g) as f64, folded: least(z, true, g) as f64 };
    let fx = folds_for(body.width() as f64, 0.0, CANVAS_LEAST.0, fz(Zone::Left), fz(Zone::Right), was_x);
    let folded_x = [fx.start, fx.end];
    // Down: the top zone, the canvas, the bottom zone.
    let fzv = |z: Zone| FitZone { present: present(z) && !l[z].collapsed, min: z.min_size() as f64, folded: (g.tab_h + 4.0) as f64 };
    let fy = folds_for(body.height() as f64, 0.0, CANVAS_LEAST.1, fzv(Zone::Top), fzv(Zone::Bottom), was_y);
    let folded_y = [fy.start, fy.end];

    let is_folded = |z: Zone| -> bool {
        let by_room = match z {
            Zone::Left => folded_x[0],
            Zone::Right => folded_x[1],
            Zone::Top => folded_y[0],
            Zone::Bottom => folded_y[1],
        };
        l[z].collapsed || by_room
    };
    for z in ZONES {
        out.folded[z.idx()] = present(z) && is_folded(z);
    }

    let mut side: Vec<(Zone, f32, f32)> = [Zone::Left, Zone::Right].iter().filter(|z| present(**z)).map(|z| (*z, wants(*z, l, is_folded(*z), g), least(*z, is_folded(*z), g))).collect();
    let gaps_x = side.len() as f32 * g.gap;
    let deficit = side.iter().map(|s| s.1).sum::<f32>() + gaps_x + CANVAS_LEAST.0 as f32 - body.width();
    let mut sz: Vec<(f32, f32)> = side.iter().map(|s| (s.1, s.2)).collect();
    shrink(&mut sz, deficit);
    for (s, n) in side.iter_mut().zip(&sz) {
        s.1 = n.0;
    }
    let width_of = |z: Zone| side.iter().find(|s| s.0 == z).map(|s| s.1);
    let mut x = body.left();
    let mut centre_left = x;
    if let Some(w) = width_of(Zone::Left) {
        out.zone[Zone::Left.idx()] = Some(Rect::from_min_max(pos2(x, body.top()), pos2(x + w, body.bottom())));
        x += w + g.gap;
        centre_left = x;
    }
    let mut centre_right = body.right();
    if let Some(w) = width_of(Zone::Right) {
        out.zone[Zone::Right.idx()] = Some(Rect::from_min_max(pos2(body.right() - w, body.top()), pos2(body.right(), body.bottom())));
        centre_right = body.right() - w - g.gap;
    }

    let mut col: Vec<(Zone, f32, f32)> = [Zone::Top, Zone::Bottom].iter().filter(|z| present(**z)).map(|z| (*z, wants(*z, l, is_folded(*z), g), if is_folded(*z) { g.tab_h + 4.0 } else { z.min_size() as f32 })).collect();
    let gaps_y = col.len() as f32 * g.gap;
    let deficit = col.iter().map(|s| s.1).sum::<f32>() + gaps_y + CANVAS_LEAST.1 as f32 + rail_t + rail_b - body.height();
    let mut sz: Vec<(f32, f32)> = col.iter().map(|s| (s.1, s.2)).collect();
    shrink(&mut sz, deficit);
    for (s, n) in col.iter_mut().zip(&sz) {
        s.1 = n.0;
    }
    let height_of = |z: Zone| col.iter().find(|s| s.0 == z).map(|s| s.1);
    let mut y = body.top() + rail_t;
    if let Some(h) = height_of(Zone::Top) {
        out.zone[Zone::Top.idx()] = Some(Rect::from_min_max(pos2(centre_left, y), pos2(centre_right, y + h)));
        y += h + g.gap;
    }
    let bottom_edge = body.bottom() - rail_b;
    let mut canvas_bottom = bottom_edge;
    if let Some(h) = height_of(Zone::Bottom) {
        out.zone[Zone::Bottom.idx()] = Some(Rect::from_min_max(pos2(centre_left, bottom_edge - h), pos2(centre_right, bottom_edge)));
        canvas_bottom = bottom_edge - h - g.gap;
    }
    out.canvas = Rect::from_min_max(pos2(centre_left, y), pos2(centre_right, canvas_bottom.max(y)));
    out.centre = Rect::from_min_max(pos2(centre_left, body.top()), pos2(centre_right, body.bottom()));
    out.rail = rail.map(|(z, e)| match z {
        Zone::Left => Rect::from_min_max(pos2(full.left(), full.top()), pos2(full.left() + e, full.bottom())),
        Zone::Right => Rect::from_min_max(pos2(full.right() - e, full.top()), pos2(full.right(), full.bottom())),
        Zone::Top => Rect::from_min_max(pos2(centre_left, body.top()), pos2(centre_right, body.top() + e)),
        Zone::Bottom => Rect::from_min_max(pos2(centre_left, body.bottom() - e), pos2(centre_right, body.bottom())),
    });

    // The lines between a zone and the canvas: a strip as wide as the gap (at least 8) centred on it, as long as the zone.
    let hit = g.gap.max(8.0);
    let ex = (hit - g.gap).max(0.0) / 2.0;
    for z in ZONES {
        let Some(r) = out.zone[z.idx()] else { continue };
        if out.folded[z.idx()] {
            continue;
        }
        out.splitter[z.idx()] = Some(match z {
            Zone::Left => Rect::from_min_max(pos2(r.right() - ex, r.top()), pos2(r.right() + g.gap + ex, r.bottom())),
            Zone::Right => Rect::from_min_max(pos2(r.left() - g.gap - ex, r.top()), pos2(r.left() + ex, r.bottom())),
            Zone::Top => Rect::from_min_max(pos2(r.left(), r.bottom() - ex), pos2(r.right(), r.bottom() + g.gap + ex)),
            Zone::Bottom => Rect::from_min_max(pos2(r.left(), r.top() - g.gap - ex), pos2(r.right(), r.top() + ex)),
        });
    }
    (out, Folds { start: folded_x[0], end: folded_x[1] }, Folds { start: folded_y[0], end: folded_y[1] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::dock::model::{ZoneState, empty_layout};

    fn layout(tabs: [&[&str]; 4]) -> Layout {
        let mut l = empty_layout();
        for (z, t) in ZONES.iter().zip(tabs) {
            l[*z] = ZoneState { tabs: t.iter().map(|s| s.to_string()).collect(), active: t.first().map(|s| s.to_string()), ..l[*z].clone() };
        }
        l
    }

    const CAL: Gaps = Gaps { gap: 8.0, pad: 8.0, tab_h: 36.0, right_rail: 0.0 };

    #[test]
    fn the_zones_and_the_canvas_share_the_window() {
        let l = layout([&["a"], &["b"], &["c"], &[]]);
        let avail = Rect::from_min_max(pos2(0.0, 46.0), pos2(1400.0, 900.0));
        let (r, fx, fy) = compute(avail, &l, &CAL, false, Folds::default(), Folds::default());
        assert!(!fx.start && !fx.end && !fy.start && !fy.end);
        let (left, right, bottom) = (r.of(Zone::Left).unwrap(), r.of(Zone::Right).unwrap(), r.of(Zone::Bottom).unwrap());
        assert_eq!(left.width(), 260.0);
        assert_eq!(right.width(), 316.0);
        assert_eq!(bottom.height(), 230.0);
        assert!(r.of(Zone::Top).is_none());
        // Nothing overlaps, and a gap sits between neighbours.
        assert_eq!(r.canvas.left(), left.right() + 8.0);
        assert_eq!(r.canvas.right(), right.left() - 8.0);
        assert_eq!(r.canvas.bottom(), bottom.top() - 8.0);
        assert_eq!(bottom.left(), r.canvas.left());
    }

    #[test]
    fn put_away_panels_leave_the_whole_window_to_the_canvas() {
        let l = layout([&["a"], &["b"], &["c"], &["d"]]);
        let avail = Rect::from_min_max(pos2(0.0, 46.0), pos2(1000.0, 700.0));
        let (r, _, _) = compute(avail, &l, &CAL, true, Folds::default(), Folds::default());
        assert!(ZONES.iter().all(|z| r.of(*z).is_none()));
        assert_eq!(r.canvas, Rect::from_min_max(pos2(8.0, 46.0), pos2(992.0, 692.0)));
    }

    #[test]
    fn a_small_window_folds_the_right_side_before_the_canvas_is_squeezed() {
        let l = layout([&["a"], &["b"], &[], &[]]);
        let avail = Rect::from_min_max(pos2(0.0, 0.0), pos2(700.0, 600.0));
        let (r, fx, _) = compute(avail, &l, &CAL, false, Folds::default(), Folds::default());
        assert!(fx.end);
        assert_eq!(r.of(Zone::Right).unwrap().width(), RAIL);
        assert!(r.canvas.width() >= CANVAS_LEAST.0 as f32);
        // The saved layout's size is not touched: a roomier window brings the panel back.
        assert_eq!(l[Zone::Right].size, 316.0);
    }

    #[test]
    fn zones_give_way_down_to_their_least_before_folding() {
        let l = layout([&["a"], &["b"], &[], &[]]);
        let avail = Rect::from_min_max(pos2(0.0, 0.0), pos2(920.0, 600.0));
        let (r, fx, _) = compute(avail, &l, &CAL, false, Folds::default(), Folds::default());
        assert!(!fx.start && !fx.end);
        let canvas = r.canvas.width();
        assert!(canvas >= CANVAS_LEAST.0 as f32 - 0.5, "{canvas}");
        assert!(r.of(Zone::Left).unwrap().width() >= 180.0 - 0.5 && r.of(Zone::Right).unwrap().width() >= 200.0 - 0.5);
    }

    #[test]
    fn a_zone_folded_by_hand_is_its_rail() {
        let mut l = layout([&["a"], &[], &[], &[]]);
        l[Zone::Left].collapsed = true;
        let (r, _, _) = compute(Rect::from_min_max(pos2(0.0, 0.0), pos2(1200.0, 800.0)), &l, &CAL, false, Folds::default(), Folds::default());
        assert_eq!(r.of(Zone::Left).unwrap().width(), RAIL);
        assert!(r.splitter[Zone::Left.idx()].is_none());
    }
}
