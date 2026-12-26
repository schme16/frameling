//! What git needs of a `.frameling`: the drawing as text, so `git diff` can show what changed (`text`), two versions of a
//! drawing joined into one, so `git merge` need not stop at every drawing two people touched (`join`), and the form git
//! keeps a drawing in, so a small edit is stored small (`store`). No window, no GPU: `frameling --git-text`, `--git-merge`,
//! `--git-clean` and `--git-smudge` call these (`fl-app/src/app/files/git_cli.rs`).

pub mod join;
mod keep;
mod plan;
pub mod store;
pub mod text;
