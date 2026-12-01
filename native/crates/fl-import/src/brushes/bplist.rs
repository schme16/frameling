//! Apple property lists, for Procreate brushes (`src/brushes/import/bplist.ts`): the binary kind (`bplist00`) that Procreate keeps a
//! brush's settings in, the "keyed archive" layer on top of it (`NSKeyedArchiver`, where values point at each other by number), and
//! the plain XML kind a brush set's list may be in. The file is not trusted: every size, count, index and depth is checked before
//! it is used, and anything wrong ends in a `BrushProblem`, never a crash or a huge allocation.

use super::types::{R, problem};
use super::xml::{XNode, parse_xml};
use std::collections::HashSet;

#[derive(Clone, Debug)]
pub enum PlistValue {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Data(Vec<u8>),
    /// Seconds since 1 January 2001.
    Date(f64),
    /// A reference to another object in a keyed archive. Number 0 means "nothing".
    Uid(usize),
    Array(Vec<PlistValue>),
    Dict(Dict),
}

/// A dictionary that keeps the order its keys came in.
#[derive(Clone, Debug, Default)]
pub struct Dict {
    pub entries: Vec<(String, PlistValue)>,
}

impl Dict {
    pub fn get(&self, k: &str) -> Option<&PlistValue> {
        self.entries.iter().find(|(n, _)| n == k).map(|(_, v)| v)
    }
    pub fn set(&mut self, k: String, v: PlistValue) {
        match self.entries.iter_mut().find(|(n, _)| *n == k) {
            Some(e) => e.1 = v,
            None => self.entries.push((k, v)),
        }
    }
    pub fn has(&self, k: &str) -> bool {
        self.get(k).is_some()
    }
}

/// Ceilings. The biggest real brush has about 300 objects; these leave a great deal of room and still stop a hostile file.
pub struct Limits;
impl Limits {
    pub const OBJECTS: usize = 50_000;
    pub const DEPTH: usize = 32;
    pub const STRING: usize = 4096;
    pub const DATA: usize = 1 << 20;
    pub const ITEMS: usize = 10_000;
    pub const VISITS: usize = 200_000;
}

fn bad<T>() -> R<T> {
    problem("That Procreate brush's settings are damaged, so it can't be read.")
}
fn too_big<T>() -> R<T> {
    problem("That Procreate brush's settings are far bigger than a real brush's, so Frameling stopped: it is damaged or made to cause trouble.")
}

const MAX_SAFE: f64 = 9007199254740991.0;

/// A big-endian unsigned number of 1 to 8 bytes, as a plain number (anything past 2^53 is held there, never trusted).
fn be_uint(b: &[u8], at: usize, size: usize) -> f64 {
    let mut v = 0f64;
    for i in 0..size {
        v = v * 256.0 + b[at + i] as f64;
    }
    v.min(MAX_SAFE)
}

/// True when the bytes begin like a binary property list.
pub fn is_bplist(b: &[u8]) -> bool {
    b.len() >= 40 && &b[..8] == b"bplist00"
}

struct Parser<'a> {
    bytes: &'a [u8],
    t: usize,
    ref_size: usize,
    count: usize,
    offsets: Vec<usize>,
    visits: usize,
    active: HashSet<usize>,
}

