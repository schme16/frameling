//! Finding a row on a Preferences page by the words it carries, so it can be lit for a moment and you learn where it lives
//! (`src/ui/prefsLight.ts`). The page is a list of the words on it, in the order they are drawn; this says which one the
//! words are.

/// `tidy`: lower case, runs of white space as one space, a trailing `...`, an ellipsis or a colon taken off.
pub fn tidy(s: &str) -> String {
    let lower = s.to_lowercase();
    let spaced = lower.split(|c: char| crate::app::prefs::fields::js_space(c)).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let t = spaced.trim_end();
    let t = t.strip_suffix("...").or_else(|| t.strip_suffix('\u{2026}')).or_else(|| t.strip_suffix(':')).unwrap_or(t);
    crate::app::prefs::fields::js_trim(t).to_string()
}

/// Which of the words on a page `text` is: an exact match first, then one that starts with it, then one that holds it
/// (only for something longer than four letters). `said` is each thing on the page that has words, in order. None when it is not there.
pub fn find_on_page(said: &[String], text: &str) -> Option<usize> {
    let want = tidy(text);
    if want.is_empty() {
        return None;
    }
    let all: Vec<(usize, String)> = said.iter().enumerate().map(|(i, s)| (i, tidy(s))).filter(|(_, s)| !s.is_empty()).collect();
    let by = |f: &dyn Fn(&str) -> bool| all.iter().find(|(_, s)| f(s)).map(|(i, _)| *i);
    by(&|s| s == want).or_else(|| by(&|s| s.starts_with(&want))).or_else(|| if crate::app::prefs::fields::len_utf16(&want) > 4 { by(&|s| s.contains(&want)) } else { None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidies_like_the_page() {
        assert_eq!(tidy("  Choose  themes...  "), "choose themes");
        assert_eq!(tidy("Volume:"), "volume");
        assert_eq!(tidy("More\u{2026}"), "more");
    }

    #[test]
    fn exact_then_start_then_inside() {
        let said: Vec<String> = ["Textures", "Look", "Look and feel", "Reduce motion"].iter().map(|s| s.to_string()).collect();
        assert_eq!(find_on_page(&said, "look"), Some(1));
        assert_eq!(find_on_page(&said, "look a"), Some(2));
        assert_eq!(find_on_page(&said, "motion"), Some(3));
        assert_eq!(find_on_page(&said, "mot"), None);
        assert_eq!(find_on_page(&said, ""), None);
    }
}
