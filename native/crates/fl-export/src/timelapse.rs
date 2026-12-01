//! The maths of a timelapse (`src/timelapse/plan.ts`), kept apart from the recorder so it can be tested without a window: when to take a
//! picture, how big, how many may be kept, and which pictures make the finished video. Held to `goldens/exportcmds/timelapse.json.gz`.
//!
//! The bounds, so a long session can't eat the machine: a picture is at most `MAX_SIDE` on its longest side, at most `MAX_PICTURES` are
//! kept and `MAX_DISK_BYTES` on disk; past either, every second picture is thrown away and the gap between pictures doubles.

pub const MAX_SIDE: u32 = 1280;
/// Tiny drawings (pixel art) are made bigger by whole numbers up to about this, so the video is not a postage stamp.
pub const MIN_SIDE: u32 = 640;
pub const MAX_PICTURES: usize = 1200;
pub const MAX_DISK_BYTES: u64 = 200 * 1024 * 1024;
/// The least time between two pictures to begin with. A change inside this waits for the end of it.
pub const START_GAP_MS: f64 = 4000.0;
/// The gap never grows past this, however long the session.
pub const MAX_GAP_MS: f64 = 120_000.0;
/// Pictures older than this are cleared away when a new recording starts.
pub const KEEP_DAYS: f64 = 14.0;
/// A picture is never held longer than this, so a short session does not turn into a slideshow.
pub const MAX_HOLD_SECONDS: f64 = 0.5;
/// How long the finished drawing stays on screen at the end.
pub const END_HOLD_SECONDS: f64 = 2.0;
/// A GIF is made no bigger than this on its longest side, because it gets huge fast.
pub const GIF_SIDE: f64 = 640.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub pictures: usize,
    pub bytes: u64,
}

pub fn limits_for() -> Limits {
    Limits { pictures: MAX_PICTURES, bytes: MAX_DISK_BYTES }
}

// ---------------------------------------------------------------- when to take a picture

#[derive(Clone, Copy, Debug)]
pub struct WhenFacts {
    /// The drawing (or the frame being looked at) is not what the last picture showed.
    pub changed: bool,
    /// When the last picture was taken, or None for none yet.
    pub last_at: Option<f64>,
    pub now: f64,
    pub gap_ms: f64,
    /// A picture is being taken right now.
    pub busy: bool,
    pub paused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    Take,
    /// Ask again in this many milliseconds, or never (None).
    Wait(Option<f64>),
}

/// What the recorder does about a change right now: take a picture, wait and ask again, or nothing. A change is taken as soon as the gap
/// since the last picture allows, and never more often.
pub fn when_to_take(f: &WhenFacts) -> When {
    if f.paused || !f.changed {
        return When::Wait(None);
    }
    if f.busy {
        return When::Wait(Some(250.0));
    }
    let Some(last) = f.last_at else { return When::Take };
    let left = f.gap_ms - (f.now - last);
    if left <= 0.0 {
        When::Take
    } else {
        When::Wait(Some(left))
    }
}

// ---------------------------------------------------------------- how big

/// JavaScript's `Math.round` (halves go up).
fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn even(n: f64) -> u32 {
    let r = round(n);
    (r + (r % 2.0)).max(2.0) as u32
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PicBox {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

/// The size of every picture of a session, from the drawing's size at the start. Even numbers, because video needs them.
pub fn picture_box(doc_w: f64, doc_h: f64) -> PicBox {
    let long = 1f64.max(doc_w).max(doc_h);
    let scale = if long > MAX_SIDE as f64 {
        MAX_SIDE as f64 / long
    } else if long < MIN_SIDE as f64 {
        1f64.max((MIN_SIDE as f64 / long).floor())
    } else {
        1.0
    };
    PicBox { width: even(doc_w * scale), height: even(doc_h * scale), scale }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub scale: f64,
    pub x: f64,
    pub y: f64,
}

/// How a drawing of this size sits inside the session's box: as large as fits, centred (the box never changes mid session).
pub fn fit_in_box(doc_w: f64, doc_h: f64, box_w: f64, box_h: f64) -> Fit {
    let scale = (box_w / 1f64.max(doc_w)).min(box_h / 1f64.max(doc_h));
    Fit { scale, x: (box_w - doc_w * scale) / 2.0, y: (box_h - doc_h * scale) / 2.0 }
}

/// A quick fingerprint of a picture's pixels, so a change nobody can see (renaming a layer) does not make a picture.
pub fn pixel_hash(pixels: &[u8]) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for w in pixels.chunks_exact(4) {
        h = (h ^ u32::from_le_bytes([w[0], w[1], w[2], w[3]])).wrapping_mul(16_777_619);
    }
    h
}

// ---------------------------------------------------------------- the pictures kept

#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    /// `tl-<session>-<number>`.
    pub id: String,
    /// When it was taken (milliseconds since 1970).
    pub at: f64,
    pub bytes: u64,
}

