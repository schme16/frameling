//! Two jobs at build time, both only when asked, so a plain `cargo build` needs nothing:
//!
//! - The release switches (`FRAMELING_UPDATES`, `FRAMELING_INGEST_KEY`, `FRAMELING_INGEST_URL`) are read by `option_env!` in
//!   `app/release/`, so the build has to run again when one of them changes.
//! - `FRAMELING_ICO` names a .ico file, which goes into the Windows .exe so Explorer and the taskbar show it before the window opens.

fn main() {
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
