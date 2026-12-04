//! Typed words, read with the pronunciation list (`src/lipsync/words.ts`, `dict.ts`): numbers are read out, contractions and common
//! endings are handled, and any word the list does not have falls back to the spelling guide in `text.rs`.

use crate::chart::Mouth;
use crate::text::{word_mouths, Expected};
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The pronunciation list: lower-case word to its mouths, one letter each (A E O U, M for M B P, F for F V, L, W for W Q, X for etc).
/// It holds only the words the spelling guide gets wrong.
pub type Dictionary = HashMap<String, String>;

static DICT_DATA: &str = include_str!("../data/dict.txt");

/// The list, read once.
pub fn dictionary() -> &'static Dictionary {
    static D: OnceLock<Dictionary> = OnceLock::new();
    D.get_or_init(|| parse_dictionary(DICT_DATA))
}

fn code_mouth(c: char) -> Mouth {
    match c {
        'A' => Mouth::A,
        'E' => Mouth::E,
        'O' => Mouth::O,
        'U' => Mouth::U,
        'M' => Mouth::Mbp,
        'F' => Mouth::Fv,
        'L' => Mouth::L,
        'W' => Mouth::Wq,
        _ => Mouth::Etc,
    }
}

fn mouth_code(m: Mouth) -> char {
    match m {
        Mouth::A => 'A',
        Mouth::E => 'E',
        Mouth::O => 'O',
        Mouth::U => 'U',
        Mouth::Mbp => 'M',
        Mouth::Fv => 'F',
        Mouth::L => 'L',
        Mouth::Wq => 'W',
        _ => 'X',
    }
}

const VOWEL_CODES: &str = "AEOU";

/// Reads packed data: for each word, a digit (how many letters it shares with the word before it), the rest of its letters in lower
/// case, then its mouths in capitals. Words are in alphabetical order.
pub fn parse_dictionary(data: &str) -> Dictionary {
    let mut dict = Dictionary::new();
    let b = data.as_bytes();
    let mut i = 0;
    let mut prev = String::new();
    while i < b.len() {
        // (\d)([a-z]*)([A-Z]+), skipping anything else the way matchAll does.
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let share = (b[i] - b'0') as usize;
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_lowercase() {
            j += 1;
        }
        let mut k = j;
        while k < b.len() && b[k].is_ascii_uppercase() {
            k += 1;
        }
        if k == j {
            i += 1;
            continue;
        }
        let mut word: String = prev.chars().take(share).collect();
        word.push_str(&data[i + 1..j]);
        dict.insert(word.clone(), data[j..k].to_string());
        prev = word;
        i = k;
    }
    dict
}

/// Adjacent matching consonants are one sound ("ts" in "cats" is one hiss).
fn squash(codes: &str) -> String {
    let mut out = String::new();
    for c in codes.chars() {
        if !(out.ends_with(c) && !VOWEL_CODES.contains(c)) {
            out.push(c);
        }
    }
    out
}

fn ends_in_vowel(codes: &str) -> bool {
    codes.chars().last().is_some_and(|c| VOWEL_CODES.contains(c))
}

fn contraction(plain: &str) -> Option<&'static str> {
    Some(match plain {
        "dont" => "XOX",
        "wont" => "WOX",
        "cant" => "XAX",
        "aint" => "EX",
        "shant" => "XAX",
        "lets" => "LEX",
        "im" => "AM",
        "ive" => "AF",
        "ill" => "AL",
        "id" => "AX",
        "youre" => "XUX",
        "theyre" => "LEX",
        _ => return None,
    })
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).expect("a fixed pattern"))
}

