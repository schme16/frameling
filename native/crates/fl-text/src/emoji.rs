//! Which letters are emoji: the ones a browser draws from the colour emoji font whatever the text's own font has for them (a smiling
//! face is in many text fonts as a plain outline, but a person who typed one wants the yellow one).

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// The emoji fonts to try first for these letters: Linux, macOS and Windows.
pub const EMOJI_FAMILIES: &str = "Noto Color Emoji, Apple Color Emoji, Segoe UI Emoji";

/// Characters drawn as emoji without being asked (`Emoji_Presentation`). The ones outside the big blocks are listed.
fn emoji_by_default(c: char) -> bool {
    let u = c as u32;
    matches!(u,
        0x1F300..=0x1F64F | 0x1F680..=0x1F6FF | 0x1F900..=0x1F9FF | 0x1FA70..=0x1FAFF | 0x1F1E6..=0x1F1FF
        | 0x231A | 0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD | 0x25FE | 0x2614 | 0x2615 | 0x2648..=0x2653 | 0x267F | 0x2693
        | 0x26A1 | 0x26AA | 0x26AB | 0x26BD | 0x26BE | 0x26C4 | 0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2 | 0x26F3 | 0x26F5 | 0x26FA
        | 0x26FD | 0x2705 | 0x270A | 0x270B | 0x2728 | 0x274C | 0x274E | 0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797 | 0x27B0 | 0x27BF
        | 0x2B1B | 0x2B1C | 0x2B50 | 0x2B55 | 0x1F004 | 0x1F0CF | 0x1F18E | 0x1F191..=0x1F19A | 0x1F201 | 0x1F21A | 0x1F22F
        | 0x1F232..=0x1F236 | 0x1F238..=0x1F23A | 0x1F250 | 0x1F251)
}

/// Characters that become an emoji when followed by the emoji selector (U+FE0F): the hearts, the symbols, the keycap bases.
fn can_be_emoji(c: char) -> bool {
    let u = c as u32;
    matches!(u, 0x23..=0x39 | 0xA9 | 0xAE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x21AA | 0x231A..=0x23FA | 0x24C2 | 0x25AA..=0x25FE | 0x2600..=0x27BF | 0x2934 | 0x2935 | 0x2B05..=0x2B55 | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x1F000..=0x1FAFF)
}

/// Whether one letter (a grapheme) is drawn as an emoji.
pub fn is_emoji_cluster(g: &str) -> bool {
    let mut chars = g.chars();
    let Some(first) = chars.next() else { return false };
    if g.contains('\u{FE0E}') {
        return false;
    }
    if g.contains('\u{FE0F}') {
        return g.chars().any(can_be_emoji);
    }
    emoji_by_default(first)
}

/// The byte ranges of a text that are emoji, neighbours joined.
pub fn emoji_ranges(text: &str) -> Vec<Range<usize>> {
    if text.is_ascii() {
        return Vec::new();
    }
    let mut out: Vec<Range<usize>> = Vec::new();
    for (i, g) in text.grapheme_indices(true) {
        if !is_emoji_cluster(g) {
            continue;
        }
        match out.last_mut() {
            Some(r) if r.end == i => r.end = i + g.len(),
            _ => out.push(i..i + g.len()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_emoji() {
        assert!(emoji_ranges("plain text").is_empty());
        assert_eq!(emoji_ranges("Hi \u{1F600}!"), vec![3..7]);
        // A heart is a plain symbol until the emoji selector asks for the red one.
        assert!(emoji_ranges("\u{2764}").is_empty());
        assert_eq!(emoji_ranges("\u{2764}\u{FE0F}"), vec![0..6]);
        // A flag is two letters of its own that make one; a thumb with a skin tone is one letter.
        assert_eq!(emoji_ranges("\u{1F1E6}\u{1F1FA}"), vec![0..8]);
        assert_eq!(emoji_ranges("\u{1F44D}\u{1F3FD} x"), vec![0..8]);
        assert_eq!(emoji_ranges("\u{2B50} \u{1F431}"), vec![0..3, 4..8]);
        assert!(emoji_ranges("\u{2764}\u{FE0E}").is_empty());
    }
}