const SESSION_LEN: usize = 9;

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

fn padded(n: u64, len: usize) -> String {
    format!("{:0>len$}", base36(n))
}

/// A session's name: its start time in base 36, so names sort in the order sessions began.
pub fn session_name(started_at_ms: f64) -> String {
    padded((started_at_ms / 1000.0).floor().max(0.0) as u64, SESSION_LEN)
}

pub fn picture_id(session: &str, n: u64) -> String {
    format!("tl-{session}-{}", padded(n, 5))
}

/// A picture's session and number, from its id.
pub fn parse_picture_id(id: &str) -> Option<(String, u64)> {
    let rest = id.strip_prefix("tl-")?;
    let (s, n) = rest.split_once('-')?;
    let ok = |t: &str, len: usize| t.len() == len && t.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_lowercase());
    if !ok(s, SESSION_LEN) || !ok(n, 5) {
        return None;
    }
    Some((s.to_string(), u64::from_str_radix(n, 36).ok()?))
}

/// Sorts pictures into the order they were taken.
pub fn in_order(list: &[Kept]) -> Vec<Kept> {
    let mut v = list.to_vec();
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}

/// A saved picture as the library lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub size: u64,
    pub modified: f64,
}

pub struct Latest {
    pub session: String,
    pub pictures: Vec<Kept>,
    /// The ids of every older session's pictures, to clear away.
    pub others: Vec<String>,
}

/// The newest session among saved pictures, with its pictures in order; None when there are none.
pub fn latest_session(entries: &[Entry]) -> Option<Latest> {
    let mut by: std::collections::BTreeMap<String, Vec<Kept>> = Default::default();
    for e in entries {
        let Some((session, _)) = parse_picture_id(&e.id) else { continue };
        by.entry(session).or_default().push(Kept { id: e.id.clone(), at: e.modified, bytes: e.size });
    }
    let mut names: Vec<String> = by.keys().cloned().collect();
    let last = names.pop()?;
    let others = names.iter().flat_map(|n| by[n].iter().map(|k| k.id.clone())).collect();
    Some(Latest { pictures: in_order(&by[&last]), session: last, others })
}

/// Saved pictures older than this many days (to clear away).
pub fn stale_ids(entries: &[Entry], now: f64) -> Vec<String> {
    entries.iter().filter(|e| parse_picture_id(&e.id).is_some() && now - e.modified > KEEP_DAYS * 86_400_000.0).map(|e| e.id.clone()).collect()
}

/// True when keeping the list needs thinning.
pub fn over_bound(list: &[Kept], limits: &Limits) -> bool {
    list.len() > limits.pictures || list.iter().map(|k| k.bytes).sum::<u64>() > limits.bytes
}

/// Which pictures to throw away to get back under the bounds, and the gap to use from now on. Every second picture goes (the first and the
/// last always stay), as many rounds as it takes, and each round doubles the gap.
pub fn thin(list: &[Kept], limits: &Limits, gap_ms: f64) -> (Vec<String>, f64) {
    let mut kept = in_order(list);
    let mut gap = gap_ms;
    let mut drop = Vec::new();
    while over_bound(&kept, limits) && kept.len() > 2 {
        let last = kept.len() - 1;
        let mut next = Vec::new();
        for (i, k) in kept.into_iter().enumerate() {
            if i % 2 == 0 || i == last {
                next.push(k);
            } else {
                drop.push(k.id);
            }
        }
        kept = next;
        gap = MAX_GAP_MS.min(gap * 2.0);
    }
    (drop, gap)
}

// ---------------------------------------------------------------- the finished video

pub struct LengthOption {
    pub id: &'static str,
    pub label: &'static str,
    /// About this long, in seconds. None means every picture once.
    pub seconds: Option<f64>,
}

