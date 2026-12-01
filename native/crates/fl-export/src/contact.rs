//! A contact sheet: every frame as a small picture on one page, with its number under it, for a review or a quick look at the whole
//! animation (`src/export/contact.ts` and `formats/contact.ts`). The layout is plain maths, the same as today's; the page's words
//! are set in the font the app already carries, so they differ a little from the system font today's page uses.

use crate::settings::ExportSettings;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use fl_doc::jv::f_or;
use fl_render::golden::Image;
use serde_json::Value;

/// The longest side of each small picture, for `small`, `medium` and `large`.
pub fn contact_side(size: &str) -> f64 {
    match size {
        "small" => 160.0,
        "large" => 360.0,
        _ => 240.0,
    }
}

pub fn size_of(s: &ExportSettings) -> &'static str {
    match s.contact_size.as_deref() {
        Some("small") => "small",
        Some("large") => "large",
        _ => "medium",
    }
}

pub fn labels_of(s: &ExportSettings) -> bool {
    s.contact_labels != Some(false)
}

pub fn dark_of(s: &ExportSettings) -> bool {
    s.contact_page.as_deref() == Some("dark")
}

pub fn columns_of(s: &ExportSettings) -> u32 {
    match s.contact_columns {
        Some(c) if c >= 1.0 => (crate::clip_play::js_round(c)).clamp(1.0, 60.0) as u32,
        _ => 0,
    }
}

pub const MARGIN: u32 = 24;
pub const GAP: u32 = 16;
pub const LABEL: u32 = 24;
pub const HEADER: u32 = 84;

/// The small picture's size: the drawing scaled so its longest side is `side`.
pub fn thumb_size(w: f64, h: f64, side: f64) -> (u32, u32) {
    let k = side / w.max(h);
    ((crate::clip_play::js_round(w * k)).max(1.0) as u32, (crate::clip_play::js_round(h * k)).max(1.0) as u32)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub columns: u32,
    pub rows: u32,
    pub width: u32,
    pub height: u32,
    /// Top left of every small picture.
    pub cells: Vec<(u32, u32)>,
    pub cell_w: u32,
    pub cell_h: u32,
    pub label_h: u32,
}

fn size_for(count: u32, cell_w: u32, cell_h: u32, labels: bool, columns: u32) -> (u32, u32, u32, u32) {
    let label_h = if labels { LABEL } else { 0 };
    let rows = count.div_ceil(columns);
    let width = MARGIN * 2 + columns * cell_w + (columns - 1) * GAP;
    let height = HEADER + MARGIN + rows * (cell_h + label_h) + (rows - 1) * GAP;
    (width, height, rows, label_h)
}

/// How many columns make the page closest to the shape of a sheet of paper lying on its side (about 1.4 wide for 1 high).
pub fn auto_columns(count: u32, cell_w: u32, cell_h: u32, labels: bool) -> u32 {
    let (mut best, mut best_score) = (1, f64::INFINITY);
    for c in 1..=count.min(40).max(1) {
        let (w, h, _, _) = size_for(count, cell_w, cell_h, labels, c);
        let score = (w as f64 / h as f64 / 1.4).ln().abs();
        if score < best_score - 1e-9 {
            best = c;
            best_score = score;
        }
    }
    best
}

pub fn contact_layout(count: usize, cell_w: u32, cell_h: u32, columns: u32, labels: bool) -> Layout {
    let count = count.max(1) as u32;
    let columns = count.min(if columns >= 1 { columns } else { auto_columns(count, cell_w, cell_h, labels) });
    let (width, height, rows, label_h) = size_for(count, cell_w, cell_h, labels, columns);
    let cells = (0..count).map(|i| (MARGIN + (i % columns) * (cell_w + GAP), HEADER + (i / columns) * (cell_h + label_h + GAP))).collect();
    Layout { columns, rows, width, height, cells, cell_w, cell_h, label_h }
}

/// The biggest side a contact sheet picture may have (the most a canvas holds everywhere).
pub const MAX_SIDE: u32 = 16384;

/// Plain words when the sheet would be too big, or None.
pub fn contact_problem(l: &Layout) -> Option<String> {
    if l.width > MAX_SIDE || l.height > MAX_SIDE || l.width as u64 * l.height as u64 > 120_000_000 {
        return Some("That sheet would be too big for one picture. Choose smaller pictures, more columns, or one clip at a time.".to_string());
    }
    None
}

/// The line under the page's title: "24 frames, 12 per second, 512 × 512".
pub fn subtitle(count: usize, fps: f64, w: f64, h: f64) -> String {
    let rate = if fps.fract() == 0.0 { format!("{fps}") } else { format!("{fps:.1}") };
    format!("{count} frame{}, {rate} per second, {w} \u{d7} {h}", if count == 1 { "" } else { "s" })
}

