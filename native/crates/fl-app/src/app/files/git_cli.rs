//! What git runs when a folder is set up for Frameling drawings. None of it opens a window.
//!
//! ```text
//! frameling --git-text drawing.frameling                  the drawing as text, for git diff (a textconv)
//! frameling --git-merge base ours theirs [name]           joins two versions into ours, for git merge (a merge driver: %O %A %B %P)
//! frameling --git-clean < drawing.frameling > kept        the file with nothing squeezed, for git to keep (a filter's clean)
//! frameling --git-smudge < kept > drawing.frameling       that, squeezed again as Frameling saves it (a filter's smudge)
//! ```
//! The work is in `fl_format::git`. A merge leaves a file Frameling opens whatever happened: where both versions changed the
//! same thing, ours stays in place and theirs is on a hidden layer with a note. Exit code 0 for a clean join, 1 when there is
//! something to look at (git then calls the file conflicted until it is added), 2 for something wrong with the command.
//! The filter loses nothing and passes through whatever is not a drawing. Git hands a merge the form it keeps, so a join is
//! written back in the form ours came in.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::PathBuf;

#[derive(Debug, PartialEq)]
pub enum Cmd {
    Text(PathBuf),
    Merge { base: PathBuf, ours: PathBuf, theirs: PathBuf, name: Option<String> },
    /// Standard input to standard output: unsqueezed for git to keep.
    Clean,
    /// Standard input to standard output: squeezed again as Frameling saves it.
    Smudge,
}

/// Reads the arguments after the program's name: one of the git commands, or None for anything else.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Option<Cmd>, String> {
    let mut it = args.into_iter();
    let Some(first) = it.next() else { return Ok(None) };
    let rest: Vec<OsString> = it.collect();
    match first.to_str() {
        Some("--git-text") => match rest.as_slice() {
            [file] => Ok(Some(Cmd::Text(file.into()))),
            _ => Err("--git-text needs one file".into()),
        },
        Some("--git-merge") => match rest.as_slice() {
            [base, ours, theirs] => Ok(Some(Cmd::Merge { base: base.into(), ours: ours.into(), theirs: theirs.into(), name: None })),
            [base, ours, theirs, name] => Ok(Some(Cmd::Merge { base: base.into(), ours: ours.into(), theirs: theirs.into(), name: Some(name.to_string_lossy().into_owned()) })),
            _ => Err("--git-merge needs three files: the one both started from, ours and theirs".into()),
        },
        // Git may add the file's name (%f); the bytes come in on standard input either way.
        Some("--git-clean") => Ok(Some(Cmd::Clean)),
        Some("--git-smudge") => Ok(Some(Cmd::Smudge)),
        _ => Ok(None),
    }
}

/// Runs the command and gives the exit code.
pub fn run(cmd: &Cmd) -> i32 {
    match cmd {
        Cmd::Text(file) => match std::fs::read(file) {
            Ok(bytes) => {
                // A pager that closes early is not a failure.
                let _ = std::io::stdout().lock().write_all(fl_format::git::text::text_view(&bytes).as_bytes());
                0
            }
            Err(e) => {
                eprintln!("Frameling could not read {}: {e}", file.display());
                1
            }
        },
        Cmd::Merge { base, ours, theirs, name } => {
            let name = name.clone().unwrap_or_else(|| "the drawing".into());
            let (mine, other) = match (std::fs::read(ours), std::fs::read(theirs)) {
                (Ok(a), Ok(b)) => (a, b),
                (Err(e), _) | (_, Err(e)) => {
                    eprintln!("Frameling could not read the two versions of {name}: {e}");
                    return 1;
                }
            };
            // No file to start from (each side made the drawing afresh) is fine.
            let start = std::fs::read(base).ok();
            match fl_format::git::join::join_files(start.as_deref(), &mine, &other, env!("CARGO_PKG_VERSION")) {
                Ok(joined) => {
                    // Git hands over the form it keeps and takes the answer as that form too.
                    let file = if fl_format::git::store::is_unsqueezed(&mine) { fl_format::git::store::unsqueezed(&joined.file).unwrap_or(joined.file) } else { joined.file };
                    if let Err(e) = super::disk::write_atomic(ours, &file) {
                        eprintln!("Frameling joined the two versions of {name} but could not write the result: {e}");
                        return 1;
                    }
                    eprint!("{}", report(&name, &joined.clashes));
                    if joined.clashes.is_empty() { 0 } else { 1 }
                }
                Err(e) => {
                    eprintln!("Frameling could not join the two versions of {name}: {} Yours is left as it was.", e.message);
                    1
                }
            }
        }
        Cmd::Clean | Cmd::Smudge => {
            let mut bytes = Vec::new();
            if let Err(e) = std::io::stdin().lock().read_to_end(&mut bytes) {
                eprintln!("Frameling could not read the drawing git sent: {e}");
                return 1;
            }
            let made = if *cmd == Cmd::Clean { fl_format::git::store::unsqueezed(&bytes) } else { fl_format::git::store::squeezed(&bytes) };
            // Whatever is not a drawing goes through as it came.
            match std::io::stdout().lock().write_all(made.as_deref().unwrap_or(&bytes)) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("Frameling could not hand the drawing back to git: {e}");
                    1
                }
            }
        }
    }
}

/// What to say after a join: nothing when it was clean.
fn report(name: &str, clashes: &[String]) -> String {
    if clashes.is_empty() {
        return String::new();
    }
    let mut out = format!("Frameling joined the two versions of {name}. Both had changed {}:\n", if clashes.len() == 1 { "one thing".to_string() } else { format!("{} things", clashes.len()) });
    for c in clashes {
        out.push_str(&format!("  - {c}\n"));
    }
    out.push_str(&format!("The file opens as usual. Open it in Frameling to look, save it, then: git add {name}\n"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<OsString> {
        s.split_whitespace().map(OsString::from).collect()
    }

    #[test]
    fn reads_the_two_commands_and_leaves_the_rest() {
        assert_eq!(parse(words("--git-text a.frameling")), Ok(Some(Cmd::Text("a.frameling".into()))));
        assert_eq!(parse(words("--git-merge o a b art/walk.frameling")), Ok(Some(Cmd::Merge { base: "o".into(), ours: "a".into(), theirs: "b".into(), name: Some("art/walk.frameling".into()) })));
        assert_eq!(parse(words("--git-merge o a b")), Ok(Some(Cmd::Merge { base: "o".into(), ours: "a".into(), theirs: "b".into(), name: None })));
        assert!(parse(words("--git-merge o a")).is_err() && parse(words("--git-text")).is_err());
        assert_eq!(parse(words("--git-clean")), Ok(Some(Cmd::Clean)));
        assert_eq!(parse(words("--git-smudge art/walk.frameling")), Ok(Some(Cmd::Smudge)));
        assert_eq!(parse(words("drawing.frameling --shot out.png")), Ok(None));
        assert_eq!(parse(words("")), Ok(None));
    }

    #[test]
    fn a_clean_join_says_nothing() {
        assert_eq!(report("walk.frameling", &[]), "");
        let said = report("walk.frameling", &["Ink, frame 3: changed in both versions.".to_string()]);
        assert!(said.contains("Both had changed one thing:") && said.contains("  - Ink, frame 3") && said.ends_with("git add walk.frameling\n"), "{said}");
    }
}
