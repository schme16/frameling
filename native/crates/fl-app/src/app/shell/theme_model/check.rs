//! Contrast checks for the pairs that matter for reading, in plain words (`src/ui/themes/contrast.ts`). The ratios are WCAG ones: 4.5 is
//! the usual bar for words, 3 the bar for big or non-essential things.

use super::colour::{contrast_of, ensure};
use super::tokens::{SNAP_CONTROLS, Tokens};

#[derive(Clone, Debug)]
pub struct Check {
    pub id: String,
    /// The tokens being compared: the thing you read, then what it sits on.
    pub fg: String,
    pub bg: String,
    /// Needed for "good".
    pub min: f64,
    /// What it is, in plain words.
    pub what: String,
    /// True for words, false for shapes like the playhead.
    pub words: bool,
}

fn c(id: &str, fg: &str, bg: &str, min: f64, what: &str, words: bool) -> Check {
    Check { id: id.into(), fg: fg.into(), bg: bg.into(), min, what: what.into(), words }
}

pub fn checks() -> Vec<Check> {
    let mut v = vec![
        c("text-bg", "text", "bg", 4.5, "Main text on the app background", true),
        c("text-panel", "text", "panel", 4.5, "Main text on panels", true),
        c("text-panel2", "text", "panel-2", 4.5, "Main text on the second panel shade", true),
        c("text-raised", "text", "raised", 4.5, "Main text on buttons and cards", true),
        c("text-warn", "text", "peach-soft", 4.5, "Main text on warning notes", true),
        c("muted-panel", "muted", "panel", 4.5, "Softer text on panels", true),
        c("muted-panel2", "muted", "panel-2", 4.5, "Softer text on the second panel shade", true),
        c("muted-bg", "muted", "bg", 4.5, "Softer text on the app background", true),
        c("muted-raised", "muted", "raised", 4.5, "Softer text on buttons and cards", true),
        c("faint-raised", "faint", "raised", 4.5, "Hints on buttons and cards", true),
        c("faint-panel", "faint", "panel", 4.5, "Hints on panels", true),
        c("faint-panel2", "faint", "panel-2", 4.5, "Hints on the second panel shade", true),
        c("text-tip", "tip-fg", "tip-bg", 4.5, "Words in a tooltip", true),
        c("muted-tip", "tip-soft", "tip-bg", 4.5, "Softer words in a tooltip", true),
        c("link-tip", "tip-link", "tip-bg", 4.5, "The Learn more link in a tooltip", true),
        c("chosen", "chosen-fg", "chosen-bg", 4.5, "Text on the chosen colour", true),
        c("accent-panel", "accent", "panel", 3.0, "Links on panels", true),
        c("danger-panel", "danger", "panel", 3.0, "Warnings on panels", true),
        c("cel", "cel-key", "panel-2", 3.0, "Frames on the timeline", false),
        c("playhead", "playhead", "panel-2", 3.0, "The playhead on the timeline", false),
        c("focus", "focus", "bg", 3.0, "The keyboard focus ring", false),
    ];
    // Each snap colour is a line on the canvas surround and a dot in the note over the panels.
    for s in SNAP_CONTROLS.iter() {
        let l = s.label.to_lowercase();
        v.push(c(&format!("{}-canvas", s.token), s.token, "canvas-bg", 3.0, &format!("The {l} snap line on the canvas"), false));
        v.push(c(&format!("{}-panel", s.token), s.token, "panel", 3.0, &format!("The {l} snap dot on panels"), false));
    }
    v
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Good,
    Warn,
    Bad,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Level::Good => "good",
            Level::Warn => "warn",
            Level::Bad => "bad",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CheckResult {
    pub check: Check,
    pub ratio: f64,
    pub level: Level,
    /// A sentence for people, or empty when it is fine.
    pub message: String,
}

pub fn level_for(ratio: f64, min: f64) -> Level {
    if ratio >= min {
        Level::Good
    } else if ratio >= min * 0.75 {
        Level::Warn
    } else {
        Level::Bad
    }
}

pub fn check_contrast(tokens: &Tokens) -> Vec<CheckResult> {
    checks()
        .into_iter()
        .map(|c| {
            let ratio = contrast_of(tokens.get(&c.fg).map_or("#000000", String::as_str), tokens.get(&c.bg).map_or("#ffffff", String::as_str));
            let level = level_for(ratio, c.min);
            let message = match (level, c.words) {
                (Level::Good, _) => String::new(),
                (Level::Warn, true) => format!("{}: this text may be hard to read.", c.what),
                (_, true) => format!("{}: this text is hard to read.", c.what),
                (Level::Warn, false) => format!("{}: this may be hard to see.", c.what),
                (_, false) => format!("{}: this is hard to see.", c.what),
            };
            CheckResult { check: c, ratio, level, message }
        })
        .collect()
}

/// Only the ones that need attention.
pub fn problems(tokens: &Tokens) -> Vec<CheckResult> {
    check_contrast(tokens).into_iter().filter(|r| r.level != Level::Good).collect()
}

/// The problems that involve one token (for the warning under its colour control).
pub fn problems_for<'a>(all: &'a [CheckResult], token: &str) -> Vec<&'a CheckResult> {
    all.iter().filter(|r| r.level != Level::Good && (r.check.fg == token || r.check.bg == token)).collect()
}

/// Nudges the readable side of a pair (the text, never the background) until it passes. Returns the new value.
pub fn fix_pair(tokens: &Tokens, check: &Check) -> String {
    ensure(tokens.get(&check.fg).map_or("", String::as_str), tokens.get(&check.bg).map_or("", String::as_str), check.min)
}
