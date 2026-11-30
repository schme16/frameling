//! `a.localeCompare(b)` the way Node's ICU gives it for the words Frameling uses: letters ignoring case and accents first,
//! then accents, then case (lower case first). Spaces and punctuation are not skipped: they come before digits, and digits
//! before letters, in the order CLDR's root collation lists them. Only the sign of the answer is meant to match.

use std::cmp::Ordering;

/// CLDR root order of the punctuation and symbols a label can hold, after white space and before digits.
const SYMBOLS: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// The letter a Latin accented letter is a form of, with its accent's rank (0 for none).
fn strip(c: char) -> (char, u8) {
    let (base, accent) = match c {
        'à' | 'À' => ('a', 1), 'á' | 'Á' => ('a', 2), 'â' | 'Â' => ('a', 3), 'ã' | 'Ã' => ('a', 4), 'ä' | 'Ä' => ('a', 5), 'å' | 'Å' => ('a', 6),
        'ç' | 'Ç' => ('c', 1),
        'è' | 'È' => ('e', 1), 'é' | 'É' => ('e', 2), 'ê' | 'Ê' => ('e', 3), 'ë' | 'Ë' => ('e', 4),
        'ì' | 'Ì' => ('i', 1), 'í' | 'Í' => ('i', 2), 'î' | 'Î' => ('i', 3), 'ï' | 'Ï' => ('i', 4),
        'ñ' | 'Ñ' => ('n', 1),
        'ò' | 'Ò' => ('o', 1), 'ó' | 'Ó' => ('o', 2), 'ô' | 'Ô' => ('o', 3), 'õ' | 'Õ' => ('o', 4), 'ö' | 'Ö' => ('o', 5),
        'ù' | 'Ù' => ('u', 1), 'ú' | 'Ú' => ('u', 2), 'û' | 'Û' => ('u', 3), 'ü' | 'Ü' => ('u', 4),
        'ý' | 'Ý' => ('y', 2), 'ÿ' => ('y', 4),
        _ => return (c, 0),
    };
    (base, accent)
}

/// The first level: which group a character is in, then where in it.
fn primary(c: char) -> (u8, u32) {
    let (b, _) = strip(c);
    let l = b.to_lowercase().next().unwrap_or(b);
    if c.is_whitespace() {
        (0, c as u32)
    } else if let Some(i) = SYMBOLS.chars().position(|s| s == c) {
        (1, i as u32)
    } else if l.is_ascii_digit() {
        (3, l as u32)
    } else if l.is_alphabetic() {
        (4, l as u32)
    } else {
        // Any other symbol (an ellipsis, an arrow) sits with the symbols, after the ones listed.
        (2, c as u32)
    }
}

pub fn locale_compare(a: &str, b: &str) -> Ordering {
    let (ac, bc): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let first = ac.iter().map(|c| primary(*c)).cmp(bc.iter().map(|c| primary(*c)));
    if first != Ordering::Equal {
        return first;
    }
    let second = ac.iter().map(|c| strip(*c).1).cmp(bc.iter().map(|c| strip(*c).1));
    if second != Ordering::Equal {
        return second;
    }
    // Case: the first difference decides and a lower case letter comes first.
    for (x, y) in ac.iter().zip(bc.iter()) {
        if x != y {
            let (xl, yl) = (x.is_lowercase(), y.is_lowercase());
            if xl != yl {
                return if xl { Ordering::Less } else { Ordering::Greater };
            }
        }
    }
    Ordering::Equal
}
