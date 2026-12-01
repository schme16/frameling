//! GIMP brushes (`src/brushes/import/gimp.ts`): .gbr (a picture), .gih (a pipe of pictures) and .vbr (a brush made from numbers).
//! Read from the descriptions GIMP publishes in its source tree (devel-docs/gbr.txt, gih.txt and vbr.txt) and checked against the
//! brushes that come with GIMP, never from GIMP's loader code (that is GPL, and Frameling is MIT).

use super::bytes::{Reader, text_of};
use super::tip::tip_from_default;
use super::types::{Format, ImportResult, ImportedBrush, R, plural_s, problem};
use super::{clean, js_parse_float, stamp_json};
use fl_dab::js_round;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// No side of a picture is longer than this, however big the file says it is.
const MAX_SIDE: u32 = 16384;
const MAX_NAME_BYTES: u32 = 1024;
const MAX_HEADER: u32 = 4096;

pub struct Gbr {
    pub name: String,
    pub w: usize,
    pub h: usize,
    /// 1 grey shape, 2 grey with see-through, 3 colour, 4 colour with see-through.
    pub bytes: usize,
    /// Percent of the width.
    pub spacing: f64,
    pub data: Vec<u8>,
}

/// One .gbr from `pos`. Returns it, and where the next thing starts (a .gih keeps several end to end). `keep_data` false skips the pixels.
pub fn read_gbr(r: &mut Reader, keep_data: bool) -> R<Gbr> {
    let header_size = r.u32()?;
    let version = r.u32()?;
    if version == 3 {
        return problem("That is a CinePaint (FilmGimp) brush with 16-bit float pixels. Frameling reads the ordinary GIMP .gbr only.");
    }
    if version != 1 && version != 2 {
        return problem(format!("That does not look like a GIMP brush (it says it is version {version})."));
    }
    let fixed: u32 = if version == 1 { 20 } else { 28 };
    if header_size < fixed || header_size > fixed + MAX_NAME_BYTES || header_size > MAX_HEADER {
        return problem("That GIMP brush has a damaged header.");
    }
    let w = r.u32()?;
    let h = r.u32()?;
    let bytes = r.u32()?;
    if !(w >= 1 && h >= 1) || w > MAX_SIDE || h > MAX_SIDE {
        return problem(format!("That GIMP brush says it is {w} by {h} pixels, which can't be right."));
    }
    if !(1..=4).contains(&bytes) {
        return problem("That GIMP brush stores its pixels in a way Frameling does not read (it reads grey and colour ones).");
    }
    let mut spacing = 20.0;
    if version == 2 {
        if r.tag()? != "GIMP" {
            return problem("That GIMP brush is missing its GIMP marker, so it is probably damaged.");
        }
        spacing = r.u32()? as f64;
    }
    let name = text_of(r.take((header_size - fixed) as usize)?);
    let size = w as usize * h as usize * bytes as usize;
    if size > r.left() {
        return problem("That GIMP brush ends before its picture does, so it is probably damaged or only partly downloaded.");
    }
    let data = if keep_data {
        r.take(size)?.to_vec()
    } else {
        r.skip(size)?;
        Vec::new()
    };
    Ok(Gbr { name, w: w as usize, h: h as usize, bytes: bytes as usize, spacing, data })
}

pub fn reader_of(g: &Gbr) -> impl FnMut(usize, usize, &mut [f64; 4]) + '_ {
    let (w, bytes, data) = (g.w, g.bytes, &g.data);
    move |x, y, out| {
        let i = (y * w + x) * bytes;
        let d = |k: usize| data[i + k] as f64;
        if bytes == 1 {
            out[0] = 0.0;
            out[1] = 0.0;
            out[2] = 0.0;
            out[3] = d(0);
        } else if bytes == 2 {
            out[0] = d(0);
            out[1] = d(0);
            out[2] = d(0);
            out[3] = d(1);
        } else {
            out[0] = d(0);
            out[1] = d(1);
            out[2] = d(2);
            out[3] = if bytes == 4 { d(3) } else { 255.0 };
        }
    }
}

fn fix_name(name: &str, fallback: &str) -> String {
    if name.is_empty() { fallback.to_string() } else { name.to_string() }
}

/// The shrunk-picture sentence every tip reader says.
pub fn shrunk_note(w: usize, h: usize, sw: usize, sh: usize) -> String {
    format!("The picture was shrunk from {w} by {h} to {sw} by {sh} pixels, the most a picture tip holds, so fine detail is lost.")
}

