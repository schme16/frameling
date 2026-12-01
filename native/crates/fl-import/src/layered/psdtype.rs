//! Reads a Photoshop type layer (`src/import/layered/psdtype.ts`): the `TySh` block holds a transform, a descriptor (a typed key and
//! value tree) and, inside it, `EngineData`, a PostScript-like text with the style runs, the fonts and the paragraph settings. Bytes in,
//! a plain description of the text out, or None when it can't be made sense of (the layer then stays the picture of its words).
//!
//! Text is kept as UTF-16 units, the way the TypeScript holds it, because a run's length counts units, not letters.

type Units = Vec<u16>;

#[derive(Clone, Debug, PartialEq)]
pub enum V {
    Dict(Dict),
    List(Vec<V>),
    Num(f64),
    Str(Units),
    Bool(bool),
    Null,
    Bytes(Vec<u8>),
}

/// An object with its keys in the order they were first set, a later value for the same key replacing the earlier one.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Dict(pub Vec<(String, V)>);

impl Dict {
    pub fn get(&self, k: &str) -> Option<&V> {
        self.0.iter().find(|(n, _)| n == k).map(|(_, v)| v)
    }
    fn set(&mut self, k: String, v: V) {
        if let Some(e) = self.0.iter_mut().find(|(n, _)| *n == k) {
            e.1 = v;
        } else {
            self.0.push((k, v));
        }
    }
}

type R<T> = Result<T, ()>;

// ---------------------------------------------------------------- descriptor

struct Bytes<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Bytes<'a> {
    fn need(&self, n: usize) -> R<()> {
        if self.pos.checked_add(n).is_none_or(|e| e > self.b.len()) { Err(()) } else { Ok(()) }
    }
    fn u8(&mut self) -> R<u8> {
        self.need(1)?;
        self.pos += 1;
        Ok(self.b[self.pos - 1])
    }
    fn u16(&mut self) -> R<u16> {
        self.need(2)?;
        self.pos += 2;
        Ok(u16::from_be_bytes([self.b[self.pos - 2], self.b[self.pos - 1]]))
    }
    fn u32(&mut self) -> R<u32> {
        self.need(4)?;
        self.pos += 4;
        Ok(u32::from_be_bytes(self.b[self.pos - 4..self.pos].try_into().unwrap()))
    }
    fn i32(&mut self) -> R<i32> {
        Ok(self.u32()? as i32)
    }
    fn f64(&mut self) -> R<f64> {
        self.need(8)?;
        self.pos += 8;
        Ok(f64::from_be_bytes(self.b[self.pos - 8..self.pos].try_into().unwrap()))
    }
    fn skip(&mut self, n: usize) -> R<()> {
        self.need(n)?;
        self.pos += n;
        Ok(())
    }
    fn ascii(&mut self, n: usize) -> R<String> {
        self.need(n)?;
        let s: String = self.b[self.pos..self.pos + n].iter().map(|&c| c as char).collect();
        self.pos += n;
        Ok(s)
    }
    fn utf16(&mut self, n: usize) -> R<Units> {
        self.need(n.checked_mul(2).ok_or(())?)?;
        let v = (0..n).map(|i| u16::from_be_bytes([self.b[self.pos + i * 2], self.b[self.pos + i * 2 + 1]])).collect();
        self.pos += n * 2;
        Ok(v)
    }
    /// A key or class id: a 4 character code, or a length-prefixed name.
    fn key(&mut self) -> R<String> {
        let n = self.u32()? as usize;
        self.ascii(if n == 0 { 4 } else { n })
    }
}

fn read_descriptor(r: &mut Bytes, depth: usize) -> R<Dict> {
    if depth > 40 {
        return Err(());
    }
    let n = r.u32()? as usize;
    r.skip(n * 2)?; // name
    r.key()?; // class id
    let count = r.u32()?;
    if count > 10000 {
        return Err(());
    }
    let mut out = Dict::default();
    for _ in 0..count {
        let key = r.key()?;
        let t = r.ascii(4)?;
        let v = read_value(r, &t, depth)?;
        out.set(key, v);
    }
    Ok(out)
}

