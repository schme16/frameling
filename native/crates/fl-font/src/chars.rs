//! Which character an artboard is for, from its name. An artboard called `a` is the letter a; the few characters that can't be a name by
//! themselves (a space is nothing to read) have a word.

/// The characters that go by a word, with the word.
const WORDS: [(char, &str); 3] = [(' ', "space"), ('\u{a0}', "nbsp"), ('\u{ad}', "soft hyphen")];

/// The artboard that is drawn for a character the font doesn't have.
pub const MISSING: &str = ".notdef";

/// What the artboard for a character is called.
pub fn name_of(c: char) -> String {
    match WORDS.iter().find(|(w, _)| *w == c) {
        Some((_, word)) => word.to_string(),
        None if c.is_control() || c.is_whitespace() => format!("U+{:04X}", c as u32),
        None => c.to_string(),
    }
}

/// The character an artboard's name stands for: the character itself, its word (`space`), or its code (`U+00E9`). None for any other name.
pub fn char_of(name: &str) -> Option<char> {
    let name = name.trim();
    let mut it = name.chars();
    if let (Some(c), None) = (it.next(), it.next()) {
        return Some(c);
    }
    if let Some((c, _)) = WORDS.iter().find(|(_, w)| w.eq_ignore_ascii_case(name)) {
        return Some(*c);
    }
    let hex = name.strip_prefix("U+").or_else(|| name.strip_prefix("u+"))?;
    if !(2..=6).contains(&hex.len()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).filter(|c| !c.is_control())
}

/// The characters a new font starts with: everything on a plain keyboard, from the space to the tilde (printable ASCII, 95 of them).
pub fn ascii() -> Vec<char> {
    (' '..='~').collect()
}

/// More characters to add in one go: an id, what it is called, and the characters.
pub const MORE: [(&str, &str, &str); 3] = [
    ("accents", "Accented letters", "ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõöøùúûüýþÿŒœŠšŸŽž"),
    ("punctuation", "Curly quotes, dashes and dots", "‘’“”‚„«»‹›–—…•·¡¿"),
    ("signs", "Money, maths and signs", "€£¥¢©®™°±×÷¼½¾§¶†‡←↑→↓"),
];

/// A name the font file can carry for a glyph (letters and digits only, as the format asks).
pub fn glyph_name(c: char) -> String {
    const NAMED: [&str; 33] = ["space", "exclam", "quotedbl", "numbersign", "dollar", "percent", "ampersand", "quotesingle", "parenleft", "parenright", "asterisk", "plus", "comma", "hyphen", "period", "slash", "colon", "semicolon", "less", "equal", "greater", "question", "at", "bracketleft", "backslash", "bracketright", "asciicircum", "underscore", "grave", "braceleft", "bar", "braceright", "asciitilde"];
    const DIGITS: [&str; 10] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];
    match c {
        'a'..='z' | 'A'..='Z' => c.to_string(),
        '0'..='9' => DIGITS[c as usize - '0' as usize].to_string(),
        ' '..='~' => {
            let at = (' '..=c).filter(|x| !x.is_ascii_alphanumeric()).count() - 1;
            NAMED[at].to_string()
        }
        c if (c as u32) <= 0xFFFF => format!("uni{:04X}", c as u32),
        c => format!("u{:X}", c as u32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_goes_to_its_character_and_back() {
        for c in ascii().into_iter().chain(MORE.iter().flat_map(|m| m.2.chars())) {
            assert_eq!(char_of(&name_of(c)), Some(c), "{c:?}");
        }
        assert_eq!(ascii().len(), 95);
        assert_eq!((name_of('a').as_str(), name_of(' ').as_str()), ("a", "space"));
        assert_eq!(char_of("U+00E9"), Some('é'));
        for not in ["Artboard 1", "", "fi", "U+", "U+D800", "U+0007", "notes"] {
            assert_eq!(char_of(not), None, "{not:?}");
        }
    }

    #[test]
    fn glyph_names_are_the_usual_ones() {
        assert_eq!([' ', '!', '@', '[', '`', '~', '7', 'Q', 'é'].map(glyph_name), ["space", "exclam", "at", "bracketleft", "grave", "asciitilde", "seven", "Q", "uni00E9"].map(String::from));
    }

    #[test]
    fn no_character_is_in_two_lists() {
        let mut all: Vec<char> = ascii().into_iter().chain(MORE.iter().flat_map(|m| m.2.chars())).collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), n);
    }
}
