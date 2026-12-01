//! Finding, fetching and putting in place a newer Frameling (today's `src/update/` and `src/main/update.ts`, with Barro's `update.rs`
//! as the skeleton). No window code here: `card.rs` asks the questions and shows the progress, this file does the work, and the
//! network and the disk are only touched on worker threads.
//!
//! Nothing here runs unless the build says so (`enabled`): a copy made without `FRAMELING_UPDATES=1` never looks, never asks and has
//! no way to replace itself. The release workflow sets it from a repository variable, so it can stay off while the native app is
//! still being tried out beside the Electron one.
//!
//! Which release is offered: the native installers are extra files on the same GitHub release as the Electron ones, named
//! `frameling-native-<version>-<platform>.<ext>` (`docs/releasing-native.md` lists them). The version is read from those names, not
//! from the release's tag (the tags are `build-<date>-<commit>`). Only published releases count, so a draft being tried out is never
//! offered to anyone.
//!
//! Nothing is installed unless the download's size matches what GitHub lists and its sha256 matches the checksums file in the same
//! release. That catches a cut-short or damaged download; it can't catch a release someone with write access to the repository has
//! tampered with, since the checksums sit beside the files. The builds are not signed yet.

use std::cmp::Ordering as Cmp;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// The repository releases are read from. `FRAMELING_UPDATE_REPO` at build time points a build somewhere else (a fork).
pub const REPO: &str = match option_env!("FRAMELING_UPDATE_REPO") {
    Some(r) => r,
    None => "schme16/frameling",
};

/// Where people go to download by hand.
pub fn releases_page() -> String {
    format!("https://github.com/{REPO}/releases")
}

fn list_url() -> String {
    format!("https://api.github.com/repos/{REPO}/releases?per_page=20")
}

/// Whether this build may look for updates at all. Off unless the build environment said `FRAMELING_UPDATES=1`, or someone is
/// pointing a copy at a test server by hand (`FRAMELING_UPDATE_URL`).
pub fn enabled() -> bool {
    on_at_build() || test_server().is_some()
}

fn on_at_build() -> bool {
    matches!(option_env!("FRAMELING_UPDATES"), Some("1" | "true" | "yes"))
}

fn test_server() -> Option<String> {
    std::env::var("FRAMELING_UPDATE_URL").ok().filter(|u| !u.is_empty())
}

// ---------------------------------------------------------------------------------------------
// Versions

