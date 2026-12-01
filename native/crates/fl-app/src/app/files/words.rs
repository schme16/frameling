//! The words the file side says: the "Save changes?" question (`src/shared/saveQuestion.ts`), the times on the recovery card and
//! the lists (`whenSaved`, and the `when` in the Open recent and Recover dialogs), file sizes (`sizeWords`) and the names taken
//! off a copy you send (`withNamesOff`). Held to `goldens/save/words.json`.
//!
//! One thing differs on purpose: today's app writes a clock the way the person's language does (`toLocaleTimeString`), which a
//! browser knows and this app does not. `Clock` has the three ways people here write it: "3:50 PM", "3:50 pm" and "15:50".

use jiff::{Timestamp, tz::TimeZone};
use serde_json::Value;

// ---------------------------------------------------------------- the question

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveChoice {
    Save,
    Discard,
    Cancel,
}

/// Save, Don't save, Cancel, in the order of the buttons.
pub const SAVE_ANSWERS: [SaveChoice; 3] = [SaveChoice::Save, SaveChoice::Discard, SaveChoice::Cancel];

pub struct SaveQuestion {
    #[cfg_attr(not(test), allow(dead_code))]
    pub title: String,
    pub message: String,
    pub detail: String,
    pub buttons: [&'static str; 3],
}

/// `neverSaved` is a drawing with no file yet: say so, so Save doesn't sound like it writes over something.
pub fn save_changes_question(name: &str, never_saved: bool) -> SaveQuestion {
    let short: String = name.chars().take(80).collect();
    SaveQuestion {
        title: "Save changes?".into(),
        message: format!("Save changes to \"{short}\"?"),
        detail: if never_saved { "This drawing hasn't been saved yet, so Save will ask where to put it. If you don't save, your latest changes will be lost.".into() } else { "If you don't save, your latest changes will be lost.".into() },
        buttons: ["Save", "Don't save", "Cancel"],
    }
}

/// The answer for the button at this position. Anything unexpected is a Cancel, so nothing is ever lost by a slip.
#[cfg_attr(not(test), allow(dead_code))]
pub fn choice_at(index: i64) -> SaveChoice {
    usize::try_from(index).ok().and_then(|i| SAVE_ANSWERS.get(i).copied()).unwrap_or(SaveChoice::Cancel)
}

/// A word as one of the three answers, or None when it isn't one.
#[cfg_attr(not(test), allow(dead_code))]
pub fn as_save_choice(v: &Value) -> Option<SaveChoice> {
    match v.as_str() {
        Some("save") => Some(SaveChoice::Save),
        Some("discard") => Some(SaveChoice::Discard),
        Some("cancel") => Some(SaveChoice::Cancel),
        _ => None,
    }
}

// ---------------------------------------------------------------- times

/// How a clock is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clock {
    /// "3:50 PM"
    Us,
    /// "3:50 pm"
    Au,
    /// "15:50"
    H24,
}

impl Clock {
    /// From the language the system is set to (`LC_ALL`, `LC_TIME`, `LANG`).
    pub fn from_env() -> Clock {
        let lang = ["LC_ALL", "LC_TIME", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty()).unwrap_or_default();
        Clock::from_lang(&lang)
    }

    pub fn from_lang(lang: &str) -> Clock {
        let l = lang.to_lowercase().replace('-', "_");
        let l = l.split(['.', '@']).next().unwrap_or("");
        match l {
            "" | "c" | "posix" | "en" | "en_us" | "en_ph" | "en_ca" => Clock::Us,
            "en_au" | "en_nz" | "en_in" => Clock::Au,
            _ => Clock::H24,
        }
    }

