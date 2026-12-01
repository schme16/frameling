//! A small XML reader for SVG files (`src/import/svg/xml.ts`): elements, attributes, text, CDATA, entities. It never fetches anything and
//! never expands entities a file defines itself, so a hostile file can't make it read the disk or grow without end.


#[derive(Clone, Debug, Default, PartialEq)]
pub struct XmlEl {
    pub name: String,
    /// Attributes in the order they were written; a repeat replaces the earlier value.
    pub attrs: Vec<(String, String)>,
    /// Child elements and text, in order.
    pub kids: Vec<Kid>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kid {
    El(XmlEl),
    Text(String),
}

impl XmlEl {
    pub fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }
    fn set_attr(&mut self, k: String, v: String) {
        if let Some(e) = self.attrs.iter_mut().find(|(n, _)| *n == k) {
            e.1 = v;
        } else {
            self.attrs.push((k, v));
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct XmlProblem(pub String);

const MAX_DEPTH: usize = 200;
const MAX_ELEMENTS: usize = 400_000;

fn named(e: &str) -> Option<&'static str> {
    Some(match e {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        _ => return None,
    })
}

fn decode(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '&' {
            // &name; or &#123; or &#x1F;
            let mut j = i + 1;
            while j < chars.len() && (chars[j].is_ascii_alphanumeric() || (j == i + 1 && chars[j] == '#')) {
                j += 1;
            }
            if j < chars.len() && chars[j] == ';' && j > i + 1 {
                let e: String = chars[i + 1..j].iter().collect();
                let rep: Option<String> = if let Some(rest) = e.strip_prefix('#') {
                    let (digits, radix) = match rest.strip_prefix('x') {
                        Some(h) => (h, 16),
                        None => (rest, 10),
                    };
                    let valid = !digits.is_empty() && digits.chars().all(|c| c.is_digit(radix));
                    if valid {
                        // parseInt then a range check: anything too big is dropped.
                        let n = u64::from_str_radix(digits, radix).unwrap_or(u64::MAX);
                        Some(if n > 0 && n <= 0x10ffff { char::from_u32(n as u32).map(String::from).unwrap_or_default() } else { String::new() })
                    } else {
                        None
                    }
                } else if e.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                    named(&e).map(String::from)
                } else {
                    None
                };
                if let Some(r) = rep {
                    out.push_str(&r);
                    i = j + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\n' | '\t' | '\r')
}

/// JavaScript's `\s`.
pub fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn is_name_char(c: char) -> bool {
    !is_js_space(c) && !matches!(c, '=' | '/' | '>' | '"' | '\'' | '<')
}

fn starts(s: &[char], at: usize, p: &str) -> bool {
    let p: Vec<char> = p.chars().collect();
    s.len() >= at + p.len() && s[at..at + p.len()] == p[..]
}

fn find(s: &[char], from: usize, p: &str) -> Option<usize> {
    let p: Vec<char> = p.chars().collect();
    if p.is_empty() {
        return Some(from.min(s.len()));
    }
    (from..s.len().saturating_sub(p.len() - 1)).find(|&i| s[i..i + p.len()] == p[..])
}

fn slice(s: &[char], a: usize, b: usize) -> String {
    s[a.min(s.len())..b.min(s.len())].iter().collect()
}

/// Reads the document and returns its root element. Gives an XmlProblem in plain words.
pub fn parse_xml(input: &str) -> Result<XmlEl, XmlProblem> {
    let s: Vec<char> = input.strip_prefix('\u{feff}').unwrap_or(input).chars().collect();
    let n = s.len();
    let mut i = 0usize;
    // The open elements, root first: each is finished into its parent when its tag closes.
    let mut stack: Vec<XmlEl> = vec![XmlEl { name: "#root".into(), ..Default::default() }];
    let mut count = 0usize;
    let line = |at: usize| s[..at.min(n)].iter().filter(|c| **c == '\n').count() + 1;
    let fail = |what: &str, at: usize| -> XmlProblem { XmlProblem(format!("{what} (near line {}).", line(at))) };

    while i < n {
        let Some(lt) = find(&s, i, "<") else {
            let rest = slice(&s, i, n);
            if !rest.trim().is_empty() {
                stack.last_mut().unwrap().kids.push(Kid::Text(decode(&rest)));
            }
            break;
        };
        if lt > i {
            let text = slice(&s, i, lt);
            if !text.trim().is_empty() || stack.len() > 1 {
                stack.last_mut().unwrap().kids.push(Kid::Text(decode(&text)));
            }
        }
        i = lt;
        if starts(&s, i, "<!--") {
            let Some(end) = find(&s, i + 4, "-->") else { return Err(fail("A comment is never closed", i)) };
            i = end + 3;
        } else if starts(&s, i, "<![CDATA[") {
            let Some(end) = find(&s, i + 9, "]]>") else { return Err(fail("A CDATA section is never closed", i)) };
            stack.last_mut().unwrap().kids.push(Kid::Text(slice(&s, i + 9, end)));
            i = end + 3;
        } else if starts(&s, i, "<?") {
            let Some(end) = find(&s, i + 2, "?>") else { return Err(fail("A processing instruction is never closed", i)) };
            i = end + 2;
        } else if starts(&s, i, "<!") {
            // A doctype, with or without an internal subset in [ ]. Skipped whole: nothing in it is used.
            let mut depth: i64 = 0;
            let mut j = i + 2;
            while j < n {
                let c = s[j];
                if c == '[' {
                    depth += 1;
                } else if c == ']' {
                    depth -= 1;
                } else if c == '>' && depth <= 0 {
                    break;
                } else if c == '"' || c == '\'' {
                    match find(&s, j + 1, &c.to_string()) {
                        Some(e) => j = e,
                        None => break,
                    }
                }
                j += 1;
            }
            if j >= n {
                return Err(fail("The document type line is never closed", i));
            }
            i = j + 1;
        } else if starts(&s, i, "</") {
            let Some(end) = find(&s, i, ">") else { return Err(fail("A closing tag is never finished", i)) };
            let name = slice(&s, i + 2, end).trim().to_string();
            let top_name = stack.last().unwrap().name.clone();
            if stack.len() == 1 || top_name != name {
                let extra = if stack.len() > 1 { format!(" (<{top_name}>)") } else { String::new() };
                return Err(fail(&format!("The tag </{name}> doesn't match what was opened{extra}"), i));
            }
            let done = stack.pop().unwrap();
            stack.last_mut().unwrap().kids.push(Kid::El(done));
            i = end + 1;
        } else {
            // An opening tag.
            let mut j = i + 1;
            let name_start = j;
            while j < n && is_name_char(s[j]) {
                j += 1;
            }
            let name = slice(&s, name_start, j);
            if name.is_empty() {
                return Err(fail("There is a \"<\" that does not start a tag", i));
            }
            let mut el = XmlEl { name: name.clone(), ..Default::default() };
            let mut self_close = false;
            loop {
                while j < n && is_space(s[j]) {
                    j += 1;
                }
                if j >= n {
                    return Err(fail(&format!("The tag <{name}> is never finished"), i));
                }
                if s[j] == '>' {
                    j += 1;
                    break;
                }
                if s[j] == '/' && s.get(j + 1) == Some(&'>') {
                    self_close = true;
                    j += 2;
                    break;
                }
                let a_start = j;
                while j < n && is_name_char(s[j]) {
                    j += 1;
                }
                let an = slice(&s, a_start, j);
                if an.is_empty() {
                    return Err(fail(&format!("The tag <{name}> has something odd in it"), j));
                }
                while j < n && is_space(s[j]) {
                    j += 1;
                }
                if s.get(j) != Some(&'=') {
                    // A bare attribute (not valid XML): keep it empty.
                    el.set_attr(an, String::new());
                    continue;
                }
                j += 1;
                while j < n && is_space(s[j]) {
                    j += 1;
                }
                let q = s.get(j).copied();
                if q != Some('"') && q != Some('\'') {
                    return Err(fail(&format!("The attribute {an} has no quotes round its value"), j));
                }
                let q = q.unwrap();
                let Some(end) = find(&s, j + 1, &q.to_string()) else { return Err(fail(&format!("The attribute {an} is never closed"), j)) };
                el.set_attr(an, decode(&slice(&s, j + 1, end)));
                j = end + 1;
            }
            count += 1;
            if count > MAX_ELEMENTS {
                return Err(fail("The file has too many elements to read", i));
            }
            if self_close {
                stack.last_mut().unwrap().kids.push(Kid::El(el));
            } else {
                if stack.len() > MAX_DEPTH {
                    return Err(fail("The shapes are nested too deeply", i));
                }
                stack.push(el);
            }
            i = j;
        }
    }
    if stack.len() > 1 {
        return Err(fail(&format!("The tag <{}> is never closed", stack.last().unwrap().name), n));
    }
    let root = stack.pop().unwrap();
    root.kids.into_iter().find_map(|k| if let Kid::El(e) = k { Some(e) } else { None }).ok_or_else(|| XmlProblem("There is nothing in that file.".into()))
}

/// The element's name without a namespace prefix when it is the SVG one ("svg:rect" is "rect"); other prefixes stay.
pub fn local_name(el: &XmlEl) -> &str {
    match el.name.find(':') {
        Some(c) if c > 0 && &el.name[..c] == "svg" => &el.name[c + 1..],
        _ => &el.name,
    }
}

pub fn element_kids(el: &XmlEl) -> impl Iterator<Item = &XmlEl> {
    el.kids.iter().filter_map(|k| if let Kid::El(e) = k { Some(e) } else { None })
}

/// All the text inside an element, joined.
pub fn text_of(el: &XmlEl) -> String {
    el.kids.iter().map(|k| match k {
        Kid::Text(t) => t.clone(),
        Kid::El(e) => text_of(e),
    }).collect()
}

