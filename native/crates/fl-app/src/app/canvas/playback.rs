//! Playing, and stepping through frames: how a clip plays (`src/core/clipPlay.ts`), which frames play (`src/timeline/playback.ts`,
//! `inout.ts`) and the loop that moves the playhead at the document's frame rate.
//!
//! The frame is worked out from the clock every tick (elapsed time x fps), not by adding one each time, so a slow tick skips
//! frames and the animation stays in time instead of drifting behind. It plays the clip picked in the timeline if there is one,
//! otherwise the play range (in and out), otherwise the whole animation. At the end it loops (when looping is on) or stops on the
//! last frame. Pure: the caller hands in the clock and applies what comes back.

use super::view::js_round;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Reverse,
    PingPong,
    PingPongReverse,
}

impl Direction {
    pub fn from_name(s: &str) -> Option<Direction> {
        match s {
            "forward" => Some(Direction::Forward),
            "reverse" => Some(Direction::Reverse),
            "pingpong" => Some(Direction::PingPong),
            "pingpong-reverse" => Some(Direction::PingPongReverse),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Direction::Forward => "forward",
            Direction::Reverse => "reverse",
            Direction::PingPong => "pingpong",
            Direction::PingPongReverse => "pingpong-reverse",
        }
    }
    pub fn is_reversed(self) -> bool {
        matches!(self, Direction::Reverse | Direction::PingPongReverse)
    }
    pub fn is_back_and_forth(self) -> bool {
        matches!(self, Direction::PingPong | Direction::PingPongReverse)
    }
}

pub const MAX_REPEAT: f64 = 999.0;

/// A repeat count as a whole number from 1 to 999, or None when it is not one.
pub fn clean_repeat(v: Option<f64>) -> Option<f64> {
    let v = v.filter(|v| v.is_finite())?;
    let n = js_round(v);
    (1.0..=MAX_REPEAT).contains(&n).then_some(n)
}

/// The direction a clip says, forward when none is set.
pub fn clip_direction(c: &Value) -> Direction {
    c.get("direction").and_then(Value::as_str).and_then(Direction::from_name).unwrap_or(Direction::Forward)
}

/// How many passes a clip plays: infinity when it loops forever.
pub fn clip_plays(c: &Value) -> f64 {
    if c.get("loop").is_some_and(|l| l.as_bool().unwrap_or(false) || l.as_f64().is_some_and(|x| x != 0.0)) {
        return f64::INFINITY;
    }
    clean_repeat(c.get("repeat").and_then(Value::as_f64)).unwrap_or(1.0)
}

/// How many frames one pass shows before it starts again (the turn frames count once).
pub fn cycle_length(len: f64, dir: Direction) -> f64 {
    if len <= 1.0 {
        return 1.0;
    }
    if dir.is_back_and_forth() { 2.0 * len - 2.0 } else { len }
}

/// The position (0 = the clip's first frame) the `i`th step of one pass shows.
fn cycle_position(i: f64, n: f64, dir: Direction) -> f64 {
    match dir {
        Direction::Forward => i,
        Direction::Reverse => n - 1.0 - i,
        Direction::PingPong => {
            if n <= 1.0 { 0.0 } else if i < n { i } else { 2.0 * n - 2.0 - i }
        }
        Direction::PingPongReverse => {
            if n <= 1.0 { 0.0 } else if i < n { n - 1.0 - i } else { i - n + 1.0 }
        }
    }
}

/// The position it ends on (and holds) after its last pass. Back and forth ends where its last direction ends, so it depends on
/// how many directions it plays (`plays`, one when not said).
pub fn hold_position(len: f64, dir: Direction, plays: f64) -> f64 {
    let n = len.max(1.0);
    let odd = !plays.is_finite() || plays % 2.0 == 1.0;
    match dir {
        Direction::Reverse => 0.0,
        Direction::PingPong => if odd { n - 1.0 } else { 0.0 },
        Direction::PingPongReverse => if odd { 0.0 } else { n - 1.0 },
        Direction::Forward => n - 1.0,
    }
}

/// The position it starts on.
pub fn entry_position(len: f64, dir: Direction) -> f64 {
    if dir.is_reversed() { len.max(1.0) - 1.0 } else { 0.0 }
}