    fn write(self, hour: i8, minute: i8) -> String {
        let h12 = if hour % 12 == 0 { 12 } else { hour % 12 };
        match self {
            Clock::Us => format!("{h12}:{minute:02} {}", if hour < 12 { "AM" } else { "PM" }),
            Clock::Au => format!("{h12}:{minute:02} {}", if hour < 12 { "am" } else { "pm" }),
            Clock::H24 => format!("{hour:02}:{minute:02}"),
        }
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The person's own calendar day and clock for a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub year: i16,
    pub month: i8,
    pub day: i8,
    pub hour: i8,
    pub minute: i8,
}

pub fn local_of(ms: f64, tz: &TimeZone) -> Local {
    let ts = Timestamp::from_millisecond(ms as i64).unwrap_or(Timestamp::UNIX_EPOCH);
    let z = ts.to_zoned(tz.clone());
    Local { year: z.year(), month: z.month(), day: z.day(), hour: z.hour(), minute: z.minute() }
}

/// "today at 22:50", "yesterday at 9:05", or "on 3 Nov at 22:50", in the person's own clock (`whenSaved`).
pub fn when_saved(saved_at: f64, now: f64, tz: &TimeZone, clock: Clock) -> String {
    let l = local_of(saved_at, tz);
    let time = clock.write(l.hour, l.minute);
    let same = |a: Local, b: Local| (a.year, a.month, a.day) == (b.year, b.month, b.day);
    if same(l, local_of(now, tz)) {
        return format!("today at {time}");
    }
    if same(l, local_of(now - 86_400_000.0, tz)) {
        return format!("yesterday at {time}");
    }
    format!("on {} at {time}", day_month(l, clock))
}

/// "Nov 3" where the month comes first, "3 Nov" where the day does.
pub fn day_month(l: Local, clock: Clock) -> String {
    let month = MONTHS[(l.month.clamp(1, 12) - 1) as usize];
    if clock == Clock::Us { format!("{month} {}", l.day) } else { format!("{} {month}", l.day) }
}

/// "Nov 3, 2026" or "3/11/2026": the date on its own, for "Kept until".
pub fn full_date(ms: f64, tz: &TimeZone, clock: Clock) -> String {
    let l = local_of(ms, tz);
    match clock {
        Clock::Us => format!("{}/{}/{}", l.month, l.day, l.year),
        _ => format!("{:02}/{:02}/{}", l.day, l.month, l.year),
    }
}

/// The Open recent list's "3 hours ago" (`when` in `RecentDialog.tsx`).
pub fn ago_words(opened_at: f64, now: f64, tz: &TimeZone, clock: Clock) -> String {
    let mins = ((now - opened_at) / 60_000.0).round();
    if mins < 2.0 {
        return "just now".into();
    }
    if mins < 60.0 {
        return format!("{mins} minutes ago");
    }
    let hrs = (mins / 60.0).round();
    if hrs < 24.0 {
        return if hrs == 1.0 { "an hour ago".into() } else { format!("{hrs} hours ago") };
    }
    let days = (hrs / 24.0).round();
    if days < 14.0 {
        return if days == 1.0 { "yesterday".into() } else { format!("{days} days ago") };
    }
    full_date(opened_at, tz, clock)
}

/// The Recover dialog's "just now (Tue 3 Nov, 9:05 AM)" (`when` in `RecoverDialog.tsx`).
pub fn kept_words(t: f64, now: f64, tz: &TimeZone, clock: Clock) -> String {
    let mins = ((now - t) / 60_000.0).round();
    let l = local_of(t, tz);
    let wd = weekday_of(t, tz);
    // English (US) puts a comma after the weekday and the month first: "Tue, Dec 1, 12:14 PM"; the rest write "Tue 1 Dec, 12:14".
    let when = if clock == Clock::Us { format!("{wd}, {}, {}", day_month(l, clock), clock.write(l.hour, l.minute)) } else { format!("{wd} {}, {}", day_month(l, clock), clock.write(l.hour, l.minute)) };
    if mins < 2.0 {
        format!("just now ({when})")
    } else if mins < 60.0 {
        format!("{mins} minutes ago ({when})")
    } else {
        when
    }
}

fn weekday_of(ms: f64, tz: &TimeZone) -> &'static str {
    let ts = Timestamp::from_millisecond(ms as i64).unwrap_or(Timestamp::UNIX_EPOCH);
    let z = ts.to_zoned(tz.clone());
    ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][(z.weekday().to_monday_zero_offset()) as usize]
}

// ---------------------------------------------------------------- sizes and copies

/// A file size in plain words: "850 KB", "3.4 MB". Never zero KB.
pub fn size_words(bytes: f64) -> String {
    if bytes >= 1024.0 * 1024.0 {
        let mb = bytes / 1024.0 / 1024.0;
        let shown = if mb >= 10.0 { js_round(mb) } else { js_round(mb * 10.0) / 10.0 };
        return format!("{} MB", num_text(shown));
    }
    format!("{} KB", num_text(js_round(bytes / 1024.0).max(1.0)))
}

/// The sentence for a save that left older steps out to keep the file small, or None when all of them went in (`historyNote`).
pub fn history_note(r: &fl_format::save::SaveReport) -> Option<String> {
    let h = r.history.filter(|h| h.dropped > 0)?;
    let n = h.kept_undo;
    Some(format!("Saved. The file keeps your last {n} {} of history; older ones were left out to keep it small.", if n == 1 { "step" } else { "steps" }))
}

/// Puts the real sizes into the answers of the "undo history in a copy" question (`choice.send.history.*.sized`).
pub fn sized_history_details(def: &mut fl_doc::choices::ChoiceDef, plain: usize, full: usize) {
    let (p, f) = (size_words(plain as f64), size_words(full as f64));
    for o in &mut def.options {
        match o.value.as_str() {
            "plain" => o.detail = Some(format!("The smallest file, {p}, with only what you see. Nobody can step back to what you took out.")),
            "keep" => o.detail = Some(format!("{f} instead of {p}. Whoever opens it can Undo back through your steps, and anything you drew and then took out can still be found in it.")),
            _ => {}
        }
    }
}

