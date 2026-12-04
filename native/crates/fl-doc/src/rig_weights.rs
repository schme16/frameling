//! Painting how much each part of a bent layer follows each bone (weight painting), as today's `src/rig/weights.ts` does it: a soft
//! round brush that adds or takes away one bone's pull, smoothing, and normalising so every point's weights add up to 1. Each function
//! gives back a new mesh (or None for "nothing changed", where today's gives the same object), so Undo can compare them.

use std::collections::HashSet;

use fl_geom::js::{hypot, round};
use serde_json::Value;

use crate::rig::rig_state;
use crate::rig_tools::{distance_to_segment, Mesh};

/// `denseWeights`: weights per point as dense rows, one number per mesh bone.
pub fn dense_weights(mesh: &Mesh) -> Vec<Vec<f64>> {
    let n = mesh.bones.len();
    mesh.weights
        .iter()
        .map(|w| {
            let mut row = vec![0.0; n];
            for k in (0..w.len()).step_by(2) {
                let (b, x) = (w[k], w.get(k + 1).copied().unwrap_or(f64::NAN));
                if b >= 0.0 && b < n as f64 && b.fract() == 0.0 {
                    row[b as usize] += x;
                }
            }
            row
        })
        .collect()
}

/// `sparseWeights` for one row: tiny weights dropped (what they held goes to the rest, so the total stays the same).
fn sparse_row(row: &[f64], floor: f64) -> Vec<f64> {
    let total = row.iter().fold(0.0, |a, x| a + x);
    let kept = row.iter().fold(0.0, |a, x| a + if *x > floor { *x } else { 0.0 });
    let k = if kept > 0.0 { total / kept } else { 1.0 };
    let mut out = Vec::new();
    for (i, v) in row.iter().enumerate() {
        if *v > floor {
            out.push(i as f64);
            out.push(round(v * k * 1e6) / 1e6);
        }
    }
    out
}

/// `sparseWeights`: dense rows back to flat pairs.
pub fn sparse_weights(rows: &[Vec<f64>]) -> Vec<Vec<f64>> {
    rows.iter().map(|r| sparse_row(r, 0.002)).collect()
}

/// `boneWeights`: how much a bone pulls each point (0 to 1).
pub fn bone_weights(mesh: &Mesh, bone_id: &str) -> Vec<f64> {
    let bi = mesh.bones.iter().position(|b| b == bone_id).map_or(-1.0, |i| i as f64);
    mesh.weights
        .iter()
        .map(|w| {
            let mut s = 0.0;
            let mut k = 0;
            while k < w.len() {
                if w[k] == bi {
                    s += w.get(k + 1).copied().unwrap_or(f64::NAN);
                }
                k += 2;
            }
            s
        })
        .collect()
}

/// `withBone`: the mesh with `bone_id` in its bone list (painting a bone drawn after the layer started bending).
pub fn with_bone(mesh: &Mesh, bone_id: &str) -> Mesh {
    if mesh.bones.iter().any(|b| b == bone_id) {
        return mesh.clone();
    }
    let mut m = mesh.clone();
    m.bones.push(bone_id.to_string());
    m
}

/// `brushFalloff`: a soft round brush: 1 in the middle, easing to 0 at the edge.
pub fn brush_falloff(d: f64, radius: f64) -> f64 {
    if radius <= 0.0 || d >= radius {
        return 0.0;
    }
    let t = d / radius;
    (1.0 - t * t) * (1.0 - t * t)
}

/// `meshNeighbours`: each point's neighbours along triangle edges (in the order they were first met).
pub fn mesh_neighbours(mesh: &Mesh) -> Vec<Vec<usize>> {
    let n = mesh.points.len() / 2;
    let mut sets: Vec<Vec<usize>> = vec![Vec::new(); n];
    let add = |sets: &mut Vec<Vec<usize>>, a: usize, b: usize| {
        if a < sets.len() && !sets[a].contains(&b) {
            sets[a].push(b);
        }
    };
    let t = &mesh.triangles;
    let mut i = 0;
    while i + 2 < t.len() {
        let (a, b, c) = (t[i], t[i + 1], t[i + 2]);
        add(&mut sets, a, b);
        add(&mut sets, a, c);
        add(&mut sets, b, a);
        add(&mut sets, b, c);
        add(&mut sets, c, a);
        add(&mut sets, c, b);
        i += 3;
    }
    sets
}

