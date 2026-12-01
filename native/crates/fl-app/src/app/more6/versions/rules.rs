//! Version history rules, kept pure so they can be tested (`src/io/version-rules.ts`): which versions to keep, how files are named, and how a
//! version's time reads. The folder they live in is `library.rs`; the window is `window.rs`.

use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::app::files::words::{day_month, local_of, Clock, Local};

/// One saved version, as the index file lists it (the same file Electron's Frameling writes, so a library carries over).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionMeta {
    /// The library file id (see `version_file_id`).
    pub id: String,
    pub doc_id: String,
    /// When it was taken (ms since 1970).
    pub taken_at: f64,
    /// A name the person gave it. Named versions are never pruned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Why an automatic one was taken: "timer", "save", "restore" (just before a restore). Missing for named ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// File size in bytes.
    #[serde(default)]
    pub size: f64,
    /// A small picture of the first frame (a data: URL).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
pub struct PruneLimits {
    /// Keep every automatic version this new (ms).
    pub all_within: f64,
    /// Then one per hour up to this age.
    pub hourly_within: f64,
    /// Then one per day up to this age. Older automatic ones go.
    pub daily_within: f64,
    /// At most this many automatic versions per drawing.
    pub max_auto: usize,
    /// At most this many bytes of automatic versions per drawing (named ones don't count against it).
    pub max_auto_bytes: f64,
}

const HOUR: f64 = 3_600_000.0;
const DAY: f64 = 24.0 * HOUR;

pub const DEFAULT_LIMITS: PruneLimits = PruneLimits { all_within: HOUR, hourly_within: DAY, daily_within: 14.0 * DAY, max_auto: 60, max_auto_bytes: 400.0 * 1024.0 * 1024.0 };

/// How often an automatic version is taken while there are changes.
pub const VERSION_EVERY_MS: f64 = 10.0 * 60_000.0;

/// Splits versions into the ones to keep and the ones to delete (`pruneVersions`). Named versions always stay. Automatic ones: all from
/// the last hour, the newest of each hour for a day, the newest of each day for two weeks, then within the count and size caps (newest
/// first). `day_of` names the person's own calendar day for a time, so "one a day" follows their clock.
pub fn prune_versions(list: &[VersionMeta], now: f64, limits: PruneLimits, day_of: &dyn Fn(f64) -> String) -> (Vec<VersionMeta>, Vec<VersionMeta>) {
    let mut sorted: Vec<VersionMeta> = list.to_vec();
    sorted.sort_by(|a, b| b.taken_at.partial_cmp(&a.taken_at).unwrap_or(std::cmp::Ordering::Equal));
    let (mut keep, mut drop) = (Vec::new(), Vec::new());
    let mut buckets: HashSet<String> = HashSet::new();
    let (mut auto_count, mut auto_bytes) = (0usize, 0.0f64);
    for v in sorted {
        if v.name.as_deref().is_some_and(|n| !n.is_empty()) {
            keep.push(v);
            continue;
        }
        let age = now - v.taken_at;
        let mut ok = if age < limits.all_within {
            true
        } else if age < limits.hourly_within {
            buckets.insert(format!("h{}", (v.taken_at / HOUR).floor()))
        } else if age < limits.daily_within {
            buckets.insert(format!("d{}", day_of(v.taken_at)))
        } else {
            false
        };
        if ok && (auto_count + 1 > limits.max_auto || auto_bytes + v.size > limits.max_auto_bytes) {
            ok = false;
        }
        if ok {
            auto_count += 1;
            auto_bytes += v.size;
            keep.push(v);
        } else {
            drop.push(v);
        }
    }
    (keep, drop)
}

/// The person's own calendar day for a time, as a word to compare.
pub fn day_key(t: f64, tz: &TimeZone) -> String {
    let l = local_of(t, tz);
    format!("{}-{}-{}", l.year, l.month, l.day)
}

/// Library ids allow letters, numbers, dashes and underscores (80 at most).
pub fn safe_doc_key(doc_id: &str) -> String {
    let s: String = doc_id.chars().filter(|c| c.is_ascii_alphanumeric()).take(48).collect();
    if s.is_empty() { "doc".into() } else { s }
}

