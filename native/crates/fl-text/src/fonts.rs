//! Fonts: the two Frameling ships (Nunito and Inter, the files the Electron app loads), the ones on this computer, and which
//! family list a font name means (`fontFamilyCss`, `SHIPPED_FONTS`, `COMMON` in `src/text/model.ts` and `fonts.ts`).
//!
//! The shaping stack is parley (with fontique and harfrust under it) and skrifa for the outlines. parley finds the system fonts
//! through fontconfig, DirectWrite or CoreText and falls back letter by letter for scripts the chosen font lacks, the way a
//! browser does; it is the same family of crates Vello's glyph drawing is built on, so a glyph is the same glyph in every part.

use std::cell::RefCell;
use std::sync::{Arc, Mutex, OnceLock};

use parley::fontique::{Blob, FontInfoOverride};
use parley::{FontContext, LayoutContext};

/// A font Frameling ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shipped {
    /// What is saved in the file and shown in the picker.
    pub name: &'static str,
}

pub const SHIPPED_FONTS: [Shipped; 2] = [Shipped { name: "Nunito" }, Shipped { name: "Inter" }];

macro_rules! ttf {
    ($name:literal) => {
        include_bytes!(concat!("../assets/fonts/", $name, ".ttf")) as &'static [u8]
    };
}

/// Every subset file the Electron app's CSS lists (`unicode-range`), in the order a browser would try them for a letter they share:
/// Latin first. Each is registered under its own family name and the family list names them all, so a letter takes the first file
/// that has it.
static FILES: &[(&str, &str, &[u8])] = &[
    ("Nunito Variable", "nunito", ttf!("nunito-latin")),
    ("Nunito Variable latin-ext", "nunito", ttf!("nunito-latin-ext")),
    ("Nunito Variable vietnamese", "nunito", ttf!("nunito-vietnamese")),
    ("Nunito Variable cyrillic", "nunito", ttf!("nunito-cyrillic")),
    ("Nunito Variable cyrillic-ext", "nunito", ttf!("nunito-cyrillic-ext")),
    ("Inter Variable", "inter", ttf!("inter-latin")),
    ("Inter Variable latin-ext", "inter", ttf!("inter-latin-ext")),
    ("Inter Variable vietnamese", "inter", ttf!("inter-vietnamese")),
    ("Inter Variable cyrillic", "inter", ttf!("inter-cyrillic")),
    ("Inter Variable cyrillic-ext", "inter", ttf!("inter-cyrillic-ext")),
    ("Inter Variable greek", "inter", ttf!("inter-greek")),
    ("Inter Variable greek-ext", "inter", ttf!("inter-greek-ext")),
];

/// Whether a font's bytes are one of the files Frameling ships (not a system font that stood in for a missing letter).
pub fn is_bundled(bytes: &[u8]) -> bool {
    FILES.iter().any(|(_, _, b)| std::ptr::eq(b.as_ptr(), bytes.as_ptr()))
}

/// Whether the font name is one of the two Frameling ships.
pub fn is_shipped(name: &str) -> bool {
    let k = name.trim().to_lowercase();
    SHIPPED_FONTS.iter().any(|f| f.name.to_lowercase() == k)
}

/// The CSS family list for a font name: the shipped ones by their files, anything else quoted, with a plain fallback.
pub fn family_css(name: &str) -> String {
    let k = name.trim().to_lowercase();
    for (fam, key) in [("Nunito", "nunito"), ("Inter", "inter")] {
        if k == key {
            let mut parts: Vec<String> = FILES.iter().filter(|(_, f, _)| *f == key).map(|(n, _, _)| format!("\"{n}\"")).collect();
            parts.push(format!("\"{fam}\""));
            parts.push("sans-serif".into());
            return parts.join(", ");
        }
    }
    let clean: String = name.chars().filter(|c| !matches!(c, '"' | '\'' | '\\' | ';' | '{' | '}')).collect();
    let clean = clean.trim();
    format!("\"{}\", sans-serif", if clean.is_empty() { "sans-serif" } else { clean })
}

/// The pair of contexts shaping needs. Contexts are not shared between threads (each thread makes its own the first time it shapes).
pub(crate) struct Ctx {
    pub font: FontContext,
    pub layout: LayoutContext<()>,
}

static TEMPLATE: OnceLock<Mutex<FontContext>> = OnceLock::new();

