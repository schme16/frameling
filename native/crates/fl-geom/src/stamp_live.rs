//! A stamp line that grows a point at a time, laid out without starting over (`LiveStamps`).
//!
//! The stamps of a line are a plain function of its points (`tip_shapes::stamp_list`): the points are smoothed a few passes, the
//! smoothed line is cut every `step` along it, and each cut gets a stamp that looks a little way either side to find which way the line
//! runs. Stamp number `i` therefore only depends on the line up to `i * step + look`, and a point of the smoothed line only on the points a
//! few either side of it. So when the line grows, every stamp whose reach is well inside what the line already settled is the same
//! stamp it was: this keeps those (`settled`) and works out only the few at the end again (`tail`).
//!
//! Nothing here changes how a line looks: what it gives is, stamp for stamp, what `stamp_list` gives for the same points (a test holds it
//! to that, bit for bit). A line so long that its stamps would hit `MAX_STAMPS` has them spread over the whole line, so every stamp moves as
//! the line grows and none can be kept: all are made again each time (`update` then has no settled stamps), still from the smoothed line it keeps.

use crate::js::{hypot, max, min, round};
use crate::tip::resolve_tip;
use crate::tip_shapes::{MAX_STAMPS, Pp, Rings, Site, StampSpec, flat_pressure, site_on};
use fl_format::types::StrokeShape;

/// What the stamps of a growing line are right now: the ones that will not change, and the few at the end that still may.
pub struct StampsNow<'a> {
    /// The stamps that are settled, in order (the ones too small to draw left out), each as its rings of points.
    pub settled: &'a [Rings],
    /// The stamps after them, worked out again this time.
    pub tail: Vec<Rings>,
    /// Changes when the settled stamps were thrown away and started again (another brush, another start of the line).
    pub epoch: u64,
    /// Every stamp is one ring (so the stamps can be laid as one path).
    pub single_ring: bool,
}

/// The kept work of one growing line, whatever is laid along it (`T` is what one settled place holds): the smoothed line, how far along
/// it each point is, and the places already settled. `LiveStamps` lays stamps on it, `bristle_live::LiveBristles` the spine the bristles follow.
pub(crate) struct Tracked<T> {
    pub(crate) epoch: u64,
    key: String,
    flat: bool,
    /// The points as given, to find where a new list stops matching the last one.
    raw: Vec<[f64; 3]>,
    /// How many points `levels[0]` had once `raw[r]` was taken in.
    len_after: Vec<usize>,
    /// The line with points closer than a quarter of a pixel left out (0), then after each smoothing pass.
    levels: Vec<Vec<Pp>>,
    /// How far along the line each point of the last level is.
    cum: Vec<f64>,
    /// The places already settled, and which place (counting the ones that make nothing) comes next.
    pub(crate) settled: Vec<T>,
    next: usize,
    /// The last point of the smoothed line the settled places looked at.
    dep: usize,
}

impl<T> Default for Tracked<T> {
    fn default() -> Self {
        Tracked { epoch: 0, key: String::new(), flat: false, raw: Vec::new(), len_after: Vec::new(), levels: Vec::new(), cum: Vec::new(), settled: Vec::new(), next: 0, dep: 0 }
    }
}

/// How places are spread along a line (`Tracked::settle`).
pub(crate) struct Plan {
    /// The distance between places.
    pub st: f64,
    /// How far either side of a place the line is looked at for the way it runs.
    pub look: f64,
    /// How many places the whole line has.
    pub count: f64,
    /// The line's taper at its end (0 for none), and the brush size.
    pub taper_end: f64,
    pub size: f64,
}

impl<T> Tracked<T> {
    fn reset(&mut self) {
        let epoch = self.epoch + 1;
        *self = Tracked { epoch, ..Default::default() };
    }

    /// Takes in the line `input` (x, y and pressure of each point) as it is now, smoothed `passes` times. `key` is everything about the line other
    /// than its points that changes where places go (a change starts the line again). Returns how long the smoothed line is, None when it has
    /// too few points or no length.
    pub(crate) fn sync(&mut self, key: String, flat: bool, passes: usize, input: &[[f64; 3]]) -> Option<f64> {
        if key != self.key || flat != self.flat {
            self.reset();
            self.key = key;
            self.flat = flat;
        }
        // Where the points stop matching the ones before.
        let mut same = self.raw.iter().zip(input).take_while(|(a, b)| a == b).count();
        let mut kept0 = if same == 0 { 0 } else { self.len_after[same - 1] };
        if self.next > 0 && kept0 < self.dep + passes + 1 {
            // A change reaching back into what the settled places looked at.
            let (key, flat) = (std::mem::take(&mut self.key), self.flat);
            self.reset();
            self.key = key;
            self.flat = flat;
            (same, kept0) = (0, 0);
        }
        self.raw.truncate(same);
        self.len_after.truncate(same);
        if self.levels.len() != passes + 1 {
            self.levels = vec![Vec::new(); passes + 1];
            self.cum.clear();
        }
        self.levels[0].truncate(kept0);
        for p in &input[same..] {
            let l = &mut self.levels[0];
            // A point not more than a quarter of a pixel from the last kept one adds nothing.
            match l.last() {
                Some(q) if !(hypot(p[0] - q.x, p[1] - q.y) > 0.25) => {}
                _ => l.push(Pp { x: p[0], y: p[1], p: p[2] }),
            }
            self.len_after.push(l.len());
            self.raw.push(*p);
        }
        // The smoothing passes, redone from the first point the change can have reached.
        let n = self.levels[0].len();
        for j in 1..=passes {
            let from = kept0.saturating_sub(j + 1).min(self.levels[j].len());
            let (lo, hi) = self.levels.split_at_mut(j);
            let (prev, this) = (&lo[j - 1], &mut hi[0]);
            this.truncate(from);
            for i in from..n {
                this.push(if i == 0 || i == n - 1 {
                    prev[i]
                } else {
                    Pp { x: (prev[i - 1].x + 2.0 * prev[i].x + prev[i + 1].x) / 4.0, y: (prev[i - 1].y + 2.0 * prev[i].y + prev[i + 1].y) / 4.0, p: prev[i].p }
                });
            }
        }
        let pts = &self.levels[passes];
        let from = kept0.saturating_sub(passes + 1).min(self.cum.len());
        self.cum.truncate(from);
        if self.cum.is_empty() {
            self.cum.push(0.0);
        }
        for i in self.cum.len()..n {
            let last = self.cum[i - 1];
            self.cum.push(last + hypot(pts[i].x - pts[i - 1].x, pts[i].y - pts[i - 1].y));
        }
        let total = *self.cum.last()?;
        if n < 2 || !(total > 0.0) {
            return None;
        }
        Some(total)
    }

