//! Parts of a text with a look of their own: a word in another font, a bigger first letter. A text keeps its one look (font, size, weight)
//! and a short list of the stretches that differ from it, each with only what differs, so text without any is exactly what it was before.
//!
//! In the file: `parts: [{ "from": 0, "to": 5, "font": "Inter", "size": 72 }]`. On a vector text positions count letters as `edit` does
//! (a line break is one); on pixel text they count characters, as its caret does. Both only need how many there are.

use serde_json::{json, Map, Value};

/// What a stretch has of its own. None is "as the rest of the text".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub font: Option<String>,
    pub size: Option<f64>,
    /// 100 to 900 (vector text).
    pub weight: Option<f64>,
    pub italic: Option<bool>,
    /// Pixel text: how many times bigger a built-in font is drawn, and bold.
    pub scale: Option<f64>,
    pub bold: Option<bool>,
    /// Its own colour, as `#rrggbb` (or `#rrggbbaa`).
    pub color: Option<String>,
    /// How wide a face of the family, in percent (100 is normal; vector text).
    pub stretch: Option<f64>,
}

impl Look {
    pub fn is_plain(&self) -> bool {
        *self == Look::default()
    }

    /// This look with what `over` sets put on top.
    pub fn and(&self, over: &Look) -> Look {
        Look {
            font: over.font.clone().or_else(|| self.font.clone()),
            size: over.size.or(self.size),
            weight: over.weight.or(self.weight),
            italic: over.italic.or(self.italic),
            scale: over.scale.or(self.scale),
            bold: over.bold.or(self.bold),
            color: over.color.clone().or_else(|| self.color.clone()),
            stretch: over.stretch.or(self.stretch),
        }
    }

    /// This look without the things `of` sets.
    pub fn without(&self, of: &Look) -> Look {
        Look {
            font: self.font.clone().filter(|_| of.font.is_none()),
            size: self.size.filter(|_| of.size.is_none()),
            weight: self.weight.filter(|_| of.weight.is_none()),
            italic: self.italic.filter(|_| of.italic.is_none()),
            scale: self.scale.filter(|_| of.scale.is_none()),
            bold: self.bold.filter(|_| of.bold.is_none()),
            color: self.color.clone().filter(|_| of.color.is_none()),
            stretch: self.stretch.filter(|_| of.stretch.is_none()),
        }
    }

    fn from_json(v: &Value) -> Look {
        let n = |k: &str| v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite() && *x > 0.0);
        let b = |k: &str| v.get(k).and_then(Value::as_bool);
        Look { font: v.get("font").and_then(Value::as_str).filter(|f| !f.trim().is_empty()).map(String::from), size: n("size"), weight: n("weight"), italic: b("italic"), scale: n("scale"), bold: b("bold"), color: v.get("color").and_then(Value::as_str).filter(|c| c.starts_with('#')).map(String::from), stretch: n("stretch") }
    }

    fn put(&self, o: &mut Map<String, Value>) {
        let mut set = |k: &str, v: Option<Value>| {
            if let Some(v) = v {
                o.insert(k.into(), v);
            }
        };
        set("font", self.font.clone().map(Value::String));
        set("size", self.size.map(fl_doc::jv::num));
        set("weight", self.weight.map(fl_doc::jv::num));
        set("italic", self.italic.map(Value::Bool));
        set("scale", self.scale.map(fl_doc::jv::num));
        set("bold", self.bold.map(Value::Bool));
        set("color", self.color.clone().map(Value::String));
        set("stretch", self.stretch.map(fl_doc::jv::num));
    }
}

/// A stretch of the text (`from` up to but not including `to`) and its look.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub from: usize,
    pub to: usize,
    pub look: Look,
}

/// The `parts` of a text as the file keeps them, in order. Anything odd (empty, overlapping, nothing of its own) is left out.
pub fn read(v: Option<&Value>) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    for p in v.and_then(Value::as_array).into_iter().flatten() {
        let at = |k: &str| p.get(k).and_then(Value::as_f64).filter(|x| *x >= 0.0).map(|x| x as usize);
        let (Some(from), Some(to)) = (at("from"), at("to")) else { continue };
        let look = Look::from_json(p);
        if from < to && !look.is_plain() && out.last().is_none_or(|l| l.to <= from) {
            out.push(Part { from, to, look });
        }
    }
    out
}

