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

static LATER: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<PathBuf, Vec<u8>>>> = std::sync::OnceLock::new();
static WRITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn later() -> std::sync::MutexGuard<'static, std::collections::HashMap<PathBuf, Vec<u8>>> {
    LATER.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// `write_atomic` off the frame: the disk is made to finish the write (`sync_all`), which on a busy one takes tens of milliseconds, and
/// a frame is 16. The bytes are queued and a thread writes them; a file written again before its turn is only written once, with the
/// newest bytes. `flush_later` waits for them (when the program ends). Tests write at once, so they can read the file back.
pub fn write_atomic_later(file: PathBuf, bytes: Vec<u8>) {
    use std::sync::atomic::Ordering::{AcqRel, Acquire, Release};
    if cfg!(test) {
        let _ = write_atomic(&file, &bytes);
        return;
    }
    later().insert(file, bytes);
    if WRITING.compare_exchange(false, true, AcqRel, Acquire).is_ok() {
        std::thread::spawn(|| loop {
            let batch: Vec<(PathBuf, Vec<u8>)> = later().drain().collect();
            if batch.is_empty() {
                WRITING.store(false, Release);
                // Something may have been queued between taking the batch and saying so.
                if !later().is_empty() && WRITING.compare_exchange(false, true, AcqRel, Acquire).is_ok() {
                    continue;
                }
                break;
            }
            for (f, b) in batch {
                let _ = write_atomic(&f, &b);
            }
        });
    }
}

/// Waits (a couple of seconds at most) for what `write_atomic_later` queued to reach the disk.
pub fn flush_later() {
    for _ in 0..2000 {
        if !WRITING.load(std::sync::atomic::Ordering::Acquire) && later().is_empty() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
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
