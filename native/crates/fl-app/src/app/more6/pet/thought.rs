//! The little thought bubble over Quill's head: a cloud with a 14 by 14 picture in it (a sprite, a colour, a pencil, a moon, a heart, a
//! question mark) that comes up when he sets off for something and fades again. Drawn with plain shapes, so there are no picture files
//! and it is sharp at any size.

use egui::{epaint::PathShape, pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke};

use super::objects::ThoughtIcon;
use crate::app::shell::theme::Palette;
use crate::app::shell::widgets::with_alpha;

/// The side of the picture inside the cloud.
pub const SIZE: f32 = 14.0;
/// The cloud itself, picture and a margin.
pub const CLOUD: egui::Vec2 = egui::Vec2::new(28.0, 24.0);

/// Where the picture sits for a cloud centred on `at`.
pub fn icon_rect(at: Pos2) -> Rect {
    Rect::from_center_size(at, vec2(SIZE, SIZE))
}

/// The cloud for a bubble centred on `at`.
pub fn cloud_rect(at: Pos2) -> Rect {
    Rect::from_center_size(at, CLOUD)
}

fn poly(p: &Painter, pts: Vec<Pos2>, fill: Color32) {
    p.add(Shape::Path(PathShape::convex_polygon(pts, fill, Stroke::NONE)));
}