pub fn to_json(parts: &[Part]) -> Value {
    Value::Array(
        parts
            .iter()
            .map(|p| {
                let Value::Object(mut o) = json!({ "from": p.from, "to": p.to }) else { unreachable!() };
                p.look.put(&mut o);
                Value::Object(o)
            })
            .collect(),
    )
}

/// The look at one position (plain when no part covers it).
pub fn at(parts: &[Part], i: usize) -> Look {
    parts.iter().find(|p| p.from <= i && i < p.to).map(|p| p.look.clone()).unwrap_or_default()
}

/// One look for each of the text's `n` letters.
fn spread(parts: &[Part], n: usize) -> Vec<Look> {
    let mut all = vec![Look::default(); n];
    for p in parts {
        for l in all.iter_mut().take(p.to.min(n)).skip(p.from) {
            *l = p.look.clone();
        }
    }
    all
}

/// Back from a look for each letter to the stretches that differ.
fn gather(all: &[Look]) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    for (i, l) in all.iter().enumerate() {
        if l.is_plain() {
            continue;
        }
        match out.last_mut() {
            Some(p) if p.to == i && p.look == *l => p.to = i + 1,
            _ => out.push(Part { from: i, to: i + 1, look: l.clone() }),
        }
    }
    out
}

/// Gives the letters from `a` to `b` what `look` sets, in a text of `n` letters whose own look is `base`: a stretch set back to what the
/// rest of the text has is no longer a part.
pub fn set(parts: &[Part], n: usize, a: usize, b: usize, look: &Look, base: &Look) -> Vec<Part> {
    let mut all = spread(parts, n);
    let same = Look {
        font: look.font.clone().filter(|f| base.font.as_ref().is_some_and(|g| g.eq_ignore_ascii_case(f))),
        size: look.size.filter(|_| look.size == base.size),
        weight: look.weight.filter(|_| look.weight == base.weight),
        italic: look.italic.filter(|_| look.italic == base.italic),
        scale: look.scale.filter(|_| look.scale == base.scale),
        bold: look.bold.filter(|_| look.bold == base.bold),
        color: look.color.clone().filter(|c| base.color.as_ref().is_some_and(|d| d.eq_ignore_ascii_case(c))),
        stretch: look.stretch.filter(|_| look.stretch == base.stretch),
    };
    for l in all.iter_mut().take(a.max(b).min(n)).skip(a.min(b)) {
        *l = l.and(look).without(&same);
    }
    gather(&all)
}

/// The parts once the whole text takes what `look` sets: no stretch keeps one of those for itself.
pub fn cleared(parts: &[Part], look: &Look) -> Vec<Part> {
    let mut out: Vec<Part> = Vec::new();
    for p in parts {
        let look = p.look.without(look);
        match out.last_mut() {
            _ if look.is_plain() => {}
            Some(l) if l.to == p.from && l.look == look => l.to = p.to,
            _ => out.push(Part { look, ..p.clone() }),
        }
    }
    out
}

/// The parts after the letters from `a` to `b` of a text of `n` are replaced by `put` new ones. What is typed looks like the first letter it
/// takes the place of, or like the letter before the caret (the first one, at the very start).
pub fn replaced(parts: &[Part], n: usize, a: usize, b: usize, put: usize) -> Vec<Part> {
    if parts.is_empty() {
        return Vec::new();
    }
    let (a, b) = (a.min(b).min(n), a.max(b).min(n));
    let mut all = spread(parts, n);
    let like = if a < b { all.get(a) } else { all.get(a.saturating_sub(1)) }.cloned().unwrap_or_default();
    all.splice(a..b, std::iter::repeat_n(like, put));
    gather(&all)
}

/// The stretches from `a` to `b` that each have one look, in order, as (from, to, look).
pub fn runs(parts: &[Part], a: usize, b: usize) -> Vec<(usize, usize, Look)> {
    let mut out = Vec::new();
    let mut i = a;
    for p in parts.iter().filter(|p| p.to > a && p.from < b) {
        if p.from > i {
            out.push((i, p.from, Look::default()));
        }
        let (f, t) = (p.from.max(a), p.to.min(b));
        out.push((f, t, p.look.clone()));
        i = t;
    }
    if i < b {
        out.push((i, b, Look::default()));
    }
    out
}