fn ending_add(end: &str, stem: &str) -> &'static str {
    static HISS: OnceLock<Regex> = OnceLock::new();
    static TD: OnceLock<Regex> = OnceLock::new();
    match end {
        "ies" => "X",
        "es" => {
            if re(&HISS, r"(s|x|z|ch|sh)$").is_match(stem) { "EX" } else { "X" }
        }
        "s" => "X",
        "ed" => {
            if re(&TD, r"[td]$").is_match(stem) { "EX" } else { "X" }
        }
        "ing" => "EX",
        "ly" => "LE",
        "er" => "A",
        "est" => "EX",
        _ => "XEX",
    }
}

const ENDINGS: [&str; 9] = ["ies", "es", "s", "ed", "ing", "ly", "er", "est", "ness"];

/// A word built from a shorter word in the list plus a common ending, or None.
fn with_ending(word: &str, dict: &Dictionary) -> Option<String> {
    for end in ENDINGS {
        if word.len() < end.len() + 2 || !word.ends_with(end) {
            continue;
        }
        let base = &word[..word.len() - end.len()];
        let mut stems: Vec<String> = if end == "ies" { vec![format!("{base}y")] } else { vec![base.to_string(), format!("{base}e")] };
        // A doubled last letter ("running") is one sound.
        let bb = base.as_bytes();
        if base.len() > 2 && bb[bb.len() - 1] == bb[bb.len() - 2] {
            stems.push(base[..base.len() - 1].to_string());
        }
        for stem in stems {
            if let Some(codes) = dict.get(&stem) {
                return Some(squash(&format!("{codes}{}", ending_add(end, &stem))));
            }
        }
    }
    None
}

/// The mouths for one word (letters and apostrophes): the pronunciation list, an ending on a listed word, a contraction, else the
/// spelling guide.
pub fn word_pronunciation(word: &str, dict: Option<&Dictionary>) -> Vec<Mouth> {
    let w = word.to_lowercase().replace('\u{2019}', "'");
    match dict {
        None => word_mouths(&w),
        Some(d) => pronounce_codes(&w, d).chars().map(code_mouth).collect(),
    }
}

/// The mouth letters for a word; see `Dictionary`.
pub fn pronounce_codes(word: &str, dict: &Dictionary) -> String {
    static SUFFIX: OnceLock<Regex> = OnceLock::new();
    if word.contains('\'') {
        let plain = word.replace('\'', "");
        if let Some(c) = contraction(&plain) {
            return c.to_string();
        }
        if let Some(m) = re(&SUFFIX, r"^(.+?)(n't|'s|'d|'ll|'ve|'re|'m)$").captures(word) {
            let base = pronounce_codes(&m[1].replace('\'', ""), dict);
            let bv = if ends_in_vowel(&base) { "" } else { "A" };
            return match &m[2] {
                "n't" => squash(&format!("{base}{bv}X")),
                "'s" | "'d" => squash(&format!("{base}X")),
                "'m" => squash(&format!("{base}M")),
                "'ve" => squash(&format!("{base}{bv}F")),
                "'ll" => squash(&format!("{base}{bv}L")),
                _ => squash(&format!("{base}A")),
            };
        }
        return pronounce_codes(&plain, dict);
    }
    if let Some(hit) = dict.get(word) {
        return hit.clone();
    }
    if let Some(hit) = with_ending(word, dict) {
        return hit;
    }
    squash(&word_mouths(word).into_iter().map(mouth_code).collect::<String>())
}

const ONES: [&str; 20] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];

fn below_1000(n: u64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if n >= 100 {
        out.push(ONES[(n / 100) as usize].to_string());
        out.push("hundred".to_string());
    }
    let r = n % 100;
    if r >= 20 {
        out.push(TENS[(r / 10) as usize].to_string());
        if r % 10 != 0 {
            out.push(ONES[(r % 10) as usize].to_string());
        }
    } else if r != 0 || out.is_empty() {
        out.push(ONES[r as usize].to_string());
    }
    out
}

fn digit_words(digits: &str) -> Vec<String> {
    digits.chars().map(|d| ONES[d.to_digit(10).unwrap_or(0) as usize].to_string()).collect()
}

