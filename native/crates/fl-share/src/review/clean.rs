//! What other people's words become before they can be near the screen (`src/audience/cleanText.ts`, the reviewer's half): a reviewer's
//! note or answer keeps links and emoji (it goes to the person who asked them in) and loses only what could hurt: control characters,
//! text-direction and zero-width marks, long runs. A name is one short plain line.
//!
//! The same results as today's, character for character; the corpus in `native/goldens/share/clean.json.gz` holds them to it.

use regex::Regex;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

/// How much of what came in is even looked at. Anything longer is cut first, so rubbish is cheap to throw away.
const LOOKED_AT: usize = 400;

/// JavaScript's idea of white space (`\s`), which is not quite Unicode's.
const JS_SPACE: &str = "\\t\\n\\x0b\\x0c\\r \\u{a0}\\u{1680}\\u{2000}-\\u{200a}\\u{2028}\\u{2029}\\u{202f}\\u{205f}\\u{3000}\\u{feff}";

fn js_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(js_space)
}

fn links() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        let non_space = format!("[^{JS_SPACE}]");
        Regex::new(&format!(
            r"(?:(?-u:\b)(?:[a-zA-Z][a-zA-Z0-9+.\-]*://|[wW][wW][wW]\.){non_space}*|(?-u:\b)[a-zA-Z0-9\-]+(?:\.[a-zA-Z0-9\-]+)*\.(?i-u:com|net|org|tv|gg|io|ly|me|co|xyz|ru|cn|to|app|dev|uk|au|de)(?-u:\b){non_space}*)"
        ))
        .unwrap()
    })
}

fn mentions() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    // `\w` in JavaScript is ASCII only.
    R.get_or_init(|| Regex::new(r"@[A-Za-z0-9_]+").unwrap())
}

/// Web addresses and @mentions swapped for a space.
pub fn without_links_and_mentions(text: &str) -> String {
    let a = links().replace_all(text, " ");
    mentions().replace_all(&a, " ").into_owned()
}

/// JavaScript's `slice(0, n)` for a string, in UTF-16 units (a pair cut in half is dropped).
pub fn slice_units(s: &str, n: usize) -> String {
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

/// Any one character repeated more than `keep` times in a row is cut to `keep`, but only past `from` in a row.
fn shorten_runs(s: &str, from: usize, keep: usize) -> String {
    let mut out = String::with_capacity(s.len());
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let mut j = i;
        while j < cs.len() && cs[j] == cs[i] {
            j += 1;
        }
        let n = j - i;
        let put = if n >= from { keep } else { n };
        for _ in 0..put {
            out.push(cs[i]);
        }
        i = j;
    }
    out
}

fn has_letter_or_digit(s: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[\p{L}\p{N}]").unwrap()).is_match(s)
}

fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = false;
    for c in s.chars() {
        if c == ' ' {
            if last_space {
                continue;
            }
            last_space = true;
        } else {
            last_space = false;
        }
        out.push(c);
    }
    out
}

/// `cleanChatText` for a plain string: plain words cut to `max` characters (by whole code points), or None when nothing worth keeping
/// is left.
pub fn clean_chat_text(raw: &str, max: usize) -> Option<String> {
    static WS: OnceLock<Regex> = OnceLock::new();
    static NOT_PLAIN: OnceLock<Regex> = OnceLock::new();
    let ws = WS.get_or_init(|| Regex::new(&format!("[{JS_SPACE}]+")).unwrap());
    let not_plain = NOT_PLAIN.get_or_init(|| Regex::new(r#"[^\p{L}\p{N} .,!?'’":;()\-&+%#$*/~]"#).unwrap());
    let a: String = slice_units(raw, LOOKED_AT).nfc().collect();
    let a = links().replace_all(&a, " ");
    let a = mentions().replace_all(&a, " ");
    let a = ws.replace_all(&a, " ");
    let a = not_plain.replace_all(&a, "");
    let a = shorten_runs(&a, 4, 3);
    let a = collapse_spaces(&a);
    let a = js_trim(&a);
    let cut: String = a.chars().take(max).collect();
    let text = js_trim(&cut).to_string();
    has_letter_or_digit(&text).then_some(text)
}

fn hidden() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    // Control characters (but not new lines or tabs), zero width and text direction marks, and the byte order mark.
    R.get_or_init(|| Regex::new(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f\u{200b}-\u{200f}\u{202a}-\u{202e}\u{2060}-\u{2064}\u{2066}-\u{206f}\u{feff}]").unwrap())
}

/// A reviewer's note or answer: cut to `max` code points, hidden characters gone, long runs shortened. None when empty.
pub fn clean_review_text(raw: &str, max: usize) -> Option<String> {
    let a: String = slice_units(raw, max * 4).nfc().collect();
    let a = hidden().replace_all(&a, "");
    let a = a.replace("\r\n", "\n").replace('\r', "\n");
    let a = shorten_runs(&a, 20, 20);
    // Four or more new lines in a row become three.
    static NL: OnceLock<Regex> = OnceLock::new();
    let a = NL.get_or_init(|| Regex::new(r"\n{4,}").unwrap()).replace_all(&a, "\n\n\n").into_owned();
    let a = js_trim(&a);
    let cut: String = a.chars().take(max).collect();
    let text = js_trim(&cut).to_string();
    (!text.is_empty()).then_some(text)
}

/// The name a reviewer joins with: one short plain line. Falls back to `fallback` when nothing usable is left.
pub fn clean_reviewer_name(raw: Option<&str>, fallback: &str) -> String {
    raw.and_then(|r| clean_chat_text(&without_links_and_mentions(r), 24)).unwrap_or_else(|| fallback.to_string())
}
