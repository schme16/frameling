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

/// The fonts the picker offers from this computer: the common ones that are installed, in the order `COMMON` lists them.
const COMMON: &[&str] = &[
    "Arial", "Arial Black", "Helvetica", "Verdana", "Tahoma", "Trebuchet MS", "Segoe UI", "Calibri", "Candara", "Corbel", "Franklin Gothic Medium",
    "Gill Sans", "Futura", "Avenir", "Avenir Next", "Optima", "Century Gothic", "Lucida Grande", "Ubuntu", "Cantarell", "DejaVu Sans", "Noto Sans",
    "Liberation Sans", "Open Sans", "Roboto", "Lato", "Montserrat", "Poppins", "Times New Roman", "Georgia", "Garamond", "Palatino Linotype",
    "Book Antiqua", "Baskerville", "Didot", "Cambria", "Constantia", "DejaVu Serif", "Noto Serif", "Liberation Serif", "Courier New", "Consolas",
    "Menlo", "Monaco", "DejaVu Sans Mono", "Liberation Mono", "Comic Sans MS", "Impact", "Brush Script MT", "Papyrus", "Chalkboard", "Marker Felt",
];

const GENERIC: [&str; 6] = ["sans-serif", "serif", "monospace", "cursive", "fantasy", "system-ui"];

/// Whether a family of this name is installed here (not counting the files Frameling ships).
pub fn installed(family: &str) -> bool {
    let want = family.trim().to_lowercase();
    if want.is_empty() {
        return false;
    }
    with_ctx(|c| c.font.collection.family_names().any(|n| n.to_lowercase() == want))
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

/// Fonts on this computer, from the list of common ones.
pub fn system_fonts() -> Vec<String> {
    static FOUND: OnceLock<Vec<String>> = OnceLock::new();
    FOUND.get_or_init(|| COMMON.iter().filter(|f| installed(f)).map(|f| f.to_string()).collect()).clone()
}

/// Is this font here: one Frameling ships, a generic family, or one this computer can draw with?
pub fn font_is_here(family: &str) -> bool {
    let k = family.trim().to_lowercase();
    if k.is_empty() || GENERIC.contains(&k.as_str()) || SHIPPED_FONTS.iter().any(|f| f.name.to_lowercase() == k) {
        return true;
    }
    system_fonts().iter().any(|f| f.to_lowercase() == k) || installed(family)
}

/// The fonts to offer as a replacement: the shipped ones, then those on this computer (plus any in `extra` that are here).
pub fn replacement_fonts(extra: &[String]) -> (Vec<String>, Vec<String>) {
    let shipped: Vec<String> = SHIPPED_FONTS.iter().map(|f| f.name.to_string()).collect();
    let mut have: std::collections::HashSet<String> = shipped.iter().cloned().chain(system_fonts()).map(|f| f.to_lowercase()).collect();
    let mut system = system_fonts();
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
