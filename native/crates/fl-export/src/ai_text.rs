//! Live text for the Illustrator data of a .ai (`src/export/ai-text.ts`, `ai-fonts.ts`): the text engine's own document, which Illustrator
//! keeps in the file's setup part as one block of ASCII85 text, and the small art item each text frame leaves in its layer.
//!
//! The engine's document is nested dictionaries with numbers for keys, the way Illustrator and Photoshop both save it. Only what a Frameling
//! text has is written (point text: the words, a font, a size, a colour, spacing between letters and lines, left, centre or right), set
//! against the engine's own defaults for the rest. Fonts are named by their PostScript name; a font that is not installed on the computer
//! opens as a missing font (Illustrator swaps in another one, and keeps the name so installing the font fixes it).
//!
//! The engine's text is a "binary string": every `char` here is one byte (0 to 255), turned into bytes at the end.

use fl_geom::js::{num_to_string, round};

type Mat = [f64; 6];

/// One text frame, in the terms Illustrator keeps it.
#[derive(Clone, Debug)]
pub struct AiTextFrame {
    pub text: String,
    /// PostScript name of the font, e.g. "Nunito-ExtraBold".
    pub font: String,
    pub size: f64,
    pub rgb: [f64; 3],
    /// 0 left, 1 right, 2 centre (Illustrator's numbers).
    pub align: u8,
    /// Line spacing in points.
    pub leading: f64,
    /// Space between letters in thousandths of the size.
    pub tracking: f64,
    /// The text's own space (y down, the first baseline at its origin) to Illustrator's text space (y down).
    pub m: Mat,
}

// ---------------------------------------------------------------- names

fn weight_name(w: i64) -> &'static str {
    match w {
        100 => "Thin",
        200 => "ExtraLight",
        300 => "Light",
        400 => "Regular",
        500 => "Medium",
        600 => "SemiBold",
        700 => "Bold",
        800 => "ExtraBold",
        _ => "Black",
    }
}

/// The weight as the nearest hundred, from 100 to 900.
fn clamp_weight(weight: f64) -> i64 {
    ((round(weight / 100.0) * 100.0) as i64).clamp(100, 900)
}

/// The PostScript name Illustrator knows a font by: the family with its spaces gone, a dash, then the style ("Nunito-ExtraBold",
/// "Nunito-BoldItalic"). The Windows Arial family and the like have their own spellings ("ArialMT", "Arial-BoldItalicMT").
pub fn ps_font_name(family: &str, weight: f64, italic: bool) -> String {
    let w = clamp_weight(weight);
    let bold = w >= 600;
    let low = family.trim().to_lowercase();
    // The old Windows fonts that only come in regular, bold, italic and bold italic, each spelled its own way.
    let classic: Option<(&str, &str)> = match low.as_str() {
        "arial" => Some(("Arial", "MT")),
        "times new roman" => Some(("TimesNewRoman", "PSMT")),
        "courier new" => Some(("CourierNewPS", "MT")),
        "verdana" => Some(("Verdana", "")),
        "tahoma" => Some(("Tahoma", "")),
        "georgia" => Some(("Georgia", "")),
        "trebuchet ms" => Some(("TrebuchetMS", "")),
        "comic sans ms" => Some(("ComicSansMS", "")),
        _ => None,
    };
    if let Some((name, mt)) = classic {
        let style = format!("{}{}", if bold { "Bold" } else { "" }, if italic { "Italic" } else { "" });
        if mt.is_empty() {
            return if style.is_empty() { name.to_string() } else { format!("{name}-{style}") };
        }
        return if style.is_empty() { format!("{name}{mt}") } else { format!("{name}-{style}{mt}") };
    }
    let fam: String = family.split_whitespace().collect();
    // "Nunito-Italic" for a regular italic, "Nunito-BoldItalic" and so on, the way font makers name them.
    let style = if italic {
        if w == 400 { "Italic".to_string() } else { format!("{}Italic", weight_name(w)) }
    } else {
        weight_name(w).to_string()
    };
    format!("{fam}-{style}")
}