/// A version as `Cargo.toml` and the file names write it: `0.2.0`, `v0.2.0`, `1.0.0-beta.1`.
#[derive(Clone, Debug)]
pub struct Version {
    /// As it appears in the file names (no leading `v`).
    raw: String,
    core: [u64; 3],
    pre: Vec<String>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let raw = text.trim().trim_start_matches('v');
        // Build metadata (`+abc`) never changes which version is newer.
        let (main, _) = raw.split_once('+').unwrap_or((raw, ""));
        let (core, pre) = main.split_once('-').map_or((main, None), |(c, p)| (c, Some(p)));
        let mut nums = core.split('.');
        let mut core = [0u64; 3];
        for n in &mut core {
            let part = nums.next()?;
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            *n = part.parse().ok()?;
        }
        if nums.next().is_some() {
            return None;
        }
        let pre: Vec<String> = match pre {
            Some(p) => p.split('.').map(str::to_string).collect(),
            None => Vec::new(),
        };
        // The text goes into file names and paths, so nothing odd gets through.
        if pre.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
            return None;
        }
        if !raw.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+')) {
            return None;
        }
        Some(Version { raw: raw.to_string(), core, pre })
    }

    pub fn current() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo.toml's version is a version")
    }

    pub fn text(&self) -> &str {
        &self.raw
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Version) -> bool {
        self.cmp(other) == Cmp::Equal
    }
}
impl Eq for Version {}
impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Version) -> Option<Cmp> {
        Some(self.cmp(other))
    }
}
impl Ord for Version {
    /// Semver's order: the numbers first, then a release beats its own pre-releases, and pre-release parts compare as numbers when
    /// both are numbers, otherwise as text, with a shorter list first.
    fn cmp(&self, other: &Version) -> Cmp {
        self.core.cmp(&other.core).then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Cmp::Equal,
            (true, false) => Cmp::Greater,
            (false, true) => Cmp::Less,
            (false, false) => {
                for (a, b) in self.pre.iter().zip(&other.pre) {
                    let o = match (a.parse::<u64>(), b.parse::<u64>()) {
                        (Ok(x), Ok(y)) => x.cmp(&y),
                        (Ok(_), Err(_)) => Cmp::Less,
                        (Err(_), Ok(_)) => Cmp::Greater,
                        (Err(_), Err(_)) => a.cmp(b),
                    };
                    if o != Cmp::Equal {
                        return o;
                    }
                }
                self.pre.len().cmp(&other.pre.len())
            }
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Which build is this

/// The four builds the release workflow makes that a copy can replace itself with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    WindowsZip,
    MacZip,
    AppImage,
    Tarball,
}

/// The first part of every native file name on a release.
pub const NAME_PREFIX: &str = "frameling-native-";

impl Kind {
    /// Which file suits this machine, from its system, its processor and whether it is running from an AppImage.
    pub fn detect(os: &str, arch: &str, appimage: bool) -> Option<Kind> {
        match (os, arch) {
            ("windows", "x86_64") => Some(Kind::WindowsZip),
            ("macos", _) => Some(Kind::MacZip),
            ("linux", "x86_64") => Some(if appimage { Kind::AppImage } else { Kind::Tarball }),
            _ => None,
        }
    }

    /// What follows the version in the file's name.
    fn suffix(self) -> &'static str {
        match self {
            Kind::WindowsZip => "windows-x86_64.zip",
            Kind::MacZip => "macos-universal.zip",
            Kind::AppImage => "linux-x86_64.AppImage",
            Kind::Tarball => "linux-x86_64.tar.gz",
        }
    }

    /// `frameling-native-<version>-<platform>.<ext>`, exactly as `docs/releasing-native.md` lists them.
    pub fn file_name(self, version: &str) -> String {
        format!("{NAME_PREFIX}{version}-{}", self.suffix())
    }

    /// The program inside the archive, for the two that hold a folder.
    fn inner_dir(self, version: &str) -> Option<String> {
        match self {
            Kind::WindowsZip => Some(format!("{NAME_PREFIX}{version}-windows-x86_64")),
            Kind::Tarball => Some(format!("{NAME_PREFIX}{version}-linux-x86_64")),
            Kind::MacZip | Kind::AppImage => None,
        }
    }

    fn program(self) -> &'static str {
        if self == Kind::WindowsZip { "frameling.exe" } else { "frameling" }
    }
}

/// The version in a native file's name, when the name is `frameling-native-<version>-<suffix>`.
pub fn version_in_name(name: &str, kind: Kind) -> Option<Version> {
    let rest = name.strip_prefix(NAME_PREFIX)?;
    let version = rest.strip_suffix(kind.suffix())?.strip_suffix('-')?;
    Version::parse(version)
}

pub fn sums_name(version: &str) -> String {
    format!("{NAME_PREFIX}{version}-SHA256SUMS.txt")
}

/// What would be replaced, and how to start it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub kind: Kind,
    /// The file (or the `.app` folder) that is replaced.
    pub path: PathBuf,
    /// What to start afterwards.
    pub restart: PathBuf,
}

