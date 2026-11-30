//! The fonts: Nunito for the cosy look and Inter for the crisp one, the same files the Electron app loads (see
//! `assets/make-fonts.sh`), one file per weight because egui picks a weight by family. egui's own fonts stay behind
//! them for any letter they lack (accents past Latin, emoji).

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

use super::theme::WEIGHTS;

macro_rules! font_bytes {
    ($name:literal) => {
        include_bytes!(concat!("../../../assets/fonts/", $name, ".ttf")) as &'static [u8]
    };
}

const FILES: &[(&str, &str, &[u8])] = &[
    ("nunito", "400", font_bytes!("nunito-400")),
    ("nunito", "600", font_bytes!("nunito-600")),
    ("nunito", "700", font_bytes!("nunito-700")),
    ("nunito", "800", font_bytes!("nunito-800")),
    ("inter", "400", font_bytes!("inter-400")),
    ("inter", "600", font_bytes!("inter-600")),
    ("inter", "700", font_bytes!("inter-700")),
    ("inter", "800", font_bytes!("inter-800")),
];

/// egui's default fonts plus ours, each weight its own named family (`nunito-700`).
pub fn definitions() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let fallbacks = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (family, weight, bytes) in FILES {
        let name = format!("{family}-{weight}");
        defs.font_data.insert(name.clone(), Arc::new(FontData::from_static(bytes)));
        let mut chain = vec![name.clone()];
        chain.extend(fallbacks.iter().cloned());
        defs.families.insert(FontFamily::Name(name.into()), chain);
    }
    // Plain text with no family picked is Nunito, the default look's.
    if let Some(chain) = defs.families.get(&FontFamily::Name("nunito-400".into())).cloned() {
        defs.families.insert(FontFamily::Proportional, chain);
    }
    debug_assert!(WEIGHTS.len() * 2 == FILES.len());
    defs
}

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(definitions());
}
