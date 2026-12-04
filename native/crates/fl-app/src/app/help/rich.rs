//! Inline Markdown as one laid out piece of text: bold, italic, `code` and links in one wrapped paragraph, with the places the links
//! are kept so a click can tell which one it landed on (`renderInline` in `markdown.tsx`).

use std::sync::Arc;

use egui::epaint::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, Galley, Painter, Stroke, Vec2};

use super::markdown::Inline;
use crate::app::shell::theme::{Look, Mode, Palette, font, mono};

/// What text looks like where it starts.
#[derive(Clone, Copy)]
pub struct Base {
    pub size: f32,
    pub weight: u16,
    pub color: Color32,
    /// Line height as a multiple of the size (the CSS `line-height`).
    pub line: f32,
}

pub struct Rich {
    pub job: LayoutJob,
    pub text: String,
    /// Byte ranges of each link's words, and where it goes.
    pub links: Vec<(usize, usize, String)>,
}

#[derive(Clone)]
struct Fmt {
    weight: u16,
    italic: bool,
    code: bool,
    link: bool,
}

/// The link colour (`.ui-md-link`): the accent, lightened in a dark mode so it reads.
pub fn link_color(pal: &Palette) -> Color32 {
    if pal.mode == Mode::Dark {
        let mix = |a: u8| (a as f32 * 0.7 + 255.0 * 0.3).round() as u8;
        Color32::from_rgb(mix(pal.accent.r()), mix(pal.accent.g()), mix(pal.accent.b()))
    } else {
        pal.accent
    }
}

impl Rich {
    pub fn new(list: &[Inline], look: Look, pal: &Palette, base: Base) -> Rich {
        let mut r = Rich { job: LayoutJob::default(), text: String::new(), links: Vec::new() };
        r.push(list, look, pal, base, &Fmt { weight: base.weight, italic: false, code: false, link: false }, None);
        r
    }

    fn push(&mut self, list: &[Inline], look: Look, pal: &Palette, base: Base, f: &Fmt, href: Option<&str>) {
        for n in list {
            match n {
                Inline::Text(t) => self.add(t, look, pal, base, f, href),
                Inline::Code(t) => self.add(t, look, pal, base, &Fmt { code: true, ..f.clone() }, href),
                Inline::Bold(c) => self.push(c, look, pal, base, &Fmt { weight: f.weight.max(700), ..f.clone() }, href),
                Inline::Italic(c) => self.push(c, look, pal, base, &Fmt { italic: true, ..f.clone() }, href),
                Inline::Link { href: h, children } => self.push(children, look, pal, base, &Fmt { weight: 700, link: true, ..f.clone() }, Some(h)),
            }
        }
    }

    fn add(&mut self, t: &str, look: Look, pal: &Palette, base: Base, f: &Fmt, href: Option<&str>) {
        if t.is_empty() {
            return;
        }
        let color = if f.link { link_color(pal) } else { base.color };
        let fmt = TextFormat {
            font_id: if f.code { mono(base.size * 0.9) } else { font(look, f.weight, base.size) },
            color,
            italics: f.italic,
            underline: if f.link { Stroke::new(1.0, color) } else { Stroke::NONE },
            background: if f.code { pal.panel_2 } else { Color32::TRANSPARENT },
            expand_bg: 1.0,
            line_height: Some(base.size * base.line),
            ..Default::default()
        };
        let start = self.text.len();
        self.text.push_str(t);
        self.job.append(t, 0.0, fmt);
        if let Some(h) = href {
            self.links.push((start, self.text.len(), h.to_string()));
        }
    }

    pub fn layout(&self, p: &Painter, width: f32) -> Arc<Galley> {
        let mut job = self.job.clone();
        job.wrap = TextWrapping::wrap_at_width(width.max(1.0));
        p.layout_job(job)
    }

    pub fn layout_no_wrap(&self, p: &Painter) -> Arc<Galley> {
        let mut job = self.job.clone();
        job.wrap = TextWrapping::no_max_width();
        p.layout_job(job)
    }

    /// The link under a point of the galley (relative to its top left), if there is one.
    pub fn link_at(&self, g: &Galley, rel: Vec2) -> Option<&str> {
        if self.links.is_empty() {
            return None;
        }
        let i = g.cursor_from_pos(rel).index.0;
        let nchars = self.text.chars().count();
        if i >= nchars {
            return None;
        }
        let a = g.pos_from_cursor(egui::text::CCursor::new(i));
        let b = g.pos_from_cursor(egui::text::CCursor::new(i + 1));
        let same_row = (a.min.y - b.min.y).abs() < 1.0;
        let inside = rel.y >= a.min.y - 1.0 && rel.y <= a.max.y + 1.0 && rel.x >= a.min.x - 1.0 && (!same_row || rel.x <= b.min.x + 1.0);
        if !inside {
            return None;
        }
        let byte = self.text.char_indices().nth(i).map(|(b, _)| b)?;
        self.links.iter().find(|(s, e, _)| byte >= *s && byte < *e).map(|(_, _, h)| h.as_str())
    }
}
