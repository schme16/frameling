//! A small, careful XML reader for the little documents inside Krita files (a preset's settings, a brush definition, a sensor)
//! and a brush set's list (`src/brushes/import/xml.ts`). It builds a tree with no outside lookups of any kind: no DOCTYPE is
//! followed, no entity is defined by the file, no network, nothing is run. Depth, node count and text size are capped so a hostile
//! file ends in a plain message.

use super::types::{R, problem};
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct XNode {
    pub name: String,
    pub attrs: HashMap<String, String>,
    pub children: Vec<XNode>,
    /// The text directly inside (CDATA included), not trimmed.
    pub text: String,
}

impl XNode {
    pub fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.get(k).map(String::as_str)
    }
}

const MAX_DEPTH: usize = 32;
const MAX_NODES: usize = 100_000;
const MAX_ATTRS: usize = 64;
pub const MAX_XML_CHARS: usize = 16 * 1024 * 1024;

fn decode(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'&'
            && let Some((consumed, rep)) = entity(&s[i..])
        {
            out.push_str(&rep);
            i += consumed;
            continue;
        }
        // Copy one character.
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// `&(#x[0-9a-fA-F]{1,6}|#[0-9]{1,7}|[a-z]{2,4});` at the start of `s`: how many bytes it takes and what it stands for.
fn entity(s: &str) -> Option<(usize, String)> {
    let b = s.as_bytes();
    let end = s.find(';')?;
    let body = &s[1..end];
    if end > 9 {
        return None;
    }
    let whole = &s[..=end];
    if let Some(h) = body.strip_prefix("#x") {
        if (1..=6).contains(&h.len()) && h.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Some((whole.len(), code_point(u32::from_str_radix(h, 16).ok()?)));
        }
        return None;
    }
    if let Some(d) = body.strip_prefix('#') {
        if (1..=7).contains(&d.len()) && d.bytes().all(|c| c.is_ascii_digit()) {
            return Some((whole.len(), code_point(d.parse().ok()?)));
        }
        return None;
    }
    let _ = b;
    if (2..=4).contains(&body.len()) && body.bytes().all(|c| c.is_ascii_lowercase()) {
        let rep = match body {
            "lt" => "<",
            "gt" => ">",
            "amp" => "&",
            "quot" => "\"",
            "apos" => "'",
            _ => return Some((whole.len(), whole.to_string())),
        };
        return Some((whole.len(), rep.to_string()));
    }
    None
}

fn code_point(n: u32) -> String {
    if n > 0 && n < 0x110000 && !(0xd800..0xe000).contains(&n) { char::from_u32(n).map(String::from).unwrap_or_default() } else { String::new() }
}

fn is_space(c: u8) -> bool {
    matches!(c, 32 | 10 | 13 | 9)
}
fn is_name_char(c: u8) -> bool {
    (48..=58).contains(&c) || (65..=90).contains(&c) || c == 95 || (97..=122).contains(&c) || c == 45 || c == 46 || c > 127
}

struct Open {
    name: String,
    attrs: HashMap<String, String>,
    children: Vec<usize>,
    text: String,
}

fn build(arena: &mut [Option<Open>], at: usize) -> XNode {
    let o = arena[at].take().unwrap();
    XNode { name: o.name, attrs: o.attrs, children: o.children.iter().map(|c| build(arena, *c)).collect(), text: o.text }
}

