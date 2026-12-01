//! Blend modes: the list the panels show, and the edit that sets one on a layer or a folder (`BLEND_MODES` in `src/effects/model.ts`,
//! `setBlend` in `src/effects/edit.ts`).

use serde_json::{json, Value};

use super::*;

/// What a blend edit applies to: a layer or a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target<'a> {
    Layer(&'a str),
    Folder(&'a str),
}

/// `setBlend` on a layer or a folder: normal takes the field away. False when it was already that.
pub fn set_blend(doc: &mut Value, target: Target<'_>, mode: &str) -> bool {
    let holder = match target {
        Target::Layer(id) => doc.get_mut("layers").and_then(Value::as_array_mut).and_then(|a| a.iter_mut().find(|l| l.get("id").and_then(Value::as_str) == Some(id))),
        Target::Folder(id) => doc.get_mut("folders").and_then(|f| f.get_mut(id)),
    };
    let Some(o) = holder else { return false };
    if o.get("blend").and_then(Value::as_str).unwrap_or("normal") == mode {
        return false;
    }
    if mode == "normal" {
        del(o, "blend");
    } else {
        set_val(o, "blend", json!(mode));
    }
    true
}

/// The blend modes, in the order the panels list them: the mode as the document writes it, the plain words first, then the name other apps use,
/// then one sentence on what it is good for (`BLEND_MODES` in `src/effects/model.ts`).
pub const BLEND_MODES: &[(&str, &str, &str, &str)] = &[
    ("normal", "Normal", "Normal", "Covers what is under it, like paint."),
    ("multiply", "Darken like ink", "Multiply", "Mixes like layers of ink. White vanishes and every other colour darkens what is under it. Good for shadows."),
    ("screen", "Lighten like light", "Screen", "Mixes like beams of light. Black vanishes and every other colour lightens what is under it. Good for highlights and mist."),
    ("add", "Glow brighter", "Add", "Adds its colours to what is under it, so overlaps burn towards white. Good for fire, sparks and magic."),
    ("overlay", "Boost contrast", "Overlay", "Darks get darker and lights get lighter where it sits. Good for texture and mood."),
    ("soft-light", "Gentle light", "Soft light", "A softer Boost contrast, like a faint lamp shining on the picture."),
    ("hard-light", "Strong light", "Hard light", "A harsher Boost contrast, like a spotlight."),
    ("darken", "Keep the darker", "Darken", "Shows whichever is darker, this layer or what is under it."),
    ("lighten", "Keep the lighter", "Lighten", "Shows whichever is lighter, this layer or what is under it."),
    ("color-dodge", "Burn bright", "Colour dodge", "Brightens what is under it a lot. Good for shine and glints."),
    ("color-burn", "Burn dark", "Colour burn", "Darkens what is under it a lot, with stronger colour."),
    ("difference", "Invert where it overlaps", "Difference", "Flips colours where it overlaps. White turns things into their negative."),
    ("exclusion", "Softer invert", "Exclusion", "Like Invert where it overlaps, but greyer and gentler."),
    ("hue", "Hue only", "Hue", "Takes this layer's hue (red, blue...) and keeps the shading and strength of what is under it."),
    ("saturation", "Colourfulness only", "Saturation", "Takes how colourful this layer is. Grey makes what is under it grey."),
    ("color", "Colour only", "Colour", "Paints its colour onto the shading under it. Good for tinting a grey drawing."),
    ("linear-dodge", "Glow brighter, plain", "Linear dodge", "Adds its colours to what is under it, like Glow brighter, but see-through parts and edges mix the way Aseprite and Photoshop do. For art made there."),
    ("subtract", "Take away", "Subtract", "Takes its colours away from what is under it, so overlaps go darker and white leaves black. Good for cutting light out."),
    ("divide", "Brighten by dividing", "Divide", "Divides what is under it by its colours, so dark parts of this layer brighten what is under it a lot and white changes nothing."),
    ("luminosity", "Lightness only", "Luminosity", "Takes this layer's light and dark and keeps the colours of what is under it."),
];

/// The plain-words name of a blend mode (`blendInfo(mode).label`); an unknown mode reads as Normal.
pub fn blend_label(mode: &str) -> &'static str {
    BLEND_MODES.iter().find(|b| b.0 == mode).unwrap_or(&BLEND_MODES[0]).1
}
