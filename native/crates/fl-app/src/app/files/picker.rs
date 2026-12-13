//! Every file picker in the app goes through here, so they all act the same: the picker belongs to Frameling's window (so it opens on
//! top of it, never behind), and it starts in the folder you last opened from or saved to, whatever the picker was for. Cancelling
//! leaves that folder as it was. The folder is the `lastDir` in `files.json`, the one Open and Save already kept.
//!
//! A call site's own `set_directory` is only where to start when no folder is remembered yet (or it has gone).

use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The app window's handles, noted each frame, so a picker can name its parent.
#[derive(Clone, Copy)]
struct Parent(RawWindowHandle, RawDisplayHandle);

// The handles are ids and pointers owned by the window, which outlives every picker.
unsafe impl Send for Parent {}

static PARENT: Mutex<Option<Parent>> = Mutex::new(None);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // Safety: the window these came from is open for as long as the app runs.
        Ok(unsafe { WindowHandle::borrow_raw(self.0) })
    }
}

impl HasDisplayHandle for Parent {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(unsafe { DisplayHandle::borrow_raw(self.1) })
    }
}

/// Notes the app window (call once a frame; cheap).
pub fn note_window(w: &(impl HasWindowHandle + HasDisplayHandle)) {
    let (Ok(wh), Ok(dh)) = (w.window_handle(), w.display_handle()) else { return };
    if let Ok(mut p) = PARENT.lock() {
        *p = Some(Parent(wh.as_raw(), dh.as_raw()));
    }
}

fn parent() -> Option<Parent> {
    PARENT.lock().ok().and_then(|p| *p)
}

/// Where a picker starts: the remembered folder while it is still there, else the call site's own, else Documents.
pub fn start_folder(remembered: Option<&Path>, own: Option<&Path>, documents: &Path) -> PathBuf {
    remembered.filter(|d| d.is_dir()).or(own.filter(|d| d.is_dir())).map_or_else(|| documents.to_path_buf(), Path::to_path_buf)
}

/// The folder a pick leaves behind: a picked folder itself, else the folder the file is in.
pub fn folder_of(picked: &Path, is_folder: bool) -> Option<PathBuf> {
    if is_folder {
        Some(picked.to_path_buf())
    } else {
        picked.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf)
    }
}

fn documents() -> PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default();
    let d = home.join("Documents");
    if d.is_dir() {
        d
    } else {
        home
    }
}

fn store() -> Option<super::recent::RecentStore> {
    // Tests never touch the settings folder.
    if cfg!(test) {
        return None;
    }
    crate::app::shell::prefs::config_dir().map(|d| super::recent::RecentStore::new(&d, documents()))
}

/// The folder last opened from or saved to, if any.
pub fn remembered() -> Option<PathBuf> {
    store().and_then(|s| s.remembered_dir()).map(PathBuf::from)
}

/// Remember where a file was opened from or saved to (a file's path, or with `is_folder` a folder).
pub fn remember(picked: &Path, is_folder: bool) {
    if let (Some(s), Some(dir)) = (store(), folder_of(picked, is_folder)) {
        s.remember_folder(&dir.to_string_lossy());
    }
}

/// A file picker: the same calls as `rfd::FileDialog`, with the parent and the start folder filled in.
#[derive(Default)]
pub struct Picker {
    dialog: rfd::FileDialog,
    own_dir: Option<PathBuf>,
}

impl Picker {
    pub fn new() -> Picker {
        Picker::default()
    }

    pub fn set_title(mut self, title: impl Into<String>) -> Picker {
        self.dialog = self.dialog.set_title(title);
        self
    }

    pub fn add_filter(mut self, name: impl Into<String>, extensions: &[impl ToString]) -> Picker {
        self.dialog = self.dialog.add_filter(name, extensions);
        self
    }

    /// Where to start when no folder is remembered yet.
    pub fn set_directory(mut self, dir: impl AsRef<Path>) -> Picker {
        self.own_dir = Some(dir.as_ref().to_path_buf());
        self
    }

    pub fn set_file_name(mut self, name: impl Into<String>) -> Picker {
        self.dialog = self.dialog.set_file_name(name);
        self
    }

    fn ready(self) -> rfd::FileDialog {
        let dir = start_folder(remembered().as_deref(), self.own_dir.as_deref(), &documents());
        let d = self.dialog.set_directory(dir);
        match parent() {
            Some(p) => d.set_parent(&p),
            None => d,
        }
    }

    pub fn pick_file(self) -> Option<PathBuf> {
        // For the help-picture harness: a native dialog cannot be answered on a hidden display, so it can name the file.
        if let Some(f) = std::env::var_os("FRAMELING_PICK_FILE").filter(|f| !f.is_empty()) {
            return Some(PathBuf::from(f));
        }
        let f = self.ready().pick_file()?;
        remember(&f, false);
        Some(f)
    }

    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        let fs = self.ready().pick_files()?;
        if let Some(f) = fs.first() {
            remember(f, false);
        }
        Some(fs)
    }

    pub fn pick_folder(self) -> Option<PathBuf> {
        let f = self.ready().pick_folder()?;
        remember(&f, true);
        Some(f)
    }

    pub fn save_file(self) -> Option<PathBuf> {
        let f = self.ready().save_file()?;
        remember(&f, false);
        Some(f)
    }
}

/// A message box that belongs to Frameling's window, so it opens on top of it.
pub fn message() -> rfd::MessageDialog {
    let m = rfd::MessageDialog::new();
    match parent() {
        Some(p) => m.set_parent(&p),
        None => m,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_remembered_folder_wins_while_it_is_there() {
        let tmp = std::env::temp_dir();
        let docs = Path::new("/no/such/docs");
        let own = tmp.join("..");
        assert_eq!(start_folder(Some(&tmp), Some(&own), docs), tmp);
        assert_eq!(start_folder(Some(Path::new("/no/such/folder")), Some(&own), docs), own);
        assert_eq!(start_folder(None, None, docs), docs);
    }

    #[test]
    fn a_picked_file_leaves_its_folder_and_a_picked_folder_itself() {
        assert_eq!(folder_of(Path::new("/a/b/c.png"), false), Some(PathBuf::from("/a/b")));
        assert_eq!(folder_of(Path::new("/a/b"), true), Some(PathBuf::from("/a/b")));
        assert_eq!(folder_of(Path::new("c.png"), false), None);
    }
}
