//! Fonts for Photoshop text (`src/import/layered/psdfonts.ts`): a PostScript name ("Montserrat-SemiBoldItalic") as a family, weight and
//! slant, and the nearest font that is here when the file's own is not on this computer. Whether a font is here is passed in, so the
//! tests run without a computer's font folders; the app hands in fl-text's fontique.

use super::model::*;
use fl_text::fonts::SHIPPED_FONTS;
use fl_text::shape::FontSpec;
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq)]
pub struct PsdFont {
    /// "Century Gothic"
    pub family: String,
    /// 100 to 900.
    pub weight: f64,
    pub italic: bool,
}

fn re(cell: &'static OnceLock<Regex>, p: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(p).unwrap())
}

fn weight_words() -> &'static [(Regex, f64)] {
    static C: OnceLock<Vec<(Regex, f64)>> = OnceLock::new();
    C.get_or_init(|| {
        [
            (r"(?i)hairline|thin", 100.0),
            (r"(?i)extra\s*light|ultra\s*light", 200.0),
            (r"(?i)light", 300.0),
            (r"(?i)semi\s*bold|demi\s*bold|demi", 600.0),
            (r"(?i)extra\s*bold|ultra\s*bold|heavy", 800.0),
            (r"(?i)black", 900.0),
            (r"(?i)bold", 700.0),
            (r"(?i)medium", 500.0),
            (r"(?i)regular|roman|book|normal", 400.0),
        ]
        .into_iter()
        .map(|(p, w)| (Regex::new(p).unwrap(), w))
        .collect()
    })
}

fn strip(t: &str) -> String {
    static C: OnceLock<Regex> = OnceLock::new();
    re(&C, r"(PSMT|MT|PS)$").replace(t, "").into_owned()
}

fn spaced(t: &str) -> String {
    static A: OnceLock<Regex> = OnceLock::new();
    static B: OnceLock<Regex> = OnceLock::new();
    static C: OnceLock<Regex> = OnceLock::new();
    static D: OnceLock<Regex> = OnceLock::new();
    // a few names carry a capital in the middle of one word ("DejaVu"), which the camel-case split must not break
    let t = t.replace('_', " ").replace("DejaVu", "Dejavu");
    let t = re(&A, r"([a-z])([A-Z0-9])").replace_all(&t, "$1 $2").into_owned();
    let t = re(&B, r"([A-Z]+)([A-Z][a-z])").replace_all(&t, "$1 $2").into_owned();
    let t = re(&C, r"([0-9])([A-Z][a-z])").replace_all(&t, "$1 $2").into_owned();
    let t = t.replace("Dejavu", "DejaVu");
    re(&D, r"\s+").replace_all(&t, " ").trim().to_string()
}

/// Best effort: a PostScript name like `Montserrat-SemiBoldItalic` as a family, weight and slant.
pub fn ps_font(postscript: &str, faux_bold: bool, faux_italic: bool) -> PsdFont {
    static IT: OnceLock<Regex> = OnceLock::new();
    let name = postscript.trim();
    let dash = name.find('-').filter(|&d| d > 0);
    let family = spaced(&strip(dash.map_or(name, |d| &name[..d])));
    let family = if family.is_empty() { "Sans-serif".to_string() } else { family };
    let style = strip(dash.map_or("", |d| &name[d + 1..]));
    let mut weight = 400.0;
    for (r, w) in weight_words() {
        if r.is_match(&style) {
            weight = *w;
            break;
        }
    }
    let italic = re(&IT, r"(?i)italic|oblique|\bit$").is_match(&style) || faux_italic;
    if faux_bold && weight < 600.0 {
        weight = 700.0;
    }
    PsdFont { family, weight, italic }
}

// ---------------------------------------------------------------- the nearest font here

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontKind {
    Sans,
    Serif,
    Mono,
    Friendly,
}

/// What a font is like, from its name: the nearest one is the same kind.
pub fn font_kind(name: &str) -> FontKind {
    static MONO: OnceLock<Regex> = OnceLock::new();
    static SERIF: OnceLock<Regex> = OnceLock::new();
    static FRIENDLY: OnceLock<Regex> = OnceLock::new();
    static SANS: OnceLock<Regex> = OnceLock::new();
    if re(&MONO, r"(?i)mono|courier|consolas|menlo|monaco|typewriter|\bcode\b|terminal|fixed").is_match(name) {
        return FontKind::Mono;
    }
    if re(&FRIENDLY, r"(?i)comic|marker|chalk|hand|script|brush|rounded|fredoka|baloo|quicksand|varela|nunito|pacifico|bubble|kids|cartoon|papyrus|segoe\s*print|casual").is_match(name) {
        return FontKind::Friendly;
    }
    if re(&SANS, r"(?i)sans").is_match(name) {
        return FontKind::Sans;
    }
    if re(&SERIF, r"(?i)times|georgia|garamond|palatino|bookman|baskerville|didot|caslon|minion|cambria|constantia|playfair|merriweather|lora\b|slab|rockwell|bodoni|century\s*(schoolbook|old)|cochin|hoefler|sabon|serif|roman").is_match(name) {
        return FontKind::Serif;
    }
    FontKind::Sans
}

/// Fonts to try, best first, for each kind. The two Frameling ships are last, so they always answer.
fn candidates(kind: FontKind) -> &'static [&'static str] {
    match kind {
        FontKind::Serif => &["Georgia", "Times New Roman", "Liberation Serif", "Noto Serif", "DejaVu Serif", "Cambria", "Palatino Linotype", "Garamond"],
        FontKind::Mono => &["Courier New", "Liberation Mono", "DejaVu Sans Mono", "Consolas", "Menlo", "Monaco"],
        FontKind::Friendly => &["Nunito"],
        FontKind::Sans => &["Inter"],
    }
}

