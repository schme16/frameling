//! How a clip plays, as positions inside it (`src/core/clipPlay.ts`): the order of one pass, repeat counts, and baking for
//! formats that have no direction or repeat of their own. Works on the document's plain clip values.

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Forward,
    Reverse,
    PingPong,
    PingPongReverse,
}

pub const MAX_REPEAT: f64 = 999.0;

pub fn clip_direction(c: &Value) -> Dir {
    match c.get("direction").and_then(Value::as_str) {
        Some("reverse") => Dir::Reverse,
        Some("pingpong") => Dir::PingPong,
        Some("pingpong-reverse") => Dir::PingPongReverse,
        _ => Dir::Forward,
    }
}

pub fn direction_name(d: Dir) -> &'static str {
    match d {
        Dir::Forward => "forward",
        Dir::Reverse => "reverse",
        Dir::PingPong => "pingpong",
        Dir::PingPongReverse => "pingpong-reverse",
    }
}

pub(crate) fn clean_repeat(v: Option<&Value>) -> Option<f64> {
    let x = v?.as_f64()?;
    if !x.is_finite() {
        return None;
    }
    let n = js_round(x);
    (1.0..=MAX_REPEAT).contains(&n).then_some(n)
}

/// `Math.round`: halves go up.
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// How many times a clip plays: infinity when it loops.
pub fn clip_plays(c: &Value) -> f64 {
    if c.get("loop").is_some_and(|l| l == &Value::Bool(true) || l.as_f64().is_some_and(|f| f != 0.0)) {
        return f64::INFINITY;
    }
    clean_repeat(c.get("repeat")).unwrap_or(1.0)
}

pub fn is_reversed(d: Dir) -> bool {
    matches!(d, Dir::Reverse | Dir::PingPongReverse)
}

pub fn is_back_and_forth(d: Dir) -> bool {
    matches!(d, Dir::PingPong | Dir::PingPongReverse)
}

pub fn cycle_length(len: usize, d: Dir) -> usize {
    if len <= 1 {
        1
    } else if is_back_and_forth(d) {
        2 * len - 2
    } else {
        len
    }
}

fn build_cycle(len: usize, d: Dir) -> Vec<usize> {
    let n = len.max(1);
    let up: Vec<usize> = (0..n).collect();
    let down: Vec<usize> = (0..n).map(|i| n - 1 - i).collect();
    let mid = |v: &[usize]| if v.len() >= 2 { v[1..v.len() - 1].to_vec() } else { Vec::new() };
    match d {
        Dir::Reverse => down,
        Dir::PingPong => {
            if n <= 1 {
                vec![0]
            } else {
                [up.clone(), mid(&down)].concat()
            }
        }
        Dir::PingPongReverse => {
            if n <= 1 {
                vec![0]
            } else {
                [down.clone(), mid(&up)].concat()
            }
        }
        Dir::Forward => up,
    }
}

pub fn cycle_positions(len: usize, d: Dir) -> Vec<usize> {
    build_cycle(len, d)
}

fn hold_position(len: usize, d: Dir, plays: f64) -> usize {
    let n = len.max(1);
    let odd = !plays.is_finite() || plays % 2.0 == 1.0;
    match d {
        Dir::Reverse => 0,
        Dir::PingPong => {
            if odd {
                n - 1
            } else {
                0
            }
        }
        Dir::PingPongReverse => {
            if odd {
                0
            } else {
                n - 1
            }
        }
        Dir::Forward => n - 1,
    }
}

fn directed_position(idx: usize, len: usize, d: Dir, plays: f64) -> usize {
    let n = len.max(1);
    let back = is_back_and_forth(d);
    let total = if back && n > 1 { plays * (n as f64 - 1.0) + 1.0 } else { plays * cycle_length(n, d) as f64 };
    if total.is_finite() && idx as f64 >= total {
        return hold_position(n, d, plays);
    }
    if n == 1 {
        return 0;
    }
    build_cycle(n, d)[idx % cycle_length(n, d)]
}

pub fn played_count(len: usize, d: Dir, plays: f64) -> usize {
    let n = len.max(1);
    if !plays.is_finite() {
        return cycle_length(n, d);
    }
    if is_back_and_forth(d) && n > 1 {
        (plays * (n as f64 - 1.0) + 1.0) as usize
    } else {
        (plays * cycle_length(n, d) as f64) as usize
    }
}

/// Which position of a clip each picture of a baked file shows, in order.
pub fn baked_positions(len: usize, d: Dir, plays: f64) -> Vec<usize> {
    if !plays.is_finite() {
        return cycle_positions(len, d);
    }
    let n = len.max(1);
    (0..played_count(n, d, plays)).map(|i| directed_position(i, n, d, plays)).collect()
}

/// Each frame once, in the order the clip starts (for pictures to look at, not to play).
pub fn still_positions(len: usize, d: Dir) -> Vec<usize> {
    let n = len.max(1);
    (0..n).map(|i| if is_reversed(d) { n - 1 - i } else { i }).collect()
}

pub fn bake_frames<T: Clone>(frames: &[T], d: Dir, plays: f64) -> Vec<T> {
    baked_positions(frames.len(), d, plays).into_iter().map(|p| frames[p].clone()).collect()
}

pub fn has_play_settings(c: &Value) -> bool {
    clip_direction(c) != Dir::Forward || clean_repeat(c.get("repeat")).unwrap_or(1.0) > 1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_forward_clip_plays_in_order() {
        assert_eq!(baked_positions(4, Dir::Forward, 1.0), vec![0, 1, 2, 3]);
        assert_eq!(baked_positions(3, Dir::Forward, 2.0), vec![0, 1, 2, 0, 1, 2]);
    }

    #[test]
    fn back_and_forth_turns_at_the_ends_without_repeating_them() {
        assert_eq!(cycle_positions(4, Dir::PingPong), vec![0, 1, 2, 3, 2, 1]);
        assert_eq!(baked_positions(3, Dir::PingPong, 2.0), vec![0, 1, 2, 1, 0]);
        assert_eq!(baked_positions(3, Dir::PingPongReverse, 1.0), vec![2, 1, 0]);
    }

    #[test]
    fn stills_keep_the_direction_and_hold_each_frame_once() {
        assert_eq!(still_positions(3, Dir::Reverse), vec![2, 1, 0]);
        assert_eq!(still_positions(3, Dir::PingPong), vec![0, 1, 2]);
    }

    #[test]
    fn reads_a_clip() {
        let c = json!({"loop": false, "direction": "reverse", "repeat": 3});
        assert_eq!(clip_direction(&c), Dir::Reverse);
        assert_eq!(clip_plays(&c), 3.0);
        assert!(has_play_settings(&c));
        assert_eq!(clip_plays(&json!({"loop": true})), f64::INFINITY);
        assert!(!has_play_settings(&json!({"loop": true})));
    }
}
