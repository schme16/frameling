//! Works out what an export will be (which frames, how big, what it is called) before anything is drawn (`src/export/plan.ts`).
//! Pure functions on the document.

use crate::clip_play::{baked_positions, clip_direction, clip_plays, has_play_settings, is_back_and_forth, js_round, still_positions};
use crate::settings::{ai_frames_of, format_info, one_frame_only, ExportSettings, RangeKind, Layout, SheetSettings};
use fl_doc::jv::{f_or, list, s};
use serde_json::Value;

pub const MAX_SIDE: u32 = 8192;
pub const MAX_FRAMES: usize = 5000;
/// The biggest sprite sheet: the largest picture most graphics cards and engines will load.
pub const MAX_SHEET_SIDE: u32 = 16384;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub range: FrameRange,
    /// How many pictures the file holds.
    pub count: usize,
    /// For a clip that plays another way, in a format with no setting for it: which frame of the range each picture shows,
    /// counted from the first.
    pub order: Option<Vec<usize>>,
    /// Whether the file repeats for ever.
    pub r#loop: bool,
    /// The loop setting comes from the clip being exported (not from the box).
    pub loop_from_clip: bool,
    pub width: u32,
    pub height: u32,
    /// A file name base, with no extension.
    pub name: String,
    /// Why this cannot be exported as set, in plain words.
    pub problem: Option<String>,
}

pub fn doc_length(doc: &Value) -> usize {
    f_or(doc, "length", 1.0).max(1.0) as usize
}

/// `isAnimated` (src/core/animation.ts): the document's own say, else more than one frame.
pub fn is_animated(doc: &Value) -> bool {
    let length = doc.get("editing").and_then(|e| e.get(0)).and_then(|l| l.get("length")).and_then(Value::as_f64).unwrap_or_else(|| f_or(doc, "length", 1.0));
    doc.get("animated").and_then(Value::as_bool).unwrap_or(length > 1.0)
}

pub fn doc_name(doc: &Value) -> &str {
    s(doc, "name").unwrap_or("")
}

pub fn has_pixel_layers(doc: &Value) -> bool {
    list(doc, "layers").iter().any(|l| s(l, "kind") != Some("vector"))
}

/// Scales that make sense for the document: whole numbers for pixel art (bigger ones too for a tiny sprite, or its GIF would be a speck),
/// friendly steps otherwise.
pub fn scale_choices(doc: &Value) -> Vec<f64> {
    if !has_pixel_layers(doc) {
        return vec![0.25, 0.5, 1.0, 2.0, 3.0, 4.0];
    }
    let side = f_or(doc, "width", 1.0).max(f_or(doc, "height", 1.0));
    let mut out = vec![1.0, 2.0, 3.0, 4.0, 6.0, 8.0];
    out.extend([16.0, 32.0].into_iter().filter(|k| side * k <= 1024.0));
    out
}

/// The scale where one art pixel becomes one pixel, or None when the layers don't share one pixel size.
pub fn art_scale(doc: &Value) -> Option<f64> {
    let art: Vec<&Value> = list(doc, "layers").iter().filter(|l| !truthy(l.get("reference")) && !(s(l, "kind").unwrap_or("vector") == "vector" && l.get("rig").is_some_and(|r| !r.is_null()))).collect();
    if art.is_empty() || !art.iter().all(|l| s(l, "kind").unwrap_or("vector") != "vector") {
        return None;
    }
    let sizes: Vec<f64> = art.iter().map(|l| f_or(l, "pixelSize", 1.0)).collect();
    if sizes.iter().any(|p| *p != sizes[0]) {
        return None;
    }
    (sizes[0] >= 1.0).then(|| 1.0 / sizes[0])
}

fn truthy(v: Option<&Value>) -> bool {
    fl_doc::jv::truthy(v)
}

/// A sprite sheet for an engine (or JSON, or a page) of pixel art goes out at real size; only "Just the picture" keeps the size picked.
pub fn sheet_real_size(doc: &Value, s: &ExportSettings) -> Option<f64> {
    if s.format != "sheet" {
        return None;
    }
    let art = art_scale(doc)?;
    (s.sheet.engine_id() != "none").then_some(art)
}

/// The settings with a sheet for an engine put at real size.
pub fn with_real_size(doc: &Value, s: &ExportSettings) -> ExportSettings {
    match sheet_real_size(doc, s) {
        Some(art) if s.scale != art => ExportSettings { scale: art, ..s.clone() },
        _ => s.clone(),
    }
}

