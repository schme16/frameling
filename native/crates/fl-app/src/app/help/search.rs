//! Help search (`src/ui/help/search.ts`): titles and headings count most, then keywords, then the words in the text; typos are
//! forgiven. Held to the hits and the scores today's gives for a few hundred queries.

use std::rc::Rc;

use fl_doc::registry::{HelpTopic, Registry};

use super::markdown::{plain, slug};
use crate::app::shell::localecmp::locale_compare;
use crate::app::shell::matcher::{score_word, words_of};

#[derive(Clone, Debug)]
pub struct Hit {
    pub topic: Rc<HelpTopic>,
    /// The heading inside the topic that matched, if it was a section and not the opening.
    pub anchor: Option<String>,
    pub heading: Option<String>,
    pub snippet: String,
    pub score: f64,
}

struct Entry {
    topic: Rc<HelpTopic>,
    anchor: Option<String>,
    heading: Option<String>,
    text: String,
    head_words: Vec<String>,
    body_words: Vec<String>,
    title_lower: String,
    /// The topic's keywords, on its opening entry only.
    keywords: Vec<String>,
}

/// The words of every topic cut into an opening and one entry per heading, ready to rank.
pub struct Index {
    entries: Vec<Entry>,
}

/// `#{1,4}` and then a space: a line that starts a new section.
fn starts_section(line: &str) -> bool {
    let n = line.chars().take_while(|c| *c == '#').count();
    (1..=4).contains(&n) && line[n..].chars().next().is_some_and(char::is_whitespace)
}

/// The body cut before each heading line (`split(/\n(?=#{1,4}\s)/)`).
fn parts(body: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, _) in body.match_indices('\n') {
        if starts_section(&body[i + 1..]) {
            out.push(&body[start..i]);
            start = i + 1;
        }
    }
    out.push(&body[start..]);
    out
}

/// `^#{1,4}\s+(.*)\n?`: the heading text, and how much of the part it took.
fn heading_of(part: &str) -> Option<(String, usize)> {
    let n = part.chars().take_while(|c| *c == '#').count();
    if !(1..=4).contains(&n) {
        return None;
    }
    let rest = &part[n..];
    let ws = rest.len() - rest.trim_start().len();
    if ws == 0 {
        return None;
    }
    let after = &rest[ws..];
    let line_end = after.find('\n').unwrap_or(after.len());
    let used = n + ws + line_end + usize::from(line_end < after.len());
    Some((after[..line_end].to_string(), used))
}

impl Index {
    pub fn build(reg: &Registry, topics: &[Rc<HelpTopic>]) -> Index {
        let mut entries = Vec::new();
        for t in topics {
            let body = reg.help_body(t);
            for (i, part) in parts(&body).into_iter().enumerate() {
                let m = heading_of(part);
                let heading = if i > 0 { m.as_ref().map(|h| h.0.clone()) } else { None };
                let text = match &m {
                    Some((_, used)) if i > 0 => plain(&part[*used..]),
                    _ => plain(part),
                };
                let keywords = t.keywords.clone().unwrap_or_default();
                let opening = if i == 0 { format!("{} {}", t.summary, keywords.join(" ")) } else { String::new() };
                let head = format!("{} {} {}", t.title, heading.clone().unwrap_or_default(), opening);
                let title_lower = t.title.to_lowercase();
                let title_lower = title_lower.strip_prefix("the ").unwrap_or(&title_lower).to_string();
                entries.push(Entry {
                    topic: t.clone(),
                    anchor: heading.as_ref().map(|h| slug(h)),
                    heading,
                    head_words: words_of(&head),
                    body_words: words_of(&text),
                    text,
                    title_lower,
                    keywords: if i == 0 { keywords.iter().map(|k| k.to_lowercase()).collect() } else { Vec::new() },
                });
            }
        }
        Index { entries }
    }

    /// Ranked matches, best first, at most three from any one topic.
    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit> {
        let words = words_of(query);
        if words.is_empty() {
            return Vec::new();
        }
        let exact = js_trim(query).to_lowercase();
        let mut hits: Vec<Hit> = Vec::new();
        for e in &self.entries {
            let mut score = 0.0;
            let mut all = true;
            for w in &words {
                let head = score_word(w, &e.head_words);
                let body = score_word(w, &e.body_words) * 0.4;
                if head <= 0.0 && body <= 0.0 {
                    all = false;
                    break;
                }
                score += head.max(body);
            }
            if !all {
                continue;
            }
            score /= words.len() as f64;
            if words.len() == 1 && e.title_lower.starts_with(words[0].as_str()) {
                score += 20.0;
            } else if e.keywords.iter().any(|k| *k == exact) {
                // Typed exactly what a keyword says ("save", "lost my work"): that's the topic people mean.
                score += 15.0;
            }
            if e.anchor.is_none() {
                score += 3.0;
            }
            hits.push(Hit { topic: e.topic.clone(), anchor: e.anchor.clone(), heading: e.heading.clone(), snippet: snippet(&e.text, &words[0]), score });
        }
        // A stable sort, best first, as the TypeScript's.
        hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        let mut per: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        hits.into_iter()
            .filter(|h| {
                let n = per.entry(h.topic.id.clone()).or_insert(0);
                *n += 1;
                *n <= 3
            })
            .take(limit)
            .collect()
    }
}

/// JavaScript's `trim`.
fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

/// Around the first place the word shows, in UTF-16 units as JavaScript cuts.
fn snippet(text: &str, word: &str) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let lower: Vec<u16> = text.to_lowercase().encode_utf16().collect();
    let w: Vec<u16> = word.encode_utf16().collect();
    let cut = |a: usize, b: usize| String::from_utf16_lossy(&units[a.min(units.len())..b.min(units.len())]);
    let at = if w.is_empty() { Some(0) } else { lower.windows(w.len()).position(|x| x == w.as_slice()) };
    match at {
        None => cut(0, 140),
        Some(i) => {
            let start = i.saturating_sub(50);
            format!("{}{}{}", if start > 0 { "…" } else { "" }, cut(start, start + 150), if start + 150 < units.len() { "…" } else { "" })
        }
    }
}

/// Contents order: the way a beginner meets things, from the first drawing to sharing it. Anything else after, alphabetically.
pub const SECTION_ORDER: [&str; 16] = ["Getting started", "Basics", "Drawing", "Animating", "Pixel art", "Symbols and motion", "Rigging", "Effects", "Sound", "Files", "Exporting", "Workspace", "Settings", "Streaming", "Scripts", "Plugins"];

pub struct Section {
    pub name: String,
    pub topics: Vec<Rc<HelpTopic>>,
}

pub fn sections(topics: &[Rc<HelpTopic>]) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    for t in topics {
        match out.iter_mut().find(|s| s.name == t.section) {
            Some(s) => s.topics.push(t.clone()),
            None => out.push(Section { name: t.section.clone(), topics: vec![t.clone()] }),
        }
    }
    let rank = |n: &str| SECTION_ORDER.iter().position(|s| *s == n).unwrap_or(SECTION_ORDER.len());
    out.sort_by(|a, b| rank(&a.name).cmp(&rank(&b.name)).then_with(|| locale_compare(&a.name, &b.name)));
    for s in &mut out {
        s.topics.sort_by(|a, b| {
            let (x, y) = (a.order.unwrap_or(50.0), b.order.unwrap_or(50.0));
            x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal).then_with(|| locale_compare(&a.title, &b.title))
        });
    }
    out
}
