//! What the heartbeat has seen of a plugin over the last minute (`src/plugins/diagnostics.ts`): how fast it answers, how much it asks for.
//! The clock is passed in.

use std::collections::BTreeMap;

const WINDOW_SECONDS: i64 = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct PluginDiag {
    pub latency_ms: Option<f64>,
    pub latency_avg_ms: Option<f64>,
    pub latency_max_ms: Option<f64>,
    pub ops_per_min: u64,
    pub draw_items_per_min: u64,
    pub memory_bytes: Option<u64>,
}

#[derive(Default)]
pub struct Diagnostics {
    ops: BTreeMap<i64, u64>,
    draw: BTreeMap<i64, u64>,
    pings: Vec<(i64, f64)>,
    last: Option<f64>,
}

impl Diagnostics {
    pub fn op(&mut self, now: f64, items: u64) {
        let s = (now / 1000.0).floor() as i64;
        *self.ops.entry(s).or_default() += 1;
        if items > 0 {
            *self.draw.entry(s).or_default() += items;
        }
    }

    pub fn latency(&mut self, now: f64, ms: f64) {
        self.last = Some(ms);
        self.pings.push(((now / 1000.0).floor() as i64, ms));
        let cap = (WINDOW_SECONDS * 2) as usize;
        if self.pings.len() > cap {
            self.pings.drain(0..self.pings.len() - cap);
        }
    }

    pub fn snapshot(&mut self, now: f64, memory_bytes: Option<u64>) -> PluginDiag {
        let from = (now / 1000.0).floor() as i64 - WINDOW_SECONDS;
        let total = |m: &mut BTreeMap<i64, u64>| {
            m.retain(|s, _| *s > from);
            m.values().sum::<u64>()
        };
        self.pings.retain(|p| p.0 > from);
        let avg = if self.pings.is_empty() { None } else { Some((self.pings.iter().map(|p| p.1).sum::<f64>() / self.pings.len() as f64).round()) };
        PluginDiag {
            latency_ms: self.last,
            latency_avg_ms: avg,
            latency_max_ms: self.pings.iter().map(|p| p.1).reduce(f64::max),
            ops_per_min: total(&mut self.ops),
            draw_items_per_min: total(&mut self.draw),
            memory_bytes,
        }
    }
}

/// The plain line for the Plugins page, e.g. "Memory 94 MB. Answers in 2 ms (worst 9 ms). 40 requests a minute."
pub fn diag_line(d: &PluginDiag) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.push(match d.memory_bytes {
        None => "Memory: not measured".to_string(),
        Some(b) => format!("Memory {} MB", crate::js::round(b as f64 / 1048576.0)),
    });
    parts.push(match d.latency_ms {
        None => "Speed: waiting for the first check".to_string(),
        Some(l) => format!("Answers in {} ms (worst {} ms)", crate::js::num_string(d.latency_avg_ms.unwrap_or(l)), crate::js::num_string(d.latency_max_ms.unwrap_or(l))),
    });
    parts.push(format!("{} requests a minute", d.ops_per_min));
    if d.draw_items_per_min > 0 {
        parts.push(format!("{} drawing items a minute", d.draw_items_per_min));
    }
    parts.join(". ") + "."
}