pub fn scale_allowed(doc: &Value, scale: f64) -> bool {
    scale_choices(doc).contains(&scale) || Some(scale) == art_scale(doc)
}

/// The background of every artboard, or just the document's when there is one page.
pub fn board_backgrounds(doc: &Value) -> Vec<Option<String>> {
    let bg = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
    let boards = list(doc, "artboards");
    if boards.len() < 2 {
        return vec![bg(doc.get("background"))];
    }
    boards.iter().map(|a| match a.get("content") {
        Some(c) if !c.is_null() => bg(c.get("background")),
        _ => bg(doc.get("background")),
    }).collect()
}

pub fn default_settings(doc: &Value) -> ExportSettings {
    let pixel = has_pixel_layers(doc);
    let side = f_or(doc, "width", 1.0).max(f_or(doc, "height", 1.0));
    let scale = if pixel { scale_choices(doc).iter().rev().copied().find(|c| *c <= 512.0 / side).unwrap_or(1.0) } else { 1.0 };
    ExportSettings {
        // An animation starts as a video where this computer can make one (as today's does), else a GIF.
        format: if doc_length(doc) > 1 { if crate::video::support("mp4", "av1", false).is_ok() { "mp4".into() } else { "gif".into() } } else { "png".into() },
        scale,
        transparent: board_backgrounds(doc).iter().all(Option::is_none),
        sheet: SheetSettings::default(),
        ..ExportSettings::default()
    }
}

/// How many frames from the start have a drawing on any layer, when that is fewer than the animation's length.
pub fn drawn_frames(doc: &Value) -> Option<usize> {
    if !list(doc, "audio").is_empty() {
        return None;
    }
    let mut drawn = 0.0f64;
    for l in list(doc, "layers") {
        for c in list(l, "cels") {
            drawn = drawn.max(f_or(c, "start", 0.0) + f_or(c, "length", 0.0));
        }
    }
    (drawn > 0.0 && drawn < doc_length(doc) as f64).then_some(drawn as usize)
}

/// The in and out range, kept inside the animation, or None when there isn't one.
pub fn in_out_range(doc: &Value) -> Option<FrameRange> {
    let io = doc.get("inOut").filter(|v| v.is_object())?;
    let last = doc_length(doc).saturating_sub(1) as f64;
    let (a, b) = (f_or(io, "start", 0.0), f_or(io, "end", 0.0));
    let start = a.min(b).min(last).max(0.0) as usize;
    let end = a.max(b).min(last).max(0.0) as usize;
    if start == 0 && end as f64 == last {
        return None;
    }
    Some(FrameRange { start, end })
}

fn clip_by_id<'a>(doc: &'a Value, id: Option<&str>) -> Option<&'a Value> {
    let id = id?;
    list(doc, "clips").iter().find(|c| s(c, "id") == Some(id))
}

/// The frames an export covers: the whole animation, one clip, the play range, or the frame being looked at.
pub fn resolve_range(doc: &Value, st: &ExportSettings, current_frame: usize) -> FrameRange {
    let last = doc_length(doc).saturating_sub(1);
    let clamp = |n: f64| js_round(n).max(0.0).min(last as f64) as usize;
    if one_frame_only(st) {
        let f = current_frame.min(last);
        return FrameRange { start: f, end: f };
    }
    if st.range == RangeKind::Clip {
        if let Some(c) = clip_by_id(doc, st.clip_id.as_deref()) {
            let (a, b) = (f_or(c, "start", 0.0), f_or(c, "end", 0.0));
            return FrameRange { start: clamp(a.min(b)), end: clamp(a.max(b)) };
        }
    }
    if st.range == RangeKind::InOut {
        if let Some(io) = in_out_range(doc) {
            return io;
        }
    }
    FrameRange { start: 0, end: last }
}

/// Output size in pixels. Videos need even numbers.
pub fn output_size(doc: &Value, scale: f64, even: bool) -> (u32, u32) {
    let mut w = js_round(f_or(doc, "width", 1.0) * scale).max(1.0) as u32;
    let mut h = js_round(f_or(doc, "height", 1.0) * scale).max(1.0) as u32;
    if even {
        w += w % 2;
        h += h % 2;
    }
    (w, h)
}

/// A name that is safe as a file name on every system and still reads like what the person typed.
pub fn file_safe(name: &str, fallback: &str) -> String {
    let cleaned: String = name.chars().filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && (*c as u32) >= 0x20).collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let out = collapsed.trim().trim_start_matches('.').to_string();
    if out.is_empty() { fallback.to_string() } else { out }
}

