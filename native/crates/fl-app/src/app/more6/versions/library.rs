//! The version library (`src/io/versions.ts`): copies of the open drawing, kept in the program's own folder (`library/versions`, with
//! `library/versions-index` holding a small list for each drawing: names, times and pictures). The files are ordinary `.frameling` files,
//! and the folders are the ones Electron's Frameling uses, so a library carries over.

use std::path::PathBuf;

use super::rules::*;
use crate::app::files::disk::write_atomic;

/// A folder of versions. `base` is the program's data folder (the one holding `library`).
#[derive(Clone, Debug)]
pub struct Library {
    base: PathBuf,
}

impl Library {
    pub fn new(base: PathBuf) -> Library {
        Library { base }
    }

    /// The usual one, or none when the system gives no place for it.
    pub fn standard() -> Option<Library> {
        crate::app::shell::prefs::config_dir().map(Library::new)
    }

    fn folder(&self, kind: &str) -> PathBuf {
        self.base.join("library").join(kind)
    }

    fn file(&self, kind: &str, id: &str, ext: &str) -> PathBuf {
        // An id is only ever letters, numbers, dashes and underscores; anything else is made harmless.
        let safe: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).take(120).collect();
        self.folder(kind).join(format!("{safe}{ext}"))
    }

    fn read_index(&self, doc_id: &str) -> Vec<VersionMeta> {
        let text = std::fs::read_to_string(self.file("versions-index", &safe_doc_key(doc_id), ".json")).ok();
        parse_index(text.as_deref())
    }

    fn write_index(&self, doc_id: &str, list: &[VersionMeta]) -> std::io::Result<()> {
        let file = self.file("versions-index", &safe_doc_key(doc_id), ".json");
        if list.is_empty() {
            let _ = std::fs::remove_file(file);
            return Ok(());
        }
        std::fs::create_dir_all(self.folder("versions-index"))?;
        write_atomic(&file, serde_json::json!({ "versions": list }).to_string().as_bytes())
    }

    /// The drawing's versions, newest first.
    pub fn list(&self, doc_id: &str) -> Vec<VersionMeta> {
        let mut l: Vec<VersionMeta> = self.read_index(doc_id).into_iter().filter(|v| v.doc_id == doc_id).collect();
        l.sort_by(|a, b| b.taken_at.partial_cmp(&a.taken_at).unwrap_or(std::cmp::Ordering::Equal));
        l
    }

    /// The saved file of a version, or none when it has gone.
    pub fn read(&self, v: &VersionMeta) -> Option<Vec<u8>> {
        std::fs::read(self.file("versions", &v.id, ".frameling")).ok()
    }

    /// Keeps `bytes` as a new version of a drawing, then tidies away the automatic ones that are no longer wanted. Named ones stay until
    /// deleted. The new version, or none when it couldn't be kept.
    pub fn keep(&self, mut meta: VersionMeta, bytes: &[u8], now: f64, day_of: &dyn Fn(f64) -> String) -> Option<VersionMeta> {
        std::fs::create_dir_all(self.folder("versions")).ok()?;
        write_atomic(&self.file("versions", &meta.id, ".frameling"), bytes).ok()?;
        meta.size = bytes.len() as f64;
        let mut list = self.read_index(&meta.doc_id);
        list.retain(|x| x.id != meta.id);
        list.push(meta.clone());
        let (keep, drop) = prune_versions(&list, now, DEFAULT_LIMITS, day_of);
        for d in &drop {
            let _ = std::fs::remove_file(self.file("versions", &d.id, ".frameling"));
        }
        self.write_index(&meta.doc_id, &keep).ok()?;
        Some(meta)
    }

    /// Renames a version (an empty name makes it automatic again, so it can be tidied away).
    pub fn rename(&self, v: &VersionMeta, name: &str) {
        let mut list = self.read_index(&v.doc_id);
        let Some(it) = list.iter_mut().find(|x| x.id == v.id) else { return };
        let n: String = name.trim().chars().take(80).collect();
        if n.is_empty() {
            it.name = None;
            it.reason = it.reason.take().or_else(|| Some("timer".into()));
        } else {
            it.name = Some(n);
            it.reason = None;
        }
        let _ = self.write_index(&v.doc_id, &list);
    }

    pub fn delete(&self, v: &VersionMeta) {
        let _ = std::fs::remove_file(self.file("versions", &v.id, ".frameling"));
        let list: Vec<VersionMeta> = self.read_index(&v.doc_id).into_iter().filter(|x| x.id != v.id).collect();
        let _ = self.write_index(&v.doc_id, &list);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(doc: &str, at: f64, name: Option<&str>) -> VersionMeta {
        VersionMeta { id: version_file_id(doc, at, ""), doc_id: doc.into(), taken_at: at, name: name.map(str::to_string), reason: if name.is_none() { Some("timer".into()) } else { None }, size: 0.0, thumb: None, frames: Some(3.0), width: Some(10.0), height: Some(20.0) }
    }

    fn lib(tag: &str) -> Library {
        let dir = std::env::temp_dir().join(format!("fl-versions-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Library::new(dir)
    }

    fn day(t: f64) -> String {
        format!("{}", (t / 86_400_000.0).floor())
    }

    #[test]
    fn a_version_is_kept_listed_read_renamed_and_deleted() {
        let l = lib("a");
        let now = 1_700_000_000_000.0;
        let a = l.keep(meta("d1", now - 120_000.0, None), b"first", now, &day).unwrap();
        let b = l.keep(meta("d1", now - 60_000.0, Some("Before the big change")), b"second!", now, &day).unwrap();
        l.keep(meta("other", now, None), b"x", now, &day).unwrap();
        let got = l.list("d1");
        assert_eq!(got.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), vec![b.id.as_str(), a.id.as_str()]);
        assert_eq!(got[0].size, 7.0);
        assert_eq!(l.read(&got[1]).unwrap(), b"first");
        l.rename(&a, "Kept");
        assert_eq!(l.list("d1")[1].name.as_deref(), Some("Kept"));
        assert!(l.list("d1")[1].reason.is_none());
        l.rename(&a, "  ");
        assert!(l.list("d1")[1].name.is_none());
        assert_eq!(l.list("d1")[1].reason.as_deref(), Some("timer"));
        l.delete(&a);
        assert_eq!(l.list("d1").len(), 1);
        assert!(l.read(&a).is_none());
        let _ = std::fs::remove_dir_all(&l.base);
    }

    #[test]
    fn old_automatic_versions_are_tidied_away_but_named_ones_stay() {
        let l = lib("b");
        let now = 1_700_000_000_000.0;
        let old = l.keep(meta("d2", now - 30.0 * 86_400_000.0, None), b"old", now - 30.0 * 86_400_000.0, &day).unwrap();
        let named = l.keep(meta("d2", now - 40.0 * 86_400_000.0, Some("Keep me")), b"named", now - 40.0 * 86_400_000.0, &day).unwrap();
        l.keep(meta("d2", now, None), b"new", now, &day).unwrap();
        let ids: Vec<String> = l.list("d2").into_iter().map(|v| v.id).collect();
        assert!(!ids.contains(&old.id), "the month-old automatic one is gone");
        assert!(l.read(&old).is_none());
        assert!(ids.contains(&named.id));
        assert!(l.read(&named).is_some());
        let _ = std::fs::remove_dir_all(&l.base);
    }

    #[test]
    fn a_missing_library_is_just_empty() {
        let l = lib("c");
        assert!(l.list("nothing").is_empty());
        assert!(l.read(&meta("nothing", 1.0, None)).is_none());
    }
}
