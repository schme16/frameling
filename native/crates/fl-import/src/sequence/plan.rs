//! A folder or a zip of pictures as frames: which files are pictures, in what order (2 before 10), which belong to the same run, and what
//! is missing from it (`src/import/sequence/plan.ts`). Names in, a plan out.

use crate::common::plural_n;
use std::cmp::Ordering;

pub const SEQUENCE_ACCEPT: &str = ".png,.jpg,.jpeg,.webp,.bmp,.gif";
/// The most pictures taken from one folder or zip.
pub const MAX_SEQUENCE: usize = 2000;

/// What a person calls a picture here. GIF is included (its first picture is used).
pub fn is_sequence_picture(path: &str) -> bool {
    let l = path.to_lowercase();
    ["png", "jpg", "jpeg", "webp", "bmp", "gif"].iter().any(|e| l.ends_with(&format!(".{e}")))
}

pub fn base(path: &str) -> &str {
    &path[path.rfind('/').map(|i| i + 1).unwrap_or(0)..]
}

/// Files a computer makes without being asked: never a frame, and not worth mentioning.
pub fn is_junk(path: &str) -> bool {
    let b = base(path);
    let lb = b.to_lowercase();
    b.is_empty() || b.starts_with('.') || path.starts_with("__MACOSX/") || path.contains("/__MACOSX/") || lb == "thumbs.db" || lb == "desktop.ini"
}

