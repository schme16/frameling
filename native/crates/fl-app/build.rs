//! Three jobs at build time. The help words: every `native/data/help/<id>.md` is listed into `help_bodies.rs`, so adding a topic
//! is adding a file. The other two, both only when asked, so a plain `cargo build` needs nothing:
//!
//! - The release switches (`FRAMELING_UPDATES`, `FRAMELING_INGEST_KEY`, `FRAMELING_INGEST_URL`) are read by `option_env!` in
//!   `app/release/`, so the build has to run again when one of them changes.
//! - `FRAMELING_ICO` names a .ico file, which goes into the Windows .exe so Explorer and the taskbar show it before the window opens.

fn main() {
    help_bodies();
    for v in ["FRAMELING_UPDATES", "FRAMELING_UPDATE_REPO", "FRAMELING_INGEST_KEY", "FRAMELING_INGEST_URL", "FRAMELING_ICO"] {
        println!("cargo:rerun-if-env-changed={v}");
    }
    println!("cargo:rerun-if-changed=build.rs");
    if let Some(ico) = std::env::var_os("FRAMELING_ICO") {
        println!("cargo:rerun-if-changed={}", std::path::Path::new(&ico).display());
        embed(&ico);
    }
}

#[cfg(windows)]
fn embed(ico: &std::ffi::OsStr) {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon(&ico.to_string_lossy());
    res.set("ProductName", "Frameling");
    res.set("FileDescription", "Frameling, draw and animate 2D art");
    res.compile().expect("compile the Windows resources (the icon)");
}

// Built on Linux or macOS there is no resource compiler to ask, so the icon waits for a Windows build.
#[cfg(not(windows))]
fn embed(_ico: &std::ffi::OsStr) {}

/// `pub static HELP_BODIES: &[(&str, &str)]`, one `(id, include_str!(file))` a topic, sorted by id.
fn help_bodies() {
    let dir = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../data/help");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("native/data/help")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    files.sort();
    let mut out = String::from("pub static HELP_BODIES: &[(&str, &str)] = &[\n");
    for p in &files {
        let id = p.file_stem().unwrap().to_string_lossy();
        out.push_str(&format!("    ({id:?}, include_str!({:?})),\n", p.display().to_string()));
    }
    out.push_str("];\n");
    std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("help_bodies.rs"), out).unwrap();
}
