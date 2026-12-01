//! Which file is a topic's picture or clip (`src/ui/help/media.tsx`, the naming half), and where the files live on the disk.
//!
//! Every picture and clip exists twice, once for each mode: a topic names `select.png` and the files are `select-dark.png` and
//! `select-light.png` (a clip's poster follows: `tour-dark-poster.png`).

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpMode {
    Dark,
    Light,
}

impl HelpMode {
    pub fn word(self) -> &'static str {
        match self {
            HelpMode::Dark => "dark",
            HelpMode::Light => "light",
        }
    }
}

#[cfg(test)]
pub const HELP_MODES: [HelpMode; 2] = [HelpMode::Dark, HelpMode::Light];

/// The file for one mode: `x.png` becomes `x-dark.png`, `x.mp4` becomes `x-light.mp4`.
pub fn mode_file(media: &str, mode: HelpMode) -> String {
    match extension_start(media) {
        Some(dot) => format!("{}-{}{}", &media[..dot], mode.word(), &media[dot..]),
        None => media.to_string(),
    }
}

/// Where the last `.ext` starts (`/(\.[a-z0-9]+)$/i`).
fn extension_start(s: &str) -> Option<usize> {
    let dot = s.rfind('.')?;
    let ext = &s[dot + 1..];
    (!ext.is_empty() && ext.chars().all(|c| c.is_ascii_alphanumeric())).then_some(dot)
}

pub fn is_video(media: &str) -> bool {
    extension_start(media).is_some_and(|d| matches!(media[d + 1..].to_ascii_lowercase().as_str(), "mp4" | "webm"))
}

/// The still shown before a clip plays (and for reduced motion): `x.mp4` has `x-poster.png`.
pub fn poster_for(media: &str) -> String {
    match extension_start(media) {
        Some(d) if is_video(media) => format!("{}-poster.png", &media[..d]),
        _ => media.to_string(),
    }
}

/// Every file a topic's media needs: both modes, and a poster for each when it's a clip.
#[cfg(test)]
pub fn media_files(media: &str) -> Vec<String> {
    HELP_MODES
        .iter()
        .flat_map(|m| {
            let f = mode_file(media, *m);
            if is_video(media) { vec![f.clone(), poster_for(&f)] } else { vec![f] }
        })
        .collect()
}

/// The folder the help pictures and clips are read from. They are not inside the program: like today's, they sit beside it on the
/// disk and are read when a topic is opened, so the program stays small. In order: `FRAMELING_HELP_DIR`, a `help` folder next to the
/// program, `../share/frameling/help` (a Linux install), `../Resources/help` (a Mac bundle), then the repository's own `public/help`
/// (running from a build in `native/target`).
pub fn media_dir() -> Option<PathBuf> {
    let mut tries: Vec<PathBuf> = Vec::new();
    if let Some(d) = std::env::var_os("FRAMELING_HELP_DIR") {
        tries.push(PathBuf::from(d));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            tries.push(dir.join("help"));
            tries.push(dir.join("../share/frameling/help"));
            tries.push(dir.join("../Resources/help"));
            for up in dir.ancestors().take(6) {
                tries.push(up.join("public/help"));
            }
        }
    }
    tries.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../public/help"));
    tries.into_iter().find(|p| p.is_dir())
}
