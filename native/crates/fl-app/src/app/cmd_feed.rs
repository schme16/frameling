//! A file the help-media harness writes to while a clip is filmed: each new line is something to do right now, so a clip can run a
//! command without the palette covering the picture. `--cmd-file FILE` turns it on; nothing else reads it.
//!
//! One word first, then what it needs: `run view.rulers`, `frame 12`, `workspace animate`, `help undo`, `prefs general`, `ask draw.heldFrame`, `panel effects` (brings that panel forward and scrolls it to the top), `open /path/to/drawing.frameling` (opens it in a tab of its own).
//! Lines that start with `#` and blank lines are skipped.

use std::path::PathBuf;
use std::time::Duration;

/// What a line asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    Run(String),
    Frame(f64),
    Workspace(String),
    Help(String),
    Prefs(String),
    Ask(String),
    Panel(String),
    Open(PathBuf),
}

#[derive(Default)]
pub struct CmdFeed {
    path: Option<PathBuf>,
    /// How much of the file has been read.
    seen: usize,
}

impl CmdFeed {
    pub fn new(path: Option<PathBuf>) -> Self {
        CmdFeed { path, seen: 0 }
    }

    pub fn on(&self) -> bool {
        self.path.is_some()
    }

    /// How soon to look again when nothing else wakes the window.
    pub fn poll_every() -> Duration {
        Duration::from_millis(60)
    }

    /// The lines that arrived since last asked (only whole lines count).
    pub fn take(&mut self) -> Vec<Want> {
        let Some(p) = &self.path else { return Vec::new() };
        let Ok(text) = std::fs::read_to_string(p) else { return Vec::new() };
        if text.len() <= self.seen {
            return Vec::new();
        }
        let fresh = &text[self.seen..];
        let Some(end) = fresh.rfind('\n') else { return Vec::new() };
        let lines = &fresh[..end];
        self.seen += end + 1;
        lines.lines().filter_map(parse_line).collect()
    }
}

/// One line as what it asks for; None for a comment, a blank line or words it does not know.
pub fn parse_line(line: &str) -> Option<Want> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (word, rest) = line.split_once(char::is_whitespace).map(|(w, r)| (w, r.trim())).unwrap_or((line, ""));
    match word {
        "run" if !rest.is_empty() => Some(Want::Run(rest.to_string())),
        "frame" => rest.parse().ok().map(Want::Frame),
        "workspace" if !rest.is_empty() => Some(Want::Workspace(rest.to_string())),
        "help" if !rest.is_empty() => Some(Want::Help(rest.to_string())),
        "prefs" if !rest.is_empty() => Some(Want::Prefs(rest.to_string())),
        "panel" if !rest.is_empty() => Some(Want::Panel(rest.to_string())),
        "ask" if !rest.is_empty() => Some(Want::Ask(rest.to_string())),
        "open" if !rest.is_empty() => Some(Want::Open(PathBuf::from(rest))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_say_what_to_do() {
        assert_eq!(parse_line("run view.rulers"), Some(Want::Run("view.rulers".into())));
        assert_eq!(parse_line("  frame 12 "), Some(Want::Frame(12.0)));
        assert_eq!(parse_line("workspace animate"), Some(Want::Workspace("animate".into())));
        assert_eq!(parse_line("panel tileset"), Some(Want::Panel("tileset".into())));
        assert_eq!(parse_line("open /tmp/a b.frameling"), Some(Want::Open(PathBuf::from("/tmp/a b.frameling"))));
        assert_eq!(parse_line("# a note"), None);
        assert_eq!(parse_line(""), None);
        assert_eq!(parse_line("run"), None);
        assert_eq!(parse_line("wobble 3"), None);
    }

    #[test]
    fn only_whole_lines_are_read_and_each_once() {
        let dir = std::env::temp_dir().join(format!("feed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("cmds.txt");
        let mut feed = CmdFeed::new(Some(f.clone()));
        assert!(feed.take().is_empty());
        std::fs::write(&f, "run a.b\nrun c.d").unwrap();
        assert_eq!(feed.take(), vec![Want::Run("a.b".into())]);
        std::fs::write(&f, "run a.b\nrun c.d\nframe 3\n").unwrap();
        assert_eq!(feed.take(), vec![Want::Run("c.d".into()), Want::Frame(3.0)]);
        assert!(feed.take().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