impl Parser<'_> {
    /// The length that goes with a marker: in its low four bits, or (when they are 15) in an integer object just after.
    fn length_at(&self, at: usize, low: u8) -> R<(usize, usize)> {
        if low != 15 {
            return Ok((low as usize, at + 1));
        }
        if at + 1 >= self.t {
            return bad();
        }
        let m = self.bytes[at + 1];
        if m >> 4 != 1 {
            return bad();
        }
        let size = 1usize << (m & 15);
        if size > 8 || at + 2 + size > self.t {
            return bad();
        }
        Ok((be_uint(self.bytes, at + 2, size) as usize, at + 2 + size))
    }

    fn ref_at(&self, p: usize) -> R<usize> {
        if p + self.ref_size > self.t {
            return bad();
        }
        let r = be_uint(self.bytes, p, self.ref_size);
        if r >= self.count as f64 {
            return bad();
        }
        Ok(r as usize)
    }

    fn read(&mut self, index: usize, depth: usize) -> R<PlistValue> {
        if depth > Limits::DEPTH {
            return too_big();
        }
        self.visits += 1;
        if self.visits > Limits::VISITS {
            return too_big();
        }
        let (bytes, t) = (self.bytes, self.t);
        let at = self.offsets[index];
        let marker = bytes[at];
        let (hi, lo) = (marker >> 4, marker & 15);
        match hi {
            0 => match lo {
                0 | 15 => Ok(PlistValue::Null),
                8 => Ok(PlistValue::Bool(false)),
                9 => Ok(PlistValue::Bool(true)),
                _ => bad(),
            },
            1 => {
                let size = 1usize << lo;
                if size > 16 || at + 1 + size > t {
                    return bad();
                }
                // Up to 8 bytes are a number; a 16 byte one is read from its low 8 bytes (nothing real is that big).
                Ok(PlistValue::Num(if size == 16 {
                    be_uint(bytes, at + 9, 8)
                } else if size == 8 {
                    i64::from_be_bytes(bytes[at + 1..at + 9].try_into().unwrap()) as f64
                } else {
                    be_uint(bytes, at + 1, size)
                }))
            }
            2 => match lo {
                2 if at + 5 <= t => Ok(PlistValue::Num(f32::from_be_bytes(bytes[at + 1..at + 5].try_into().unwrap()) as f64)),
                3 if at + 9 <= t => Ok(PlistValue::Num(f64::from_be_bytes(bytes[at + 1..at + 9].try_into().unwrap()))),
                _ => bad(),
            },
            3 => {
                if lo == 3 && at + 9 <= t {
                    Ok(PlistValue::Date(f64::from_be_bytes(bytes[at + 1..at + 9].try_into().unwrap())))
                } else {
                    bad()
                }
            }
            4 => {
                let (len, next) = self.length_at(at, lo)?;
                if len > Limits::DATA {
                    return too_big();
                }
                if next + len > t {
                    return bad();
                }
                Ok(PlistValue::Data(bytes[next..next + len].to_vec()))
            }
            5 => {
                let (len, next) = self.length_at(at, lo)?;
                if len > Limits::STRING {
                    return too_big();
                }
                if next + len > t {
                    return bad();
                }
                Ok(PlistValue::Str(bytes[next..next + len].iter().map(|c| *c as char).collect()))
            }
            6 => {
                let (len, next) = self.length_at(at, lo)?;
                if len > Limits::STRING {
                    return too_big();
                }
                if next + len * 2 > t {
                    return bad();
                }
                let units: Vec<u16> = (0..len).map(|i| u16::from_be_bytes([bytes[next + i * 2], bytes[next + i * 2 + 1]])).collect();
                Ok(PlistValue::Str(String::from_utf16_lossy(&units)))
            }
            7 => {
                let (len, next) = self.length_at(at, lo)?;
                if len > Limits::STRING * 4 {
                    return too_big();
                }
                if next + len > t {
                    return bad();
                }
                Ok(PlistValue::Str(String::from_utf8_lossy(&bytes[next..next + len]).to_string()))
            }
            8 => {
                let size = lo as usize + 1;
                if size > 8 || at + 1 + size > t {
                    return bad();
                }
                Ok(PlistValue::Uid(be_uint(bytes, at + 1, size) as usize))
            }
            10 | 12 => {
                let (len, next) = self.length_at(at, lo)?;
                if len > Limits::ITEMS {
                    return too_big();
                }
                if next + len * self.ref_size > t {
                    return bad();
                }
                if self.active.contains(&index) {
                    return bad();
                }
                self.active.insert(index);
                let mut out = Vec::new();
                for i in 0..len {
                    let r = self.ref_at(next + i * self.ref_size)?;
                    out.push(self.read(r, depth + 1)?);
                }
                self.active.remove(&index);
                Ok(PlistValue::Array(out))
            }
            13 => {
                let (len, next) = self.length_at(at, lo)?;
                if len > Limits::ITEMS {
                    return too_big();
                }
                if next + len * self.ref_size * 2 > t {
                    return bad();
                }
                if self.active.contains(&index) {
                    return bad();
                }
                self.active.insert(index);
                let mut out = Dict::default();
                for i in 0..len {
                    let kr = self.ref_at(next + i * self.ref_size)?;
                    let PlistValue::Str(k) = self.read(kr, depth + 1)? else { return bad() };
                    let vr = self.ref_at(next + (len + i) * self.ref_size)?;
                    out.set(k, self.read(vr, depth + 1)?);
                }
                self.active.remove(&index);
                Ok(PlistValue::Dict(out))
            }
            _ => bad(),
        }
    }
}

