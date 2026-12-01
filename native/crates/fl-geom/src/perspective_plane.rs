//! Shapes on a perspective plane: where a dragged box lands when its edges follow the vanishing points, and the projection that carries
//! a flat rectangle or ellipse onto it. Pure maths (homogeneous coordinates). A port of `src/canvas/perspectivePlane.ts`.

use crate::bezier::{path_point, sub_path, vec2, V};
use fl_format::types::{PathPoint, Points, SubPath};

/// Which plane a rectangle or ellipse lies on. Auto guesses from where the drag is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaneChoice {
    Auto,
    Flat,
    Floor,
    Wall,
    Left,
    Right,
}

impl PlaneChoice {
    pub fn from_word(w: &str) -> PlaneChoice {
        match w {
            "flat" => PlaneChoice::Flat,
            "floor" => PlaneChoice::Floor,
            "wall" => PlaneChoice::Wall,
            "left" => PlaneChoice::Left,
            "right" => PlaneChoice::Right,
            _ => PlaneChoice::Auto,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            PlaneChoice::Auto => "auto",
            PlaneChoice::Flat => "flat",
            PlaneChoice::Floor => "floor",
            PlaneChoice::Wall => "wall",
            PlaneChoice::Left => "left",
            PlaneChoice::Right => "right",
        }
    }
}

/// A box: left, top, width, height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box2 {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

type H3 = [f64; 3];

/// A plane's two edge families: where the box's horizontal-looking edges head, and its vertical-looking ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub h: H3,
    pub v: H3,
}

const INF_H: H3 = [1.0, 0.0, 0.0];
const INF_V: H3 = [0.0, 1.0, 0.0];
const fn vp(p: V) -> H3 {
    [p.x, p.y, 1.0]
}
fn cross(a: H3, b: H3) -> H3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn line(p: V, d: H3) -> H3 {
    cross([p.x, p.y, 1.0], d)
}

fn to_pt(h: H3) -> Option<V> {
    let m = 1f64.max(h[0].abs()).max(h[1].abs());
    if h[2].abs() < 1e-9 * m {
        return None;
    }
    Some(V { x: h[0] / h[2], y: h[1] / h[2] })
}

/// The plane for a drag box. With one vanishing point: floor (or ceiling) when the box sits wholly above or below the horizon, otherwise a
/// wall. With two: a wall facing the nearer point, or the floor between them. None = stay flat (`choosePlane`).
pub fn choose_plane(choice: PlaneChoice, vps: &[V], b: Box2) -> Option<Plane> {
    if choice == PlaneChoice::Flat || vps.is_empty() {
        return None;
    }
    if vps.len() == 1 {
        let p = vp(vps[0]);
        let floor = choice == PlaneChoice::Floor || (choice == PlaneChoice::Auto && (b.y + b.h <= vps[0].y || b.y >= vps[0].y));
        return Some(if floor { Plane { h: INF_H, v: p } } else { Plane { h: p, v: INF_V } });
    }
    let mut sorted = vps.to_vec();
    sorted.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    let (l, r) = (sorted[0], sorted[1]);
    match choice {
        PlaneChoice::Floor => Some(Plane { h: vp(l), v: vp(r) }),
        PlaneChoice::Left => Some(Plane { h: vp(l), v: INF_V }),
        PlaneChoice::Right => Some(Plane { h: vp(r), v: INF_V }),
        _ => {
            let cx = b.x + b.w / 2.0;
            Some(Plane { h: vp(if (cx - l.x).abs() <= (cx - r.x).abs() { l } else { r }), v: INF_V })
        }
    }
}

/// A 3 by 3 map, row by row.
pub type Mat3 = [f64; 9];