/// `normaliseRows`: rows scaled so each adds up to 1, keeping `keep` (a bone index) where it was set when it can. A point with no weight
/// left at all goes to `fallback` for that point.
fn normalise_rows(rows: &mut [&mut Vec<f64>], keep: Option<usize>, fallback: &dyn Fn(usize) -> i64) {
    for (v, row) in rows.iter_mut().enumerate() {
        for x in row.iter_mut() {
            *x = x.clamp(0.0, 1.0);
        }
        let total = row.iter().fold(0.0, |a, x| a + x);
        if let Some(keep) = keep {
            let mine = row[keep];
            let others = total - mine;
            if others > 1e-9 {
                let k = (1.0 - mine) / others;
                for (i, x) in row.iter_mut().enumerate() {
                    if i != keep {
                        *x *= k;
                    }
                }
                continue;
            }
            if mine < 1.0 - 1e-9 {
                // Nothing else pulls this point: what's taken from this bone goes to the next one along.
                let f = fallback(v);
                if f != keep as i64 && f >= 0 {
                    row[f as usize] = 1.0 - mine;
                } else {
                    row[keep] = 1.0;
                }
            }
            continue;
        }
        if total > 1e-9 {
            for x in row.iter_mut() {
                *x /= total;
            }
        } else {
            let f = fallback(v);
            if f >= 0 {
                row[f as usize] = 1.0;
            }
        }
    }
}

/// `nearestOther`: for each point, the nearest bone at rest other than `not` (as a mesh bone index), for weight taken away.
fn nearest_other<'a>(mesh: &'a Mesh, rig: &Value, not: Option<usize>) -> impl Fn(usize) -> i64 + 'a {
    let st = rig_state(rig, &Value::Object(Default::default()));
    move |v| {
        let p = (mesh.points[v * 2], mesh.points[v * 2 + 1]);
        let mut best = -1i64;
        let mut bd = f64::INFINITY;
        for (i, id) in mesh.bones.iter().enumerate() {
            if Some(i) == not {
                continue;
            }
            let Some(s) = st.get(id) else { continue };
            let d = distance_to_segment(p, s.base, s.tip);
            if d < bd {
                bd = d;
                best = i as i64;
            }
        }
        best
    }
}

/// What a brush does: add the picked bone's pull, take it away, or even things out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrushMode {
    More,
    Less,
    Smooth,
}

impl BrushMode {
    pub fn of(id: &str) -> Option<BrushMode> {
        match id {
            "more" => Some(BrushMode::More),
            "less" => Some(BrushMode::Less),
            "smooth" => Some(BrushMode::Smooth),
            _ => None,
        }
    }
}

/// `Dab`: one touch of the brush.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dab {
    /// Where the brush is, in the same space as `posed` (the stage, with the layer bent as you see it).
    pub at: (f64, f64),
    pub radius: f64,
    /// 0 to 1: how much one dab does in the middle of the brush.
    pub strength: f64,
    pub mode: BrushMode,
}

/// `paintWeights`: one dab of the brush. `posed` is where the mesh points are on screen, so the brush lands where it's seen. More and less
/// change the picked bone's pull and share what's left among the others; smooth evens out every bone. None when the brush touched nothing.
pub fn paint_weights(mesh: &Mesh, rig: &Value, bone_id: &str, posed: &[f64], dab: &Dab) -> Option<Mesh> {
    let m = with_bone(mesh, bone_id);
    let bi = m.bones.iter().position(|b| b == bone_id)?;
    let mut rows = dense_weights(&m);
    let n = rows.len();
    let mut hit: Vec<usize> = Vec::new();
    let mut fall: Vec<f64> = Vec::new();
    for v in 0..n {
        let d = hypot(posed.get(v * 2).copied().unwrap_or(f64::NAN) - dab.at.0, posed.get(v * 2 + 1).copied().unwrap_or(f64::NAN) - dab.at.1);
        let f = brush_falloff(d, dab.radius);
        if f > 0.0 {
            hit.push(v);
            fall.push(f * dab.strength.clamp(0.0, 1.0));
        }
    }
    if hit.is_empty() {
        return None;
    }
    if dab.mode == BrushMode::Smooth {
        let nb = mesh_neighbours(&m);
        let before = rows.clone();
        for (j, &v) in hit.iter().enumerate() {
            if nb[v].is_empty() {
                continue;
            }
            for i in 0..rows[v].len() {
                let mut avg = 0.0;
                for &u in &nb[v] {
                    avg += before[u][i];
                }
                avg /= nb[v].len() as f64;
                rows[v][i] += (avg - rows[v][i]) * fall[j];
            }
        }
        let near = nearest_other(&m, rig, None);
        let mut picked = take_rows(&mut rows, &hit);
        normalise_rows(&mut picked.iter_mut().collect::<Vec<_>>(), None, &|k| near(hit[k]));
        put_rows(&mut rows, &hit, picked);
    } else {
        let other = nearest_other(&m, rig, Some(bi));
        let mut picked = take_rows(&mut rows, &hit);
        for (j, row) in picked.iter_mut().enumerate() {
            row[bi] = if dab.mode == BrushMode::More { row[bi] + (1.0 - row[bi]) * fall[j] } else { row[bi] * (1.0 - fall[j]) };
        }
        normalise_rows(&mut picked.iter_mut().collect::<Vec<_>>(), Some(bi), &|k| other(hit[k]));
        put_rows(&mut rows, &hit, picked);
    }
    let mut out = m;
    for &v in &hit {
        let fresh = sparse_row(&rows[v], 0.002);
        if v < out.weights.len() {
            out.weights[v] = fresh;
        }
    }
    Some(out)
}

