//! "Start from a colour" (`src/ui/themes/palette.ts`): one picked colour in, a whole palette out. A starting point to tweak, so it aims
//! for something calm, readable and on brand: backgrounds tinted with the colour's hue, words that pass contrast, the colour itself as
//! the accent, and gold for chosen things as always.

use super::colour::{contrast_of, ensure, hex_to_hsl, hsl_to_hex, is_hex};
use super::tokens::{BRAND, BRAND_TOKENS, SNAP_TOKENS, Tokens, derive_tokens, snap_default};
use crate::app::shell::theme::Mode;

const GOLD: &str = "#ffc94a";
const GOLD_TEXT: &str = "#1d1b26";

/// The angle between two hues, 0 to 180.
fn hue_gap(a: f64, b: f64) -> f64 {
    let d = (a - b).abs() % 360.0;
    if d > 180.0 { 360.0 - d } else { d }
}

pub fn palette_from_colour(seed: &str, mode: Mode) -> Tokens {
    let has = is_hex(seed);
    let seed_hex = if has { seed } else { "#9b7bff" };
    let (h, s0, _) = hex_to_hsl(seed_hex);
    // The background tint stays gentle: enough to feel like the colour, never loud. Greys stay grey.
    let s = (s0 * 0.35).max(0.08).min(0.32);
    let dark = mode == Mode::Dark;
    let at = |sat: f64, l: f64| hsl_to_hex(h, sat.min(1.0), l);

    let bg = if dark { at(s * 0.8, 0.1) } else { at(s * 1.1, 0.935) };
    let panel = if dark { at(s * 0.8, 0.14) } else { at(s * 0.7, 0.975) };
    let panel2 = if dark { at(s * 0.8, 0.18) } else { at(s, 0.94) };
    let raised = if dark { at(s * 0.8, 0.22) } else { "#ffffff".to_string() };
    let line = if dark { at(s * 0.8, 0.29) } else { at(s, 0.85) };
    let canvas = if dark { at(s * 0.8, 0.075) } else { at(s, 0.9) };

    let text = ensure(&if dark { at(0.4, 0.94) } else { at(0.3, 0.14) }, &bg, 9.0);
    let fold = |start: String, min: f64| [&panel2, &raised].iter().fold(start, |c, surface| ensure(&c, surface, min));
    let muted = fold(if dark { at(0.2, 0.74) } else { at(0.15, 0.38) }, 5.2);
    // Hints are words too, so they need 4.5 on both panel shades and on buttons and cards.
    let faint = fold(if dark { at(0.15, 0.58) } else { at(0.1, 0.55) }, 4.6);

    // The picked colour is the accent, moved only as far as needed to be readable as a link.
    let (_, seed_s, _) = hex_to_hsl(seed_hex);
    let accent_base = hsl_to_hex(h, seed_s.max(0.35), if dark { 0.7 } else { 0.45 });
    let accent = ensure(&if has && contrast_of(seed, &panel) >= 4.5 { seed.to_string() } else { accent_base }, &panel, 4.6);
    let cel_key = ensure(&accent, &panel2, 3.1);

    // The playhead is whichever brand colour sits furthest round the wheel from the accent.
    let play_base = ["rose", "sky", "peach", "mint"].iter().map(|n| super::tokens::brand(n)).fold(None::<&str>, |a, b| match a {
        Some(a) if hue_gap(hex_to_hsl(b).0, h) <= hue_gap(hex_to_hsl(a).0, h) => Some(a),
        _ => Some(b),
    });
    let playhead = ensure(play_base.unwrap_or("#ff6f91"), &panel2, 3.1);

    let danger = ensure(if dark { "#ff7b7b" } else { "#d64545" }, &panel, 4.5);
    let ok = ensure(if dark { "#4fd1a5" } else { "#2f9e79" }, &panel, 3.1);
    let focus = ensure(if dark { GOLD } else { "#a86200" }, &bg, 3.1);

    let mut core = Tokens::new();
    for n in BRAND_TOKENS {
        core.insert(n.to_string(), super::tokens::brand(n).to_string());
    }
    let _ = BRAND;
    // Snap colours keep to their usual hues, moved only as far as needed to show on this palette's canvas and panels.
    for name in SNAP_TOKENS {
        let v = [&canvas, &panel, &raised].iter().fold(snap_default(mode, name).to_string(), |c, surface| ensure(&c, surface, 3.1));
        core.insert(name.to_string(), v);
    }
    for (k, v) in [
        ("bg", bg),
        ("panel", panel),
        ("panel-2", panel2),
        ("raised", raised),
        ("line", line),
        ("text", text),
        ("muted", muted),
        ("faint", faint),
        ("canvas-bg", canvas),
        ("chosen-bg", GOLD.to_string()),
        ("chosen-fg", GOLD_TEXT.to_string()),
        ("accent", accent),
        ("focus", focus),
        ("danger", danger),
        ("ok", ok),
        ("cel-key", cel_key),
        ("playhead", playhead),
    ] {
        core.insert(k.to_string(), v);
    }
    derive_tokens(&core, mode, None)
}
