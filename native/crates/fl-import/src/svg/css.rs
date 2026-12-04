//! The styling inside an SVG (`src/import/svg/css.ts`): style="..." attributes and <style> sheets of simple rules (.cls-1 { fill: #f00 },
//! which is what Illustrator writes). Selectors it can't judge by the element alone (children, :hover, attributes) are counted, not
//! guessed at.

use super::xml::XmlEl;
use regex::Regex;
use std::sync::OnceLock;

/// Declarations by name, in the order first set; setting a name again replaces its value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decls(pub Vec<(String, String)>);

impl Decls {
    pub fn get(&self, k: &str) -> Option<&str> {
        self.0.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }
    pub fn set(&mut self, k: &str, v: &str) {
        if let Some(e) = self.0.iter_mut().find(|(n, _)| n == k) {
            e.1 = v.to_string();
        } else {
            self.0.push((k.to_string(), v.to_string()));
        }
    }
    pub fn assign(&mut self, other: &Decls) {
        for (k, v) in &other.0 {
            self.set(k, v);
        }
    }
}

/// "fill: #f00; stroke: none" as a map (names lower case, !important taken off).
pub fn parse_decls(style: &str) -> Decls {
    static IMP: OnceLock<Regex> = OnceLock::new();
    let imp = IMP.get_or_init(|| Regex::new(r"(?i)!important\s*$").unwrap());
    let mut out = Decls::default();
    // Semicolons inside url(...) or quotes are part of the value.
    let (mut depth, mut quote, mut start) = (0usize, None::<char>, 0usize);
    let mut parts: Vec<&str> = Vec::new();
    for (i, c) in style.char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else if c == '"' || c == '\'' {
            quote = Some(c);
        } else if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth = depth.saturating_sub(1);
        } else if c == ';' && depth == 0 {
            parts.push(&style[start..i]);
            start = i + 1;
        }
    }
    parts.push(&style[start..]);
    for p in parts {
        let Some(c) = p.find(':') else { continue };
        let name = p[..c].trim().to_lowercase();
        let value = imp.replace(&p[c + 1..], "").trim().to_string();
        if !name.is_empty() && !value.is_empty() {
            out.set(&name, &value);
        }
    }
    out
}

pub struct CssRule {
    tag: String,
    id: String,
    classes: Vec<String>,
    /// Ids count most, then classes, then the element name.
    pub specificity: i64,
    pub decls: Decls,
}

impl CssRule {
    fn test(&self, el: &XmlEl) -> bool {
        if !self.tag.is_empty() && el.name != self.tag && el.name != format!("svg:{}", self.tag) {
            return false;
        }
        if !self.id.is_empty() && el.attr("id") != Some(self.id.as_str()) {
            return false;
        }
        if !self.classes.is_empty() {
            static WS: OnceLock<Regex> = OnceLock::new();
            let ws = WS.get_or_init(|| Regex::new(r"\s+").unwrap());
            let have: Vec<&str> = ws.split(el.attr("class").unwrap_or("")).collect();
            if !self.classes.iter().all(|c| have.contains(&c.as_str())) {
                return false;
            }
        }
        true
    }
}

#[derive(Default)]
pub struct Sheet {
    pub rules: Vec<CssRule>,
    /// Selectors this reader does not handle (kept to say so), and rules inside @media and the like.
    pub skipped: Vec<String>,
}

fn compile(sel: &str, decls: &Decls) -> Option<CssRule> {
    static COMPOUND: OnceLock<Regex> = OnceLock::new();
    static PART: OnceLock<Regex> = OnceLock::new();
    let c = COMPOUND.get_or_init(|| Regex::new(r"^(\*|[a-zA-Z][A-Za-z0-9_-]*)?((?:[.#][A-Za-z0-9_-]+)*)$").unwrap());
    let part = PART.get_or_init(|| Regex::new(r"[.#][A-Za-z0-9_-]+").unwrap());
    let t = sel.trim();
    let m = c.captures(t)?;
    if t.is_empty() {
        return None;
    }
    let tag = m.get(1).map(|x| x.as_str()).filter(|x| *x != "*").unwrap_or("").to_string();
    let mut classes = Vec::new();
    let mut id = String::new();
    for p in part.find_iter(m.get(2).map_or("", |x| x.as_str())) {
        let p = p.as_str();
        if p.starts_with('.') {
            classes.push(p[1..].to_string());
        } else {
            id = p[1..].to_string();
        }
    }
    let specificity = (if id.is_empty() { 0 } else { 100 }) + classes.len() as i64 * 10 + (if tag.is_empty() { 0 } else { 1 });
    Some(CssRule { tag, id, classes, specificity, decls: decls.clone() })
}

/// Adds the rules of one stylesheet's text.
pub fn add_sheet(into: &mut Sheet, text: &str) {
    static COMMENT: OnceLock<Regex> = OnceLock::new();
    let css = COMMENT.get_or_init(|| Regex::new(r"/\*[\s\S]*?\*/").unwrap()).replace_all(text, "").into_owned();
    let n = css.len();
    let mut i = 0;
    let at = |k: usize| css[k..].chars().next();
    while i < n {
        while i < n && at(i).is_some_and(|c| c.is_whitespace()) {
            i += at(i).unwrap().len_utf8();
        }
        if i >= n {
            break;
        }
        if at(i) == Some('@') {
            // At-rules: a block (@media, @font-face, @keyframes) is skipped whole; a line (@import) ends at the semicolon.
            let semi = css[i..].find(';').map(|k| k + i);
            let open = css[i..].find('{').map(|k| k + i);
            let stop = [semi, open, Some(n)].into_iter().flatten().min().unwrap();
            let name: String = css[i..stop].trim().chars().take(40).collect();
            if open.is_some() && (semi.is_none() || open < semi) {
                let mut depth = 0i64;
                let mut j = open.unwrap();
                while j < n {
                    let b = css.as_bytes()[j];
                    if b == b'{' {
                        depth += 1;
                    } else if b == b'}' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    j += 1;
                }
                i = j + 1;
            } else {
                i = semi.map_or(n, |s| s + 1);
            }
            into.skipped.push(name);
            continue;
        }
        let Some(open) = css[i..].find('{').map(|k| k + i) else { break };
        let close = css[open..].find('}').map(|k| k + open);
        let sel_text = &css[i..open];
        let body = &css[open + 1..close.unwrap_or(n)];
        i = close.map_or(n, |c| c + 1);
        let decls = parse_decls(body);
        for one in sel_text.split(',') {
            match compile(one, &decls) {
                Some(c) => into.rules.push(c),
                None if !one.trim().is_empty() => into.skipped.push(one.trim().chars().take(60).collect()),
                None => {}
            }
        }
    }
}

/// The declarations that apply to an element from the sheets, weakest first (so later ones win when merged).
pub fn sheet_style(sheet: &Sheet, el: &XmlEl) -> Decls {
    let mut hits: Vec<(usize, &CssRule)> = sheet.rules.iter().enumerate().filter(|(_, r)| r.test(el)).collect();
    hits.sort_by(|a, b| a.1.specificity.cmp(&b.1.specificity).then(a.0.cmp(&b.0)));
    let mut out = Decls::default();
    for (_, h) in hits {
        out.assign(&h.decls);
    }
    out
}