/// Where playback is after `idx` steps (0 = the first frame shown) through `len` frames: the position (0 = the clip's first
/// frame), or done once the last pass has finished (the position is then the one it holds).
pub fn directed_position(idx: f64, len: f64, dir: Direction, plays: f64) -> (f64, bool) {
    let n = len.max(1.0);
    let back = dir.is_back_and_forth();
    // Back and forth counts each direction once: N of them show N * (n - 1) + 1 frames (the turns once). The rest count passes.
    let total = if back && n > 1.0 { plays * (n - 1.0) + 1.0 } else { plays * cycle_length(n, dir) };
    if total.is_finite() && idx >= total {
        return (hold_position(n, dir, plays), true);
    }
    if n == 1.0 {
        return (0.0, false);
    }
    let cycle = cycle_length(n, dir);
    (cycle_position(idx.max(0.0) % cycle, n, dir), false)
}

/// The step count that shows `pos` going the way the clip plays (for carrying on from a frame somebody picked).
pub fn index_of_position(pos: f64, len: f64, dir: Direction) -> f64 {
    let n = len.max(1.0);
    let p = pos.min(n - 1.0).max(0.0);
    if dir.is_reversed() { n - 1.0 - p } else { p }
}

/// The in and out range, kept inside the animation, or None when there isn't one (or it no longer fits).
pub fn in_out_range(doc: &Value) -> Option<(f64, f64)> {
    let io = doc.get("inOut").filter(|v| !v.is_null())?;
    let (a, b) = (io.get("start").and_then(Value::as_f64)?, io.get("end").and_then(Value::as_f64)?);
    let last = (doc.get("length").and_then(Value::as_f64).unwrap_or(1.0) - 1.0).max(0.0);
    let start = a.min(b).min(last).max(0.0);
    let end = a.max(b).min(last).max(0.0);
    // Covering everything is the same as no range at all.
    if start == 0.0 && end == last { None } else { Some((start, end)) }
}

/// The first and last frame (inclusive) that play: the chosen clip, else the play range set on the ruler (in and out), else the
/// whole animation. A clip also says which way it plays (`direction`, None when it says nothing, so the toolbar's back and forth
/// switch decides) and how many times (`plays`, infinity when it loops forever).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayRange {
    pub start: f64,
    pub end: f64,
    pub clip_loops: bool,
    pub direction: Option<Direction>,
    pub plays: f64,
}

pub fn play_range(doc: &Value, clip_id: Option<&str>) -> PlayRange {
    let last = (doc.get("length").and_then(Value::as_f64).unwrap_or(1.0) - 1.0).max(0.0);
    let clip = clip_id.and_then(|id| doc.get("clips").and_then(Value::as_array)?.iter().find(|c| c.get("id").and_then(Value::as_str) == Some(id)));
    let Some(clip) = clip else {
        return match in_out_range(doc) {
            Some((start, end)) => PlayRange { start, end, clip_loops: true, direction: None, plays: f64::INFINITY },
            None => PlayRange { start: 0.0, end: last, clip_loops: true, direction: None, plays: f64::INFINITY },
        };
    };
    let cs = clip.get("start").and_then(Value::as_f64).unwrap_or(0.0);
    let ce = clip.get("end").and_then(Value::as_f64).unwrap_or(0.0);
    let start = cs.min(last).max(0.0);
    let plays = clip_plays(clip);
    let has_direction = clip.get("direction").is_some_and(|d| d.as_str().is_some_and(|s| !s.is_empty()));
    PlayRange { start, end: start.max(ce.min(last)), clip_loops: plays.is_infinite(), direction: has_direction.then(|| clip_direction(clip)), plays }
}

/// How the picked range plays right now: which way, and how many times (the Loop switch only matters when the clip says forever).
fn playing(r: &PlayRange, loop_playback: bool, ping_pong: bool) -> (Direction, f64) {
    // The toolbar's back and forth switch plays there and back (two directions) each time, so a plain "once" is a full trip.
    let bounce_switch = r.direction.is_none() && ping_pong;
    let dir = r.direction.unwrap_or(if ping_pong { Direction::PingPong } else { Direction::Forward });
    let plays = if r.plays.is_finite() {
        if bounce_switch { r.plays * 2.0 } else { r.plays }
    } else if loop_playback {
        f64::INFINITY
    } else if bounce_switch {
        2.0
    } else {
        1.0
    };
    (dir, plays)
}

