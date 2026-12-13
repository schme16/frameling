//! Re-recording the goldens that list the registry. A new command, help topic or menu item changes these answers on purpose, and
//! this regenerates them from the code instead of by hand (see "Re-recording goldens" in docs/testing.md).
//!
//!   FL_BLESS=1 cargo test -p fl-app bless_ -- --test-threads=1
//!   FL_BLESS=1 cargo test -p fl-doc --test keys bless_keys
//!
//! Without `FL_BLESS` the bless tests do nothing. Each one keeps what is already in a golden (the situations the TypeScript recorded)
//! and changes only what the registry says now, so the git diff afterwards is just what you added or removed.

use std::io::Write;
use std::path::PathBuf;

use serde_json::Value;

/// True when the person asked for the goldens to be re-recorded.
pub fn on() -> bool {
    std::env::var("FL_BLESS").is_ok_and(|v| !v.is_empty() && v != "0")
}

fn goldens() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens")
}

/// Writes a golden: gzip for `.gz`, plain compact JSON otherwise. `rel` is under `native/goldens`.
pub fn write(rel: &str, v: &Value) {
    let p = goldens().join(rel);
    let text = serde_json::to_string(v).unwrap();
    if rel.ends_with(".gz") {
        let mut e = flate2::write::GzEncoder::new(std::fs::File::create(&p).unwrap(), flate2::Compression::best());
        e.write_all(text.as_bytes()).unwrap();
        e.finish().unwrap();
    } else {
        std::fs::write(&p, text).unwrap();
    }
    println!("BLESSED {rel}");
}

/// Writes a file under `native/data` (the menus' recorded situations live in `data/shell/menus.json`) as compact JSON.
pub fn write_data(rel: &str, v: &Value) {
    std::fs::write(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data").join(rel), serde_json::to_string(v).unwrap()).unwrap();
    println!("BLESSED data/{rel}");
}

/// The commands in `data/registry/commands.json` that have an `enabled` test, by id.
fn has_enabled() -> std::collections::HashSet<String> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/registry/commands.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    v.as_array().unwrap().iter().filter(|c| c["hasEnabled"].as_bool() == Some(true)).map(|c| c["id"].as_str().unwrap().to_string()).collect()
}

/// A golden's list of enabled command ids, brought up to date: ids that are gone are dropped, and a command the golden has never
/// seen (not in its `items`) is enabled when it has no `enabled` test of its own. What the TypeScript recorded for the rest stays.
pub fn enabled(old_enabled: &Value, old_items: &Value, ids: &[String]) -> Value {
    let tested = has_enabled();
    let known: std::collections::HashSet<&str> = old_items.as_array().unwrap().iter().filter(|p| p[0] == "command").filter_map(|p| p[1].as_str()).collect();
    let now: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
    let mut out: Vec<Value> = old_enabled.as_array().unwrap().iter().filter(|v| v.as_str().is_some_and(|s| now.contains(s))).cloned().collect();
    for id in ids {
        if !known.contains(id.as_str()) && !tested.contains(id) && !out.iter().any(|v| v == id) {
            out.push(Value::from(id.clone()));
        }
    }
    Value::Array(out)
}
