//! Draws a topic's words (`Markdown` in `markdown.tsx`, and the `.ui-md` rules of `ui.css`): headings, paragraphs, lists, code,
//! tables, notes and rules, with the margins that collapse as a page's do.

use egui::{Align, Color32, Id, Rect, Sense, Ui, pos2, vec2};

use super::markdown::{Block, HelpLink, Inline, parse_command_link, parse_help_link};
use super::rich::{Base, Rich};
use crate::app::prefs::widgets::cr;
use crate::app::shell::theme::{Look, Palette, mono};

/// Something in the words that was pressed.
#[derive(Clone, Debug, PartialEq)]
pub enum Click {
    Help(HelpLink),
    Url(String),
    Command(String),
}

fn click_for(href: &str) -> Click {
    if let Some(h) = parse_help_link(href) {
        Click::Help(h)
    } else if let Some(c) = parse_command_link(href) {
        Click::Command(c.to_string())
    } else {
        Click::Url(href.to_string())
    }
}

pub struct Style<'a> {
    pub pal: &'a Palette,
    pub look: Look,
}

const TEXT: f32 = 14.0;
const LINE: f32 = 1.6;

fn base(_st: &Style, size: f32, weight: u16, color: Color32) -> Base {
    Base { size, weight, color, line: LINE }
}

/// One wrapped piece of text at `x`, `width` wide. Returns the link pressed, if one was.
fn rich_at(ui: &mut Ui, st: &Style, list: &[Inline], b: Base, x: f32, width: f32, id: Id) -> Option<Click> {
    let r = Rich::new(list, st.look, st.pal, b);
    let g = r.layout(ui.painter(), width);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    let at = pos2(x, rect.top());
    ui.painter().galley(at, g.clone(), Color32::PLACEHOLDER);
    let hit = Rect::from_min_size(at, g.size());
    let resp = ui.interact(hit, id, if r.links.is_empty() { Sense::hover() } else { Sense::click() });
    let rel = resp.hover_pos().map(|p| p - at);
    let link = rel.and_then(|rel| r.link_at(&g, rel)).map(str::to_string);
    if link.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if resp.clicked() {
            return link.map(|l| click_for(&l));
        }
    }
    None
}

/// The blocks, top to bottom, in the width the caller gave the `Ui`. `anchor` is a heading to bring to the top of the view.
pub struct Page<'a> {
    pub st: Style<'a>,
    pub anchor: Option<&'a str>,
    pub id: Id,
}

