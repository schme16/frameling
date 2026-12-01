//! The share code: four words, like `river-lantern-copper-owl`, split in two (`src/share/code.ts`).
//!
//! The FIRST TWO words say where to meet. They become the meeting place, which anything that carries the announcement can see, so they
//! may leak and are trusted with nothing. The LAST TWO are the secret: they never touch the network, they go into the password
//! handshake (`spake2.rs`) and nothing else, and the sender retires the code after a few wrong tries.

use std::collections::HashMap;
use std::sync::OnceLock;

/// The words a code is made of, in today's order. Changing this list changes what a code means: add to the end, never reorder.
pub fn words() -> &'static [&'static str] {
    static W: OnceLock<Vec<&'static str>> = OnceLock::new();
    W.get_or_init(|| include_str!("words.txt").split_whitespace().collect())
}

fn index() -> &'static HashMap<&'static str, usize> {
    static I: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    I.get_or_init(|| words().iter().enumerate().map(|(i, w)| (*w, i)).collect())
}

/// Words that say where to meet.
pub const MEET_WORDS: usize = 2;
/// Words that are the secret. More here is the safest dial: each word is about 10.8 bits more to guess.
pub const SECRET_WORDS: usize = 2;
/// How many wrong tries a code survives, on the sending side and on the receiving side.
pub const MAX_WRONG: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareCode {
    /// The words that choose the meeting place.
    pub meet: Vec<String>,
    /// The words that are the secret.
    pub secret: Vec<String>,
}

/// Bits in one word, which is what a guesser has to get past.
pub fn bits_per_word() -> f64 {
    (words().len() as f64).log2()
}

/// About how many bits an attacker faces on the secret part.
pub fn secret_bits() -> f64 {
    bits_per_word() * SECRET_WORDS as f64
}

/// A whole number from 0 up to but not including `limit`, with no lean towards small ones.
fn below(limit: u32, random: &mut dyn FnMut(usize) -> Vec<u8>) -> u32 {
    // Take the biggest block of values that divides evenly, and ask again for anything past it.
    let span: u64 = 1 << 32;
    let top = span - (span % limit as u64);
    loop {
        let b = random(4);
        let v = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as u64;
        if v < top {
            return (v % limit as u64) as u32;
        }
    }
}

fn system_random(n: usize) -> Vec<u8> {
    use p256::elliptic_curve::rand_core::{OsRng, RngCore};
    let mut b = vec![0u8; n];
    OsRng.fill_bytes(&mut b);
    b
}

/// A new code from the system's random numbers. Every word in a code is different: a repeat is weaker, harder to say aloud, and a
/// secret word that also shows in the meeting half is no secret.
pub fn make_code() -> ShareCode {
    make_code_with(&mut system_random)
}

/// `make_code` with the random numbers handed in (tests).
pub fn make_code_with(random: &mut dyn FnMut(usize) -> Vec<u8>) -> ShareCode {
    let w = words();
    let mut used: Vec<usize> = Vec::new();
    let mut all: Vec<String> = Vec::new();
    for _ in 0..MEET_WORDS + SECRET_WORDS {
        let mut i = below(w.len() as u32, random) as usize;
        // Walk forward to the next unused word: this always finishes, even where the numbers coming in repeat themselves.
        while used.contains(&i) {
            i = (i + 1) % w.len();
        }
        used.push(i);
        all.push(w[i].to_string());
    }
    let secret = all.split_off(MEET_WORDS);
    ShareCode { meet: all, secret }
}

/// The code as people say it: `river-lantern-copper-owl`.
pub fn format_code(c: &ShareCode) -> String {
    c.meet.iter().chain(c.secret.iter()).map(String::as_str).collect::<Vec<_>>().join("-")
}

/// The code with the secret part hidden, for a screen that is being shared.
pub fn masked_code(c: &ShareCode) -> String {
    c.meet.iter().cloned().chain(c.secret.iter().map(|_| "\u{2022}\u{2022}\u{2022}\u{2022}".to_string())).collect::<Vec<_>>().join("-")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    Empty,
    Short,
    Long,
    Unknown(String),
}