impl Target {
    pub fn detect(kind: Kind) -> Option<Target> {
        if let Some(p) = std::env::var_os("FRAMELING_UPDATE_TARGET") {
            let path = PathBuf::from(p);
            return Some(Target { kind, restart: path.clone(), path });
        }
        match kind {
            Kind::AppImage => {
                let path = PathBuf::from(std::env::var_os("APPIMAGE")?);
                Some(Target { kind, restart: path.clone(), path })
            }
            Kind::Tarball | Kind::WindowsZip => {
                let path = std::env::current_exe().ok()?.canonicalize().ok()?;
                Some(Target { kind, restart: path.clone(), path })
            }
            Kind::MacZip => {
                let bundle = mac_bundle(&std::env::current_exe().ok()?.canonicalize().ok()?)?;
                Some(Target { kind, restart: bundle.clone(), path: bundle })
            }
        }
    }

    /// Whether Frameling can put files beside what it replaces (a copy in `/usr/bin` or `Program Files` owned by someone else can't).
    pub fn writable(&self) -> bool {
        let Some(dir) = self.path.parent() else { return false };
        let probe = dir.join(format!(".frameling-probe-{}", std::process::id()));
        let ok = File::create(&probe).is_ok();
        let _ = fs::remove_file(&probe);
        ok
    }

    fn work_dir(&self) -> PathBuf {
        self.path.parent().map_or_else(|| PathBuf::from("."), Path::to_path_buf)
    }
}

/// `/Applications/Frameling.app` from `/Applications/Frameling.app/Contents/MacOS/frameling`.
pub fn mac_bundle(exe: &Path) -> Option<PathBuf> {
    let bundle = exe.parent()?.parent()?.parent()?;
    (bundle.extension()? == "app" && exe.parent()?.file_name()? == "MacOS").then(|| bundle.to_path_buf())
}

// ---------------------------------------------------------------------------------------------
// The release

#[derive(Deserialize, Debug)]
pub struct ApiRelease {
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ApiAsset {
    pub name: String,
    #[serde(default)]
    pub size: u64,
    pub browser_download_url: String,
}

/// Everything needed to install: the build for this machine and the checksums to hold it to.
#[derive(Clone, Debug)]
pub struct Plan {
    pub asset: ApiAsset,
    pub sums: ApiAsset,
    pub target: Target,
}

/// A published release with a newer native build.
#[derive(Clone, Debug)]
pub struct Release {
    pub version: Version,
    /// The release's page, for reading the notes and for downloading by hand.
    pub page: String,
    pub notes: String,
    /// `None` when Frameling can't swap itself in (no build for this machine, no checksums, nowhere it can write): then it only
    /// points at the page, and `why` says why in plain words.
    pub plan: Option<Plan>,
    pub why: String,
}

/// The start of the release notes, for the card: a dozen lines at most, with the Markdown marks taken off.
pub fn notes_lines(body: &str, max: usize) -> (Vec<(bool, String)>, bool) {
    let mut all: Vec<(bool, String)> = Vec::new();
    let mut fenced = false;
    for raw in body.replace('\r', "").lines() {
        let mut t = raw.trim().to_string();
        if t.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced || t.is_empty() || t.starts_with("<!--") || (t.len() >= 3 && t.chars().all(|c| c == '-' || c == '*' || c == '_')) {
            continue;
        }
        let mut heading = false;
        if t.starts_with('#') {
            heading = true;
            t = t.trim_start_matches('#').trim().to_string();
        } else if let Some(rest) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ ")) {
            t = rest.to_string();
        }
        // Links keep their words, pictures go, and the emphasis marks go.
        let t = strip_links(&t).replace(['*', '`'], "").split_whitespace().collect::<Vec<_>>().join(" ");
        if t.is_empty() {
            continue;
        }
        let t = if t.chars().count() > 220 { t.chars().take(219).collect::<String>().trim_end().to_string() + "..." } else { t };
        all.push((heading, t));
    }
    let more = all.len() > max;
    all.truncate(max);
    (all, more)
}