fn plain_letter(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => "a",
        'ç' | 'ć' | 'č' => "c",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' => "e",
        'ì' | 'í' | 'î' | 'ï' => "i",
        'ñ' | 'ń' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => "o",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => "u",
        'ý' | 'ÿ' => "y",
        'š' | 'ś' => "s",
        'ž' | 'ź' | 'ż' => "z",
        _ => return None,
    })
}

/// Lowercase, hyphenated: for paths inside game projects, where spaces and capitals only cause trouble.
pub fn slug(name: &str, fallback: &str) -> String {
    game_safe(name, fallback, false)
}

/// What a sprite sheet is called after its drawing: like `slug`, but an underscore is no trouble, so `ss_meals` stays `ss_meals`. (Sprites
/// inside a sheet keep `slug`, so a game that already loads `hero-run-0.tres` still finds it.)
pub fn sheet_name(name: &str, fallback: &str) -> String {
    game_safe(name, fallback, true)
}

fn game_safe(name: &str, fallback: &str, underscores: bool) -> String {
    let mut plain = String::new();
    for c in name.to_lowercase().chars() {
        match plain_letter(c) {
            Some(p) => plain.push_str(p),
            None => plain.push(c),
        }
    }
    let mut out = String::new();
    let mut gap = false;
    for c in plain.chars() {
        if c.is_ascii_alphanumeric() {
            if gap && !out.is_empty() && !out.ends_with('_') {
                out.push('-');
            }
            gap = false;
            out.push(c);
        } else if underscores && c == '_' && !gap && !out.is_empty() {
            out.push('_');
        } else {
            gap = true;
        }
    }
    if out.is_empty() { fallback.to_string() } else { out }
}

/// The name typed for the export, safe for a file and without the ending it gets anyway, or None when the drawing's own name is used.
pub fn typed_name(st: &ExportSettings) -> Option<String> {
    let mut name = file_safe(st.name.as_deref()?, "");
    let extra: &[&str] = match st.format.as_str() {
        "jpeg" => &["jpeg"],
        "lottie" => &["json", "lottie"],
        "sheet" => &["png"],
        _ => &[],
    };
    let ending = std::iter::once(extension_of(st)).chain(extra.iter().copied()).find(|e| {
        let at = name.len().checked_sub(e.len() + 1);
        at.is_some_and(|i| name.is_char_boundary(i) && name[i..].starts_with('.') && name[i + 1..].eq_ignore_ascii_case(e))
    });
    if let Some(e) = ending {
        name.truncate(name.len() - e.len() - 1);
    }
    let name = name.trim_end().to_string();
    (!name.is_empty()).then_some(name)
}

/// What the export goes by: the name typed for it, else the drawing's.
pub fn out_name(doc: &Value, st: &ExportSettings) -> String {
    typed_name(st).unwrap_or_else(|| file_safe(doc_name(doc), "Untitled"))
}

/// Pictures to look at keep the direction but hold each frame once, however often the clip repeats; the rest bake the whole run.
pub fn clip_play_order(doc: &Value, st: &ExportSettings, range: FrameRange) -> Option<Vec<usize>> {
    let info = format_info(&st.format);
    if st.range != RangeKind::Clip || !info.baked || one_frame_only(st) {
        return None;
    }
    let clip = clip_by_id(doc, st.clip_id.as_deref())?;
    if !has_play_settings(clip) {
        return None;
    }
    let len = range.end - range.start + 1;
    let dir = clip_direction(clip);
    if info.stills {
        let once = still_positions(len, dir);
        return if once.iter().enumerate().all(|(i, p)| *p == i) { None } else { Some(once) };
    }
    Some(baked_positions(len, dir, clip_plays(clip)))
}

