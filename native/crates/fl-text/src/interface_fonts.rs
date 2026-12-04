//! Fonts for the interface's own text (the palette, names, comments, the Words box): a plain system font for each script the
//! shipped Nunito and Inter lack, so Japanese, Chinese, Korean, Arabic, Hebrew, Thai and Devanagari show as letters and not boxes.
//!
//! fontique asks the system (fontconfig, DirectWrite, CoreText) which family it uses for a script, the same question a browser
//! asks. Every answer is checked letter by letter against a sample before it is kept, and the file is mapped, not read, so a
//! 19 MB CJK collection costs nothing until a letter in it is drawn. This runs once, on a thread of its own, after the first frame.

use std::collections::HashMap;

use parley::fontique::{Blob, Collection, CollectionOptions, FallbackKey, GenericFamily, Language, Script};
use skrifa::{FontRef, MetadataProvider};

/// One script the interface can draw: what it is called, the script and language to ask the system for, and letters it must have.
#[derive(Debug, Clone, Copy)]
pub struct Want {
    pub name: &'static str,
    pub script: [u8; 4],
    pub lang: &'static str,
    pub sample: &'static str,
}

/// Every script looked for, in the order a computer in no particular language wants them (the Han shapes of the first one that
/// has them win, so `order_for` moves the reader's own language up).
pub const WANTS: &[Want] = &[
    Want { name: "Japanese", script: *b"Hani", lang: "ja", sample: "日本語のひらがなカタカナ" },
    Want { name: "Chinese", script: *b"Hani", lang: "zh-Hans", sample: "中文简体字" },
    Want { name: "Chinese (traditional)", script: *b"Hani", lang: "zh-Hant", sample: "中文繁體字" },
    Want { name: "Korean", script: *b"Hang", lang: "ko", sample: "한국어를씁니다" },
    Want { name: "Arabic", script: *b"Arab", lang: "ar", sample: "العربية" },
    Want { name: "Hebrew", script: *b"Hebr", lang: "he", sample: "עברית" },
    Want { name: "Thai", script: *b"Thai", lang: "th", sample: "ภาษาไทย" },
    Want { name: "Devanagari", script: *b"Deva", lang: "hi", sample: "हिन्दी" },
    // Colour emoji come from the computer's emoji font (Noto Color Emoji, Segoe UI Emoji, Apple Color Emoji), which has pictures
    // and no plain outlines, so it is found by the generic family and checked by its letter map alone.
    Want { name: "Emoji", script: *b"Zsye", lang: "", sample: "😀🎉👍❤" },
];

const EMOJI: &str = "Emoji";

/// A font found for a script.
#[derive(Clone)]
pub struct Found {
    pub want: Want,
    pub family: String,
    /// Which face of the file (a collection holds several).
    pub index: u32,
    /// Identifies the file, so two scripts that use one file share it.
    pub file: u64,
    pub bytes: Blob<u8>,
}

/// The wants with the one for this language first (`ja`, `zh_CN.UTF-8`, `ko-KR` and so on; anything else keeps the order).
pub fn order_for(lang: &str) -> Vec<Want> {
    let l = lang.to_lowercase().replace('_', "-");
    let first = if l.starts_with("ja") {
        "Japanese"
    } else if l.starts_with("ko") {
        "Korean"
    } else if l.starts_with("zh-tw") || l.starts_with("zh-hk") || l.starts_with("zh-hant") {
        "Chinese (traditional)"
    } else if l.starts_with("zh") {
        "Chinese"
    } else {
        ""
    };
    let mut v = WANTS.to_vec();
    v.sort_by_key(|w| w.name != first);
    v
}

/// The computer's language from the usual variables (`LC_ALL`, `LC_MESSAGES`, `LANG`); empty when none is set.
pub fn system_language() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty()).unwrap_or_default()
}

/// Whether the face at `index` in these bytes has a drawable outline for every letter of `text`.
pub fn covers(bytes: &[u8], index: u32, text: &str) -> bool {
    let Ok(font) = FontRef::from_index(bytes, index) else { return false };
    let map = font.charmap();
    let outlines = font.outline_glyphs();
    text.chars().all(|c| map.map(c).is_some_and(|g| outlines.get(g).is_some()))
}

/// Whether the face at `index` has a place for every letter of `text`, outline or not (colour emoji are pictures).
pub fn maps(bytes: &[u8], index: u32, text: &str) -> bool {
    let Ok(font) = FontRef::from_index(bytes, index) else { return false };
    let map = font.charmap();
    text.chars().all(|c| map.map(c).is_some())
}

/// The system's font for each wanted script that has every letter of its sample, with one entry per file and face.
pub fn find(wants: &[Want]) -> Vec<Found> {
    let mut collection = Collection::new(CollectionOptions { shared: false, system_fonts: true });
    let mut out: Vec<Found> = Vec::new();
    for w in wants {
        let emoji = w.name == EMOJI;
        let ids: Vec<_> = if emoji {
            collection.generic_families(GenericFamily::Emoji).collect()
        } else {
            let lang = Language::parse(w.lang).ok();
            let key = FallbackKey::new(Script::from_bytes(w.script), lang.as_ref());
            collection.fallback_families(key).collect()
        };
        for id in ids {
            let Some(info) = collection.family(id) else { continue };
            let Some(font) = info.default_font() else { continue };
            let file = font.source().id().to_u64();
            let index = font.index();
            let Some(bytes) = font.load(None) else { continue };
            let ok = if emoji { maps(bytes.as_ref(), index, w.sample) } else { covers(bytes.as_ref(), index, w.sample) };
            if !ok {
                continue;
            }
            // The same face already serves an earlier script: nothing to add.
            if !out.iter().any(|f| f.file == file && f.index == index) {
                out.push(Found { want: *w, family: info.name().to_string(), index, file, bytes });
            }
            break;
        }
    }
    out
}

/// How many bytes each found file is, once (a collection serving three scripts counts one time).
pub fn total_size(found: &[Found]) -> usize {
    let mut seen: HashMap<u64, usize> = HashMap::new();
    for f in found {
        seen.insert(f.file, f.bytes.as_ref().len());
    }
    seen.values().sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NUNITO: &[u8] = include_bytes!("../assets/fonts/nunito-latin.ttf");

    #[test]
    fn covers_says_which_letters_a_font_has() {
        assert!(covers(NUNITO, 0, "Frameling"));
        assert!(!covers(NUNITO, 0, "日本語"));
        assert!(!covers(b"not a font", 0, "a"));
    }

    #[test]
    fn the_readers_language_goes_first() {
        assert_eq!(order_for("ko_KR.UTF-8")[0].name, "Korean");
        assert_eq!(order_for("zh_TW")[0].name, "Chinese (traditional)");
        assert_eq!(order_for("zh_CN.UTF-8")[0].name, "Chinese");
        assert_eq!(order_for("en_AU.UTF-8")[0].name, "Japanese");
        assert_eq!(order_for("").len(), WANTS.len());
    }

    #[test]
    fn what_the_system_gives_has_the_letters_it_was_asked_for() {
        let found = find(&order_for(""));
        eprintln!("{} fonts found here: {:?}", found.len(), found.iter().map(|f| (&f.family, f.want.name)).collect::<Vec<_>>());
        for f in &found {
            let ok = if f.want.name == EMOJI { maps(f.bytes.as_ref(), f.index, f.want.sample) } else { covers(f.bytes.as_ref(), f.index, f.want.sample) };
            assert!(ok, "{} should have the letters of {}", f.family, f.want.name);
        }
        assert!(total_size(&found) >= found.first().map_or(0, |f| f.bytes.as_ref().len()));
    }
}
