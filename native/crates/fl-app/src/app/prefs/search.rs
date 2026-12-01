//! Searching the rows of Preferences (`src/ui/prefsSearch.ts`). The words are scored by the same `score_word` the command
//! palette and the help use; this file only says how the parts of a row count. Held to the TypeScript's own scores, exactly
//! (`goldens/prefs/search.json.gz`).

use super::index::{Kind, PrefRow};
use super::pages::Page;
use crate::app::shell::localecmp::locale_compare;
use crate::app::shell::matcher::{same_spelling, same_words, score_word, words_of};

// How much each part of a row counts: its own name most, then the other names for it, then where it lives, then its explainer.
const W_LABEL: f64 = 1.0;
const W_ALSO: f64 = 0.92;
const W_WHERE: f64 = 0.55;
const W_HINT: f64 = 0.4;
/// A fuzzy match this weak, in a part this far down, is noise.
const FLOOR: f64 = 12.0;
/// Commands from the Keyboard page rank behind the settings, and only a few show.
const COMMAND_PENALTY: f64 = 18.0;
const MAX_COMMANDS: usize = 5;
pub const DEFAULT_LIMIT: usize = 40;

#[derive(Clone, Debug)]
pub struct Hit {
    /// Index into the rows the search was made over.
    pub row: usize,
    pub score: f64,
}

/// A row with its words worked out once.
struct Prepared {
    label: Vec<String>,
    also: Vec<Vec<String>>,
    also_words: Vec<String>,
    where_: Vec<String>,
    page: String,
    hint: Vec<String>,
}

/// The rows, ready to search. Building it is the slow part, so the window builds it once.
pub struct Index {
    pub rows: Vec<PrefRow>,
    prepared: Vec<Prepared>,
}

impl Index {
    pub fn new(rows: Vec<PrefRow>) -> Index {
        let prepared = rows
            .iter()
            .map(|r| {
                let command = r.kind == Kind::Command;
                let where_text = if command { r.group.clone().unwrap_or_default() } else { format!("{} {}", r.page.name(), r.group.clone().unwrap_or_default()) };
                Prepared {
                    label: same_words(&r.label),
                    also: r.also.iter().map(|a| same_words(a)).collect(),
                    also_words: r.also.iter().flat_map(|a| same_words(a)).collect(),
                    where_: same_words(&where_text),
                    page: if command { String::new() } else { same_words(r.page.name()).join(" ") },
                    hint: same_words(r.hint.as_deref().unwrap_or("")),
                }
            })
            .collect();
        Index { rows, prepared }
    }

    /// Rows that match, best first. Every word typed has to match somewhere in the row (a typo or the other spelling is fine), and
    /// the rows of one page are kept together in the order of the best of them. Nothing typed, or nothing near, gives an empty list.
    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit> {
        let words: Vec<String> = words_of(query).iter().map(|w| same_spelling(w)).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let whole = words.join(" ");
        let mut hits: Vec<Hit> = Vec::new();
        for (i, p) in self.prepared.iter().enumerate() {
            let mut score = score_row(&words, p, &whole);
            if score <= 0.0 {
                continue;
            }
            if self.rows[i].kind == Kind::Command {
                score = (score - COMMAND_PENALTY).max(1.0);
            }
            hits.push(Hit { row: i, score });
        }
        hits.sort_by(|a, b| {
            let d = b.score - a.score;
            if d < 0.0 {
                std::cmp::Ordering::Less
            } else if d > 0.0 {
                std::cmp::Ordering::Greater
            } else {
                locale_compare(&self.rows[a.row].label, &self.rows[b.row].label)
            }
        });
        let mut commands = 0;
        let kept: Vec<Hit> = hits
            .into_iter()
            .filter(|h| {
                if self.rows[h.row].kind != Kind::Command {
                    return true;
                }
                commands += 1;
                commands <= MAX_COMMANDS
            })
            .take(limit)
            .collect();
        self.group_by_page(kept)
    }

    /// The pages in the order of their best row, and inside a page the best row first. Commands from the Keyboard page come last, on their own.
    pub fn group_by_page(&self, hits: Vec<Hit>) -> Vec<Hit> {
        let is_command = |h: &Hit| self.rows[h.row].kind == Kind::Command;
        let (commands, plain): (Vec<Hit>, Vec<Hit>) = hits.into_iter().partition(is_command);
        let mut order: Vec<Page> = Vec::new();
        for h in &plain {
            let p = self.rows[h.row].page;
            if !order.contains(&p) {
                order.push(p);
            }
        }
        let mut out: Vec<Hit> = Vec::new();
        for page in order {
            out.extend(plain.iter().filter(|h| self.rows[h.row].page == page).cloned());
        }
        out.extend(commands);
        out
    }
}

fn solid(score: f64) -> f64 {
    if score >= 50.0 { score } else { 0.0 }
}

fn score_row(words: &[String], p: &Prepared, whole: &str) -> f64 {
    let mut total = 0.0;
    for w in words {
        // The explainer and the page name are long and many; only a real word match counts there, never a near miss.
        let s = (score_word(w, &p.label) * W_LABEL).max(score_word(w, &p.also_words) * W_ALSO).max(solid(score_word(w, &p.where_)) * W_WHERE).max(solid(score_word(w, &p.hint)) * W_HINT);
        if s < FLOOR {
            return 0.0;
        }
        total += s;
    }
    total /= words.len() as f64;
    // The whole thing typed is one of its names ("dark mode", "canvas size"): that is the row.
    let names: Vec<&Vec<String>> = std::iter::once(&p.label).chain(p.also.iter()).collect();
    if names.iter().any(|n| n.join(" ") == whole) {
        total += 60.0;
    } else if names.iter().any(|n| n.join(" ").starts_with(whole)) {
        total += 30.0;
    } else if words.len() > 1 && names.iter().any(|n| words.iter().all(|w| n.iter().any(|x| x == w || x.starts_with(w.as_str())))) {
        total += 20.0;
    }
    // Typing the name of a page lists that page first.
    if !p.page.is_empty() && whole.chars().count() >= 3 && p.page.starts_with(whole) {
        total += 35.0;
    }
    total
}

/// Screen reader words for how many were found (`foundSaid`).
pub fn found_said(n: usize, query: &str) -> String {
    if super::fields::js_trim(query).is_empty() {
        return String::new();
    }
    if n == 0 {
        return format!("Nothing in Preferences matches {}. Press Enter to search the help instead.", super::fields::js_trim(query));
    }
    if n == 1 { "One setting found. Press Enter to go to it.".into() } else { format!("{n} settings found. Use the up and down arrows, then Enter to go to one.") }
}
