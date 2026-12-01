//! The small Markdown the help topics are written in (`src/ui/help/markdown.tsx`, the parser half): `#` headings, paragraphs, `-` and
//! `1.` lists, fenced code, `| tables |`, `>` notes, `---`, `**bold**`, `*italic*`, `` `code` `` and `[links](help:topic#heading)`.
//! Parsing is separate from drawing (`view.rs`), as in the TypeScript, and held to the blocks it writes for every topic.

use std::sync::LazyLock;

use regex::Regex;
#[cfg(test)]
use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text(String),
    Bold(Vec<Inline>),
    Italic(Vec<Inline>),
    Code(String),
    Link { href: String, children: Vec<Inline> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading { level: usize, text: String, slug: String },
    P(Vec<Inline>),
    Ul(Vec<Vec<Inline>>),
    Ol(Vec<Vec<Inline>>),
    Code(String),
    Table { head: Vec<Vec<Inline>>, rows: Vec<Vec<Vec<Inline>>> },
    Note(Vec<Inline>),
    Hr,
}

/// Where a `help:` link goes.
#[derive(Clone, Debug, PartialEq)]
pub struct HelpLink {
    pub topic: String,
    pub anchor: Option<String>,
}

/// A heading's anchor: "Pick a colour!" becomes "pick-a-colour".
pub fn slug(text: &str) -> String {
    let lower = text.to_lowercase();
    let mut out = String::new();
    let mut gap = false;
    for c in lower.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || ('\u{c0}'..='\u{24f}').contains(&c) {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}

re!(FENCE_BLOCK, r"(?s)```.*?```");
re!(FENCE_MARK, r"```[A-Za-z0-9_]*\n?");
re!(IMAGE, r"!\[[^\]]*\]\([^)]*\)");
re!(LINK, r"\[([^\]]+)\]\([^)]*\)");
re!(HEADING_MARK, r"(?m)^#{1,6}\s+");
re!(QUOTE_MARK, r"(?m)^>\s?");
re!(BULLET_MARK, r"(?m)^\s*[-*]\s+");
re!(NUMBER_MARK, r"(?m)^\s*[0-9]+\.\s+");
re!(TABLE_RULE, r"(?m)^\|?[\s:|-]+\|[\s:|-]*$");
re!(SPACES, r"\s+");

/// The text with the Markdown marks removed, for searching and snippets.
pub fn plain(md: &str) -> String {
    let s = FENCE_BLOCK.replace_all(md, |c: &regex::Captures| FENCE_MARK.replace_all(&c[0], "").into_owned());
    let s = IMAGE.replace_all(&s, "");
    let s = LINK.replace_all(&s, "$1");
    let s = HEADING_MARK.replace_all(&s, "");
    let s = QUOTE_MARK.replace_all(&s, "");
    let s = BULLET_MARK.replace_all(&s, "");
    let s = NUMBER_MARK.replace_all(&s, "");
    let s = TABLE_RULE.replace_all(&s, "");
    let s = s.replace('|', " ").replace(['*', '_', '`'], "");
    SPACES.replace_all(&s, " ").trim().to_string()
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

pub fn parse_inline(s: &str) -> Vec<Inline> {
    let c: Vec<char> = s.chars().collect();
    parse_chars(&c)
}

fn find(c: &[char], what: &[char], from: usize) -> Option<usize> {
    if from > c.len() {
        return None;
    }
    (from..c.len().saturating_sub(what.len() - 1)).find(|&k| c[k..k + what.len()] == *what)
}

fn parse_chars(s: &[char]) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut i = 0;
    fn flush(out: &mut Vec<Inline>, buf: &mut String) {
        if !buf.is_empty() {
            out.push(Inline::Text(std::mem::take(buf)));
        }
    }
    while i < s.len() {
        let ch = s[i];
        if ch == '\\' && i + 1 < s.len() {
            buf.push(s[i + 1]);
            i += 2;
        } else if ch == '`' {
            match find(s, &['`'], i + 1) {
                Some(end) if end > i => {
                    flush(&mut out, &mut buf);
                    out.push(Inline::Code(s[i + 1..end].iter().collect()));
                    i = end + 1;
                }
                _ => {
                    buf.push(ch);
                    i += 1;
                }
            }
        } else if ch == '*' && s.get(i + 1) == Some(&'*') {
            match find(s, &['*', '*'], i + 2) {
                Some(end) if end > i + 2 => {
                    flush(&mut out, &mut buf);
                    out.push(Inline::Bold(parse_chars(&s[i + 2..end])));
                    i = end + 2;
                }
                _ => {
                    buf.push(ch);
                    i += 1;
                }
            }
        } else if ch == '*' || ch == '_' {
            let end = find(s, &[ch], i + 1);
            // `_` inside a word (snake_case) isn't emphasis.
            let wordy = ch == '_' && i > 0 && is_word_char(s[i - 1]);
            match end {
                Some(end) if end > i + 1 && !wordy && s.get(i + 1) != Some(&' ') => {
                    flush(&mut out, &mut buf);
                    out.push(Inline::Italic(parse_chars(&s[i + 1..end])));
                    i = end + 1;
                }
                _ => {
                    buf.push(ch);
                    i += 1;
                }
            }
        } else if ch == '[' {
            if let Some((text_end, url_end)) = link_at(s, i) {
                flush(&mut out, &mut buf);
                out.push(Inline::Link { href: s[text_end + 2..url_end].iter().collect(), children: parse_chars(&s[i + 1..text_end]) });
                i = url_end + 1;
            } else {
                buf.push(ch);
                i += 1;
            }
        } else {
            buf.push(ch);
            i += 1;
        }
    }
    flush(&mut out, &mut buf);
    out
}

/// `[text](url)` at `i`: where the text ends (its `]`) and where the url ends (its `)`). The text has no `]` and isn't empty; the url
/// has no space and no `)` and isn't empty (`/^\[([^\]]+)\]\(([^)\s]+)\)/`).
fn link_at(s: &[char], i: usize) -> Option<(usize, usize)> {
    let close = (i + 1..s.len()).find(|&k| s[k] == ']')?;
    if close == i + 1 || s.get(close + 1) != Some(&'(') {
        return None;
    }
    let url_start = close + 2;
    let mut k = url_start;
    while k < s.len() && s[k] != ')' && !s[k].is_whitespace() {
        k += 1;
    }
    (k < s.len() && s[k] == ')' && k > url_start).then_some((close, k))
}

fn cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    t.split('|').map(|c| c.trim().to_string()).collect()
}