// ---------------------------------------------------------------- on a vector text shape

/// The parts of a vector text shape.
pub fn of_shape(sh: &Value) -> Vec<Part> {
    read(sh.get("parts"))
}

/// Puts parts on a vector text shape (or pixel text's JSON), taking the field away when there are none.
pub fn put_on(sh: &mut Value, parts: &[Part]) {
    let Some(o) = sh.as_object_mut() else { return };
    if parts.is_empty() {
        o.shift_remove("parts");
    } else {
        o.insert("parts".into(), to_json(parts));
    }
}

/// A vector text's own look, as the parts are measured against it.
pub fn base_of(sh: &Value) -> Look {
    let st = crate::style::TextStyle::from_value(sh);
    let color = sh.get("color").and_then(Value::as_str).map(String::from);
    Look { font: Some(st.font), size: Some(st.size), weight: Some(st.weight), italic: Some(st.italic), scale: None, bold: None, color, stretch: Some(st.stretch) }
}

/// Changes the look of a vector text: the letters from `a` to `b` when some are given, else all of it.
pub fn change(sh: &mut Value, range: Option<(usize, usize)>, look: &Look) {
    let parts = of_shape(sh);
    match range {
        Some((a, b)) => {
            let n = crate::edit::len(sh.get("text").and_then(Value::as_str).unwrap_or(""));
            let next = set(&parts, n, a, b, look, &base_of(sh));
            put_on(sh, &next);
        }
        None => {
            if !parts.is_empty() {
                put_on(sh, &cleared(&parts, look));
            }
            if let Some(o) = sh.as_object_mut() {
                look.put(o);
                if look.italic == Some(false) {
                    o.shift_remove("italic");
                }
                if look.stretch == Some(100.0) {
                    o.shift_remove("stretch");
                }
            }
        }
    }
}

/// The look of the letters from `a` to `b` (all of them without a range) with every field filled in from the first one, and which fields
/// differ along the way.
pub fn shown(parts: &[Part], base: &Look, n: usize, range: Option<(usize, usize)>) -> (Look, Mixed) {
    let (a, b) = range.unwrap_or((0, n));
    let all: Vec<Look> = runs(parts, a.min(b), a.max(b).min(n)).into_iter().map(|(_, _, l)| base.and(&l)).collect();
    let Some(first) = all.first().cloned() else { return (base.clone(), Mixed::default()) };
    let mixed = Mixed {
        font: all.iter().any(|l| l.font != first.font),
        size: all.iter().any(|l| l.size != first.size || l.scale != first.scale),
        weight: all.iter().any(|l| l.weight != first.weight || l.bold != first.bold),
    };
    (first, mixed)
}

