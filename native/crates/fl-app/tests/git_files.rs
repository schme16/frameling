//! Real git, with the real program: `git diff` shows a drawing's changes as text, and `git merge` joins two people's edits to
//! the same drawing (`frameling --git-text`, `frameling --git-merge`), and with the filter on (`--git-clean`, `--git-smudge`)
//! git keeps a small edit small while the file on disk stays the file that was saved. Skipped, with a line saying so, where
//! there is no git.

use fl_format::load::{load_file, Blobs};
use fl_format::save::{save_file, SaveOptions};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::{Command, Output};

const WHEN: &str = "2026-12-24T00:00:00.000Z";

fn golden(name: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/file").join(format!("{name}.frameling"))).unwrap()
}

fn edited(base: &[u8], change: impl FnOnce(&mut Value, &mut Blobs)) -> Vec<u8> {
    let mut l = load_file(base).unwrap();
    change(&mut l.doc, &mut l.blobs);
    save_file(&l.doc, &l.blobs, "test", WHEN, &SaveOptions::default()).unwrap()
}

/// A folder under git, set up for drawings the way **Set this folder up for git** does it, touching nobody's own git settings.
struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(tag: &str) -> Option<Repo> {
        if Command::new("git").arg("--version").output().is_err() {
            eprintln!("skipped: no git here");
            return None;
        }
        let dir = std::env::temp_dir().join(format!("fl-git-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = Repo { dir };
        // The program's path with forward slashes and in quotes, so a space or a Windows path does it no harm.
        let exe = env!("CARGO_BIN_EXE_frameling").replace('\\', "/");
        repo.ok(&["init", "-q", "-b", "main"]);
        repo.ok(&["config", "diff.frameling.textconv", &format!("\"{exe}\" --git-text")]);
        repo.ok(&["config", "merge.frameling.name", "Frameling drawings"]);
        repo.ok(&["config", "merge.frameling.driver", &format!("\"{exe}\" --git-merge %O %A %B %P")]);
        std::fs::write(repo.dir.join(".gitattributes"), "*.frameling diff=frameling merge=frameling\n").unwrap();
        repo.ok(&["add", ".gitattributes"]);
        Some(repo)
    }

    fn git(&self, args: &[&str]) -> Output {
        Command::new("git")
            .current_dir(&self.dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.dir.join("no-such-config"))
            .env("GIT_TERMINAL_PROMPT", "0")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(args)
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.git(args);
        assert!(out.status.success(), "git {args:?}: {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn commit(&self, file: &str, bytes: &[u8], words: &str) {
        std::fs::write(self.dir.join(file), bytes).unwrap();
        self.ok(&["add", file]);
        self.ok(&["commit", "-q", "-m", words]);
    }

    /// `ours` on main and `theirs` on a branch, both from `base`, then the merge.
    fn merge(&self, file: &str, base: &[u8], ours: &[u8], theirs: &[u8]) -> Output {
        self.commit(file, base, "the drawing");
        self.ok(&["checkout", "-q", "-b", "theirs"]);
        self.commit(file, theirs, "their change");
        self.ok(&["checkout", "-q", "main"]);
        self.commit(file, ours, "our change");
        self.git(&["merge", "--no-edit", "theirs"])
    }

    fn read(&self, file: &str) -> Vec<u8> {
        std::fs::read(self.dir.join(file)).unwrap()
    }

    /// The filter too: git keeps drawings unsqueezed.
    fn with_filter(self) -> Repo {
        let exe = env!("CARGO_BIN_EXE_frameling").replace('\\', "/");
        self.ok(&["config", "filter.frameling.clean", &format!("\"{exe}\" --git-clean")]);
        self.ok(&["config", "filter.frameling.smudge", &format!("\"{exe}\" --git-smudge")]);
        std::fs::write(self.dir.join(".gitattributes"), "*.frameling diff=frameling merge=frameling filter=frameling\n").unwrap();
        self.ok(&["add", ".gitattributes"]);
        self
    }

    /// What git has kept of a file at a commit.
    fn kept(&self, at: &str, file: &str) -> Vec<u8> {
        let out = self.git(&["cat-file", "blob", &format!("{at}:{file}")]);
        assert!(out.status.success());
        out.stdout
    }

    /// The size of everything git keeps, packed as tightly as git packs.
    fn packed_bytes(&self) -> u64 {
        self.ok(&["repack", "-adfq", "--depth=50", "--window=50"]);
        let said = self.ok(&["count-objects", "-v"]);
        let kib: u64 = said.lines().find_map(|l| l.strip_prefix("size-pack: ")).unwrap().trim().parse().unwrap();
        let pack = std::fs::read_dir(self.dir.join(".git/objects/pack")).unwrap().filter_map(|e| e.ok()).find(|e| e.path().extension().is_some_and(|x| x == "pack")).unwrap();
        assert!(pack.metadata().unwrap().len() / 1024 <= kib + 1);
        pack.metadata().unwrap().len()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn walker(doc: &Value) -> &Value {
    doc["layers"].as_array().unwrap().iter().find(|l| l["name"] == "Walker").unwrap()
}

fn add_shape(doc: &mut Value, drawing: &str, id: &str) {
    let shapes = doc["drawings"][drawing]["shapes"].as_array_mut().unwrap();
    let mut s = shapes[0].clone();
    s["id"] = json!(id);
    shapes.push(s);
}

fn has_shape(doc: &Value, drawing: &str, id: &str) -> bool {
    doc["drawings"][drawing]["shapes"].as_array().unwrap().iter().any(|s| s["id"] == id)
}

#[test]
fn git_diff_shows_a_new_stroke_and_git_merge_joins_two_peoples_strokes() {
    let Some(repo) = Repo::new("join") else { return };
    // Saved by the same Frameling as the edits, so the only change is the stroke.
    let base = edited(&golden("template-walk-cycle"), |_, _| {});
    let doc = load_file(&base).unwrap().doc;
    let one = walker(&doc)["cels"][0]["drawingId"].as_str().unwrap().to_string();
    let ours = edited(&base, |d, _| add_shape(d, &one, "mine"));
    let theirs = edited(&base, |d, _| {
        add_shape(d, &one, "theirs");
        d["layers"][0]["name"] = json!("Floor");
    });
    // A folder with a space in it, as people have.
    std::fs::create_dir_all(repo.dir.join("my art")).unwrap();
    let merged = repo.merge("my art/walk.frameling", &base, &ours, &theirs);
    assert!(merged.status.success(), "{}{}", String::from_utf8_lossy(&merged.stdout), String::from_utf8_lossy(&merged.stderr));
    let l = load_file(&repo.read("my art/walk.frameling")).unwrap();
    assert!(l.warnings.is_empty(), "{:?}", l.warnings);
    assert!(has_shape(&l.doc, &one, "mine") && has_shape(&l.doc, &one, "theirs"));
    assert_eq!(l.doc["layers"][0]["name"], "Floor");
    assert!(repo.ok(&["status", "--porcelain"]).trim().is_empty());
    // The diff of our own change is the new stroke: one line added, none taken away.
    let diff = repo.ok(&["diff", "main~2", "main~1", "--", "my art/walk.frameling"]);
    let added: Vec<&str> = diff.lines().filter(|l| l.starts_with('+') && !l.starts_with("+++")).collect();
    assert_eq!(added.len(), 1, "{diff}");
    assert!(added[0].contains("\"id\":\"mine\""), "{diff}");
    assert_eq!(diff.lines().filter(|l| l.starts_with('-') && !l.starts_with("---")).count(), 0, "{diff}");
}

#[test]
fn a_true_clash_leaves_a_file_that_opens_with_both_and_git_waiting() {
    let Some(repo) = Repo::new("clash") else { return };
    let base = golden("template-walk-cycle");
    let doc = load_file(&base).unwrap().doc;
    let one = walker(&doc)["cels"][0]["drawingId"].as_str().unwrap().to_string();
    let ours = edited(&base, |d, _| d["drawings"][&one]["shapes"][0]["color"] = json!("#ff0000"));
    let theirs = edited(&base, |d, _| d["drawings"][&one]["shapes"][0]["color"] = json!("#0000ff"));
    let merged = repo.merge("walk.frameling", &base, &ours, &theirs);
    let said = format!("{}{}", String::from_utf8_lossy(&merged.stdout), String::from_utf8_lossy(&merged.stderr));
    assert!(!merged.status.success(), "{said}");
    assert!(said.contains("Walker, frame 1") && said.contains("Walker (other version)") && said.contains("git add walk.frameling"), "{said}");
    assert!(repo.ok(&["status", "--porcelain"]).contains("UU walk.frameling"));
    // No conflict markers: a drawing that opens, ours in place, theirs on a hidden layer.
    let l = load_file(&repo.read("walk.frameling")).unwrap();
    assert!(l.warnings.is_empty(), "{:?}", l.warnings);
    assert_eq!(l.doc["drawings"][&one]["shapes"][0]["color"], "#ff0000");
    let other = l.doc["layers"].as_array().unwrap().iter().find(|x| x["name"] == "Walker (other version)").unwrap();
    assert_eq!(l.doc["drawings"][other["cels"][0]["drawingId"].as_str().unwrap()]["shapes"][0]["color"], "#0000ff");
    // Adding it is all git needs to carry on.
    repo.ok(&["add", "walk.frameling"]);
    repo.ok(&["commit", "-q", "--no-edit"]);
    assert!(repo.ok(&["status", "--porcelain"]).trim().is_empty());
}

#[test]
fn with_the_filter_git_keeps_a_small_edit_small_and_the_file_on_disk_is_the_saved_one() {
    let base = edited(&golden("template-walk-cycle"), |_, _| {});
    let doc = load_file(&base).unwrap().doc;
    let one = walker(&doc)["cels"][0]["drawingId"].as_str().unwrap().to_string();
    let stroke = edited(&base, |d, _| add_shape(d, &one, "mine"));
    // What one more stroke costs, with the filter and without.
    let cost = |filter: bool| -> Option<u64> {
        let repo = Repo::new(if filter { "small" } else { "plain" })?;
        let repo = if filter { repo.with_filter() } else { repo };
        repo.commit("walk.frameling", &base, "the drawing");
        let before = repo.packed_bytes();
        repo.commit("walk.frameling", &stroke, "a stroke");
        let grew = repo.packed_bytes() - before;
        if filter {
            // Git keeps it unsqueezed, and it is still a drawing.
            let kept = repo.kept("HEAD", "walk.frameling");
            assert!(fl_format::git::store::is_unsqueezed(&kept) && load_file(&kept).unwrap().warnings.is_empty());
            // Checked out afresh, the file on disk is the file that was saved, and git sees nothing to commit.
            repo.ok(&["checkout", "-q", "HEAD~1"]);
            assert!(repo.read("walk.frameling") == base, "the older file came out changed");
            repo.ok(&["checkout", "-q", "main"]);
            assert!(repo.read("walk.frameling") == stroke, "the file came out changed");
            assert!(repo.ok(&["status", "--porcelain"]).trim().is_empty());
        }
        Some(grew)
    };
    let (Some(small), Some(plain)) = (cost(true), cost(false)) else { return };
    eprintln!("one more stroke: {small} bytes kept with the filter, {plain} without");
    assert!(small * 4 < plain, "the filter should keep a stroke at least four times smaller ({small} against {plain})");
}

#[test]
fn with_the_filter_a_merge_is_kept_in_gits_form_and_lands_on_disk_as_saved() {
    let Some(repo) = Repo::new("filtered-join") else { return };
    let repo = repo.with_filter();
    let base = edited(&golden("template-walk-cycle"), |_, _| {});
    let doc = load_file(&base).unwrap().doc;
    let one = walker(&doc)["cels"][0]["drawingId"].as_str().unwrap().to_string();
    let ours = edited(&base, |d, _| add_shape(d, &one, "mine"));
    let theirs = edited(&base, |d, _| add_shape(d, &one, "theirs"));
    let merged = repo.merge("walk.frameling", &base, &ours, &theirs);
    assert!(merged.status.success(), "{}{}", String::from_utf8_lossy(&merged.stdout), String::from_utf8_lossy(&merged.stderr));
    assert!(repo.ok(&["status", "--porcelain"]).trim().is_empty());
    assert!(fl_format::git::store::is_unsqueezed(&repo.kept("HEAD", "walk.frameling")));
    let on_disk = repo.read("walk.frameling");
    assert!(!fl_format::git::store::is_unsqueezed(&on_disk));
    let l = load_file(&on_disk).unwrap();
    assert!(l.warnings.is_empty() && has_shape(&l.doc, &one, "mine") && has_shape(&l.doc, &one, "theirs"));
}
