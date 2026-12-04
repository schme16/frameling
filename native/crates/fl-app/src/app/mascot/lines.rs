//! Everything Quill says lives in `lines.json` (`src/ui/mascot/lines.ts`), so it can be edited without touching code. Code reads it through
//! `line` / `lines` / `line_parts`.

#![allow(dead_code)]

use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

static LINES_JSON: &str = include_str!("../../../assets/mascot/lines.json");

fn all() -> &'static Value {
    static ALL: OnceLock<Value> = OnceLock::new();
    ALL.get_or_init(|| serde_json::from_str(LINES_JSON).unwrap_or(Value::Null))
}

fn gap() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    // `\w` here is JavaScript's: ASCII letters, digits and the underscore.
    RE.get_or_init(|| Regex::new(r"\{([A-Za-z0-9_]+)\}").expect("the gap pattern is good"))
}

/// Every line id, in the file's order.
pub fn line_ids() -> Vec<String> {
    all().as_object().map(|o| o.keys().filter(|k| !k.starts_with('$')).cloned().collect()).unwrap_or_default()
}

fn entry(id: &str) -> Option<&'static Value> {
    all().get(id).filter(|_| !id.starts_with('$'))
}

/// The raw words of a line: a string, or a list of them.
pub fn text_of(id: &str) -> Option<&'static Value> {
    entry(id).and_then(|e| e.get("text"))
}

/// Fills {name} style gaps. Anything not given stays as written, so a gap is easy to spot.
pub fn fill(text: &str, vars: &[(&str, &str)]) -> String {
    gap()
        .replace_all(text, |c: &regex::Captures| match vars.iter().find(|(k, _)| *k == &c[1]) {
            Some((_, v)) => v.to_string(),
            None => c[0].to_string(),
        })
        .into_owned()
}

/// The {gaps} in a piece of text, in order, without repeats.
pub fn placeholders(text: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in text {
        for m in gap().captures_iter(t) {
            if !out.contains(&m[1].to_string()) {
                out.push(m[1].to_string());
            }
        }
    }
    out
}

/// All of a line (several bubbles, or a set to pick from). A single line comes back as a list of one. Empty for a line there is not.
pub fn lines(id: &str, vars: &[(&str, &str)]) -> Vec<String> {
    match text_of(id) {
        Some(Value::String(s)) => vec![fill(s, vars)],
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(|s| fill(s, vars)).collect(),
        _ => Vec::new(),
    }
}

/// One line of Quill's, with its gaps filled. A list gives its first item. Empty for a line there is not.
pub fn line(id: &str, vars: &[(&str, &str)]) -> String {
    lines(id, vars).into_iter().next().unwrap_or_default()
}

/// A line split around its gaps, so they can be filled with anything (bold text, say). A gap with no value in `names` is left out.
pub fn line_parts(id: &str, names: &[&str]) -> Vec<Part> {
    let text = line(id, &[]);
    let mut out = Vec::new();
    let mut at = 0;
    for m in gap().captures_iter(&text) {
        let whole = m.get(0).expect("a match has its whole");
        if !names.contains(&&m[1]) {
            continue;
        }
        if whole.start() > at {
            out.push(Part::Text(text[at..whole.start()].to_string()));
        }
        out.push(Part::Gap(m[1].to_string()));
        at = whole.end();
    }
    if at < text.len() {
        out.push(Part::Text(text[at..].to_string()));
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text(String),
    Gap(String),
}