/// Whether the file repeats for ever. An exported clip sets this itself, unless the box was ticked by hand.
pub fn export_loop(doc: &Value, st: &ExportSettings) -> (bool, bool) {
    let clip = if st.range == RangeKind::Clip && format_info(&st.format).loops { clip_by_id(doc, st.clip_id.as_deref()) } else { None };
    match clip {
        Some(c) if !st.loop_touched => (truthy(c.get("loop")), true),
        _ => (st.r#loop, false),
    }
}

/// What the clip being exported does when it plays, in plain words ("plays 3 times"), or None when no clip sets the loop.
pub fn clip_loop_words(doc: &Value, st: &ExportSettings) -> Option<(String, String)> {
    let clip = if st.range == RangeKind::Clip && format_info(&st.format).loops { clip_by_id(doc, st.clip_id.as_deref())? } else { return None };
    let n = clip_plays(clip);
    let plays = if truthy(clip.get("loop")) {
        "loops for ever".to_string()
    } else if n > 1.0 {
        format!("plays {} {}", n, if is_back_and_forth(clip_direction(clip)) { "ways" } else { "times" })
    } else {
        "plays once".to_string()
    };
    Some((s(clip, "name").unwrap_or("").to_string(), plays))
}

/// The document frame each picture of the export shows, in the order the file has them.
pub fn plan_frames(plan: &Plan) -> Vec<usize> {
    (0..plan.count).map(|i| plan.range.start + plan.order.as_ref().and_then(|o| o.get(i).copied()).unwrap_or(i)).collect()
}

pub fn plan_export(doc: &Value, st: &ExportSettings, current_frame: usize) -> Plan {
    let info = format_info(&st.format);
    let range = resolve_range(doc, st, current_frame);
    let order = clip_play_order(doc, st, range);
    let count = order.as_ref().map_or(range.end - range.start + 1, Vec::len);
    let (width, height) = output_size(doc, st.scale, info.video);
    let mut name = file_safe(doc_name(doc), "Untitled");
    let one = one_frame_only(st);
    if info.animated && !one && st.range == RangeKind::Clip {
        if let Some(c) = clip_by_id(doc, st.clip_id.as_deref()) {
            name += &format!("-{}", file_safe(s(c, "name").unwrap_or(""), "Untitled"));
        }
    }
    // The sheet and the PNG sequence name their own files; only the picture formats add the frame to the name. A set of files
    // (icons, favicons, a contact sheet) has its own ending instead.
    if let Some(suffix) = info.name_suffix {
        name += suffix;
    } else {
        if one && doc_length(doc) > 1 {
            name += &format!("-frame-{}", range.start + 1);
        }
        if info.animated && !one && st.range == RangeKind::InOut && in_out_range(doc).is_some() {
            name += &format!("-frames-{}-{}", range.start + 1, range.end + 1);
        }
    }
    // A name typed by hand is used just as it was typed.
    if let Some(typed) = typed_name(st) {
        name = typed;
    }
    let problem = if !(st.scale > 0.0) {
        Some("Pick a size first.".to_string())
    } else if width > MAX_SIDE || height > MAX_SIDE {
        Some(format!("That is bigger than {MAX_SIDE} pixels on one side. Choose a smaller size."))
    } else if count > MAX_FRAMES {
        Some("That is a lot of frames. Try exporting one clip at a time.".to_string())
    } else if st.range == RangeKind::Clip && info.animated && !one && clip_by_id(doc, st.clip_id.as_deref()).is_none() {
        Some("Pick which clip to export.".to_string())
    } else if !info.live {
        Some(info.later.to_string())
    } else if info.video && count < 2 {
        Some(if is_animated(doc) { "A video needs at least two frames. Try the whole animation or a clip.".to_string() } else { "A video needs at least two frames, and this drawing is a picture. Add animation first, then export again.".to_string() })
    } else if st.format == "stickers" && crate::stickers::sticker_pick(st.sticker_for.as_deref()).is_empty() {
        Some("Pick at least one app.".to_string())
    } else if st.format == "contact" {
        crate::contact::contact_problem(&crate::contact::contact_sheet_size(doc, count, st).1)
    } else {
        None
    };
    let (looping, from_clip) = export_loop(doc, st);
    Plan { range, count, order, r#loop: looping, loop_from_clip: from_clip, width, height, name, problem }
}

/// Zero-padded frame numbers: 0001, 0002... with enough digits for the count.
pub fn frame_number(index: usize, count: usize) -> String {
    format!("{:0>width$}", index + 1, width = 4.max(count.to_string().len()))
}

/// The file extension an export is saved with.
pub fn extension_for(format: &str) -> &'static str {
    format_info(format).ext
}

/// The same for these settings: Illustrator files, one per frame, come in a zip (`extensionFor`).
pub fn extension_of(st: &ExportSettings) -> &'static str {
    if st.format == "ai" && ai_frames_of(st) == "files" { "zip" } else { extension_for(&st.format) }
}

