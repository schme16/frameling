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
use crate::tip_shapes::{MAX_STAMPS, Pp, Rings, StampSpec, flat_pressure, site_on};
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

/// The kept work of one growing stamp line. Give it the same line's points again and again as they grow.
#[derive(Default)]
pub struct LiveStamps {
    epoch: u64,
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
    /// The stamps already settled, and which stamp (counting the ones too small to draw) comes next.
    settled: Vec<Rings>,
    next: usize,
    /// The last point of the smoothed line the settled stamps looked at.
    dep: usize,
}

impl LiveStamps {
    pub fn new() -> Self {
        Self::default()
    }

    fn reset(&mut self) {
        let epoch = self.epoch + 1;
        *self = LiveStamps { epoch, ..Default::default() };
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
        if key != self.key || flat != self.flat {
            self.reset();
            self.key = key;
            self.flat = flat;
        }
        // Where the points stop matching the ones before.
        let mut same = self.raw.iter().zip(input).take_while(|(a, b)| a == b).count();
        let mut kept0 = if same == 0 { 0 } else { self.len_after[same - 1] };
        if self.next > 0 && kept0 < self.dep + passes + 1 {
            // A change reaching back into what the settled stamps looked at.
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
                tail.extend(spec.rings_at(i, &site_on(pts, &self.cum, i as f64 * st, look, total)));
                i += 1;
            }
            return Some(StampsNow { settled: &[], tail, epoch: u64::MAX, single_ring: spec.rings.len() == 1 });
        }
        let count = (total / st).floor() + 1.0;
        let look = min(st * 0.75, total / 2.0);
        // The settled part of the smoothed line: a point is settled when no later point can change it.
        let stable = (n >= passes + 3).then(|| n - 2 - passes).filter(|k| *k >= 1);
        let settle_to = stable.map(|k| self.cum[k]).filter(|l| *l >= 1.5 * st);
        if let Some(reach) = settle_to {
            loop {
                let i = self.next as f64;
                let d = i * st;
                let ahead = d + look;
                // Seen from the end of the line, the taper at the end only stays put once the stamp is far enough from it.
                let free = b.taper_end <= 0.0 || reach - d + b.size * 0.25 >= b.taper_end;
                if i >= count || ahead > reach || !free {
                    break;
                }
                let site = site_on(pts, &self.cum, d, look, total);
                self.settled.extend(spec.rings_at(self.next, &site));
                self.next += 1;
                if let Some(k) = stable {
                    self.dep = self.dep.max(k);
                }
            }
        }
        let mut tail = Vec::new();
        let mut i = self.next;
        while (i as f64) < count {
            let site = site_on(pts, &self.cum, i as f64 * st, look, total);
            tail.extend(spec.rings_at(i, &site));
            i += 1;
        }
        Some(StampsNow { settled: &self.settled, tail, epoch: self.epoch, single_ring: spec.rings.len() == 1 })
    }
}