re!(TABLE_SEP, r"^\|?[\s:|-]+\|[\s:|-]*$");
re!(UL, r"^\s*[-*]\s+");
re!(OL, r"^\s*[0-9]+\.\s+");
re!(HR, r"^(-{3,}|\*{3,})\s*$");
re!(HEAD, r"^(#{1,4})\s+(.*)$");
re!(WRAPPED, r"^\s{2,}\S");
re!(PARA_STOP, r"^(#{1,4}\s|```|>|\s*[-*]\s|\s*[0-9]+\.\s|\|)");

pub fn parse_blocks(md: &str) -> Vec<Block> {
    let text = md.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            i += 1;
            continue;
        }
        if line.starts_with("```") {
            let mut body = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].starts_with("```") {
                body.push(lines[i]);
                i += 1;
            }
            i += 1;
            out.push(Block::Code(body.join("\n")));
            continue;
        }
        if let Some(h) = HEAD.captures(line) {
            out.push(Block::Heading { level: h[1].len(), text: h[2].trim().to_string(), slug: slug(&h[2]) });
            i += 1;
            continue;
        }
        if HR.is_match(line) {
            out.push(Block::Hr);
            i += 1;
            continue;
        }
        if line.starts_with('|') && lines.get(i + 1).is_some_and(|l| TABLE_SEP.is_match(l)) {
            let head = cells(line).iter().map(|c| parse_inline(c)).collect();
            i += 2;
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].starts_with('|') {
                rows.push(cells(lines[i]).iter().map(|c| parse_inline(c)).collect());
                i += 1;
            }
            out.push(Block::Table { head, rows });
            continue;
        }
        if line.starts_with('>') {
            let mut body = Vec::new();
            while i < lines.len() && lines[i].starts_with('>') {
                let l = lines[i].strip_prefix('>').unwrap();
                body.push(l.strip_prefix(|c: char| c.is_whitespace()).unwrap_or(l).to_string());
                i += 1;
            }
            out.push(Block::Note(parse_inline(&body.join(" "))));
            continue;
        }
        if UL.is_match(line) || OL.is_match(line) {
            let ordered = OL.is_match(line);
            let re: &Regex = if ordered { &OL } else { &UL };
            let mut items = Vec::new();
            while i < lines.len() && re.is_match(lines[i]) {
                let mut t = re.replace(lines[i], "").into_owned();
                i += 1;
                // A wrapped line belongs to the item above it.
                while i < lines.len() && !lines[i].trim().is_empty() && WRAPPED.is_match(lines[i]) && !UL.is_match(lines[i]) && !OL.is_match(lines[i]) {
                    t.push(' ');
                    t.push_str(lines[i].trim());
                    i += 1;
                }
                items.push(parse_inline(&t));
            }
            out.push(if ordered { Block::Ol(items) } else { Block::Ul(items) });
            continue;
        }
        // A paragraph runs until a blank line or the start of another block.
        let mut para: Vec<&str> = Vec::new();
        while i < lines.len() && !lines[i].trim().is_empty() && !PARA_STOP.is_match(lines[i]) {
            para.push(lines[i].trim());
            i += 1;
        }
        if para.is_empty() {
            para.push(lines[i].trim());
            i += 1;
        }
        out.push(Block::P(parse_inline(&para.join(" "))));
    }
    out
}

