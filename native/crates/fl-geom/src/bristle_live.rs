//! A bristle line that grows a point at a time, laid out without starting over (`LiveBristles`).
//!
//! A bristle line (`tip_ribbon::bristle_shapes`) is a row of hairs that follow the line's spine: points `step` apart along the smoothed line, each
//! with the way the line runs and how wide the brush is there. A hair's points are placed `cfg.step` apart along the spine and only depend on the
//! two spine sites either side of them, so when the line grows every hair point whose two sites are settled (no later point of the line can
//! change them, see `stamp_live::Tracked`) is the point it was. This walks each hair on from where it got to, hands out what is settled as
//! pieces of polyline (`Piece`, each given out once, as `BristlesNow::fresh`) that the renderer strokes once and keeps, and works out only the
//! last stretch again (`BristlesNow::tail`).
//!
//! The pieces are the finished line's own hairs cut into lengths that share their end points: the segments of all the pieces are exactly the
//! segments of the finished line's hairs (tests hold it to that at every length). A round stroke of a polyline is the same shape as the round
//! strokes of its pieces together, so the picture is the finished line's.
//!
//! One difference: the finished line has no more than 1,200 spine sites, so a line longer than 1,200 steps (1,200 px at the smallest size)
//! has them spread further apart, and every one of them moves as the line grows. That cannot be kept bit by bit, so here the sites stay one
//! `step` apart however long the line grows. Up to that length the two are exactly alike; past it the line shown while drawing follows the
//! smoothed line more closely than the finished line's long straight stretches do.

use crate::js::{max, min, round};
use crate::stamp_live::{Plan, Tracked};
use crate::tip::resolve_tip;
use crate::tip_ribbon::{BristleCfg, Hair, blend, locate, width_factor};
use crate::tip_shapes::Site;
use fl_format::types::StrokeShape;

type V = [f64; 2];

/// Most spine sites the finished line has before it spreads them (`tip_ribbon::spine_for`).
pub const FINISHED_MAX_SITES: f64 = 1200.0;

/// One length of one hair: points of a polyline, each pair a segment of the finished line's hair. `bucket` is `shade * 2 + fine`: which colour,
/// and whether it is one of the finer hairs.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub bucket: usize,
    pub pts: Vec<V>,
}

/// What a growing bristle line is right now: the pieces that settled since the last time (the caller keeps them), and those after them, worked
/// out again this time.
pub struct BristlesNow {
    pub fresh: Vec<Piece>,
    pub tail: Vec<Piece>,
    /// Changes when the pieces given so far are void and the line starts again (another brush, a change reaching back into settled hair).
    pub epoch: u64,
    /// The colours the hairs run in, by `shade`.
    pub colours: Vec<String>,
    /// How wide a hair's stroke is: coarse, then fine.
    pub widths: [f64; 2],
    /// Whether the line has more sites than the finished line's cap (so its spine is closer than the finished line's, see the module words).
    pub past_cap: bool,
}

#[derive(Clone, Copy)]
struct SiteK {
    site: Site,
    k: f64,
}

/// The kept work of one growing bristle line. Give it the same line's points again and again as they grow.
#[derive(Default)]
pub struct LiveBristles {
    t: Tracked<SiteK>,
    epoch: u64,
    hairs: Vec<Hair>,
    /// How far along the spine the next point of every hair is (they all go in step).
    d: f64,
}

/// New points a hair gathers before they are handed out as a piece.
const GIVE_OUT: usize = 24;

fn piece(fine: bool, shade: usize, pts: &[V]) -> Piece {
    Piece { bucket: shade * 2 + fine as usize, pts: pts.to_vec() }
}

impl LiveBristles {
    pub fn new() -> Self {
        Self::default()
    }