/// The size of each small picture and the page they sit on, for the settings.
pub fn contact_sheet_size(doc: &Value, count: usize, s: &ExportSettings) -> ((u32, u32), Layout) {
    let thumb = thumb_size(f_or(doc, "width", 1.0), f_or(doc, "height", 1.0), contact_side(size_of(s)));
    (thumb, contact_layout(count, thumb.0, thumb.1, columns_of(s), labels_of(s)))
}

struct Look {
    page: [u8; 3],
    edge: [u8; 3],
    text: [u8; 3],
    quiet: [u8; 3],
}

const LIGHT: Look = Look { page: [0xf4, 0xf4, 0xf7], edge: [0xd3, 0xd3, 0xdc], text: [0x3a, 0x3a, 0x46], quiet: [0x7a, 0x7a, 0x88] };
const DARK: Look = Look { page: [0x1c, 0x1c, 0x23], edge: [0x3a, 0x3a, 0x47], text: [0xe4, 0xe4, 0xec], quiet: [0x94, 0x94, 0xa4] };

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Start,
    Center,
}

/// Sets one line of words on the page with its baseline at `y`. Words wider than `max_w` are squeezed to fit, as a canvas does.
#[allow(clippy::too_many_arguments)]
fn text(img: &mut Image, font: &FontRef, px: f32, x: f32, y: f32, colour: [u8; 3], words: &str, max_w: f32, align: Align) {
    let natural: f32 = {
        let sf = font.as_scaled(PxScale::from(px));
        let mut w = 0.0;
        let mut prev = None;
        for c in words.chars() {
            let g = sf.scaled_glyph(c);
            if let Some(p) = prev {
                w += sf.kern(p, g.id);
            }
            w += sf.h_advance(g.id);
            prev = Some(g.id);
        }
        w
    };
    let k = if natural > max_w && natural > 0.0 { max_w / natural } else { 1.0 };
    let scale = PxScale { x: px * k, y: px };
    let sf = font.as_scaled(scale);
    let width = natural * k;
    let mut pen = if align == Align::Center { x - width / 2.0 } else { x };
    let mut prev = None;
    for c in words.chars() {
        let mut g = sf.scaled_glyph(c);
        if let Some(p) = prev {
            pen += sf.kern(p, g.id);
        }
        g.position = ab_glyph::point(pen, y);
        pen += sf.h_advance(g.id);
        prev = Some(g.id);
        if let Some(o) = font.outline_glyph(g) {
            let b = o.px_bounds();
            o.draw(|gx, gy, cov| {
                let (px_, py_) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if px_ < 0 || py_ < 0 || px_ >= img.width as i32 || py_ >= img.height as i32 {
                    return;
                }
                let at = (py_ as usize * img.width as usize + px_ as usize) * 4;
                let a = cov.clamp(0.0, 1.0);
                for ch in 0..3 {
                    let under = img.rgba[at + ch] as f32;
                    img.rgba[at + ch] = (under + (colour[ch] as f32 - under) * a).round() as u8;
                }
            });
        }
    }
}

fn fill(img: &mut Image, x: i64, y: i64, w: i64, h: i64, c: [u8; 3]) {
    for yy in y.max(0)..(y + h).min(img.height as i64) {
        for xx in x.max(0)..(x + w).min(img.width as i64) {
            let at = (yy as usize * img.width as usize + xx as usize) * 4;
            img.rgba[at..at + 3].copy_from_slice(&c);
            img.rgba[at + 3] = 255;
        }
    }
}

/// The page being laid out: its title done, ready for each small picture.
pub struct Sheet {
    pub layout: Layout,
    pub thumb: (u32, u32),
    pub image: Image,
    look: &'static Look,
    labels: bool,
    font: FontRef<'static>,
}

