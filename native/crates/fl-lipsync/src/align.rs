//! Lining up a typed line with a recording (`src/lipsync/align.ts`). The expected mouths become a chain of states and the recording's
//! step-by-step odds say how well each state fits each moment; the best path through the chain, with sounds that last about as long as
//! speech sounds do, tells when each one is said.

use crate::chart::Mouth;
use crate::text::Expected;

const VOWEL_GROUP: [Mouth; 5] = [Mouth::A, Mouth::E, Mouth::O, Mouth::U, Mouth::Wq];
const CONSONANT_GROUP: [Mouth; 3] = [Mouth::Fv, Mouth::L, Mouth::Etc];

struct State {
    mouth: Mouth,
    /// Chance of staying in this state for another 10 ms step.
    stay: f64,
    /// A pause between words, which may be skipped.
    pause: bool,
}

fn group_of(m: Mouth) -> Vec<Mouth> {
    if VOWEL_GROUP.contains(&m) {
        VOWEL_GROUP.to_vec()
    } else if CONSONANT_GROUP.contains(&m) {
        CONSONANT_GROUP.to_vec()
    } else {
        vec![m]
    }
}

/// The mouth the line says at each step (or `Rest`), found by aligning `expected` to `odds`. None when there is nothing to line up.
/// `odds` rows are in chart order.
pub fn align_line(odds: &[[f32; 10]], expected: &[Expected]) -> Option<Vec<Mouth>> {
    let t_len = odds.len();
    if t_len == 0 || expected.is_empty() {
        return None;
    }
    let mut states = vec![State { mouth: Mouth::Rest, stay: 0.97, pause: false }];
    for e in expected {
        if e.word && states.len() > 1 {
            states.push(State { mouth: Mouth::Rest, stay: 0.9, pause: true });
        }
        let vowel = VOWEL_GROUP.contains(&e.mouth) && e.mouth != Mouth::Wq;
        states.push(State { mouth: e.mouth, stay: if vowel { 0.88 } else { 0.78 }, pause: false });
    }
    states.push(State { mouth: Mouth::Rest, stay: 0.97, pause: false });
    let s_len = states.len();
    let rest_ix = Mouth::Rest.index();
    let group_ix: Vec<Vec<usize>> = states.iter().map(|s| group_of(s.mouth).into_iter().map(Mouth::index).collect()).collect();
    let emit = |s: usize, t: usize| -> f64 {
        let st = &states[s];
        let p = &odds[t];
        if st.mouth == Mouth::Rest {
            return (0.9 * p[rest_ix] as f64 + 0.02).ln();
        }
        let mut g = 0.0f64;
        for &c in &group_ix[s] {
            g += p[c] as f64;
        }
        (0.4 * p[st.mouth.index()] as f64 + 0.5 * g + 0.01).ln()
    };
    let stay_cost: Vec<f64> = states.iter().map(|s| s.stay.ln()).collect();
    let leave_cost: Vec<f64> = states.iter().map(|s| (1.0 - s.stay).ln()).collect();
    let mut score = vec![f64::NEG_INFINITY; s_len];
    score[0] = emit(0, 0);
    if s_len > 1 {
        score[1] = emit(1, 0) - 2.0;
    }
    let mut back: Vec<Vec<i8>> = Vec::with_capacity(t_len);
    for t in 1..t_len {
        let mut next = vec![f64::NEG_INFINITY; s_len];
        let mut bk = vec![0i8; s_len];
        for s in 0..s_len {
            let mut best = score[s] + stay_cost[s];
            let mut from = 0i8;
            if s > 0 && score[s - 1] + leave_cost[s - 1] > best {
                best = score[s - 1] + leave_cost[s - 1];
                from = 1;
            }
            // Skip over an optional pause.
            if s > 1 && states[s - 1].pause && score[s - 2] + leave_cost[s - 2] - 0.5 > best {
                best = score[s - 2] + leave_cost[s - 2] - 0.5;
                from = 2;
            }
            if best > f64::NEG_INFINITY {
                next[s] = best + emit(s, t);
            }
            bk[s] = from;
        }
        score = next;
        back.push(bk);
    }
    // The line may end in the last sound or in the final rest.
    let mut end = s_len - 1;
    if s_len > 1 && score[s_len - 2] > score[end] {
        end = s_len - 2;
    }
    let mut path = vec![0usize; t_len];
    for t in (0..t_len).rev() {
        path[t] = end;
        if t > 0 {
            end -= back[t - 1][end] as usize;
        }
    }
    Some(path.into_iter().map(|s| states[s].mouth).collect())
}

/// Blends the recording's odds with the aligned line: `weight` of the line's mouth, the rest from the recording.
pub fn blend_aligned(odds: &[[f32; 10]], aligned: &[Mouth], weight: f64) -> Vec<[f32; 10]> {
    odds.iter()
        .enumerate()
        .map(|(t, p)| {
            let a = aligned[t].index();
            let mut row = [0.0f32; 10];
            for c in 0..10 {
                row[c] = ((1.0 - weight) * p[c] as f64 + if c == a { weight } else { 0.0 }) as f32;
            }
            row
        })
        .collect()
}