fn read_value(r: &mut Bytes, ty: &str, depth: usize) -> R<V> {
    Ok(match ty {
        "Objc" | "GlbO" => V::Dict(read_descriptor(r, depth + 1)?),
        "VlLs" => {
            let n = r.u32()?;
            if n > 100000 {
                return Err(());
            }
            let mut list = Vec::new();
            for _ in 0..n {
                let t = r.ascii(4)?;
                list.push(read_value(r, &t, depth + 1)?);
            }
            V::List(list)
        }
        "doub" => V::Num(r.f64()?),
        "UntF" => {
            r.ascii(4)?;
            V::Num(r.f64()?)
        }
        "TEXT" => {
            let n = r.u32()? as usize;
            if n > 1_000_000 {
                return Err(());
            }
            let mut u = r.utf16(n)?;
            while u.last() == Some(&0) {
                u.pop();
            }
            V::Str(u)
        }
        "enum" => {
            r.key()?;
            V::Str(r.key()?.encode_utf16().collect())
        }
        "long" => V::Num(r.i32()? as f64),
        "bool" => V::Bool(r.u8()? != 0),
        "comp" => {
            let hi = r.i32()?;
            V::Num(hi as f64 * 4294967296.0 + r.u32()? as f64)
        }
        "tdta" => {
            let n = r.u32()? as usize;
            let start = r.pos;
            r.skip(n)?;
            V::Bytes(r.b[start..start + n].to_vec())
        }
        "type" | "GlbC" | "Clss" => {
            let n = r.u32()? as usize;
            r.skip(n * 2)?;
            r.key()?;
            V::Null
        }
        "alis" => {
            let n = r.u32()? as usize;
            r.skip(n)?;
            V::Null
        }
        _ => return Err(()),
    })
}

// ---------------------------------------------------------------- engine data

/// A token as `Number(tok)` reads it: decimal, exponent, the radix prefixes and Infinity; None where JavaScript gives NaN.
fn js_number(tok: &str) -> Option<f64> {
    let t = tok.trim();
    if t.is_empty() {
        return Some(0.0);
    }
    let lower = t.to_ascii_lowercase();
    for (p, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(rest) = lower.strip_prefix(p) {
            return if rest.is_empty() { None } else { u64::from_str_radix(rest, radix).ok().map(|v| v as f64) };
        }
    }
    let (sign, body) = match t.as_bytes()[0] {
        b'-' => (-1.0, &t[1..]),
        b'+' => (1.0, &t[1..]),
        _ => (1.0, t),
    };
    if body == "Infinity" {
        return Some(sign * f64::INFINITY);
    }
    let b = body.as_bytes();
    let (mut i, mut digits) = (0, 0);
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let at = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == at {
            return None;
        }
    }
    if i != b.len() {
        return None;
    }
    body.parse::<f64>().ok().map(|v| sign * v)
}