/// What a copy says about the history it did not send: "Your undo history would have made it 3.4 MB." Empty when it would have added nothing.
pub fn history_more(plain: usize, full: usize) -> String {
    if full > plain { format!(" Your undo history would have made it {}.", size_words(full as f64)) } else { String::new() }
}

/// `Math.round`: halves go up.
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

fn num_text(v: f64) -> String {
    if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") }
}

/// How much the history adds to a copy.
#[cfg_attr(not(test), allow(dead_code))]
pub fn extra_bytes(plain: f64, full: f64) -> f64 {
    (full - plain).max(0.0)
}

fn stamped(v: &Value) -> bool {
    v.get("by").is_some() || v.get("at").is_some()
}

fn names_off(v: &Value) -> Value {
    let mut out = v.clone();
    if let Value::Object(m) = &mut out {
        m.shift_remove("by");
        m.shift_remove("at");
    }
    out
}

/// True when a drawing has anybody's name or time stamped on it.
#[cfg_attr(not(test), allow(dead_code))]
pub fn has_names(doc: &Value) -> bool {
    let notes = doc.get("notes").and_then(Value::as_array);
    notes.is_some_and(|n| n.iter().any(|x| stamped(x) || x.get("replies").and_then(Value::as_array).is_some_and(|r| r.iter().any(stamped)))) || doc.get("marks").and_then(Value::as_array).is_some_and(|m| m.iter().any(stamped))
}

/// The drawing with every "who left this and when" taken off its notes, their answers and its marks. The drawing's own name and
/// the words of the notes stay.
pub fn with_names_off(doc: &Value) -> Value {
    let notes = doc.get("notes").and_then(Value::as_array).filter(|n| !n.is_empty());
    let marks_stamped = doc.get("marks").and_then(Value::as_array).is_some_and(|m| m.iter().any(stamped));
    if notes.is_none() && !marks_stamped {
        return doc.clone();
    }
    let mut out = doc.clone();
    if let (Some(notes), Value::Object(m)) = (notes, &mut out) {
        let new: Vec<Value> = notes
            .iter()
            .map(|n| {
                let mut c = names_off(n);
                if let Some(r) = n.get("replies").and_then(Value::as_array) {
                    c["replies"] = Value::Array(r.iter().map(names_off).collect());
                }
                c
            })
            .collect();
        m.insert("notes".into(), Value::Array(new));
    }
    if marks_stamped {
        let marks: Vec<Value> = doc["marks"].as_array().unwrap().iter().map(names_off).collect();
        out["marks"] = Value::Array(marks);
    }
    out
}

/// How much unsaved work a restart will carry across as a copy.
#[cfg_attr(not(test), allow(dead_code))]
pub const MAX_HANDOVER_BYTES: f64 = 400.0 * 1024.0 * 1024.0;

#[cfg_attr(not(test), allow(dead_code))]
pub fn handover_fits(bytes: f64) -> bool {
    bytes.is_finite() && bytes > 0.0 && bytes <= MAX_HANDOVER_BYTES
}

#[cfg(test)]
mod note_tests {
    use super::*;
    use fl_format::save::{HistoryReport, SaveReport};

    #[test]
    fn a_save_says_so_only_when_older_steps_were_left_out() {
        let none = SaveReport::default();
        assert_eq!(history_note(&none), None);
        let all = SaveReport { history: Some(HistoryReport { kept_undo: 40, kept_redo: 0, dropped: 0 }) };
        assert_eq!(history_note(&all), None);
        let cut = SaveReport { history: Some(HistoryReport { kept_undo: 40, kept_redo: 2, dropped: 7 }) };
        assert_eq!(history_note(&cut).unwrap(), "Saved. The file keeps your last 40 steps of history; older ones were left out to keep it small.");
        let one = SaveReport { history: Some(HistoryReport { kept_undo: 1, kept_redo: 0, dropped: 3 }) };
        assert!(history_note(&one).unwrap().contains("last 1 step of"));
    }