/// The next `count` frames playback will show after `from`, in order, following the loop (or stopping at the end).
pub fn upcoming_frames(doc: &Value, from: f64, count: usize, loop_playback: bool, clip_id: Option<&str>, ping_pong: bool) -> Vec<f64> {
    let r = play_range(doc, clip_id);
    let len = r.end - r.start + 1.0;
    let mut out = Vec::new();
    if from < r.start || from > r.end {
        return out;
    }
    let (dir, plays) = playing(&r, loop_playback, ping_pong);
    let at = index_of_position(from - r.start, len, dir);
    for k in 1..=count {
        let (pos, done) = directed_position(at + k as f64, len, dir, plays);
        if done {
            break;
        }
        let f = r.start + pos;
        if f == from {
            continue;
        }
        if out.contains(&f) {
            break;
        }
        out.push(f);
    }
    out
}

/// Frames next to `frame` (nearest first, alternating forward and back), for drawing ahead while paused.
pub fn neighbour_frames(frame: f64, length: f64, reach: usize) -> Vec<f64> {
    let mut out = Vec::new();
    for k in 1..=reach {
        let k = k as f64;
        if frame + k < length {
            out.push(frame + k);
        }
        if frame - k >= 0.0 {
            out.push(frame - k);
        }
    }
    out
}

/// Where the playhead goes for a jump to `frame` (kept inside the animation).
pub fn go_to(doc: &Value, frame: f64) -> f64 {
    let length = doc.get("length").and_then(Value::as_f64).unwrap_or(1.0);
    js_round(frame).min(length - 1.0).max(0.0)
}

/// Where Previous or Next drawing (key) goes on the active layer (or the top one), or None when there isn't one.
pub fn step_key(doc: &Value, active_layer: Option<&str>, frame: f64, next: bool) -> Option<f64> {
    let layers = doc.get("layers").and_then(Value::as_array)?;
    let layer = active_layer.and_then(|id| layers.iter().find(|l| l.get("id").and_then(Value::as_str) == Some(id))).or(layers.last())?;
    let mut to = None;
    for c in layer.get("cels").and_then(Value::as_array).into_iter().flatten() {
        let start = c.get("start").and_then(Value::as_f64).unwrap_or(0.0);
        if !next && start < frame {
            to = Some(start);
        }
        if next && start > frame {
            to = Some(start);
            break;
        }
    }
    to
}

/// What the loop needs to know each time it is asked.
#[derive(Clone, Copy)]
pub struct PlayState<'a> {
    pub doc: &'a Value,
    pub clip_id: Option<&'a str>,
    pub loop_playback: bool,
    pub ping_pong: bool,
    /// Where the playhead is now.
    pub frame: f64,
}

/// What to do with the playhead: a new frame, and whether playing has ended.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayUpdate {
    pub frame: Option<f64>,
    pub stopped: bool,
}

/// A tick later than this after the last one is a stall (hidden window, busy page): carry on from here, don't jump.
const STALL_MS: f64 = 500.0;

#[derive(Clone, Copy, Debug)]
struct Run {
    /// Clock time the current stretch started, and where in the range it started (0 = first frame of the range).
    t0: f64,
    from: f64,
    last_tick: f64,
    /// How many passes it has finished, to tell a loop it has come round.
    pass: f64,
    /// The frame we last wrote, to spot someone else moving the playhead.
    shown: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Playback {
    run: Option<Run>,
    /// Set for a tick when a repeating clip came round to its start again.
    pub came_round: bool,
}

impl Playback {
    pub fn is_running(&self) -> bool {
        self.run.is_some()
    }

    pub fn stop(&mut self) {
        self.run = None;
    }

    /// Playing was switched on: starts the clock, from the frame the playhead is on (or the start of the range).
    pub fn begin(&mut self, s: &PlayState, now: f64) -> PlayUpdate {
        let r = play_range(s.doc, s.clip_id);
        let len = r.end - r.start + 1.0;
        let (dir, plays) = playing(&r, s.loop_playback, s.ping_pong);
        let mut f = s.frame;
        // Pressed on a frame outside the range, or on the frame a finished clip holds: start from the beginning.
        let hold = r.start + hold_position(len, dir, plays);
        if f < r.start || f > r.end || (plays.is_finite() && f == hold && r.end > r.start) {
            f = r.start + entry_position(len, dir);
        }
        self.run = Some(Run { t0: now, from: index_of_position(f - r.start, len, dir), last_tick: now, pass: 0.0, shown: f });
        PlayUpdate { frame: (f != s.frame).then_some(f), stopped: false }
    }

