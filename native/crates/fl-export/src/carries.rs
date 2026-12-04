//! What each export format keeps, in one table, so the Export window can say it before anyone exports and list what in this drawing
//! will be turned into pictures or left out (`src/export/carries.ts` and the `carry` rows of `builtin.ts`). Pure.

use fl_doc::jv::{list, s, truthy};
use serde_json::Value;

/// A thing a drawing can hold that some formats can't carry exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    Text,
    Particles,
    Tint,
    Blend,
    Effects,
    Clip,
    Mask,
    Folders,
    Bones,
    GradientAlpha,
    GradientAngular,
    GradientDiamond,
    Trim,
    Grain,
}

impl Feature {
    pub fn words(self) -> &'static str {
        match self {
            Feature::Text => "text",
            Feature::Particles => "particles",
            Feature::Tint => "colour wash on symbols",
            Feature::Blend => "blend modes",
            Feature::Effects => "effects",
            Feature::Clip => "clipping",
            Feature::Mask => "masks",
            Feature::Folders => "layer folders",
            Feature::Bones => "bent (boned) drawings",
            Feature::GradientAlpha => "see-through colours inside gradients",
            Feature::GradientAngular => "angular gradients (a plain colour instead)",
            Feature::GradientDiamond => "diamond gradients (a plain colour instead)",
            Feature::Trim => "lines that draw themselves",
            Feature::Grain => "chalk and charcoal brush grain",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carry {
    Kept,
    Shapes,
    Picture,
    Out,
}

/// What a format keeps.
pub struct FormatCarry {
    pub summary: &'static str,
    pub rows: &'static [(Feature, Carry)],
    pub native_effects: &'static [&'static str],
    pub help: Option<&'static str>,
}

const PICTURES: &str = "Everything looks exactly as it does on the canvas: each frame is a finished picture.";

use Carry::*;
use Feature::*;

const NO_ROWS: &[(Feature, Carry)] = &[];

pub fn carry_of(format: &str) -> FormatCarry {
    let plain = |summary: &'static str, help: Option<&'static str>| FormatCarry { summary, rows: NO_ROWS, native_effects: &[], help };
    match format {
        "mp4" | "webm" => plain(PICTURES, Some("export-video-gif-apng")),
        "gif" => plain("Everything looks exactly as it does on the canvas: each frame is a finished picture. GIF has only 256 colours and hard see-through edges.", Some("export-video-gif-apng")),
        "apng" => plain(PICTURES, Some("export-video-gif-apng")),
        "jpeg" => plain("Everything looks exactly as it does on the canvas: each frame is a finished picture. JPEG has no see-through, and it changes colours very slightly to keep the file small.", Some("export-jpeg-webp-contact")),
        "webp" => plain("Everything looks exactly as it does on the canvas: each frame is a finished picture. Frames that repeat are stored once.", Some("export-jpeg-webp-contact")),
        "svg" => FormatCarry {
            summary: "This frame as vector shapes, with text, blend modes, masks, clipping, colour wash and most effects kept, inside symbols too.",
            rows: &[(Effects, Kept), (Bones, Picture), (Grain, Shapes), (GradientAngular, Shapes), (GradientDiamond, Shapes)],
            native_effects: &["blur", "shadow", "adjust", "glow", "outline"],
            help: Some("export-svg"),
        },
        "lottie" => FormatCarry {
            summary: "Shapes, symbols, tweens, lines that draw themselves, the camera, blend modes, masks, clipping and colour wash stay vector, inside symbols too. Text becomes letter shapes (no fonts needed). Particles become little shapes, one per particle.",
            rows: &[(Text, Shapes), (Particles, Shapes), (Effects, Picture), (Bones, Kept), (Trim, Kept), (Grain, Shapes), (GradientAngular, Out), (GradientDiamond, Out)],
            native_effects: &["blur", "shadow"],
            help: Some("export-lottie"),
        },
        "svganim" => FormatCarry {
            summary: "Shapes, symbols, tweens, lines that draw themselves, the camera, text, particles, blend modes, masks, clipping, colour wash and most effects stay vector, inside symbols too.",
            rows: &[(Effects, Kept), (Bones, Picture), (Trim, Kept), (Grain, Shapes), (GradientAngular, Shapes), (GradientDiamond, Shapes)],
            native_effects: &["blur", "shadow", "adjust", "glow", "outline"],
            help: Some("export-svg-animated"),
        },
        "psd" => FormatCarry {
            summary: "This frame with every layer kept: names, blend modes, opacity, folders and clipping. Effects are baked into the layer pixels.",
            rows: &[(Text, Picture), (Particles, Picture), (Effects, Picture), (Mask, Kept), (Folders, Kept)],
            native_effects: &[],
            help: None,
        },
        "pdf" => FormatCarry {
            summary: "Sharp vector shapes with your layers as PDF layers. Text becomes letter outlines and colour wash recolours the shapes. Layers with effects, clipping, masks or bending (or holding a symbol with them inside) become pictures.",
            rows: &[(Text, Shapes), (Effects, Picture), (Clip, Picture), (Mask, Picture), (Bones, Picture), (Folders, Kept), (Grain, Shapes), (GradientAngular, Shapes), (GradientDiamond, Shapes)],
            native_effects: &[],
            help: None,
        },
        "ai" => FormatCarry {
            summary: "Opens in Illustrator as its own file: your layers and folders as real layers, shapes, gradients and text editable (Illustrator needs the text's font installed, or it shows another one). Layers with effects, clipping, masks or bending (or holding a symbol with them inside) become pictures.",
            rows: &[(Effects, Picture), (Clip, Picture), (Mask, Picture), (Bones, Picture), (Folders, Kept), (Grain, Shapes), (GradientAngular, Shapes), (GradientDiamond, Shapes)],
            native_effects: &[],
            help: None,
        },
        "icons" | "favicon" => plain("The frame you are looking at, drawn fresh at each size so small icons stay sharp.", Some("export-icons-favicon")),
        "stickers" => plain("Each frame drawn fresh at the size each app asks for, one picture per frame.", Some("export-stickers")),
        "contact" => plain("Every frame as a small picture on one page, numbered, with the name of the drawing on top.", Some("export-jpeg-webp-contact")),
        "sheet" => plain(PICTURES, Some("export-sprite-sheets")),
        _ => plain(PICTURES, None),
    }
}

/// What a drawing uses that some formats can't carry exactly. Effects are listed by kind.
#[derive(Default, Debug)]
pub struct DocFeatures {
    pub features: Vec<Feature>,
    /// Effects on layers and folders.
    pub effect_kinds: Vec<String>,
    /// Effects on single shapes (said separately, since a format that has layer effects can still lack these).
    pub shape_effect_kinds: Vec<String>,
    /// Chalk or charcoal lines drawn on paper (Paper tooth).
    pub tooth: bool,
}

impl DocFeatures {
    pub fn has(&self, f: Feature) -> bool {
        self.features.contains(&f)
    }

