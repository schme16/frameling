//! Saving the open drawing right now, from the window's own thread, for the moment the app falls over (`release/crash.rs`'s panic hook).
//! It writes the same autosave copy the timer does, so the start screen offers it next time exactly as it offers any other.

use super::*;

impl Files {
    /// A function that copies the unsaved drawing into the autosave folder as it is at that moment. It says whether it did. It never
    /// waits for anything: if the drawing is in the middle of being changed (the bug is in the change) it leaves the last copy alone.
    pub fn rescuer(&self) -> Rc<dyn Fn() -> bool> {
        let store = self.store.clone();
        let saves = Autosaves::new(self.autosaves.dir().to_path_buf());
        Rc::new(move || {
            let Ok(s) = store.try_borrow() else { return false };
            if !s.ui().dirty {
                return false;
            }
            let meta = AutosaveMeta {
                name: s.doc().get("name").and_then(Value::as_str).unwrap_or("Untitled").to_string(),
                file_path: s.ui().file_path.clone(),
                doc_id: s.doc().get("id").and_then(Value::as_str).unwrap_or("").to_string(),
            };
            let doc = s.root_doc().into_owned();
            match fl_format::save::save_file_report(&doc, &s.blobs, "frameling", &crate::app::files::saver::iso_now(), &Default::default()) {
                Ok((bytes, _)) => saves.write(&bytes, &meta, now_ms()).is_ok(),
                Err(_) => false,
            }
        })
    }
}