fn base36(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// The file id for a version: the drawing's key, then the time in base 36 (sorts and never clashes in practice).
pub fn version_file_id(doc_id: &str, taken_at: f64, salt: &str) -> String {
    format!("{}_{}{}", safe_doc_key(doc_id), base36(taken_at as u64), if salt.is_empty() { String::new() } else { format!("_{salt}") })
}

/// "just now", "5 minutes ago", "2 hours ago", "yesterday at 9:05", "3 Nov at 22:50" (`timeAgo`).
pub fn time_ago(t: f64, now: f64, tz: &TimeZone, clock: Clock) -> String {
    let mins = ((now - t) / 60_000.0).floor();
    if mins < 1.0 {
        return "just now".into();
    }
    if mins == 1.0 {
        return "a minute ago".into();
    }
    if mins < 60.0 {
        return format!("{mins} minutes ago");
    }
    let hours = (mins / 60.0).floor();
    let l = local_of(t, tz);
    let time = clock_time(l, clock);
    if hours < 6.0 {
        return if hours == 1.0 { format!("an hour ago ({time})") } else { format!("{hours} hours ago ({time})") };
    }
    let same = |a: Local, b: Local| (a.year, a.month, a.day) == (b.year, b.month, b.day);
    if same(l, local_of(now, tz)) {
        return format!("today at {time}");
    }
    if same(l, local_of(now - DAY, tz)) {
        return format!("yesterday at {time}");
    }
    format!("{} at {time}", day_month(l, if clock == Clock::Us { Clock::Us } else { Clock::Au }))
}

pub fn clock_time(l: Local, clock: Clock) -> String {
    let h12 = if l.hour % 12 == 0 { 12 } else { l.hour % 12 };
    match clock {
        Clock::Us => format!("{h12}:{:02} {}", l.minute, if l.hour < 12 { "AM" } else { "PM" }),
        Clock::Au => format!("{h12}:{:02} {}", l.minute, if l.hour < 12 { "am" } else { "pm" }),
        Clock::H24 => format!("{:02}:{:02}", l.hour, l.minute),
    }
}

/// What a version is called in the list: its name, or why it was taken (`versionLabel`).
pub fn version_label(v: &VersionMeta) -> String {
    if let Some(n) = v.name.as_deref().filter(|n| !n.is_empty()) {
        return n.to_string();
    }
    match v.reason.as_deref() {
        Some("save") => "When you saved".into(),
        Some("restore") => "Before a restore".into(),
        _ => "Automatic".into(),
    }
}

/// Reads a stored index back, dropping anything that doesn't look like a version (`parseIndex`).
pub fn parse_index(text: Option<&str>) -> Vec<VersionMeta> {
    let Some(text) = text else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return Vec::new() };
    let Some(list) = v.get("versions").and_then(|l| l.as_array()) else { return Vec::new() };
    list.iter().filter_map(|x| serde_json::from_value::<VersionMeta>(x.clone()).ok()).filter(|m| !m.id.is_empty() && !m.doc_id.is_empty()).collect()
}

