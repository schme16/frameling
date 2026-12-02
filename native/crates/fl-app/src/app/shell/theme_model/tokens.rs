//! The colour tokens a theme covers, what each is called for people, and how the automatic ones are worked out
//! (`src/ui/themes/tokens.ts`). A theme stores a value for every token. The core ones are what a person might change; the derived ones
//! (a softer line, a hover shade, shadows) are worked out from them again when the colours they lean on change.

use std::collections::HashMap;

use super::colour::{alpha, ensure, hex_to_hsl, hsl_to_hex, mix};
use crate::app::shell::theme::Mode;

pub type Tokens = HashMap<String, String>;

pub const CORE_TOKENS: [&str; 17] = ["bg", "panel", "panel-2", "raised", "line", "text", "muted", "faint", "canvas-bg", "chosen-bg", "chosen-fg", "accent", "focus", "danger", "ok", "cel-key", "playhead"];
pub const BRAND_TOKENS: [&str; 5] = ["peach", "rose", "grape", "sky", "mint"];
pub const SNAP_TOKENS: [&str; 12] = ["snap-page", "snap-centre", "snap-guides", "snap-grid", "snap-points", "snap-shapes", "snap-spacing", "snap-perspective", "snap-plugins", "snap-cells", "snap-angles", "snap-artboards"];
pub const DERIVED_TOKENS: [&str; 15] = ["line-soft", "hover-bg", "peach-soft", "cel", "cel-hold", "sunny", "sunny-deep", "stage-shadow", "shadow", "shadow-small", "tip-bg", "tip-fg", "tip-soft", "tip-line", "tip-link"];

/// Every token a theme has a value for, in the order the Electron app lists them.
pub fn all_tokens() -> Vec<&'static str> {
    CORE_TOKENS.iter().chain(BRAND_TOKENS.iter()).chain(SNAP_TOKENS.iter()).chain(DERIVED_TOKENS.iter()).copied().collect()
}

pub fn is_shadow_token(name: &str) -> bool {
    matches!(name, "stage-shadow" | "shadow" | "shadow-small")
}

pub const BRAND: [(&str, &str); 5] = [("peach", "#ff9e6d"), ("rose", "#ff6f91"), ("grape", "#9b7bff"), ("sky", "#5ab8ff"), ("mint", "#4fd1a5")];

pub fn brand(name: &str) -> &'static str {
    BRAND.iter().find(|(k, _)| *k == name).map(|(_, v)| *v).unwrap_or("#000000")
}

/// What the snap colours start as: the dark set reads 3:1 on every dark theme's surfaces, the light set on every light theme's.
const SNAP_DARK: [&str; 12] = ["#0e9a8c", "#4d88e8", "#d757c2", "#798aa5", "#7d9420", "#e45b72", "#d1700a", "#9873ef", "#1a9cc8", "#798aa5", "#aa8400", "#2f9d44"];
const SNAP_LIGHT: [&str; 12] = ["#00695f", "#1c4fb8", "#9c1488", "#4a5870", "#4f6200", "#b01f3e", "#9a4a00", "#5a30b8", "#0b6a8c", "#4a5870", "#6b5000", "#1a6b2a"];

pub fn snap_default(mode: Mode, name: &str) -> &'static str {
    let i = SNAP_TOKENS.iter().position(|t| *t == name).unwrap_or(0);
    if mode == Mode::Dark { SNAP_DARK[i] } else { SNAP_LIGHT[i] }
}

/// When a theme changes between dark and light, snap colours still on the old mode's default move to the new mode's.
pub fn switch_snap_mode(tokens: &Tokens, from: Mode, to: Mode) -> Tokens {
    let mut out = tokens.clone();
    if from == to {
        return out;
    }
    for name in SNAP_TOKENS {
        if out.get(name).is_some_and(|v| v.eq_ignore_ascii_case(snap_default(from, name))) {
            out.insert(name.to_string(), snap_default(to, name).to_string());
        }
    }
    out
}

/// How much of the raised colour a tooltip keeps, how much of its border is accent, how much of the link is accent, the bar for its words.
pub const TIP_SURFACE: f64 = 0.86;
pub const TIP_ACCENT: f64 = 0.45;
pub const TIP_LINK: f64 = 0.55;
pub const TIP_WORDS_MIN: f64 = 4.5;

fn g<'a>(t: &'a Tokens, k: &str) -> &'a str {
    t.get(k).map(String::as_str).unwrap_or("")
}

struct Derived {
    name: &'static str,
    deps: &'static [&'static str],
    make: fn(&Tokens, Mode) -> String,
}