fn make_font_context() -> FontContext {
    let template = TEMPLATE.get_or_init(|| {
        let mut cx = FontContext::new();
        for (name, _, bytes) in FILES {
            cx.collection.register_fonts(Blob::new(Arc::new(*bytes)), Some(FontInfoOverride { family_name: Some(name), ..Default::default() }));
        }
        // Fonts named in FRAMELING_FONT_FILES (paths split by ":") are known too, by their own family names: for the pictures that
        // compare colour text with Electron's, which loads the same files.
        if let Ok(list) = std::env::var("FRAMELING_FONT_FILES") {
            for path in list.split(':').filter(|p| !p.is_empty()) {
                if let Ok(bytes) = std::fs::read(path) {
                    cx.collection.register_fonts(Blob::new(Arc::new(bytes)), None);
                }
            }
        }
        Mutex::new(cx)
    });
    template.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

thread_local! {
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
}

/// Runs `f` with this thread's font and layout contexts.
pub(crate) fn with_ctx<R>(f: impl FnOnce(&mut Ctx) -> R) -> R {
    CTX.with(|c| {
        let mut c = c.borrow_mut();
        let ctx = c.get_or_insert_with(|| Ctx { font: make_font_context(), layout: LayoutContext::new() });
        f(ctx)
    })
}

const GENERIC: [&str; 6] = ["sans-serif", "serif", "monospace", "cursive", "fantasy", "system-ui"];

/// Whether a family of this name is installed here (not counting the files Frameling ships).
pub fn installed(family: &str) -> bool {
    let want = family.trim().to_lowercase();
    if want.is_empty() {
        return false;
    }
    with_ctx(|c| {
        let cl = &mut c.font.collection;
        // Straight to the family first: going through every name is slow with a few thousand fonts, and the panels ask on every frame.
        cl.family_by_name(family.trim()).is_some_and(|f| f.name().to_lowercase() == want) || cl.family_names().any(|n| n.to_lowercase() == want)
    })
}

/// The PostScript name of the installed font that answers a family, weight and slant, read from its file, or None when no such family is
/// installed here (the Electron app asks the font files too; Illustrator finds a font by this name). Files Frameling ships don't count.
pub fn installed_ps_name(family: &str, weight: f64, italic: bool) -> Option<String> {
    let want = family.trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    with_ctx(|c| {
        let fam = c.font.collection.family_by_name(family.trim())?;
        if fam.name().to_lowercase() != want {
            return None;
        }
        let w = weight.clamp(1.0, 1000.0);
        let face = fam.fonts().iter().min_by(|a, b| {
            let score = |f: &parley::fontique::FontInfo| {
                let slant = if (f.style() != parley::fontique::FontStyle::Normal) == italic { 0.0 } else { 1000.0 };
                slant + (f.weight().value() as f64 - w).abs()
            };
            score(a).partial_cmp(&score(b)).unwrap_or(std::cmp::Ordering::Equal)
        })?;
        let blob = face.load(None)?;
        let font = skrifa::FontRef::from_index(blob.as_ref(), face.index()).ok()?;
        use skrifa::MetadataProvider;
        let name = font.localized_strings(skrifa::string::StringId::POSTSCRIPT_NAME).next()?.to_string();
        (!name.is_empty()).then_some(name)
    })
}

/// Every font family on this computer, by name, in alphabetical order. Looked up once: a font installed while Frameling is running
/// shows up the next time it starts.
///
/// A family's styles have names of their own too ("Noto Sans Black" is Noto Sans at its heaviest), and the system gives those as well:
/// thousands of them, each of which would only draw the family's regular style. They are left out, since Weight is what picks those. So are
/// the old kinds of font file that can't be opened (Type 1), which have a name and nothing behind it.
pub fn system_fonts() -> &'static [String] {
    static FOUND: OnceLock<Vec<String>> = OnceLock::new();
    FOUND.get_or_init(|| {
        with_ctx(|c| {
            let names: Vec<String> = c.font.collection.family_names().map(str::to_string).collect();
            let cl = &mut c.font.collection;
            // The name a family goes by is looked up first, which is quick; only those that pass have their files asked for.
            let own: Vec<&str> = names.iter().map(String::as_str).filter(|n| cl.family_id(n).is_some_and(|id| cl.family_name(id) == Some(*n))).collect();
            offered(own.into_iter().filter(|n| cl.family_by_name(n).is_some()))
        })
    })
}

/// Looks the fonts up on a thread of its own, a moment after the app has started. The system opens every family's files to answer, which
/// takes most of a second with a few hundred of them: too long to wait for when a font list opens.
pub fn find_system_fonts_soon() {
    let _ = std::thread::Builder::new().name("fonts".into()).spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        system_fonts();
    });
}

/// The families worth offering out of all the names the system gives: each once, sorted, without the files Frameling ships (those have
/// their own place at the top) or the ones a system keeps to itself (".SF NS" on a Mac, "@MS Gothic" for sideways writing on Windows).
fn offered<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let ours: std::collections::HashSet<String> = FILES.iter().map(|(n, _, _)| n.to_lowercase()).chain(SHIPPED_FONTS.iter().map(|f| f.name.to_lowercase())).collect();
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<(String, String)> = names
        .map(str::trim)
        .filter(|n| !n.is_empty() && !n.starts_with(['.', '@']))
        .map(|n| (n.to_lowercase(), n.to_string()))
        .filter(|(k, _)| !ours.contains(k) && seen.insert(k.clone()))
        .collect();
    out.sort();
    out.into_iter().map(|(_, n)| n).collect()
}

/// Is this font here: one Frameling ships, a generic family, or one this computer can draw with?
pub fn font_is_here(family: &str) -> bool {
    let k = family.trim().to_lowercase();
    if k.is_empty() || GENERIC.contains(&k.as_str()) || SHIPPED_FONTS.iter().any(|f| f.name.to_lowercase() == k) {
        return true;
    }
    installed(family)
}

