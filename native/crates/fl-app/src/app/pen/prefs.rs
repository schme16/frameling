//! The pen settings on disk: `pen.json` beside the other settings (`shell::prefs::config_dir`), in the JSON the Electron app keeps
//! under `frameling.pen.v1` (`src/tablet/settings.ts`): the pressure curve and range, the tilt amount, the barrel buttons, the
//! touch rules, and each tool's own pen options and stabiliser. Read as forgivingly as `cleanPen` reads it, written to a temporary
//! name and renamed so a crash never leaves half a file.
//!
//! The Preferences window does not edit these yet; until it does, the file is the way to change them (and the Electron app's
//! saved value can be pasted in as it is).

use crate::app::shell::prefs::{config_dir, write_atomic};
use fl_pen::settings::PenSettings;
use serde_json::Value;
use std::path::PathBuf;

pub fn path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("pen.json"))
}

/// Reads the settings; a missing, old, hand-edited or damaged file comes out as good settings, field by field.
pub fn load() -> PenSettings {
    path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str::<Value>(&s).ok()).map(|v| PenSettings::clean(&v)).unwrap_or_default()
}

pub fn save(p: &PenSettings) {
    let Some(path) = path() else { return };
    write_atomic(&path, &serde_json::to_vec_pretty(&p.to_json()).unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_pen::curve::SOFT;

    #[test]
    fn what_is_saved_is_what_is_read_back() {
        let dir = std::env::temp_dir().join(format!("frameling-pen-prefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("pen.json");
        let mut p = PenSettings::default();
        p.pen.curve = SOFT;
        p.pen.min = 0.1;
        p.set_stabilizer("brush", 0.0);
        write_atomic(&file, &serde_json::to_vec_pretty(&p.to_json()).unwrap());
        let back = PenSettings::clean(&serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap()).unwrap());
        assert_eq!(back, p);
        assert!(!dir.join("pen.json.tmp").exists());
        // A person's stabiliser of 0 stays 0 (it is flagged as theirs).
        assert_eq!(back.tool("brush").unwrap().stabilizer, 0.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_is_the_defaults() {
        assert_eq!(PenSettings::clean(&serde_json::from_str::<Value>("[1,2").unwrap_or(Value::Null)), PenSettings::default());
    }
}
