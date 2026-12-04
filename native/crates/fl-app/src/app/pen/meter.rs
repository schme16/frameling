//! How the pen input is doing: samples a second, how many a frame holds, and how long a sample waits. The numbers behind
//! `--pen-debug`, and what the throughput check reads.
//!
//! Three times, all on our own clock and all per sample: **listener** (the thread woke for it, to it joining the queue: for X11
//! that is asking where the pen is), **queue** (joining the queue to the frame taking it: at most a frame) and **total** (the sum:
//! the thread had it to the frame had it). **Device lag** is how long the sample sat before the thread woke, which X11's own
//! clock lets us estimate. Frames over 20 ms are counted too: that is the budget under a pen.

use super::sample::RawPen;
use std::collections::VecDeque;

const KEEP: usize = 2000;
/// The frame budget under a pen, in seconds.
pub const FRAME_BUDGET: f64 = 0.020;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spread {
    pub median: f64,
    pub p95: f64,
    pub max: f64,
}

/// The median, the 95th percentile and the largest of some numbers (nearest rank), or zeros for none.
pub fn spread(values: &[f64]) -> Spread {
    if values.is_empty() {
        return Spread::default();
    }
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let at = |p: f64| v[((p * v.len() as f64).ceil() as usize).clamp(1, v.len()) - 1];
    Spread { median: at(0.5), p95: at(0.95), max: *v.last().unwrap() }
}

#[derive(Default)]
pub struct Meter {
    /// When each pen sample was taken (our clock), the last second's worth, for the rate.
    stamps: VecDeque<f64>,
    listener: VecDeque<f64>,
    queue: VecDeque<f64>,
    total: VecDeque<f64>,
    lag: VecDeque<f64>,
    /// How many samples each of the last frames held.
    per_frame: VecDeque<usize>,
    pub frames: u64,
    pub slow_frames: u64,
    /// The longest a frame's work took, in seconds.
    pub worst_frame: f64,
    /// How long each frame's work took since the last `restart_frames`, in seconds (the first twenty thousand).
    pub frame_times: Vec<f64>,
    /// How long between each frame's start and the one before, since the last `restart_frames`, in seconds (what a person sees as
    /// smoothness: it includes the drawing after the frame's own work, and any wait for the card).
    pub gaps: Vec<f64>,
    last_began: Option<f64>,
    pub samples: u64,
    /// The rate the last stroke ran at, held until the next one (the live rate falls to 0 the moment the pen stops).
    held_rate: f64,
}

fn keep(q: &mut VecDeque<f64>, v: f64) {
    if q.len() >= KEEP {
        q.pop_front();
    }
    q.push_back(v);
}

impl Meter {
    /// A frame took its work's time, from taking the samples to the end of the frame, in seconds.
    pub fn frame_took(&mut self, secs: f64) {
        self.frames += 1;
        if self.frame_times.len() < 20_000 {
            self.frame_times.push(secs);
        }
        self.worst_frame = self.worst_frame.max(secs);
        if secs > FRAME_BUDGET {
            self.slow_frames += 1;
        }
    }

    /// A frame began at `now` (our clock, seconds): the time since the last one's start is a gap.
    pub fn began(&mut self, now: f64) {
        if let Some(last) = self.last_began {
            if self.gaps.len() < 20_000 {
                self.gaps.push(now - last);
            }
        }
        self.last_began = Some(now);
    }

    /// Starts the frame counts over (a stroke or a drag begins).
    pub fn restart_frames(&mut self) {
        self.gaps.clear();
        self.worst_frame = 0.0;
        (self.frames, self.slow_frames) = (0, 0);
        self.frame_times.clear();
    }

    /// The median, 95th percentile and longest frame since `restart_frames`, in milliseconds.
    pub fn frame_spread_ms(&self) -> Spread {
        let s = spread(&self.frame_times);
        Spread { median: s.median * 1000.0, p95: s.p95 * 1000.0, max: s.max * 1000.0 }
    }

    /// A frame took these samples at `now` (our clock, seconds). Only pen samples count: a mouse's come a frame at a time and have
    /// no listener of their own.
    pub fn feed(&mut self, taken: &[RawPen], now: f64) {        let pen: Vec<&RawPen> = taken.iter().filter(|s| s.source.is_pen()).collect();
        if self.per_frame.len() >= 240 {
            self.per_frame.pop_front();
        }
        self.per_frame.push_back(pen.len());
        for s in pen {
            self.samples += 1;
            self.stamps.push_back(s.queued);
            keep(&mut self.listener, (s.queued - s.arrived).max(0.0));
            keep(&mut self.queue, (now - s.queued).max(0.0));
            keep(&mut self.total, (now - s.arrived).max(0.0));
            if s.lag > 0.0 {
                keep(&mut self.lag, s.lag);
            }
        }
        let live = self.per_second(now);
        if live > 0.0 {
            self.held_rate = live;
        }
        while self.stamps.front().is_some_and(|t| now - t > 1.0) {
            self.stamps.pop_front();
        }
    }