    #[test]
    fn a_plain_copy_says_what_history_would_have_added() {
        assert_eq!(history_more(1024 * 1024, 3 * 1024 * 1024 + 400_000), " Your undo history would have made it 3.4 MB.");
        assert_eq!(history_more(500, 500), "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g() -> Value {
        serde_json::from_str(include_str!("../../../../../goldens/save/words.json")).unwrap()
    }

    #[test]
    fn the_question_matches_today() {
        for c in g()["questions"].as_array().unwrap() {
            let q = save_changes_question(c["name"].as_str().unwrap(), c["never"].as_bool().unwrap());
            let w = &c["q"];
            assert_eq!(q.title, w["title"].as_str().unwrap());
            assert_eq!(q.message, w["message"].as_str().unwrap());
            assert_eq!(q.detail, w["detail"].as_str().unwrap());
            assert_eq!(q.buttons.to_vec(), w["buttons"].as_array().unwrap().iter().map(|b| b.as_str().unwrap()).collect::<Vec<_>>());
        }
        let words: Vec<_> = SAVE_ANSWERS.iter().map(|a| format!("{a:?}").to_lowercase().replace("discard", "discard")).collect();
        assert_eq!(words, vec!["save", "discard", "cancel"]);
        for c in g()["choiceAt"].as_array().unwrap() {
            let i = c["i"].as_f64().unwrap();
            // A position that is not a whole number is no button.
            let got = if i.fract() == 0.0 { choice_at(i as i64) } else { SaveChoice::Cancel };
            assert_eq!(format!("{got:?}").to_lowercase(), c["out"].as_str().unwrap(), "choiceAt {i}");
        }
        for c in g()["asSaveChoice"].as_array().unwrap() {
            let got = as_save_choice(&c["in"]).map(|a| format!("{a:?}").to_lowercase());
            assert_eq!(got.as_deref(), c["out"].as_str(), "asSaveChoice {}", c["in"]);
        }
    }

    #[test]
    fn times_match_today() {
        let g = g();
        let now = g["whenSaved"]["now"].as_f64().unwrap();
        for c in g["whenSaved"]["cases"].as_array().unwrap() {
            // The golden was written with the language set to English (US) and the clock on UTC. Newer ICU spaces the AM and PM
            // with a narrow no-break space.
            let want = c["text"].as_str().unwrap().replace('\u{202f}', " ");
            assert_eq!(when_saved(c["at"].as_f64().unwrap(), now, &TimeZone::UTC, Clock::Us), want);
        }
    }

    #[test]
    fn other_clocks() {
        let at = 1_794_575_220_000.0; // 13:07 UTC
        assert_eq!(when_saved(at, at + 1000.0, &TimeZone::UTC, Clock::Au), "today at 1:07 pm");
        assert_eq!(when_saved(at, at + 1000.0, &TimeZone::UTC, Clock::H24), "today at 13:07");
        assert_eq!(when_saved(at, at + 3.0 * 86_400_000.0, &TimeZone::UTC, Clock::Au), "on 13 Nov at 1:07 pm");
        assert_eq!(Clock::from_lang("en_AU.UTF-8"), Clock::Au);
        assert_eq!(Clock::from_lang("en_US.UTF-8"), Clock::Us);
        assert_eq!(Clock::from_lang("de_DE.UTF-8"), Clock::H24);
        assert_eq!(Clock::from_lang(""), Clock::Us);
    }

    #[test]
    fn lists_say_how_long_ago() {
        let now = 1_794_575_220_000.0;
        let ago = |mins: f64| ago_words(now - mins * 60_000.0, now, &TimeZone::UTC, Clock::Au);
        assert_eq!(ago(0.0), "just now");
        assert_eq!(ago(1.4), "just now");
        assert_eq!(ago(5.0), "5 minutes ago");
        assert_eq!(ago(60.0), "an hour ago");
        assert_eq!(ago(3.0 * 60.0), "3 hours ago");
        assert_eq!(ago(24.0 * 60.0), "yesterday");
        assert_eq!(ago(5.0 * 24.0 * 60.0), "5 days ago");
        assert_eq!(ago(20.0 * 24.0 * 60.0), "24/10/2026");
        assert!(kept_words(now - 5.0 * 60_000.0, now, &TimeZone::UTC, Clock::Au).starts_with("5 minutes ago (Fri 13 Nov, 1:02 pm"));
    }

    #[test]
    fn sizes_match_today() {
        for c in g()["sizes"].as_array().unwrap() {
            assert_eq!(size_words(c["bytes"].as_f64().unwrap()), c["words"].as_str().unwrap(), "{}", c["bytes"]);
        }
        for c in g()["extra"].as_array().unwrap() {
            assert_eq!(extra_bytes(c["plain"].as_f64().unwrap(), c["full"].as_f64().unwrap()), c["extra"].as_f64().unwrap());
        }
        for c in g()["handover"].as_array().unwrap() {
            let b = c["bytes"].as_f64().unwrap_or(f64::NAN);
            assert_eq!(handover_fits(b), c["fits"].as_bool().unwrap(), "{}", c["bytes"]);
        }
    }

    #[test]
    fn names_come_off_a_copy_the_same_way() {
        for c in g()["names"].as_array().unwrap() {
            assert_eq!(has_names(&c["doc"]), c["has"].as_bool().unwrap());
            assert_eq!(with_names_off(&c["doc"]), c["off"], "the copy of {}", c["doc"]);
        }
    }
}
