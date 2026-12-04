//! What a path becomes, and a sentence with its paths swapped out (`src/core/streamSafePure.ts`). The stream overlay uses this
//! always, because that page is on camera whatever the Stream-safe switch says.

use fancy_regex::{Captures, Regex};
use std::sync::LazyLock;

const EXT_WORDS: [(&[&str], &str); 6] = [
    (&["frameling", "ftemplate"], "drawing"),
    (&["png", "jpg", "jpeg", "gif", "webp", "apng", "svg", "bmp", "tif", "tiff", "psd", "ase", "aseprite"], "picture"),
    (&["wav", "mp3", "ogg", "flac", "m4a", "aif", "aiff"], "sound"),
    (&["mp4", "webm", "mov", "mkv", "avi"], "video"),
    (&["zip", "tar", "gz", "7z"], "bundle"),
    (&["json", "gpl", "pal", "hex"], "file"),
];

/// The kind of thing a path names, from its ending: "drawing", "picture"... or "" when it does not say.
pub fn kind_of_path(path: &str) -> &'static str {
    let t = path.trim_end_matches(['\\', '/']);
    let Some(dot) = t.rfind('.') else { return "" };
    let ext = &t[dot + 1..];
    if ext.is_empty() || ext.len() > 10 || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return "";
    }
    let ext = ext.to_ascii_lowercase();
    EXT_WORDS.iter().find(|(list, _)| list.contains(&ext.as_str())).map_or("", |(_, w)| *w)
}

/// The stand-in for a file or folder, always.
pub fn stand_in_path(path: &str, folder: bool, n: u32) -> String {
    let suffix = if n > 0 { format!(" {n}") } else { String::new() };
    if folder {
        return format!("A folder{suffix}");
    }
    match kind_of_path(path) {
        "" => format!("A file{suffix}"),
        w => format!("My {w}{suffix}"),
    }
}

static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(["'`])((?:[A-Za-z]:[\\/]|\\\\|~[\\/]|/(?=[^\s/"'`])|file://)[^"'`\n]*?[\\/][^"'`\n]*?)\1"#).unwrap());
static BARE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?<![A-Za-z0-9_/:.-])(?:file:///?|[A-Za-z]:[\\/]|\\\\[A-Za-z0-9_.$-]+\\|~[\\/]|/(?=[A-Za-z0-9_.@~+-]+/))[^\s"'`<>|),;]*"#).unwrap());

/// True when the text holds something that looks like a place on a computer (a path).
pub fn has_path(text: &str) -> bool {
    QUOTED.is_match(text).unwrap_or(false) || BARE.is_match(text).unwrap_or(false)
}

fn stand(p: &str) -> String {
    let clean = p.trim_end_matches(['.', ':']);
    let tail = &p[clean.len()..];
    let folder = clean.ends_with(['\\', '/']) || kind_of_path(clean).is_empty();
    format!("{}{tail}", stand_in_path(clean, folder, 0))
}

/// A sentence with every path in it swapped for its stand-in, whatever the switch says.
pub fn scrub_paths_always(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let a = QUOTED.replace_all(text, |c: &Captures| format!("{}{}{}", &c[1], stand(&c[2]), &c[1]));
    BARE.replace_all(&a, |c: &Captures| stand(&c[0])).into_owned()
}