/// A picture brush from one GIMP picture, with notes on what the conversion did.
fn brush_from_gbr(g: &Gbr, fallback_name: &str) -> R<ImportedBrush> {
    let colour = g.bytes >= 3;
    let mut read = reader_of(g);
    let tip = tip_from_default(g.w, g.h, &mut read, colour)?;
    let mut changed = Vec::new();
    if tip.shrunk {
        changed.push(shrunk_note(g.w, g.h, tip.stamp.w, tip.stamp.h));
    }
    if tip.reduced {
        changed.push(format!("Its colours were cut down to {}.", plural_s(tip.stamp.colours.len(), "colour")));
    }
    // GIMP brushes are smooth; the person's pixel layer rules still apply when they draw.
    let dab = clean(json!({ "tip": "picture", "picture": stamp_json(&tip.stamp), "size": tip.size, "spacing": g.spacing / 100.0, "aliased": false }));
    Ok(ImportedBrush { name: fix_name(&g.name, fallback_name), dab, dropped: vec![], changed })
}

pub fn read_gbr_file(bytes: &[u8], file_name: &str) -> R<ImportResult> {
    let mut r = Reader::new(bytes, 0, "GIMP brush");
    let g = read_gbr(&mut r, true)?;
    let brush = brush_from_gbr(&g, file_name)?;
    Ok(ImportResult::Ok { format: Format::Gbr, set_name: brush.name.clone(), brushes: vec![brush], notes: vec![] })
}

/// The settings line of a pipe, as words: "ncells:6 step:20 dim:1 cols:3 rows:2 rank0:6 selection:incremental".
fn pipe_params(line: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for part in line.split_whitespace() {
        if let Some(i) = part.find(':')
            && i > 0
        {
            m.insert(part[..i].to_string(), part[i + 1..].to_string());
        }
    }
    m
}

const SELECTIONS: [(&str, &str); 8] = [
    ("incremental", "one after another"),
    ("angular", "by the direction you draw"),
    ("random", "at random"),
    ("velocity", "by how fast you draw"),
    ("pressure", "by how hard you press"),
    ("xtilt", "by how far the pen leans sideways"),
    ("ytilt", "by how far the pen leans up and down"),
    ("fixed", "by a fixed pick"),
];

pub struct Pipe {
    pub name: String,
    pub count: usize,
    pub found: usize,
    pub params: HashMap<String, String>,
    pub first: Gbr,
}

/// `parseInt(text, 10)` as far as a pipe needs it: a whole number at the start, or none.
fn parse_int(s: &str) -> Option<i64> {
    let t = s.trim_start();
    let (neg, rest) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    let v: i64 = digits.parse().ok()?;
    Some(if neg { -v } else { v })
}

/// A pipe checked end to end: its name, how many pictures it says, its settings and the first picture (the rest are only checked, never kept).
pub fn read_gih_pipe(bytes: &[u8], lenient: bool) -> R<Pipe> {
    // Two lines of text, then the pictures end to end.
    let line_end = |from: usize| -> R<usize> {
        let stop = bytes.len().min(from + 2048);
        for (i, b) in bytes.iter().enumerate().take(stop).skip(from) {
            if *b == 10 {
                return Ok(i);
            }
        }
        problem("That GIMP brush pipe has a damaged header: its first lines of text never end.")
    };
    let e1 = line_end(0)?;
    let e2 = line_end(e1 + 1)?;
    let name = text_of(&bytes[..e1]);
    let second = text_of(&bytes[e1 + 1..e2]);
    let count = match parse_int(&second) {
        Some(c) if (1..=4096).contains(&c) => c as usize,
        _ => return problem("That GIMP brush pipe does not say how many pictures it holds, so it is probably damaged."),
    };
    let after: String = second.chars().skip(count.to_string().chars().count()).collect();
    let params = pipe_params(&after);
    let mut r = Reader::new(bytes, e2 + 1, "GIMP brush pipe");
    // The first picture is the brush. The rest are read only far enough to check the file is whole and to count them.
    let first = read_gbr(&mut r, true)?;
    let mut found = 1;
    while found < count {
        if let Err(e) = read_gbr(&mut r, false) {
            // Some pipes (Krita's fairy dust one) say more pictures than they hold. Only a caller that has the first whole may carry on.
            if !lenient {
                return Err(e);
            }
            break;
        }
        found += 1;
    }
    Ok(Pipe { name, count, found, params, first })
}

/// The words for how a pipe picks its picture, e.g. "one after another".
pub fn pipe_picks(params: &HashMap<String, String>) -> Option<&'static str> {
    let k = params.get("selection").map(String::as_str).unwrap_or("");
    SELECTIONS.iter().find(|(n, _)| *n == k).map(|(_, w)| *w)
}