pub const LENGTHS: &[LengthOption] = &[
    LengthOption { id: "quick", label: "About 10 seconds", seconds: Some(10.0) },
    LengthOption { id: "short", label: "About 20 seconds", seconds: Some(20.0) },
    LengthOption { id: "medium", label: "About 30 seconds", seconds: Some(30.0) },
    LengthOption { id: "minute", label: "About a minute", seconds: Some(60.0) },
    LengthOption { id: "all", label: "Every picture, one after the other", seconds: None },
];
pub const DEFAULT_LENGTH: &str = "medium";

#[derive(Clone, Debug, PartialEq)]
pub struct Timing {
    /// Which picture (index into the pictures kept, in order) fills each frame of the video.
    pub indices: Vec<usize>,
    pub fps: f64,
    /// How long the video comes out, in seconds.
    pub seconds: f64,
}

/// Which pictures make the video. Pictures are spread evenly across the length asked for, the first and last always in. Fewer pictures than
/// frames means some are held; the hold is capped, so the video can come out shorter than asked. The last picture stays a little longer.
pub fn timing(pictures: usize, seconds: Option<f64>, fps: f64) -> Timing {
    timing_with(pictures, seconds, fps, END_HOLD_SECONDS)
}

pub fn timing_with(pictures: usize, seconds: Option<f64>, fps: f64, end_hold: f64) -> Timing {
    if pictures == 0 {
        return Timing { indices: vec![], fps, seconds: 0.0 };
    }
    let max_hold = 1f64.max(round(fps * MAX_HOLD_SECONDS));
    let asked = match seconds {
        None => pictures as f64,
        Some(s) => 1f64.max(round(s * fps)),
    };
    let want = asked.min(pictures as f64 * max_hold) as usize;
    let mut indices = Vec::with_capacity(want);
    for i in 0..want {
        indices.push(if want == 1 { pictures - 1 } else { round((i * (pictures - 1)) as f64 / (want - 1) as f64) as usize });
    }
    if want > 1 {
        for _ in 0..round(end_hold * fps) as usize {
            indices.push(pictures - 1);
        }
    }
    let seconds = indices.len() as f64 / fps;
    Timing { indices, fps, seconds }
}

/// How many times faster than you drew it the video plays: the session's length over the video's. 1 or more.
pub fn speed_up(session_seconds: f64, video_seconds: f64) -> f64 {
    if video_seconds <= 0.0 {
        return 1.0;
    }
    1f64.max(session_seconds / video_seconds)
}

/// "47 minutes", "1 hour 5 minutes", "30 seconds", in plain words.
pub fn words(seconds: f64) -> String {
    let s = round(seconds) as i64;
    if s < 60 {
        return if s == 1 { "1 second".into() } else { format!("{s} seconds") };
    }
    let m = round(s as f64 / 60.0) as i64;
    if m < 60 {
        return if m == 1 { "1 minute".into() } else { format!("{m} minutes") };
    }
    let (h, r) = (m / 60, m % 60);
    let hours = if h == 1 { "1 hour".to_string() } else { format!("{h} hours") };
    if r == 0 {
        hours
    } else if r == 1 {
        format!("{hours} 1 minute")
    } else {
        format!("{hours} {r} minutes")
    }
}

/// "1:05" or "1:02:03", for the badge's clock.
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).floor() as u64;
    let (h, m, r) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{r:02}")
    } else {
        format!("{m}:{r:02}")
    }
}

// ---------------------------------------------------------------- the file

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mp4,
    Webm,
    Gif,
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Kind::Mp4 => "mp4",
            Kind::Webm => "webm",
            Kind::Gif => "gif",
        }
    }
}

/// H.264 plays everywhere, so it is first. A GIF is for places that only take a picture that moves.
pub const FORMATS: &[(Kind, &str, &str)] = &[
    (Kind::Mp4, "MP4 video (H.264)", "Plays everywhere: phones, social sites, editors and stream clips."),
    (Kind::Webm, "WebM video", "Good for web pages. Some editors and phones will not open it."),
    (Kind::Gif, "GIF", "A small moving picture. Big and grainy next to a video, so it is made smaller and slower."),
];

/// Frames a second for each kind of file.
pub fn fps_for(kind: Kind) -> f64 {
    if kind == Kind::Gif {
        15.0
    } else {
        30.0
    }
}

/// The size of the finished file: the pictures' own size, or smaller for a GIF. Even numbers, as video needs.
pub fn export_size(box_w: u32, box_h: u32, kind: Kind) -> (u32, u32) {
    let k = if kind == Kind::Gif { 1f64.min(GIF_SIDE / box_w.max(box_h) as f64) } else { 1.0 };
    (even(box_w as f64 * k), even(box_h as f64 * k))
}
