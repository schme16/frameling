//! The small kinds a saved preference can be, and the little JavaScript habits reading one needs (`src/ui/prefs.ts` and what it
//! imports: `switcherModel.ts`, `core/units.ts`, `pixel/thick.ts`, the ranges in `core/store.ts`). Each kind has the plain word
//! it is saved as, so the file reads the same in either app.

/// A saved word that is one of a few: reads from the word, writes the word. Anything else is "not one of them".
macro_rules! word_enum {
    ($(#[$m:meta])* $name:ident { $($var:ident = $word:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum $name {
            $($var),+
        }
        impl $name {
            #[allow(dead_code)]
            pub const ALL: &'static [$name] = &[$($name::$var),+];
            pub fn id(self) -> &'static str {
                match self {
                    $($name::$var => $word),+
                }
            }
            #[allow(dead_code)]
            pub fn from_id(s: &str) -> Option<$name> {
                match s {
                    $($word => Some($name::$var),)+
                    _ => None,
                }
            }
        }
    };
}

word_enum!(
    /// The workspace switcher beside the document name: small tabs, one chip with the name, or hidden.
    SwitcherLook { Tabs = "tabs", Chip = "chip", Off = "off" }
);
word_enum!(
    /// How the right side is laid out.
    RightSide { Inspector = "inspector", Rail = "rail", Tabs = "tabs" }
);
word_enum!(
    /// How a floating window looks: a title bar with its name and the tabs in a row under it (only when it holds more than one panel), or one bar with the tabs in it.
    FloatChrome { Compact = "compact", Titled = "titled" }
);
word_enum!(
    /// The tool rail: every tool two wide in groups, or one button per group.
    ToolRail { Two = "two", Stacked = "stacked" }
);
word_enum!(
    /// How big the tool buttons are.
    ToolSize { Small = "small", Medium = "medium", Large = "large" }
);
word_enum!(
    /// Tools that do not work on the layer you are on: left out, or kept and greyed.
    OffLayer { Hide = "hide", Grey = "grey" }
);
word_enum!(
    /// The pair of colours A and B a fresh start and Shift+D give: black and white, or the older dark ink with the theme's highlight.
    StartColours { BlackWhite = "blackWhite", Classic = "classic" }
);
word_enum!(
    /// Theme picking: Basic keeps each mode to its own themes, Advanced lets any theme be either.
    ThemePicking { Basic = "basic", Advanced = "advanced" }
);

/// How sizes are shown (`core/units.ts`): the saved word, the name, and how many decimals.
pub const UNITS: &[(&str, &str, u8)] = &[("px", "Pixels", 0), ("mm", "Millimetres", 1), ("cm", "Centimetres", 2), ("in", "Inches", 2), ("pt", "Points", 1)];
pub const DEFAULT_UNIT: &str = "px";
pub fn is_unit(s: &str) -> bool {
    UNITS.iter().any(|u| u.0 == s)
}

/// How small and how big the interface can be drawn, and the steps the slider takes (`UI_SCALE_RANGE`).
pub const UI_SCALE_MIN: f64 = 0.75;
pub const UI_SCALE_MAX: f64 = 2.0;
pub const UI_SCALE_STEP: f64 = 0.05;
/// Undo steps to keep (`HISTORY_STEPS_RANGE`, `DEFAULT_HISTORY_STEPS`).
pub const HISTORY_MIN: f64 = 20.0;
pub const HISTORY_MAX: f64 = 2000.0;
pub const HISTORY_DEFAULT: f64 = 300.0;
/// Thick pixel outlines (`pixel/thick.ts`).
pub const OUTLINE_MIN: f64 = 1.0;
pub const OUTLINE_MAX: f64 = 16.0;
pub const OUTLINE_DEFAULT: f64 = 2.0;
/// The size of a new pixel layer's squares.
pub const NEW_PIXEL_MIN: f64 = 1.0;
pub const NEW_PIXEL_MAX: f64 = 64.0;
pub const NEW_PIXEL_DEFAULT: f64 = 1.0;

/// `Math.round`: halves go up, even for negatives.
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `Math.min(hi, Math.max(lo, x))`.
pub fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    hi.min(lo.max(x))
}

/// `clampOutline`: a whole number of pixels from 1 to 16, the usual 2 for anything that is not a number.
pub fn clamp_outline(v: Option<f64>) -> f64 {
    let n = v.map(js_round).unwrap_or(OUTLINE_DEFAULT);
    clamp(n, OUTLINE_MIN, OUTLINE_MAX)
}

/// A number in a saved value: a real number, not a string or a boolean. (JSON has no NaN or Infinity to rule out.)
pub fn number(v: &serde_json::Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite())
}

/// JavaScript's white space, which is not quite Rust's: it takes the byte order mark and leaves out the next-line mark.
pub fn js_space(c: char) -> bool {
    matches!(c, '\u{9}'..='\u{d}' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

/// `s.trim()` as JavaScript does it.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(js_space)
}

/// `s.slice(0, n)` with `n` counted in UTF-16 units, as JavaScript counts. A letter that would be cut in half is left out.
pub fn slice_utf16(s: &str, n: usize) -> String {
    let mut units = 0;
    let mut out = String::new();
    for c in s.chars() {
        units += c.len_utf16();
        if units > n {
            break;
        }
        out.push(c);
    }
    out
}

/// `s.length` in UTF-16 units.
pub fn len_utf16(s: &str) -> usize {
    s.encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_the_way_javascript_does() {
        assert_eq!([js_round(0.5), js_round(1.5), js_round(2.5), js_round(-0.5), js_round(-1.5), js_round(55.49999)], [1.0, 2.0, 3.0, 0.0, -1.0, 55.0]);
    }

    #[test]
    fn words_come_and_go() {
        assert_eq!(SwitcherLook::from_id("chip"), Some(SwitcherLook::Chip));
        assert_eq!(SwitcherLook::from_id("Chip"), None);
        assert_eq!(ToolSize::ALL.iter().map(|t| t.id()).collect::<Vec<_>>(), ["small", "medium", "large"]);
    }

    #[test]
    fn slices_by_utf16_units() {
        assert_eq!(slice_utf16("abcdef", 3), "abc");
        assert_eq!(slice_utf16("ééé", 2), "éé");
        assert_eq!(len_utf16("a\u{1f600}"), 3);
        assert_eq!(slice_utf16("a\u{1f600}", 2), "a");
    }

    #[test]
    fn trims_like_javascript() {
        assert_eq!(js_trim("\u{feff} x \u{a0}"), "x");
        assert_eq!(js_trim("\u{85}x"), "\u{85}x");
    }
}