/// The fonts to offer as a replacement: the shipped ones, then those on this computer (plus any in `extra` that are here).
pub fn replacement_fonts(extra: &[String]) -> (Vec<String>, Vec<String>) {
    let shipped: Vec<String> = SHIPPED_FONTS.iter().map(|f| f.name.to_string()).collect();
    let mut system = system_fonts().to_vec();
    let mut have: std::collections::HashSet<String> = shipped.iter().chain(&system).map(|f| f.to_lowercase()).collect();
    for f in extra {
        if have.contains(&f.to_lowercase()) || !font_is_here(f) {
            continue;
        }
        system.push(f.clone());
        have.insert(f.to_lowercase());
    }
    system.sort_by_key(|a| a.to_lowercase());
    (shipped, system)
}

/// `fontFamilyCss` as the TypeScript writes it (for SVG and the files other programs read): the shipped fonts by their web names,
/// anything else quoted, with a plain fallback.
pub fn family_css_plain(name: &str) -> String {
    let k = name.trim().to_lowercase();
    match k.as_str() {
        "nunito" => "'Nunito Variable', 'Nunito', sans-serif".into(),
        "inter" => "'Inter Variable', 'Inter', sans-serif".into(),
        _ => {
            let clean: String = name.chars().filter(|c| !matches!(c, '"' | '\'' | '\\' | ';' | '{' | '}')).collect();
            let clean = clean.trim();
            format!("\"{}\", sans-serif", if clean.is_empty() { "sans-serif" } else { clean })
        }
    }
}

/// Makes the font in these bytes known by its own family name, on this thread (for tests; the app uses `FRAMELING_FONT_FILES`).
pub fn register_font_bytes(bytes: Vec<u8>) {
    with_ctx(|c| {
        c.font.collection.register_fonts(Blob::new(Arc::new(bytes)), None);
    });
    crate::shape::forget_measures();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The report: only a short list of well-known fonts was ever offered, so most of what people had installed was missing.
    #[test]
    fn every_font_on_this_computer_is_offered() {
        // The families themselves, not the names of their styles.
        let names: Vec<String> = with_ctx(|c| {
            let all: Vec<String> = c.font.collection.family_names().map(str::to_string).collect();
            all.into_iter().filter_map(|n| c.font.collection.family_by_name(&n).map(|f| f.name().to_string())).collect()
        });
        let (shipped, system) = replacement_fonts(&[]);
        let have: std::collections::HashSet<String> = shipped.iter().chain(&system).map(|f| f.to_lowercase()).collect();
        for n in names.iter().filter(|n| !n.starts_with(['.', '@']) && !FILES.iter().any(|(f, _, _)| f == n)) {
            assert!(have.contains(&n.trim().to_lowercase()), "{n} is installed and not offered");
        }
    }

    #[test]
    fn offered_fonts_are_sorted_once_each_and_leave_the_private_ones_out() {
        let names = ["Zapf", "arial", "Arial", ".SF NS", "@MS Gothic", " ", "Nunito", "Nunito Variable latin-ext", "Bodoni"];
        assert_eq!(offered(names.into_iter()), ["arial", "Bodoni", "Zapf"]);
    }
}

/// The widths a family comes in here, in percent (100 is normal, 75 condensed, 125 expanded), narrowest first: one for each width of
/// face installed, and the named widths a variable font's `wdth` axis reaches. Only normal for a family with one width, or none found.
pub fn widths(family: &str) -> Vec<f64> {
    const NAMED: [f64; 9] = [50.0, 62.5, 75.0, 87.5, 100.0, 112.5, 125.0, 150.0, 200.0];
    let mut out: Vec<f64> = with_ctx(|c| {
        let Some(fam) = c.font.collection.family_by_name(family.trim()) else { return Vec::new() };
        let mut v = Vec::new();
        for f in fam.fonts() {
            v.push((f.width().percentage() as f64 * 10.0).round() / 10.0);
            if let Some(a) = f.axes().iter().find(|a| a.tag.to_be_bytes() == *b"wdth") {
                v.extend(NAMED.iter().copied().filter(|w| *w >= a.min as f64 && *w <= a.max as f64));
            }
        }
        v
    });
    out.push(100.0);
    out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    out.dedup();
    out
}

/// The word for a width, as font makers name them.
pub fn width_name(w: f64) -> String {
    const NAMES: [(f64, &str); 9] = [
        (50.0, "Ultra condensed"), (62.5, "Extra condensed"), (75.0, "Condensed"), (87.5, "Semi-condensed"), (100.0, "Normal"),
        (112.5, "Semi-expanded"), (125.0, "Expanded"), (150.0, "Extra expanded"), (200.0, "Ultra expanded"),
    ];
    match NAMES.iter().find(|(n, _)| (n - w).abs() < 0.01) {
        Some((_, s)) => s.to_string(),
        None => format!("{}%", fl_geom::js::num_to_string(w)),
    }
}