fn dark(m: Mode) -> bool {
    m == Mode::Dark
}

fn shadow(t: &Tokens, m: Mode, y: u32, blur: u32, dark_a: f64, light_a: f64) -> String {
    format!("0 {y}px {blur}px {}", alpha(if dark(m) { "#000000" } else { g(t, "text") }, if dark(m) { dark_a } else { light_a }))
}

/// How each derived token is worked out and which tokens it leans on. The order matters: the tooltip words lean on the tooltip fill.
static DERIVED: [Derived; 15] = [
    Derived { name: "line-soft", deps: &["line", "panel"], make: |t, _| mix(g(t, "line"), g(t, "panel"), 0.5) },
    Derived { name: "hover-bg", deps: &["raised", "line", "panel-2"], make: |t, m| if dark(m) { mix(g(t, "raised"), g(t, "line"), 0.7) } else { mix(g(t, "panel-2"), g(t, "line"), 0.5) } },
    Derived { name: "peach-soft", deps: &["peach", "panel"], make: |t, _| mix(g(t, "peach"), g(t, "panel"), 0.14) },
    Derived { name: "cel", deps: &["cel-key", "panel-2"], make: |t, m| mix(g(t, "cel-key"), g(t, "panel-2"), if dark(m) { 0.55 } else { 0.45 }) },
    Derived { name: "cel-hold", deps: &["cel-key", "panel-2"], make: |t, m| mix(g(t, "cel-key"), g(t, "panel-2"), if dark(m) { 0.3 } else { 0.22 }) },
    Derived { name: "sunny", deps: &["chosen-bg"], make: |t, _| g(t, "chosen-bg").to_string() },
    Derived {
        name: "sunny-deep",
        deps: &["chosen-bg"],
        make: |t, _| {
            let (h, s, l) = hex_to_hsl(g(t, "chosen-bg"));
            hsl_to_hex(h, s * 0.92, l - 0.11)
        },
    },
    Derived { name: "tip-bg", deps: &["raised", "text"], make: |t, _| mix(g(t, "raised"), g(t, "text"), TIP_SURFACE) },
    Derived { name: "tip-fg", deps: &["text", "raised", "tip-bg"], make: |t, _| ensure(g(t, "text"), g(t, "tip-bg"), TIP_WORDS_MIN) },
    Derived { name: "tip-soft", deps: &["muted", "raised", "text", "tip-bg"], make: |t, _| ensure(g(t, "muted"), g(t, "tip-bg"), TIP_WORDS_MIN) },
    Derived { name: "tip-line", deps: &["accent", "line"], make: |t, _| mix(g(t, "accent"), g(t, "line"), TIP_ACCENT) },
    Derived { name: "tip-link", deps: &["accent", "tip-fg", "tip-bg"], make: |t, _| ensure(&mix(g(t, "accent"), g(t, "tip-fg"), TIP_LINK), g(t, "tip-bg"), TIP_WORDS_MIN) },
    Derived { name: "stage-shadow", deps: &["text"], make: |t, m| shadow(t, m, 6, 30, 0.45, 0.18) },
    Derived { name: "shadow", deps: &["text"], make: |t, m| shadow(t, m, 8, 28, 0.35, 0.16) },
    Derived { name: "shadow-small", deps: &["text"], make: |t, m| shadow(t, m, 2, 8, 0.25, 0.12) },
];

/// Fills in the derived tokens. With `changed` (the core tokens just edited) only the ones that lean on those are worked out again;
/// without it, all of them are.
pub fn derive_tokens(tokens: &Tokens, mode: Mode, changed: Option<&[&str]>) -> Tokens {
    let mut out = tokens.clone();
    for d in DERIVED.iter() {
        if let Some(touched) = changed {
            if !d.deps.iter().any(|x| touched.contains(x)) {
                continue;
            }
        }
        let v = (d.make)(&out, mode);
        out.insert(d.name.to_string(), v);
    }
    out
}

// ---------------------------------------------------------------- what the editor shows

pub struct EditorGroup {
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}

pub struct EditorControl {
    pub token: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub group: &'static str,
}

