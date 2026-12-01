//! Carrying the whole rail by its grip (`startToolsDrag` in `dockDrag.ts`, `RailDragLayer` in `DockOverlays.tsx`). The rail leaves its
//! place as soon as it is carried and follows the pointer as a small window. The four edges of the work area are bands to dock on, the
//! canvas floats it where it is let go, and anywhere else, or Escape, puts it back exactly where it was picked up.

use egui::{Color32, Context, Id, Key, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

use super::drop::*;
use super::ui::Carry;
use crate::app::dock::model::{ToolsPlace, Zone};
use crate::app::dock::ui::{Dock, Skin};
use crate::app::dock::view::cr;
use crate::app::shell::theme::font;
use crate::app::shell::widgets::with_alpha;

fn bx(r: Rect) -> Box {
    Box { left: r.left() as f64, top: r.top() as f64, right: r.right() as f64, bottom: r.bottom() as f64 }
}

fn rect_of(b: &Box) -> Rect {
    Rect::from_min_max(pos2(b.left as f32, b.top as f32), pos2(b.right as f32, b.bottom as f32))
}

impl Dock {
    /// The three boxes the drop rules read, as last drawn.
    pub fn rail_geometry(&self) -> Option<RailGeometry> {
        self.st.rail_geo
    }

    /// The pointer went down on the grip and moved: the rail leaves its place.
    pub fn begin_rail_carry(&mut self, _ui: &Ui, press: Pos2, grip: Rect) {
        let t = self.model.borrow().layout().tools.clone();
        let home = match t.place {
            ToolsPlace::Zone(z) => Some(z),
            ToolsPlace::Float => t.home,
        };
        let grab = (press - grip.min) + vec2(4.0, 4.0);
        self.rail.carry = Some(Carry { grab, home, was: (t.place, t.x, t.y), at: (t.x, t.y), drop: None, pos: press });
    }

    /// Once a frame while the rail is carried: it follows the pointer, and lets go.
    pub fn follow_rail_carry(&mut self, ctx: &Context) {
        let Some(mut c) = self.rail.carry.clone() else { return };
        ctx.request_repaint();
        let win = ctx.content_rect();
        let down = ctx.input(|i| i.pointer.any_down());
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        if let Some(p) = ctx.pointer_latest_pos() {
            c.pos = p;
            let (x, y) = rail_corner(p.x as f64, p.y as f64, (c.grab.x as f64, c.grab.y as f64), (win.width() as f64, win.height() as f64));
            c.at = (x, y);
            c.drop = self.rail_geometry().and_then(|g| rail_drop_at(p.x as f64, p.y as f64, &g));
            self.model.borrow_mut().place_tools(ToolsPlace::Float, Some((x, y)), false);
        }
        if down && !esc {
            self.rail.carry = Some(c);
            return;
        }
        self.rail.carry = None;
        let (to, at) = settle_rail(!esc, c.drop, c.was, c.at);
        match (to, at) {
            (ToolsPlace::Float, Some(a)) => self.model.borrow_mut().place_tools(ToolsPlace::Float, Some(a), true),
            (p, _) => self.model.borrow_mut().place_tools(p, None, true),
        }
    }

    /// While the rail is carried: a band along each outer edge of the work area, an outline round the canvas to float on, and a label.
    pub fn draw_rail_carry(&mut self, ctx: &Context, skin: &Skin) {
        let Some(c) = self.rail.carry.clone() else { return };
        let Some(g) = self.rail_geometry() else { return };
        let p = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("dock-rail-carry")));
        let pal = &skin.pal;
        let sunny = pal.sunny;
        let over = match c.drop {
            Some(RailDrop::Dock(z)) => Some(z),
            _ => None,
        };
        for (z, b) in rail_bands(&g) {
            let r = rect_of(&b);
            let on = over == Some(z);
            p.rect_filled(r, cr(skin.m.radius), with_alpha(sunny, if on { 0.34 } else { 0.12 }));
            if on {
                p.rect_stroke(r, cr(skin.m.radius), Stroke::new(2.0, sunny), StrokeKind::Inside);
            } else {
                let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                p.add(egui::Shape::dashed_line(&pts, Stroke::new(2.0, with_alpha(sunny, 0.7)), 6.0, 4.0));
            }
            let words = if c.home == Some(z) { format!("Back on {}, as it was", side(z)) } else { format!("Dock on {}", side(z)) };
            let t = p.layout_no_wrap(words, font(skin.look, 800, skin.m.fs_small), pal.text);
            if z.horizontal() {
                p.galley(r.center() - t.size() / 2.0, t, Color32::PLACEHOLDER);
            } else {
                let ang = if z == Zone::Left { -std::f32::consts::FRAC_PI_2 } else { std::f32::consts::FRAC_PI_2 };
                let off = egui::emath::Rot2::from_angle(ang) * (t.size() / 2.0);
                p.add(egui::epaint::TextShape::new(r.center() - off, t, pal.text).with_angle(ang));
            }
        }
        if matches!(c.drop, Some(RailDrop::Float)) {
            p.rect_stroke(rect_of(&g.canvas), cr(skin.m.radius), Stroke::new(2.0, sunny), StrokeKind::Inside);
        }
        // The label that follows the pointer.
        let note = rail_drop_note(c.drop, c.home);
        let at = c.pos + vec2(14.0, 14.0);
        let name = p.layout_no_wrap("Tools".into(), font(skin.look, 800, skin.m.fs_small), pal.text);
        let note_g = p.layout_no_wrap(note, font(skin.look, 400, skin.m.fs_small), pal.muted);
        let w = 10.0 + 18.0 + name.size().x + 6.0 + note_g.size().x + 10.0;
        let chip = Rect::from_min_size(at, vec2(w.min(360.0), 24.0));
        p.rect_filled(chip, cr(12.0), pal.raised);
        p.rect_stroke(chip, cr(12.0), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        p.galley(pos2(chip.left() + 28.0, chip.center().y - name.size().y / 2.0), name.clone(), Color32::PLACEHOLDER);
        p.galley(pos2(chip.left() + 28.0 + name.size().x + 6.0, chip.center().y - note_g.size().y / 2.0), note_g, Color32::PLACEHOLDER);
        for (dx, dy) in [(0.0, -3.0), (0.0, 0.0), (0.0, 3.0), (3.5, -3.0), (3.5, 0.0), (3.5, 3.0)] {
            p.circle_filled(pos2(chip.left() + 14.0 + dx - 1.75, chip.center().y + dy), 0.9, pal.muted);
        }
    }

    /// Records the three boxes the drop rules read (screen space, the same as the pointer).
    pub fn note_rail_geometry(&mut self, rects: &crate::app::dock::rects::Rects) {
        self.st.rail_geo = Some(RailGeometry { body: bx(rects.body), center: bx(rects.centre), canvas: bx(rects.canvas) });
    }
}

fn side(z: Zone) -> &'static str {
    match z {
        Zone::Left => "the left",
        Zone::Right => "the right",
        Zone::Top => "the top",
        Zone::Bottom => "the bottom",
    }
}