/// Reads a code somebody typed or pasted. Spaces, commas, dots, dashes and capitals all do; the words must be ours.
pub fn parse_code(text: &str) -> Result<ShareCode, Why> {
    let lower = text.to_lowercase();
    let ws: Vec<&str> = lower.split(|c: char| !c.is_ascii_lowercase()).filter(|s| !s.is_empty()).collect();
    if ws.is_empty() {
        return Err(Why::Empty);
    }
    if ws.len() < MEET_WORDS + SECRET_WORDS {
        return Err(Why::Short);
    }
    if ws.len() > MEET_WORDS + SECRET_WORDS {
        return Err(Why::Long);
    }
    if let Some(odd) = ws.iter().find(|w| !index().contains_key(**w)) {
        return Err(Why::Unknown(odd.to_string()));
    }
    Ok(ShareCode { meet: ws[..MEET_WORDS].iter().map(|s| s.to_string()).collect(), secret: ws[MEET_WORDS..].iter().map(|s| s.to_string()).collect() })
}

/// Whether a word is one of the code words, for a hint while somebody types.
pub fn is_code_word(word: &str) -> bool {
    index().contains_key(word.to_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_as_long_as_today_s_and_each_word_stands_alone() {
        assert_eq!(words().len(), 1836);
        let mut heads: Vec<&str> = words().iter().map(|w| &w[..4.min(w.len())]).collect();
        heads.sort();
        heads.dedup();
        assert_eq!(heads.len(), words().len(), "first four letters keep every word apart");
        assert!(words().iter().all(|w| (3..=7).contains(&w.len()) && w.bytes().all(|b| b.is_ascii_lowercase())));
        assert!(bits_per_word() > 10.5);
        for w in ["kill", "bomb", "death", "gun", "hate", "war", "weapon", "abuse"] {
            assert!(!is_code_word(w));
        }
    }

    #[test]
    fn a_new_code_is_two_and_two_all_different() {
        for _ in 0..200 {
            let c = make_code();
            assert_eq!((c.meet.len(), c.secret.len()), (MEET_WORDS, SECRET_WORDS));
            let all: Vec<_> = c.meet.iter().chain(&c.secret).collect();
            let mut u = all.clone();
            u.sort();
            u.dedup();
            assert_eq!(u.len(), 4);
            assert!(all.iter().all(|w| is_code_word(w)));
        }
        assert!(secret_bits() > 21.0);
        assert!(f64::from(MAX_WRONG) / 2f64.powf(secret_bits()) < 1e-6);
    }

    #[test]
    fn a_fixed_random_source_gives_the_same_code_and_asks_again_past_the_even_block() {
        let mut calls = 0;
        let mut src = |n: usize| {
            calls += 1;
            if calls % 2 == 1 { vec![0xff; n] } else { vec![0; n] }
        };
        let c = make_code_with(&mut src);
        assert_eq!(c.meet[0], words()[0]);
        // The next ones are all zero, so each walks forward to the next unused word.
        assert_eq!(c.meet[1], words()[1]);
    }

    #[test]
    fn reads_the_usual_ways_of_writing_one() {
        let w = ["sing", "wolf", "young", "wood"];
        let dashed = w.join("-");
        for text in [dashed.clone(), w.join(" "), dashed.to_uppercase(), format!("  {}  ", w.join(",  ")), w.join("."), w.join("_"), w.join("\n")] {
            assert_eq!(format_code(&parse_code(&text).unwrap()), dashed, "{text:?}");
        }
        assert_eq!(parse_code(""), Err(Why::Empty));
        assert_eq!(parse_code("sing wolf"), Err(Why::Short));
        assert_eq!(parse_code("sing wolf young wood wink"), Err(Why::Long));
        assert!(matches!(parse_code("river-lantern-copper-owl"), Err(Why::Unknown(_))));
        let c = parse_code(&dashed).unwrap();
        assert_eq!(c.meet, ["sing", "wolf"]);
        assert_eq!(masked_code(&c), "sing-wolf-\u{2022}\u{2022}\u{2022}\u{2022}-\u{2022}\u{2022}\u{2022}\u{2022}");
    }
}
