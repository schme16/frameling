//! What a font needs besides its drawings: its name, its lines, its spacing. Kept in the document as `ext.font`, the place the format has for
//! a feature's own data, so a Frameling without the font maker keeps it untouched.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub const KEY: &str = "font";

/// One character's own spacing, in art pixels on top of the font's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Letter {
    pub before: i32,
    pub after: i32,
}

/// Two characters that sit closer together (or further apart) than the rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    pub first: char,
    pub second: char,
    pub by: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FontInfo {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub designer: String,
    /// "ofl" (the SIL Open Font Licence), or the person's own words.
    pub licence: String,
    /// Art pixels from the top of an artboard down to the line the letters stand on.
    pub baseline: i32,
    /// How tall the capitals and the small letters are, up from the baseline.
    pub cap: i32,
    pub x: i32,
    /// Empty rows between one line of text and the next.
    pub line_gap: i32,
    /// Empty columns after each letter.
    pub spacing: i32,
    /// How wide a space is.
    pub space: i32,
    /// Every letter takes the same width, and stands where it was drawn in it (a monospaced font).
    pub mono: bool,
    pub letters: BTreeMap<char, Letter>,
    pub pairs: Vec<Pair>,
}

const FAR: i64 = 512;

impl FontInfo {
    /// What suits artboards this many art pixels tall.
    pub fn for_height(height: i32) -> FontInfo {
        let h = height.max(4) as f64;
        let part = |k: f64| (h * k).round() as i32;
        FontInfo {
            family: "My font".into(),
            bold: false,
            italic: false,
            designer: String::new(),
            licence: String::new(),
            baseline: part(0.75),
            cap: part(0.625),
            x: part(0.4375),
            line_gap: 0,
            spacing: 1.max(part(0.0625)),
            space: 2.max(part(0.25)),
            mono: false,
            letters: BTreeMap::new(),
            pairs: Vec::new(),
        }
    }

    pub fn is_font(doc: &Value) -> bool {
        doc.get("ext").and_then(|e| e.get(KEY)).is_some_and(Value::is_object)
    }

