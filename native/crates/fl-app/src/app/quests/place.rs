//! Where the quest card sits (`src/quests/place.ts`). Plain maths: boxes in, a place out.
//!
//! The card must never cover the thing the step points at, and never the canvas you draw on. It looks for the free rectangles left once those
//! are taken away, and puts the card in the biggest free area that is still near the target. If the card does not fit anywhere it shrinks to a
//! narrower card, then to a small bar, and only when even the bar has no free spot does it sit over the least important thing, for the caller to fade.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boxf {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub left: f64,
    pub top: f64,
}

/// What the card is showing: the whole card, or the small bar it tucks down to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardMode {
    Card,
    Bar,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub left: f64,
    pub top: f64,
    pub w: f64,
    pub h: f64,
    pub mode: CardMode,
    /// Which of `sizes` was used (0 is the widest). Always 0 for the bar.
    pub size: usize,
    /// True when nothing was free and the card sits over something. The caller fades it near the pointer.
    pub covers: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub top: Option<f64>,
    pub bottom: Option<f64>,
    pub left: Option<f64>,
    pub right: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct PlaceIn {
    pub view: Size,
    /// Space kept clear at the window's edges (the menu bar, the status bar).
    pub insets: Insets,
    /// The card at the widths it can take, widest first.
    pub sizes: Vec<Size>,
    /// The small bar the card tucks down to.
    pub bar: Size,
    /// What the step points at.
    pub target: Option<Boxf>,
    /// Other things the card must stay off, the canvas first.
    pub avoid: Vec<Boxf>,
    /// Where it was last time: kept while it is still a good place, so the card does not hop about.
    pub current: Option<Place>,
    /// Where the person dragged it. Used while it leaves the target clear.
    pub pinned: Option<Spot>,
    /// The person tucked it away: show the bar.
    pub tucked: bool,
    /// There is no room for the card but the person asked for it: show the card anyway, over whatever hides least.
    pub peek: bool,
}

/// Room kept round the target and the canvas.
pub const BREATH: f64 = 10.0;
/// The default margin to the window's edges.
pub const EDGE: f64 = 12.0;
/// How much further than the nearest free spot we will look for a roomier one.
const NEAR: f64 = 160.0;
/// How much worse than the best a spot we are already in may get before we move.
const STAY: f64 = 220.0;
/// A narrower card must be this much nearer to be chosen over a wider one.
const WIDER: f64 = 200.0;

pub fn grow(b: Boxf, by: f64) -> Boxf {
    Boxf { left: b.left - by, top: b.top - by, right: b.right + by, bottom: b.bottom + by }
}

fn box_of(s: Spot, z: Size) -> Boxf {
    Boxf { left: s.left, top: s.top, right: s.left + z.w, bottom: s.top + z.h }
}

fn clamp(n: f64, lo: f64, hi: f64) -> f64 {
    lo.max(hi.min(n))
}

pub fn overlap_area(a: Boxf, b: Boxf) -> f64 {
    let w = a.right.min(b.right) - a.left.max(b.left);
    let h = a.bottom.min(b.bottom) - a.top.max(b.top);
    if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
}

/// The distance between two boxes' nearest edges (0 when they touch or overlap).
pub fn gap_between(a: Boxf, b: Boxf) -> f64 {
    let dx = 0f64.max(a.left - b.right).max(b.left - a.right);
    let dy = 0f64.max(a.top - b.bottom).max(b.top - a.bottom);
    dx.hypot(dy)
}

/// The window less its edges.
pub fn zone_of(view: Size, insets: Insets) -> Boxf {
    Boxf { left: insets.left.unwrap_or(EDGE), top: insets.top.unwrap_or(EDGE), right: view.w - insets.right.unwrap_or(EDGE), bottom: view.h - insets.bottom.unwrap_or(EDGE) }
}

/// True when the card is inside the zone and overlaps none of the obstacles.
fn is_free(b: Boxf, zone: Boxf, obstacles: &[Boxf]) -> bool {
    if b.left < zone.left - 0.5 || b.top < zone.top - 0.5 || b.right > zone.right + 0.5 || b.bottom > zone.bottom + 0.5 {
        return false;
    }
    !obstacles.iter().any(|o| overlap_area(b, *o) > 0.0)
}

fn sorted_unique(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v.dedup();
    v
}

/// Every empty rectangle between the zone's edges and the obstacles' edges (not only the biggest ones).
fn free_rects(zone: Boxf, obstacles: &[Boxf]) -> Vec<Boxf> {
    let mut xs = vec![zone.left, zone.right];
    let mut ys = vec![zone.top, zone.bottom];
    for o in obstacles {
        for x in [o.left, o.right] {
            if x > zone.left && x < zone.right {
                xs.push(x);
            }
        }
        for y in [o.top, o.bottom] {
            if y > zone.top && y < zone.bottom {
                ys.push(y);
            }
        }
    }
    let (xs, ys) = (sorted_unique(xs), sorted_unique(ys));
    let mut out = Vec::new();
    for a in 0..xs.len() {
        for b in a + 1..xs.len() {
            for c in 0..ys.len() {
                for d in c + 1..ys.len() {
                    let r = Boxf { left: xs[a], top: ys[c], right: xs[b], bottom: ys[d] };
                    if !obstacles.iter().any(|o| overlap_area(r, *o) > 0.0) {
                        out.push(r);
                    }
                }
            }
        }
    }
    out
}

struct Hit {
    spot: Spot,
    gap: f64,
}

