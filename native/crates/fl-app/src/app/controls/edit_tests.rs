//! Text boxes take a press anywhere in the box that is painted for them, and a highlight can start from either end of one.

use super::{edit_in, edit_lines_in, Skin};
use crate::app::shell::theme::{Look, Palette, Themes};
use egui::{pos2, vec2, Event, Id, PointerButton, Pos2, Rect};

fn palette() -> Palette {
    Palette::from_theme(&Themes::from_json(&serde_json::from_str(crate::app::shell::data::THEMES).unwrap()).list[0])
}

/// Draws `show` while the pointer presses at `from`, goes to `to` and lets go. Gives back what is highlighted in box `id`, if it has the keyboard.
fn drag(id: Id, from: Pos2, to: Pos2, mut show: impl FnMut(&mut egui::Ui)) -> Option<(usize, usize)> {
    let ctx = egui::Context::default();
    crate::app::shell::fonts::install(&ctx);
    ctx.add_plugin(super::one_line::OneLine::default());
    let mut t = 0.0;
    let mut frame = |events: Vec<Event>| {
        t += 0.1;
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0))), time: Some(t), events, ..Default::default() };
        ctx.run_ui(raw, |ui| show(ui)).textures_delta.clear();
    };
    let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    frame(vec![]);
    frame(vec![Event::PointerMoved(from)]);
    frame(vec![press(from, true)]);
    for k in 1..=5 {
        frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / 5.0))]);
    }
    frame(vec![press(to, false)]);
    frame(vec![]);
    if !ctx.memory(|m| m.has_focus(id)) {
        return None;
    }
    let r = egui::text_edit::TextEditState::load(&ctx, id)?.cursor.char_range()?;
    Some((r.secondary.index.into(), r.primary.index.into()))
}

#[test]
fn a_highlight_starts_anywhere_in_the_box_and_goes_either_way() {
    let id = Id::unique("box");
    let r = Rect::from_min_size(pos2(50.0, 50.0), vec2(200.0, 32.0));
    let words = Rect::from_min_max(r.min + vec2(33.0, 1.0), r.max - vec2(10.0, 4.0));
    for lines in [false, true] {
        let show = |ui: &mut egui::Ui| {
            let mut text = "hello".to_string();
            if lines {
                edit_lines_in(ui, r, words, egui::TextEdit::multiline(&mut text).desired_rows(1).id(id));
            } else {
                let resp = edit_in(ui, r, words, egui::TextEdit::singleline(&mut text).id(id));
                assert_eq!(resp.rect, r, "the box that is pressed is the box that is painted");
            }
        };
        // Drifting off the line on the way doesn't drop a highlight in a box of one line.
        if !lines {
            let (left, right) = (pos2(r.left() + 2.0, r.center().y), pos2(r.right() - 2.0, r.center().y));
            for off in [-60.0, -12.0, 12.0, 60.0] {
                assert_eq!(drag(id, right, left + vec2(0.0, off), show), Some((5, 0)), "from the right, ending {off} off the line");
                assert_eq!(drag(id, left, right + vec2(0.0, off), show), Some((0, 5)), "from the left, ending {off} off the line");
            }
        }
        for y in if lines { vec![words.top() + 8.0] } else { vec![r.top() + 2.0, r.center().y, r.bottom() - 2.0] } {
            let (left, right) = (pos2(r.left() + 2.0, y), pos2(r.right() - 2.0, y));
            assert_eq!(drag(id, left, right, show), Some((0, 5)), "from the left at {y}, lines {lines}");
            assert_eq!(drag(id, right, left, show), Some((5, 0)), "from the right at {y}, lines {lines}");
        }
    }
}

/// A box nobody told us about, made straight from egui, is held to its line as well.
#[test]
fn a_plain_box_of_one_line_keeps_its_highlight_when_the_hand_drifts() {
    let id = Id::unique("plain");
    let mut show = |ui: &mut egui::Ui| {
        let mut text = "hello".to_string();
        ui.put(Rect::from_min_size(pos2(50.0, 50.0), vec2(200.0, 24.0)), egui::TextEdit::singleline(&mut text).id(id));
    };
    assert_eq!(drag(id, pos2(240.0, 62.0), pos2(52.0, 90.0), &mut show), Some((5, 0)));
}

#[test]
fn a_number_box_is_highlighted_from_its_edges_and_a_press_picks_it_all() {
    let (pal, id) = (palette(), Id::unique("num"));
    let r = Rect::from_min_size(pos2(50.0, 50.0), vec2(90.0, 28.0));
    let show = |ui: &mut egui::Ui| {
        crate::app::edit::widgets::num_field(ui, Skin::new(&pal, Look::Cosy), id, "1234", "px", r, 1.0, false);
    };
    let (left, right) = (pos2(r.left() + 2.0, r.center().y), pos2(r.right() - 3.0, r.center().y));
    assert_eq!(drag(id, left, right, show), Some((0, 4)));
    assert_eq!(drag(id, right, left, show), Some((4, 0)), "from on the px");
    for at in [left, right] {
        assert_eq!(drag(id, at, at, show), Some((0, 4)), "one press is ready to type over");
    }
}

/// A box painted round a smaller text box has a dead edge, where a press lets go of the words. `edit_in` is the way round it.
#[test]
fn no_text_box_is_smaller_than_the_box_painted_for_it() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() { walk(&p, out) } else if p.extension().is_some_and(|x| x == "rs") { out.push(p) }
        }
    }
    let mut files = Vec::new();
    walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    let mut bad = Vec::new();
    for f in files.iter().filter(|f| !f.ends_with("controls/edit_tests.rs")) {
        let src = std::fs::read_to_string(f).unwrap();
        for (at, _) in src.match_indices("TextEdit::singleline(").chain(src.match_indices("TextEdit::multiline(")) {
            let made = &src[at..at + src[at..].find(';').unwrap_or(0)];
            if made.contains(".margin(0.0)") || made.contains(".margin(egui::Margin::ZERO)") || made.contains(".margin(Margin::ZERO)") {
                bad.push(format!("{}:{}", f.display(), src[..at].lines().count()));
            }
        }
    }
    assert!(bad.is_empty(), "use controls::edit_in (or edit_lines_in) for these: {bad:#?}");
}