/// A face of a family: its PostScript name, weight and slant (`FontFace` in `src/fonts/fontnames.ts`).
struct Face {
    family: &'static str,
    ps: &'static str,
    weight: i64,
    italic: bool,
}

const fn face(family: &'static str, ps: &'static str, weight: i64, italic: bool) -> Face {
    Face { family, ps, weight, italic }
}

/// The PostScript names of the fonts Frameling ships, read from their files (`src/fonts/psnames-shipped.ts`).
const SHIPPED_FACES: &[Face] = &[
    face("Nunito", "Nunito-ExtraLight", 200, false),
    face("Nunito", "Nunito-Light", 300, false),
    face("Nunito", "Nunito-Regular", 400, false),
    face("Nunito", "Nunito-Medium", 500, false),
    face("Nunito", "Nunito-SemiBold", 600, false),
    face("Nunito", "Nunito-Bold", 700, false),
    face("Nunito", "Nunito-ExtraBold", 800, false),
    face("Nunito", "Nunito-Black", 900, false),
    face("Nunito", "NunitoItalic-ExtraLight", 200, true),
    face("Nunito", "NunitoItalic-Light", 300, true),
    face("Nunito", "NunitoItalic-Regular", 400, true),
    face("Nunito", "NunitoItalic-Medium", 500, true),
    face("Nunito", "NunitoItalic-SemiBold", 600, true),
    face("Nunito", "NunitoItalic-Bold", 700, true),
    face("Nunito", "NunitoItalic-ExtraBold", 800, true),
    face("Nunito", "NunitoItalic-Black", 900, true),
    face("Inter", "Inter-Thin", 100, false),
    face("Inter", "Inter-ExtraLight", 200, false),
    face("Inter", "Inter-Light", 300, false),
    face("Inter", "Inter-Regular", 400, false),
    face("Inter", "Inter-Medium", 500, false),
    face("Inter", "Inter-SemiBold", 600, false),
    face("Inter", "Inter-Bold", 700, false),
    face("Inter", "Inter-ExtraBold", 800, false),
    face("Inter", "Inter-Black", 900, false),
    face("Inter", "Inter-ThinItalic", 100, true),
    face("Inter", "Inter-ExtraLightItalic", 200, true),
    face("Inter", "Inter-LightItalic", 300, true),
    face("Inter", "Inter-Italic", 400, true),
    face("Inter", "Inter-MediumItalic", 500, true),
    face("Inter", "Inter-SemiBoldItalic", 600, true),
    face("Inter", "Inter-BoldItalic", 700, true),
    face("Inter", "Inter-ExtraBoldItalic", 800, true),
    face("Inter", "Inter-BlackItalic", 900, true),
];

