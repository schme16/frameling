//! What the streaming parts remember between runs, in `stream.json` beside the other settings: which of the streaming tools are
//! switched off, whether audience features were left on, how long the last vote and round ran, which dares and pen modifiers the
//! streamer switched off, the Twitch links, the board's layout. A kept prompt jar is words and nothing else, in `stream-jar.json`.
//! Nothing here is about any viewer, and no token is ever kept here (the Twitch sign-in is `twitch.rs`'s own).

use crate::app::shell::prefs::{config_dir, write_atomic};
use fl_stream::twitch::{Kind, Rule, DEFAULT_KINDS, clean_kinds, clean_rules};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Every feature that is only for streaming, in the order the Features page lists them. The Actions door comes first because the others need it.
pub const STREAM_FEATURES: [&str; 9] = ["stream-door", "quill-reacts", "stream-dares", "stream-penmods", "prompt-jar", "stream-votes", "stream-guess", "stream-overlay", "stream-twitch"];

#[derive(Clone, Debug)]
pub struct Saved {
    pub features_off: BTreeSet<String>,
    pub audience_on: bool,
    pub drawing: bool,
    pub vote_seconds: u32,
    pub guess_seconds: u32,
    pub dares_off: BTreeSet<String>,
    pub penmods_off: BTreeSet<String>,
    pub twitch_kinds: Vec<Kind>,
    pub twitch_rules: Vec<Rule>,
    pub twitch_seeded: bool,
    pub door_port: u16,
    pub board_layout: Value,
    pub seen_start: bool,
}

impl Default for Saved {
    fn default() -> Self {
        Saved { features_off: BTreeSet::new(), audience_on: false, drawing: false, vote_seconds: 60, guess_seconds: 90, dares_off: BTreeSet::new(), penmods_off: BTreeSet::new(), twitch_kinds: DEFAULT_KINDS.to_vec(), twitch_rules: vec![], twitch_seeded: false, door_port: fl_stream::door::DEFAULT_DOOR_PORT, board_layout: Value::Null, seen_start: false }
    }
}

fn strings(v: &Value) -> BTreeSet<String> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
}

fn path() -> Option<std::path::PathBuf> {
    config_dir().map(|d| d.join("stream.json"))
}

impl Saved {
    pub fn from_json(v: &Value) -> Saved {
        let d = Saved::default();
        let lens = |k: &str, ok: &[u32], fallback: u32| v.get(k).and_then(|x| x.get("seconds")).and_then(Value::as_u64).map(|s| s as u32).filter(|s| ok.contains(s)).unwrap_or(fallback);
        let mut rule_n = 0;
        Saved {
            features_off: strings(&v["featuresOff"]).into_iter().filter(|f| STREAM_FEATURES.contains(&f.as_str())).collect(),
            audience_on: v["audience"]["on"] == true,
            drawing: v["audience"]["drawing"] == true,
            vote_seconds: lens("votes", &[30, 60, 120, 0], d.vote_seconds),
            guess_seconds: lens("guess", &[30, 60, 90, 120, 180, 0], d.guess_seconds),
            dares_off: strings(&v["daresOff"]),
            penmods_off: strings(&v["penmodsOff"]),
            twitch_kinds: if v["twitch"]["kinds"].is_array() { clean_kinds(&v["twitch"]["kinds"]) } else { d.twitch_kinds },
            twitch_rules: clean_rules(&v["twitch"]["rules"], &mut |i| {
                rule_n += 1;
                format!("r{i}-{:x}{rule_n}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_nanos() as u64 & 0xffff).unwrap_or(0))
            }),
            twitch_seeded: v["twitch"]["seeded"] == true,
            door_port: v["door"]["port"].as_u64().filter(|p| fl_stream::door::valid_door_port(*p as i64)).map_or(d.door_port, |p| p as u16),
            board_layout: v["board"]["layout"].clone(),
            seen_start: v["seenStart"] == true,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "featuresOff": self.features_off,
            "audience": {"on": self.audience_on, "drawing": self.drawing},
            "votes": {"seconds": self.vote_seconds},
            "guess": {"seconds": self.guess_seconds},
            "daresOff": self.dares_off,
            "penmodsOff": self.penmods_off,
            "twitch": {"kinds": self.twitch_kinds.iter().map(|k| k.word()).collect::<Vec<_>>(), "rules": self.twitch_rules.iter().map(Rule::to_json).collect::<Vec<_>>(), "seeded": self.twitch_seeded},
            "door": {"port": self.door_port},
            "board": {"layout": self.board_layout},
            "seenStart": self.seen_start,
        })
    }

    pub fn load() -> Saved {
        path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map(|v| Saved::from_json(&v)).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = path() {
            write_atomic(&p, serde_json::to_string_pretty(&self.to_json()).unwrap_or_default().as_bytes());
        }
    }
}

fn jar_path() -> Option<std::path::PathBuf> {
    config_dir().map(|d| d.join("stream-jar.json"))
}

/// The kept jar's words, cleaned again on the way in.
pub fn load_jar() -> Vec<String> {
    let v = jar_path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or(Value::Null);
    fl_stream::jar::from_stored(&v, fl_stream::jar::JAR_MAX)
}

pub fn save_jar(words: &[String]) {
    if let Some(p) = jar_path() {
        write_atomic(&p, json!(words).to_string().as_bytes());
    }
}

/// Wipes the saved copy.
pub fn forget_jar() {
    if let Some(p) = jar_path() {
        let _ = std::fs::remove_file(p);
    }
}
