//! Photoshop's "action descriptor" (`src/brushes/import/descriptor.ts`): a tree of named values that modern .abr files keep every
//! brush setting in. The layout is in Adobe's published Photoshop file format notes. Read defensively: depth, item counts and string
//! lengths are held to limits, and every read is bounds checked.

use super::bytes::Reader;
use super::types::{R, problem};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub enum DescValue {
    Num(f64),
    Str(String),
    Bool(bool),
    Obj(DescObject),
    List(Vec<DescValue>),
    Unit(f64),
    Enum(String),
    Null,
}

#[derive(Clone, Debug, Default)]
pub struct DescObject {
    /// The class it says it is, for example 'brushPreset'.
    pub kind: String,
    pub items: HashMap<String, DescValue>,
}

const MAX_DEPTH: usize = 24;
const MAX_ITEMS: usize = 100_000;

struct Budget(usize);
impl Budget {
    fn take(&mut self) -> R<()> {
        self.0 += 1;
        if self.0 > MAX_ITEMS {
            return problem("That brush file has far more settings in it than a brush has, so it is probably damaged.");
        }
        Ok(())
    }
}

/// A string kept as 16-bit characters: length first (in characters), then the characters.
fn unicode(r: &mut Reader) -> R<String> {
    let n = r.u32()? as usize;
    if n.saturating_mul(2) > r.left() {
        return problem("A name in that brush file runs past the end of the file.");
    }
    let units: Vec<u16> = (0..n).map(|_| r.u16()).collect::<R<_>>()?;
    let s = String::from_utf16_lossy(&units);
    Ok(s.chars().filter(|c| !(*c <= '\u{1f}' || *c == '\u{7f}')).collect::<String>().trim().to_string())
}

/// An identifier: a length, then that many bytes; a length of zero means four bytes.
fn key(r: &mut Reader) -> R<String> {
    let n = match r.u32()? {
        0 => 4,
        n => n as usize,
    };
    if n > 256 {
        return problem("That brush file has a damaged setting name in it.");
    }
    Ok(r.take(n)?.iter().map(|b| *b as char).collect())
}

fn value(r: &mut Reader, depth: usize, budget: &mut Budget) -> R<DescValue> {
    let t = r.tag()?;
    budget.take()?;
    match t.as_str() {
        "Objc" | "GlbO" => Ok(DescValue::Obj(object(r, depth + 1, budget)?)),
        "VlLs" => {
            if depth > MAX_DEPTH {
                return problem("That brush file nests its settings too deeply, so it is probably damaged.");
            }
            let n = r.u32()? as usize;
            if n > r.left() {
                return problem("A list in that brush file is longer than the file.");
            }
            let mut out = Vec::new();
            for _ in 0..n {
                out.push(value(r, depth + 1, budget)?);
            }
            Ok(DescValue::List(out))
        }
        "doub" => Ok(DescValue::Num(r.f64()?)),
        "UntF" => {
            r.tag()?;
            Ok(DescValue::Unit(r.f64()?))
        }
        "UnFl" => {
            r.tag()?;
            r.skip(4)?;
            Ok(DescValue::Unit(0.0))
        }
        "TEXT" => Ok(DescValue::Str(unicode(r)?)),
        "enum" => {
            key(r)?;
            Ok(DescValue::Enum(key(r)?))
        }
        "long" => Ok(DescValue::Num(r.i32()? as f64)),
        "comp" => {
            r.skip(8)?;
            Ok(DescValue::Num(0.0))
        }
        "bool" => Ok(DescValue::Bool(r.u8()? != 0)),
        "type" | "GlbC" => {
            unicode(r)?;
            key(r)?;
            Ok(DescValue::Null)
        }
        "alis" | "tdta" => {
            let n = r.u32()? as usize;
            r.skip(n)?;
            Ok(DescValue::Null)
        }
        // Reference lists, paths and object arrays: nothing a brush needs, and the length of one is not safe to guess.
        _ => problem(format!(
            "That brush file holds a kind of setting Frameling does not know (\"{}\"), so it can't be read safely.",
            t.chars().map(|c| if (' '..='~').contains(&c) { c } else { '?' }).collect::<String>()
        )),
    }
}

fn object(r: &mut Reader, depth: usize, budget: &mut Budget) -> R<DescObject> {
    if depth > MAX_DEPTH {
        return problem("That brush file nests its settings too deeply, so it is probably damaged.");
    }
    unicode(r)?;
    let kind = key(r)?;
    let n = r.u32()? as usize;
    if n > r.left() {
        return problem("A group of settings in that brush file is longer than the file.");
    }
    let mut items = HashMap::new();
    for _ in 0..n {
        let k = key(r)?;
        let v = value(r, depth, budget)?;
        items.insert(k, v);
    }
    Ok(DescObject { kind, items })
}

/// One descriptor, from where the reader stands.
pub fn read_descriptor(r: &mut Reader) -> R<DescObject> {
    object(r, 0, &mut Budget(0))
}

// ---------------------------------------------------------------- reading values back out

pub fn get_obj<'a>(o: Option<&'a DescObject>, k: &str) -> Option<&'a DescObject> {
    match o?.items.get(k)? {
        DescValue::Obj(x) => Some(x),
        _ => None,
    }
}
pub fn get_bool(o: Option<&DescObject>, k: &str) -> Option<bool> {
    match o?.items.get(k)? {
        DescValue::Bool(b) => Some(*b),
        _ => None,
    }
}
pub fn get_str<'a>(o: Option<&'a DescObject>, k: &str) -> Option<&'a str> {
    match o?.items.get(k)? {
        DescValue::Str(s) => Some(s),
        _ => None,
    }
}
/// A number from a plain number or a unit value (a percent, pixels, an angle).
pub fn get_num(o: Option<&DescObject>, k: &str) -> Option<f64> {
    match o?.items.get(k)? {
        DescValue::Num(v) | DescValue::Unit(v) if v.is_finite() => Some(*v),
        _ => None,
    }
}
pub fn get_enum<'a>(o: Option<&'a DescObject>, k: &str) -> Option<&'a str> {
    match o?.items.get(k)? {
        DescValue::Enum(s) => Some(s),
        _ => None,
    }
}
pub fn get_list<'a>(o: Option<&'a DescObject>, k: &str) -> Option<&'a Vec<DescValue>> {
    match o?.items.get(k)? {
        DescValue::List(l) => Some(l),
        _ => None,
    }
}