/// The face that answers a text's family, weight and slant (`pickFace`): the family compared without case or spaces, then the same slant if
/// there is one, then the nearest weight (the way a browser picks, lighter first when the wanted weight is under 400).
fn pick_face(faces: &'static [Face], family: &str, weight: f64, italic: bool) -> Option<&'static str> {
    let key = |s: &str| s.to_lowercase().split_whitespace().collect::<String>();
    let want = key(family);
    let in_family: Vec<&Face> = faces.iter().filter(|f| key(f.family) == want).collect();
    if in_family.is_empty() {
        return None;
    }
    let same_slant: Vec<&Face> = in_family.iter().copied().filter(|f| f.italic == italic).collect();
    let pool = if same_slant.is_empty() { &in_family } else { &same_slant };
    let w = clamp_weight(weight);
    let mut best: Option<&Face> = None;
    let mut best_score = f64::INFINITY;
    for f in pool {
        let diff = (f.weight - w) as f64;
        let tie = if w < 400 { if diff > 0.0 { 1.0 } else { 0.0 } } else if diff < 0.0 { 1.0 } else { 0.0 };
        let score = diff.abs() * 2.0 + tie;
        if score < best_score {
            best_score = score;
            best = Some(f);
        }
    }
    best.map(|f| f.ps)
}

static USE_INSTALLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Whether the fonts installed on this computer are asked for their own PostScript names (they are, unless this is turned off: the goldens
/// were written where no font is installed, so the tests ask for the shipped names and the guess only).
pub fn use_installed_fonts(on: bool) {
    USE_INSTALLED.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// What the installed font files said, by family (without case or spaces), weight and slant (None: that font is not installed here).
fn installed_name(family: &str, weight: f64, italic: bool) -> Option<String> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static SEEN: OnceLock<Mutex<HashMap<(String, i64, bool), Option<String>>>> = OnceLock::new();
    let key = (family.to_lowercase().split_whitespace().collect::<String>(), clamp_weight(weight), italic);
    let seen = SEEN.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(known) = seen.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return known.clone();
    }
    let found = fl_text::fonts::installed_ps_name(family, weight, italic);
    seen.lock().unwrap_or_else(|e| e.into_inner()).insert(key, found.clone());
    found
}

/// The PostScript name to write for a font: the installed font's own, else a shipped font's, else the guess (`liveFontName`).
pub fn live_font_name(family: &str, weight: f64, italic: bool) -> String {
    if USE_INSTALLED.load(std::sync::atomic::Ordering::Relaxed) {
        if let Some(real) = installed_name(family, weight, italic) {
            return real;
        }
    }
    pick_face(SHIPPED_FACES, family, weight, italic).map(String::from).unwrap_or_else(|| ps_font_name(family, weight, italic))
}

// ---------------------------------------------------------------- the engine's text format

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        if matches!(c, '\\' | '(' | ')') {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

/// A string as the engine keeps it: UTF-16 with a byte order mark, one char per byte of a binary string.
fn str_(s: &str) -> String {
    let mut out = String::from("\u{fe}\u{ff}");
    for c in s.encode_utf16() {
        out.push(char::from_u32((c >> 8) as u32).unwrap_or('\0'));
        out.push(char::from_u32((c & 255) as u32).unwrap_or('\0'));
    }
    format!("({})", esc(&out))
}

/// A plain (single byte) string.
fn plain(s: &str) -> String {
    format!("({})", esc(s))
}

/// A real number: the engine tells whole numbers from reals by the point (a whole number 36 is not the real 36.0).
fn n(v: f64) -> String {
    if !v.is_finite() {
        return "0.0".into();
    }
    let r = round(v * 100000.0) / 100000.0;
    if r == 0.0 {
        return "0.0".into();
    }
    if r.fract() == 0.0 { format!("{r:.1}") } else { num_to_string(r) }
}

/// A repeatable id in the shape of a UUID.
fn uid(kind: u64, i: u64) -> String {
    let h = |v: u64, w: usize| {
        let s = format!("{:0w$x}", v & 0xffff_ffff, w = w);
        s[s.len() - w..].to_string()
    };
    format!("{}-{}-4f6e-9a55-{}{}", h(0x46724c00 + kind, 8), h(i, 4), h(0x4c697665 + i * 7919, 8), h(kind * 31 + i, 4))
}

fn char_classes() -> String {
    [(" ", 1), ("\r", 6), ("\t", 0), ("\u{2029}", 5), ("\u{3}", 5), ("\u{3000}", 1), ("\u{ad}", 3)]
        .iter()
        .map(|(c, k)| format!("<< /0 {} /1 {} >>", str_(c), str_(&k.to_string())))
        .collect::<Vec<_>>()
        .join(" ")
}

const CHAR_DEFAULTS: &str = "/1 12.0 /2 false /3 false /4 true /5 27.0 /6 1.0 /7 1.0 /8 0 /9 0.0 /10 0.0 /11 1 /12 0 /13 0 /14 0 /15 0 /16 0 /17 0.0 /18 true /19 false /20 true /21 false /22 false /23 false /24 false /25 false /26 false /27 true /28 false /29 false /30 0 /31 false /32 false /33 false /34 false /35 1 /36 0.0 /37 2 /38 0 /39 0 /40 false /41 2 /42 0 /43 << /0 .5 >> /44 2 /45 2 /46 7 /47 0 /48 0 /49 -1.0 /50 -1.0 /51 0 /52 false /53 << /99 /SimplePaint /0 << /0 1 /1 [ 1.0 0.0 0.0 0.0 ] >> >> /54 << /99 /SimplePaint /0 << /0 1 /1 [ 1.0 0.0 0.0 0.0 ] >> >> /55 << /99 /CAITextBlender >> /56 true /57 false /58 true /59 false /60 false /61 0 /62 0 /63 1.0 /64 4.0 /65 0.0 /66 [  ] /67 [  ] /68 0 /69 0 /70 0 /71 4 /72 0.0 /73 0.0 /74 false /75 false /76 false /77 true /78 true /79 << /99 /SimplePaint /0 << /0 1 /1 [ 1.0 1.0 1.0 0.0 ] >> >> /80 false /81 0 /82 3.0 /83 3.0 /84 false /85 0 /86 << /99 /SimpleCustomFeature >> /87 100.0 /88 true /89 12.0 /90 0 /91 1 /92 0.0";
const PARA_DEFAULTS: &str = "<< /0 0 /1 0.0 /2 0.0 /3 0.0 /4 0.0 /5 0.0 /6 1 /7 1.2 /8 0 /9 true /10 6 /11 2 /12 2 /13 0 /14 36.0 /15 true /16 .5 /17 [ .8 1.0 1.33 ] /18 [ 0.0 0.0 0.0 ] /19 [ 1.0 1.0 1.0 ] /20 6 /21 false /22 0 /23 false /24 0 /25 0 /27 /nil /26 false /28 /nil /29 false /30 <<  >> /31 36.0 /32 << /38 0 >> /33 0 /34 0 /35 0 /36 /nil /37 0 /38 false /39 0 /40 2 >>";

/// The character settings every text starts from (font index first, the way the engine lists them).
fn char_defaults(font: usize) -> String {
    format!("<< /0 {font} {CHAR_DEFAULTS} >>")
}

/// The fonts the frames use, each once, in the order they come up.
fn fonts_of(frames: &[AiTextFrame]) -> Vec<&str> {
    let mut fonts: Vec<&str> = Vec::new();
    for f in frames {
        if !fonts.contains(&f.font.as_str()) {
            fonts.push(&f.font);
        }
    }
    fonts
}

/// The ids that tie a text to its place in the document, in the order the frames are listed.
pub fn story_uid(i: usize) -> String {
    uid(1, i as u64)
}

/// The engine's whole document for these text frames, as a binary string (every char one byte). `origin` is where the text space has its
/// (0, 0): the file's artboard corner, in the text space, so a frame's matrix can be worked out in its terms.
pub fn text_engine_data(frames: &[AiTextFrame], origin: (f64, f64)) -> String {
    let fonts = fonts_of(frames);
    let font_set = format!(
        "<< /0 [ {} ] /1 [ << /0 0 >> ] >>",
        fonts.iter().enumerate().map(|(i, f)| format!("<< /0 << /99 /CoolTypeFont /97 {} /0 << /0 {} /2 0 >> >> >>", plain(&uid(2, i as u64)), str_(f))).collect::<Vec<_>>().join(" ")
    );
    let frame_set = format!(
        "<< /0 [ {} ] >>",
        frames
            .iter()
            .enumerate()
            .map(|(i, f)| {
                // The frame sits at the text space's origin; the matrix carries it to where the text goes.
                let (ox, oy) = origin;
                format!("<< /0 << /97 {} /0 [ {} {} ] /2 << /2 [ {} ] >> >> >>", plain(&uid(3, i as u64)), n(ox), n(oy), f.m.iter().map(|v| n(*v)).collect::<Vec<_>>().join(" "))
            })
            .collect::<Vec<_>>()
            .join(" ")
    );
    let stories: Vec<String> = frames
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let paras: Vec<&str> = split_lines(&f.text);
            let full: Vec<String> = paras.iter().map(|p| format!("{p}\r")).collect();
            let total: usize = full.iter().map(|p| p.encode_utf16().count()).sum();
            let font_idx = fonts.iter().position(|x| *x == f.font).unwrap_or(0);
            let props = format!(
                "<< /0 {font_idx} /1 {} /5 {} /8 {} /53 << /99 /SimplePaint /0 << /0 1 /1 [ 1.0 {} ] >> >> /89 {} /92 0.0 >>",
                n(f.size),
                n(f.leading),
                round(f.tracking) as i64,
                f.rgb.iter().map(|v| n(*v)).collect::<Vec<_>>().join(" "),
                n(f.size)
            );
            let char_run = format!("<< /0 << /0 << /97 {} /0 {} /5 0 /6 {props} >> >> /1 {total} >>", plain(&uid(4, i as u64)), str_(""));
            let para_run = if f.align != 0 {
                format!(
                    "/5 << /0 [ {} ] >> ",
                    full.iter()
                        .enumerate()
                        .map(|(k, p)| format!("<< /0 << /0 << /97 {} /0 {} /5 << /0 {} >> /6 0 >> >> /1 {} >>", plain(&uid(5, i as u64 * 1000 + k as u64)), str_(""), f.align, p.encode_utf16().count()))
                        .collect::<Vec<_>>()
                        .join(" ")
                )
            } else {
                String::new()
            };
            format!("<< /0 << /0 {} {para_run}/6 << /0 [ {char_run} ] >> /10 << /0 4 /2 true >> >> /1 << /0 [ << /0 {i} >> ] /1 << /0 [ << /0 << /1 1 >> /1 {total} >> ] >> /2 [ ] >> >>", str_(&full.join("")))
        })
        .collect();
    format!(
        "/98 << /0 7 >> /0 << /1 {font_set} /5 << /0 [ << /0 << /97 {} /0 {} /6 {} >> >> ] /1 [ << /0 0 >> ] >> /6 << /0 [ << /0 << /97 {} /0 {} /5 {PARA_DEFAULTS} >> >> ] /1 [ << /0 0 >> ] >> /8 {frame_set} >> /1 << /0 << /0 << /0 2 /1 [ {} ] >> /1 0 /2 0 /3 .583 /4 .333 /5 .583 /6 .333 /7 .7 /8 true /9 [ ] /11 6 /15 << /0 {} >> /16 true /17 0 >> /1 [ {} ] /2 {} /3 {PARA_DEFAULTS} >>",
        plain(&uid(6, 0)),
        str_("[Normal Character Style]"),
        char_defaults(0),
        plain(&uid(6, 1)),
        str_("[Normal Paragraph Style]"),
        char_classes(),
        str_("Hunspell"),
        stories.join(" "),
        char_defaults(0)
    )
}

