//! File names and the window title: today's `baseName`, `stripExt` and `dirName` (`src/io/desktop.ts`), `safeFileName` and
//! `pathKey` (`src/main/paths.ts`), the Save dialog's name rules (`src/main/ipc.ts`) and the title (`src/io/autosave.ts`).
//! Held to `goldens/save/paths.json`.

/// The last part of a path, whatever separator it uses.
pub fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The name without its last `.something` (`/\.[^./\\]+$/`).
pub fn strip_ext(name: &str) -> String {
    if let Some(dot) = name.rfind('.') {
        let tail = &name[dot + 1..];
        if !tail.is_empty() && !tail.contains(['.', '/', '\\']) {
            return name[..dot].to_string();
        }
    }
    name.to_string()
}

/// The folder part of a path.
pub fn dir_name(path: &str) -> String {
    let i = path.rfind(['/', '\\']);
    let b = path.as_bytes();
    match i {
        // A file at the top of a Windows drive lives in "C:\", not "C:".
        Some(2) if b[0].is_ascii_alphabetic() && b[1] == b':' => path[..3].to_string(),
        Some(i) if i > 0 => path[..i].to_string(),
        _ => String::new(),
    }
}

/// `path.posix.basename` after turning backslashes into slashes: no trailing slashes, the last part.
fn posix_base(name: &str) -> String {
    let s = name.replace('\\', "/");
    s.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string()
}

fn reserved(base: &str) -> bool {
    // /^(con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³])(\.|$)/i
    let lower = base.to_lowercase();
    let stem = lower.split('.').next().unwrap_or("");
    if matches!(stem, "con" | "prn" | "aux" | "nul") {
        return true;
    }
    match stem.strip_prefix("com").or_else(|| stem.strip_prefix("lpt")) {
        Some(rest) => {
            let mut c = rest.chars();
            matches!((c.next(), c.next()), (Some(ch), None) if ch.is_ascii_digit() || matches!(ch, '¹' | '²' | '³'))
        }
        None => false,
    }
}

/// Keeps a file name safe to write inside a folder on any system: no folders, no characters or names Windows refuses.
pub fn safe_file_name(name: &str) -> String {
    let swapped: String = posix_base(name).chars().map(|c| if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') || (c as u32) < 0x20 { '_' } else { c }).collect();
    let trimmed = swapped.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    // Windows drops trailing dots and spaces, so "walk." would become "walk".
    let mut base = trimmed.trim_end_matches(['.', ' ']).to_string();
    if reserved(&base) {
        base.insert(0, '_');
    }
    if base.is_empty() || base == "." || base == ".." { "file".to_string() } else { base }
}

/// One spelling of a path for comparing: absolute and tidy, and in lower case where the disk ignores case. `ignore_case` is
/// true on Windows and macOS.
pub fn path_key_with(path: &str, cwd: &str, ignore_case: bool) -> String {
    let joined = if path.starts_with('/') { path.to_string() } else { format!("{cwd}/{path}") };
    let mut parts: Vec<&str> = Vec::new();
    for seg in joined.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    let r = format!("/{}", parts.join("/"));
    if ignore_case { r.to_lowercase() } else { r }
}

/// `pathKey` for this machine.
pub fn path_key(path: &str) -> String {
    if cfg!(windows) {
        // Backslashes and drive letters: compared lower-case, with every separator the same.
        return std::path::absolute(path).map(|p| p.to_string_lossy().replace('\\', "/").to_lowercase()).unwrap_or_else(|_| path.replace('\\', "/").to_lowercase());
    }
    let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "/".into());
    path_key_with(path, &cwd, cfg!(target_os = "macos"))
}

/// The name the Save dialog starts with: a safe name with `.frameling` on it once.
pub fn default_file_name(suggested: &str) -> String {
    let safe = safe_file_name(suggested);
    let stem = if safe.to_lowercase().ends_with(".frameling") { &safe[..safe.len() - ".frameling".len()] } else { &safe[..] };
    format!("{stem}.frameling")
}

