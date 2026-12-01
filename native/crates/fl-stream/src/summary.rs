//! Plain-words summaries of what the gate has kept, for the audience card (`src/audience/summary.ts`). They say nothing about who.

use crate::gate::{Counts, RejectReason};

fn why(r: RejectReason) -> &'static str {
    match r {
        RejectReason::Off => "while it was off",
        RejectReason::Unknown => "not allowed",
        RejectReason::Unavailable => "not available",
        RejectReason::Invalid => "not understood",
        RejectReason::Cooldown => "too soon",
        RejectReason::QueueFull => "queue full",
    }
}

/// "12 done, 5 turned away (3 too soon, 2 queue full)".
pub fn counts_line(c: &Counts) -> String {
    let turned = c.turned_away();
    let mut parts = vec![format!("{} done", c.ran)];
    if turned > 0 {
        let reasons: Vec<String> = RejectReason::ALL.iter().filter(|r| c.rejected.get(r).copied().unwrap_or(0) > 0).map(|r| format!("{} {}", c.rejected[r], why(*r))).collect();
        parts.push(format!("{turned} turned away ({})", reasons.join(", ")));
    }
    let dropped = c.expired + c.cleared;
    if dropped > 0 {
        parts.push(format!("{dropped} dropped from the queue"));
    }
    if c.failed > 0 {
        parts.push(format!("{} did not work", c.failed));
    }
    parts.join(", ")
}

/// "2s", "1 min": how long something has waited.
pub fn waited(ms: f64) -> String {
    let s = crate::votes::js_round(ms / 1000.0).max(0.0) as i64;
    if s < 60 { format!("{s}s") } else { format!("{} min", s / 60) }
}