/// `text.split(/\r\n|\r|\n/)`.
fn split_lines(t: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let b = t.as_bytes();
    let (mut start, mut i) = (0, 0);
    while i < b.len() {
        if b[i] == b'\r' && b.get(i + 1) == Some(&b'\n') {
            out.push(&t[start..i]);
            i += 2;
            start = i;
        } else if b[i] == b'\r' || b[i] == b'\n' {
            out.push(&t[start..i]);
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    out.push(&t[start..]);
    out
}

// ---------------------------------------------------------------- ASCII85

/// Adobe's ASCII85 of some bytes (one char per byte), in lines of at most 98 characters, each starting with "%" for the file.
pub fn ascii85_lines(bin: &[u8]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut put = |c: char, out: &mut Vec<String>| {
        line.push(c);
        if line.len() >= 98 {
            out.push(format!("%{line}"));
            line.clear();
        }
    };
    let mut i = 0;
    while i < bin.len() {
        let k = (bin.len() - i).min(4);
        let mut v: u64 = 0;
        for j in 0..4 {
            v = v * 256 + if j < k { bin[i + j] as u64 } else { 0 };
        }
        i += 4;
        if v == 0 && k == 4 {
            put('z', &mut out);
            continue;
        }
        let mut d = [0u8; 5];
        for j in (0..5).rev() {
            d[j] = 33 + (v % 85) as u8;
            v /= 85;
        }
        for c in &d[..k + 1] {
            put(*c as char, &mut out);
        }
    }
    put('~', &mut out);
    put('>', &mut out);
    if !line.is_empty() {
        out.push(format!("%{line}"));
    }
    out
}

/// The setup lines of the text engine: the encodings of the fonts used, then the document.
pub fn text_setup_lines(frames: &[AiTextFrame], origin: (f64, f64)) -> Vec<String> {
    if frames.is_empty() {
        return vec![];
    }
    let mut out: Vec<String> = Vec::new();
    for f in fonts_of(frames) {
        out.push("%AI55J_Tsume: None".into());
        out.push(format!("%AI3_BeginEncoding: _{f} {f}"));
        out.push(format!("[/_{f}/{f} 0 0 0 TZ%AI3_EndEncoding TrueType"));
    }
    out.push("%AI11_BeginTextDocument".into());
    out.push("/AI11TextDocument : /ASCII85Decode ,".into());
    let bytes: Vec<u8> = text_engine_data(frames, origin).chars().map(|c| c as u32 as u8).collect();
    out.extend(ascii85_lines(&bytes));
    out.push(";".into());
    out.push("%AI11_EndTextDocument".into());
    out
}

/// The art item a text frame leaves in its layer: which story and frame it is, then how it blends.
pub fn text_item(index: usize, blend: usize, opacity: f64) -> String {
    [
        "/AI11Text :".to_string(),
        "0 /FreeUndo ,".into(),
        "0 /FrameIndex ,".into(),
        format!("{index} /StoryIndex ,"),
        "2 /TextAntialiasing ,".into(),
        ";".into(),
        "%_/ArtDictionary :".into(),
        format!("%_{} /UnicodeString (AI24 TextStoryRawDataUUID) ,", plain(&uid(7, index as u64))),
        "%_;".into(),
        "%_".into(),
        format!("{blend} {} 0 0 0 Xy", n(opacity)),
        "0 J 0 j 1 w 10 M []0 d".into(),
        "0 XR".into(),
        "0 0 Xd".into(),
        "6 () XW".into(),
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_names_follow_the_makers() {
        use_installed_fonts(false);
        assert_eq!(ps_font_name("Nunito", 800.0, false), "Nunito-ExtraBold");
        assert_eq!(ps_font_name("Nunito", 400.0, true), "Nunito-Italic");
        assert_eq!(ps_font_name("Arial", 700.0, true), "Arial-BoldItalicMT");
        assert_eq!(ps_font_name("Some Font", 300.0, true), "SomeFont-LightItalic");
        assert_eq!(live_font_name("nunito", 500.0, false), "Nunito-Medium");
        assert_eq!(live_font_name("Inter", 400.0, true), "Inter-Italic");
    }

    #[test]
    fn a_font_that_is_not_installed_has_no_name_of_its_own() {
        assert_eq!(fl_text::fonts::installed_ps_name("No Such Font Anywhere", 400.0, false), None);
        assert_eq!(fl_text::fonts::installed_ps_name("", 400.0, false), None);
    }

    #[test]
    fn ascii85_runs_of_zero_are_a_z() {
        assert_eq!(ascii85_lines(&[0, 0, 0, 0]), vec!["%z~>".to_string()]);
        assert_eq!(ascii85_lines(b"Man "), vec!["%9jqo^~>".to_string()]);
    }

    #[test]
    fn ids_have_the_shape_of_a_uuid() {
        let u = uid(7, 0);
        assert_eq!(u.len(), 36);
        assert_eq!(u.matches('-').count(), 4);
    }
}