/// The best free spot for one size: the roomiest free area among those near the anchor, the card tucked up to the anchor inside it.
fn best_for(size: Size, zone: Boxf, obstacles: &[Boxf], anchor: Boxf) -> Option<Hit> {
    let fits: Vec<Boxf> = free_rects(zone, obstacles).into_iter().filter(|r| r.right - r.left >= size.w - 0.5 && r.bottom - r.top >= size.h - 0.5).collect();
    if fits.is_empty() {
        return None;
    }
    let (cx, cy) = ((anchor.left + anchor.right) / 2.0, (anchor.top + anchor.bottom) / 2.0);
    let mut cands: Vec<(Spot, f64, f64)> = fits
        .iter()
        .map(|r| {
            let spot = Spot { left: clamp(cx - size.w / 2.0, r.left, r.right - size.w), top: clamp(cy - size.h / 2.0, r.top, r.bottom - size.h) };
            (spot, gap_between(box_of(spot, size), anchor), (r.right - r.left) * (r.bottom - r.top))
        })
        .collect();
    let nearest = cands.iter().map(|c| c.1).fold(f64::INFINITY, f64::min);
    cands.retain(|c| c.1 <= nearest + NEAR);
    let cmp = |a: f64, b: f64| a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal);
    cands.sort_by(|a, b| cmp(b.2, a.2).then(cmp(a.1, b.1)).then(cmp(a.0.top, b.0.top)).then(cmp(a.0.left, b.0.left)));
    Some(Hit { spot: cands[0].0, gap: cands[0].1 })
}

/// The point the card stays near when nothing is pointed at: the bottom left, where it has always lived.
fn home_anchor(zone: Boxf) -> Boxf {
    Boxf { left: zone.left, top: zone.bottom, right: zone.left, bottom: zone.bottom }
}

#[derive(Clone, Copy)]
struct Try {
    size: Size,
    mode: CardMode,
    index: usize,
}

/// Where to put the card. The answer is steady: while the last place is still free and not much worse than the best one it is kept, so nothing
/// moves when the target shifts by a pixel or the pointer wanders.
pub fn place_card(i: &PlaceIn) -> Place {
    let zone = zone_of(i.view, i.insets);
    let target = i.target.map(|t| grow(t, BREATH));
    let mut obstacles: Vec<Boxf> = target.into_iter().collect();
    obstacles.extend(i.avoid.iter().map(|b| grow(*b, 2.0)));
    let anchor = i.target.unwrap_or_else(|| home_anchor(zone));
    let cards: Vec<Try> = i.sizes.iter().enumerate().map(|(index, size)| Try { size: *size, mode: CardMode::Card, index }).collect();
    let bar = Try { size: i.bar, mode: CardMode::Bar, index: 0 };
    let tries: Vec<Try> = if i.tucked {
        vec![bar]
    } else if i.peek {
        cards.clone()
    } else {
        let mut v = cards.clone();
        v.push(bar);
        v
    };

    let make = |t: Try, spot: Spot, covers: bool| Place { left: spot.left, top: spot.top, w: t.size.w, h: t.size.h, mode: t.mode, size: t.index, covers };
    let keep_inside = |s: Size, p: Spot| Spot { left: clamp(p.left, zone.left, zone.left.max(zone.right - s.w)), top: clamp(p.top, zone.top, zone.top.max(zone.bottom - s.h)) };

    // The person's own place, while it keeps the target in view. The canvas is theirs to cover if they chose to.
    if let Some(pinned) = i.pinned {
        let t = tries[0];
        let spot = keep_inside(t.size, pinned);
        if target.is_none_or(|tg| overlap_area(box_of(spot, t.size), tg) == 0.0) {
            return make(t, spot, false);
        }
    }

    // The widest size that fits, unless a narrower one is much nearer. The bar only when no card fits (or it was tucked).
    let mut pick: Option<(Try, Hit)> = None;
    for t in &tries {
        let Some(hit) = best_for(t.size, zone, &obstacles, anchor) else { continue };
        if t.mode == CardMode::Bar {
            if pick.is_none() {
                pick = Some((*t, hit));
            }
            break;
        }
        if pick.as_ref().is_none_or(|p| hit.gap + WIDER < p.1.gap) {
            pick = Some((*t, hit));
        }
    }

    if let Some((t, hit)) = pick {
        // Stay where we are while it is still a good place for this size.
        if let Some(c) = i.current.filter(|c| c.mode == t.mode && c.size == t.index) {
            let spot = keep_inside(t.size, Spot { left: c.left, top: c.top });
            let b = box_of(spot, t.size);
            if is_free(b, zone, &obstacles) && gap_between(b, anchor) <= hit.gap + STAY {
                return make(t, spot, false);
            }
        }
        return make(t, hit.spot, false);
    }

    // Nothing is free, even for the bar (or the card was asked for with no room). Take the corner that hides least, the target counting ten
    // times as much as the canvas.
    let t = *tries.last().expect("there is always a size to try");
    let mut best: Option<(Spot, f64)> = None;
    for left in [zone.left, zone.right - t.size.w] {
        for top in [zone.top, zone.bottom - t.size.h] {
            let b = box_of(Spot { left, top }, t.size);
            let cost = target.map(|tg| overlap_area(b, tg) * 10.0).unwrap_or(0.0) + i.avoid.iter().map(|a| overlap_area(b, *a)).sum::<f64>();
            if best.as_ref().is_none_or(|bst| cost < bst.1) {
                best = Some((Spot { left, top }, cost));
            }
        }
    }
    make(t, keep_inside(t.size, best.expect("four corners").0), true)
}

/// True when the pointer is within `pad` of the box: the card fades then, when it sits over it.
pub fn pointer_near(b: Option<Boxf>, p: Option<Spot>, pad: f64) -> bool {
    let (Some(b), Some(p)) = (b, p) else { return false };
    p.left >= b.left - pad && p.left <= b.right + pad && p.top >= b.top - pad && p.top <= b.bottom + pad
}