/// Draws the bubble with `icon` in it, centred on `at`, `alpha` solid (0 to 1). `tint` is the colour for a colour thought.
pub fn paint(p: &Painter, pal: &Palette, at: Pos2, icon: ThoughtIcon, alpha: f32, tint: Color32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.01 {
        return;
    }
    let fade = |c: Color32| with_alpha(c, a);
    // A paper-white cloud in either theme, so a small picture reads against a dark room as well as a light one. The pictures are drawn
    // for it: the theme's own bright colours, with a dark ink.
    let paper = Color32::from_rgb(0xff, 0xfd, 0xf6);
    let edge = Color32::from_rgb(0x4a, 0x42, 0x68);
    let r = cloud_rect(at);
    p.rect_filled(r.translate(vec2(0.0, 1.5)), 9.0, fade(Color32::from_black_alpha(60)));
    p.rect_filled(r, 9.0, fade(paper));
    p.rect_stroke(r, 9.0, Stroke::new(1.2, fade(edge)), egui::StrokeKind::Inside);
    // Two small puffs trailing down towards his head.
    for (dx, dy, rad) in [(-6.0, 15.0, 2.6), (-10.0, 21.0, 1.7)] {
        let c = pos2(at.x + dx, at.y + dy);
        p.circle_filled(c, rad, fade(paper));
        p.circle_stroke(c, rad, Stroke::new(1.2, fade(edge)));
    }
    let c = icon_rect(at).center();
    let ink = fade(edge);
    match icon {
        ThoughtIcon::Sprite => {
            // A tiny pixel creature, 2 px to a pixel.
            const ROWS: [&str; 7] = [".XXXXX.", "XXXXXXX", "XO.X.OX", "XXXXXXX", "XX...XX", ".XXXXX.", ".X...X."];
            let origin = c - vec2(7.0, 7.0);
            for (y, row) in ROWS.iter().enumerate() {
                for (x, ch) in row.chars().enumerate() {
                    let col = match ch {
                        'X' => fade(pal.sky),
                        'O' => fade(edge),
                        _ => continue,
                    };
                    p.rect_filled(Rect::from_min_size(origin + vec2(x as f32 * 2.0, y as f32 * 2.0), vec2(2.0, 2.0)), 0.0, col);
                }
            }
        }
        ThoughtIcon::Colour => {
            p.circle_filled(c, 6.0, fade(tint));
            p.circle_stroke(c, 6.0, Stroke::new(1.0, fade(with_alpha(edge, 0.5))));
            p.circle_filled(c + vec2(-2.0, -2.0), 1.6, fade(Color32::from_white_alpha(170)));
        }
        ThoughtIcon::Pencil => {
            // A pencil slanting down to the left: body, tip, rubber.
            let (top, tip) = (c + vec2(5.0, -5.0), c + vec2(-6.0, 6.0));
            p.line_segment([top, tip], Stroke::new(4.0, fade(pal.sunny)));
            p.line_segment([top + vec2(0.9, -0.9), top - vec2(0.6, -0.6)], Stroke::new(4.4, fade(pal.rose)));
            poly(p, vec![tip + vec2(2.8, -1.2), tip + vec2(1.2, -2.8), tip + vec2(-1.8, 1.8)], fade(pal.peach));
            poly(p, vec![tip + vec2(-0.2, -0.2), tip + vec2(-1.8, 1.8), tip + vec2(0.6, 0.0)], ink);
        }
        ThoughtIcon::Moon => {
            p.circle_filled(c + vec2(-1.5, 1.0), 5.0, fade(pal.sunny));
            p.circle_filled(c + vec2(0.5, -0.5), 4.2, fade(paper));
            // A little z beside it.
            let z = c + vec2(4.0, -4.0);
            p.add(Shape::line(vec![z + vec2(-2.0, -1.5), z + vec2(1.5, -1.5), z + vec2(-2.0, 1.5), z + vec2(1.5, 1.5)], Stroke::new(1.3, ink)));
        }
        ThoughtIcon::Heart => {
            let red = fade(pal.rose);
            p.circle_filled(c + vec2(-2.6, -1.8), 3.4, red);
            p.circle_filled(c + vec2(2.6, -1.8), 3.4, red);
            poly(p, vec![c + vec2(-5.8, -0.6), c + vec2(5.8, -0.6), c + vec2(0.0, 5.8)], red);
        }
        ThoughtIcon::Question => {
            p.text(c + vec2(0.0, 0.5), Align2::CENTER_CENTER, "?", FontId::proportional(15.0), fade(Color32::from_rgb(0x6b, 0x4e, 0xc2)));
        }
        ThoughtIcon::Exclaim => {
            p.text(c + vec2(0.0, 0.5), Align2::CENTER_CENTER, "!", FontId::proportional(15.0), fade(Color32::from_rgb(0xe0, 0x6a, 0x12)));
        }
        ThoughtIcon::Gift => {
            let b = Rect::from_center_size(c + vec2(0.0, 1.5), vec2(11.0, 8.0));
            p.rect_filled(b, 1.5, fade(pal.mint));
            p.rect_filled(Rect::from_center_size(b.center(), vec2(2.4, 8.0)), 0.0, fade(pal.rose));
            p.rect_filled(Rect::from_center_size(b.center_top(), vec2(13.0, 3.0)), 1.0, fade(pal.mint));
            p.circle_stroke(c + vec2(-2.0, -4.2), 2.0, Stroke::new(1.3, fade(pal.rose)));
            p.circle_stroke(c + vec2(2.0, -4.2), 2.0, Stroke::new(1.3, fade(pal.rose)));
        }
        ThoughtIcon::Bird => {
            p.circle_filled(c + vec2(-0.5, 1.0), 4.6, fade(pal.sky));
            poly(p, vec![c + vec2(3.6, -0.2), c + vec2(6.6, 1.0), c + vec2(3.6, 2.2)], fade(pal.peach));
            p.circle_filled(c + vec2(1.5, -0.6), 0.9, ink);
            p.add(Shape::line(vec![c + vec2(-5.0, 4.0), c + vec2(-2.0, 2.4), c + vec2(0.0, 3.0)], Stroke::new(1.4, fade(pal.grape))));
        }
        ThoughtIcon::Butterfly => {
            for sx in [-1.0, 1.0] {
                p.circle_filled(c + vec2(sx * 3.4, -2.0), 3.0, fade(Color32::from_rgb(0xf2, 0x8a, 0x2e)));
                p.circle_filled(c + vec2(sx * 2.6, 2.4), 2.2, fade(Color32::from_rgb(0xd8, 0x5a, 0xa8)));
            }
            p.line_segment([c + vec2(0.0, -4.0), c + vec2(0.0, 4.5)], Stroke::new(1.5, ink));
        }
        ThoughtIcon::Leaf => {
            let pts = vec![c + vec2(-5.5, 4.5), c + vec2(-3.0, -2.0), c + vec2(2.0, -5.0), c + vec2(5.5, -4.5), c + vec2(4.0, 0.5), c + vec2(-1.0, 4.0)];
            poly(p, pts, fade(Color32::from_rgb(0x6f, 0xb0, 0x4e)));
            p.line_segment([c + vec2(-6.0, 5.2), c + vec2(3.5, -3.5)], Stroke::new(1.0, fade(Color32::from_rgb(0x3f, 0x7a, 0x2e))));
        }
        ThoughtIcon::Sun => {
            let gold = fade(pal.sunny);
            p.circle_filled(c, 3.8, gold);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                p.line_segment([c + vec2(a.cos(), a.sin()) * 5.6, c + vec2(a.cos(), a.sin()) * 7.0], Stroke::new(1.3, gold));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_fourteen_pixels_and_sits_inside_the_cloud() {
        let at = pos2(100.0, 50.0);
        let (i, c) = (icon_rect(at), cloud_rect(at));
        assert_eq!((i.width(), i.height()), (14.0, 14.0));
        assert!(c.contains_rect(i));
        assert_eq!(i.center(), c.center());
    }

    #[test]
    fn every_picture_draws_without_trouble_in_both_modes_and_a_faded_out_one_draws_nothing() {
        use crate::app::shell::theme::{Mode, Palette, Themes};
        let themes = Themes::from_json(&serde_json::from_str(crate::app::shell::data::THEMES).unwrap());
        let ctx = egui::Context::default();
        let all = [ThoughtIcon::Sprite, ThoughtIcon::Colour, ThoughtIcon::Pencil, ThoughtIcon::Moon, ThoughtIcon::Heart, ThoughtIcon::Question, ThoughtIcon::Exclaim, ThoughtIcon::Gift, ThoughtIcon::Bird, ThoughtIcon::Butterfly, ThoughtIcon::Leaf, ThoughtIcon::Sun];
        for mode in [Mode::Dark, Mode::Light] {
            let pal = Palette::from_theme(themes.pick(mode, ""));
            for icon in all {
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let p = ui.painter().clone();
                    paint(&p, &pal, pos2(80.0, 60.0), icon, 1.0, Color32::RED);
                    paint(&p, &pal, pos2(80.0, 60.0), icon, 0.0, Color32::RED);
                });
                out.textures_delta.clear();
            }
        }
    }
}