/// A picked path with `.frameling` added when it has no such ending.
pub fn with_frameling(path: &str) -> String {
    if path.to_lowercase().ends_with(".frameling") { path.to_string() } else { format!("{path}.frameling") }
}

/// What a drawing is called in the title: its file's name, or its own name when it has no file yet.
pub fn document_title(file_path: Option<&str>, doc_name: &str) -> String {
    match file_path {
        Some(p) if !p.is_empty() => strip_ext(base_name(p)),
        _ => if doc_name.is_empty() { "Untitled".to_string() } else { doc_name.to_string() },
    }
}

/// Puts the name a drawing goes by into a copy of it that is about to be exported, so what comes out is called what the tab says. The name
/// written inside a drawing is often still "Untitled" after it has been saved as something else.
pub fn name_after_file(doc: &mut serde_json::Value, file_path: Option<&str>) {
    let name = document_title(file_path, doc.get("name").and_then(serde_json::Value::as_str).unwrap_or(""));
    if let Some(o) = doc.as_object_mut() {
        o.insert("name".into(), name.into());
    }
}

/// The window's title: a dot first while there is unsaved work (`autosave.ts`).
pub fn window_title(dirty: bool, name: &str) -> String {
    format!("{}{name} - Frameling", if dirty { "\u{25cf} " } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn an_export_goes_by_the_files_name_and_by_its_own_until_it_has_one() {
        let named = |path: Option<&str>, own: &str| {
            let mut d = serde_json::json!({"name": own});
            super::name_after_file(&mut d, path);
            d["name"].as_str().unwrap().to_string()
        };
        assert_eq!(named(Some("/home/me/ss_meals.frameling"), "Untitled"), "ss_meals");
        assert_eq!(named(Some("C:\\art\\hero.v2.frameling"), "Untitled"), "hero.v2");
        assert_eq!(named(None, "Cat walk"), "Cat walk");
        assert_eq!(named(None, ""), "Untitled");
    }

    fn golden() -> Value {
        serde_json::from_str(include_str!("../../../../../goldens/save/paths.json")).unwrap()
    }
    fn s<'a>(v: &'a Value, k: &str) -> &'a str {
        v[k].as_str().unwrap()
    }

    #[test]
    fn names_match_today() {
        let g = golden();
        let list = g["names"].as_array().unwrap();
        assert!(list.len() > 20);
        for c in list {
            let n = s(c, "in");
            assert_eq!(base_name(n), s(c, "baseName"), "base_name of {n:?}");
            assert_eq!(strip_ext(n), s(c, "stripExt"), "strip_ext of {n:?}");
            assert_eq!(dir_name(n), s(c, "dirName"), "dir_name of {n:?}");
            assert_eq!(safe_file_name(n), s(c, "safeFileName"), "safe_file_name of {n:?}");
        }
    }

    #[test]
    fn keys_match_today() {
        let g = golden();
        for c in g["keys"].as_array().unwrap() {
            assert_eq!(path_key_with(s(c, "in"), "/work", false), s(c, "key"), "path_key of {:?}", s(c, "in"));
        }
    }

    #[test]
    fn dialog_names_match_today() {
        let g = golden();
        for c in g["dialog"].as_array().unwrap() {
            assert_eq!(default_file_name(s(c, "in")), s(c, "defaultName"), "the dialog's name for {:?}", s(c, "in"));
        }
        for c in g["target"].as_array().unwrap() {
            assert_eq!(with_frameling(s(c, "in")), s(c, "out"));
        }
    }

    #[test]
    fn titles_match_today() {
        let g = golden();
        for c in g["titles"].as_array().unwrap() {
            let path = c["filePath"].as_str();
            let name = document_title(path, s(c, "docName"));
            assert_eq!(name, s(c, "name"));
            assert_eq!(window_title(c["dirty"].as_bool().unwrap(), &name), s(c, "title"));
        }
    }
}
