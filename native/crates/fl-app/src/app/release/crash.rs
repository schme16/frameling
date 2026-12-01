//! Spotting a crash, and saving what we can as it happens (today's `src/main/crashMarker.ts`, and more).
//!
//! A small file in the config folder is written when Frameling starts and taken away when it quits properly, so a hard kill, a power
//! cut or a bug that stops the app leaves it behind and the next start finds it. It never claims a crash when there wasn't one: a clean
//! quit leaves nothing behind, another copy that is still running is left alone, and a file that doesn't read cleanly counts as no
//! crash.
//!
//! Beyond the autosave (which copies unsaved work every minute or so):
//! - the **crash note** on the next start says Frameling stopped, offers the work that was saved, and offers the notes (`card.rs`);
//! - the **panic hook** notes what went wrong in the marker and, as the app falls over, saves the drawing as it is right then (the
//!   autosave copy, written at once rather than at the next tick), so the work offered is from the moment of the bug.
//!
//! Everything here is plain functions over a folder, so it can be tested without a window.

use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The marker for the run in progress (or, after a quit that followed a bug, for the run that ended).
pub const MARKER_FILE: &str = "running.json";
/// The notes of the last crash found, kept until a newer one replaces them, so the command can still send them.
pub const LAST_FILE: &str = "last-crash.json";

/// How often the run says it is still here (`beat`).
pub const BEAT_SECS: f64 = 30.0;
/// The computer's clock and its start time are only so exact, so a restart has to be clearly after the last sign of life.
const BOOT_SLACK_MS: u64 = 120_000;
const MAX_EVENTS: usize = 10;
const MAX_LINE: usize = 300;
/// A crash older than this is not met on its own (the note would be for something long forgotten). The command still can.
pub const FRESH_DAYS: u64 = 7;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Alive {
    pub at: u64,
    #[serde(rename = "peakMB", default, skip_serializing_if = "Option::is_none")]
    pub peak_mb: Option<u64>,
    #[serde(rename = "lowestFreeMB", default, skip_serializing_if = "Option::is_none")]
    pub lowest_free_mb: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Marker {
    pub v: u8,
    /// `running` while the app is open; `closed` is only left behind when a bug stopped something during that run.
    pub state: String,
    pub pid: u32,
    #[serde(rename = "startedAt")]
    pub started_at: u64,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub platform: String,
    /// Plain lines about what went wrong in the run.
    #[serde(default)]
    pub events: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alive: Option<Alive>,
}

/// A few numbers about a run that did not end properly, and one yes or no.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct RunFacts {
    #[serde(rename = "ranMinutes", default, skip_serializing_if = "Option::is_none")]
    pub ran_minutes: Option<u64>,
    #[serde(rename = "peakMB", default, skip_serializing_if = "Option::is_none")]
    pub peak_mb: Option<u64>,
    #[serde(rename = "lowestFreeMB", default, skip_serializing_if = "Option::is_none")]
    pub lowest_free_mb: Option<u64>,
    /// The computer started again after the last sign of life (a restart or a power cut, as against Frameling alone being stopped).
    #[serde(default)]
    pub restarted: bool,
}

impl RunFacts {
    fn is_empty(&self) -> bool {
        *self == RunFacts::default()
    }
}

/// What the last run left behind.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CrashNotes {
    /// `killed` (stopped without closing), `window` (a bug stopped it but it was closed properly after) or `both`.
    pub how: String,
    #[serde(rename = "startedAt")]
    pub started_at: u64,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub events: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<RunFacts>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LastCrash {
    pub notes: CrashNotes,
    /// True once the note has been shown, so it turns up once (the command still can).
    pub offered: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Clean,
    OtherRunning,
    Crash(CrashNotes),
}

impl CrashNotes {
    /// Whether the crash is recent enough to be met on its own.
    pub fn is_fresh(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.started_at) < FRESH_DAYS * 86_400_000
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn nearest50(mb: u64) -> u64 {
    (mb + 25) / 50 * 50
}

/// Reads a marker's text. Anything that isn't one of ours (empty, half-written, someone else's) gives `None`.
pub fn parse_marker(text: &str) -> Option<Marker> {
    let mut m: Marker = serde_json::from_str(text).ok()?;
    if m.v != 1 || (m.state != "running" && m.state != "closed") || m.pid == 0 {
        return None;
    }
    let keep = m.events.len().saturating_sub(MAX_EVENTS);
    m.events = m.events.split_off(keep).into_iter().map(|e| e.chars().take(MAX_LINE).collect()).collect();
    m.version = m.version.chars().take(40).collect();
    m.platform = m.platform.chars().take(40).collect();
    Some(m)
}

/// Whether a process with this id is alive and is Frameling (an id can be handed to something else after a restart).
pub fn pid_alive(pid: u32) -> bool {
    if cfg!(target_os = "linux") {
        return std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim().to_ascii_lowercase().starts_with("frameling"));
    }
    if cfg!(windows) {
        return std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("frameling"));
    }
    std::process::Command::new("ps").args(["-p", &pid.to_string(), "-o", "comm="]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("frameling"))
}