impl Page<'_> {
    pub fn show(&self, ui: &mut Ui, blocks: &[Block]) -> Option<Click> {
        let pal = self.st.pal;
        let look = self.st.look;
        let m = look.metrics();
        let mut out = None;
        let mut pending = 0.0f32;
        let w = ui.available_width();
        let left = ui.max_rect().left();
        let gap = |ui: &mut Ui, pending: &mut f32, top: f32, bottom: f32| {
            ui.add_space(pending.max(top));
            *pending = bottom;
        };
        for (n, b) in blocks.iter().enumerate() {
            let id = self.id.with(n);
            match b {
                Block::Heading { level, text, slug } => {
                    // The topic's own title is the h2 above, so body headings start at h3 and none are skipped.
                    let (size, top, bottom) = match (level + 1).clamp(3, 6) {
                        3 => (16.0, 20.0, 6.0),
                        _ => (14.0, 14.0, 4.0),
                    };
                    gap(ui, &mut pending, top, bottom);
                    let list = [Inline::Text(text.clone())];
                    let r = Rich::new(&list, look, pal, base(&self.st, size, 800, pal.text));
                    let g = r.layout(ui.painter(), w);
                    let (rect, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
                    ui.painter().galley(rect.min, g, Color32::PLACEHOLDER);
                    if self.anchor == Some(slug.as_str()) {
                        ui.scroll_to_rect(rect, Some(Align::TOP));
                    }
                }
                Block::P(list) => {
                    gap(ui, &mut pending, 8.0, 8.0);
                    out = out.or(rich_at(ui, &self.st, list, base(&self.st, TEXT, 400, pal.text), left, w, id));
                }
                Block::Ul(items) | Block::Ol(items) => {
                    let ordered = matches!(b, Block::Ol(_));
                    gap(ui, &mut pending, 8.0, 8.0);
                    for (i, it) in items.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(3.0);
                        }
                        let row_top = ui.cursor().top();
                        let c = rich_at(ui, &self.st, it, base(&self.st, TEXT, 400, pal.text), left + 22.0, w - 22.0, id.with(i));
                        out = out.or(c);
                        // The marker sits in the padding, level with the first line.
                        let line_h = TEXT * LINE;
                        if ordered {
                            let t = Rich::new(&[Inline::Text(format!("{}.", i + 1))], look, pal, base(&self.st, TEXT, 400, pal.text));
                            let g = t.layout_no_wrap(ui.painter());
                            ui.painter().galley(pos2(left + 18.0 - g.size().x, row_top), g, Color32::PLACEHOLDER);
                        } else {
                            ui.painter().circle_filled(pos2(left + 10.0, row_top + line_h / 2.0), 2.4, pal.text);
                        }
                    }
                }
                Block::Code(text) => {
                    gap(ui, &mut pending, 10.0, 10.0);
                    let f = mono(12.5);
                    let g = ui.painter().layout_no_wrap(text.clone(), f, pal.text);
                    let h = (g.size().y).max(12.5 * LINE) + 20.0;
                    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                    ui.painter().rect_filled(rect, cr(m.radius_small), pal.panel_2);
                    let clip = rect.shrink2(vec2(12.0, 0.0));
                    ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())).galley(pos2(rect.left() + 12.0, rect.top() + 10.0), g, Color32::PLACEHOLDER);
                }
                Block::Note(list) => {
                    gap(ui, &mut pending, 10.0, 10.0);
                    let r = Rich::new(list, look, pal, base(&self.st, TEXT, 400, pal.text));
                    let inner = w - 4.0 - 24.0;
                    let g = r.layout(ui.painter(), inner);
                    let (rect, _) = ui.allocate_exact_size(vec2(w, g.size().y + 16.0), Sense::hover());
                    let mix = |a: Color32, bk: Color32, t: f32| Color32::from_rgb((a.r() as f32 * t + bk.r() as f32 * (1.0 - t)) as u8, (a.g() as f32 * t + bk.g() as f32 * (1.0 - t)) as u8, (a.b() as f32 * t + bk.b() as f32 * (1.0 - t)) as u8);
                    let rr = cr(m.radius_small);
                    ui.painter().rect_filled(rect, egui::CornerRadius { nw: 0, sw: 0, ne: rr.ne, se: rr.se }, mix(pal.sunny, pal.panel, 0.12));
                    ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(4.0, rect.height())), 0.0, pal.sunny);
                    let at = pos2(rect.left() + 4.0 + 12.0, rect.top() + 8.0);
                    ui.painter().galley(at, g.clone(), Color32::PLACEHOLDER);
                    let resp = ui.interact(Rect::from_min_size(at, g.size()), id, if r.links.is_empty() { Sense::hover() } else { Sense::click() });
                    if let Some(l) = resp.hover_pos().and_then(|p| r.link_at(&g, p - at)).map(str::to_string) {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        if resp.clicked() {
                            out = out.or(Some(click_for(&l)));
                        }
                    }
                }
                Block::Hr => {
                    gap(ui, &mut pending, 16.0, 16.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
                    ui.painter().rect_filled(rect, 0.0, pal.line_soft);
                }
                Block::Table { head, rows } => {
                    gap(ui, &mut pending, 10.0, 10.0);
                    out = out.or(self.table(ui, head, rows, id, w));
                }
            }
        }
        out
    }

    fn table(&self, ui: &mut Ui, head: &[Vec<Inline>], rows: &[Vec<Vec<Inline>>], id: Id, w: f32) -> Option<Click> {
        let (pal, look) = (self.st.pal, self.st.look);
        let cols = head.len().max(rows.iter().map(|r| r.len()).max().unwrap_or(0));
        let cell = |is_head: bool, list: &[Inline]| Rich::new(list, look, pal, Base { size: if is_head { 12.0 } else { 13.0 }, weight: if is_head { 700 } else { 400 }, color: if is_head { pal.muted } else { pal.text }, line: 1.4 });
        let empty: Vec<Inline> = Vec::new();
        // Natural widths first; when they don't fit the width, each column shrinks in proportion and its words wrap.
        let mut want = vec![0.0f32; cols];
        let p = ui.painter().clone();
        for (r, row) in std::iter::once(head).chain(rows.iter().map(|r| r.as_slice())).enumerate() {
            for (c, w_) in want.iter_mut().enumerate() {
                let rich = cell(r == 0, row.get(c).unwrap_or(&empty));
                *w_ = w_.max(rich.layout_no_wrap(&p).size().x + 20.0);
            }
        }
        let total: f32 = want.iter().sum();
        let widths: Vec<f32> = if total > w { want.iter().map(|x| (x * w / total).floor().max(40.0)).collect() } else { want };
        let mut out = None;
        for (r, row) in std::iter::once(head).chain(rows.iter().map(|r| r.as_slice())).enumerate() {
            let cells: Vec<(Rich, std::sync::Arc<egui::Galley>)> = (0..cols)
                .map(|c| {
                    let rich = cell(r == 0, row.get(c).unwrap_or(&empty));
                    let g = rich.layout(&p, widths[c] - 20.0);
                    (rich, g)
                })
                .collect();
            let h = cells.iter().map(|(_, g)| g.size().y).fold(0.0, f32::max) + 12.0 + 1.0;
            let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let mut x = rect.left();
            for (c, (rich, g)) in cells.iter().enumerate() {
                let at = pos2(x + 10.0, rect.top() + 6.0);
                p.galley(at, g.clone(), Color32::PLACEHOLDER);
                let resp = ui.interact(Rect::from_min_size(at, g.size()), id.with((r, c)), if rich.links.is_empty() { Sense::hover() } else { Sense::click() });
                if let Some(l) = resp.hover_pos().and_then(|pp| rich.link_at(g, pp - at)).map(str::to_string) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        out = out.or(Some(click_for(&l)));
                    }
                }
                x += widths[c];
            }
            p.rect_filled(Rect::from_min_size(pos2(rect.left(), rect.bottom() - 1.0), vec2(w, 1.0)), 0.0, pal.line_soft);
        }
        out
    }
}
