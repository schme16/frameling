//! Fuzzy word matching shared by the command palette and help search (`src/ui/match.ts`). Forgiving on purpose: typos,
//! missing letters and half-remembered words should still find the thing. Lengths and slices are in UTF-16 units, as
//! JavaScript counts them, so the scores come out the same.

use std::sync::LazyLock;

use regex::Regex;

/// Lower-case words with the punctuation stripped, so "on-ion" style splits don't matter.
pub fn words_of(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in lower.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || ('\u{c0}'..='\u{24f}').contains(&c) {
            cur.push(c);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn u16s(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// JavaScript's `.length`.
pub fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Edit distance where a swap of two letters counts as one edit. Gives up early past `max`.
pub fn edit_distance(a: &str, b: &str, max: usize) -> usize {
    edit_distance_units(&u16s(a), &u16s(b), max)
}

fn edit_distance_units(a: &[u16], b: &[u16], max: usize) -> usize {
    if a == b {
        return 0;
    }
    if a.len().abs_diff(b.len()) > max {
        return max + 1;
    }
    let (n, m) = (a.len(), b.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 1..=m {
        d[0][j] = j;
    }
    for i in 1..=n {
        let mut row_min = usize::MAX;
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
            row_min = row_min.min(v);
        }
        if row_min > max {
            return max + 1;
        }
    }
    d[n][m]
}

/// How many typos a word of this length may have. Short words get none, they'd match everything.
pub fn typo_budget(len: usize) -> usize {
    if len <= 3 {
        0
    } else if len <= 5 {
        1
    } else {
        2
    }
}

/// The letters of `needle` appear in order in `hay` ("onsk" in "onion skin").
pub fn in_order(needle: &str, hay: &str) -> bool {
    let n: Vec<char> = needle.chars().collect();
    if n.is_empty() {
        return true;
    }
    let mut i = 0;
    for ch in hay.chars() {
        if ch == n[i] {
            i += 1;
            if i == n.len() {
                return true;
            }
        }
    }
    false
}

/// How well one query word matches a list of words. 0 means no match.
/// Exact word 100, word start 80, inside a word 50, a typo 35, letters in order 15.
pub fn score_word(q: &str, words: &[String]) -> f64 {
    let qlen = js_len(q);
    let qu = u16s(q);
    let mut best = 0.0f64;
    for w in words {
        let mut s = 0.0;
        if w == q {
            s = 100.0;
        } else if w.starts_with(q) {
            s = 80.0;
        } else if qlen >= 2 && w.contains(q) {
            s = 50.0;
        } else if qlen >= 4 {
            let wu = u16s(w);
            let cut = &wu[..wu.len().min(qlen + 1)];
            let budget = typo_budget(qlen);
            if edit_distance_units(&qu, cut, budget) <= budget {
                s = 35.0;
            } else if in_order(q, w) {
                s = 15.0;
            }
        } else if qlen >= 3 && in_order(q, w) {
            s = 15.0;
        }
        if s > best {
            best = s;
        }
        if best == 100.0 {
            break;
        }
    }
    best
}

static RE_OUR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.{2,}?)our(s|ed|ing|ful|ite|ites|less)?$").unwrap());
static RE_ISE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.{2,}?)is(e|es|ed|er|ers|ing|ation|ations)$").unwrap());
static RE_YSE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.{2,}?)ys(e|es|ed|ing)$").unwrap());
static RE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(cent|met|fib|lit|theat)re(s?)$").unwrap());
static RE_COSY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.*)(cosy|cosier)$").unwrap());
static RE_CATALOGUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^catalogue(s?)$").unwrap());
static RE_PROGRAMME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^programme(s?)$").unwrap());

/// One spelling for a word, so British and American, and one or many, find each other: colour and color, stabiliser
/// and stabilizer, shortcuts and shortcut. Meant for both the text and the query, so it only has to agree with itself.
pub fn same_spelling(word: &str) -> String {
    let mut w = word.to_lowercase();
    if w == "grey" || w == "greys" {
        w = w.replacen("grey", "gray", 1);
    }
    w = RE_OUR.replace(&w, "${1}or${2}").into_owned();
    w = RE_ISE.replace(&w, "${1}iz${2}").into_owned();
    w = RE_YSE.replace(&w, "${1}yz${2}").into_owned();
    w = RE_RE.replace(&w, "${1}er${2}").into_owned();
    w = RE_COSY.replace(&w, "${1}cozy").into_owned();
    w = RE_CATALOGUE.replace(&w, "catalog${1}").into_owned();
    w = RE_PROGRAMME.replace(&w, "program${1}").into_owned();
    if js_len(&w) > 3 {
        let b: Vec<char> = w.chars().collect();
        let n = b.len();
        if n >= 2 && b[n - 1] == 's' && b[n - 2] != 's' && b[n - 2] != 'u' {
            w.pop();
        }
    }
    w
}

/// The words of a text with every word in one spelling.
pub fn same_words(text: &str) -> Vec<String> {
    words_of(text).iter().map(|w| same_spelling(w)).collect()
}