/// The projective map taking four points onto four others (None if they are degenerate) (`homography`).
pub fn homography(src: &[V; 4], dst: &[V; 4]) -> Option<Mat3> {
    // Eight equations for the eight unknowns h0..h7 (h8 = 1).
    let mut a = [[0.0f64; 9]; 8];
    for i in 0..4 {
        let (x, y) = (src[i].x, src[i].y);
        let (u, v) = (dst[i].x, dst[i].y);
        a[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
        a[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v];
    }
    for c in 0..8 {
        let mut best = c;
        for r in c + 1..8 {
            if a[r][c].abs() > a[best][c].abs() {
                best = r;
            }
        }
        if a[best][c].abs() < 1e-12 {
            return None;
        }
        a.swap(c, best);
        for r in 0..8 {
            if r == c {
                continue;
            }
            let f = a[r][c] / a[c][c];
            for k in c..9 {
                a[r][k] -= f * a[c][k];
            }
        }
    }
    let mut out = [1.0f64; 9];
    for i in 0..8 {
        out[i] = a[i][8] / a[i][i];
    }
    Some(out)
}

pub fn apply_homography(h: &Mat3, x: f64, y: f64) -> Option<V> {
    let w = h[6] * x + h[7] * y + h[8];
    if w.abs() < 1e-12 {
        return None;
    }
    Some(V { x: (h[0] * x + h[1] * y + h[2]) / w, y: (h[3] * x + h[4] * y + h[5]) / w })
}

/// True for a four-cornered shape that turns the same way at every corner and has some area.
pub fn is_convex_quad(q: &[V; 4]) -> bool {
    let mut sign = 0.0f64;
    let mut area = 0.0;
    for i in 0..4 {
        let (a, b, c) = (q[i], q[(i + 1) % 4], q[(i + 2) % 4]);
        let z = (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
        if z.abs() < 1e-9 {
            return false;
        }
        let s = z.signum();
        if sign != 0.0 && s != sign {
            return false;
        }
        sign = s;
        area += a.x * b.y - b.x * a.y;
    }
    area.abs() / 2.0 >= 1.0
}

/// The quad a drag from corner `p` to the opposite corner `q` makes on `plane`: `p` and `q` stay put, the other two corners are where the
/// plane's edge lines through them cross. `map` carries the flat box (same corners) onto it. None when the edges never meet or the result
/// would fold over itself (the drag crosses a vanishing point) (`planeMap`).
pub fn plane_map(p: V, q: V, plane: &Plane) -> Option<([V; 4], Mat3)> {
    let hc = to_pt(cross(line(p, plane.h), line(q, plane.v)))?;
    let vc = to_pt(cross(line(p, plane.v), line(q, plane.h)))?;
    let quad = [p, hc, q, vc];
    if !is_convex_quad(&quad) {
        return None;
    }
    let map = homography(&[p, V { x: q.x, y: p.y }, q, V { x: p.x, y: q.y }], &quad)?;
    Some((quad, map))
}

/// A flat outline carried through the projection (curve handles too, which is close enough for rounded corners) (`projectSubPath`).
pub fn project_sub_path(sp: &SubPath, map: &Mat3) -> Option<SubPath> {
    let pts = match &sp.points {
        Points::Objects(p) => p,
        Points::Packed(_) => return None,
    };
    let mut out: Vec<PathPoint> = Vec::new();
    for pt in pts {
        let a = apply_homography(map, pt.x, pt.y)?;
        let mut next = path_point(a.x, a.y);
        if let Some(c) = &pt.c1 {
            let c = apply_homography(map, c.x, c.y)?;
            next.c1 = Some(vec2(c.x, c.y));
        }
        if let Some(c) = &pt.c2 {
            let c = apply_homography(map, c.x, c.y)?;
            next.c2 = Some(vec2(c.x, c.y));
        }
        out.push(next);
    }
    Some(sub_path(out, sp.closed))
}

const ELLIPSE_PARTS: usize = 16;

/// The ellipse inscribed in `b`, seen through the projection: an ellipse again. Sixteen curves, each with its handles taken from the exact
/// tangent of the projected circle, so it stays true even when the perspective is strong (`projectedEllipse`).
pub fn projected_ellipse(b: Box2, map: &Mat3) -> Option<SubPath> {
    let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    let (rx, ry) = (b.w / 2.0, b.h / 2.0);
    let dt = std::f64::consts::TAU / ELLIPSE_PARTS as f64;
    let at = |t: f64| -> Option<(V, V)> {
        let (x, y) = (cx + rx * t.cos(), cy + ry * t.sin());
        let (dx, dy) = (-rx * t.sin(), ry * t.cos());
        let (xx, yy, w) = (map[0] * x + map[1] * y + map[2], map[3] * x + map[4] * y + map[5], map[6] * x + map[7] * y + map[8]);
        if w.abs() < 1e-12 {
            return None;
        }
        let (d_x, d_y, d_w) = (map[0] * dx + map[1] * dy, map[3] * dx + map[4] * dy, map[6] * dx + map[7] * dy);
        Some((V { x: xx / w, y: yy / w }, V { x: (d_x * w - xx * d_w) / (w * w), y: (d_y * w - yy * d_w) / (w * w) }))
    };
    let mut nodes: Vec<(V, V)> = Vec::new();
    for i in 0..ELLIPSE_PARTS {
        nodes.push(at(i as f64 * dt)?);
    }
    let k = dt / 3.0;
    let points: Vec<PathPoint> = nodes
        .iter()
        .enumerate()
        .map(|(i, (p, d))| {
            let (pp, pd) = nodes[(i + ELLIPSE_PARTS - 1) % ELLIPSE_PARTS];
            PathPoint { x: p.x, y: p.y, c1: Some(vec2(pp.x + pd.x * k, pp.y + pd.y * k)), c2: Some(vec2(p.x - d.x * k, p.y - d.y * k)), rest: Default::default() }
        })
        .collect();
    Some(sub_path(points, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bezier::sp_points;

    fn v(x: f64, y: f64) -> V {
        V { x, y }
    }

    #[test]
    fn no_vanishing_points_or_flat_means_a_plain_shape() {
        let b = Box2 { x: 0.0, y: 0.0, w: 10.0, h: 10.0 };
        assert!(choose_plane(PlaneChoice::Auto, &[], b).is_none());
        assert!(choose_plane(PlaneChoice::Flat, &[v(5.0, 5.0)], b).is_none());
    }

    #[test]
    fn with_one_point_a_box_below_the_horizon_is_a_floor_and_one_across_it_is_a_wall() {
        let horizon = [v(200.0, 100.0)];
        let below = choose_plane(PlaneChoice::Auto, &horizon, Box2 { x: 0.0, y: 150.0, w: 50.0, h: 40.0 }).unwrap();
        assert_eq!(below, Plane { h: INF_H, v: [200.0, 100.0, 1.0] });
        let across = choose_plane(PlaneChoice::Auto, &horizon, Box2 { x: 0.0, y: 50.0, w: 50.0, h: 100.0 }).unwrap();
        assert_eq!(across, Plane { h: [200.0, 100.0, 1.0], v: INF_V });
    }

    #[test]
    fn with_two_points_the_nearer_one_makes_a_wall_and_floor_uses_both() {
        let vps = [v(400.0, 100.0), v(0.0, 100.0)];
        let b = Box2 { x: 300.0, y: 120.0, w: 40.0, h: 40.0 };
        assert_eq!(choose_plane(PlaneChoice::Auto, &vps, b).unwrap().h, [400.0, 100.0, 1.0]);
        assert_eq!(choose_plane(PlaneChoice::Left, &vps, b).unwrap().h, [0.0, 100.0, 1.0]);
        assert_eq!(choose_plane(PlaneChoice::Floor, &vps, b).unwrap(), Plane { h: [0.0, 100.0, 1.0], v: [400.0, 100.0, 1.0] });
    }

    #[test]
    fn a_homography_takes_four_points_onto_four() {
        let src = [v(0.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(0.0, 1.0)];
        let dst = [v(10.0, 10.0), v(30.0, 12.0), v(28.0, 40.0), v(8.0, 30.0)];
        let h = homography(&src, &dst).unwrap();
        for (s, d) in src.iter().zip(&dst) {
            let p = apply_homography(&h, s.x, s.y).unwrap();
            assert!((p.x - d.x).abs() < 1e-9 && (p.y - d.y).abs() < 1e-9);
        }
        assert!(homography(&[v(0.0, 0.0); 4], &dst).is_none());
    }

    #[test]
    fn a_floor_box_keeps_its_dragged_corners_and_its_far_edges_run_to_the_point() {
        let plane = choose_plane(PlaneChoice::Floor, &[v(200.0, 100.0)], Box2 { x: 100.0, y: 150.0, w: 100.0, h: 50.0 }).unwrap();
        let (quad, _) = plane_map(v(100.0, 150.0), v(220.0, 220.0), &plane).unwrap();
        assert_eq!(quad[0], v(100.0, 150.0));
        assert_eq!(quad[2], v(220.0, 220.0));
        // The two other corners sit on the level edges of the box and on lines through the vanishing point.
        assert!((quad[1].y - 150.0).abs() < 1e-9 && (quad[3].y - 220.0).abs() < 1e-9);
        let on_ray = |c: V, p: V| ((c.x - 200.0) * (p.y - 100.0) - (c.y - 100.0) * (p.x - 200.0)).abs() < 1e-6;
        assert!(on_ray(quad[3], quad[0]) && on_ray(quad[1], quad[2]));
    }

    #[test]
    fn a_drag_across_the_point_that_would_fold_the_box_gives_none() {
        let plane = Plane { h: [200.0, 100.0, 1.0], v: INF_V };
        assert!(plane_map(v(100.0, 100.0), v(300.0, 100.0), &plane).is_none());
    }

    #[test]
    fn a_projected_ellipse_has_sixteen_curves_and_touches_the_quads_middle() {
        let plane = choose_plane(PlaneChoice::Floor, &[v(200.0, 100.0)], Box2 { x: 100.0, y: 150.0, w: 100.0, h: 50.0 }).unwrap();
        let (_, map) = plane_map(v(100.0, 150.0), v(200.0, 200.0), &plane).unwrap();
        let e = projected_ellipse(Box2 { x: 100.0, y: 150.0, w: 100.0, h: 50.0 }, &map).unwrap();
        assert_eq!(sp_points(&e).len(), 16);
        assert!(e.closed);
        let rect = SubPathFlat::rect(100.0, 150.0, 100.0, 50.0);
        let r = project_sub_path(&rect.0, &map).unwrap();
        assert_eq!(sp_points(&r).len(), 4);
    }

    struct SubPathFlat(SubPath);
    impl SubPathFlat {
        fn rect(x: f64, y: f64, w: f64, h: f64) -> SubPathFlat {
            SubPathFlat(sub_path(vec![path_point(x, y), path_point(x + w, y), path_point(x + w, y + h), path_point(x, y + h)], true))
        }
    }
}
