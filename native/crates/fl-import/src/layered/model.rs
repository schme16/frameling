//! What a layered file comes to once it is read: a tree of picture layers and groups, bottom first, plus plain sentences about what it
//! could not carry (`model.ts`). The readers make this; `build` turns it into Frameling layers.

pub const MAX_CANVAS_SIDE: u64 = 16384;
pub const MAX_CANVAS_PIXELS: u64 = 120_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Raster {
    pub name: String,
    pub hidden: bool,
    pub locked: bool,
    /// 0 to 1.
    pub opacity: f64,
    pub blend: String,
    /// Only shows where the layer below has picture.
    pub clip: bool,
    /// Where the pixels sit on the canvas (may hang over the edge; may be negative).
    pub x: i64,
    pub y: i64,
    pub width: usize,
    pub height: usize,
    /// RGBA, straight alpha, width x height. Empty for a layer with nothing on it.
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub hidden: bool,
    pub opacity: f64,
    pub blend: String,
    /// Bottom first.
    pub children: Vec<Node>,
}

/// A text layer that came in as words, not a picture: one font, size, colour, spacing and alignment for the whole text, placed by where
/// its first baseline starts (`TextNode`).
#[derive(Clone, Debug, PartialEq)]
pub struct TextNode {
    pub name: String,
    pub hidden: bool,
    pub opacity: f64,
    pub blend: String,
    pub clip: bool,
    pub locked: bool,
    /// The words, with `\n` between lines.
    pub text: String,
    /// The family to draw in (set to the nearest font here when the file's font is not on this computer).
    pub font: String,
    pub weight: f64,
    pub italic: bool,
    /// Document pixels.
    pub size: f64,
    pub color: String,
    /// "left", "center" or "right".
    pub align: &'static str,
    /// A multiple of the size.
    pub line_height: f64,
    /// Document pixels between letters.
    pub letter_spacing: f64,
    /// Where the first baseline starts (for centred or right text, the middle or the right end), in document pixels.
    pub x: f64,
    pub y: f64,
    /// Degrees.
    pub rotation: f64,
    /// Across stretch relative to the height (1 = none).
    pub scale_x: f64,
    /// The font as the file named it, e.g. "CenturyGothic-Bold".
    pub font_file: String,
    /// Paragraph text: the width of the box it wraps in, document pixels.
    pub wrap: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Layer(Raster),
    Group(Group),
    Text(TextNode),
}

impl Node {
    pub fn name(&self) -> &str {
        match self {
            Node::Layer(l) => &l.name,
            Node::Group(g) => &g.name,
            Node::Text(t) => &t.name,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayeredFile {
    /// "psd", "ora" or "photocraft".
    pub format: &'static str,
    pub width: usize,
    pub height: usize,
    /// Bottom first.
    pub nodes: Vec<Node>,
    /// Things the file had that did not come across, as sentences.
    pub left: Vec<String>,
    /// Good to know, not a loss.
    pub info: Vec<String>,
}

type Label = Box<dyn Fn(usize, &[String]) -> String>;

/// Counts of things left out by name, turned into sentences at the end so each appears once.
#[derive(Default)]
pub struct Leftovers {
    items: Vec<(String, Label, usize, Vec<String>)>,
}

impl Leftovers {
    pub fn add(&mut self, key: &str, label: impl Fn(usize, &[String]) -> String + 'static, name: &str) {
        let at = match self.items.iter().position(|i| i.0 == key) {
            Some(i) => i,
            None => {
                self.items.push((key.to_string(), Box::new(label), 0, Vec::new()));
                self.items.len() - 1
            }
        };
        let e = &mut self.items[at];
        e.2 += 1;
        if !name.is_empty() && e.3.len() < 3 {
            e.3.push(name.to_string());
        }
    }
    pub fn sentences(&self) -> Vec<String> {
        self.items.iter().map(|e| (e.1)(e.2, &e.3)).collect()
    }
}

pub fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// `plural` with its own many form.
pub fn plural_as(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Names for a sentence: "Title" or "Title, Hero and 2 more".
pub fn names_of(names: &[String], n: usize) -> String {
    let quoted: Vec<String> = names.iter().map(|x| format!("\"{x}\"")).collect();
    if n > names.len() { format!("{} and {} more", quoted.join(", "), n - names.len()) } else { quoted.join(", ") }
}