    /// The rate of the last stroke, in samples a second.
    pub fn last_rate(&self) -> f64 {
        self.held_rate
    }

    /// Pen samples in the last second.
    pub fn per_second(&self, now: f64) -> f64 {
        match (self.stamps.front(), self.stamps.back()) {
            (Some(a), Some(b)) if self.stamps.len() > 1 && b > a => (self.stamps.len() - 1) as f64 / (b - a),
            _ => {
                let _ = now;
                0.0
            }
        }
    }

    fn of(q: &VecDeque<f64>) -> Spread {
        spread(&q.iter().copied().collect::<Vec<_>>())
    }
    pub fn listener(&self) -> Spread {
        Self::of(&self.listener)
    }
    pub fn queue(&self) -> Spread {
        Self::of(&self.queue)
    }
    pub fn total(&self) -> Spread {
        Self::of(&self.total)
    }
    pub fn device_lag(&self) -> Spread {
        Self::of(&self.lag)
    }
    /// Samples in a frame: the usual and the most.
    pub fn per_frame(&self) -> (usize, usize) {
        // Frames with no pen sample in them (the pen at rest, a menu opening) say nothing about how a stroke arrives.
        let v: Vec<f64> = self.per_frame.iter().filter(|n| **n > 0).map(|n| *n as f64).collect();
        let s = spread(&v);
        (s.median as usize, s.max as usize)
    }

    /// One line for the log: what the pen is doing, in plain numbers.
    pub fn line(&self, now: f64) -> String {
        let (typical, most) = self.per_frame();
        let (l, q, t, d) = (self.listener(), self.queue(), self.total(), self.device_lag());
        format!(
            "pen: {} samples in all, {:.0} samples/s, {typical} a frame (most {most}); listener {:.2}/{:.2} ms, queue {:.2}/{:.2} ms, total {:.2}/{:.2} ms (median/p95), device lag {:.2}/{:.2} ms; {} of {} frames over 20 ms",
            self.samples,
            self.per_second(now),
            l.median * 1e3,
            l.p95 * 1e3,
            q.median * 1e3,
            q.p95 * 1e3,
            t.median * 1e3,
            t.p95 * 1e3,
            d.median * 1e3,
            d.p95 * 1e3,
            self.slow_frames,
            self.frames
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::sample::Source;
    use super::*;

    fn s(arrived: f64, queued: f64, source: Source) -> RawPen {
        RawPen { arrived, queued, source, ..Default::default() }
    }

    #[test]
    fn the_spread_is_the_median_the_95th_and_the_largest() {
        let v: Vec<f64> = (1..=100).map(|i| i as f64).collect();
        assert_eq!(spread(&v), Spread { median: 50.0, p95: 95.0, max: 100.0 });
        assert_eq!(spread(&[]), Spread::default());
        assert_eq!(spread(&[3.0]), Spread { median: 3.0, p95: 3.0, max: 3.0 });
        // Unsorted, with a spike: the spike is the max and (with 20 samples) the 95th.
        let mut w = vec![1.0; 19];
        w.push(40.0);
        let sp = spread(&w);
        assert_eq!((sp.median, sp.p95, sp.max), (1.0, 1.0, 40.0));
    }

    #[test]
    fn the_rate_is_the_samples_over_the_time_they_took() {
        let mut m = Meter::default();
        // 200 samples a second for half a second, taken a frame (16 ms) at a time.
        let mut t = 0.0;
        let mut batch = Vec::new();
        for i in 0..100 {
            batch.push(s(i as f64 * 0.005, i as f64 * 0.005 + 0.0002, Source::X11));
            if i % 3 == 2 {
                t = i as f64 * 0.005 + 0.001;
                m.feed(&batch, t);
                batch.clear();
            }
        }
        assert!((m.per_second(t) - 200.0).abs() < 1.0, "{}", m.per_second(t));
        assert!((m.last_rate() - 200.0).abs() < 1.0);
        assert_eq!(m.per_frame(), (3, 3));
        assert_eq!(m.slow_frames, 0);
    }

    #[test]
    fn the_three_times_are_each_samples_own() {
        let mut m = Meter::default();
        m.feed(&[s(1.000, 1.002, Source::X11), s(1.004, 1.005, Source::Wayland)], 1.010);
        m.frame_took(0.030);
        assert!((m.listener().max - 0.002).abs() < 1e-12);
        assert!((m.queue().max - 0.008).abs() < 1e-12);
        assert!((m.total().max - 0.010).abs() < 1e-12);
        assert_eq!(m.slow_frames, 1);
    }

    #[test]
    fn a_mouse_is_not_counted_as_a_pen() {
        let mut m = Meter::default();
        m.feed(&[s(1.0, 1.0, Source::Mouse), s(1.0, 1.0, Source::Touch)], 1.1);
        assert_eq!(m.samples, 0);
        assert_eq!(m.per_frame(), (0, 0));
    }
}