/// `[words](address)` becomes `words`, and `![picture](address)` goes.
fn strip_links(text: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let image = chars[i] == '!' && chars.get(i + 1) == Some(&'[');
        if chars[i] == '[' || image {
            let start = if image { i + 1 } else { i };
            if let Some(close) = chars[start..].iter().position(|c| *c == ']') {
                let close = start + close;
                if chars.get(close + 1) == Some(&'(') {
                    if let Some(end) = chars[close + 2..].iter().position(|c| *c == ')') {
                        if !image {
                            out.extend(&chars[start + 1..close]);
                        }
                        i = close + 2 + end + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Asking GitHub

/// Where the check goes, and for what.
#[derive(Clone, Debug)]
pub struct Env {
    pub url: String,
    pub current: Version,
    /// What this machine would replace, if there is a build for it.
    pub target: Option<Target>,
    /// Plain `http://` is only allowed when `FRAMELING_UPDATE_URL` was set by hand (a test server).
    pub allow_http: bool,
}

impl Env {
    pub fn from_process() -> Env {
        let over = test_server();
        let appimage = std::env::var_os("APPIMAGE").is_some_and(|p| Path::new(&p).is_file());
        let kind = Kind::detect(std::env::consts::OS, std::env::consts::ARCH, appimage);
        Env { allow_http: over.is_some(), url: over.unwrap_or_else(list_url), current: Version::current(), target: kind.and_then(Target::detect) }
    }
}

/// Why a check found nothing, so the caller can say so (when you asked) or stay quiet (when it looked by itself).
#[derive(Debug)]
pub enum CheckError {
    /// No answer at all: offline, or GitHub unreachable.
    Offline(String),
    /// GitHub answered with something other than a list of releases (rate limited, say).
    Status(u16),
    /// An answer that is not a list of releases we understand.
    Odd(String),
}

impl CheckError {
    /// The technical side, for the log (the card says it in plain words).
    pub fn detail(&self) -> String {
        match self {
            CheckError::Offline(e) | CheckError::Odd(e) => e.clone(),
            CheckError::Status(s) => format!("HTTP {s}"),
        }
    }
}

impl std::fmt::Display for CheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CheckError::Offline(_) => write!(f, "Frameling couldn't reach GitHub. Are you online?"),
            CheckError::Status(403 | 429) => write!(f, "GitHub is limiting requests for now. Try again in a little while."),
            CheckError::Status(404) => write!(f, "There are no releases to look at yet."),
            CheckError::Status(s) => write!(f, "GitHub answered with {s}."),
            CheckError::Odd(_) => write!(f, "GitHub's answer wasn't a list of releases."),
        }
    }
}

fn agent(env: &Env, whole: Duration) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_recv_body(Some(whole))
        .https_only(!env.allow_http)
        .http_status_as_error(false)
        .user_agent(format!("frameling-native/{}", env!("CARGO_PKG_VERSION")))
        .build();
    ureq::Agent::new_with_config(config)
}

/// What a look at the releases found.
#[derive(Debug)]
pub enum Verdict {
    /// Nothing newer than this copy.
    Newest,
    /// A newer one, but you skipped that version.
    Skipped(Release),
    /// A newer one, but you put it off for this run.
    Later(Release),
    Offer(Release),
}

/// Asks GitHub for the recent releases and says what to do about them. `skipped` is a version put away for good, `later` one put
/// off for this run, and `manual` means you asked, so neither counts.
pub fn check(env: &Env, skipped: &str, later: &str, manual: bool) -> Result<Verdict, CheckError> {
    let mut resp = agent(env, Duration::from_secs(30)).get(&env.url).header("Accept", "application/vnd.github+json").call().map_err(|e| CheckError::Offline(e.to_string()))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(CheckError::Status(status));
    }
    let text = resp.body_mut().with_config().limit(8 << 20).read_to_string().map_err(|e| CheckError::Odd(e.to_string()))?;
    let list: Vec<ApiRelease> = serde_json::from_str(&text).map_err(|e| CheckError::Odd(e.to_string()))?;
    Ok(decide(env, list, skipped, later, manual))
}