    /// The bristles of the line `input` (x, y and pressure of each point) drawn with `s`'s brush (`s` needs no points). None when the line has
    /// too few points or is shorter than one step (the finished line has no bristles then either), or is not a bristle line.
    pub fn update(&mut self, s: &StrokeShape, input: &[[f64; 3]]) -> Option<BristlesNow> {
        let tip = s.brush.tip.as_ref()?;
        let t = resolve_tip(tip);
        if t.kind.as_str() != "bristle" || input.is_empty() {
            return None;
        }
        let b = &s.brush;
        let cfg = BristleCfg::new(s, &t);
        let passes = round(b.streamline * 3.0).max(0.0) as usize;
        // Everything about the line other than its points (and its colour and opacity, which only paint it) that moves a hair starts it again.
        let key = format!("{}|{:?}|{:?}|{}", serde_json::to_string(&s.brush).unwrap_or_default(), s.real_pressure, s.id, cfg.tones.len());
        let flat = s.real_pressure != Some(true) && input.iter().all(|p| p[2] == 0.5);
        let total = self.t.sync(key, flat, passes, input)?;
        if self.t.epoch != self.epoch {
            self.epoch = self.t.epoch;
            self.hairs.clear();
            self.d = 0.0;
        }
        let st = max(1.0, b.size * 0.12);
        let count = (total / st).floor() + 1.0;
        if count < 2.0 {
            return None;
        }
        let look = min(st * 0.75, total / 2.0);
        if self.hairs.is_empty() {
            let mut k = 0.0;
            while k < cfg.n {
                self.hairs.push(Hair::new(&cfg, k));
                k += 1.0;
            }
        }
        let plan = Plan { st, look, count, taper_end: b.taper_end, size: b.size };
        self.t.settle(passes, total, &plan, |_, site| Some(SiteK { site: *site, k: width_factor(s, site, flat) }));
        let nset = self.t.settled.len();
        let nsites = count as usize;
        // The settled stretch: every hair point between two settled sites.
        let mut fresh: Vec<Piece> = Vec::new();
        {
            let (settled, hairs) = (&self.t.settled, &mut self.hairs);
            let mut sink = |fine: bool, shade: usize, pts: &[V]| fresh.push(piece(fine, shade, pts));
            while self.d <= total + 1e-6 {
                let (i, u) = locate(nsites, st, min(self.d, total));
                if i + 1 >= nset {
                    break;
                }
                let at = blend(&settled[i].site, settled[i].k, &settled[i + 1].site, settled[i + 1].k, u);
                let dcur = self.d;
                self.d += cfg.step;
                for h in hairs.iter_mut() {
                    h.step(&cfg, dcur, &at, &mut sink);
                }
            }
            for h in hairs.iter_mut() {
                h.give_out(GIVE_OUT, &mut sink);
            }
        }
        // The last stretch, worked out from copies of the hairs as they stand.
        let tail_sites: Vec<SiteK> = (nset..nsites)
            .map(|i| {
                let site = self.t.site(passes, i as f64 * st, look, total);
                SiteK { site, k: width_factor(s, &site, flat) }
            })
            .collect();
        let mut tail: Vec<Piece> = Vec::new();
        let mut hairs = self.hairs.clone();
        let mut d = self.d;
        {
            let mut sink = |fine: bool, shade: usize, pts: &[V]| tail.push(piece(fine, shade, pts));
            let get = |i: usize| if i < nset { &self.t.settled[i] } else { &tail_sites[i - nset] };
            while d <= total + 1e-6 {
                let dcur = d;
                d += cfg.step;
                let (i, u) = locate(nsites, st, min(dcur, total));
                let (a, c) = (get(i), get(i + 1));
                let at = blend(&a.site, a.k, &c.site, c.k, u);
                for h in hairs.iter_mut() {
                    h.step(&cfg, dcur, &at, &mut sink);
                }
            }
            for h in hairs.iter_mut() {
                h.end(&mut sink);
            }
        }
        let [w0, w1] = cfg.widths();
        Some(BristlesNow { fresh, tail, epoch: self.epoch, colours: cfg.tones, widths: [w0, w1], past_cap: count > FINISHED_MAX_SITES })
    }
}