impl Sheet {
    pub fn new(doc: &Value, count: usize, s: &ExportSettings) -> Result<Sheet, String> {
        let (thumb, layout) = contact_sheet_size(doc, count, s);
        if let Some(p) = contact_problem(&layout) {
            return Err(p);
        }
        let look: &'static Look = if dark_of(s) { &DARK } else { &LIGHT };
        let font = FontRef::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).map_err(|_| "The page's font could not be read.".to_string())?;
        let mut image = Image { width: layout.width, height: layout.height, rgba: vec![255; layout.width as usize * layout.height as usize * 4] };
        fill(&mut image, 0, 0, layout.width as i64, layout.height as i64, look.page);
        let max_w = (layout.width - MARGIN * 2) as f32;
        let name = doc.get("name").and_then(Value::as_str).unwrap_or("");
        text(&mut image, &font, 26.0, MARGIN as f32, (MARGIN + 22) as f32, look.text, name, max_w, Align::Start);
        let line = subtitle(count, f_or(doc, "fps", 12.0), f_or(doc, "width", 1.0), f_or(doc, "height", 1.0));
        text(&mut image, &font, 15.0, MARGIN as f32, (HEADER - 20) as f32, look.quiet, &line, max_w, Align::Start);
        Ok(Sheet { layout, thumb, image, look, labels: labels_of(s), font })
    }

    /// Puts small picture `i` in its place, with its frame number under it.
    pub fn place(&mut self, i: usize, number: usize, pic: &Image) {
        let (x, y) = self.layout.cells[i];
        let (tw, th) = self.thumb;
        for row in 0..pic.height.min(th) as usize {
            let from = row * pic.width as usize * 4;
            let to = ((y as usize + row) * self.image.width as usize + x as usize) * 4;
            let n = pic.width.min(tw) as usize * 4;
            self.image.rgba[to..to + n].copy_from_slice(&pic.rgba[from..from + n]);
            for p in self.image.rgba[to..to + n].chunks_exact_mut(4) {
                p[3] = 255;
            }
        }
        // A one pixel edge just outside the picture.
        let (x, y, tw, th) = (x as i64, y as i64, tw as i64, th as i64);
        fill(&mut self.image, x - 1, y - 1, tw + 2, 1, self.look.edge);
        fill(&mut self.image, x - 1, y + th, tw + 2, 1, self.look.edge);
        fill(&mut self.image, x - 1, y, 1, th, self.look.edge);
        fill(&mut self.image, x + tw, y, 1, th, self.look.edge);
        if self.labels {
            let look = self.look;
            let words = (number + 1).to_string();
            let font = &self.font;
            text(&mut self.image, font, 13.0, x as f32 + tw as f32 / 2.0, (y + th + 17) as f32, look.quiet, &words, f32::MAX, Align::Center);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_layout_is_todays() {
        let l = contact_layout(12, 240, 144, 0, true);
        assert_eq!((l.columns, l.rows, l.width, l.height), (4, 3, 1056, 644));
        assert_eq!(l.cells[0], (24, 84));
        assert_eq!(l.cells[5], (280, 268));
        let one = contact_layout(1, 100, 100, 0, false);
        assert_eq!((one.columns, one.rows, one.width, one.height), (1, 1, 148, 208));
        assert_eq!(contact_layout(10, 50, 50, 99, true).columns, 10);
    }

    #[test]
    fn thumbs_and_words() {
        assert_eq!(thumb_size(320.0, 192.0, 240.0), (240, 144));
        assert_eq!(thumb_size(1.0, 4000.0, 160.0), (1, 160));
        assert_eq!(subtitle(1, 12.0, 512.0, 512.0), "1 frame, 12 per second, 512 \u{d7} 512");
        assert_eq!(subtitle(24, 23.976, 64.0, 32.0), "24 frames, 24.0 per second, 64 \u{d7} 32");
    }

    #[test]
    fn a_page_that_is_too_big_says_so() {
        let doc = json!({"width": 1000, "height": 1000, "name": "Big"});
        let (_, l) = contact_sheet_size(&doc, 5000, &ExportSettings { contact_columns: Some(60.0), ..Default::default() });
        assert!(contact_problem(&l).unwrap().starts_with("That sheet would be too big"));
        assert!(Sheet::new(&doc, 5000, &ExportSettings { contact_columns: Some(60.0), ..Default::default() }).is_err());
    }

    #[test]
    fn the_page_gets_its_title_and_pictures() {
        let doc = json!({"width": 64, "height": 32, "name": "Hero", "fps": 12});
        let mut sheet = Sheet::new(&doc, 2, &ExportSettings::default()).unwrap();
        let pic = Image { width: sheet.thumb.0, height: sheet.thumb.1, rgba: vec![200; (sheet.thumb.0 * sheet.thumb.1 * 4) as usize] };
        sheet.place(0, 0, &pic);
        let at = |x: u32, y: u32| sheet.image.rgba[((y * sheet.image.width + x) * 4) as usize];
        assert_eq!(at(sheet.layout.cells[0].0 + 3, sheet.layout.cells[0].1 + 3), 200);
        assert_eq!(at(sheet.layout.cells[0].0 - 1, sheet.layout.cells[0].1 + 3), 0xd3);
        assert_eq!(at(1, HEADER + 1), 0xf4);
        // Something dark was written for the title.
        let dark = (24..200).any(|x| (10..40).any(|y| at(x, y) < 0x90));
        assert!(dark);
    }
}