/// A size as the list says it: "850 KB", "3.4 MB".
pub fn size_text(n: f64) -> String {
    if n < 1024.0 * 1024.0 {
        return format!("{} KB", (n / 1024.0).round().max(1.0));
    }
    format!("{:.1} MB", n / 1024.0 / 1024.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(id: &str, at: f64, name: Option<&str>, size: f64) -> VersionMeta {
        VersionMeta { id: id.into(), doc_id: "d".into(), taken_at: at, name: name.map(str::to_string), reason: if name.is_some() { None } else { Some("timer".into()) }, size, thumb: None, frames: None, width: None, height: None }
    }

    fn utc_day(t: f64) -> String {
        format!("{}", (t / DAY).floor())
    }

    fn ids(l: &[VersionMeta]) -> Vec<&str> {
        l.iter().map(|x| x.id.as_str()).collect()
    }

    #[test]
    fn named_versions_always_stay_and_the_last_hour_all_stays() {
        let now = 100.0 * DAY;
        let list = vec![v("a", now - 60_000.0, None, 10.0), v("b", now - 120_000.0, None, 10.0), v("n", now - 90.0 * DAY, Some("Before the big change"), 10.0), v("old", now - 30.0 * DAY, None, 10.0)];
        let (keep, drop) = prune_versions(&list, now, DEFAULT_LIMITS, &utc_day);
        assert_eq!(ids(&keep), vec!["a", "b", "n"]);
        assert_eq!(ids(&drop), vec!["old"]);
    }

    #[test]
    fn one_an_hour_for_a_day_and_one_a_day_for_two_weeks() {
        let now = 100.0 * DAY + 5.0 * HOUR;
        // Three in one hour, 3 hours ago: only the newest of that hour stays.
        let h = now - 3.0 * HOUR - 10.0 * 60_000.0;
        let list = vec![v("h1", h, None, 1.0), v("h2", h - 60_000.0, None, 1.0), v("h3", h - 120_000.0, None, 1.0), v("d1", now - 5.0 * DAY, None, 1.0), v("d2", now - 5.0 * DAY - 3_600_000.0, None, 1.0)];
        let (keep, drop) = prune_versions(&list, now, DEFAULT_LIMITS, &utc_day);
        assert_eq!(ids(&keep), vec!["h1", "d1"]);
        assert_eq!(ids(&drop), vec!["h2", "h3", "d2"]);
    }

    #[test]
    fn the_caps_hold() {
        let now = 100.0 * DAY;
        let list: Vec<VersionMeta> = (0..5).map(|i| v(&format!("v{i}"), now - (i as f64 + 1.0) * 60_000.0, None, 100.0)).collect();
        let (keep, _) = prune_versions(&list, now, PruneLimits { max_auto: 2, ..DEFAULT_LIMITS }, &utc_day);
        assert_eq!(ids(&keep), vec!["v0", "v1"]);
        let (keep, _) = prune_versions(&list, now, PruneLimits { max_auto_bytes: 250.0, ..DEFAULT_LIMITS }, &utc_day);
        assert_eq!(ids(&keep), vec!["v0", "v1"]);
    }

    #[test]
    fn file_ids_are_safe_and_sort_by_time() {
        assert_eq!(safe_doc_key("d#12-ab_c"), "d12abc");
        assert_eq!(safe_doc_key("---"), "doc");
        assert_eq!(safe_doc_key(&"x".repeat(100)).len(), 48);
        assert_eq!(version_file_id("d1", 36.0, "ab"), "d1_10_ab");
        assert_eq!(version_file_id("d1", 0.0, ""), "d1_0");
    }

    #[test]
    fn the_words_for_a_version() {
        let mut m = v("a", 0.0, None, 1.0);
        assert_eq!(version_label(&m), "Automatic");
        m.reason = Some("save".into());
        assert_eq!(version_label(&m), "When you saved");
        m.reason = Some("restore".into());
        assert_eq!(version_label(&m), "Before a restore");
        m.name = Some("Final".into());
        assert_eq!(version_label(&m), "Final");
        assert_eq!(size_text(100.0), "1 KB");
        assert_eq!(size_text(2048.0), "2 KB");
        assert_eq!(size_text(3.4 * 1024.0 * 1024.0), "3.4 MB");
    }

    #[test]
    fn the_time_reads_in_plain_words() {
        let tz = TimeZone::UTC;
        let now = 1_700_000_000_000.0; // 2023-11-14 22:13 UTC
        assert_eq!(time_ago(now - 10_000.0, now, &tz, Clock::H24), "just now");
        assert_eq!(time_ago(now - 70_000.0, now, &tz, Clock::H24), "a minute ago");
        assert_eq!(time_ago(now - 5.0 * 60_000.0, now, &tz, Clock::H24), "5 minutes ago");
        assert_eq!(time_ago(now - HOUR - 60_000.0, now, &tz, Clock::H24), "an hour ago (21:12)");
        assert_eq!(time_ago(now - 3.0 * HOUR, now, &tz, Clock::Us), "3 hours ago (7:13 PM)");
        assert_eq!(time_ago(now - 8.0 * HOUR, now, &tz, Clock::H24), "today at 14:13");
        assert_eq!(time_ago(now - 30.0 * HOUR, now, &tz, Clock::H24), "yesterday at 16:13");
        assert_eq!(time_ago(now - 5.0 * DAY, now, &tz, Clock::H24), "9 Nov at 22:13");
        assert_eq!(time_ago(now - 5.0 * DAY, now, &tz, Clock::Us), "Nov 9 at 10:13 PM");
    }

    #[test]
    fn an_index_is_read_back_and_odd_entries_dropped() {
        let text = r#"{"versions":[{"id":"a_1","docId":"d","takenAt":5,"size":10,"name":"N"},{"id":"","docId":"d","takenAt":1},{"nope":1},{"id":"b","docId":"d","takenAt":"x"}]}"#;
        let l = parse_index(Some(text));
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].name.as_deref(), Some("N"));
        assert!(parse_index(Some("not json")).is_empty());
        assert!(parse_index(None).is_empty());
        let back = serde_json::to_string(&l[0]).unwrap();
        assert!(back.contains("\"docId\":\"d\"") && back.contains("\"takenAt\":5") && !back.contains("thumb"));
    }
}
