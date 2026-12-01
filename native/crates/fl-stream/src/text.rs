//! What other people's words become before they can be near the screen (`src/audience/cleanText.ts`), and the small helpers every
//! streaming part shares. JavaScript's own rules are followed on purpose (its whitespace, its UTF-16 lengths, its `\b`), so the same
//! words come out the same here as in today's app.

use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

/// How much of what came in is even looked at.
pub const LOOKED_AT: usize = 400;

/// JavaScript's `\s` (and what `trim` takes off).
pub fn is_js_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

/// `String.prototype.trim`.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// `s.slice(0, n)` counted in UTF-16 units. A character cut in half goes whole (JavaScript would keep half of it, which the next
/// step takes out anyway).
pub fn slice_utf16(s: &str, n: usize) -> String {
    let mut used = 0;
    let mut out = String::new();
    for c in s.chars() {
        used += c.len_utf16();
        if used > n {
            break;
        }
        out.push(c);
    }
    out
}

/// `Array.from(s).slice(0, max).join('')`: the first `max` code points.
pub fn take_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Every run of JavaScript whitespace becomes one space.
pub fn squeeze_space(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        if is_js_space(c) {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

const JS_SPACE_CLASS: &str = r"\t\n\x0B\x0C\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";

static LINKS: LazyLock<Regex> = LazyLock::new(|| {
    let nospace = format!("[^{JS_SPACE_CLASS}]");
    Regex::new(&format!(
        r"(?i)(?-u:\b)(?:[a-z][a-z0-9+.-]*://|www\.){nospace}*|(?-u:\b)[a-z0-9-]+(?:\.[a-z0-9-]+)*\.(?:com|net|org|tv|gg|io|ly|me|co|xyz|ru|cn|to|app|dev|uk|au|de)(?-u:\b){nospace}*"
    ))
    .unwrap()
});
static MENTIONS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@[A-Za-z0-9_]+").unwrap());
static NOT_PLAIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[^\p{L}\p{N} .,!?'’":;()\-&+%#$*/~]"#).unwrap());
static NAME_NOT_PLAIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{M}\p{N}_ .'\-]").unwrap());
static HAS_LETTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]").unwrap());
static HIDDEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\u{9f}\u{200b}-\u{200f}\u{202a}-\u{202e}\u{2060}-\u{2064}\u{2066}-\u{206f}\u{feff}]").unwrap());
static ODD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\x00-\x1f\x7f-\u{9f}\u{200b}-\u{200f}\u{2028}-\u{202e}\u{2066}-\u{2069}]").unwrap());

/// Web addresses and @mentions swapped for a space.
pub fn without_links_and_mentions(text: &str) -> String {
    let a = LINKS.replace_all(text, " ");
    MENTIONS.replace_all(&a, " ").into_owned()
}

/// Any one character repeated more than `keep` times in a row is cut back to `keep` (`/(.)\1{keep,}/gsu` to `$1` * keep).
fn cut_runs(s: &str, keep: usize) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last: Option<char> = None;
    let mut n = 0;
    for c in s.chars() {
        if Some(c) == last {
            n += 1;
        } else {
            last = Some(c);
            n = 1;
        }
        if n <= keep {
            out.push(c);
        }
    }
    out
}

fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for c in s.chars() {
        if c == ' ' {
            if prev_space {
                continue;
            }
            prev_space = true;
        } else {
            prev_space = false;
        }
        out.push(c);
    }
    out
}

/// What a chat sender's `text` is: a string, or an object's `text` field.
fn text_of(raw: &Value) -> Option<&str> {
    match raw {
        Value::String(s) => Some(s),
        Value::Object(o) => o.get("text").and_then(Value::as_str),
        _ => None,
    }
}

