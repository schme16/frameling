//! Reading a brush file from another program (`src/brushes/import/`): GIMP (.gbr, .gih, .vbr), Photoshop (.abr), Krita (.kpp,
//! .bundle) and Procreate (.brush, .brushset). `read_brush_file` looks at the name and the first bytes, picks the reader and hands
//! back brushes that have already been through `cleanDab`, as the same JSON today's TypeScript writes. It never panics and never
//! throws: anything wrong comes back as a plain message. See docs/brush-import.md for what is read and what does not come across.

pub mod abr;
pub mod bplist;
pub mod bytes;
pub mod descriptor;
pub mod gimp;
pub mod inflate;
pub mod krita;
pub mod procreate;
pub mod stand_in;
pub mod tip;
pub mod tip_grid;
pub mod types;
pub mod xml;
pub mod zip;

pub use types::{BrushProblem, Format, ImportResult, ImportedBrush, MAX_BRUSHES_PER_FILE, MAX_FILE_BYTES, plural, plural_s};

use fl_dab::stamp::PixelStamp;
use serde_json::{Value, json};

/// The file endings the Add brushes picker offers, besides Frameling's own .json.
pub const IMPORT_EXTS: [&str; 8] = [".gbr", ".gih", ".vbr", ".abr", ".kpp", ".bundle", ".brush", ".brushset"];

/// One pen control as a brush file's reader builds it, before the brush is cleaned.
#[derive(Clone, Debug)]
pub struct Route {
    pub from: &'static str,
    pub to: &'static str,
    pub amount: f64,
    pub invert: bool,
    pub curve: Option<Vec<[f64; 2]>>,
    /// The power the route's push is raised to (1 is off).
    pub power: f64,
}

impl Route {
    pub fn json(&self) -> Value {
        let mut v = json!({ "from": self.from, "to": self.to, "amount": self.amount, "invert": self.invert });
        if self.power != 1.0 {
            v["power"] = json!(self.power);
        }
        if let Some(c) = &self.curve {
            v["curve"] = Value::Array(c.iter().map(|p| json!([p[0], p[1]])).collect());
        }
        v
    }
}

/// A raw brush read and written the way a saved brush is (`cleanDab`).
pub fn clean(mut raw: Value) -> Value {
    // Frameling's own sliders stop at 300 pixels, and so does every reader but Procreate's, which can ask for more (`clean_wide`).
    if let Some(o) = raw.as_object_mut()
        && let Some(sz) = o.get("size").and_then(Value::as_f64)
        && sz > fl_dab::spec::SIZE_SLIDER_MAX
    {
        o.insert("size".into(), json!(fl_dab::spec::SIZE_SLIDER_MAX));
    }
    fl_dab::value::clean_value(&raw)
}

/// `clean`, with a size up to the most the format holds: for a tip drawn as big as the page (a halftone pattern).
pub fn clean_wide(raw: Value) -> Value {
    fl_dab::value::clean_value(&raw)
}

/// A brush picture as the plain list a raw brush carries (the cleaned brush packs a soft tip's cells itself).
pub fn stamp_json(s: &PixelStamp) -> Value {
    let mut o = json!({ "w": s.w, "h": s.h, "colours": s.colours, "cells": s.cells, "keep": s.keep });
    if s.soft {
        o["soft"] = json!(true);
    }
    o
}

/// The sentence every reader says when a tip picture was shrunk to fit.
pub fn shrunk_tip_note(w: usize, h: usize, sw: usize, sh: usize) -> String {
    format!("Its tip picture was shrunk from {w} by {h} to {sw} by {sh} pixels, the most a picture tip holds, so fine detail is lost.")
}

/// `parseFloat`: the number at the start of the text, NaN when there is none.
pub fn js_parse_float(s: &str) -> f64 {
    let t = s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    if t[i..].starts_with("Infinity") {
        return if b.first() == Some(&b'-') { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let int = digits(i);
    let mut j = i + int;
    let mut frac = 0;
    if j < b.len() && b[j] == b'.' {
        frac = digits(j + 1);
        if int > 0 || frac > 0 {
            j += 1 + frac;
        }
    }
    if int == 0 && frac == 0 {
        return f64::NAN;
    }
    if j < b.len() && (b[j] == b'e' || b[j] == b'E') {
        let mut k = j + 1;
        if k < b.len() && (b[k] == b'+' || b[k] == b'-') {
            k += 1;
        }
        let e = digits(k);
        if e > 0 {
            j = k + e;
        }
    }
    t[..j].parse::<f64>().unwrap_or(f64::NAN)
}

fn ext_of(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if name[i + 1..].chars().all(|c| c.is_ascii_alphanumeric()) && i + 1 < name.len() => name[i..].to_lowercase(),
        _ => String::new(),
    }
}

fn strip_ext(name: &str) -> String {
    let stem = match name.rfind('.') {
        Some(i) if i + 1 < name.len() && name[i + 1..].chars().all(|c| c.is_ascii_alphanumeric()) => &name[..i],
        _ => name,
    };
    let mut s = String::new();
    let mut prev_us = false;
    for c in stem.chars() {
        if c == '_' {
            if !prev_us {
                s.push(' ');
            }
            prev_us = true;
        } else {
            s.push(c);
            prev_us = false;
        }
    }
    s.trim().to_string()
}

fn has(hay: &[u8], needle: &str) -> bool {
    let n = needle.as_bytes();
    hay.windows(n.len()).any(|w| w == n)
}

/// The app a file belongs to when it is one we know of but cannot read, else None.
pub fn known_but_unread(bytes: &[u8], file_name: &str) -> Option<&'static str> {
    match ext_of(file_name).as_str() {
        ".sut" => return Some("Clip Studio Paint"),
        ".afbrushes" => return Some("Affinity"),
        _ => {}
    }
    // A Clip Studio file carries a SQLite database.
    if has(&bytes[..bytes.len().min(4096)], "SQLite format 3") { Some("Clip Studio Paint") } else { None }
}

