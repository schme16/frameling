//! SVG path data ("M 10 10 C ... Z") as Frameling sub-paths (`src/import/svg/pathData.ts`): points with optional cubic curve controls.
//! Every command is turned into lines and cubic curves (quadratics and arcs are exact as cubics).

use regex::Regex;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct V {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
    /// The two curve controls into this point, when it is reached by a curve.
    pub c: Option<(V, V)>,
}

impl Pt {
    pub fn new(x: f64, y: f64) -> Pt {
        Pt { x, y, c: None }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubPath {
    pub closed: bool,
    pub points: Vec<Pt>,
}

pub struct ParsedPath {
    pub paths: Vec<SubPath>,
    /// Set when the data stopped making sense part way: what was read before that is kept.
    pub problem: Option<String>,
}

fn args_of(c: char) -> Option<usize> {
    Some(match c {
        'm' | 'l' | 't' => 2,
        'h' | 'v' => 1,
        'c' => 6,
        's' | 'q' => 4,
        'a' => 7,
        'z' => 0,
        _ => return None,
    })
}

enum Tok {
    Cmd(char),
    Num(f64),
}

/// Arc flags are a single 0 or 1 and may run into the next number ("a1 1 0 00.5.5"), so they are read from the text.
fn tokenize(d: &str) -> (Vec<Tok>, Option<String>) {
    static NUM: OnceLock<Regex> = OnceLock::new();
    let num = NUM.get_or_init(|| Regex::new(r"^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?").unwrap());
    let mut toks = Vec::new();
    let b = d.as_bytes();
    let (mut i, mut arc, mut arc_arg) = (0usize, false, 0usize);
    while i < b.len() {
        let c = b[i] as char;
        if matches!(c, ' ' | ',' | '\n' | '\t' | '\r') {
            i += 1;
            continue;
        }
        if c.is_ascii_alphabetic() {
            if args_of(c.to_ascii_lowercase()).is_none() {
                return (toks, Some(format!("The path has a command \"{c}\" that is not part of SVG")));
            }
            toks.push(Tok::Cmd(c));
            arc = c == 'a' || c == 'A';
            arc_arg = 0;
            i += 1;
            continue;
        }
        if arc && (arc_arg % 7 == 3 || arc_arg % 7 == 4) {
            if c != '0' && c != '1' {
                return (toks, Some("An arc in the path has a flag that is not 0 or 1".into()));
            }
            toks.push(Tok::Num(if c == '1' { 1.0 } else { 0.0 }));
            i += 1;
            arc_arg += 1;
            continue;
        }
        // Non-ASCII bytes never match the number pattern, so the slice below always starts on a character boundary.
        match num.find(&d[i..]) {
            Some(m) => {
                toks.push(Tok::Num(m.as_str().parse().unwrap_or(f64::NAN)));
                i += m.end();
            }
            None => return (toks, Some("The path data has something that is not a number".into())),
        }
        if arc {
            arc_arg += 1;
        }
    }
    (toks, None)
}

/// An elliptical arc as cubic curves: [c1, c2, end] for each piece.
#[allow(clippy::too_many_arguments)]
pub fn arc_to_cubics(x0: f64, y0: f64, rx: f64, ry: f64, rot_deg: f64, large: bool, sweep: bool, x: f64, y: f64) -> Vec<[V; 3]> {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || rx.is_nan() || ry.is_nan() || (x0 == x && y0 == y) {
        return Vec::new();
    }
    let phi = (rot_deg * std::f64::consts::PI) / 180.0;
    let (cp, sp) = (phi.cos(), phi.sin());
    let (dx, dy) = ((x0 - x) / 2.0, (y0 - y) / 2.0);
    let x1 = cp * dx + sp * dy;
    let y1 = -sp * dx + cp * dy;
    let lam = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lam > 1.0 {
        let s = lam.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let k = (if large == sweep { -1.0 } else { 1.0 }) * fl_geom::js::max(0.0, num / den).sqrt();
    let cxp = (k * rx * y1) / ry;
    let cyp = (-k * ry * x1) / rx;
    let cx = cp * cxp - sp * cyp + (x0 + x) / 2.0;
    let cy = sp * cxp + cp * cyp + (y0 + y) / 2.0;
    let ang = |ux: f64, uy: f64, vx: f64, vy: f64| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let t1 = ang(1.0, 0.0, (x1 - cxp) / rx, (y1 - cyp) / ry);
    let mut dt = ang((x1 - cxp) / rx, (y1 - cyp) / ry, (-x1 - cxp) / rx, (-y1 - cyp) / ry);
    if !sweep && dt > 0.0 {
        dt -= 2.0 * std::f64::consts::PI;
    } else if sweep && dt < 0.0 {
        dt += 2.0 * std::f64::consts::PI;
    }
    let pieces = fl_geom::js::max(1.0, (dt.abs() / (std::f64::consts::PI / 2.0) - 1e-9).ceil());
    let step = dt / pieces;
    let alpha = (4.0 / 3.0) * (step / 4.0).tan();
    let at = |t: f64| V { x: t.cos(), y: t.sin() };
    let map = |p: V| V { x: cx + cp * rx * p.x - sp * ry * p.y, y: cy + sp * rx * p.x + cp * ry * p.y };
    let dmap = |p: V| V { x: cp * rx * p.x - sp * ry * p.y, y: sp * rx * p.x + cp * ry * p.y };
    let mut out = Vec::new();
    let n = pieces as usize;
    for i in 0..n {
        let a = t1 + i as f64 * step;
        let b = a + step;
        let (pa, pb) = (at(a), at(b));
        let da = dmap(V { x: -pa.y, y: pa.x });
        let db = dmap(V { x: -pb.y, y: pb.x });
        let ma = map(pa);
        let mb = if i == n - 1 { V { x, y } } else { map(pb) };
        out.push([V { x: ma.x + alpha * da.x, y: ma.y + alpha * da.y }, V { x: mb.x - alpha * db.x, y: mb.y - alpha * db.y }, mb]);
    }
    out
}

struct Builder {
    paths: Vec<SubPath>,
    pts: Vec<Pt>,
    closed: bool,
    cx: f64,
    cy: f64,
    sx: f64,
    sy: f64,
    ctrl: Option<V>,
    started: bool,
}

impl Builder {
    fn finish(&mut self) {
        if self.pts.len() > 1 {
            if self.closed {
                let f = self.pts[0];
                let l = *self.pts.last().unwrap();
                if (f.x - l.x).abs() < 1e-9 && (f.y - l.y).abs() < 1e-9 {
                    if l.c.is_some() {
                        self.pts[0].c = l.c;
                    }
                    self.pts.pop();
                }
            }
            if self.pts.len() > 1 {
                self.paths.push(SubPath { points: std::mem::take(&mut self.pts), closed: self.closed });
            }
        }
        self.pts = Vec::new();
        self.closed = false;
    }
    fn begin(&mut self, x: f64, y: f64) {
        self.finish();
        self.pts = vec![Pt::new(x, y)];
        self.sx = x;
        self.sy = y;
        self.started = true;
    }
    fn line_to(&mut self, x: f64, y: f64) {
        if !self.started {
            return;
        }
        if self.closed {
            // A segment after Z starts a new sub-path where the last one began.
            let (nx, ny) = (self.sx, self.sy);
            self.begin(nx, ny);
        }
        self.pts.push(Pt::new(x, y));
        self.cx = x;
        self.cy = y;
    }
    fn curve_to(&mut self, c1: V, c2: V, x: f64, y: f64) {
        if !self.started {
            return;
        }
        if self.closed {
            let (sx, sy) = (self.sx, self.sy);
            self.begin(sx, sy);
        }
        self.pts.push(Pt { x, y, c: Some((c1, c2)) });
        self.cx = x;
        self.cy = y;
        self.ctrl = Some(c2);
    }
}

/// Reads path data into sub-paths. Never fails.
pub fn parse_path_data(d: &str) -> ParsedPath {
    let (toks, tok_problem) = tokenize(d);
    let mut problem = tok_problem;
    let mut b = Builder { paths: Vec::new(), pts: Vec::new(), closed: false, cx: 0.0, cy: 0.0, sx: 0.0, sy: 0.0, ctrl: None, started: false };
    let mut prev_cmd = String::new();
    let mut i = 0;
    let mut cmd = '\0';
    while i < toks.len() {
        match &toks[i] {
            Tok::Cmd(c) => {
                cmd = *c;
                i += 1;
                if cmd == 'z' || cmd == 'Z' {
                    if b.started && !b.pts.is_empty() {
                        b.closed = true;
                    }
                    b.cx = b.sx;
                    b.cy = b.sy;
                    prev_cmd = "z".into();
                    b.ctrl = None;
                    // A new sub-path may follow without M; it begins at the start point.
                    continue;
                }
            }
            Tok::Num(_) if cmd == '\0' => {
                problem.get_or_insert_with(|| "The path data does not start with a command".into());
                break;
            }
            Tok::Num(_) if cmd.to_ascii_lowercase() == 'z' => {
                problem.get_or_insert_with(|| "The path has numbers after a close command".into());
                break;
            }
            Tok::Num(_) => {}
        }
        let lc = cmd.to_ascii_lowercase();
        let rel = cmd != cmd.to_ascii_uppercase();
        let need = args_of(lc).unwrap_or(0);
        if need == 0 {
            continue;
        }
        let mut a: Vec<f64> = Vec::new();
        for k in 0..need {
            match toks.get(i + k) {
                Some(Tok::Num(v)) => a.push(*v),
                _ => {
                    problem.get_or_insert_with(|| format!("The path ends in the middle of a \"{cmd}\" command"));
                    i = toks.len();
                    break;
                }
            }
        }
        if a.len() < need {
            break;
        }
        i += need;
        let (ox, oy) = if rel { (b.cx, b.cy) } else { (0.0, 0.0) };
        match lc {
            'm' => {
                b.begin(a[0] + ox, a[1] + oy);
                b.cx = a[0] + ox;
                b.cy = a[1] + oy;
                // More pairs after M are lines.
                cmd = if rel { 'l' } else { 'L' };
                b.ctrl = None;
            }
            'l' => {
                b.line_to(a[0] + ox, a[1] + oy);
                b.ctrl = None;
            }
            'h' => {
                let cy = b.cy;
                b.line_to(a[0] + ox, cy);
                b.ctrl = None;
            }
            'v' => {
                let cx = b.cx;
                b.line_to(cx, a[0] + oy);
                b.ctrl = None;
            }
            'c' => b.curve_to(V { x: a[0] + ox, y: a[1] + oy }, V { x: a[2] + ox, y: a[3] + oy }, a[4] + ox, a[5] + oy),
            's' => {
                let c1 = match b.ctrl {
                    Some(c) if prev_cmd == "c" || prev_cmd == "s" => V { x: 2.0 * b.cx - c.x, y: 2.0 * b.cy - c.y },
                    _ => V { x: b.cx, y: b.cy },
                };
                b.curve_to(c1, V { x: a[0] + ox, y: a[1] + oy }, a[2] + ox, a[3] + oy);
            }
            'q' | 't' => {
                let q = if lc == 'q' {
                    V { x: a[0] + ox, y: a[1] + oy }
                } else {
                    match b.ctrl {
                        Some(c) if prev_cmd == "q" || prev_cmd == "t" => V { x: 2.0 * b.cx - c.x, y: 2.0 * b.cy - c.y },
                        _ => V { x: b.cx, y: b.cy },
                    }
                };
                let (x, y) = if lc == 'q' { (a[2] + ox, a[3] + oy) } else { (a[0] + ox, a[1] + oy) };
                let (cx, cy) = (b.cx, b.cy);
                b.curve_to(V { x: cx + (2.0 / 3.0) * (q.x - cx), y: cy + (2.0 / 3.0) * (q.y - cy) }, V { x: x + (2.0 / 3.0) * (q.x - x), y: y + (2.0 / 3.0) * (q.y - y) }, x, y);
                b.ctrl = Some(q);
            }
            'a' => {
                let (x, y) = (a[5] + ox, a[6] + oy);
                let pieces = arc_to_cubics(b.cx, b.cy, a[0], a[1], a[2], a[3] != 0.0, a[4] != 0.0, x, y);
                if pieces.is_empty() {
                    b.line_to(x, y);
                } else {
                    for [c1, c2, e] in pieces {
                        b.curve_to(c1, c2, e.x, e.y);
                    }
                }
                b.ctrl = None;
            }
            _ => {}
        }
        prev_cmd = lc.to_string();
    }
    b.finish();
    ParsedPath { paths: b.paths, problem }
}
