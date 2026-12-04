//! Quill's doodles: a few dozen little pictures he can draw, a stroke at a time, on a hundred by a hundred card. Each is a handful of plain
//! lines (a wobbly circle, a scribble of fur, a wheel), so they come out charming and a little wrong, the way a hedgehog draws. Nothing is
//! generated or looked up: the lines are written here, a seed gives each one its own hand (a lean, a size, and a wander along every line),
//! and the same seed always draws the same doodle.
//!
//! Pure functions, no window and no clock.

use super::crayon::wander;

/// How big the card is: every point of every recipe is inside 0 to this.
pub const CARD: f32 = 100.0;

/// One line of a doodle, drawn in one go.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub pts: Vec<(f32, f32)>,
    /// Which pencil: 0 is the dark outline pencil, 1 to 3 are his coloured ones.
    pub ink: u8,
    /// A line that wants to be thick: a body, not a whisker.
    pub bold: bool,
}

type Pts = Vec<(f32, f32)>;

// ---------------------------------------------------------------- the pencil's moves

fn arc(cx: f32, cy: f32, rx: f32, ry: f32, from: f32, to: f32, n: usize) -> Pts {
    (0..=n)
        .map(|i| {
            let a = (from + (to - from) * i as f32 / n as f32).to_radians();
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

fn ring(cx: f32, cy: f32, rx: f32, ry: f32) -> Pts {
    arc(cx, cy, rx, ry, -90.0, 270.0, 20)
}

fn dot(cx: f32, cy: f32) -> Pts {
    arc(cx, cy, 1.4, 1.4, 0.0, 360.0, 6)
}

fn poly(p: &[(f32, f32)]) -> Pts {
    p.to_vec()
}

/// A rounded box, from corner to corner.
fn pad(x0: f32, y0: f32, x1: f32, y1: f32) -> Pts {
    vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]
}

fn l(pts: Pts, ink: u8) -> Line {
    Line { pts, ink, bold: false }
}

fn b(pts: Pts, ink: u8) -> Line {
    Line { pts, ink, bold: true }
}

/// Two wobbly eyes at a height, either side of the middle.
fn eyes(cx: f32, cy: f32, gap: f32) -> Vec<Line> {
    vec![l(dot(cx - gap, cy), 0), l(dot(cx + gap, cy), 0)]
}

/// A little smile.
fn smile(cx: f32, cy: f32, w: f32) -> Line {
    l(arc(cx, cy - w * 0.3, w, w * 0.6, 20.0, 160.0, 8), 0)
}

// ---------------------------------------------------------------- the recipes

fn frog() -> Vec<Line> {
    let mut v = vec![b(arc(50.0, 62.0, 30.0, 22.0, 0.0, 360.0, 22), 1), l(ring(34.0, 38.0, 9.0, 9.0), 0), l(ring(66.0, 38.0, 9.0, 9.0), 0), l(dot(34.0, 39.0), 0), l(dot(66.0, 39.0), 0)];
    v.push(l(arc(50.0, 60.0, 14.0, 9.0, 15.0, 165.0, 8), 0));
    v.push(l(poly(&[(24.0, 76.0), (14.0, 88.0), (28.0, 86.0)]), 1));
    v.push(l(poly(&[(76.0, 76.0), (86.0, 88.0), (72.0, 86.0)]), 1));
    v
}

fn teacup() -> Vec<Line> {
    vec![
        b(poly(&[(24.0, 42.0), (26.0, 70.0), (36.0, 78.0), (60.0, 78.0), (70.0, 70.0), (72.0, 42.0), (24.0, 42.0)]), 1),
        l(arc(78.0, 56.0, 10.0, 11.0, -80.0, 90.0, 8), 0),
        l(poly(&[(14.0, 82.0), (50.0, 88.0), (86.0, 82.0)]), 0),
        l(poly(&[(40.0, 34.0), (36.0, 26.0), (42.0, 18.0), (38.0, 10.0)]), 2),
        l(poly(&[(56.0, 34.0), (52.0, 26.0), (58.0, 18.0), (54.0, 10.0)]), 2),
    ]
}

fn rocket() -> Vec<Line> {
    vec![
        b(poly(&[(50.0, 8.0), (62.0, 26.0), (64.0, 62.0), (36.0, 62.0), (38.0, 26.0), (50.0, 8.0)]), 1),
        l(ring(50.0, 38.0, 7.0, 7.0), 0),
        l(poly(&[(36.0, 50.0), (22.0, 70.0), (36.0, 64.0)]), 2),
        l(poly(&[(64.0, 50.0), (78.0, 70.0), (64.0, 64.0)]), 2),
        l(poly(&[(42.0, 66.0), (50.0, 90.0), (58.0, 66.0)]), 3),
        l(poly(&[(46.0, 68.0), (50.0, 80.0), (54.0, 68.0)]), 2),
    ]
}

fn cloud() -> Vec<Line> {
    let mut v = vec![b(
        [arc(34.0, 56.0, 14.0, 14.0, 90.0, 270.0, 8), arc(46.0, 40.0, 14.0, 14.0, 180.0, 360.0, 8), arc(66.0, 44.0, 16.0, 16.0, 200.0, 380.0, 8), arc(72.0, 62.0, 12.0, 12.0, 270.0, 450.0, 8), vec![(34.0, 70.0), (72.0, 74.0)]].concat(),
        1,
    )];
    v.extend(eyes(48.0, 58.0, 8.0));
    v.push(smile(48.0, 66.0, 5.0));
    v
}

fn cat() -> Vec<Line> {
    let mut v = vec![b(ring(50.0, 56.0, 28.0, 24.0), 1), l(poly(&[(26.0, 44.0), (24.0, 18.0), (42.0, 34.0)]), 1), l(poly(&[(74.0, 44.0), (76.0, 18.0), (58.0, 34.0)]), 1)];
    v.extend(eyes(40.0, 54.0, 0.0));
    v.push(l(dot(60.0, 54.0), 0));
    v.push(l(poly(&[(47.0, 62.0), (53.0, 62.0), (50.0, 66.0), (47.0, 62.0)]), 2));
    v.push(l(poly(&[(10.0, 58.0), (30.0, 62.0)]), 0));
    v.push(l(poly(&[(10.0, 70.0), (30.0, 66.0)]), 0));
    v.push(l(poly(&[(90.0, 58.0), (70.0, 62.0)]), 0));
    v.push(l(poly(&[(90.0, 70.0), (70.0, 66.0)]), 0));
    v
}

fn mushroom() -> Vec<Line> {
    vec![
        b(arc(50.0, 52.0, 36.0, 34.0, 180.0, 360.0, 14).into_iter().chain([(86.0, 52.0), (14.0, 52.0)]).collect(), 2),
        b(poly(&[(40.0, 52.0), (38.0, 84.0), (62.0, 84.0), (60.0, 52.0)]), 3),
        l(ring(34.0, 36.0, 5.0, 5.0), 0),
        l(ring(54.0, 28.0, 6.0, 6.0), 0),
        l(ring(70.0, 40.0, 4.0, 4.0), 0),
    ]
}

fn snail() -> Vec<Line> {
    let spiral: Pts = (0..=36).map(|i| {
        let a = i as f32 * 0.5;
        (60.0 + (3.0 + a * 1.1) * a.cos() * 1.1, 46.0 + (3.0 + a * 1.1) * a.sin() * 1.1)
    }).collect();
    vec![
        b(poly(&[(10.0, 78.0), (70.0, 78.0), (82.0, 70.0), (84.0, 56.0)]), 1),
        l(spiral, 2),
        l(poly(&[(84.0, 56.0), (80.0, 40.0)]), 0),
        l(poly(&[(88.0, 58.0), (92.0, 42.0)]), 0),
        l(dot(80.0, 38.0), 0),
        l(dot(92.0, 40.0), 0),
    ]
}

fn ghost() -> Vec<Line> {
    let mut v = vec![b(
        [arc(50.0, 44.0, 28.0, 30.0, 180.0, 360.0, 14), vec![(78.0, 84.0), (68.0, 74.0), (58.0, 84.0), (50.0, 74.0), (42.0, 84.0), (32.0, 74.0), (22.0, 84.0), (22.0, 44.0)]].concat(),
        1,
    )];
    v.push(l(ring(40.0, 42.0, 3.5, 5.0), 0));
    v.push(l(ring(60.0, 42.0, 3.5, 5.0), 0));
    v.push(l(ring(50.0, 56.0, 4.0, 5.0), 0));
    v
}

fn crown() -> Vec<Line> {
    vec![
        b(poly(&[(18.0, 76.0), (14.0, 32.0), (34.0, 54.0), (50.0, 24.0), (66.0, 54.0), (86.0, 32.0), (82.0, 76.0), (18.0, 76.0)]), 3),
        l(poly(&[(18.0, 66.0), (82.0, 66.0)]), 0),
        l(ring(14.0, 28.0, 4.0, 4.0), 2),
        l(ring(50.0, 20.0, 4.0, 4.0), 2),
        l(ring(86.0, 28.0, 4.0, 4.0), 2),
        l(dot(34.0, 71.0), 1),
        l(dot(50.0, 71.0), 1),
        l(dot(66.0, 71.0), 1),
    ]
}

fn cactus() -> Vec<Line> {
    vec![
        b(poly(&[(40.0, 86.0), (40.0, 30.0), (44.0, 18.0), (56.0, 18.0), (60.0, 30.0), (60.0, 86.0)]), 1),
        l(poly(&[(40.0, 58.0), (26.0, 58.0), (26.0, 40.0)]), 1),
        l(poly(&[(60.0, 50.0), (74.0, 50.0), (74.0, 32.0)]), 1),
        b(poly(&[(30.0, 86.0), (34.0, 94.0), (66.0, 94.0), (70.0, 86.0), (30.0, 86.0)]), 2),
        l(poly(&[(50.0, 28.0), (50.0, 24.0)]), 0),
        l(poly(&[(48.0, 40.0), (44.0, 38.0)]), 0),
        l(poly(&[(52.0, 52.0), (56.0, 50.0)]), 0),
        l(arc(50.0, 12.0, 4.0, 4.0, 0.0, 360.0, 8), 3),
    ]
}

fn whale() -> Vec<Line> {
    let mut v = vec![
        b([arc(46.0, 56.0, 36.0, 26.0, 150.0, 360.0, 16), vec![(82.0, 56.0), (92.0, 36.0), (98.0, 52.0), (88.0, 66.0), (80.0, 76.0)], arc(46.0, 56.0, 36.0, 26.0, 40.0, 150.0, 8)].concat(), 1),
        l(poly(&[(20.0, 66.0), (50.0, 74.0), (76.0, 70.0)]), 0),
        l(poly(&[(40.0, 32.0), (36.0, 18.0)]), 2),
        l(poly(&[(40.0, 32.0), (46.0, 18.0)]), 2),
        l(poly(&[(36.0, 18.0), (30.0, 12.0)]), 2),
        l(poly(&[(46.0, 18.0), (52.0, 12.0)]), 2),
        l(dot(26.0, 54.0), 0),
    ];
    v.push(l(poly(&[(10.0, 92.0), (22.0, 88.0), (34.0, 92.0), (46.0, 88.0), (58.0, 92.0)]), 3));
    v
}

fn bicycle() -> Vec<Line> {
    vec![
        l(ring(24.0, 66.0, 17.0, 17.0), 0),
        l(ring(76.0, 66.0, 17.0, 17.0), 0),
        b(poly(&[(24.0, 66.0), (42.0, 40.0), (66.0, 40.0), (76.0, 66.0)]), 1),
        l(poly(&[(24.0, 66.0), (48.0, 66.0), (42.0, 40.0)]), 1),
        l(poly(&[(48.0, 66.0), (66.0, 40.0)]), 1),
        l(poly(&[(34.0, 34.0), (46.0, 34.0)]), 0),
        l(poly(&[(64.0, 32.0), (72.0, 30.0), (66.0, 40.0)]), 0),
        l(dot(48.0, 66.0), 2),
    ]
}

fn house() -> Vec<Line> {
    vec![
        b(pad(20.0, 46.0, 80.0, 88.0), 3),
        b(poly(&[(12.0, 48.0), (50.0, 16.0), (88.0, 48.0)]), 1),
        l(pad(42.0, 62.0, 58.0, 88.0), 0),
        l(pad(26.0, 54.0, 38.0, 66.0), 2),
        l(pad(62.0, 54.0, 74.0, 66.0), 2),
        l(poly(&[(66.0, 30.0), (66.0, 18.0), (74.0, 18.0), (74.0, 38.0)]), 0),
    ]
}

fn sun() -> Vec<Line> {
    let mut v = vec![b(ring(50.0, 50.0, 18.0, 18.0), 3)];
    for i in 0..10 {
        let a = (i as f32 * 36.0).to_radians();
        v.push(l(poly(&[(50.0 + a.cos() * 26.0, 50.0 + a.sin() * 26.0), (50.0 + a.cos() * 40.0, 50.0 + a.sin() * 40.0)]), 2));
    }
    v.extend(eyes(50.0, 47.0, 6.0));
    v.push(smile(50.0, 58.0, 6.0));
    v
}

fn tree() -> Vec<Line> {
    vec![
        b(poly(&[(44.0, 90.0), (46.0, 58.0), (54.0, 58.0), (56.0, 90.0)]), 3),
        b([arc(34.0, 46.0, 18.0, 18.0, 90.0, 270.0, 8), arc(50.0, 28.0, 22.0, 18.0, 180.0, 360.0, 10), arc(68.0, 46.0, 18.0, 18.0, 270.0, 450.0, 8), vec![(34.0, 64.0), (68.0, 64.0)]].concat(), 1),
        l(ring(44.0, 44.0, 3.0, 3.0), 2),
        l(ring(60.0, 36.0, 3.0, 3.0), 2),
    ]
}

fn fish() -> Vec<Line> {
    vec![
        b(arc(46.0, 50.0, 30.0, 20.0, 0.0, 360.0, 20), 1),
        l(poly(&[(74.0, 50.0), (92.0, 34.0), (92.0, 66.0), (74.0, 50.0)]), 2),
        l(dot(30.0, 46.0), 0),
        l(arc(26.0, 54.0, 5.0, 4.0, 10.0, 120.0, 6), 0),
        l(arc(52.0, 50.0, 8.0, 12.0, -60.0, 60.0, 6), 2),
        l(arc(8.0, 82.0, 6.0, 6.0, 0.0, 360.0, 8), 0),
        l(arc(16.0, 70.0, 4.0, 4.0, 0.0, 360.0, 8), 0),
    ]
}

fn star() -> Vec<Line> {
    let pts: Pts = (0..=10).map(|i| {
        let a = (i as f32 * 36.0 - 90.0).to_radians();
        let r = if i % 2 == 0 { 40.0 } else { 17.0 };
        (50.0 + a.cos() * r, 54.0 + a.sin() * r)
    }).collect();
    let mut v = vec![b(pts, 3)];
    v.extend(eyes(50.0, 52.0, 6.0));
    v.push(smile(50.0, 62.0, 5.0));
    v
}

fn heart() -> Vec<Line> {
    vec![
        b([arc(34.0, 38.0, 18.0, 18.0, 150.0, 360.0, 10), arc(66.0, 38.0, 18.0, 18.0, 180.0, 390.0, 10), vec![(82.0, 52.0), (50.0, 86.0), (18.0, 52.0)]].concat(), 2),
        l(arc(32.0, 36.0, 8.0, 8.0, 200.0, 270.0, 4), 0),
        l(poly(&[(88.0, 14.0), (88.0, 26.0)]), 3),
        l(poly(&[(82.0, 20.0), (94.0, 20.0)]), 3),
    ]
}

fn flower() -> Vec<Line> {
    let mut v = vec![b(poly(&[(50.0, 92.0), (50.0, 50.0)]), 1), l(poly(&[(50.0, 78.0), (66.0, 66.0), (68.0, 78.0), (50.0, 82.0)]), 1)];
    for i in 0..6 {
        let a = (i as f32 * 60.0).to_radians();
        v.push(b(ring(50.0 + a.cos() * 17.0, 34.0 + a.sin() * 17.0, 9.0, 9.0), 2));
    }
    v.push(b(ring(50.0, 34.0, 8.0, 8.0), 3));
    v
}

fn balloon() -> Vec<Line> {
    vec![
        b(ring(50.0, 38.0, 24.0, 28.0), 2),
        l(poly(&[(46.0, 66.0), (54.0, 66.0), (50.0, 71.0), (46.0, 66.0)]), 2),
        l(poly(&[(50.0, 71.0), (44.0, 80.0), (56.0, 88.0), (48.0, 96.0)]), 0),
        l(arc(40.0, 28.0, 8.0, 10.0, 200.0, 270.0, 5), 0),
    ]
}

fn umbrella() -> Vec<Line> {
    vec![
        b(arc(50.0, 48.0, 40.0, 32.0, 180.0, 360.0, 16).into_iter().chain([(90.0, 48.0), (10.0, 48.0)]).collect(), 1),
        l(poly(&[(30.0, 48.0), (36.0, 22.0)]), 0),
        l(poly(&[(50.0, 48.0), (50.0, 16.0)]), 0),
        l(poly(&[(70.0, 48.0), (64.0, 22.0)]), 0),
        l([vec![(50.0, 48.0), (50.0, 82.0)], arc(44.0, 82.0, 6.0, 6.0, 0.0, 180.0, 6)].concat(), 0),
        l(poly(&[(22.0, 70.0), (22.0, 76.0)]), 2),
        l(poly(&[(78.0, 66.0), (78.0, 72.0)]), 2),
    ]
}

fn moon() -> Vec<Line> {
    let mut v = vec![b([arc(50.0, 50.0, 36.0, 36.0, 60.0, 300.0, 18), arc(64.0, 50.0, 28.0, 30.0, 300.0, 60.0, 14)].concat(), 3)];
    v.push(l(dot(30.0, 48.0), 0));
    v.push(l(arc(26.0, 58.0, 5.0, 4.0, 10.0, 150.0, 5), 0));
    v.push(l(arc(80.0, 18.0, 4.0, 4.0, 0.0, 360.0, 6), 2));
    v
}

fn boat() -> Vec<Line> {
    vec![
        b(poly(&[(14.0, 62.0), (86.0, 62.0), (74.0, 80.0), (26.0, 80.0), (14.0, 62.0)]), 1),
        l(poly(&[(50.0, 62.0), (50.0, 14.0)]), 0),
        b(poly(&[(52.0, 18.0), (80.0, 54.0), (52.0, 54.0), (52.0, 18.0)]), 3),
        l(poly(&[(48.0, 26.0), (30.0, 54.0), (48.0, 54.0)]), 2),
        l(poly(&[(6.0, 90.0), (18.0, 86.0), (30.0, 90.0), (42.0, 86.0), (54.0, 90.0), (66.0, 86.0), (78.0, 90.0), (92.0, 86.0)]), 2),
    ]
}

fn owl() -> Vec<Line> {
    let mut v = vec![b(ring(50.0, 54.0, 30.0, 34.0), 1), l(poly(&[(26.0, 34.0), (24.0, 14.0), (40.0, 26.0)]), 1), l(poly(&[(74.0, 34.0), (76.0, 14.0), (60.0, 26.0)]), 1)];
    v.push(l(ring(38.0, 46.0, 10.0, 10.0), 0));
    v.push(l(ring(62.0, 46.0, 10.0, 10.0), 0));
    v.push(l(dot(38.0, 46.0), 0));
    v.push(l(dot(62.0, 46.0), 0));
    v.push(l(poly(&[(46.0, 56.0), (54.0, 56.0), (50.0, 64.0), (46.0, 56.0)]), 3));
    v.push(l(arc(40.0, 76.0, 6.0, 5.0, 20.0, 160.0, 4), 2));
    v.push(l(arc(50.0, 76.0, 6.0, 5.0, 20.0, 160.0, 4), 2));
    v.push(l(arc(60.0, 76.0, 6.0, 5.0, 20.0, 160.0, 4), 2));
    v
}

fn hedgehog() -> Vec<Line> {
    let mut v = vec![b(arc(50.0, 62.0, 36.0, 28.0, 180.0, 360.0, 14).into_iter().chain([(86.0, 62.0), (14.0, 62.0)]).collect(), 1)];
    for i in 0..9 {
        let a = (200.0 + i as f32 * 17.0).to_radians();
        v.push(l(poly(&[(50.0 + a.cos() * 30.0, 62.0 + a.sin() * 22.0), (50.0 + a.cos() * 42.0, 62.0 + a.sin() * 32.0)]), 0));
    }
    v.push(l(poly(&[(78.0, 62.0), (96.0, 66.0), (80.0, 74.0), (30.0, 74.0)]), 3));
    v.push(l(dot(86.0, 62.0), 0));
    v.push(l(dot(97.0, 66.0), 0));
    v.push(l(poly(&[(34.0, 74.0), (34.0, 84.0)]), 0));
    v.push(l(poly(&[(66.0, 74.0), (66.0, 84.0)]), 0));
    v
}

fn ice_cream() -> Vec<Line> {
    vec![
        b(poly(&[(32.0, 52.0), (50.0, 92.0), (68.0, 52.0)]), 3),
        l(poly(&[(38.0, 60.0), (62.0, 78.0)]), 0),
        l(poly(&[(62.0, 60.0), (38.0, 78.0)]), 0),
        b([arc(50.0, 44.0, 22.0, 14.0, 0.0, 180.0, 8), arc(40.0, 38.0, 16.0, 16.0, 180.0, 330.0, 8)].concat(), 2),
        b(arc(52.0, 28.0, 16.0, 14.0, 180.0, 360.0, 8), 1),
        l(ring(54.0, 12.0, 4.0, 4.0), 2),
    ]
}

fn kite() -> Vec<Line> {
    vec![
        b(poly(&[(50.0, 8.0), (74.0, 38.0), (50.0, 66.0), (26.0, 38.0), (50.0, 8.0)]), 2),
        l(poly(&[(50.0, 8.0), (50.0, 66.0)]), 0),
        l(poly(&[(26.0, 38.0), (74.0, 38.0)]), 0),
        l(poly(&[(50.0, 66.0), (44.0, 78.0), (56.0, 86.0), (48.0, 96.0)]), 0),
        l(poly(&[(46.0, 76.0), (40.0, 72.0), (46.0, 70.0)]), 1),
        l(poly(&[(52.0, 86.0), (58.0, 82.0), (58.0, 90.0)]), 3),
    ]
}

fn lighthouse() -> Vec<Line> {
    vec![
        b(poly(&[(38.0, 90.0), (42.0, 34.0), (58.0, 34.0), (62.0, 90.0), (38.0, 90.0)]), 1),
        l(poly(&[(40.0, 56.0), (60.0, 56.0)]), 2),
        l(poly(&[(39.0, 74.0), (61.0, 74.0)]), 2),
        l(pad(40.0, 22.0, 60.0, 34.0), 3),
        l(poly(&[(38.0, 22.0), (50.0, 10.0), (62.0, 22.0)]), 0),
        l(poly(&[(40.0, 28.0), (12.0, 18.0)]), 3),
        l(poly(&[(60.0, 28.0), (88.0, 18.0)]), 3),
        l(poly(&[(28.0, 90.0), (72.0, 90.0)]), 0),
    ]
}

fn pencil() -> Vec<Line> {
    vec![
        b(poly(&[(20.0, 80.0), (14.0, 92.0), (28.0, 86.0)]), 3),
        b(poly(&[(20.0, 80.0), (70.0, 30.0), (82.0, 42.0), (32.0, 92.0), (28.0, 86.0)]), 1),
        l(poly(&[(70.0, 30.0), (76.0, 22.0), (88.0, 34.0), (82.0, 42.0)]), 2),
        l(poly(&[(54.0, 46.0), (66.0, 58.0)]), 0),
        l(poly(&[(60.0, 40.0), (72.0, 52.0)]), 0),
    ]
}

fn butterfly() -> Vec<Line> {
    vec![
        l(poly(&[(50.0, 28.0), (50.0, 74.0)]), 0),
        b(arc(34.0, 36.0, 22.0, 18.0, 0.0, 360.0, 14), 1),
        b(arc(66.0, 36.0, 22.0, 18.0, 0.0, 360.0, 14), 1),
        b(arc(38.0, 62.0, 14.0, 12.0, 0.0, 360.0, 12), 2),
        b(arc(62.0, 62.0, 14.0, 12.0, 0.0, 360.0, 12), 2),
        l(poly(&[(48.0, 28.0), (40.0, 14.0)]), 0),
        l(poly(&[(52.0, 28.0), (60.0, 14.0)]), 0),
        l(dot(34.0, 36.0), 3),
        l(dot(66.0, 36.0), 3),
    ]
}

/// A recipe: its noun, and how it is drawn.
pub struct Recipe {
    pub name: &'static str,
    pub draw: fn() -> Vec<Line>,
}

pub const RECIPES: [Recipe; 30] = [
    Recipe { name: "frog", draw: frog },
    Recipe { name: "teacup", draw: teacup },
    Recipe { name: "rocket", draw: rocket },
    Recipe { name: "cloud", draw: cloud },
    Recipe { name: "cat", draw: cat },
    Recipe { name: "mushroom", draw: mushroom },
    Recipe { name: "snail", draw: snail },
    Recipe { name: "ghost", draw: ghost },
    Recipe { name: "crown", draw: crown },
    Recipe { name: "cactus", draw: cactus },
    Recipe { name: "whale", draw: whale },
    Recipe { name: "bicycle", draw: bicycle },
    Recipe { name: "house", draw: house },
    Recipe { name: "sun", draw: sun },
    Recipe { name: "tree", draw: tree },
    Recipe { name: "fish", draw: fish },
    Recipe { name: "star", draw: star },
    Recipe { name: "heart", draw: heart },
    Recipe { name: "flower", draw: flower },
    Recipe { name: "balloon", draw: balloon },
    Recipe { name: "umbrella", draw: umbrella },
    Recipe { name: "moon", draw: moon },
    Recipe { name: "boat", draw: boat },
    Recipe { name: "owl", draw: owl },
    Recipe { name: "hedgehog", draw: hedgehog },
    Recipe { name: "ice cream", draw: ice_cream },
    Recipe { name: "kite", draw: kite },
    Recipe { name: "lighthouse", draw: lighthouse },
    Recipe { name: "pencil", draw: pencil },
    Recipe { name: "butterfly", draw: butterfly },
];

/// The words that go in front. Plain and a bit silly.
pub const ADJECTIVES: [&str; 26] = [
    "sleepy", "tiny", "grumpy", "fancy", "wobbly", "brave", "dozy", "jolly", "shy", "sparkly", "sneaky", "silly", "cosy", "bouncy", "curious", "windy", "speedy", "rainy", "giant", "polite", "dreamy", "chilly", "plucky",
    "squiggly", "cheeky", "gentle",
];

/// The two words he is given: "sleepy frog". `roll_a` picks the thing, `roll_b` the word in front (both 0 up to 1), and the thing he drew
/// last time is skipped so he doesn't draw the same one twice running.
pub fn pick_prompt(roll_a: f64, roll_b: f64, last: Option<usize>) -> (usize, usize) {
    let clean = |r: f64| if r.is_finite() { r.clamp(0.0, 0.999_999) } else { 0.0 };
    let pool: Vec<usize> = (0..RECIPES.len()).filter(|i| Some(*i) != last).collect();
    let r = pool[(clean(roll_a) * pool.len() as f64) as usize];
    let a = (clean(roll_b) * ADJECTIVES.len() as f64) as usize;
    (r, a)
}

pub fn prompt_words(recipe: usize, adjective: usize) -> String {
    format!("{} {}", ADJECTIVES[adjective % ADJECTIVES.len()], RECIPES[recipe % RECIPES.len()].name)
}

// ---------------------------------------------------------------- his hand

/// A recipe as he draws it with this seed: leaned a little, a touch bigger or smaller, and every line wandering. Every point stays inside
/// the card. The same seed always gives the same doodle.
pub fn doodle(recipe: usize, seed: u32) -> Vec<Line> {
    let base = (RECIPES[recipe % RECIPES.len()].draw)();
    let mut r = {
        let mut w = wander(seed ^ 0x6a09_e667);
        move |i: f64| w.value(i) as f32
    };
    let lean = r(0.3) * 0.07;
    let size = 0.9 + 0.06 * r(1.3);
    let (sin, cos) = lean.sin_cos();
    let mut out = Vec::new();
    for (k, line) in base.into_iter().enumerate() {
        let mut wx = wander(seed.wrapping_add(k as u32 * 977) ^ 0x1234_5678);
        let mut wy = wander(seed.wrapping_add(k as u32 * 983) ^ 0x8765_4321);
        let pts = line
            .pts
            .iter()
            .enumerate()
            .map(|(i, &(x, y))| {
                let (dx, dy) = ((x - 50.0) * size, (y - 50.0) * size);
                let (rx, ry) = (dx * cos - dy * sin, dx * sin + dy * cos);
                let t = i as f64 * 0.45;
                let nx = 50.0 + rx + wx.value(t) as f32 * 1.5;
                let ny = 50.0 + ry + wy.value(t) as f32 * 1.5;
                (nx.clamp(1.0, CARD - 1.0), ny.clamp(1.0, CARD - 1.0))
            })
            .collect();
        out.push(Line { pts, ..line });
    }
    out
}

/// How long a line is, drawn.
fn length(p: &[(f32, f32)]) -> f32 {
    p.windows(2).map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()).sum()
}

/// How much pencil the whole doodle takes, counting a short pause between lines as a little extra length so it doesn't look as if he never
/// lifts it.
pub fn total_length(lines: &[Line]) -> f32 {
    lines.iter().map(|l| length(&l.pts) + LIFT).sum()
}

/// What a lift of the pencil between two lines costs, in the same measure.
const LIFT: f32 = 6.0;

/// What of the doodle is drawn by the time `t` (0 to 1): every whole line so far, the line in hand part-drawn, and where the pencil tip is.
pub fn partial(lines: &[Line], t: f32) -> (Vec<Line>, Option<(f32, f32)>) {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    let mut left = t * total_length(lines);
    let mut out = Vec::new();
    let mut tip = None;
    for line in lines {
        let len = length(&line.pts);
        if left <= 0.0 {
            break;
        }
        if left >= len + LIFT {
            tip = line.pts.last().copied();
            out.push(line.clone());
            left -= len + LIFT;
            continue;
        }
        // Part-way along this one.
        let mut run = left.min(len);
        let mut pts = vec![line.pts[0]];
        for w in line.pts.windows(2) {
            let seg = length(w);
            if run >= seg {
                pts.push(w[1]);
                run -= seg;
            } else {
                let k = if seg > 0.0 { run / seg } else { 0.0 };
                pts.push((w[0].0 + (w[1].0 - w[0].0) * k, w[0].1 + (w[1].1 - w[0].1) * k));
                break;
            }
        }
        tip = pts.last().copied();
        out.push(Line { pts, ..line.clone() });
        break;
    }
    (out, tip)
}

/// The doodle as shapes of a Frameling drawing, `k` times as big as the card, in the pencils given (outline first, then his three).
pub fn shapes(lines: &[Line], pencils: &[String; 4], k: f64) -> Vec<serde_json::Value> {
    use fl_format::load::js::n;
    lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let pts: Vec<serde_json::Value> = l.pts.iter().map(|(x, y)| serde_json::json!({"x": n(*x as f64 * k), "y": n(*y as f64 * k), "p": n(0.5)})).collect();
            serde_json::json!({
                "id": format!("doodle-{i}"), "type": "stroke", "points": pts,
                "brush": {"size": n(if l.bold { 3.4 * k } else { 2.4 * k }), "thinning": n(0.0), "smoothing": n(0.5), "streamline": n(0.3), "taperStart": n(0.0), "taperEnd": n(0.0), "capStart": true, "capEnd": true},
                "color": pencils[(l.ink as usize).min(3)], "opacity": n(1.0)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_plenty_of_recipes_and_each_has_a_name_and_something_to_draw() {
        assert!(RECIPES.len() >= 24, "{}", RECIPES.len());
        let mut names = std::collections::HashSet::new();
        for (i, r) in RECIPES.iter().enumerate() {
            assert!(names.insert(r.name), "{} twice", r.name);
            assert!(!r.name.contains('\u{2014}'));
            let lines = (r.draw)();
            assert!(lines.len() >= 3, "{}: a doodle is more than a scribble", r.name);
            assert!(lines.len() <= 40, "{}: {}", r.name, lines.len());
            for line in &lines {
                assert!(line.pts.len() >= 2, "{}: a line has somewhere to go", r.name);
                assert!(line.ink <= 3);
                assert!(line.pts.len() <= 80);
            }
            assert!(total_length(&lines) > 60.0, "{}", r.name);
            let _ = i;
        }
    }

    #[test]
    fn every_recipe_stays_inside_the_card_with_any_seed() {
        for i in 0..RECIPES.len() {
            for seed in [0u32, 1, 7, 99, 12_345, u32::MAX] {
                let d = doodle(i, seed);
                assert!(!d.is_empty());
                for line in &d {
                    for (x, y) in &line.pts {
                        assert!(x.is_finite() && y.is_finite());
                        assert!((0.0..=CARD).contains(x) && (0.0..=CARD).contains(y), "{} at {seed}: {x},{y}", RECIPES[i].name);
                    }
                }
            }
        }
    }

    #[test]
    fn the_raw_recipes_are_drawn_inside_the_card_before_any_wobble() {
        for r in &RECIPES {
            for line in (r.draw)() {
                for (x, y) in &line.pts {
                    assert!((0.0..=CARD).contains(x) && (0.0..=CARD).contains(y), "{}: {x},{y}", r.name);
                }
            }
        }
    }

    #[test]
    fn the_same_seed_draws_the_same_doodle_and_another_seed_a_different_one() {
        for i in 0..RECIPES.len() {
            assert_eq!(doodle(i, 5), doodle(i, 5), "{}", RECIPES[i].name);
            assert_ne!(doodle(i, 5), doodle(i, 6), "{}", RECIPES[i].name);
        }
    }

    #[test]
    fn it_is_wonky_but_still_the_same_picture() {
        let plain = (RECIPES[0].draw)();
        let d = doodle(0, 3);
        assert_eq!(plain.len(), d.len());
        for (a, b) in plain.iter().zip(&d) {
            assert_eq!((a.ink, a.bold, a.pts.len()), (b.ink, b.bold, b.pts.len()));
        }
        assert!(plain.iter().zip(&d).any(|(a, b)| a.pts != b.pts), "his hand moved them");
    }

    #[test]
    fn the_prompt_is_two_plain_words_and_never_the_same_thing_twice_running() {
        for last in [None, Some(0), Some(RECIPES.len() - 1)] {
            for i in 0..200 {
                let (r, a) = pick_prompt(i as f64 / 200.0, (i * 7 % 200) as f64 / 200.0, last);
                assert!(r < RECIPES.len() && a < ADJECTIVES.len());
                assert_ne!(Some(r), last);
                let words = prompt_words(r, a);
                assert_eq!(words.split_whitespace().count(), if RECIPES[r].name.contains(' ') { 3 } else { 2 });
            }
        }
        // A bad roll still gives an answer.
        for bad in [f64::NAN, -1.0, 2.0, f64::INFINITY] {
            let (r, a) = pick_prompt(bad, bad, None);
            assert!(r < RECIPES.len() && a < ADJECTIVES.len());
        }
        // Every thing and every word can come up.
        let mut things = std::collections::HashSet::new();
        let mut words = std::collections::HashSet::new();
        for i in 0..400 {
            let (r, a) = pick_prompt(i as f64 / 400.0, (i * 13 % 400) as f64 / 400.0, None);
            things.insert(r);
            words.insert(a);
        }
        assert_eq!((things.len(), words.len()), (RECIPES.len(), ADJECTIVES.len()));
    }

    #[test]
    fn he_draws_a_line_at_a_time_and_the_pencil_goes_where_the_line_is() {
        let d = doodle(0, 4);
        let (none, tip) = partial(&d, 0.0);
        assert!(none.is_empty() && tip.is_none());
        let (all, end) = partial(&d, 1.0);
        assert_eq!(all, d);
        assert_eq!(end, d.last().and_then(|l| l.pts.last().copied()));
        let mut last_points = 0;
        for i in 1..=40 {
            let (part, tip) = partial(&d, i as f32 / 40.0);
            let points: usize = part.iter().map(|l| l.pts.len()).sum();
            assert!(points >= last_points, "it only ever grows");
            last_points = points;
            assert!(tip.is_some());
            // Everything but the line in hand is whole.
            for (a, b) in part.iter().zip(&d).take(part.len().saturating_sub(1)) {
                assert_eq!(a, b);
            }
        }
        // Half way is neither nothing nor everything.
        let (half, _) = partial(&d, 0.5);
        assert!(!half.is_empty() && half.iter().map(|l| l.pts.len()).sum::<usize>() < d.iter().map(|l| l.pts.len()).sum::<usize>());
        // A bad time is nothing, not a crash.
        assert!(partial(&d, f32::NAN).0.is_empty());
    }

    #[test]
    fn as_shapes_each_line_is_a_stroke_in_one_of_his_pencils() {
        let pencils = ["#222222".to_string(), "#e5484d".to_string(), "#3b82f6".to_string(), "#22a559".to_string()];
        let d = doodle(2, 8);
        let s = shapes(&d, &pencils, 2.0);
        assert_eq!(s.len(), d.len());
        for (shape, line) in s.iter().zip(&d) {
            assert_eq!(shape["type"], "stroke");
            assert_eq!(shape["color"], pencils[line.ink as usize]);
            assert_eq!(shape["points"].as_array().unwrap().len(), line.pts.len());
        }
        let ids: std::collections::HashSet<&str> = s.iter().map(|x| x["id"].as_str().unwrap()).collect();
        assert_eq!(ids.len(), s.len());
    }

    #[test]
    fn the_words_have_no_em_dashes() {
        for a in ADJECTIVES {
            assert!(!a.contains('\u{2014}') && !a.contains(' '));
        }
    }
}
