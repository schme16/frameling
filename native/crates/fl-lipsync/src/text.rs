//! What was typed, as mouths (`src/lipsync/text.ts`). A rough English spelling-to-sound guide (no dictionary): enough to know how many
//! vowel and lip sounds to expect and in what order, so they can be lined up with the recording.

use crate::chart::Mouth;
use Mouth::*;

/// One expected sound: a mouth, and `word` is true for the first sound of each word (a short pause may come before it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Expected {
    pub mouth: Mouth,
    pub word: bool,
}

const VOWELS: &str = "aeiouy";
fn is_v(ch: Option<char>) -> bool {
    ch.is_some_and(|c| VOWELS.contains(c))
}

// Spelling patterns, longest first. A trailing '$' means the end of the word. Each gives mouths in order.
const PATTERNS: &[(&str, &[Mouth])] = &[
    ("tion", &[Etc, A]),
    ("sion", &[Etc, A]),
    ("ough", &[O]),
    ("augh", &[A]),
    ("eigh", &[E]),
    ("igh", &[A]),
    ("ear", &[E, A]),
    ("eer", &[E]),
    ("ire", &[A]),
    ("ure", &[U]),
    ("oor", &[O]),
    ("our", &[O]),
    ("ph", &[Fv]),
    ("gh", &[]),
    ("th", &[L]),
    ("sh", &[Etc]),
    ("ch", &[Etc]),
    ("ck", &[Etc]),
    ("ng", &[Etc]),
    ("wh", &[Wq]),
    ("qu", &[Wq]),
    ("kn", &[Etc]),
    ("wr", &[Etc]),
    ("mb$", &[Mbp]),
    ("ee", &[E]),
    ("ea", &[E]),
    ("oo", &[U]),
    ("ou", &[O]),
    ("ow", &[O]),
    ("oa", &[O]),
    ("oi", &[O]),
    ("oy", &[O]),
    ("ai", &[E]),
    ("ay", &[E]),
    ("ie", &[E]),
    ("ei", &[E]),
    ("ey", &[E]),
    ("au", &[O]),
    ("aw", &[O]),
    ("ew", &[U]),
    ("ue", &[U]),
    ("ui", &[U]),
    ("ar", &[A]),
    ("or", &[O]),
    ("er", &[A]),
    ("ir", &[A]),
    ("ur", &[A]),
];

fn consonant(ch: char) -> Mouth {
    match ch {
        'b' | 'm' | 'p' => Mbp,
        'f' | 'v' => Fv,
        'l' => L,
        'w' => Wq,
        _ => Etc,
    }
}

fn single_vowel(ch: char) -> Mouth {
    match ch {
        'a' => A,
        'e' => E,
        'i' => E,
        'o' => O,
        'u' => A,
        'y' => E,
        _ => A,
    }
}

/// A vowel followed by one consonant and a silent "e" says its letter name.
fn long_vowel(ch: char) -> Option<Mouth> {
    match ch {
        'a' => Some(E),
        'e' => Some(E),
        'i' => Some(A),
        'o' => Some(O),
        'u' => Some(U),
        _ => None,
    }
}

/// The mouths for one lower-case word of letters.
pub fn word_mouths(word: &str) -> Vec<Mouth> {
    let w: Vec<char> = word.to_lowercase().chars().filter(|c| c.is_ascii_lowercase()).collect();
    let mut out: Vec<Mouth> = Vec::new();
    let mut i = 0;
    while i < w.len() {
        let rest: String = w[i..].iter().collect();
        let mut done = false;
        for (pat, mouths) in PATTERNS {
            let end = pat.ends_with('$');
            let p = if end { &pat[..pat.len() - 1] } else { pat };
            if rest.starts_with(p) && (!end || rest.len() == p.len()) {
                out.extend_from_slice(mouths);
                i += p.len();
                done = true;
                break;
            }
        }
        if done {
            continue;
        }
        let ch = w[i];
        if is_v(Some(ch)) && !(ch == 'y' && i == 0) {
            // Silent final e (unless it is the only vowel, as in "the").
            if ch == 'e' && i == w.len() - 1 && i > 0 && w[..i].iter().any(|c| is_v(Some(*c))) {
                i += 1;
                continue;
            }
            // Vowel, one consonant, silent e at the end: the long vowel.
            match long_vowel(ch) {
                Some(l) if i + 2 == w.len() - 1 && !is_v(w.get(i + 1).copied()) && w.get(i + 2) == Some(&'e') => out.push(l),
                _ => out.push(single_vowel(ch)),
            }
        } else if ch == 'y' {
            out.push(Etc);
        } else {
            out.push(consonant(ch));
        }
        i += 1;
    }
    // Doubled letters make one sound.
    let src = out.clone();
    src.iter().enumerate().filter(|(k, m)| !(*k > 0 && **m == src[k - 1] && !matches!(m, A | E | O | U))).map(|(_, m)| *m).collect()
}

/// The mouths for a typed line, with the start of each word marked. Numbers and symbols are skipped.
pub fn line_mouths(text: &str) -> Vec<Expected> {
    let mut out = Vec::new();
    for w in text.split(|c: char| !(c.is_ascii_alphabetic() || c == '\'')) {
        let m = word_mouths(&w.replace('\'', ""));
        for (k, mouth) in m.into_iter().enumerate() {
            out.push(Expected { mouth, word: k == 0 });
        }
    }
    out
}