    /// A frame the clock chose was held back by the frame rate limit: what is on screen is still the old one, so the next tick doesn't
    /// take the difference for someone scrubbing.
    pub fn unshow(&mut self, on_screen: f64) {
        if let Some(r) = self.run.as_mut() {
            r.shown = on_screen;
        }
    }

    /// One tick of the clock while playing.
    pub fn tick(&mut self, s: &PlayState, now: f64) -> PlayUpdate {
        self.came_round = false;
        let Some(cur) = self.run.as_mut() else { return PlayUpdate::default() };
        let r = play_range(s.doc, s.clip_id);
        let len = r.end - r.start + 1.0;
        let (dir, plays) = playing(&r, s.loop_playback, s.ping_pong);
        // Someone scrubbed (or stepped) while it was playing: carry on from where they put it.
        if s.frame != cur.shown && s.frame >= r.start && s.frame <= r.end {
            cur.t0 = now;
            cur.from = index_of_position(s.frame - r.start, len, dir);
            cur.pass = 0.0;
            cur.shown = s.frame;
        } else if now - cur.last_tick > STALL_MS {
            cur.t0 = now;
            cur.from = index_of_position(cur.shown - r.start, len, dir);
            cur.pass = 0.0;
        }
        cur.last_tick = now;
        let fps = s.doc.get("fps").and_then(Value::as_f64).unwrap_or(12.0);
        let idx = cur.from + ((now - cur.t0) * fps / 1000.0).floor();
        let (pos, done) = directed_position(idx, len, dir, plays);
        if done {
            self.run = None;
            return PlayUpdate { frame: Some(r.start + pos), stopped: true };
        }
        let pass = (idx / cycle_length(len, dir)).floor();
        if pass > cur.pass {
            cur.pass = pass;
            self.came_round = plays.is_infinite();
        }
        let frame = r.start + pos;
        cur.shown = frame;
        PlayUpdate { frame: (frame != s.frame).then_some(frame), stopped: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::canvas::testutil::*;

    fn dir_of(v: &Value) -> Direction {
        Direction::from_name(v.as_str().unwrap()).unwrap()
    }

    #[test]
    fn matches_the_play_order_goldens() {
        for (i, c) in golden("play-order").iter().enumerate() {
            let at = format!("play-order {i} {}", c["fn"]);
            let out = &c["out"];
            match c["fn"].as_str().unwrap() {
                "cycleLength" => assert_eq!(cycle_length(n(&c["len"]), dir_of(&c["dir"])), n(out), "{at}"),
                "holdPosition" => assert_eq!(hold_position(n(&c["len"]), dir_of(&c["dir"]), n(&c["plays"])), n(out), "{at}"),
                "entryPosition" => assert_eq!(entry_position(n(&c["len"]), dir_of(&c["dir"])), n(out), "{at}"),
                "directedPosition" => {
                    let (pos, done) = directed_position(n(&c["idx"]), n(&c["len"]), dir_of(&c["dir"]), n(&c["plays"]));
                    assert_eq!((pos, done), (n(&out["pos"]), out["done"].as_bool().unwrap()), "{at}");
                }
                "indexOfPosition" => assert_eq!(index_of_position(n(&c["pos"]), n(&c["len"]), dir_of(&c["dir"])), n(out), "{at}"),
                "bakedPositions" => {
                    let (len, dir, plays) = (n(&c["len"]), dir_of(&c["dir"]), n(&c["plays"]));
                    // one frame shown per step until it is done
                    let want: Vec<f64> = out.as_array().unwrap().iter().map(n).collect();
                    let got: Vec<f64> = (0..want.len()).map(|k| directed_position(k as f64, len, dir, plays).0).collect();
                    assert_eq!(got, want, "{at}");
                    assert!(directed_position(want.len() as f64, len, dir, plays).1, "{at}: done after the last");
                }
                "clipPlays" => assert_eq!(clip_plays(&c["c"]), n(out), "{at}"),
                "clipDirection" => assert_eq!(clip_direction(&c["c"]).name(), out.as_str().unwrap(), "{at}"),
                other => panic!("unknown {other}"),
            }
        }
    }

    #[test]
    fn matches_the_play_range_goldens() {
        for (i, c) in golden("play-range").iter().enumerate() {
            let mut doc = c["doc"].clone();
            doc["fps"] = 12.into();
            let clip = c["clipId"].as_str();
            let r = play_range(&doc, clip);
            let want = &c["range"];
            let at = format!("play-range {i}");
            assert_eq!((r.start, r.end, r.clip_loops, r.plays), (n(&want["start"]), n(&want["end"]), want["clipLoops"].as_bool().unwrap(), n(&want["plays"])), "{at}");
            assert_eq!(r.direction.map(Direction::name), want["direction"].as_str(), "{at} direction");
            match (in_out_range(&doc), &c["inOut"]) {
                (None, Value::Null) => {}
                (Some(io), v) => assert_eq!(io, (n(&v["start"]), n(&v["end"])), "{at} inOut"),
                (g, v) => panic!("{at} inOut: got {g:?} want {v}"),
            }
            for p in c["probes"].as_array().unwrap() {
                let got = upcoming_frames(&doc, n(&p["from"]), n(&p["count"]) as usize, p["loop"].as_bool().unwrap(), clip, p["pingPong"].as_bool().unwrap());
                let want: Vec<f64> = p["out"].as_array().unwrap().iter().map(n).collect();
                assert_eq!(got, want, "{at} upcoming from {} loop {} pingpong {}", p["from"], p["loop"], p["pingPong"]);
            }
            for p in c["stepKeys"].as_array().unwrap() {
                let frame = n(&p["frame"]);
                let to = step_key(&doc, p["layerId"].as_str(), frame, p["dir"] == "next");
                assert_eq!(to.is_some(), p["ok"].as_bool().unwrap(), "{at} stepKey {p}");
                assert_eq!(go_to(&doc, to.unwrap_or(frame)), n(&p["to"]), "{at} stepKey frame {p}");
            }
            for p in c["neighbours"].as_array().unwrap() {
                let got = neighbour_frames(n(&p["f"]), n(&c["doc"]["length"]), n(&p["reach"]) as usize);
                let want: Vec<f64> = p["out"].as_array().unwrap().iter().map(n).collect();
                assert_eq!(got, want, "{at} neighbours");
            }
        }
    }

    #[test]
    fn matches_the_playback_goldens() {
        let mut ticks = 0;
        for (i, sc) in golden("playback").iter().enumerate() {
            let doc = &sc["doc"];
            let clip = sc["clipId"].as_str();
            let (loop_playback, ping_pong) = (sc["loop"].as_bool().unwrap(), sc["pingPong"].as_bool().unwrap_or(false));
            let mut frame = n(&sc["startFrame"]);
            let mut pb = Playback::default();
            let mut now = 1000.0;
            let mut playing_now = true;
            for (k, step) in sc["log"].as_array().unwrap().iter().enumerate() {
                let at = format!("playback {i} step {k} {}", step["op"]);
                let st = |frame: f64| PlayState { doc, clip_id: clip, loop_playback, ping_pong, frame };
                match step["op"].as_str().unwrap() {
                    "play" => {
                        let u = pb.begin(&st(frame), now);
                        if let Some(f) = u.frame {
                            frame = f;
                        }
                        assert_eq!(frame, n(&step["frame"]), "{at}");
                        assert!(step["playing"].as_bool().unwrap());
                    }
                    "scrub" => frame = n(&step["to"]),
                    "tick" => {
                        now += n(&step["dt"]);
                        let u = pb.tick(&st(frame), now);
                        if let Some(f) = u.frame {
                            frame = f;
                        }
                        if u.stopped {
                            playing_now = false;
                        }
                        assert_eq!(frame, n(&step["frame"]), "{at}");
                        assert_eq!(playing_now, step["playing"].as_bool().unwrap(), "{at}");
                        ticks += 1;
                    }
                    other => panic!("unknown {other}"),
                }
            }
        }
        assert!(ticks > 400, "{ticks}");
    }
}