/// What the file left from the last run says about it. `me` is this process's id and `alive` asks about another's.
/// - nothing there: clean.
/// - a bug stopped something in that run: a crash, whether or not the app was then closed properly.
/// - still marked as running and that process is gone: it was killed or fell over.
/// - still marked as running and that process is alive, and it isn't us: another copy is running, so it is nobody's crash.
pub fn judge(prev: Option<&Marker>, me: u32, alive: &dyn Fn(u32) -> bool, booted_at: Option<u64>) -> Verdict {
    let Some(prev) = prev else { return Verdict::Clean };
    if prev.state == "running" && prev.pid != me && alive(prev.pid) {
        return Verdict::OtherRunning;
    }
    let facts = facts_of(prev, booted_at);
    let facts = (!facts.is_empty()).then_some(facts);
    let base = |how: &str| CrashNotes { how: how.into(), started_at: prev.started_at, version: prev.version.clone(), platform: prev.platform.clone(), events: prev.events.clone(), facts: facts.clone() };
    if !prev.events.is_empty() {
        return Verdict::Crash(base(if prev.state == "running" { "both" } else { "window" }));
    }
    if prev.state == "running" {
        return Verdict::Crash(base("killed"));
    }
    Verdict::Clean
}

/// What the last sign of life says about how a run ended: how long it ran, the most Frameling used, the least the computer had free, and
/// whether the computer started again after that. `booted_at` is when the computer last started, if known.
pub fn facts_of(prev: &Marker, booted_at: Option<u64>) -> RunFacts {
    let mut f = RunFacts::default();
    if let Some(a) = &prev.alive {
        f.ran_minutes = Some(a.at.saturating_sub(prev.started_at) / 60_000);
        f.peak_mb = a.peak_mb.map(nearest50);
        f.lowest_free_mb = a.lowest_free_mb.map(nearest50);
    }
    // A run that closed properly after a bug was not cut off by anything.
    if prev.state == "running" && booted_at.is_some_and(|b| b > prev.alive.as_ref().map_or(prev.started_at, |a| a.at) + BOOT_SLACK_MS) {
        f.restarted = true;
    }
    f
}

fn marker_path(dir: &Path) -> PathBuf {
    dir.join(MARKER_FILE)
}

fn last_path(dir: &Path) -> PathBuf {
    dir.join(LAST_FILE)
}

fn write(file: &Path, text: &str) {
    let mut tmp = file.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, file).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

fn read_marker(dir: &Path) -> Option<Marker> {
    parse_marker(&std::fs::read_to_string(marker_path(dir)).ok()?)
}

/// Called once when this copy of Frameling starts. Judges the last run, keeps its notes if it crashed, and writes the marker for this one.
/// Never fails: not being able to write a marker is never worth stopping the app for.
pub fn start_run(dir: &Path, pid: u32, version: &str, platform: &str, now: u64, alive: &dyn Fn(u32) -> bool, booted_at: Option<u64>) -> Verdict {
    if std::fs::create_dir_all(dir).is_err() {
        return Verdict::Clean;
    }
    let verdict = judge(read_marker(dir).as_ref(), pid, alive, booted_at);
    // Another copy is alive: leave its marker as it is, and write none of our own.
    if verdict == Verdict::OtherRunning {
        return verdict;
    }
    if let Verdict::Crash(notes) = &verdict {
        write(&last_path(dir), &serde_json::to_string(&LastCrash { notes: notes.clone(), offered: false }).unwrap_or_default());
    }
    let mine = Marker { v: 1, state: "running".into(), pid, started_at: now, version: version.into(), platform: platform.into(), events: Vec::new(), alive: None };
    write(&marker_path(dir), &serde_json::to_string(&mine).unwrap_or_default());
    verdict
}

/// Notes that something went wrong in this run. Only ever touches this run's own marker.
pub fn note_event(dir: &Path, pid: u32, what: &str) {
    let Some(mut m) = read_marker(dir) else { return };
    if m.pid != pid || m.state != "running" {
        return;
    }
    m.events.push(what.chars().take(MAX_LINE).collect());
    let keep = m.events.len().saturating_sub(MAX_EVENTS);
    m.events.drain(..keep);
    write(&marker_path(dir), &serde_json::to_string(&m).unwrap_or_default());
}

/// A moment's measurements for `beat`, in MB (unknown where the system doesn't say).
#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    pub now: u64,
    /// Everything Frameling is using.
    pub app_mb: Option<u64>,
    /// What the computer has free.
    pub free_mb: Option<u64>,
}

/// The run says it is still here: when, and the most Frameling has used and the least the computer has had free so far. It stays in this
/// one small file on this computer, and is only ever read if that run did not end properly. Only touches this run's own marker.
pub fn beat(dir: &Path, pid: u32, s: Sample) {
    let Some(mut m) = read_marker(dir) else { return };
    if m.pid != pid || m.state != "running" {
        return;
    }
    let prev = m.alive.clone().unwrap_or_default();
    let pick = |a: Option<u64>, b: Option<u64>, f: fn(u64, u64) -> u64| match (a, b) {
        (Some(a), Some(b)) => Some(f(a, b)),
        (a, b) => a.or(b),
    };
    m.alive = Some(Alive { at: s.now, peak_mb: pick(prev.peak_mb, s.app_mb, u64::max), lowest_free_mb: pick(prev.lowest_free_mb, s.free_mb, u64::min) });
    write(&marker_path(dir), &serde_json::to_string(&m).unwrap_or_default());
}

