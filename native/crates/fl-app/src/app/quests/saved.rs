//! What is remembered of the quests between runs (`src/quests/saved.ts`): finished, badges, the one put down. Kept as `quests.json` in the app's
//! settings folder in the same shape the Electron app keeps under `frameling.quests.v1`, so a person's progress carries over.

use super::types::{Paused, Progress};
use serde_json::{Value, json};

/// The key the Electron app keeps it under in its local storage.
pub const QUESTS_KEY: &str = "frameling.quests.v1";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    pub completed: Vec<String>,
    pub badges: Vec<String>,
    pub paused: Option<Paused>,
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

/// Reads what was saved. None for nothing saved, or something that isn't a saved object at all; damaged parts are dropped one by one.
pub fn read_saved(raw: Option<&str>) -> Option<Saved> {
    let raw = raw.filter(|r| !r.is_empty())?;
    let v = serde_json::from_str::<Value>(raw).ok().filter(|v| !v.is_null())?;
    // Anything that parses and isn't an object (a list, a number) has none of the fields, so it reads as nothing saved yet but is still saved.
    let paused = v.get("paused").and_then(|p| {
        let id = p.get("id")?.as_str()?;
        let step = p.get("step")?;
        // JavaScript's Number.isInteger: a whole number, however it is written.
        let n = step.as_f64().filter(|n| n.fract() == 0.0)?;
        Some(Paused { id: id.to_string(), step: n.max(0.0) as usize })
    });
    Some(Saved { completed: strings(v.get("completed")), badges: strings(v.get("badges")), paused })
}

/// What `save` writes: the finished quests, the badges and the one being played or put down.
pub fn saved_json(p: &Progress) -> String {
    let paused = match &p.active {
        Some(id) => Some(Paused { id: id.clone(), step: p.step }),
        None => p.paused.clone(),
    };
    json!({"v": 1, "completed": p.completed, "badges": p.badges, "paused": paused.map(|x| json!({"id": x.id, "step": x.step}))}).to_string()
}

/// Fresh progress with what was saved on it.
pub fn progress_from(saved: Option<Saved>) -> Progress {
    let mut p = Progress::default();
    if let Some(s) = saved {
        p.completed = s.completed;
        p.badges = s.badges;
        p.paused = s.paused;
    }
    p
}
