//! What the font maker draws over the artboards: the line the letters stand on, how tall capitals and small letters are, and a faint letter on
//! each empty artboard so you can see which is which. None of it is in the picture or an export.

use super::FontMaker;
use crate::app::shell::contrast::{ensure_contrast, luminance};
use crate::app::shell::theme::{font, parse_hex, Look, Palette};
use crate::app::shell::widgets::with_alpha;
use egui::emath::TSTransform;
use egui::{pos2, Color32, Painter, Pos2, Rect, Shape, Stroke};
use fl_doc::boards::{active_artboard, active_id, artboards_of, boxes};
use fl_doc::jv::{f, s};
use fl_doc::store::Store;
use serde_json::Value;

/// The size the faint letters are laid out at; they are then stretched, so zooming never makes new ones.
const GHOST: f32 = 64.0;
/// How much of a font's size its capitals are, about.
const CAP: f32 = 0.7;

/// The colour an artboard's page shows: its own, or the app's behind one with none.
fn paper(doc: &Value, board: &Value, open: &str, pal: &Palette) -> Color32 {
    let from = if s(board, "id") == Some(open) { doc } else { board.get("content").unwrap_or(doc) };
    s(from, "background").and_then(parse_hex).filter(|c| c.a() == 255).unwrap_or(pal.raised)
}

/// A faint letter's colour: dark on a light page and light on a dark one, whatever the theme is.
fn ghost_ink(paper: Color32) -> Color32 {
    if luminance(paper) > 0.18 { with_alpha(Color32::BLACK, 0.2) } else { with_alpha(Color32::WHITE, 0.18) }
}

/// `to_win` takes a point in the open artboard's own space to the window.
pub fn paint(m: &FontMaker, painter: &Painter, to_win: &dyn Fn((f64, f64)) -> Pos2, pal: &Palette, look: Look, store: &Store) {
    let shows = m.shows.borrow();
    if !(shows.lines || shows.ghosts) {
        return;
    }
    let Some(now) = m.now(store) else { return };
    let doc = store.doc();
    let (info, ps) = (&now.info, fl_font::glyphs::pixel_size(doc));
    let act = active_artboard(doc);
    let (ax, ay, open) = (f(&act, "x"), f(&act, "y"), active_id(doc));
    let clip = painter.clip_rect();
    let k = (to_win((100.0, 0.0)) - to_win((0.0, 0.0))).length() / 100.0;
    for ((b, named), board) in boxes(doc).into_iter().zip(fl_font::glyphs::boards(doc)).zip(artboards_of(doc).iter()) {
        let at = |x: f64, y: f64| to_win((b.x - ax + x, b.y - ay + y));
        let r = Rect::from_points(&[at(0.0, 0.0), at(b.w, 0.0), at(b.w, b.h), at(0.0, b.h)]);
        if !r.intersects(clip) || r.width() < 6.0 {
            continue;
        }
        let base = info.baseline as f64 * ps;
        let page = paper(doc, board, &open, pal);
        if let Some(c) = named.ch.filter(|c| shows.ghosts && !now.letters.by_char.contains_key(c)) {
            let g = painter.layout_no_wrap(c.to_string(), font(look, 600, GHOST), ghost_ink(page));
            let scale = (info.cap.max(1) as f64 * ps) as f32 * k / (GHOST * CAP);
            let line = g.rows.first().map_or(g.size().y * 0.8, |row| row.pos.y + row.glyphs.first().map_or(g.size().y * 0.8, |l| l.pos.y));
            let foot = at(b.w / 2.0, base);
            let mut s = Shape::galley(Pos2::ZERO, g.clone(), pal.text);
            s.transform(TSTransform::new(egui::vec2(foot.x - g.size().x * scale / 2.0, foot.y - line * scale), scale));
            painter.with_clip_rect(r.intersect(clip)).add(s);
        }
        if shows.lines {
            let across = |up: i32| [at(0.0, base - up as f64 * ps), at(b.w, base - up as f64 * ps)];
            let here = b.id == open;
            let rose = ensure_contrast(pal.rose, page, 3.0);
            painter.line_segment(across(0), Stroke::new(if here { 1.5 } else { 1.0 }, with_alpha(rose, if here { 0.9 } else { 0.45 })));
            if here {
                for up in [info.cap, info.x] {
                    painter.extend(Shape::dashed_line(&across(up), Stroke::new(1.0, with_alpha(rose, 0.7)), 4.0, 3.0));
                }
                if r.width() > 120.0 {
                    for (up, word) in [(0, "baseline"), (info.x, "small letters"), (info.cap, "capitals")] {
                        let g = painter.layout_no_wrap(word.into(), font(look, 600, 10.0), with_alpha(pal.rose, 0.9));
                        let p = across(up)[1];
                        painter.galley(pos2(p.x + 5.0, p.y - g.size().y / 2.0), g, pal.rose);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shell::contrast::contrast;
    use crate::app::shell::theme::Themes;
    use serde_json::json;

    fn themes() -> Themes {
        Themes::from_json(&serde_json::from_str(crate::app::shell::data::THEMES).unwrap())
    }

    #[test]
    fn faint_letters_show_on_any_page_in_any_theme() {
        for t in &themes().list {
            let (id, pal) = (&t.id, Palette::from_theme(t));
            for bg in [json!("#ffffff"), json!("#101218"), json!("#7a7a7a"), json!("#ffe066"), json!(null)] {
                let doc = json!({"background": "#ff0000"});
                let page = paper(&doc, &json!({"id": "b", "content": {"background": bg}}), "a", &pal);
                let seen = page.blend(ghost_ink(page));
                assert!(contrast(seen, page) > 1.25, "{id} {bg}: {}", contrast(seen, page));
            }
        }
    }

    #[test]
    fn the_open_artboard_has_the_drawings_own_page() {
        let pal = Palette::from_theme(&themes().list[0]);
        let doc = json!({"background": "#ff0000"});
        assert_eq!(paper(&doc, &json!({"id": "a"}), "a", &pal), Color32::from_rgb(255, 0, 0));
        assert_eq!(paper(&json!({"background": null}), &json!({"id": "a"}), "a", &pal), pal.raised);
    }
}
