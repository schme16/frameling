//! Runs the tiny mouth classifier (`src/lipsync/model.ts`, written out as `data/model.json`) over the measurements of each 10 ms step.

use crate::chart::{Mouth, MOUTHS};
use serde_json::Value;
use std::sync::OnceLock;

/// A tiny neural net: 31 measurements in, 128 hidden, 10 mouths out.
pub struct Model {
    pub hidden: usize,
    pub features: usize,
    pub w1: Vec<f64>,
    pub b1: Vec<f64>,
    pub w2: Vec<f64>,
    pub b2: Vec<f64>,
}

static MODEL_JSON: &str = include_str!("../data/model.json");

pub fn model() -> &'static Model {
    static M: OnceLock<Model> = OnceLock::new();
    M.get_or_init(|| {
        let v: Value = serde_json::from_str(MODEL_JSON).expect("the classifier's numbers are valid");
        let nums = |k: &str| -> Vec<f64> { v[k].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default() };
        Model { hidden: v["hidden"].as_u64().unwrap_or(128) as usize, features: v["features"].as_u64().unwrap_or(31) as usize, w1: nums("w1"), b1: nums("b1"), w2: nums("w2"), b2: nums("b2") }
    })
}

/// The classes in the model's order (the chart's order).
pub fn classes() -> &'static [Mouth; 10] {
    &MOUTHS
}

/// For each step, the odds of each mouth in `classes()` (they add up to 1).
pub fn classify_steps(rows: &[Vec<f32>]) -> Vec<[f32; 10]> {
    let m = model();
    let (nc, nh, nf) = (10usize, m.hidden, m.features);
    let mut hidden = vec![0.0f64; nh];
    let mut odds = Vec::with_capacity(rows.len());
    for x in rows {
        for j in 0..nh {
            let mut s = m.b1[j];
            for i in 0..nf {
                s += x[i] as f64 * m.w1[i * nh + j];
            }
            hidden[j] = s.tanh();
        }
        let mut z = [0.0f32; 10];
        let mut mx = f64::NEG_INFINITY;
        for c in 0..nc {
            let mut s = m.b2[c];
            for j in 0..nh {
                s += hidden[j] * m.w2[j * nc + c];
            }
            z[c] = s as f32;
            if s > mx {
                mx = s;
            }
        }
        // The sum keeps the unrounded numbers, as JavaScript's assignment expression does.
        let mut sum = 0.0f64;
        for c in 0..nc {
            let e = (z[c] as f64 - mx).exp();
            sum += e;
            z[c] = e as f32;
        }
        for c in 0..nc {
            z[c] = (z[c] as f64 / sum) as f32;
        }
        odds.push(z);
    }
    odds
}
