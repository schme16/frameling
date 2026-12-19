//! The little name box the timeline opens in place (`InlineName` in `src/timeline/Menu.tsx`): a layer, a drawing, a marker or a clip
//! being named. It is drawn over the spot with the theme. Enter keeps the new name, Escape leaves it as it was, and clicking
//! away keeps it. The caller owns the text and the idea of "open": call `show` every frame while it is open, with `first_frame`
//! true on the frame it opens (that takes the keyboard and selects the whole name), and close it when it says anything but `Open`.

use super::style::Env;
use egui::text_selection::CCursorRange;
use egui::{Id, Rect, Stroke, StrokeKind, TextEdit, Ui};

/// The longest a name can be (the same as today's box).
pub const MAX_NAME: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameBox {
    /// Still being typed.
    Open,
    /// Enter, or a click somewhere else: use what is in the box.
    Keep,
    /// Escape: leave the name as it was.
    Cancel,
}

fn box_id(ui: &Ui) -> Id {
    ui.scope_id().with("tl-name-box")
}

/// Draws the box in `rect` and says what happened to it this frame.
pub fn show(ui: &mut Ui, env: &Env, rect: Rect, text: &mut String, first_frame: bool) -> NameBox {
    let pal = env.pal;
    let id = box_id(ui);
    let p = ui.painter();
    p.rect_filled(rect, env.radius(), pal.raised);
    p.rect_stroke(rect, env.radius(), Stroke::new(1.0, pal.focus), StrokeKind::Inside);
    if first_frame {
        ui.memory_mut(|m| m.request_focus(id));
    }
    // Escape has to be read before the text box sees it (it lets go of the keyboard on Escape).
    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.visuals_mut().override_text_color = Some(pal.text);
    let out = TextEdit::singleline(text)
        .id(id)
        .font(env.font(400, 11.0))
        .text_color(pal.text)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::symmetric(5, 0))
        .char_limit(MAX_NAME)
        .desired_width(rect.width())
        .min_size(rect.size())
        .align(egui::Align2::LEFT_CENTER)
        .show(&mut child);
    if first_frame {
        let mut state = out.state;
        let n = text.chars().count();
        state.cursor.set_char_range(Some(CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
        state.store(ui.ctx(), id);
        return NameBox::Open;
    }
    if escape {
        ui.memory_mut(|m| m.surrender_focus(id));
        return NameBox::Cancel;
    }
    // A press anywhere else keeps the name at once (the text box itself only lets go on the click's release).
    let away = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p)));
    match crate::app::controls::leave_of(enter, false, false, out.response.lost_focus(), away).keep(crate::app::controls::away_keeps) {
        Some(true) => return NameBox::Keep,
        Some(false) => {
            ui.memory_mut(|m| m.surrender_focus(id));
            return NameBox::Cancel;
        }
        None => {}
    }
    NameBox::Open
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shell::icons::Icons;
    use crate::app::shell::theme::{Look, Mode, Palette, Themes};
    use crate::app::shell::{data, fonts};

    /// One frame of the box on its own, with these events.
    fn frame(ctx: &egui::Context, text: &mut String, first: bool, events: Vec<egui::Event>, t: f64) -> NameBox {
        let themes = Themes::from_json(&serde_json::from_str(data::THEMES).unwrap());
        let pal = Palette::from_theme(themes.pick(Mode::Dark, "midnight-sketchbook"));
        let mut icons = Icons::from_json(&serde_json::from_str(data::ICONS).unwrap());
        let mut requests = Vec::new();
        let env = Env { pal: &pal, look: Look::Cosy, icons: &mut icons, requests: &mut requests };
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0))), events, time: Some(t), ..Default::default() };
        let mut result = NameBox::Open;
        let mut out = ctx.run_ui(input, |ui| {
            result = show(ui, &env, Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(120.0, 18.0)), text, first);
        });
        out.textures_delta.clear();
        result
    }

    fn key(k: egui::Key) -> egui::Event {
        egui::Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: Default::default() }
    }

    fn rig() -> egui::Context {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        ctx
    }

    #[test]
    fn typing_then_enter_keeps_the_name() {
        let ctx = rig();
        let mut text = "Footstep".to_string();
        assert_eq!(frame(&ctx, &mut text, true, vec![], 0.0), NameBox::Open);
        assert_eq!(frame(&ctx, &mut text, false, vec![egui::Event::Text("Jump".into())], 0.1), NameBox::Open);
        assert_eq!(text, "Jump", "the first frame selected the whole name, so typing replaces it");
        assert_eq!(frame(&ctx, &mut text, false, vec![key(egui::Key::Enter)], 0.2), NameBox::Keep);
    }

    #[test]
    fn escape_cancels() {
        let ctx = rig();
        let mut text = "Idle".to_string();
        frame(&ctx, &mut text, true, vec![], 0.0);
        assert_eq!(frame(&ctx, &mut text, false, vec![key(egui::Key::Escape)], 0.1), NameBox::Cancel);
    }

    #[test]
    fn clicking_away_keeps_the_name() {
        let ctx = rig();
        let mut text = "Run".to_string();
        frame(&ctx, &mut text, true, vec![], 0.0);
        frame(&ctx, &mut text, false, vec![], 0.1);
        let away = egui::pos2(300.0, 150.0);
        let press = vec![egui::Event::PointerMoved(away), egui::Event::PointerButton { pos: away, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }];
        assert_eq!(frame(&ctx, &mut text, false, press, 0.2), NameBox::Keep);
    }

    #[test]
    fn names_stop_at_sixty_characters() {
        let ctx = rig();
        let mut text = String::new();
        frame(&ctx, &mut text, true, vec![], 0.0);
        frame(&ctx, &mut text, false, vec![egui::Event::Text("x".repeat(80))], 0.1);
        assert_eq!(text.chars().count(), MAX_NAME);
    }
}