pub fn read_gih_file(bytes: &[u8], file_name: &str) -> R<ImportResult> {
    let pipe = read_gih_pipe(bytes, false)?;
    let mut brush = brush_from_gbr(&pipe.first, if pipe.name.is_empty() { file_name } else { &pipe.name })?;
    brush.name = fix_name(&pipe.name, &brush.name);
    let how = pipe_picks(&pipe.params);
    brush.dropped.push(format!(
        "This is a pipe of {}, and GIMP {} as you paint. Frameling's brush has one tip, so only the first picture came across.",
        plural_s(pipe.count, "picture"),
        match how {
            Some(h) => format!("picks one {h}"),
            None => "switches between them".to_string(),
        }
    ));
    // The pictures vary in size within a pipe; keep the first one's size.
    Ok(ImportResult::Ok { format: Format::Gih, set_name: brush.name.clone(), brushes: vec![brush], notes: vec![] })
}

// ---------------------------------------------------------------- .vbr

fn num(s: Option<&&str>, fallback: f64) -> f64 {
    match s.map(|t| js_parse_float(t)) {
        Some(v) if v.is_finite() => v,
        _ => fallback,
    }
}

fn clean_line(s: &str) -> String {
    s.chars().filter(|c| !(*c <= '\u{1f}' || *c == '\u{7f}')).collect::<String>().trim().to_string()
}

pub fn read_vbr_file(bytes: &[u8], file_name: &str) -> R<ImportResult> {
    if bytes.len() > 4096 {
        return problem("That is too big to be a GIMP generated brush.");
    }
    let text = String::from_utf8_lossy(bytes).to_string();
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    if lines.first().map(|l| l.trim()) != Some("GIMP-VBR") {
        return problem("That does not look like a GIMP generated brush (it should start with GIMP-VBR).");
    }
    let version = lines.get(1).map(|l| l.trim());
    if version != Some("1.0") && version != Some("1.5") {
        return problem(format!("That GIMP generated brush says it is version {}, which Frameling does not read.", version.unwrap_or("?")));
    }
    let name = clean_line(lines.get(2).copied().unwrap_or(""));
    let shaped = version == Some("1.5");
    let shape = if shaped { lines.get(3).map(|l| l.trim()).unwrap_or("") } else { "circle" };
    let base = if shaped { 4 } else { 3 };
    let spacing = num(lines.get(base), 20.0);
    let radius = num(lines.get(base + 1), 5.0);
    let spikes = if shaped { js_round(num(lines.get(base + 2), 2.0)) } else { 2.0 };
    let rest = if shaped { base + 3 } else { base + 2 };
    let hardness = num(lines.get(rest), 1.0);
    let aspect = 1f64.max(num(lines.get(rest + 1), 1.0));
    let angle = num(lines.get(rest + 2), 0.0);
    let mut dropped: Vec<String> = Vec::new();
    let mut changed: Vec<String> = Vec::new();
    let tip = if shape == "circle" { "round" } else { "square" };
    let mut turn = 0.0;
    let n = |v: f64| format!("{}", v as i64);
    if shape == "diamond" {
        if aspect > 1.0 {
            // Frameling flattens a tip before it turns it, so a flattened diamond (a rhombus) can only be a rectangle with the same box.
            changed.push("Its diamond is flattened, and Frameling has no flattened diamond: it came as a flat rectangle at the same angle.".into());
        } else {
            // A diamond is a square stood on its corner.
            turn = 45.0;
        }
        if spikes != 2.0 {
            dropped.push(format!("Its {} points. GIMP draws it as a {}-pointed star; Frameling has round and square tips, so the points are gone.", n(spikes), n(spikes)));
        }
    } else if shape != "circle" && shape != "square" {
        dropped.push(format!("Its \"{}\" shape. It came as a square.", shape.chars().take(20).collect::<String>()));
    } else if spikes != 2.0 {
        dropped.push(format!("Its {} spikes. It came as a plain {}.", n(spikes), if tip == "round" { "circle" } else { "square" }));
    }
    if radius * 2.0 > 300.0 {
        changed.push("It was wider than a pixel brush can be, so it came at the widest, 300 pixels.".into());
    }
    // GIMP turns a tip counter-clockwise, Frameling clockwise.
    let mut raw = Map::new();
    for (k, v) in [("tip", json!(tip)), ("size", json!(radius * 2.0)), ("hardness", json!(hardness)), ("roundness", json!(1.0 / aspect)), ("angle", json!(-(angle + turn))), ("spacing", json!(spacing / 100.0)), ("aliased", json!(false))] {
        raw.insert(k.into(), v);
    }
    let dab = clean(Value::Object(raw));
    let brush = ImportedBrush { name: fix_name(&name, file_name), dab, dropped, changed };
    Ok(ImportResult::Ok { format: Format::Vbr, set_name: brush.name.clone(), brushes: vec![brush], notes: vec![] })
}
