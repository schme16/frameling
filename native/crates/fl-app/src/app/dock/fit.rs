//! Making the layout answer to the room the window really has (`src/ui/dockFit.ts`), and fitting a zone's tabs to their bar
//! (`src/ui/tabFit.ts`). Both are pure decisions: the measuring and the drawing are elsewhere.

/// What a zone is to the decision along one axis (width for left and right, height for top and bottom).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FitZone {
    /// Whether the zone is on show (not empty, not already folded by hand, not put away).
    pub present: bool,
    /// The smallest it can shrink to, in units.
    pub min: f64,
    /// How much room it takes once folded to its rail.
    pub folded: f64,
}

/// What each zone may be asked to do: nothing, or fold.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Folds {
    /// The zone nearer the start of the axis (left, top) and the one nearer the end (right, bottom).
    pub start: bool,
    pub end: bool,
}

/// The canvas keeps at least this much across (units), and this much down. Below that you can't draw.
pub const CANVAS_LEAST: (f64, f64) = (280.0, 190.0);
/// Room a zone's splitter and gap take, which folding frees.
const SPLIT: f64 = 16.0;
/// To unfold a zone there must be this much to spare, so the layout does not flicker at the edge.
const HYSTERESIS: f64 = 28.0;

/// Which zones to fold. `room` is the length of the whole row (or column) the zones and the canvas share, `other` is everything
/// in it that is neither zone nor canvas. The end zone (right, bottom) folds first; then the start one. `was` is what is folded
/// now, for the hysteresis.
pub fn folds_for(room: f64, other: f64, least: f64, start: FitZone, end: FitZone, was: Folds) -> Folds {
    let need = |fold_start: bool, fold_end: bool, extra: f64| -> f64 {
        let s = if start.present { if fold_start { start.folded } else { start.min + SPLIT } } else { 0.0 };
        let e = if end.present { if fold_end { end.folded } else { end.min + SPLIT } } else { 0.0 };
        other + least + s + e + extra
    };
    // A zone already folded needs a little more room before it unfolds.
    let slack = |fold_start: bool, fold_end: bool| -> f64 { (if was.start && !fold_start { HYSTERESIS } else { 0.0 }) + (if was.end && !fold_end { HYSTERESIS } else { 0.0 }) };
    let fits = |fold_start: bool, fold_end: bool| -> bool { need(fold_start, fold_end, slack(fold_start, fold_end)) <= room };
    if fits(false, false) {
        return Folds { start: false, end: false };
    }
    if end.present && fits(false, true) {
        return Folds { start: false, end: true };
    }
    if start.present && fits(true, false) {
        return Folds { start: true, end: false };
    }
    Folds { start: start.present, end: end.present }
}

// ---------------------------------------------------------------- tabs in a bar

pub struct TabFitInput<'a> {
    /// Room for tabs (the bar's inner width minus the fold button).
    pub avail: f64,
    pub gap: f64,
    /// Width of each tab with its name, in bar order (the open tab's includes its close button).
    pub full: &'a [f64],
    /// Width of each tab as just its icon.
    pub icon: &'a [f64],
    /// Index of the open tab.
    pub active: usize,
    /// Width of the "+N" button.
    pub more: f64,
    /// Tabs that keep their names too when there's room.
    pub pinned: &'a [i64],
}

/// Panels whose tab keeps its name whenever the bar has room for it.
pub const NAMED_PANELS: [&str; 1] = ["colors"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FitMode {
    Full,
    Compact,
    Overflow,
}

#[derive(Clone, PartialEq, Debug)]
pub struct TabFit {
    pub mode: FitMode,
    /// Indices shown in the bar, in bar order.
    pub shown: Vec<usize>,
    /// Indices behind the "+N" button, in bar order.
    pub hidden: Vec<usize>,
    /// Indices that show their name (every shown tab in full mode).
    pub named: Vec<usize>,
}

fn total(ws: &[f64], gap: f64) -> f64 {
    ws.iter().fold(0.0, |a, w| a + w) + gap * (ws.len().saturating_sub(1)) as f64
}

pub fn fit_tabs(p: &TabFitInput) -> TabFit {
    let n = p.full.len();
    let all: Vec<usize> = (0..n).collect();
    if total(p.full, p.gap) <= p.avail {
        return TabFit { mode: FitMode::Full, shown: all.clone(), hidden: vec![], named: all };
    }
    let pinned: Vec<usize> = p.pinned.iter().filter(|i| **i >= 0 && (**i as usize) < n && **i as usize != p.active).map(|i| *i as usize).collect();
    let widths = |named: &[usize]| -> Vec<f64> { all.iter().map(|i| if named.contains(i) { p.full[*i] } else { p.icon[*i] }).collect() };
    // Names for the open tab and the pinned ones if they all fit.
    let mut both = vec![p.active];
    both.extend(pinned.iter().copied());
    if !pinned.is_empty() && total(&widths(&both), p.gap) <= p.avail {
        both.sort_unstable();
        both.dedup();
        return TabFit { mode: FitMode::Compact, shown: all, hidden: vec![], named: both };
    }
    // A pinned name is worth a tab or two behind the "+N" button, as long as the name itself fits.
    if !pinned.is_empty() {
        let o = overflow(p, &all, &pinned);
        if pinned.iter().all(|i| o.named.contains(i)) {
            return o;
        }
    }
    if total(&widths(&[p.active]), p.gap) <= p.avail {
        return TabFit { mode: FitMode::Compact, shown: all, hidden: vec![], named: vec![p.active] };
    }
    overflow(p, &all, &pinned)
}

/// The open tab always shows; then the pinned ones (named if they fit), then as many others as fit, nearest to it first so
/// the neighbourhood stays put.
fn overflow(p: &TabFitInput, all: &[usize], pinned: &[usize]) -> TabFit {
    let compact: Vec<f64> = all.iter().map(|i| if *i == p.active { p.full[*i] } else { p.icon[*i] }).collect();
    let mut used = compact[p.active] + p.gap + p.more;
    let mut keep = vec![p.active];
    let mut named = vec![p.active];
    for &i in pinned {
        let w = if used + p.full[i] + p.gap <= p.avail { p.full[i] } else { compact[i] };
        if used + w + p.gap > p.avail {
            continue;
        }
        used += w + p.gap;
        keep.push(i);
        if w == p.full[i] {
            named.push(i);
        }
    }
    let mut order: Vec<usize> = all.iter().copied().filter(|i| !keep.contains(i)).collect();
    order.sort_by(|a, b| {
        let da = (*a as f64 - p.active as f64).abs();
        let db = (*b as f64 - p.active as f64).abs();
        da.partial_cmp(&db).unwrap().then(a.cmp(b))
    });
    for i in order {
        if used + compact[i] + p.gap > p.avail {
            break;
        }
        used += compact[i] + p.gap;
        keep.push(i);
    }
    named.sort_unstable();
    named.dedup();
    TabFit { mode: FitMode::Overflow, shown: all.iter().copied().filter(|i| keep.contains(i)).collect(), hidden: all.iter().copied().filter(|i| !keep.contains(i)).collect(), named }
}