    fn add(&mut self, f: Feature) {
        if !self.features.contains(&f) {
            self.features.push(f);
        }
    }
}

fn push_unique(v: &mut Vec<String>, k: &str) {
    if !v.iter().any(|x| x == k) {
        v.push(k.to_string());
    }
}

fn effect_on(e: &Value) -> bool {
    e.get("on") != Some(&Value::Bool(false))
}

pub fn doc_features(doc: &Value) -> DocFeatures {
    let mut out = DocFeatures::default();
    let mut layers: Vec<&Value> = list(doc, "layers").iter().collect();
    if let Some(syms) = doc.get("symbols").and_then(Value::as_object) {
        for sym in syms.values() {
            layers.extend(list(sym, "layers").iter());
        }
    }
    for l in layers {
        if s(l, "blend").is_some_and(|b| !b.is_empty() && b != "normal") {
            out.add(Blend);
        }
        for e in list(l, "effects") {
            if effect_on(e) {
                push_unique(&mut out.effect_kinds, s(e, "kind").unwrap_or(""));
            }
        }
        if truthy(l.get("clipToBelow")) {
            out.add(Clip);
        }
        // A mask that is switched off cuts nothing, so no format needs to carry it.
        if truthy(l.get("mask")) && truthy(l.get("visible")) {
            out.add(Mask);
        }
        if truthy(l.get("folder")) {
            out.add(Folders);
        }
        if truthy(l.get("bind")) {
            out.add(Bones);
        }
    }
    if let Some(fs) = doc.get("folders").and_then(Value::as_object) {
        for f in fs.values() {
            for e in list(f, "effects") {
                if effect_on(e) {
                    push_unique(&mut out.effect_kinds, s(e, "kind").unwrap_or(""));
                }
            }
        }
    }
    if let Some(ds) = doc.get("drawings").and_then(Value::as_object) {
        for d in ds.values() {
            let d = fl_format::packed::resolve(d);
            let d = &*d;
            if s(d, "kind") != Some("vector") {
                continue;
            }
            for sh in list(d, "shapes") {
                for e in list(sh, "effects") {
                    if effect_on(e) {
                        push_unique(&mut out.shape_effect_kinds, s(e, "kind").unwrap_or(""));
                    }
                }
                let ty = s(sh, "type").unwrap_or("");
                if fl_doc::trim_tween::trim_of(sh).and_then(|t| serde_json::from_value::<fl_format::types::Trim>(t.clone()).ok()).is_some_and(|t| fl_geom::trim::trim_active(Some(&t))) {
                    out.add(Trim);
                }
                if ty == "stroke" {
                    if let Ok(st) = serde_json::from_value::<fl_format::types::StrokeShape>(sh.clone()) {
                        if fl_geom::tip::is_grainy(&st.brush) {
                            if fl_geom::tips::on_paper(&st) {
                                out.tooth = true;
                            } else {
                                out.add(Grain);
                            }
                        }
                    }
                }
                match ty {
                    "text" => out.add(Text),
                    "particles" => out.add(Particles),
                    "instance" => {
                        if sh.get("tint").is_some_and(|t| fl_doc::jv::f_or(t, "amount", 0.0) > 0.0) {
                            out.add(Tint);
                        }
                    }
                    "fill" | "path" => {
                        let grads: Vec<Option<&Value>> = if ty == "fill" { vec![sh.get("gradient")] } else { vec![sh.get("fillGradient"), sh.get("strokeGradient")] };
                        let grads: Vec<&Value> = grads.into_iter().flatten().filter(|g| g.is_object()).collect();
                        let alpha = |c: &str| c.len() == 9 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit()) && !c[7..].eq_ignore_ascii_case("ff");
                        if grads.iter().any(|g| list(g, "stops").iter().any(|st| alpha(s(st, "color").unwrap_or("")))) {
                            out.add(GradientAlpha);
                        }
                        if grads.iter().any(|g| s(g, "kind") == Some("angular")) {
                            out.add(GradientAngular);
                        }
                        if grads.iter().any(|g| s(g, "kind") == Some("diamond")) {
                            out.add(GradientDiamond);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    if !out.effect_kinds.is_empty() || !out.shape_effect_kinds.is_empty() {
        out.add(Effects);
    }
    out
}

/// The plain name of an effect kind, lower case (`effectInfo(kind).label.toLowerCase()`).
pub fn effect_word(kind: &str) -> String {
    match kind {
        "blur" => "soften",
        "glow" => "glow",
        "shadow" => "shadow",
        "adjust" => "colour adjust",
        "outline" => "outline",
        "pixelate" => "pixelate",
        "grain" => "film grain",
        "wave" => "wave",
        "fringe" => "colour fringe",
        "vignette" => "dark corners",
        "motionblur" => "motion blur",
        "tooth" => "paper tooth",
        other => other,
    }
    .to_string()
}

fn join_words(xs: &[String]) -> String {
    if xs.len() < 2 {
        return xs.join("");
    }
    format!("{} and {}", xs[..xs.len() - 1].join(", "), xs[xs.len() - 1])
}

pub const ANGULAR_NOTE: &str = "Angular gradients are made of 90 thin wedges here, each one plain colour. They look the same, and the file comes out bigger.";
pub const DIAMOND_NOTE: &str = "Diamond gradients are made of four straight gradients here, one in each quarter. They look the same, and the file comes out a little bigger.";
pub const GRAIN_NOTE: &str = "Chalk and charcoal grain stays vector, made of thousands of tiny shapes. It looks the same, and the file comes out bigger.";
pub const TOOTH_NOTE: &str = "Chalk and charcoal that catch on paper come out as tiny shapes here. They stay sharp at any size, but the texture is not the same as on the canvas, and the file comes out bigger.";

/// Does this drawing have effects a format has no version of, so they'd become pictures there?
pub fn bakes_effects(found: &DocFeatures, format: &str) -> bool {
    let c = carry_of(format);
    c.rows.iter().any(|r| *r == (Effects, Picture)) && (found.effect_kinds.iter().any(|k| !c.native_effects.contains(&k.as_str())) || !found.shape_effect_kinds.is_empty())
}

/// Does this drawing have Soften or Shadow, which Lottie can do itself but not every player draws?
pub fn has_soft_or_shadow(found: &DocFeatures) -> bool {
    found.effect_kinds.iter().any(|k| k == "blur" || k == "shadow")
}

/// Plain-words lines about what in this drawing won't come across as it is, for this format. Empty = all of it.
pub fn carry_warnings(found: &DocFeatures, format: &str) -> Vec<String> {
    let c = carry_of(format);
    let row = |f: Feature| c.rows.iter().find(|r| r.0 == f).map(|r| r.1);
    if c.rows.is_empty() {
        return vec![];
    }
    let mut out: Vec<String> = Vec::new();
    let (mut pictures, mut left): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for f in &found.features {
        if *f == Effects {
            continue;
        }
        match row(*f) {
            Some(Picture) => pictures.push(f.words().into()),
            Some(Out) => left.push(f.words().into()),
            _ => {}
        }
    }
    if found.has(Effects) {
        let other: Vec<String> = found.effect_kinds.iter().filter(|k| !c.native_effects.contains(&k.as_str())).map(|k| effect_word(k)).collect();
        let how = row(Effects).unwrap_or(Kept);
        if how == Picture && !other.is_empty() {
            pictures.push(format!("layers with {}", join_words(&other)));
        } else if how == Kept && !other.is_empty() {
            left.push(join_words(&other));
        }
    }
    if !found.shape_effect_kinds.is_empty() {
        let how = row(Effects).unwrap_or(Kept);
        let all: Vec<String> = found.shape_effect_kinds.iter().map(|k| effect_word(k)).collect();
        let other: Vec<String> = found.shape_effect_kinds.iter().filter(|k| !c.native_effects.contains(&k.as_str()) && !(k.as_str() == "tooth" && found.tooth && row(Grain) == Some(Shapes))).map(|k| effect_word(k)).collect();
        if how == Picture {
            pictures.push(format!("layers with a shape that has {}", join_words(&all)));
        } else if !other.is_empty() {
            left.push(format!("{} on single shapes", join_words(&other)));
        }
    }
    if found.has(GradientAngular) && row(GradientAngular) == Some(Shapes) {
        out.push(ANGULAR_NOTE.into());
    }
    if found.has(GradientDiamond) && row(GradientDiamond) == Some(Shapes) {
        out.push(DIAMOND_NOTE.into());
    }
    if found.has(Grain) && row(Grain) == Some(Shapes) {
        out.push(GRAIN_NOTE.into());
    }
    if found.tooth && row(Grain) == Some(Shapes) && row(Effects) != Some(Picture) {
        out.push(TOOTH_NOTE.into());
    }
    if !pictures.is_empty() {
        out.push(format!("Turned into pictures here: {}.", join_words(&pictures)));
    }
    if !left.is_empty() {
        out.push(format!("Left out here: {}.", join_words(&left)));
    }
    out
}

/// `flowExtrasWords`: the newer parts of the clip flow in words ("inputs, checks on arrows and Any clip arrows"), or "" when it uses none.
pub fn flow_extras_words(doc: &Value) -> String {
    let (inputs, conditions, any, blend) = fl_doc::flow::flow_extras(doc);
    let parts: Vec<&str> = [(inputs, "inputs"), (conditions, "checks on arrows"), (any, "Any clip arrows"), (blend, "fade times")].into_iter().filter(|p| p.0).map(|p| p.1).collect();
    if parts.len() < 2 {
        return parts.join("");
    }
    format!("{} and {}", parts[..parts.len() - 1].join(", "), parts[parts.len() - 1])
}

/// What an export says about the clip flow's newer parts (`flowExportNotes`), where `target` is `godot`, `interactives` or `other`.
/// Empty when the flow uses none.
pub fn flow_export_notes(doc: &Value, target: &str) -> Vec<String> {
    let words = flow_extras_words(doc);
    if words.is_empty() {
        return Vec::new();
    }
    let mut notes: Vec<String> = Vec::new();
    match target {
        "godot" => {
            notes.push(format!("The clip flow's {words} come along in the flow script. Set an input from your game with set_flow_input(\"speed\", 0.7)."));
            if fl_doc::flow::flow_extras(doc).3 {
                notes.push("Fades: Godot sprites cannot mix two clips, so the script fades a copy of the old clip out over the new one. It is a cross fade, and the old clip holds still while it goes.".into());
            }
        }
        "interactives" => notes.push(format!("The clip flow's {words} are written into the package for Interactives to read. Frameling cannot check what your version of Interactives does with them.")),
        _ => notes.push(format!("This clip flow has {words}. They only go out with a Godot sprite sheet or an Interactives package: this format has no clip flow, so the clips come out without them.")),
    }
    notes.extend(fl_doc::flow::flow_problems(doc));
    notes
}

/// `carryWarnings` as the Export window shows it: what the clip flow can't take along (a Godot sheet and an Interactives package say
/// so themselves), then the lines about what in this drawing won't come across as it is.
pub fn carry_lines(doc: &Value, found: &DocFeatures, format: &str) -> Vec<String> {
    let mut out = if format == "interactives" || format == "sheet" { Vec::new() } else { flow_export_notes(doc, "other") };
    out.extend(carry_warnings(found, format));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_blur_on_a_layer_turns_into_a_picture_in_a_pdf_and_stays_in_lottie() {
        let doc = json!({"layers": [{"blend": "multiply", "effects": [{"kind": "blur"}, {"kind": "glow"}], "visible": true}], "drawings": {}});
        let found = doc_features(&doc);
        assert!(found.has(Blend) && found.has(Effects));
        assert_eq!(carry_warnings(&found, "pdf"), vec!["Turned into pictures here: layers with soften and glow.".to_string()]);
        assert!(carry_warnings(&found, "lottie").iter().any(|w| w.contains("layers with glow")));
    }

    #[test]
    fn pictures_of_frames_carry_everything() {
        let found = doc_features(&json!({"layers": [{"mask": "show", "visible": true}], "drawings": {}}));
        assert!(carry_warnings(&found, "gif").is_empty());
        assert!(found.has(Mask));
    }
}