/// Which things the letters don't all share.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mixed {
    pub font: bool,
    pub size: bool,
    pub weight: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font(f: &str) -> Look {
        Look { font: Some(f.into()), ..Default::default() }
    }
    fn size(s: f64) -> Look {
        Look { size: Some(s), ..Default::default() }
    }
    fn base() -> Look {
        Look { font: Some("Nunito".into()), size: Some(48.0), weight: Some(400.0), italic: Some(false), ..Default::default() }
    }

    #[test]
    fn a_stretch_is_set_split_joined_and_set_back() {
        let p = set(&[], 10, 2, 8, &font("Inter"), &base());
        assert_eq!(p, vec![Part { from: 2, to: 8, look: font("Inter") }]);
        let q = set(&p, 10, 6, 4, &size(90.0), &base());
        assert_eq!(q.iter().map(|p| (p.from, p.to)).collect::<Vec<_>>(), vec![(2, 4), (4, 6), (6, 8)]);
        assert_eq!(q[1].look, font("Inter").and(&size(90.0)), "a new size keeps the font it had");
        let back = set(&q, 10, 0, 10, &size(48.0), &base());
        assert_eq!(back, p, "the size of the rest is no size of its own");
        assert!(set(&back, 10, 0, 10, &font("nunito"), &base()).is_empty());
    }

    #[test]
    fn typing_moves_the_parts_along_and_takes_the_look_it_lands_in() {
        let p = vec![Part { from: 2, to: 5, look: font("Inter") }];
        let span = |v: Vec<Part>| v.iter().map(|p| (p.from, p.to)).collect::<Vec<_>>();
        assert_eq!(span(replaced(&p, 8, 0, 0, 3)), vec![(5, 8)], "before it");
        assert_eq!(span(replaced(&p, 8, 3, 3, 2)), vec![(2, 7)], "inside it");
        assert_eq!(span(replaced(&p, 8, 5, 5, 1)), vec![(2, 6)], "at its end it carries on");
        assert_eq!(span(replaced(&p, 8, 2, 2, 1)), vec![(3, 6)], "at its start it is the letter before that counts");
        assert_eq!(span(replaced(&p, 8, 2, 5, 1)), vec![(2, 3)], "typed over, it keeps the look");
        assert_eq!(span(replaced(&p, 8, 1, 6, 0)), Vec::<(usize, usize)>::new());
    }

    #[test]
    fn the_whole_text_takes_a_change_and_the_parts_give_theirs_up() {
        let mut sh = json!({"type": "text", "text": "Hello there", "font": "Nunito", "size": 48, "weight": 400});
        change(&mut sh, Some((0, 5)), &font("Inter"));
        change(&mut sh, Some((0, 1)), &size(90.0));
        assert_eq!(of_shape(&sh).len(), 2);
        assert_eq!(sh["font"], "Nunito", "the rest keeps its font");
        change(&mut sh, None, &size(30.0));
        assert_eq!((sh["size"].as_f64(), of_shape(&sh)), (Some(30.0), vec![Part { from: 0, to: 5, look: font("Inter") }]));
        change(&mut sh, None, &font("Open Sans"));
        assert!(sh.get("parts").is_none() && sh["font"] == "Open Sans");
    }

    #[test]
    fn what_is_shown_is_the_first_letter_and_whether_they_differ() {
        let p = vec![Part { from: 0, to: 2, look: size(90.0) }];
        let (l, m) = shown(&p, &base(), 5, None);
        assert_eq!((l.size, m.size, m.font), (Some(90.0), true, false));
        assert_eq!(shown(&p, &base(), 5, Some((2, 5))), (base(), Mixed::default()));
    }

    #[test]
    fn odd_parts_in_a_file_are_left_out_and_good_ones_come_back_the_same() {
        let v = json!([{"from": 0, "to": 2, "size": 20}, {"from": 1, "to": 3, "size": 9}, {"from": 4, "to": 4, "size": 9}, {"from": 5, "to": 6}, "x", {"from": 6, "to": 9, "font": "Inter", "italic": true}]);
        let p = read(Some(&v));
        assert_eq!(p.iter().map(|p| (p.from, p.to)).collect::<Vec<_>>(), vec![(0, 2), (6, 9)]);
        assert_eq!(read(Some(&to_json(&p))), p);
    }

    #[test]
    fn highlighted_words_keep_a_colour_of_their_own() {
        let base = Look { color: Some("#000000".into()), ..Default::default() };
        let red = Look { color: Some("#ff0000".into()), ..Default::default() };
        let p = set(&[], 10, 2, 5, &red, &base);
        assert_eq!(p, vec![Part { from: 2, to: 5, look: red.clone() }]);
        // Written and read back with the rest of a part's look.
        assert_eq!(read(Some(&to_json(&p))), p);
        // Set back to the text's own colour, it is no longer a part.
        assert!(set(&p, 10, 0, 10, &base, &base).is_empty());
        // Colouring all of it takes the colour from every word.
        assert!(cleared(&p, &red).is_empty());
        let mut sh = json!({"text": "Hello there", "color": "#000000", "parts": to_json(&p)});
        change(&mut sh, None, &Look { color: Some("#00ff00".into()), ..Default::default() });
        assert_eq!(sh["color"], json!("#00ff00"));
        assert!(sh.get("parts").is_none(), "{sh}");
    }
}