/// The newest published release with a native build newer than this copy, put through what you said about it. Pure.
pub fn decide(env: &Env, list: Vec<ApiRelease>, skipped: &str, later: &str, manual: bool) -> Verdict {
    // Which file names to look for: this machine's, or (when no build suits this machine) any native build, so the page is still offered.
    let kinds: Vec<Kind> = match &env.target {
        Some(t) => vec![t.kind],
        None => vec![Kind::AppImage, Kind::WindowsZip, Kind::MacZip],
    };
    let mut best: Option<(Version, ApiRelease)> = None;
    for r in list {
        if r.draft || r.prerelease {
            continue;
        }
        let Some(v) = r.assets.iter().find_map(|a| kinds.iter().find_map(|k| version_in_name(&a.name, *k))) else { continue };
        if v <= env.current || best.as_ref().is_some_and(|(b, _)| v <= *b) {
            continue;
        }
        best = Some((v, r));
    }
    let Some((version, api)) = best else { return Verdict::Newest };
    let release = release_from(env, version, api);
    let same = |text: &str| Version::parse(text).is_some_and(|v| v == release.version);
    if !manual {
        if !skipped.is_empty() && same(skipped) {
            return Verdict::Skipped(release);
        }
        if !later.is_empty() && same(later) {
            return Verdict::Later(release);
        }
    }
    Verdict::Offer(release)
}

fn release_from(env: &Env, version: Version, api: ApiRelease) -> Release {
    let mut why = String::new();
    let plan = match &env.target {
        None => {
            why = "Frameling can't swap this copy by itself. Get the new one from the page.".to_string();
            None
        }
        Some(target) => {
            let want = target.kind.file_name(version.text());
            let sums = sums_name(version.text());
            let find = |name: &str| api.assets.iter().find(|a| a.name == name).cloned();
            // Downloads only come from https (or the test server), whatever the release's JSON says.
            let ok = |u: &str| u.starts_with("https://") || (env.allow_http && u.starts_with("http://"));
            match (find(&want).filter(|a| a.size > 0), find(&sums)) {
                (Some(asset), Some(sums)) if ok(&asset.browser_download_url) && ok(&sums.browser_download_url) => {
                    if target.writable() {
                        Some(Plan { asset, sums, target: target.clone() })
                    } else {
                        why = "This copy sits somewhere Frameling can't change, so it can't swap itself. Get the new one from the page.".to_string();
                        None
                    }
                }
                _ => {
                    why = "This release has no file Frameling can check and swap in, so get it from the page.".to_string();
                    None
                }
            }
        }
    };
    let page = if api.html_url.starts_with("https://") { api.html_url } else { releases_page() };
    Release { version, page, notes: api.body.unwrap_or_default().chars().take(8000).collect(), plan, why }
}

// ---------------------------------------------------------------------------------------------
// Getting it and putting it in

/// How far along the worker is, read by the card each frame.
#[derive(Default)]
pub struct Shared {
    pub done: AtomicU64,
    pub total: AtomicU64,
    stage: AtomicU8,
    pub cancel: AtomicBool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Downloading,
    Checking,
    Installing,
}

impl Shared {
    pub fn stage(&self) -> Stage {
        match self.stage.load(Ordering::Relaxed) {
            0 => Stage::Downloading,
            1 => Stage::Checking,
            _ => Stage::Installing,
        }
    }
    fn set(&self, s: Stage) {
        self.stage.store(s as u8, Ordering::Relaxed);
    }
    /// 0 to 100 for the bar.
    pub fn percent(&self) -> f32 {
        let total = self.total.load(Ordering::Relaxed).max(1);
        (self.done.load(Ordering::Relaxed) as f32 / total as f32 * 100.0).clamp(0.0, 100.0)
    }
}

/// The reader gave up because you pressed Cancel.
#[derive(Debug)]
pub struct Cancelled;
impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cancelled")
    }
}
impl std::error::Error for Cancelled {}