/// Whether the sheet layout settings can be honoured (packed layouts need trim to be worthwhile, but never fail).
pub fn sheet_layout(st: &ExportSettings) -> Layout {
    st.sheet.layout
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc() -> Value {
        json!({"name": "My: hero?", "width": 100, "height": 60, "length": 10, "fps": 12, "background": null, "layers": [], "clips": [{"id": "c1", "name": "Run", "start": 2, "end": 5, "loop": false, "direction": "pingpong", "repeat": 2}]})
    }

    #[test]
    fn a_game_name_is_lower_case_with_dashes_and_keeps_its_underscores() {
        for (name, want) in [("ss_meals", "ss_meals"), ("My Hero!", "my-hero"), ("walk_ cycle", "walk_cycle"), ("a _ b", "a-b"), ("___", "x"), ("Café_01", "cafe_01")] {
            assert_eq!(sheet_name(name, "x"), want, "{name}");
        }
        assert_eq!(slug("run_0", "x"), "run-0");
    }

    #[test]
    fn a_typed_name_is_used_just_as_typed_and_the_drawings_own_until_then() {
        let mut st = ExportSettings { format: "gif".into(), range: RangeKind::Clip, clip_id: Some("c1".into()), ..Default::default() };
        assert_eq!(plan_export(&doc(), &st, 0).name, "My hero-Run");
        for (typed, want) in [("Walk cycle", "Walk cycle"), (" final.GIF ", "final"), ("v1.2", "v1.2"), ("a/b:c", "abc"), ("  ", "My hero-Run"), (".gif", "gif"), ("\u{e9}t\u{e9}", "\u{e9}t\u{e9}")] {
            st.name = Some(typed.into());
            assert_eq!(plan_export(&doc(), &st, 0).name, want, "{typed:?}");
        }
        st.name = Some("shot.jpeg".into());
        st.format = "jpeg".into();
        assert_eq!(plan_export(&doc(), &st, 3).name, "shot", "no frame number after a typed name");
        assert_eq!(out_name(&doc(), &ExportSettings::default()), "My hero");
    }

    #[test]
    fn names_are_safe_and_numbers_padded() {
        assert_eq!(file_safe("My: hero?", "x"), "My hero");
        assert_eq!(file_safe("  ...  ", "Untitled"), "Untitled");
        assert_eq!(slug("Kitchen sink!", "s"), "kitchen-sink");
        assert_eq!(slug("Café Ünit", "s"), "cafe-unit");
        assert_eq!(frame_number(0, 12), "0001");
        assert_eq!(frame_number(11, 12345), "00012");
    }

    #[test]
    fn a_clip_that_plays_back_and_forth_is_baked_into_a_gif() {
        let d = doc();
        let st = ExportSettings { format: "gif".into(), range: RangeKind::Clip, clip_id: Some("c1".into()), ..Default::default() };
        let p = plan_export(&d, &st, 0);
        assert_eq!(p.range, FrameRange { start: 2, end: 5 });
        // Four frames back and forth twice: 4 + 2 + 3 pictures.
        assert_eq!(p.count, 7);
        assert_eq!(p.name, "My hero-Run");
        assert!(!p.r#loop && p.loop_from_clip);
        assert_eq!(plan_frames(&p), vec![2, 3, 4, 5, 4, 3, 2]);
    }

    #[test]
    fn a_picture_is_the_frame_you_are_on() {
        let d = doc();
        let p = plan_export(&d, &ExportSettings { format: "png".into(), ..Default::default() }, 4);
        assert_eq!((p.range.start, p.count, p.name.as_str()), (4, 1, "My hero-frame-5"));
        assert_eq!((p.width, p.height), (100, 60));
    }

    #[test]
    fn too_big_and_too_short_are_said_plainly() {
        let d = doc();
        let big = plan_export(&d, &ExportSettings { format: "gif".into(), scale: 100.0, ..Default::default() }, 0);
        assert!(big.problem.unwrap().starts_with("That is bigger than 8192"));
        let video = plan_export(&d, &ExportSettings { format: "prores".into(), range: RangeKind::Frame, ..Default::default() }, 0);
        assert!(video.problem.unwrap().contains("A video needs at least two frames"));
        let mp4 = plan_export(&d, &ExportSettings { format: "mp4".into(), range: RangeKind::Frame, ..Default::default() }, 0);
        assert!(mp4.problem.unwrap().contains("A video needs at least two frames"));
        assert_eq!((mp4.width % 2, mp4.height % 2), (0, 0));
    }

    #[test]
    fn the_play_range_only_counts_when_it_is_not_everything() {
        let mut d = doc();
        d["inOut"] = json!({"start": 6, "end": 3});
        assert_eq!(in_out_range(&d), Some(FrameRange { start: 3, end: 6 }));
        d["inOut"] = json!({"start": 0, "end": 99});
        assert_eq!(in_out_range(&d), None);
    }
}