/// Called when Frameling quits properly. A run with nothing wrong leaves no file. A run where a bug stopped something keeps its notes
/// (as `closed`), so the next start still says so. Another copy's marker is never touched.
pub fn end_run(dir: &Path, pid: u32) {
    let Some(mut m) = read_marker(dir) else { return };
    if m.pid != pid {
        return;
    }
    if m.events.is_empty() {
        let _ = std::fs::remove_file(marker_path(dir));
    } else {
        m.state = "closed".into();
        write(&marker_path(dir), &serde_json::to_string(&m).unwrap_or_default());
    }
}

/// The notes of the last crash found, and whether the note has been shown yet.
pub fn read_last(dir: &Path) -> Option<LastCrash> {
    let last: LastCrash = serde_json::from_str(&std::fs::read_to_string(last_path(dir)).ok()?).ok()?;
    matches!(last.notes.how.as_str(), "killed" | "window" | "both").then_some(last)
}

/// The note has been shown: it won't turn up for this crash again (the command still can).
pub fn mark_offered(dir: &Path) {
    if let Some(mut last) = read_last(dir) {
        last.offered = true;
        write(&last_path(dir), &serde_json::to_string(&last).unwrap_or_default());
    }
}

/// Memory numbers where the system says (Linux). Elsewhere they are left out rather than guessed.
pub fn sample_now() -> Sample {
    let mb = |text: &str, key: &str| -> Option<u64> { Some(text.lines().find_map(|l| l.strip_prefix(key))?.trim().trim_end_matches("kB").trim().parse::<u64>().ok()? / 1024) };
    let app_mb = std::fs::read_to_string("/proc/self/status").ok().and_then(|t| mb(&t, "VmRSS:"));
    let free_mb = std::fs::read_to_string("/proc/meminfo").ok().and_then(|t| mb(&t, "MemAvailable:"));
    Sample { now: now_ms(), app_mb, free_mb }
}

/// When the computer last started, in milliseconds since 1970 (Linux). Elsewhere `None`, so "the computer restarted" is never claimed.
pub fn booted_at() -> Option<u64> {
    let up: f64 = std::fs::read_to_string("/proc/uptime").ok()?.split_whitespace().next()?.parse().ok()?;
    Some(now_ms().saturating_sub((up * 1000.0) as u64))
}

// ---------------------------------------------------------------------------------------------
// The panic hook

thread_local! {
    /// Saves the open drawing as it is right now, on the thread that draws the window (set once the file side exists).
    static RESCUE: RefCell<Option<Rc<dyn Fn() -> bool>>> = const { RefCell::new(None) };
    static RESCUING: Cell<bool> = const { Cell::new(false) };
}

/// Where the window thread's emergency save is.
pub fn set_rescue(f: Rc<dyn Fn() -> bool>) {
    RESCUE.with(|r| *r.borrow_mut() = Some(f));
}

/// The line that goes in the run's notes for a panic: what it said, with paths taken out, and where in our own code.
pub fn panic_line(message: &str, location: Option<(&str, u32)>, saved: Option<bool>) -> String {
    let msg: String = super::report::scrub(message).chars().take(160).collect();
    let at = location.map(|(f, l)| format!(" ({}:{l})", f.rsplit(['/', '\\']).next().unwrap_or(f))).unwrap_or_default();
    let tail = match saved {
        Some(true) => " A copy of the open drawing was saved as it stopped.",
        Some(false) => " The open drawing could not be copied as it stopped.",
        None => "",
    };
    format!("The app hit a bug: {}{at}.{tail}", msg.trim_end_matches('.'))
}

/// Makes a bug leave a note in the run's marker and save the open drawing as it stops. The earlier hook still runs after, so the usual
/// message still reaches the terminal.
pub fn install_panic_hook(dir: PathBuf, pid: u32) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // A bug on a worker thread is caught or ends only that job (the preview picture, say), so it is no crash of the app. Only the
        // window's own thread counts, and the old hook still reports the rest.
        if std::thread::current().name() != Some("main") {
            prev(info);
            return;
        }
        let message = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_else(|| "something unexpected".into());
        let mut saved = None;
        // Only the window's own thread knows the drawing, and a bug while saving must not start another round.
        if !RESCUING.with(|r| r.replace(true)) {
            let rescue = RESCUE.with(|r| r.borrow().clone());
            if let Some(rescue) = rescue {
                saved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rescue())).ok();
            }
            RESCUING.with(|r| r.set(false));
        }
        note_event(&dir, pid, &panic_line(&message, info.location().map(|l| (l.file(), l.line())), saved));
        prev(info);
    }));
}

#[cfg(test)]
mod tests;
