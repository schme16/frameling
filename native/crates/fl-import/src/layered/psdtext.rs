//! A Photoshop type layer as a Frameling text node (`src/import/layered/psdtext.ts`): the words, font, size, colour, spacing, line
//! height and alignment, placed where the first baseline was. A Frameling text shape has one style for all its words and no box, so what
//! the type layer holds beyond that is reported, not lost quietly.

use super::model::TextNode;
use super::psdfonts::ps_font;
use super::psdtype::{Align, PsdTextRun, PsdType};
use fl_geom::js::{hypot, round as js_round};

/// Where the first baseline sits below the top of a paragraph box, as a multiple of the size (Photoshop's cap-height setting).
pub const BASELINE_IN_BOX: f64 = 0.71;

/// What a type layer had that a text shape can't hold, to be counted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextLoss {
    /// Words in different fonts, sizes or colours: the longest style is used for all of them.
    pub mixed: bool,
    pub underline: bool,
    pub strike: bool,
    pub small_caps: bool,
    /// Justified (both edges straight): came in left aligned.
    pub justify: bool,
    /// All capitals: the words were typed out in capitals.
    pub caps: bool,
}

/// Why a type layer has to stay a picture: warped, vertical, on a path. None when it can come in as text.
pub fn picture_reason(t: &PsdType) -> Option<&'static str> {
    if t.warped {
        Some("warped")
    } else if t.vertical {
        Some("vertical")
    } else if t.on_path {
        Some("path")
    } else {
        None
    }
}

/// JavaScript's `\s`.
fn is_space(c: u16) -> bool {
    matches!(c, 9..=13 | 32 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff)
}

fn letters(r: &PsdTextRun) -> usize {
    r.text.iter().filter(|&&c| !is_space(c)).count()
}

fn same_style(a: &PsdTextRun, b: &PsdTextRun) -> bool {
    a.font == b.font && a.size == b.size && a.color == b.color && a.tracking == b.tracking && a.leading == b.leading && a.faux_bold == b.faux_bold && a.faux_italic == b.faux_italic && a.underline == b.underline && a.strike == b.strike && a.caps == b.caps
}

/// The run with the most letters (spaces and line breaks do not count): what the whole text takes its style from.
pub fn dominant_run(runs: &[PsdTextRun]) -> &PsdTextRun {
    let mut best = &runs[0];
    let mut best_n: i64 = -1;
    for r in runs {
        let n = letters(r) as i64;
        if n > best_n {
            best = r;
            best_n = n;
        }
    }
    best
}

pub struct TextBase {
    pub name: String,
    pub hidden: bool,
    pub opacity: f64,
    pub blend: String,
    pub clip: bool,
}

fn round(v: f64, d: f64) -> f64 {
    js_round(v * d) / d
}

pub fn text_node_from(t: &PsdType, base: TextBase) -> (TextNode, TextLoss) {
    let [xx, xy, yx, yy, tx, ty] = t.transform;
    let sx = match hypot(xx, xy) { v if v == 0.0 || v.is_nan() => 1.0, v => v };
    let sy = match hypot(yx, yy) { v if v == 0.0 || v.is_nan() => 1.0, v => v };
    let dom = dominant_run(&t.runs);
    let f = ps_font(if dom.font.is_empty() { "Sans-serif" } else { &dom.font }, dom.faux_bold, dom.faux_italic);
    let size = fl_geom::js::max(1.0, round(dom.size * sy, 10.0));

    let real: Vec<&PsdTextRun> = t.runs.iter().filter(|r| letters(r) > 0).collect();
    let mixed = real.iter().any(|r| !same_style(r, real[0]));
    let loss = TextLoss {
        mixed,
        underline: real.iter().any(|r| r.underline),
        strike: real.iter().any(|r| r.strike),
        small_caps: real.iter().any(|r| r.caps == 1),
        justify: t.align == Align::Justify,
        caps: dom.caps == 2,
    };

    // Where the first baseline starts. Point text sits on its anchor; paragraph text hangs from the top of its box.
    let align: &'static str = match t.align {
        Align::Center => "center",
        Align::Right => "right",
        _ => "left",
    };
    let (mut ax, mut ay) = (0.0, 0.0);
    let mut wrap: Option<f64> = None;
    if let (true, Some([l, top, r, _])) = (t.paragraph, t.box_) {
        ax = if align == "center" { (l + r) / 2.0 } else if align == "right" { r } else { l };
        ay = top + dom.size * BASELINE_IN_BOX;
        // the lines are laid out before the across stretch, so the box is as wide as it is in the layer's own height scale
        wrap = Some(round((r - l) * sy, 10.0));
    }
    let x = tx + xx * ax + yx * ay;
    let y = ty + xy * ax + yy * ay;

    let line_height = match dom.leading { Some(l) => l / dom.size, None => t.auto_leading };
    let text = String::from_utf16_lossy(&t.text);
    let text = if loss.caps { text.to_uppercase() } else { text };
    let rotation = xy.atan2(xx) * 180.0 / std::f64::consts::PI;
    let node = TextNode {
        name: base.name,
        hidden: base.hidden,
        opacity: base.opacity,
        blend: base.blend,
        clip: base.clip,
        locked: false,
        text,
        font: f.family,
        weight: f.weight,
        italic: f.italic,
        size,
        color: dom.color.clone(),
        align,
        line_height: round(line_height, 100.0),
        letter_spacing: round((dom.tracking / 1000.0) * size, 100.0),
        x: round(x, 100.0),
        y: round(y, 100.0),
        rotation: if rotation.abs() > 0.01 { round(rotation, 100.0) } else { 0.0 },
        scale_x: round(sx / sy, 1000.0),
        font_file: dom.font.clone(),
        wrap: wrap.filter(|w| *w != 0.0 && !w.is_nan()),
    };
    (node, loss)
}
