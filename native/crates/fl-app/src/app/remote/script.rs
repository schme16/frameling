//! What the remote door says once a script it started has finished (`src/remotedoor/driver.ts`, `instance.ts`): the answer, and the line it writes
//! in its log. Held to today's in `goldens/remote` (`scriptAnswers`).

use super::door::Outcome;
use fl_plugins::script_run::{Ended, RunOutcome};
use serde_json::{json, Value};

/// How many printed lines come back, and how long each may be (`instance.ts`).
pub const PRINTED_LINES: usize = 200;
pub const PRINTED_CHARS: usize = 500;

/// A slice of the Scripts runner's outcome, as the door reports it.
#[derive(Clone, Debug, Default)]
pub struct ScriptResult {
    pub ok: bool,
    pub message: Option<String>,
    pub line: Option<u32>,
    /// `stopped` or `stuck`.
    pub ended: Option<&'static str>,
    pub changes: usize,
    pub ms: u128,
    pub printed: Vec<(String, String)>,
}

impl ScriptResult {
    pub fn from_outcome(o: &RunOutcome) -> ScriptResult {
        ScriptResult {
            ok: o.ok,
            message: o.message.clone(),
            line: o.line,
            ended: o.ended.map(|e| if e == Ended::Stopped { "stopped" } else { "stuck" }),
            changes: o.changes,
            ms: o.ms,
            printed: o.printed.iter().take(PRINTED_LINES).map(|p| (p.level.clone(), p.text.chars().take(PRINTED_CHARS).collect())).collect(),
        }
    }
}

/// The answer to the caller (`{status, body}`), how the run is logged, and the log's note.
pub fn answer(r: &ScriptResult) -> (Value, Outcome, Option<String>) {
    let printed: Vec<Value> = r.printed.iter().map(|(l, t)| json!({"level": l, "text": t})).collect();
    if r.ok {
        return (json!({"status": 200, "body": {"ok": true, "changes": r.changes, "ms": r.ms as u64, "printed": printed}}), Outcome::Done, None);
    }
    let message = r.message.clone().unwrap_or_else(|| "The script did not finish.".to_string());
    let mut body = json!({"ok": false, "reason": "failed", "message": message, "printed": printed});
    if let Some(l) = r.line.filter(|l| *l > 0) {
        body["line"] = json!(l);
    }
    if let Some(e) = r.ended {
        body["ended"] = json!(e);
    }
    (json!({"status": 422, "body": body}), Outcome::Failed, Some(message))
}