struct Engine<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> Engine<'a> {
    fn ws(c: u8) -> bool {
        matches!(c, b' ' | b'\n' | b'\r' | b'\t' | 0)
    }
    fn delim(c: u8) -> bool {
        Self::ws(c) || matches!(c, b'/' | b'[' | b']' | b'(' | b')' | b'<' | b'>')
    }
    fn at(&self, k: usize) -> Option<u8> {
        self.s.get(k).copied()
    }
    fn skip_ws(&mut self) {
        while self.i < self.s.len() && Self::ws(self.s[self.i]) {
            self.i += 1;
        }
    }
    fn starts(&self, p: &[u8]) -> bool {
        self.s[self.i.min(self.s.len())..].starts_with(p)
    }
    fn name(&mut self) -> String {
        self.i += 1; // the slash
        let start = self.i;
        while self.i < self.s.len() && !Self::delim(self.s[self.i]) {
            self.i += 1;
        }
        self.s[start.min(self.s.len())..self.i.min(self.s.len())].iter().map(|&c| c as char).collect()
    }
    fn string(&mut self) -> R<Units> {
        self.i += 1; // (
        let mut codes: Vec<u16> = Vec::new();
        while self.i < self.s.len() && self.s[self.i] != b')' {
            if self.s[self.i] == b'\\' {
                self.i += 1;
            }
            // A backslash at the very end has nothing after it: the string is open anyway.
            codes.push(self.at(self.i).map(|c| c as u16).unwrap_or(0));
            self.i += 1;
        }
        if self.i >= self.s.len() {
            return Err(());
        }
        self.i += 1; // )
        // Text is UTF-16 with a byte order mark; a few names are plain bytes.
        if codes.len() >= 2 && codes[0] == 0xfe && codes[1] == 0xff {
            let mut out = Vec::new();
            let mut k = 2;
            while k + 1 < codes.len() {
                out.push((codes[k] << 8) | codes[k + 1]);
                k += 2;
            }
            return Ok(out);
        }
        Ok(codes)
    }
    fn dict_body(&mut self, end: bool, depth: usize) -> R<Dict> {
        let mut out = Dict::default();
        loop {
            self.skip_ws();
            if self.i >= self.s.len() {
                if end {
                    return Err(());
                }
                return Ok(out);
            }
            if end && self.starts(b">>") {
                self.i += 2;
                return Ok(out);
            }
            if self.s[self.i] != b'/' {
                return Err(());
            }
            let key = self.name();
            let v = self.value(depth + 1)?;
            out.set(key, v);
        }
    }
    fn value(&mut self, depth: usize) -> R<V> {
        if depth > 60 {
            return Err(());
        }
        self.skip_ws();
        if self.i >= self.s.len() {
            return Err(());
        }
        if self.starts(b"<<") {
            self.i += 2;
            return Ok(V::Dict(self.dict_body(true, depth)?));
        }
        let c = self.s[self.i];
        if c == b'[' {
            self.i += 1;
            let mut list = Vec::new();
            loop {
                self.skip_ws();
                if self.i >= self.s.len() {
                    return Err(());
                }
                if self.s[self.i] == b']' {
                    self.i += 1;
                    return Ok(V::List(list));
                }
                list.push(self.value(depth + 1)?);
            }
        }
        if c == b'(' {
            return Ok(V::Str(self.string()?));
        }
        if c == b'/' {
            return Ok(V::Str(self.name().encode_utf16().collect()));
        }
        let start = self.i;
        while self.i < self.s.len() && !Self::delim(self.s[self.i]) {
            self.i += 1;
        }
        let tok: String = self.s[start..self.i].iter().map(|&c| c as char).collect();
        if tok.is_empty() {
            return Err(());
        }
        Ok(match tok.as_str() {
            "true" => V::Bool(true),
            "false" => V::Bool(false),
            "null" => V::Null,
            _ => V::Num(js_number(&tok).ok_or(())?),
        })
    }
}

/// The engine's text: nested `<< /Key value >>` dictionaries, `[ ]` lists, `( )` strings, numbers and words.
pub fn parse_engine(bytes: &[u8]) -> Option<Dict> {
    let mut e = Engine { s: bytes, i: 0 };
    e.skip_ws();
    // Photoshop wraps the whole thing in << >>; older writers leave the top level bare.
    if e.starts(b"<<") {
        e.i += 2;
        return e.dict_body(true, 0).ok();
    }
    e.dict_body(false, 0).ok()
}

fn as_dict(v: Option<&V>) -> Option<&Dict> {
    match v {
        Some(V::Dict(d)) => Some(d),
        _ => None,
    }
}

fn as_list(v: Option<&V>) -> &[V] {
    match v {
        Some(V::List(l)) => l,
        _ => &[],
    }
}

fn num(v: Option<&V>, d: f64) -> f64 {
    match v {
        Some(V::Num(n)) if n.is_finite() => *n,
        _ => d,
    }
}

/// `String(v ?? '')` for the few places the TypeScript does it.
fn js_string(v: Option<&V>) -> Units {
    match v {
        None | Some(V::Null) => Vec::new(),
        Some(V::Str(s)) => s.clone(),
        Some(V::Num(n)) => fl_geom::js::num_to_string(*n).encode_utf16().collect(),
        Some(V::Bool(b)) => (if *b { "true" } else { "false" }).encode_utf16().collect(),
        Some(V::Dict(_)) => "[object Object]".encode_utf16().collect(),
        Some(V::List(l)) => l.iter().map(|x| js_string(Some(x))).collect::<Vec<_>>().join(&(b',' as u16)),
        Some(V::Bytes(b)) => b.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",").encode_utf16().collect(),
    }
}