/// The root element of `src`. A `BrushProblem` for anything that is not a well formed, reasonably sized document.
pub fn parse_xml(src: &str, what: &str) -> R<XNode> {
    let bad = || problem(format!("The {what} in that file are damaged, so it can't be read."));
    if src.len() > MAX_XML_CHARS {
        return problem(format!("The {what} in that file are too big to be real."));
    }
    let b = src.as_bytes();
    let n = b.len();
    let mut i = 0;
    let mut nodes = 0;
    let mut arena: Vec<Option<Open>> = vec![Some(Open { name: "#root".into(), attrs: HashMap::new(), children: vec![], text: String::new() })];
    let mut stack: Vec<usize> = vec![0];
    while i < n {
        let lt = src[i..].find('<').map(|p| p + i);
        let cur = *stack.last().unwrap();
        let Some(lt) = lt else {
            arena[cur].as_mut().unwrap().text.push_str(&decode(&src[i..]));
            break;
        };
        if lt > i {
            arena[cur].as_mut().unwrap().text.push_str(&decode(&src[i..lt]));
        }
        if src[lt..].starts_with("<!--") {
            let Some(e) = src[lt + 4..].find("-->") else { return bad() };
            i = lt + 4 + e + 3;
        } else if src[lt..].starts_with("<![CDATA[") {
            let Some(e) = src[lt + 9..].find("]]>") else { return bad() };
            arena[cur].as_mut().unwrap().text.push_str(&src[lt + 9..lt + 9 + e]);
            i = lt + 9 + e + 3;
        } else if src[lt..].starts_with("<?") {
            let Some(e) = src[lt + 2..].find("?>") else { return bad() };
            i = lt + 2 + e + 2;
        } else if src[lt..].starts_with("<!") {
            // A DOCTYPE: skipped whole, never followed. A bracketed part (an inner subset) is skipped with it.
            let mut j = lt + 2;
            let mut depth = 0i32;
            while j < n {
                match b[j] {
                    b'[' => depth += 1,
                    b']' => depth -= 1,
                    b'>' if depth <= 0 => break,
                    _ => {}
                }
                j += 1;
            }
            if j >= n {
                return bad();
            }
            i = j + 1;
        } else if b.get(lt + 1) == Some(&b'/') {
            let Some(e) = src[lt + 2..].find('>').map(|p| p + lt + 2) else { return bad() };
            if stack.len() < 2 {
                return bad();
            }
            let name = src[lt + 2..e].trim();
            if name != arena[cur].as_ref().unwrap().name {
                return bad();
            }
            stack.pop();
            i = e + 1;
        } else {
            // An opening tag with attributes.
            let mut j = lt + 1;
            while j < n && is_name_char(b[j]) {
                j += 1;
            }
            let name = src[lt + 1..j].to_string();
            if name.is_empty() {
                return bad();
            }
            let mut attrs = HashMap::new();
            let mut self_close = false;
            let mut count = 0;
            loop {
                while j < n && is_space(b[j]) {
                    j += 1;
                }
                if j >= n {
                    return bad();
                }
                let c = b[j];
                if c == b'>' {
                    j += 1;
                    break;
                }
                if c == b'/' {
                    if b.get(j + 1) != Some(&b'>') {
                        return bad();
                    }
                    self_close = true;
                    j += 2;
                    break;
                }
                let a0 = j;
                while j < n && is_name_char(b[j]) {
                    j += 1;
                }
                if j == a0 {
                    return bad();
                }
                let an = src[a0..j].to_string();
                while j < n && is_space(b[j]) {
                    j += 1;
                }
                if b.get(j) != Some(&b'=') {
                    return bad();
                }
                j += 1;
                while j < n && is_space(b[j]) {
                    j += 1;
                }
                let q = b.get(j).copied();
                if q != Some(b'"') && q != Some(b'\'') {
                    return bad();
                }
                let Some(e) = src[j + 1..].find(q.unwrap() as char).map(|p| p + j + 1) else { return bad() };
                count += 1;
                if count > MAX_ATTRS {
                    return bad();
                }
                attrs.insert(an, decode(&src[j + 1..e]));
                j = e + 1;
            }
            nodes += 1;
            if nodes > MAX_NODES {
                return problem(format!("The {what} in that file have too many parts to be real."));
            }
            arena.push(Some(Open { name, attrs, children: vec![], text: String::new() }));
            let id = arena.len() - 1;
            arena[cur].as_mut().unwrap().children.push(id);
            if !self_close {
                if stack.len() > MAX_DEPTH {
                    return problem(format!("The {what} in that file are nested too deeply to be real."));
                }
                stack.push(id);
            }
            i = j;
        }
    }
    if stack.len() != 1 {
        return bad();
    }
    let Some(top) = arena[0].as_ref().unwrap().children.first().copied() else { return bad() };
    Ok(build(&mut arena, top))
}

/// The first child called `name`.
pub fn child<'a>(n: &'a XNode, name: &str) -> Option<&'a XNode> {
    n.children.iter().find(|c| c.name == name)
}