fn take_rows(rows: &mut [Vec<f64>], which: &[usize]) -> Vec<Vec<f64>> {
    which.iter().map(|&v| std::mem::take(&mut rows[v])).collect()
}

fn put_rows(rows: &mut [Vec<f64>], which: &[usize], picked: Vec<Vec<f64>>) {
    for (&v, row) in which.iter().zip(picked) {
        rows[v] = row;
    }
}

/// `normaliseWeights`: every point's weights scaled to add up to 1 (points with none go to their nearest bone).
pub fn normalise_weights(mesh: &Mesh, rig: &Value) -> Mesh {
    let mut rows = dense_weights(mesh);
    let near = nearest_other(mesh, rig, None);
    normalise_rows(&mut rows.iter_mut().collect::<Vec<_>>(), None, &near);
    Mesh { weights: sparse_weights(&rows), ..mesh.clone() }
}

/// `smoothWeights`: evens out the whole mesh once: each point moves `amount` of the way toward its neighbours' average.
pub fn smooth_weights(mesh: &Mesh, rig: &Value, amount: f64) -> Mesh {
    let nb = mesh_neighbours(mesh);
    let before = dense_weights(mesh);
    let mut rows: Vec<Vec<f64>> = before
        .iter()
        .enumerate()
        .map(|(v, row)| {
            row.iter()
                .enumerate()
                .map(|(i, x)| {
                    if nb[v].is_empty() {
                        return *x;
                    }
                    let mut avg = 0.0;
                    for &u in &nb[v] {
                        avg += before[u][i];
                    }
                    x + (avg / nb[v].len() as f64 - x) * amount
                })
                .collect()
        })
        .collect();
    let near = nearest_other(mesh, rig, None);
    normalise_rows(&mut rows.iter_mut().collect::<Vec<_>>(), None, &near);
    Mesh { weights: sparse_weights(&rows), ..mesh.clone() }
}

/// `heatColour`: a colour for a weight: deep blue for none, through green and yellow, to red for all of it.
pub fn heat_colour(w: f64) -> [u8; 3] {
    let t = w.clamp(0.0, 1.0);
    const STOPS: [(f64, [f64; 3]); 5] = [(0.0, [48.0, 64.0, 170.0]), (0.25, [40.0, 150.0, 230.0]), (0.5, [60.0, 200.0, 120.0]), (0.75, [250.0, 210.0, 60.0]), (1.0, [235.0, 60.0, 50.0])];
    for i in 1..STOPS.len() {
        let (b, hi) = STOPS[i];
        let (a, lo) = STOPS[i - 1];
        if t <= b {
            let u = (t - a) / (b - a);
            return [0, 1, 2].map(|k| round(lo[k] + (hi[k] - lo[k]) * u) as u8);
        }
    }
    [235, 60, 50]
}

/// The bones a mesh lists that the rig still has (for painting a bone that has gone).
pub fn live_bones(mesh: &Mesh, rig: &Value) -> HashSet<String> {
    let ids: HashSet<&str> = crate::jv::list(rig, "bones").iter().filter_map(|b| crate::jv::s(b, "id")).collect();
    mesh.bones.iter().filter(|b| ids.contains(b.as_str())).cloned().collect()
}
