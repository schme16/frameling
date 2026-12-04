//! Where the timelapse's pictures live: a `timelapse` folder in the settings folder, one small WebP per picture, written as it goes so a
//! crash or a restart loses nothing (today's `library` of kind `timelapse`). Only the list (name, time, size) is kept in memory.

use fl_export::timelapse::Entry;
use std::path::PathBuf;

pub fn folder() -> Option<PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("timelapse"))
}

fn file(id: &str) -> Option<PathBuf> {
    folder().map(|d| d.join(format!("{id}.webp")))
}

/// Every picture saved, with when it was last written.
pub fn list() -> Vec<Entry> {
    let Some(dir) = folder() else { return vec![] };
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    rd.filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".webp")?.to_string();
            let meta = e.metadata().ok()?;
            let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as f64;
            Some(Entry { id, size: meta.len(), modified })
        })
        .collect()
}

pub fn write(id: &str, bytes: &[u8]) -> std::io::Result<()> {
    let path = file(id).ok_or_else(|| std::io::Error::other("no folder"))?;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(path, bytes)
}

pub fn read(id: &str) -> Option<Vec<u8>> {
    std::fs::read(file(id)?).ok()
}

pub fn remove(id: &str) {
    if let Some(p) = file(id) {
        let _ = std::fs::remove_file(p);
    }
}

/// Clears pictures: the ones named, or all of them.
pub fn clear(ids: Option<&[String]>) {
    match ids {
        Some(l) => l.iter().for_each(|i| remove(i)),
        None => list().iter().for_each(|e| remove(&e.id)),
    }
}