/// `/(\d+)|(\D+)/g`: runs of digits and runs of everything else.
fn chunks(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut digit: Option<bool> = None;
    for c in s.chars() {
        let d = c.is_ascii_digit();
        if digit.is_some_and(|x| x != d) {
            out.push(std::mem::take(&mut cur));
        }
        digit = Some(d);
        cur.push(c);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Orders names the way a person does: by the numbers in them, so frame2 comes before frame10, and capitals don't matter.
pub fn natural_compare(a: &str, b: &str) -> Ordering {
    let (pa, pb) = (chunks(&a.to_lowercase()), chunks(&b.to_lowercase()));
    for i in 0..pa.len().min(pb.len()) {
        let (x, y) = (&pa[i], &pb[i]);
        if x == y {
            continue;
        }
        let (nx, ny) = (x.starts_with(|c: char| c.is_ascii_digit()), y.starts_with(|c: char| c.is_ascii_digit()));
        if nx && ny {
            // Compare as numbers without ever making one too big to hold: fewer digits (after leading zeros) is smaller.
            let (sx, sy) = (strip_zeros(x), strip_zeros(y));
            if sx.len() != sy.len() {
                return sx.len().cmp(&sy.len());
            }
            if sx != sy {
                return sx.cmp(sy);
            }
            // Same number, written differently (01 and 1): the shorter one first.
            return x.len().cmp(&y.len());
        }
        return if x < y { Ordering::Less } else { Ordering::Greater };
    }
    pa.len().cmp(&pb.len()).then(a.cmp(b))
}

fn strip_zeros(s: &str) -> &str {
    let t = s.trim_start_matches('0');
    if t.is_empty() { &s[s.len() - 1..] } else { t }
}

/// The folder and the name up to the frame number: "walk/run-0012.png" is in the run "walk/run".
pub fn run_of(path: &str) -> String {
    let dir = &path[..path.rfind('/').map(|i| i + 1).unwrap_or(0)];
    let b = base(path);
    let name = match b.rfind('.') {
        Some(i) if i > 0 || true => &b[..i],
        _ => b,
    };
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let stem = if stem.len() < name.len() { stem.trim_end_matches(|c: char| c.is_whitespace() || c == '.' || c == '_' || c == '-') } else { name };
    format!("{dir}{stem}")
}

/// The number a name ends in, or None.
pub fn frame_number_of(path: &str) -> Option<u64> {
    let b = base(path);
    let dot = b.rfind('.')?;
    let before = &b[..dot];
    let digits: String = before.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
    (!digits.is_empty() && digits.len() < 10).then(|| digits.parse().unwrap())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// Shown to the person: the name the frames share ("walk"), or "Pictures" when they have none.
    pub label: String,
    pub key: String,
    /// In order.
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gap {
    /// The numbers that are missing between two pictures, first to last.
    pub from: u64,
    pub to: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SequencePlan {
    /// Every picture, in order, up to the limit.
    pub pictures: Vec<String>,
    /// Files that are not pictures (named, so it can say so). Junk is left out of this list.
    pub others: Vec<String>,
    /// Pictures past the limit.
    pub over_limit: usize,
    /// Groups of pictures that share a name: two or more means the folder holds more than one run.
    pub runs: Vec<Run>,
    /// Numbers missing from the biggest run.
    pub gaps: Vec<Gap>,
}

/// Finds the missing numbers in a run of numbered pictures (first to last).
pub fn gaps_in(paths: &[String]) -> Vec<Gap> {
    let nums: Vec<Option<u64>> = paths.iter().map(|p| frame_number_of(p)).collect();
    if nums.iter().any(|n| n.is_none()) {
        return Vec::new();
    }
    let mut list: Vec<u64> = nums.into_iter().flatten().collect();
    list.sort();
    (1..list.len()).filter(|i| list[*i] > list[i - 1] + 1).map(|i| Gap { from: list[i - 1] + 1, to: list[i] - 1 }).collect()
}

/// Sorts and sorts out a list of file names (paths with "/" inside a zip or a folder).
pub fn plan_sequence(names: &[String]) -> SequencePlan {
    let clean: Vec<&String> = names.iter().filter(|n| !is_junk(n)).collect();
    let mut pics: Vec<String> = clean.iter().filter(|n| is_sequence_picture(n)).map(|s| s.to_string()).collect();
    pics.sort_by(|a, b| natural_compare(a, b));
    let mut others: Vec<String> = clean.iter().filter(|n| !is_sequence_picture(n)).map(|s| s.to_string()).collect();
    others.sort_by(|a, b| natural_compare(a, b));
    let over_limit = pics.len().saturating_sub(MAX_SEQUENCE);
    let pictures: Vec<String> = pics.into_iter().take(MAX_SEQUENCE).collect();
    let mut by_run: Vec<(String, Vec<String>)> = Vec::new();
    for p in &pictures {
        let k = run_of(p);
        match by_run.iter_mut().find(|r| r.0 == k) {
            Some(r) => r.1.push(p.clone()),
            None => by_run.push((k, vec![p.clone()])),
        }
    }
    let runs: Vec<Run> = by_run.into_iter().map(|(key, paths)| Run { label: if base(&key).is_empty() { "Pictures".into() } else { base(&key).to_string() }, key, paths }).collect();
    let mut sorted: Vec<&Run> = runs.iter().collect();
    sorted.sort_by(|a, b| b.paths.len().cmp(&a.paths.len()));
    let gaps = sorted.first().map(|b| gaps_in(&b.paths)).unwrap_or_default();
    SequencePlan { pictures, others, over_limit, runs, gaps }
}

/// Which pictures a choice of run uses: all of them (None), or one run.
pub fn pictures_of(plan: &SequencePlan, run: Option<&str>) -> Vec<String> {
    match run {
        None => plan.pictures.clone(),
        Some(r) => plan.runs.iter().find(|x| x.key == r).map(|x| x.paths.clone()).unwrap_or_else(|| plan.pictures.clone()),
    }
}

/// "7", "7 to 9".
pub fn gap_text(g: &Gap) -> String {
    if g.from == g.to { format!("{}", g.from) } else { format!("{} to {}", g.from, g.to) }
}

/// A list of names for a sentence: the first few, then "and 3 more".
pub fn name_list(names: &[String], show: usize) -> String {
    let shown: Vec<&str> = names.iter().take(show).map(|n| base(n)).collect();
    if names.len() > show { format!("{} and {} more", shown.join(", "), names.len() - show) } else { shown.join(", ") }
}

pub struct FoundFacts {
    pub picked: Vec<String>,
    /// Pictures that could not be read, with the reason.
    pub unreadable: Vec<(String, String)>,
    pub sizes: Vec<(usize, usize)>,
}

pub struct Summary {
    pub found: String,
    pub left: Vec<String>,
    pub notes: Vec<String>,
}

/// What it found, in a sentence or two, for the top of the dialog.
pub fn found_summary(plan: &SequencePlan, f: &FoundFacts) -> Summary {
    let good: Vec<&String> = f.picked.iter().filter(|p| !f.unreadable.iter().any(|u| &u.0 == *p)).collect();
    let ok = good.len();
    let first = good.first().map(|g| base(g)).unwrap_or("");
    let last = good.last().map(|g| base(g)).unwrap_or("");
    let mut by_size: Vec<(String, usize)> = Vec::new();
    for s in &f.sizes {
        let k = format!("{} x {}", s.0, s.1);
        match by_size.iter_mut().find(|e| e.0 == k) {
            Some(e) => e.1 += 1,
            None => by_size.push((k, 1)),
        }
    }
    let size_text = if by_size.len() == 1 { format!(", all {}", by_size[0].0) } else { String::new() };
    let found = if ok == 0 { "No pictures it could read.".to_string() } else { format!("{}{}{size_text}.", plural_n(ok, "picture"), if ok > 1 { format!(" ({first} to {last})") } else { format!(" ({first})") }) };
    let mut left = Vec::new();
    if !plan.others.is_empty() {
        let n = plan.others.len();
        left.push(format!("{} that {} {}: {}.", plural_n(n, "file"), if n == 1 { "isn't" } else { "aren't" }, if n == 1 { "a picture" } else { "pictures" }, name_list(&plan.others, 4)));
    }
    if !f.unreadable.is_empty() {
        let shown: Vec<String> = f.unreadable.iter().take(3).map(|u| format!("{} ({})", base(&u.0), u.1)).collect();
        left.push(format!("{} that couldn't be read: {}{}.", plural_n(f.unreadable.len(), "picture"), shown.join(", "), if f.unreadable.len() > 3 { format!(" and {} more", f.unreadable.len() - 3) } else { String::new() }));
    }
    if plan.over_limit > 0 {
        left.push(format!("{} past the limit of 2,000.", plural_n(plan.over_limit, "picture")));
    }
    let mut notes = Vec::new();
    if by_size.len() > 1 {
        let mut sorted = by_size.clone();
        sorted.sort_by(|a, b| b.1.cmp(&a.1));
        let top: Vec<String> = sorted.iter().take(3).map(|(s, n)| format!("{n} at {s}")).collect();
        notes.push(format!("The pictures are not all the same size ({}{}). Smaller ones sit in the middle of a frame as big as the biggest.", top.join(", "), if sorted.len() > 3 { " and more" } else { "" }));
    }
    if !plan.gaps.is_empty() {
        let one = plan.gaps.len() == 1 && plan.gaps[0].from == plan.gaps[0].to;
        let shown: Vec<String> = plan.gaps.iter().take(3).map(gap_text).collect();
        notes.push(format!("{} {}{} {} missing from the run, so the animation skips ahead there.", if one { "Number" } else { "Numbers" }, shown.join(", "), if plan.gaps.len() > 3 { " and more" } else { "" }, if one { "is" } else { "are" }));
    }
    Summary { found, left, notes }
}

pub struct SequenceReport {
    pub headline: String,
    pub left: Vec<String>,
    pub info: Vec<String>,
}

/// Everything it brought in and left out, as the toast and the list say it.
pub fn sequence_report(name: &str, added: bool, frames: usize, size: (usize, usize), plan: &SequencePlan, unreadable: &[(String, String)], notes: &[String]) -> SequenceReport {
    let f = found_summary(plan, &FoundFacts { picked: plan.pictures.clone(), unreadable: unreadable.to_vec(), sizes: Vec::new() });
    let headline = format!("{} \"{name}\": {} of {} x {}.", if added { "Added" } else { "Opened" }, plural_n(frames, "frame"), size.0, size.1);
    let mut info: Vec<String> = f.notes.into_iter().filter(|n| !n.contains("same size")).collect();
    info.extend(notes.iter().cloned());
    SequenceReport { headline, left: f.left, info }
}