/// Plain words cut to `max` characters (by whole code points), or None when nothing worth keeping is left.
pub fn clean_chat_text(raw: &Value, max: usize) -> Option<String> {
    let v = text_of(raw)?;
    let nfc: String = slice_utf16(v, LOOKED_AT).nfc().collect();
    let s = LINKS.replace_all(&nfc, " ");
    let s = MENTIONS.replace_all(&s, " ");
    let s = squeeze_space(&s);
    let s = NOT_PLAIN.replace_all(&s, "");
    let s = cut_runs(&s, 3);
    let s = collapse_spaces(&s);
    let s = take_chars(js_trim(&s), max);
    let text = js_trim(&s).to_string();
    HAS_LETTER.is_match(&text).then_some(text)
}

/// `clean_chat_text` for a plain string.
pub fn clean_chat_str(raw: &str, max: usize) -> Option<String> {
    clean_chat_text(&Value::String(raw.to_string()), max)
}

fn is_mark(c: char) -> bool {
    // \p{M}: the same table the regex crate uses.
    static M: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{M}$").unwrap());
    let mut b = [0u8; 4];
    M.is_match(c.encode_utf8(&mut b))
}

/// More than two marks in a row on one letter is stacked noise: only two stay.
fn cut_mark_stack(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = 0;
    for c in s.chars() {
        if is_mark(c) {
            run += 1;
            if run > 2 {
                continue;
            }
        } else {
            run = 0;
        }
        out.push(c);
    }
    out
}

/// One viewer's display name made safe to show, or None when nothing worth saying is left.
pub fn clean_display_name(raw: &Value, max: usize) -> Option<String> {
    let Value::String(raw) = raw else { return None };
    let nfc: String = slice_utf16(raw, LOOKED_AT).nfc().collect();
    let s = without_links_and_mentions(&nfc);
    let s = NAME_NOT_PLAIN.replace_all(&s, "");
    let s = cut_mark_stack(&s);
    let s = cut_runs(&s, 3);
    let s = collapse_spaces(&s);
    let s = s.trim_matches(|c| matches!(c, ' ' | '.' | '_' | '\'' | '-')).to_string();
    let s = take_chars(&s, max);
    let text = js_trim(&s).to_string();
    HAS_LETTER.is_match(&text).then_some(text)
}

/// A reviewer's note or answer: cut to `max` code points, hidden characters gone, long runs shortened. None when empty.
pub fn clean_review_text(raw: &Value, max: usize) -> Option<String> {
    let Value::String(raw) = raw else { return None };
    let s = slice_utf16(raw, max * 4).nfc().collect::<String>();
    let s = HIDDEN.replace_all(&s, "");
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    let s = cut_runs(&s, 20);
    // Four or more new lines in a row become three.
    let s = cut_newlines(&s);
    let s = take_chars(js_trim(&s), max);
    let s = js_trim(&s).to_string();
    (!s.is_empty()).then_some(s)
}

fn cut_newlines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut n = 0;
    for c in s.chars() {
        if c == '\n' {
            n += 1;
            if n > 3 {
                continue;
            }
            // `\n{4,}` became two in the original, so three or fewer stay as they are and more than three go to two.
        } else {
            n = 0;
        }
        out.push(c);
    }
    out
}

/// The name a reviewer joins with: one short plain line.
pub fn clean_reviewer_name(raw: &Value, fallback: &str) -> String {
    match raw {
        Value::String(s) => clean_chat_str(&without_links_and_mentions(s), 24).unwrap_or_else(|| fallback.to_string()),
        _ => fallback.to_string(),
    }
}

/// The streamer's own words, tidied: one line, odd characters to spaces, cut to `max` code points (`tidy` in `votes/tally.ts`).
pub fn tidy(raw: &Value, max: usize) -> String {
    let Value::String(s) = raw else { return String::new() };
    tidy_str(s, max)
}

pub fn tidy_str(s: &str, max: usize) -> String {
    let odd = ODD.replace_all(s, " ");
    let sq = squeeze_space(&odd);
    let t = take_chars(js_trim(&sq), max);
    js_trim(&t).to_string()
}

/// True when the text has one of the odd characters `tidy` swaps out.
pub fn has_odd(s: &str) -> bool {
    ODD.is_match(s)
}
