//! What git needs of a `.frameling`: the drawing as text, so `git diff` can show what changed (`text`), and two versions of
//! a drawing joined into one, so `git merge` need not stop at every drawing two people touched (`join`). No window, no GPU:
//! `frameling --git-text` and `frameling --git-merge` call these (`fl-app/src/app/files/git_cli.rs`).

pub mod join;
mod keep;
mod plan;
pub mod text;