/// A whole number as spoken words ("1999" is "nineteen ninety nine", like a year; other numbers are counted out).
pub fn number_words(digits: &str) -> Vec<String> {
    if digits.len() > 12 || !digits.chars().all(|c| c.is_ascii_digit()) || digits.is_empty() {
        return digit_words(digits);
    }
    let n: u64 = digits.parse().unwrap_or(0);
    if digits.len() > 1 && digits.starts_with('0') {
        return digit_words(digits);
    }
    if digits.len() == 4 && ((1100..=1999).contains(&n) || (2010..=2099).contains(&n)) && n % 100 != 0 {
        let mut out = below_1000(n / 100);
        if n % 100 < 10 {
            out.push("oh".to_string());
        }
        out.extend(below_1000(n % 100));
        return out;
    }
    let mut out: Vec<String> = Vec::new();
    let mut rest = n;
    for (size, name) in [(1_000_000_000u64, "billion"), (1_000_000, "million"), (1_000, "thousand")] {
        if rest >= size {
            out.extend(below_1000(rest / size));
            out.push(name.to_string());
            rest %= size;
        }
    }
    if rest != 0 || out.is_empty() {
        out.extend(below_1000(rest));
    }
    out
}

fn ordinal_end(w: &str) -> Option<&'static str> {
    Some(match w {
        "one" => "first",
        "two" => "second",
        "three" => "third",
        "five" => "fifth",
        "eight" => "eighth",
        "nine" => "ninth",
        "twelve" => "twelfth",
        _ => return None,
    })
}

/// "3rd" as words: the number, with its last word turned into the ordinal ("third", "twenty fifth").
fn ordinal_words(digits: &str) -> Vec<String> {
    let mut w = number_words(digits);
    if let Some(last) = w.last().cloned() {
        let end = match ordinal_end(&last) {
            Some(o) => o.to_string(),
            None if last.ends_with('y') => format!("{}ieth", &last[..last.len() - 1]),
            None => format!("{last}th"),
        };
        *w.last_mut().unwrap() = end;
    }
    w
}

/// What a typed token (a word, or a number such as "42", "3.5", "1,000" or "2nd") says, as lower-case words.
pub fn spoken_words(token: &str) -> Vec<String> {
    static ORD: OnceLock<Regex> = OnceLock::new();
    if token.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return vec![token.to_lowercase()];
    }
    if let Some(m) = re(&ORD, r"(?i)^([\d,]+)(?:st|nd|rd|th)$").captures(token) {
        return ordinal_words(&m[1].replace(',', ""));
    }
    let cleaned = token.replace(',', "");
    let mut parts = cleaned.splitn(2, '.');
    let whole = parts.next().unwrap_or("");
    let frac = parts.next().filter(|f| !f.is_empty());
    let mut out = number_words(whole);
    if let Some(f) = frac {
        out.push("point".to_string());
        out.extend(f.chars().map(|d| ONES[d.to_digit(10).unwrap_or(0) as usize].to_string()));
    }
    out
}

/// The mouths for a typed line, with the start of each word marked. Numbers are read out; other symbols are skipped.
pub fn line_expected(text: &str, dict: &Dictionary) -> Vec<Expected> {
    static TOKEN: OnceLock<Regex> = OnceLock::new();
    let mut out = Vec::new();
    let pat = re(&TOKEN, r"(?i)[A-Za-z]+(?:['\u{2019}][A-Za-z]+)*|\d[\d,]*(?:\.\d+)?(?:st|nd|rd|th)?");
    for t in pat.find_iter(text) {
        for w in spoken_words(t.as_str()) {
            for (k, mouth) in word_pronunciation(&w, Some(dict)).into_iter().enumerate() {
                out.push(Expected { mouth, word: k == 0 });
            }
        }
    }
    out
}

/// The mouths a typed line says, read with the built-in pronunciation list.
pub fn expected_from_text(text: &str) -> Vec<Expected> {
    line_expected(text, dictionary())
}