/// The nearest font that is here: same kind, the shipped ones when nothing else is there. `here` says whether a family is.
pub fn nearest_font(name: &str, here: &dyn Fn(&str) -> bool) -> String {
    let kind = font_kind(name);
    for f in candidates(kind) {
        if here(f) {
            return (*f).to_string();
        }
    }
    if kind == FontKind::Friendly { "Nunito".into() } else { "Inter".into() }
}

// ---------------------------------------------------------------- settling a whole file

/// What is known about this computer's fonts.
pub struct FontEnv<'a> {
    /// Is a family on this computer (or one Frameling ships)?
    pub has: &'a dyn Fn(&str) -> bool,
    /// Widths for breaking paragraph text into lines.
    pub measure: &'a dyn Fn(&str, &FontSpec) -> f64,
}

/// The families the text layers of a file use, once each, with the weight and slant the first one wants.
pub fn text_families(nodes: &[Node], out: &mut Vec<(String, f64, bool)>) {
    for n in nodes {
        match n {
            Node::Group(g) => text_families(&g.children, out),
            Node::Text(t) if !out.iter().any(|o| o.0.to_lowercase() == t.font.to_lowercase()) => out.push((t.font.clone(), t.weight, t.italic)),
            _ => {}
        }
    }
}

struct Missing {
    label: String,
    use_: String,
    names: Vec<String>,
    n: usize,
}

/// Once the fonts here are known: text in a font that is not here takes the nearest one (and the file says so), and paragraph text is
/// broken into lines at the width of its box, since a Frameling text shape has no box to wrap in.
pub fn settle_text(file: &mut LayeredFile, env: &FontEnv) {
    let shipped: HashSet<String> = SHIPPED_FONTS.iter().map(|f| f.name.to_lowercase()).collect();
    let here = |family: &str| shipped.contains(&family.to_lowercase()) || (env.has)(family);
    let mut missing: Vec<(String, Missing)> = Vec::new();
    let mut wrapped = 0usize;
    fn visit(nodes: &mut [Node], here: &dyn Fn(&str) -> bool, env: &FontEnv, missing: &mut Vec<(String, Missing)>, wrapped: &mut usize) {
        for n in nodes {
            match n {
                Node::Group(g) => visit(&mut g.children, here, env, missing, wrapped),
                Node::Text(t) => {
                    if !here(&t.font) {
                        let use_ = nearest_font(if t.font_file.is_empty() { &t.font } else { &t.font_file }, here);
                        // one sentence per family, however many weights of it the file uses
                        let key = t.font.to_lowercase();
                        let at = match missing.iter().position(|m| m.0 == key) {
                            Some(i) => i,
                            None => {
                                missing.push((key, Missing { label: t.font.clone(), use_: use_.clone(), names: Vec::new(), n: 0 }));
                                missing.len() - 1
                            }
                        };
                        let e = &mut missing[at].1;
                        e.n += 1;
                        if e.names.len() < 3 {
                            e.names.push(t.name.clone());
                        }
                        t.font = use_;
                    }
                    if t.wrap.is_some_and(|w| w != 0.0) {
                        let lines = break_paragraph(t, env.measure);
                        if lines != t.text {
                            *wrapped += 1;
                        }
                        t.text = lines;
                    }
                }
                Node::Layer(_) => {}
            }
        }
    }
    visit(&mut file.nodes, &here, env, &mut missing, &mut wrapped);
    for (_, e) in &missing {
        file.left.push(format!(
            "The font \"{}\" is not on this computer, so {} ({}) {} {} instead. Install the font, then choose it in the text options to get the look back.",
            e.label,
            plural(e.n, "text layer"),
            names_of(&e.names, e.n),
            if e.n == 1 { "uses" } else { "use" },
            e.use_
        ));
    }
    if wrapped > 0 {
        file.info.push(format!("{} had a box the words wrapped in. Frameling text has no box, so the lines were broken where the box broke them. Edit them as lines.", plural(wrapped, "text layer")));
    }
}

/// The text of a paragraph layer with a line break wherever the box would have wrapped it.
pub fn break_paragraph(n: &TextNode, measure: &dyn Fn(&str, &FontSpec) -> f64) -> String {
    let spec = FontSpec { font: n.font.clone(), size: n.size, weight: n.weight, italic: n.italic, stretch: 100.0 };
    let width = |t: &str| measure(t, &spec) + (t.chars().count().saturating_sub(1)) as f64 * n.letter_spacing;
    let limit = n.wrap.unwrap_or(f64::INFINITY);
    let mut out: Vec<String> = Vec::new();
    for para in n.text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let next = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && width(&next) > limit {
                out.push(std::mem::take(&mut line));
                line = word.to_string();
            } else {
                line = next;
            }
        }
        out.push(line);
    }
    out.join("\n")
}

/// `settle_text` with this computer's fonts: fontique says which families are here, parley measures the words for the lines.
pub fn settle_here(file: &mut LayeredFile) {
    let mut families = Vec::new();
    text_families(&file.nodes, &mut families);
    if families.is_empty() {
        return;
    }
    let measure = |t: &str, spec: &FontSpec| fl_text::shape::measure(t, spec);
    settle_text(file, &FontEnv { has: &fl_text::fonts::font_is_here, measure: &measure });
}