/// Streams `url` into `dest`, counting and hashing as it goes. Gives back the sha256 in hex.
fn download(env: &Env, url: &str, dest: &Path, expect: u64, shared: &Shared) -> Result<String> {
    let mut resp = agent(env, Duration::from_secs(30 * 60)).get(url).call().context("couldn't reach the download")?;
    if resp.status().as_u16() != 200 {
        bail!("the download answered {}", resp.status().as_u16());
    }
    let mut reader = resp.body_mut().with_config().limit(expect + 1).reader();
    let mut file = File::create(dest).with_context(|| format!("couldn't create {}", dest.display()))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 64 << 10];
    let mut got = 0u64;
    loop {
        if shared.cancel.load(Ordering::Relaxed) {
            return Err(Cancelled.into());
        }
        let n = reader.read(&mut buf).context("the download stopped part way")?;
        if n == 0 {
            break;
        }
        got += n as u64;
        if got > expect {
            bail!("the download is bigger than the {expect} bytes GitHub lists");
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n]).context("couldn't write the download (is the disk full?)")?;
        shared.done.store(got, Ordering::Relaxed);
    }
    if got != expect {
        bail!("the download was cut short ({got} of {expect} bytes)");
    }
    file.sync_all().ok();
    Ok(hex(&hash.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The checksum for `name` in a file written by `sha256sum` (`<hash>  <name>`, or `<hash> *<name>`).
pub fn parse_sums(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (hash, rest) = l.trim().split_once(char::is_whitespace)?;
        let file = rest.trim_start().trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hash.to_ascii_lowercase())
    })
}

fn sums_for(env: &Env, plan: &Plan) -> Result<String> {
    let mut resp = agent(env, Duration::from_secs(30)).get(&plan.sums.browser_download_url).call().context("couldn't reach the checksums")?;
    if resp.status().as_u16() != 200 {
        bail!("the checksums answered {}", resp.status().as_u16());
    }
    let text = resp.body_mut().with_config().limit(1 << 20).read_to_string().context("couldn't read the checksums")?;
    parse_sums(&text, &plan.asset.name).ok_or_else(|| anyhow!("the release's checksums don't list {}", plan.asset.name))
}

/// Downloads, checks and swaps in the new build. Progress goes to `shared`; every temporary file is gone afterwards, success or not.
pub fn install(env: &Env, release: &Release, shared: &Shared) -> Result<()> {
    let plan = release.plan.as_ref().ok_or_else(|| anyhow!("there is no build here to install"))?;
    let version = release.version.text();
    let dir = plan.target.work_dir();
    let part = dir.join(format!(".frameling-update-{version}.part"));
    let staged = dir.join(format!(".frameling-update-{version}.new"));
    shared.total.store(plan.asset.size, Ordering::Relaxed);
    shared.done.store(0, Ordering::Relaxed);
    shared.set(Stage::Downloading);
    let result = (|| -> Result<()> {
        let want = sums_for(env, plan)?;
        let got = download(env, &plan.asset.browser_download_url, &part, plan.asset.size, shared)?;
        shared.set(Stage::Checking);
        if got != want {
            bail!("the download doesn't match its checksum, so it wasn't installed");
        }
        if shared.cancel.load(Ordering::Relaxed) {
            return Err(Cancelled.into());
        }
        shared.set(Stage::Installing);
        install_archive(&plan.target, version, &part, &staged)
    })();
    let _ = fs::remove_file(&part);
    let _ = fs::remove_file(&staged);
    let _ = fs::remove_dir_all(&staged);
    result
}

