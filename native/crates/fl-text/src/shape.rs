//! Shaping: a run of text in a font becomes glyphs with places and a width. This is what the browser's `measureText` and
//! `fillText` do for today's text (`canvasMeasure` in `src/text/draw.ts`), done by parley.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use parley::style::{FontFamily, FontStyle, FontWeight, StyleProperty};
use parley::FontData;

use crate::fonts::{family_css, is_bundled, is_shipped, with_ctx};

/// What a run is shaped in: the canvas's `font` string, as parts.
#[derive(Debug, Clone, PartialEq)]
pub struct FontSpec {
    /// The font name as saved in the file.
    pub font: String,
    pub size: f64,
    /// 100 to 900.
    pub weight: f64,
    pub italic: bool,
    /// How wide a face of the family: 100 is normal, 75 condensed, 125 expanded (CSS `font-stretch`).
    pub stretch: f64,
}

impl FontSpec {
    /// The canvas `font` string (`cssFont`): the weight is rounded and kept between 100 and 900, the size at least 0.1.
    pub fn css(&self) -> String {
        format!("{}{} {}px {}", if self.italic { "italic " } else { "" }, self.weight_css(), fl_geom::js::num_to_string(self.size.max(0.1)), family_css(&self.font))
    }

    pub fn weight_css(&self) -> i64 {
        let w = if self.weight.is_finite() { self.weight } else { 100.0 };
        fl_geom::js::round(w.clamp(100.0, 900.0)) as i64
    }

    /// What a cache of shapes or outlines in this font is keyed by: the `font` string and the width, which that string leaves out.
    pub fn cache_key(&self) -> String {
        if self.stretch.is_finite() && self.stretch != 100.0 { format!("{} @{}", self.css(), self.stretch) } else { self.css() }
    }

    fn key(&self) -> String {
        format!("{}|{}|{}|{}|{}", self.font.to_lowercase(), self.size.max(0.1), self.weight_css(), self.italic as u8, self.stretch)
    }
}

/// One font a run is drawn in: its bytes, the variable-font position and how much to lean it when it has no italic of its own.
#[derive(Clone)]
pub struct Face {
    pub font: FontData,
    /// Normalised axis values (the weight, for the variable fonts).
    pub coords: Vec<i16>,
    /// How far the letters are sheared for an italic the font lacks (x moves by `-skew` times the height above the baseline).
    pub skew: f32,
    pub embolden: bool,
}

/// A glyph of a shaped run: which font, which glyph, where its origin sits on the run's baseline.
#[derive(Clone)]
pub struct PlacedGlyph {
    pub face: usize,
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

/// A shaped single line.
#[derive(Clone, Default)]
pub struct Shaped {
    pub width: f64,
    pub faces: Vec<Arc<Face>>,
    pub glyphs: Vec<PlacedGlyph>,
}

/// Shapes one line (no newlines) in a font.
pub fn shape_line(text: &str, spec: &FontSpec) -> Shaped {
    if text.is_empty() {
        return Shaped::default();
    }
    let css = family_css(&spec.font);
    let size = spec.size.max(0.1) as f32;
    with_ctx(|cx| {
        // A letter the shipped fonts lack is drawn in a system font that a browser picks at regular weight whatever was asked
        // for (and leans or thickens it itself), so those stretches are shaped at 400 on a second go.
        let mut regular: Vec<std::ops::Range<usize>> = Vec::new();
        for pass in 0..2 {
            let mut b = cx.layout.ranged_builder(&mut cx.font, text, 1.0, true);
            b.push_default(StyleProperty::FontFamily(FontFamily::Source(css.clone().into())));
            b.push_default(StyleProperty::FontSize(size));
            b.push_default(StyleProperty::FontWeight(FontWeight::new(spec.weight_css() as f32)));
            b.push_default(StyleProperty::FontStyle(if spec.italic { FontStyle::Italic } else { FontStyle::Normal }));
            if spec.stretch.is_finite() && spec.stretch != 100.0 {
                b.push_default(StyleProperty::FontWidth(parley::style::FontWidth::from_percentage(spec.stretch.clamp(50.0, 200.0) as f32)));
            }
            // Emoji come from the emoji font first, as a browser does, even where the text's own font has a plain outline of its own.
            let emoji = crate::emoji::emoji_ranges(text);
            let with_emoji = format!("{}, {css}", crate::emoji::EMOJI_FAMILIES);
            for r in &emoji {
                b.push(StyleProperty::FontFamily(FontFamily::Source(with_emoji.clone().into())), r.clone());
            }
            if pass == 1 {
                for r in &regular {
                    b.push(StyleProperty::FontWeight(FontWeight::new(400.0)), r.clone());
                }
            }
            let mut layout = b.build(text);
            layout.break_all_lines(None);
            if pass == 0 && is_shipped(&spec.font) && spec.weight_css() != 400 {
                for line in layout.lines() {
                    for item in line.items() {
                        let parley::PositionedLayoutItem::GlyphRun(run) = item else { continue };
                        let r = run.run();
                        if !is_bundled(r.font().data.as_ref()) {
                            regular.push(r.text_range());
                        }
                    }
                }
                if !regular.is_empty() {
                    continue;
                }
            }
            return collect(&layout, if spec.weight_css() >= 600 { &regular } else { &[] });
        }
        unreachable!()
    })
}

/// `thin` is the stretches shaped at regular weight in place of the bold that was asked for: a browser thickens those itself.
fn collect(layout: &parley::Layout<()>, thin: &[std::ops::Range<usize>]) -> Shaped {
    let mut out = Shaped { width: 0.0, ..Default::default() };
    let mut ids: HashMap<(u64, u32, Vec<i16>, bool), usize> = HashMap::new();
    for line in layout.lines() {
        out.width += line.metrics().advance as f64;
        for item in line.items() {
            let parley::PositionedLayoutItem::GlyphRun(run) = item else { continue };
            let r = run.run();
            let font = r.font();
            let tr = r.text_range();
            let thick = thin.iter().any(|g| g.start <= tr.start && tr.end <= g.end);
            let key = (font.data.id(), font.index, r.normalized_coords().to_vec(), thick);
            let face = *ids.entry(key).or_insert_with(|| {
                let syn = r.synthesis();
                out.faces.push(Arc::new(Face {
                    font: font.clone(),
                    coords: r.normalized_coords().to_vec(),
                    skew: syn.skew().map(|d| d.to_radians().tan()).unwrap_or(0.0),
                    embolden: syn.embolden() || thick,
                }));
                out.faces.len() - 1
            });
            for g in run.positioned_glyphs() {
                out.glyphs.push(PlacedGlyph { face, id: g.id, x: g.x, y: g.y - run.baseline() });
            }
        }
    }
    out
}

thread_local! {
    static WIDTHS: RefCell<HashMap<String, f64>> = RefCell::new(HashMap::new());
}

/// The width of a run of text in a font (`canvasMeasure`): cached by font and text.
pub fn measure(text: &str, spec: &FontSpec) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    let key = format!("{}\u{0}{}", spec.key(), text);
    if let Some(w) = WIDTHS.with(|c| c.borrow().get(&key).copied()) {
        return w;
    }
    let w = shape_line(text, spec).width;
    WIDTHS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 20_000 {
            c.clear();
        }
        c.insert(key, w);
    });
    w
}

/// Forget measured widths (fonts changed under us).
pub fn forget_measures() {
    WIDTHS.with(|c| c.borrow_mut().clear());
}