pub static EDITOR_GROUPS: [EditorGroup; 8] = [
    EditorGroup { id: "background", label: "Background", hint: "The colour behind everything." },
    EditorGroup { id: "panels", label: "Panels", hint: "The boxes that hold tools, layers and the timeline." },
    EditorGroup { id: "text", label: "Text", hint: "Words and labels." },
    EditorGroup { id: "accent", label: "Accent and chosen", hint: "The colour of whatever you have chosen: the tool, the tab, a switch that is on." },
    EditorGroup { id: "timeline", label: "Timeline", hint: "Frames and the playhead." },
    EditorGroup { id: "canvas", label: "Canvas surround", hint: "The area around your drawing." },
    EditorGroup { id: "messages", label: "Messages", hint: "Warnings and good news." },
    EditorGroup { id: "snapping", label: "Snapping", hint: "The line you see, and the dot in the \"Snapped to\" note, when a shape lands on something. One colour for each." },
];

const fn ctl(token: &'static str, label: &'static str, hint: &'static str, group: &'static str) -> EditorControl {
    EditorControl { token, label, hint, group }
}

pub static EDITOR_CONTROLS: [EditorControl; 17] = [
    ctl("bg", "App background", "Behind the panels and the top bar.", "background"),
    ctl("panel", "Panel", "The main colour of panels and dialogs.", "panels"),
    ctl("panel-2", "Panel, second shade", "Headers, wells and the timeline strip.", "panels"),
    ctl("raised", "Buttons and cards", "Things that sit on top of a panel.", "panels"),
    ctl("line", "Borders", "The thin lines between things.", "panels"),
    ctl("text", "Main text", "Most of the words you read.", "text"),
    ctl("muted", "Softer text", "Descriptions and small labels.", "text"),
    ctl("faint", "Hints", "Placeholders and switched-off things.", "text"),
    ctl("chosen-bg", "Chosen colour", "Picked tabs, tools and switches. Gold in the house themes, a colour from the theme in most of the others.", "accent"),
    ctl("chosen-fg", "Text on the chosen colour", "Keep it dark so it reads on the chosen colour.", "accent"),
    ctl("accent", "Links and highlights", "Links, the lit row in a drop-down list and small touches. Each theme has its own.", "accent"),
    ctl("focus", "Keyboard focus ring", "The outline that shows where the keyboard is.", "accent"),
    ctl("cel-key", "Frames", "Drawn frames on the timeline.", "timeline"),
    ctl("playhead", "Playhead", "The line that shows where you are.", "timeline"),
    ctl("canvas-bg", "Around the drawing", "The colour you see past the edge of the page.", "canvas"),
    ctl("danger", "Warning", "Delete buttons and problems.", "messages"),
    ctl("ok", "Good news", "Things that worked.", "messages"),
];

/// The snap colours, in the editor's Snapping group (a theme does not need to change them).
pub static SNAP_CONTROLS: [EditorControl; 12] = [
    ctl("snap-page", "Page edges", "The border of the page.", "snapping"),
    ctl("snap-centre", "Page middle", "The middle of the page, across and down.", "snapping"),
    ctl("snap-guides", "Guides", "Guide lines from the rulers.", "snapping"),
    ctl("snap-grid", "Grid", "The square or isometric grid.", "snapping"),
    ctl("snap-points", "Line ends and points", "The end of another line, or a point of another path.", "snapping"),
    ctl("snap-shapes", "Other shapes", "Edges and middles of other shapes.", "snapping"),
    ctl("snap-spacing", "Equal gaps", "The bars and sizes of a gap. The number on them is black or white to suit.", "snapping"),
    ctl("snap-perspective", "Perspective lines", "Lines that follow a vanishing point.", "snapping"),
    ctl("snap-plugins", "Plugin guides", "Lines and boxes a plugin draws as a guide.", "snapping"),
    ctl("snap-cells", "Pixel cells", "Whole pixels on a pixel layer.", "snapping"),
    ctl("snap-angles", "Angle steps", "Shift turns lines to neat angles.", "snapping"),
    ctl("snap-artboards", "Other artboards", "The edges and middles of other artboards.", "snapping"),
];

/// Every control in the order the editor lists them within a group: the colours, then the snap colours.
pub fn controls_in(group: &str) -> impl Iterator<Item = &'static EditorControl> + '_ {
    EDITOR_CONTROLS.iter().chain(SNAP_CONTROLS.iter()).filter(move |c| c.group == group)
}

/// A plain name for a token, for messages.
pub fn token_label(token: &str) -> String {
    if let Some(c) = EDITOR_CONTROLS.iter().find(|c| c.token == token) {
        return c.label.to_string();
    }
    match SNAP_CONTROLS.iter().find(|c| c.token == token) {
        Some(s) => format!("{} snap colour", s.label),
        None => token.to_string(),
    }
}

pub const ALL_TOKENS_LEN: usize = CORE_TOKENS.len() + BRAND_TOKENS.len() + SNAP_TOKENS.len() + DERIVED_TOKENS.len();