/// Puts what was downloaded (already checked) in place of `target`. `staged` is where it is unpacked first, on the same disk so the
/// final step is a rename.
pub fn install_archive(target: &Target, version: &str, archive: &Path, staged: &Path) -> Result<()> {
    let dir = target.kind.inner_dir(version).unwrap_or_default();
    match target.kind {
        Kind::AppImage => {
            let mut magic = [0u8; 4];
            File::open(archive)?.read_exact(&mut magic).ok();
            if &magic != b"\x7fELF" {
                bail!("the download isn't a program");
            }
            copy_mode(&target.path, archive);
            swap_file(archive, &target.path, cfg!(windows))
        }
        Kind::Tarball | Kind::WindowsZip => {
            let inner = format!("{dir}/{}", target.kind.program());
            // The help pictures and clips sit beside the program, so a newer program is not left with last version's.
            let help_new = target.work_dir().join(format!(".frameling-update-{version}.help"));
            let beside = target.work_dir().join("help");
            let _ = fs::remove_dir_all(&help_new);
            let unpacked_help = if beside.is_dir() {
                let ok = if target.kind == Kind::Tarball { extract_tar_folder(archive, &format!("{dir}/help"), &help_new) } else { extract_zip_folder(archive, &format!("{dir}/help"), &help_new) };
                ok.is_ok()
            } else {
                false
            };
            let program = if target.kind == Kind::Tarball { extract_tar_entry(archive, &inner, staged) } else { extract_zip_entry(archive, &inner, staged) };
            if let Err(e) = program {
                let _ = fs::remove_dir_all(&help_new);
                return Err(e);
            }
            copy_mode(&target.path, staged);
            swap_file(staged, &target.path, cfg!(windows))?;
            // The program is in. The pictures are a nicety: if they can't go in, the program is still the new one.
            if unpacked_help {
                if let Err(e) = swap_folder(&help_new, &beside) {
                    log::warn!("the new help pictures didn't go in: {e:#}");
                }
            }
            let _ = fs::remove_dir_all(&help_new);
            Ok(())
        }
        Kind::MacZip => {
            let _ = fs::remove_dir_all(staged);
            extract_zip_folder(archive, "Frameling.app", staged)?;
            swap_folder(staged, &target.path)
        }
    }
}

/// Gives `new` the permissions of the file it replaces (or plain executable), so a moved-aside copy doesn't lose its run bit.
fn copy_mode(like: &Path, new: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(like).map_or(0o755, |m| m.permissions().mode() & 0o777) | 0o111;
        let _ = fs::set_permissions(new, fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    let _ = (like, new);
}

/// `new` takes the place of `target`. Linux and macOS rename straight over a running program (the old copy lives on for the process
/// that has it open). Windows won't allow that but will rename a running .exe, so the old one is moved aside first
/// (`frameling.exe.old`, deleted at the next start) and moved back if the second step fails.
pub fn swap_file(new: &Path, target: &Path, move_aside: bool) -> Result<()> {
    if !move_aside {
        return fs::rename(new, target).with_context(|| format!("couldn't put the new build at {}", target.display()));
    }
    let aside = old_name(target);
    let _ = fs::remove_file(&aside);
    fs::rename(target, &aside).with_context(|| format!("couldn't move {} aside", target.display()))?;
    if let Err(e) = fs::rename(new, target) {
        let _ = fs::rename(&aside, target);
        return Err(e).with_context(|| format!("couldn't put the new build at {}", target.display()));
    }
    Ok(())
}

fn old_name(target: &Path) -> PathBuf {
    let mut name = target.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".old");
    target.with_file_name(name)
}

/// The same for a folder (the Mac app, or the help folder): the old one is renamed out of the way, the new one renamed in, then the
/// old one deleted.
pub fn swap_folder(new: &Path, target: &Path) -> Result<()> {
    let mut name = target.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(format!(".old-{}", std::process::id()));
    let aside = target.with_file_name(name);
    let _ = fs::remove_dir_all(&aside);
    fs::rename(target, &aside).with_context(|| format!("couldn't move {} aside", target.display()))?;
    if let Err(e) = fs::rename(new, target) {
        let _ = fs::rename(&aside, target);
        return Err(e).with_context(|| format!("couldn't put the new folder at {}", target.display()));
    }
    let _ = fs::remove_dir_all(&aside);
    Ok(())
}