/// `help:topic#anchor` is where it goes; anything else is an outside link.
pub fn parse_help_link(href: &str) -> Option<HelpLink> {
    let rest = href.strip_prefix("help:")?;
    let mut parts = rest.split('#');
    let topic = parts.next().unwrap_or("").to_string();
    let anchor = parts.next().filter(|a| !a.is_empty()).map(str::to_string);
    Some(HelpLink { topic, anchor })
}

/// `cmd:id` runs a command (the topic writes the link, the browser runs it).
pub fn parse_command_link(href: &str) -> Option<&str> {
    href.strip_prefix("cmd:").filter(|id| !id.is_empty())
}

// ---------------------------------------------------------------- as JSON, for the golden check

#[cfg(test)]
pub fn inline_json(list: &[Inline]) -> Value {
    Value::Array(
        list.iter()
            .map(|n| match n {
                Inline::Text(t) => json!({"t": "text", "text": t}),
                Inline::Bold(c) => json!({"t": "bold", "children": inline_json(c)}),
                Inline::Italic(c) => json!({"t": "italic", "children": inline_json(c)}),
                Inline::Code(t) => json!({"t": "code", "text": t}),
                Inline::Link { href, children } => json!({"t": "link", "href": href, "children": inline_json(children)}),
            })
            .collect(),
    )
}

#[cfg(test)]
pub fn blocks_json(list: &[Block]) -> Value {
    let items = |v: &Vec<Vec<Inline>>| Value::Array(v.iter().map(|i| inline_json(i)).collect());
    Value::Array(
        list.iter()
            .map(|b| match b {
                Block::Heading { level, text, slug } => json!({"t": "heading", "level": level, "text": text, "slug": slug}),
                Block::P(c) => json!({"t": "p", "children": inline_json(c)}),
                Block::Ul(v) => json!({"t": "ul", "items": items(v)}),
                Block::Ol(v) => json!({"t": "ol", "items": items(v)}),
                Block::Code(t) => json!({"t": "code", "text": t}),
                Block::Table { head, rows } => json!({"t": "table", "head": items(head), "rows": Value::Array(rows.iter().map(items).collect())}),
                Block::Note(c) => json!({"t": "note", "children": inline_json(c)}),
                Block::Hr => json!({"t": "hr"}),
            })
            .collect(),
    )
}
