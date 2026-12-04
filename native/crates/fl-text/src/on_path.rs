//! Text on a path: the maths of putting letters along a curve (`src/text/onPath.ts`). The curve is flattened to a polyline with
//! its running length; each letter takes the stretch of curve its width covers, sits with its left baseline corner where that
//! stretch starts and is turned to point to where it ends. Past the end of an open line the words carry on straight.

use fl_doc::on_path::Curve;
use fl_geom::bezier::V;
use fl_geom::js::hypot;
use fl_geom::jsmath::{cos, sin};

/// A curve as a polyline.
#[derive(Debug, Clone)]
pub struct Poly {
    pub pts: Vec<V>,
    /// Running length at each point (`cum[0]` = 0).
    pub cum: Vec<f64>,
    pub length: f64,
    pub closed: bool,
}

/// Samples per bezier segment: enough that letters follow a bend smoothly.
const PER_SEGMENT: usize = 24;

/// `polyOf`: the curve as a polyline, walked backwards when `reversed`. A closed curve ends where it began.
pub fn poly_of(sp: &Curve, reversed: bool) -> Poly {
    let closed = sp.closed == Some(true);
    let mut pts = sp.sampled(PER_SEGMENT);
    if closed && !pts.is_empty() {
        pts.push(pts[0]);
    }
    // Points that sit on each other add nothing and make a zero-length step.
    let mut kept: Vec<V> = Vec::with_capacity(pts.len());
    for (i, p) in pts.iter().enumerate() {
        if i == 0 || hypot(p.x - pts[i - 1].x, p.y - pts[i - 1].y) > 1e-9 {
            kept.push(*p);
        }
    }
    if reversed {
        kept.reverse();
    }
    let mut cum = vec![0.0];
    for i in 1..kept.len() {
        let prev = cum[i - 1];
        cum.push(prev + hypot(kept[i].x - kept[i - 1].x, kept[i].y - kept[i - 1].y));
    }
    let length = cum.last().copied().unwrap_or(0.0);
    Poly { pts: kept, cum, length, closed }
}

/// `pointAt`: the point `d` along the curve. A closed curve wraps round; an open one goes on straight past either end.
pub fn point_at(poly: &Poly, d: f64) -> V {
    let (pts, cum, length) = (&poly.pts, &poly.cum, poly.length);
    if pts.is_empty() {
        return V { x: 0.0, y: 0.0 };
    }
    if pts.len() == 1 || length <= 0.0 {
        return pts[0];
    }
    let mut d = d;
    if poly.closed {
        d = ((d % length) + length) % length;
    }
    if d <= 0.0 || d >= length {
        let first = d <= 0.0;
        let a = if first { pts[0] } else { pts[pts.len() - 1] };
        let b = if first { pts[1] } else { pts[pts.len() - 2] };
        let l = {
            let l = hypot(a.x - b.x, a.y - b.y);
            if l == 0.0 || l.is_nan() { 1.0 } else { l }
        };
        let beyond = if first { -d } else { d - length };
        return V { x: a.x + ((a.x - b.x) / l) * beyond, y: a.y + ((a.y - b.y) / l) * beyond };
    }
    let (mut lo, mut hi) = (0usize, cum.len() - 1);
    while hi - lo > 1 {
        let mid = (lo + hi) >> 1;
        if cum[mid] <= d {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let span = {
        let s = cum[hi] - cum[lo];
        if s == 0.0 { 1.0 } else { s }
    };
    let t = (d - cum[lo]) / span;
    V { x: pts[lo].x + (pts[hi].x - pts[lo].x) * t, y: pts[lo].y + (pts[hi].y - pts[lo].y) * t }
}

/// `areaSign`: twice the signed area of a closed curve. Positive reads clockwise on the screen (y runs down).
pub fn area_sign(sp: &Curve) -> f64 {
    let pts = sp.sampled(8);
    let mut a = 0.0;
    for i in 0..pts.len() {
        let p = pts[i];
        let q = pts[(i + 1) % pts.len()];
        a += p.x * q.y - q.x * p.y;
    }
    a
}

/// `isReversed`: whether the words walk the curve backwards from how it was drawn, for this side and flip.
pub fn is_reversed(sp: &Curve, inside: bool, flip: bool) -> bool {
    let back = if sp.closed == Some(true) {
        let clockwise = area_sign(sp) >= 0.0;
        // Outside reads clockwise, inside anticlockwise, so the letters always stand with their tops on the left of the way they go.
        if !inside { !clockwise } else { clockwise }
    } else {
        // An open line reads left to right whichever way it was drawn.
        match (sp.pts.first(), sp.pts.last()) {
            (Some(a), Some(b)) => b.x < a.x,
            _ => false,
        }
    };
    back != flip
}

/// `defaultStart`: where the line of words should begin so it sits at the top of a closed curve (outside) or the bottom (inside).
pub fn default_start(sp: &Curve, inside: bool, flip: bool) -> f64 {
    if sp.closed != Some(true) {
        return 0.0;
    }
    let poly = poly_of(sp, is_reversed(sp, inside, flip));
    if poly.length <= 0.0 {
        return 0.0;
    }
    let want_top = !inside != flip;
    let mut best = 0usize;
    for i in 1..poly.pts.len() {
        let better = if want_top { poly.pts[i].y < poly.pts[best].y } else { poly.pts[i].y > poly.pts[best].y };
        if better {
            best = i;
        }
    }
    poly.cum[best] / poly.length
}

/// The centre a letter turns and scales about, on the page (a little above the baseline, in the middle of its width).
pub fn glyph_centre(x: f64, y: f64, w: f64, rot: f64, ascent: f64) -> (f64, f64) {
    let (c, s) = (cos(rot), sin(rot));
    let up = ascent * 0.35;
    (x + (w / 2.0) * c + up * s, y + (w / 2.0) * s - up * c)
}

/// The four corners of a glyph's box on the page: left baseline, right baseline, then the matching top and bottom.
pub fn glyph_corners(x: f64, y: f64, w: f64, rot: f64, ascent: f64, descent: f64) -> [V; 4] {
    let (c, sn) = (cos(rot), sin(rot));
    let at = |lx: f64, ly: f64| V { x: x + lx * c - ly * sn, y: y + lx * sn + ly * c };
    [at(0.0, -ascent), at(w, -ascent), at(w, descent), at(0.0, descent)]
}