/// Deletes the `.old` copy a Windows update left behind, once the process that was using it is gone. Called at start-up.
pub fn tidy_after_update() {
    if cfg!(windows) {
        if let Ok(exe) = std::env::current_exe() {
            let _ = fs::remove_file(old_name(&exe));
        }
    }
}

fn extract_tar_entry(archive: &Path, inner: &str, dest: &Path) -> Result<()> {
    let gz = flate2::read::GzDecoder::new(File::open(archive)?);
    let mut tar = tar::Archive::new(gz);
    for entry in tar.entries().context("the download isn't a tarball")? {
        let mut entry = entry?;
        if entry.path()?.to_str() == Some(inner) {
            let mut out = File::create(dest)?;
            std::io::copy(&mut entry, &mut out)?;
            out.sync_all().ok();
            return Ok(());
        }
    }
    bail!("{inner} isn't in the download")
}

/// Unpacks the folder `top` of a tarball into `dest`, refusing any name that climbs out.
fn extract_tar_folder(archive: &Path, top: &str, dest: &Path) -> Result<()> {
    let gz = flate2::read::GzDecoder::new(File::open(archive)?);
    let mut tar = tar::Archive::new(gz);
    for entry in tar.entries().context("the download isn't a tarball")? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let Ok(rel) = path.strip_prefix(top) else { continue };
        if rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
            bail!("the download has a file name that points outside its folder");
        }
        let out = dest.join(rel);
        if entry.header().entry_type().is_dir() {
            fs::create_dir_all(&out)?;
        } else if entry.header().entry_type().is_file() {
            if let Some(d) = out.parent() {
                fs::create_dir_all(d)?;
            }
            let mut file = File::create(&out)?;
            std::io::copy(&mut entry, &mut file)?;
        }
    }
    if !dest.is_dir() {
        bail!("{top} isn't in the download");
    }
    Ok(())
}

fn extract_zip_entry(archive: &Path, inner: &str, dest: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(File::open(archive)?).context("the download isn't a zip")?;
    let mut entry = zip.by_name(inner).map_err(|_| anyhow!("{inner} isn't in the download"))?;
    let mut out = File::create(dest)?;
    std::io::copy(&mut entry, &mut out)?;
    out.sync_all().ok();
    Ok(())
}

/// Unpacks the folder `top` of a zip into `dest`, keeping run bits and symbolic links, and refusing any name that climbs out.
fn extract_zip_folder(archive: &Path, top: &str, dest: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(File::open(archive)?).context("the download isn't a zip")?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.enclosed_name().ok_or_else(|| anyhow!("the download has a file name that points outside its folder"))?;
        let Ok(rel) = name.strip_prefix(top) else { continue };
        let out = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(dir) = out.parent() {
            fs::create_dir_all(dir)?;
        }
        let mode = entry.unix_mode();
        if mode.is_some_and(|m| m & 0o170000 == 0o120000) {
            let mut link = String::new();
            entry.read_to_string(&mut link)?;
            #[cfg(unix)]
            std::os::unix::fs::symlink(link, &out)?;
            #[cfg(not(unix))]
            let _ = link;
            continue;
        }
        let mut file = File::create(&out)?;
        std::io::copy(&mut entry, &mut file)?;
        #[cfg(unix)]
        if let Some(m) = mode {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&out, fs::Permissions::from_mode(m & 0o777))?;
        }
    }
    if !dest.is_dir() {
        bail!("{top} isn't in the download");
    }
    Ok(())
}

/// Starts the new Frameling. The caller closes this one straight after, once nothing unsaved is left.
pub fn restart(target: &Target) -> Result<()> {
    let mut cmd = if target.kind == Kind::MacZip {
        let mut c = std::process::Command::new("open");
        c.arg("-n").arg(&target.restart);
        c
    } else {
        std::process::Command::new(&target.restart)
    };
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    cmd.spawn().with_context(|| format!("couldn't start {}", target.restart.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests;
