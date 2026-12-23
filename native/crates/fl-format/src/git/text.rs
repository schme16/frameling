//! A drawing as text, for `git diff` (`frameling --git-text`): a line for each layer, frame and shape, and each picture as
//! its name, size and a fingerprint. It is a view to read changes in, not a file format: nothing reads it back.

use crate::load::fnv1a;
use serde_json::Value;
use std::io::Read;

/// One entry of the zip, or None when the file is not a zip or has no such entry.
pub fn entry(file: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).ok()?;
    let mut f = zip.by_name(name).ok()?;
    let mut out = Vec::with_capacity(f.size() as usize);
    f.read_to_end(&mut out).ok()?;
    Some(out)
}

fn pad(out: &mut String, n: usize) {
    out.extend(std::iter::repeat_n(' ', n));
}

fn compact(v: &Value) -> String {
    crate::json::to_string(v).unwrap_or_default()
}

/// `v` with a line for each of its parts, `depth` levels down; below that, and for a list of plain numbers or words, one line.
/// No commas at the ends of lines, so adding a thing to a list is one new line and nothing else.
fn lines(v: &Value, depth: usize, indent: usize, out: &mut String) {
    match v {
        Value::Object(o) if depth > 0 && !o.is_empty() => {
            out.push_str("{\n");
            for (k, x) in o {
                pad(out, indent + 1);
                out.push_str(k);
                out.push_str(": ");
                // A symbol is a small drawing of its own: its layers and frames get lines too.
                lines(x, if indent == 0 && k == "symbols" { depth + 1 } else { depth - 1 }, indent + 1, out);
                out.push('\n');
            }
            pad(out, indent);
            out.push('}');
        }
        Value::Array(a) if depth > 0 && a.first().is_some_and(|x| x.is_object() || x.is_array()) => {
            out.push_str("[\n");
            for x in a {
                pad(out, indent + 1);
                lines(x, depth - 1, indent + 1, out);
                out.push('\n');
            }
            pad(out, indent);
            out.push(']');
        }
        _ => out.push_str(&compact(v)),
    }
}

/// The width and height a PNG says it has.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let at = |i: usize| bytes.get(i..i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    (bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.get(12..16) == Some(b"IHDR")).then(|| at(16).zip(at(20))).flatten()
}

/// The drawing in `file` as text. A file that is not a drawing gets a line saying so, so `git diff` still has something to show.
pub fn text_view(file: &[u8]) -> String {
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(file)) else {
        return format!("Not a Frameling drawing ({} bytes, {}).\n", file.len(), fnv1a(file));
    };
    let mut names: Vec<String> = zip.file_names().filter_map(|n| n.ok().map(|n| n.into_owned())).collect();
    names.sort();
    let mut read = |name: &str| -> Option<Vec<u8>> {
        let mut f = zip.by_name(name).ok()?;
        let mut out = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut out).ok()?;
        Some(out)
    };
    let mut out = String::new();
    let manifest: Option<Value> = read("manifest.json").and_then(|b| serde_json::from_slice(&b).ok());
    let word = |k: &str| manifest.as_ref().and_then(|m| m.get(k)).map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).unwrap_or_else(|| "?".into());
    // Not the time it was saved: that is not a change to the drawing.
    out.push_str(&format!("Frameling drawing: {} (file version {}, saved by Frameling {})\n\n", word("name"), word("version"), word("app")));
    match read("doc.json").map(|b| serde_json::from_slice::<Value>(&b)) {
        Some(Ok(doc)) => {
            lines(&doc, 4, 0, &mut out);
            out.push('\n');
        }
        Some(Err(_)) => out.push_str("The drawing inside could not be read.\n"),
        None => out.push_str("There is no drawing inside.\n"),
    }
    let mut first = true;
    for name in names {
        // The undo steps and the little picture change with every save and say nothing a diff needs.
        if name == "manifest.json" || name == "doc.json" || name == "preview.png" || name.starts_with("history/") || name.ends_with('/') {
            continue;
        }
        let Some(bytes) = read(&name) else { continue };
        if std::mem::take(&mut first) {
            out.push('\n');
        }
        match png_size(&bytes) {
            Some((w, h)) => out.push_str(&format!("{name}: {w} x {h}, {} bytes, {}\n", bytes.len(), fnv1a(&bytes))),
            None => out.push_str(&format!("{name}: {} bytes, {}\n", bytes.len(), fnv1a(&bytes))),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_thing_added_to_a_list_is_one_new_line() {
        let view = |shapes: Value| {
            let mut s = String::new();
            lines(&json!({"name": "n", "layers": [{"id": "l", "cels": [{"id": "c", "start": 0}]}], "drawings": {"d": {"id": "d", "shapes": shapes, "cells": [1, 2, 3]}}}), 4, 0, &mut s);
            s
        };
        let (one, two) = (view(json!([{"id": "a", "points": [1, 2]}])), view(json!([{"id": "a", "points": [1, 2]}, {"id": "b", "points": [3, 4]}])));
        let new: Vec<&str> = two.lines().filter(|l| !one.lines().any(|x| x == *l)).collect();
        assert_eq!(new, [r#"    {"id":"b","points":[3,4]}"#]);
        assert_eq!(one.lines().filter(|l| !two.lines().any(|x| x == *l)).count(), 0);
        // A frame has a line, and a list of numbers stays on one.
        assert!(one.contains("\n    {\"id\":\"c\",\"start\":0}\n"), "{one}");
        assert!(one.contains("cells: [1,2,3]"), "{one}");
    }

    #[test]
    fn not_a_drawing_still_says_something() {
        assert!(text_view(b"hello").starts_with("Not a Frameling drawing (5 bytes"));
        assert_eq!(png_size(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x10\0\0\0\x08"), Some((16, 8)));
    }
}