/// A zip is a Procreate brush when `Brush.archive` is named in it: the first entry (the start of the file) or in the list of contents at the end.
fn looks_procreate(bytes: &[u8]) -> bool {
    if !bytes.starts_with(b"PK") {
        return false;
    }
    has(&bytes[..bytes.len().min(4096)], "Brush.archive") || has(&bytes[bytes.len().saturating_sub(16384)..], "Brush.archive")
}

/// Which brush format this looks like, from its ending and then its first bytes. None when it is none we know.
pub fn sniff(bytes: &[u8], file_name: &str) -> Option<Format> {
    let ext = ext_of(file_name);
    let head = |n: usize| &bytes[..bytes.len().min(n)];
    let be32 = |at: usize| -> i64 { if bytes.len() >= at + 4 { u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as i64 } else { -1 } };
    if head(8) == b"GIMP-VBR" || ext == ".vbr" {
        return Some(Format::Vbr);
    }
    match ext.as_str() {
        ".gih" => return Some(Format::Gih),
        ".abr" => return Some(Format::Abr),
        ".kpp" => return Some(Format::Kpp),
        ".bundle" => return Some(Format::Bundle),
        ".brush" | ".brushset" => return Some(Format::Procreate),
        _ => {}
    }
    // A .gbr has its version in the second word and (version 2) GIMP at byte 20.
    let gbr = matches!(be32(4), 1..=3) && be32(0) >= 20 && be32(0) < 4096 && (be32(4) == 1 || head(24).ends_with(b"GIMP"));
    if ext == ".gbr" || gbr {
        return Some(Format::Gbr);
    }
    // A Krita preset is a PNG; a Krita bundle is a zip whose first entry is its mimetype file.
    if head(8) == b"\x89PNG\r\n\x1a\n" && ext != ".png" {
        return Some(Format::Kpp);
    }
    if looks_procreate(bytes) {
        return Some(Format::Procreate);
    }
    if head(2) == b"PK" && ext != ".zip" && known_but_unread(bytes, file_name).is_none() {
        return Some(Format::Bundle);
    }
    // A modern Photoshop set has its version, then 8BIM sections.
    if bytes.len() >= 2 && [6u16, 7, 9, 10].contains(&u16::from_be_bytes([bytes[0], bytes[1]])) && bytes.len() >= 8 && &bytes[4..8] == b"8BIM" {
        return Some(Format::Abr);
    }
    None
}

const READS: &str = "It reads GIMP (.gbr, .gih, .vbr), Photoshop (.abr), Krita (.kpp, .bundle) and Procreate (.brush, .brushset) brushes.";

/// Reads a brush file. `file_name` helps pick the reader and names a brush that carries no name of its own.
pub fn read_brush_file(bytes: &[u8], file_name: &str) -> ImportResult {
    let err = |format: Option<Format>, error: String| ImportResult::Err { format, error };
    if bytes.len() > MAX_FILE_BYTES {
        return err(None, "That file is too big to be a brush file.".into());
    }
    if bytes.len() < 8 {
        return err(None, "That file is too small to be a brush file.".into());
    }
    if let Some(app) = known_but_unread(bytes, file_name) {
        return err(None, format!("That is a {app} brush file, and Frameling cannot read those yet. {READS}"));
    }
    let Some(format) = sniff(bytes, file_name) else {
        return err(None, format!("Frameling could not tell what kind of brush file \"{}\" is. {READS}", file_name.chars().take(60).collect::<String>()));
    };
    let stripped = strip_ext(file_name);
    let base = if stripped.is_empty() { format.what().to_string() } else { stripped };
    let ext = ext_of(file_name);
    let run = std::panic::catch_unwind(|| -> Result<ImportResult, BrushProblem> {
        match format {
            Format::Gbr => gimp::read_gbr_file(bytes, &base),
            Format::Gih => gimp::read_gih_file(bytes, &base),
            Format::Abr => abr::read_abr_file(bytes, &base),
            Format::Kpp => krita::read_kpp_file(bytes, &base),
            Format::Bundle => krita::read_bundle_file(bytes, &base),
            Format::Procreate => {
                if ext == ".brushset" {
                    procreate::read_brushset_file(bytes, &base)
                } else {
                    procreate::read_procreate_file(bytes, &base)
                }
            }
            Format::Vbr => gimp::read_vbr_file(bytes, &base),
        }
    });
    match run {
        Ok(Ok(ImportResult::Ok { format, set_name, mut brushes, mut notes })) => {
            if brushes.len() > MAX_BRUSHES_PER_FILE {
                brushes.truncate(MAX_BRUSHES_PER_FILE);
                notes.push(format!("Only the first {MAX_BRUSHES_PER_FILE} brushes were kept."));
            }
            ImportResult::Ok { format, set_name, brushes, notes }
        }
        Ok(Ok(other)) => other,
        Ok(Err(e)) => err(Some(format), e.0),
        Err(_) => err(Some(format), format!("Frameling could not read that {}. It may be damaged.", format.what())),
    }
}