fn is_str(v: Option<&V>, s: &str) -> bool {
    matches!(v, Some(V::Str(u)) if u.iter().copied().eq(s.encode_utf16()))
}

/// First value stored under `key` anywhere in a tree (the key is looked up before its children are, in order).
fn find_key<'a>(v: &'a V, key: &str, depth: usize) -> Option<&'a V> {
    if depth > 30 {
        return None;
    }
    match v {
        V::List(l) => l.iter().find_map(|x| find_key(x, key, depth + 1)),
        V::Dict(d) => find_in_dict(d, key, depth),
        _ => None,
    }
}

fn find_in_dict<'a>(d: &'a Dict, key: &str, depth: usize) -> Option<&'a V> {
    if let Some(v) = d.get(key) {
        return Some(v);
    }
    d.0.iter().find_map(|(_, x)| find_key(x, key, depth + 1))
}

// ---------------------------------------------------------------- type layers

#[derive(Clone, Debug, PartialEq)]
pub struct PsdTextRun {
    /// The text of the run, with `\n` for line breaks.
    pub text: Units,
    /// The PostScript font name, like `Montserrat-SemiBold` (empty when the file does not say).
    pub font: String,
    /// In the layer's own units: multiply by the transform's vertical scale for pixels.
    pub size: f64,
    pub faux_bold: bool,
    pub faux_italic: bool,
    /// `#rrggbb`
    pub color: String,
    /// Thousandths of the size.
    pub tracking: f64,
    /// Line height in the same units as `size`, or None for automatic.
    pub leading: Option<f64>,
    pub underline: bool,
    pub strike: bool,
    /// 0 normal, 1 small capitals, 2 all capitals.
    pub caps: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PsdType {
    pub text: Units,
    pub runs: Vec<PsdTextRun>,
    /// xx, xy, yx, yy, tx, ty.
    pub transform: [f64; 6],
    /// Paragraph text has a box it wraps in; point text grows with its words.
    pub paragraph: bool,
    /// The paragraph box [left, top, right, bottom] in the layer's own units.
    pub box_: Option<[f64; 4]>,
    pub align: Align,
    /// The line height multiple Photoshop uses for automatic leading.
    pub auto_leading: f64,
    pub vertical: bool,
    pub warped: bool,
    /// The words run along a line or around a shape.
    pub on_path: bool,
}

fn hex2(v: f64) -> String {
    let r = fl_geom::js::round(v * 255.0);
    let c = if r.is_nan() { f64::NAN } else { r.clamp(0.0, 255.0) };
    // A NaN would print as "NaN" in JavaScript; a colour value is always a number here, so it only happens for a damaged file.
    if c.is_nan() { "NaN".into() } else { format!("{:02x}", c as u32) }
}

fn color_of(c: Option<&V>) -> String {
    let d = as_dict(c);
    let vals: Vec<f64> = as_list(d.and_then(|d| d.get("Values"))).iter().map(|x| num(Some(x), 0.0)).collect();
    let ty = num(d.and_then(|d| d.get("Type")), 1.0);
    if ty == 1.0 && vals.len() >= 4 {
        return format!("#{}{}{}", hex2(vals[1]), hex2(vals[2]), hex2(vals[3]));
    }
    if ty == 0.0 && vals.len() >= 2 {
        return format!("#{0}{0}{0}", hex2(vals[1]));
    }
    "#000000".into()
}

/// JavaScript's `slice(from, to)` on UTF-16 units: negative places count from the end, places past the end stop there.
fn js_slice(t: &[u16], from: f64, to: f64) -> Units {
    let len = t.len() as f64;
    let fix = |x: f64| -> usize {
        let x = if x.is_nan() { 0.0 } else { x.trunc() };
        (if x < 0.0 { (len + x).max(0.0) } else { x.min(len) }) as usize
    };
    let (a, b) = (fix(from), fix(to));
    if a >= b { Vec::new() } else { t[a..b].to_vec() }
}

/// An index as JavaScript reads `list[i]`: a whole number in range, else nothing.
fn index_of(i: f64, len: usize) -> Option<usize> {
    (i >= 0.0 && i.fract() == 0.0 && (i as usize) < len).then_some(i as usize)
}

/// The line breaks and the end-of-text mark as plain `\n`.
fn fix(t: &[u16]) -> Units {
    let mut out = Vec::with_capacity(t.len());
    let mut i = 0;
    while i < t.len() {
        match t[i] {
            0x0d => {
                out.push(0x0a);
                if t.get(i + 1) == Some(&0x0a) {
                    i += 1;
                }
            }
            0x03 => out.push(0x0a),
            c => out.push(c),
        }
        i += 1;
    }
    out
}

/// Reads a `TySh` block. None when it isn't a type layer that can be read (the caller keeps the layer's pixels).
pub fn parse_type_block(data: &[u8]) -> Option<PsdType> {
    parse_inner(data).ok().flatten()
}

fn parse_inner(data: &[u8]) -> R<Option<PsdType>> {
    let mut r = Bytes { b: data, pos: 0 };
    if r.u16()? != 1 {
        return Ok(None);
    }
    let mut transform = [0.0; 6];
    for t in transform.iter_mut() {
        *t = r.f64()?;
    }
    if r.u16()? != 50 || r.u32()? != 16 {
        return Ok(None);
    }
    let desc = read_descriptor(&mut r, 0)?;
    let mut warp: Option<Dict> = as_dict(desc.get("warp")).cloned();
    if warp.is_none() {
        // the warp block is optional
        let mut try_warp = || -> R<Dict> {
            r.u16()?;
            r.u32()?;
            read_descriptor(&mut r, 0)
        };
        warp = try_warp().ok();
    }
    let Some(V::Bytes(engine_bytes)) = desc.get("EngineData") else { return Ok(None) };
    let Some(engine) = parse_engine(engine_bytes) else { return Ok(None) };
    let Some(ed) = as_dict(engine.get("EngineDict")) else { return Ok(None) };
    let empty = Dict::default();
    let res = as_dict(engine.get("ResourceDict")).or(as_dict(engine.get("DocumentResources"))).unwrap_or(&empty);

    let mut text: Units = match as_dict(ed.get("Editor")).and_then(|e| e.get("Text")) {
        Some(v) if !matches!(v, V::Null) => js_string(Some(v)),
        _ => js_string(desc.get("Txt ")),
    };
    let fonts: Vec<String> = as_list(res.get("FontSet")).iter().map(|f| String::from_utf16_lossy(&js_string(as_dict(Some(f)).and_then(|d| d.get("Name"))))).collect();
    let sheets = as_list(res.get("StyleSheetSet"));
    let normal_at = num(res.get("TheNormalStyleSheet"), 0.0).max(0.0);
    let normal: Dict = index_of(normal_at, sheets.len()).and_then(|i| as_dict(as_dict(Some(&sheets[i])).and_then(|d| d.get("StyleSheetData")))).cloned().unwrap_or_default();
    let style_run = as_dict(ed.get("StyleRun"));
    let arr = as_list(style_run.and_then(|s| s.get("RunArray")));
    let lens: Vec<f64> = as_list(style_run.and_then(|s| s.get("RunLengthArray"))).iter().map(|x| num(Some(x), 0.0)).collect();

    let merged = |own: &Dict| -> Dict {
        let mut m = normal.clone();
        for (k, v) in &own.0 {
            m.set(k.clone(), v.clone());
        }
        m
    };
    let mut raw: Vec<(Units, Dict)> = Vec::new();
    let tlen = text.len() as f64;
    if !arr.is_empty() {
        let mut at = 0.0f64;
        for (i, run) in arr.iter().enumerate() {
            let own = as_dict(as_dict(as_dict(Some(run)).and_then(|d| d.get("StyleSheet"))).and_then(|d| d.get("StyleSheetData"))).cloned().unwrap_or_default();
            let len_i = lens.get(i).copied();
            let n = if i == arr.len() - 1 && len_i.is_none_or(|l| l == 0.0 || l.is_nan()) { tlen - at } else { len_i.unwrap_or(0.0) };
            raw.push((js_slice(&text, at, at + n), merged(&own)));
            at += n;
        }
        if at < tlen {
            let rest = js_slice(&text, at, tlen);
            raw.last_mut().unwrap().0.extend(rest);
        }
    } else {
        raw.push((text.clone(), normal.clone()));
    }
    // Photoshop ends the last paragraph with a carriage return that isn't part of the layer's words.
    if let Some(last) = raw.last_mut() {
        if last.0.last() == Some(&0x0d) {
            last.0.pop();
        }
    }
    let joined: Units = raw.iter().flat_map(|x| x.0.iter().copied()).collect();
    text = fix(&joined);

    let mut runs = Vec::new();
    for (t, sheet) in raw.iter().filter(|x| !x.0.is_empty()) {
        let g = |k: &str| sheet.get(k);
        let leading = if matches!(g("AutoLeading"), Some(V::Bool(false))) { num(g("Leading"), 0.0) } else { 0.0 };
        let caps = num(g("FontCaps"), 0.0);
        let font_at = num(g("Font"), 0.0);
        runs.push(PsdTextRun {
            text: fix(t),
            font: index_of(font_at, fonts.len()).map(|i| fonts[i].clone()).unwrap_or_default(),
            size: num(g("FontSize"), 12.0),
            faux_bold: matches!(g("FauxBold"), Some(V::Bool(true))),
            faux_italic: matches!(g("FauxItalic"), Some(V::Bool(true))),
            color: color_of(g("FillColor")),
            tracking: num(g("Tracking"), 0.0),
            leading: (leading > 0.0).then_some(leading),
            underline: matches!(g("Underline"), Some(V::Bool(true))),
            strike: matches!(g("Strikethrough"), Some(V::Bool(true))),
            caps: if caps == 2.0 { 2 } else if caps == 1.0 { 1 } else { 0 },
        });
    }
    if runs.is_empty() {
        return Ok(None);
    }

    let para = as_dict(as_dict(as_dict(as_list(as_dict(ed.get("ParagraphRun")).and_then(|d| d.get("RunArray"))).first()).and_then(|d| d.get("ParagraphSheet"))).and_then(|d| d.get("Properties"))).cloned().unwrap_or_default();
    let para_default = as_dict(as_dict(as_list(res.get("ParagraphSheetSet")).first()).and_then(|d| d.get("Properties"))).cloned().unwrap_or_default();
    let mut props = para_default;
    for (k, v) in &para.0 {
        props.set(k.clone(), v.clone());
    }
    let just = num(props.get("Justification"), 0.0);
    let align = if just == 1.0 {
        Align::Right
    } else if just == 2.0 {
        Align::Center
    } else if just >= 3.0 {
        Align::Justify
    } else {
        Align::Left
    };

    let engine_v = V::Dict(engine.clone());
    let shape_type = find_key(&engine_v, "ShapeType", 0);
    let bb: Vec<f64> = as_list(find_key(&engine_v, "BoxBounds", 0)).iter().map(|x| num(Some(x), 0.0)).collect();
    let has_box = bb.len() == 4 && bb[2] - bb[0] > 0.0 && bb[3] - bb[1] > 0.0;
    let st_is = |n: f64| matches!(shape_type, Some(V::Num(v)) if *v == n);
    let paragraph = st_is(1.0) || (shape_type.is_none() && has_box);

    let shape = as_dict(as_list(desc.get("TextShape")).first());
    let vertical = is_str(desc.get("Ornt"), "Vrtc") || is_str(shape.and_then(|s| s.get("Ornt")), "Vrtc");
    let warped = matches!(warp.as_ref().and_then(|w| w.get("warpStyle")), Some(V::Str(s)) if !s.iter().copied().eq("warpNone".encode_utf16()));
    let shape_word = {
        let w = shape.and_then(|s| s.get("TEXT")).filter(|v| !matches!(v, V::Null)).or(shape.and_then(|s| s.get("textShape")));
        String::from_utf16_lossy(&js_string(w)).to_lowercase()
    };
    let auto = num(props.get("AutoLeading"), 1.2);
    Ok(Some(PsdType {
        text,
        runs,
        transform,
        paragraph,
        box_: has_box.then(|| [bb[0], bb[1], bb[2], bb[3]]),
        align,
        auto_leading: if auto == 0.0 { 1.2 } else { auto },
        vertical,
        warped,
        on_path: shape_word.contains("path") || st_is(2.0),
    }))
}