    /// The document's font, if it is one. Anything odd in it falls back to what suits the artboards.
    pub fn read(doc: &Value) -> Option<FontInfo> {
        let o = doc.get("ext")?.get(KEY)?.as_object()?;
        let mut f = FontInfo::for_height(crate::glyphs::board_pixels(doc).1 as i32);
        let text = |k: &str, was: &str| o.get(k).and_then(Value::as_str).map(|s| s.chars().take(400).collect()).unwrap_or_else(|| was.to_string());
        let whole = |v: Option<&Value>, was: i32, lo: i64| v.and_then(Value::as_f64).filter(|n| n.is_finite()).map(|n| (n.round() as i64).clamp(lo, FAR) as i32).unwrap_or(was);
        let on = |k: &str| o.get(k).and_then(Value::as_bool).unwrap_or(false);
        (f.family, f.designer, f.licence) = (text("family", &f.family), text("designer", ""), text("licence", ""));
        (f.bold, f.italic, f.mono) = (on("bold"), on("italic"), on("mono"));
        f.baseline = whole(o.get("baseline"), f.baseline, 1);
        f.cap = whole(o.get("cap"), f.cap, 0);
        f.x = whole(o.get("x"), f.x, 0);
        f.line_gap = whole(o.get("lineGap"), f.line_gap, 0);
        f.spacing = whole(o.get("spacing"), f.spacing, -FAR);
        f.space = whole(o.get("space"), f.space, 0);
        let one = |v: Option<&Value>| v.and_then(Value::as_str).and_then(|s| { let mut c = s.chars(); c.next().filter(|_| c.next().is_none()) });
        for (k, v) in o.get("letters").and_then(Value::as_object).into_iter().flatten() {
            let mut c = k.chars();
            if let (Some(ch), None) = (c.next(), c.next()) {
                let l = Letter { before: whole(v.get("before"), 0, -FAR), after: whole(v.get("after"), 0, -FAR) };
                if l != Letter::default() {
                    f.letters.insert(ch, l);
                }
            }
        }
        for p in o.get("pairs").and_then(Value::as_array).into_iter().flatten() {
            if let (Some(first), Some(second)) = (one(p.get(0)), one(p.get(1))) {
                f.set_pair(first, second, whole(p.get(2), 0, -FAR));
            }
        }
        Some(f)
    }

    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("v".into(), json!(1));
        o.insert("family".into(), json!(self.family));
        for (k, s) in [("designer", &self.designer), ("licence", &self.licence)] {
            if !s.is_empty() {
                o.insert(k.into(), json!(s));
            }
        }
        for (k, on) in [("bold", self.bold), ("italic", self.italic), ("mono", self.mono)] {
            if on {
                o.insert(k.into(), json!(true));
            }
        }
        for (k, n) in [("baseline", self.baseline), ("cap", self.cap), ("x", self.x), ("lineGap", self.line_gap), ("spacing", self.spacing), ("space", self.space)] {
            o.insert(k.into(), json!(n));
        }
        if !self.letters.is_empty() {
            o.insert("letters".into(), Value::Object(self.letters.iter().map(|(c, l)| (c.to_string(), json!({"before": l.before, "after": l.after}))).collect()));
        }
        if !self.pairs.is_empty() {
            o.insert("pairs".into(), self.pairs.iter().map(|p| json!([p.first.to_string(), p.second.to_string(), p.by])).collect());
        }
        Value::Object(o)
    }

    /// Puts it in the document, leaving other features' data alone.
    pub fn write(&self, doc: &mut Value) {
        let Some(d) = doc.as_object_mut() else { return };
        let ext = d.entry("ext").or_insert_with(|| json!({}));
        if !ext.is_object() {
            *ext = json!({});
        }
        ext[KEY] = self.to_json();
    }

    pub fn set_letter(&mut self, c: char, l: Letter) {
        if l == Letter::default() {
            self.letters.remove(&c);
        } else {
            self.letters.insert(c, l);
        }
    }

    /// Sets how far a pair moves; 0 forgets it.
    pub fn set_pair(&mut self, first: char, second: char, by: i32) {
        let at = self.pairs.iter().position(|p| p.first == first && p.second == second);
        match (at, by) {
            (Some(i), 0) => drop(self.pairs.remove(i)),
            (Some(i), _) => self.pairs[i].by = by,
            (None, 0) => {}
            (None, _) => self.pairs.push(Pair { first, second, by }),
        }
    }

    pub fn pair(&self, first: char, second: char) -> i32 {
        self.pairs.iter().find(|p| p.first == first && p.second == second).map_or(0, |p| p.by)
    }

    pub fn style(&self) -> &'static str {
        match (self.bold, self.italic) {
            (false, false) => "Regular",
            (true, false) => "Bold",
            (false, true) => "Italic",
            (true, true) => "Bold Italic",
        }
    }

    /// The name, or a stand-in when it was left empty.
    pub fn family(&self) -> &str {
        let t = self.family.trim();
        if t.is_empty() { "My font" } else { t }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_kept_in_the_document_and_read_back() {
        let mut f = FontInfo::for_height(16);
        assert_eq!((f.baseline, f.cap, f.x, f.spacing, f.space), (12, 10, 7, 1, 4));
        (f.family, f.bold, f.mono, f.designer) = ("Chunky \"8\"".into(), true, true, "Me".into());
        f.set_letter('j', Letter { before: -1, after: 0 });
        f.set_pair('A', 'V', -1);
        f.set_pair('T', 'o', -2);
        let mut doc = json!({"ext": {"lipsync": {"used": true}}});
        f.write(&mut doc);
        assert_eq!(doc["ext"]["lipsync"]["used"], true, "another feature's data stays");
        assert_eq!(FontInfo::read(&doc), Some(f.clone()));
        f.set_pair('A', 'V', 0);
        f.set_letter('j', Letter::default());
        assert_eq!((f.pairs.len(), f.letters.len()), (1, 0), "nought forgets it");
    }

    #[test]
    fn odd_values_fall_back() {
        let doc = json!({"ext": {"font": {"baseline": "low", "spacing": 1e300, "letters": {"ab": {"before": 1}, "c": 4}, "pairs": [["A"], 3, ["A", "V", -1], ["A", "V", -2]]}}});
        let f = FontInfo::read(&doc).unwrap();
        assert_eq!((f.spacing, f.letters.len(), f.pairs.len(), f.pair('A', 'V')), (FAR as i32, 0, 1, -2));
        assert_eq!(FontInfo::read(&json!({"ext": {}})), None);
    }
}