/// Reads a binary property list into plain values.
pub fn parse_bplist(bytes: &[u8]) -> R<PlistValue> {
    if !is_bplist(bytes) {
        return bad();
    }
    let n = bytes.len();
    // The trailer: 5 spare bytes, sort version, offset size, reference size, object count, top object, offset table position.
    let t = n - 32;
    let off_size = bytes[t + 6] as usize;
    let ref_size = bytes[t + 7] as usize;
    let count = be_uint(bytes, t + 8, 8);
    let top = be_uint(bytes, t + 16, 8);
    let table_at = be_uint(bytes, t + 24, 8);
    if !(1..=8).contains(&off_size) || !(1..=8).contains(&ref_size) {
        return bad();
    }
    if count < 1.0 {
        return bad();
    }
    if count > Limits::OBJECTS as f64 {
        return too_big();
    }
    if top >= count {
        return bad();
    }
    if table_at < 8.0 || table_at + count * off_size as f64 > t as f64 {
        return bad();
    }
    if ref_size < 8 && count > 2f64.powi(8 * ref_size as i32) {
        return bad();
    }
    let (count, top, table_at) = (count as usize, top as usize, table_at as usize);
    let mut offsets = Vec::with_capacity(count);
    for i in 0..count {
        let o = be_uint(bytes, table_at + i * off_size, off_size);
        if o < 8.0 || o >= t as f64 {
            return bad();
        }
        offsets.push(o as usize);
    }
    let mut p = Parser { bytes, t, ref_size, count, offsets, visits: 0, active: HashSet::new() };
    p.read(top, 0)
}

// ---------------------------------------------------------------- keyed archives

struct Unarchiver<'a> {
    objects: &'a [PlistValue],
    visits: usize,
    inside: HashSet<usize>,
}

impl Unarchiver<'_> {
    fn class_name_of(&self, v: &PlistValue) -> Option<String> {
        let PlistValue::Uid(n) = v else { return None };
        match self.objects.get(*n)? {
            PlistValue::Dict(d) => match d.get("$classname") {
                Some(PlistValue::Str(s)) => Some(s.chars().take(80).collect()),
                _ => None,
            },
            _ => None,
        }
    }

    fn walk(&mut self, v: &PlistValue, depth: usize) -> R<PlistValue> {
        if depth > Limits::DEPTH {
            return too_big();
        }
        self.visits += 1;
        if self.visits > Limits::VISITS {
            return too_big();
        }
        match v {
            PlistValue::Uid(n) => {
                if *n == 0 {
                    return Ok(PlistValue::Null);
                }
                if *n >= self.objects.len() {
                    return bad();
                }
                if self.inside.contains(n) {
                    return Ok(PlistValue::Null);
                }
                self.inside.insert(*n);
                let objects = self.objects;
                let out = self.walk(&objects[*n], depth + 1);
                self.inside.remove(n);
                out
            }
            PlistValue::Array(a) => Ok(PlistValue::Array(a.iter().map(|x| self.walk(x, depth + 1)).collect::<R<_>>()?)),
            PlistValue::Dict(d) => {
                if let Some(PlistValue::Array(list)) = d.get("NS.objects") {
                    if let Some(PlistValue::Array(keys)) = d.get("NS.keys") {
                        let mut out = Dict::default();
                        for i in 0..keys.len().min(list.len()) {
                            if let PlistValue::Str(k) = self.walk(&keys[i], depth + 1)? {
                                let val = self.walk(&list[i], depth + 1)?;
                                out.set(k, val);
                            }
                        }
                        return Ok(PlistValue::Dict(out));
                    }
                    return Ok(PlistValue::Array(list.iter().map(|x| self.walk(x, depth + 1)).collect::<R<_>>()?));
                }
                if let Some(s) = d.get("NS.time") {
                    return Ok(match s {
                        PlistValue::Num(x) => PlistValue::Date(*x),
                        _ => PlistValue::Null,
                    });
                }
                if let Some(s) = d.get("NS.data") {
                    return Ok(match s {
                        PlistValue::Data(x) => PlistValue::Data(x.clone()),
                        _ => PlistValue::Null,
                    });
                }
                if let Some(PlistValue::Str(s)) = d.get("NS.string") {
                    return Ok(PlistValue::Str(s.clone()));
                }
                let mut out = Dict::default();
                for (k, x) in &d.entries {
                    if k == "$class" {
                        if let Some(name) = self.class_name_of(x) {
                            out.set("$classname".into(), PlistValue::Str(name));
                        }
                        continue;
                    }
                    out.set(k.clone(), self.walk(x, depth + 1)?);
                }
                Ok(PlistValue::Dict(out))
            }
            other => Ok(other.clone()),
        }
    }
}

