//! The fonts: Nunito for the cosy look and Inter for the crisp one, the same files the Electron app loads (see
//! `assets/make-fonts.sh`), one file per weight because egui picks a weight by family. egui's own fonts stay behind
//! them for any letter they lack (accents past Latin, emoji). Scripts those lack (Japanese, Chinese, Korean, Arabic, Hebrew, Thai,
//! Devanagari) come from the computer's own fonts: `Fallbacks` looks them up on a thread after the first frame and the shell adds
//! them behind everything else when they are ready, so the first frame never waits and a letter in Nunito or Inter never changes.

use std::sync::{mpsc, Arc};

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
    definitions_with(&[])
}

/// The same, with the computer's own fonts for the scripts ours lack added behind every family.
pub fn definitions_with(extra: &[Found]) -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let mut extra_names = Vec::new();
    for (i, f) in extra.iter().enumerate() {
        let name = format!("system-{i}-{}", f.family);
        let blob: egui::epaint::text::Blob = Arc::new(f.bytes.clone());
        defs.font_data.insert(name.clone(), Arc::new(FontData::from_blob(blob, f.index)));
        extra_names.push(name);
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        if let Some(chain) = defs.families.get_mut(&family) {
            chain.extend(extra_names.iter().cloned());
        }
    }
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

pub use fl_text::interface_fonts::Found;

/// The look-up for the computer's fonts: starts on its own thread the first time it is asked, hands the answer over once.
#[derive(Default)]
pub struct Fallbacks {
    rx: Option<mpsc::Receiver<Vec<Found>>>,
    started: bool,
    /// How long the look-up took on its thread, once it is done (for the log and the start-up numbers).
    pub took: Option<std::time::Duration>,
}

impl Fallbacks {
    /// The look-up is under way and has not been installed yet.
    pub fn pending(&self) -> bool {
        !cfg!(test) && (!self.started && std::env::var_os("FRAMELING_NO_UI_FALLBACK").is_none() || self.rx.is_some())
    }

    /// Called every frame: starts the look-up on the first call, and installs the fonts on the frame they are ready.
    /// Returns true on that frame.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        if !self.started {
            self.started = true;
            if std::env::var_os("FRAMELING_NO_UI_FALLBACK").is_some() {
                return false;
            }
            let (tx, rx) = mpsc::channel();
            let repaint = ctx.clone();
            let _ = std::thread::Builder::new().name("ui-fallback-fonts".into()).spawn(move || {
                let t = std::time::Instant::now();
                let found = fl_text::interface_fonts::find(&fl_text::interface_fonts::order_for(&fl_text::interface_fonts::system_language()));
                if std::env::var_os("FRAMELING_LOG_FONTS").is_some() {
                    eprintln!("ui fallback fonts: {} found in {:?}: {}", found.len(), t.elapsed(), found.iter().map(|f| format!("{} ({})", f.family, f.want.name)).collect::<Vec<_>>().join(", "));
                }
                let _ = tx.send(found);
                repaint.request_repaint();
            });
            self.rx = Some(rx);
        }
        let Some(rx) = &self.rx else { return false };
        match rx.try_recv() {
            Ok(found) => {
                self.rx = None;
                if !found.is_empty() {
                    let t = std::time::Instant::now();
                    ctx.set_fonts(definitions_with(&found));
                    self.took = Some(t.elapsed());
                    if std::env::var_os("FRAMELING_LOG_FONTS").is_some() {
                        eprintln!("ui fallback fonts: set_fonts took {:?}", t.elapsed());
                    }
                }
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.rx = None;
                false
            }
        }
    }
}