    /// The place `d` along the line the last `sync` took in (`passes` smoothing passes), the way it runs looked at `look` either side.
    pub(crate) fn site(&self, passes: usize, d: f64, look: f64, total: f64) -> Site {
        site_on(&self.levels[passes], &self.cum, d, look, total)
    }

    /// Settles the places whose neighbourhood no later point can change, making each with `make` (which gives None for one that makes nothing).
    pub(crate) fn settle(&mut self, passes: usize, total: f64, p: &Plan, mut make: impl FnMut(usize, &Site) -> Option<T>) {
        let n = self.levels[passes].len();
        // The settled part of the smoothed line: a point is settled when no later point can change it.
        let stable = (n >= passes + 3).then(|| n - 2 - passes).filter(|k| *k >= 1);
        let settle_to = stable.map(|k| self.cum[k]).filter(|l| *l >= 1.5 * p.st);
        let Some(reach) = settle_to else { return };
        loop {
            let i = self.next as f64;
            let d = i * p.st;
            let ahead = d + p.look;
            // Seen from the end of the line, the taper at the end only stays put once the place is far enough from it.
            let free = p.taper_end <= 0.0 || reach - d + p.size * 0.25 >= p.taper_end;
            if i >= p.count || ahead > reach || !free {
                break;
            }
            let site = self.site(passes, d, p.look, total);
            self.settled.extend(make(self.next, &site));
            self.next += 1;
            if let Some(k) = stable {
                self.dep = self.dep.max(k);
            }
        }
    }

    /// How many places are settled (counting the ones that made nothing).
    pub(crate) fn settled_count(&self) -> usize {
        self.next
    }
}

/// The kept work of one growing stamp line. Give it the same line's points again and again as they grow.
#[derive(Default)]
pub struct LiveStamps {
    t: Tracked<Rings>,
}

impl LiveStamps {
    pub fn new() -> Self {
        Self::default()
    }

    /// The stamps of the line `input` (x, y and pressure of each point) drawn with `s`'s brush (`s` needs no points; its colour and opacity are the caller's to paint with).
    /// None when the line has too few points or no length (the caller shows it the whole way).
    pub fn update(&mut self, s: &StrokeShape, input: &[[f64; 3]]) -> Option<StampsNow<'_>> {
        let tip = s.brush.tip.as_ref()?;
        let t = resolve_tip(tip);
        if t.kind.as_str() != "stamp" || input.is_empty() {
            return None;
        }
        let b = &s.brush;
        let passes = round(b.streamline * 3.0).max(0.0) as usize;
        // Anything about the line other than its points that changes where the stamps go and how big they are starts it again. Its colour and
        // opacity do not: they are only what the stamps are painted with, and the caller paints with its own (a line whose opacity follows the
        // pressure changes it with every point),.
        let key = format!("{}|{:?}|{:?}", serde_json::to_string(&s.brush).unwrap_or_default(), s.real_pressure, s.id);
        let flat = flat_pressure(s, input.iter().map(|p| p[2]));
        let total = self.t.sync(key, flat, passes, input)?;
        let st = max(0.5, t.spacing * b.size);
        let spec = StampSpec::new(s, &t, flat);
        if total / st + 1.0 > MAX_STAMPS {
            // So long that the stamps are spread over the whole line, so every one moves as it grows: all are made again each time (from
            // the smoothed line kept above, which is the cheap part), and none is settled.
            let st = total / (MAX_STAMPS - 1.0);
            let look = min(st * 0.75, total / 2.0);
            let count = (total / st).floor() + 1.0;
            let mut tail = Vec::new();
            let mut i = 0usize;
            while (i as f64) < count {
                tail.extend(spec.rings_at(i, &self.t.site(passes, i as f64 * st, look, total)));
                i += 1;
            }
            return Some(StampsNow { settled: &[], tail, epoch: u64::MAX, single_ring: spec.rings.len() == 1 });
        }
        let count = (total / st).floor() + 1.0;
        let look = min(st * 0.75, total / 2.0);
        let plan = Plan { st, look, count, taper_end: b.taper_end, size: b.size };
        self.t.settle(passes, total, &plan, |i, site| spec.rings_at(i, site));
        let mut tail = Vec::new();
        let mut i = self.t.settled_count();
        while (i as f64) < count {
            let site = self.t.site(passes, i as f64 * st, look, total);
            tail.extend(spec.rings_at(i, &site));
            i += 1;
        }
        Some(StampsNow { settled: &self.t.settled, tail, epoch: self.t.epoch, single_ring: spec.rings.len() == 1 })
    }
}