/// Unwraps an `NSKeyedArchiver` archive into plain values. `$top.root` is the start; a number that points at the first object (0)
/// means "nothing"; an `NS.objects` array is an array; `NS.keys` with `NS.objects` is a dictionary; `NS.time` is a date; any other
/// object is a dictionary of its own keys (with its class name under `$classname`). A reference that loops back on itself comes back
/// as null. Returns None when the value is not a keyed archive.
pub fn unarchive(archive: &PlistValue) -> R<Option<PlistValue>> {
    let PlistValue::Dict(a) = archive else { return Ok(None) };
    let (Some(PlistValue::Array(objects)), Some(PlistValue::Dict(top))) = (a.get("$objects"), a.get("$top")) else { return Ok(None) };
    if objects.len() > Limits::OBJECTS {
        return too_big();
    }
    let root = match top.get("root") {
        Some(PlistValue::Null) | None => top.entries.first().map(|(_, v)| v.clone()).unwrap_or(PlistValue::Null),
        Some(v) => v.clone(),
    };
    let mut u = Unarchiver { objects, visits: 0, inside: HashSet::new() };
    Ok(Some(u.walk(&root, 0)?))
}

// ---------------------------------------------------------------- XML property lists

/// `Date.parse` for the ISO form a property list writes (`2020-01-01T00:00:00Z`), in seconds since 1970, or None.
fn parse_iso_date(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |a: usize, z: usize| s.get(a..z)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?, num(17, 19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let (yy, mm) = if mo <= 2 { (y - 1, mo + 9) } else { (y, mo - 3) };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let doy = (153 * mm + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some((days * 86400 + h * 3600 + mi * 60 + se) as f64)
}

/// `Number(text)` for the plain forms a property list holds.
fn js_number(t: &str) -> f64 {
    if t.is_empty() {
        return 0.0;
    }
    match t.parse::<f64>() {
        Ok(v) if !t.to_ascii_lowercase().contains("inf") && !t.to_ascii_lowercase().contains("nan") => v,
        _ => f64::NAN,
    }
}

/// Reads an XML property list (`<plist><dict>...`) into plain values.
pub fn parse_plist_xml(text: &str) -> R<PlistValue> {
    let root = parse_xml(text, "brush set list")?;
    let plist = if root.name == "plist" { Some(&root) } else { root.children.iter().find(|c| c.name == "plist") };
    let Some(first) = plist.and_then(|p| p.children.first()) else { return bad() };
    let mut visits = 0usize;
    fn value(n: &XNode, depth: usize, visits: &mut usize) -> R<PlistValue> {
        if depth > Limits::DEPTH {
            return too_big();
        }
        *visits += 1;
        if *visits > Limits::VISITS {
            return too_big();
        }
        let text = n.text.trim();
        Ok(match n.name.as_str() {
            "true" => PlistValue::Bool(true),
            "false" => PlistValue::Bool(false),
            "integer" | "real" => {
                let v = js_number(text);
                if v.is_finite() { PlistValue::Num(v) } else { PlistValue::Null }
            }
            "string" => PlistValue::Str(n.text.chars().take(Limits::STRING).collect()),
            "date" => match parse_iso_date(text) {
                Some(s) => PlistValue::Date(s - 978307200.0),
                None => PlistValue::Null,
            },
            "array" => PlistValue::Array(n.children.iter().take(Limits::ITEMS).map(|c| value(c, depth + 1, visits)).collect::<R<_>>()?),
            "dict" => {
                let mut out = Dict::default();
                let kids: Vec<&XNode> = n.children.iter().take(Limits::ITEMS * 2).collect();
                let mut i = 0;
                while i + 1 < kids.len() {
                    if kids[i].name == "key" {
                        let k: String = kids[i].text.trim().chars().take(200).collect();
                        out.set(k, value(kids[i + 1], depth + 1, visits)?);
                    }
                    i += 2;
                }
                PlistValue::Dict(out)
            }
            _ => PlistValue::Null,
        })
    }
    value(first, 0, &mut visits)
}

/// A property list of either kind (binary or XML) as plain values. A `BrushProblem` when it is neither.
pub fn parse_plist(bytes: &[u8]) -> R<PlistValue> {
    if is_bplist(bytes) {
        return parse_bplist(bytes);
    }
    if bytes.len() > 16 * 1024 * 1024 {
        return too_big();
    }
    let text = String::from_utf8_lossy(bytes);
    if !text.contains("<plist") && !text.contains("<dict") {
        return bad();
    }
    parse_plist_xml(&text)
}

