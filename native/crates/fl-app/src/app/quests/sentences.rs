//! A step's words, one full sentence to a line: the guide card puts a line break where a sentence ends and another begins, so a long
//! step reads as short lines rather than one block.

/// Short words whose full stop is not the end of a sentence.
const ABBREVIATIONS: &[&str] = &["e.g", "i.e", "etc", "vs", "mr", "mrs", "ms", "dr", "st", "no", "approx"];

/// `text` with a line break wherever a sentence ends (a full stop, question mark or exclamation mark, then a space, then a capital letter,
/// a digit or an opening quote). A full stop after a short word like "e.g." or inside a number does not count.
pub fn break_sentences(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        out.push(c);
        if matches!(c, '.' | '!' | '?') {
            // Keep a run of marks together ("?!", "...") and any closing bracket or quote that follows.
            let mut j = i + 1;
            while j < chars.len() && matches!(chars[j], '.' | '!' | '?' | ')' | '"' | '\'' | '\u{201d}' | '\u{2019}') {
                out.push(chars[j]);
                j += 1;
            }
            let starts_new = chars.get(j) == Some(&' ') && chars.get(j + 1).is_some_and(|n| n.is_uppercase() || n.is_ascii_digit() || matches!(n, '"' | '(' | '\u{201c}'));
            if starts_new && !(c == '.' && j == i + 1 && ends_in_abbreviation(&chars[..i])) {
                out.push('\n');
                i = j + 1;
                continue;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

/// Whether the word just before a full stop is a short word that does not end a sentence.
fn ends_in_abbreviation(before: &[char]) -> bool {
    let start = before.iter().rposition(|c| c.is_whitespace() || matches!(c, '(' | '"')).map_or(0, |p| p + 1);
    let word: String = before[start..].iter().collect::<String>().to_lowercase();
    ABBREVIATIONS.contains(&word.as_str())
}

#[cfg(test)]
mod tests {
    use super::break_sentences;

    #[test]
    fn a_new_sentence_goes_on_its_own_line() {
        assert_eq!(break_sentences("The Tool options panel is on the right. Close gaps has None, Small, Medium and Large."), "The Tool options panel is on the right.\nClose gaps has None, Small, Medium and Large.");
        assert_eq!(break_sentences("Great! Now press Play? Yes."), "Great!\nNow press Play?\nYes.");
    }

    #[test]
    fn one_sentence_is_left_alone() {
        assert_eq!(break_sentences("Draw a ball."), "Draw a ball.");
        assert_eq!(break_sentences("Draw a ball. then another"), "Draw a ball. then another");
        assert_eq!(break_sentences(""), "");
    }

    #[test]
    fn numbers_and_short_words_do_not_end_a_sentence() {
        assert_eq!(break_sentences("Set it to 0.5 and go."), "Set it to 0.5 and go.");
        assert_eq!(break_sentences("Try a shape, e.g. A circle."), "Try a shape, e.g. A circle.");
        assert_eq!(break_sentences("Use the 16 by 16 size. 8 is smaller."), "Use the 16 by 16 size.\n8 is smaller.");
    }

    #[test]
    fn a_closing_bracket_or_quote_stays_with_its_sentence() {
        assert_eq!(break_sentences("Fill it with the bucket (G). It pours the fill colour."), "Fill it with the bucket (G).\nIt pours the fill colour.");
        assert_eq!(break_sentences("Click \"Add.\" Then draw."), "Click \"Add.\"\nThen draw.");
        assert_eq!(break_sentences("Wait... Now go."), "Wait...\nNow go.");
    }
}
