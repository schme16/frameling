//! Writing to disk the careful way: to a temporary name first, then renamed over the real one, so a crash or a full disk never
//! leaves half a file where a whole one was (`writeFileAtomic` in `src/main/store.ts`).

use std::io::Write;
use std::path::{Path, PathBuf};

/// The temporary name beside the real file: the same name with `.tmp` on the end.
pub fn temp_name(file: &Path) -> PathBuf {
    let mut s = file.as_os_str().to_os_string();
    s.push(".tmp");
    PathBuf::from(s)
}

/// Writes `bytes` to `file` through a temporary name and a rename. The bytes are on the disk before the rename, so the
/// new file is never a short one. The temporary file is removed again when something goes wrong.
pub fn write_atomic(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = temp_name(file);
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, file)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Writes text through `write_atomic`, making the folder first.
pub fn write_text(file: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    write_atomic(file, text.as_bytes())
}

/// Milliseconds since 1970, as a number the way `Date.now()` is.
pub fn now_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

/// A time as the JSON number JavaScript would write: a whole number when it is one (`1700000003000`, not `1700000003000.0`).
pub fn ms(v: f64) -> serde_json::Value {
    if v.fract() == 0.0 && v.abs() < 9.0e15 { serde_json::Value::from(v as i64) } else { serde_json::Value::from(v) }
}

/// Where Electron's Frameling keeps its things (`app.getPath('userData')`), for carrying over what it left. `None` when there
/// is no such folder. `FRAMELING_ELECTRON_DIR` points somewhere else (for tests and pictures).
pub fn electron_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("FRAMELING_ELECTRON_DIR").map(PathBuf::from).or_else(|| {
        if cfg!(target_os = "windows") {
            std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Frameling"))
        } else if cfg!(target_os = "macos") {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/Frameling"))
        } else {
            std::env::var_os("XDG_CONFIG_HOME").map(|x| PathBuf::from(x).join("Frameling")).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/Frameling")))
        }
    })?;
    dir.is_dir().then_some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_replaces_whole_and_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!("fl-disk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.frameling");
        write_atomic(&f, b"one").unwrap();
        write_atomic(&f, b"two two").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two two");
        assert!(!temp_name(&f).exists());
        // A folder that is not there: nothing is left behind, and the error says so.
        let bad = dir.join("missing").join("b.frameling");
        assert!(write_atomic(&bad, b"x").is_err());
        assert!(!temp_name(&bad).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
