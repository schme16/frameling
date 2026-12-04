//! The status bar: a thin bar along the bottom of the window (`src/ui/StatusBar.tsx`) with the zoom, whether the page is turned, the page
//! size, the speed, the frame and snapping, and a friendly tip that changes now and then. Each part opens what it is telling you about.
//! The Tips preference turns the tip on and off; View > Status bar turns the whole bar on and off.

#![allow(deprecated)]

use crate::app::shell::theme::{font, Look};
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::layout;
use crate::app::shell::Shell;
use egui::{pos2, vec2, Color32, Rect, Sense, Stroke, Ui};

/// How tall the bar is.
pub const HEIGHT: f32 = 30.0;

/// How long a tip stays up before the next one, in seconds.
const TIP_SECONDS: f64 = 14.0;

/// The friendly tips (`src/ui/tips.ts`). `{key:command.id}` is that command's shortcut.
pub const TIPS: [&str; 14] = [
    "Press {key:view.commandPalette} to find anything. Just type what you want to do.",
    "Press F1 over anything to read about it.",
    "Made a mistake? {key:edit.undo} takes it back, as many times as you like.",
    "Hold Space and drag to slide the canvas around.",
    "Hold Alt and drag on the canvas to turn the page to any angle. Alt and click still picks a colour.",
    "Drag a panel tab to another side to move it. It remembers where you put it.",
    "Rest your mouse on a button to see what it does, and its shortcut.",
    "Press Draw, Animate or Pixel at the top to change the layout. {key:view.workspace.pixel} jumps straight to Pixel.",
    "Making pixel art? The Preview panel plays it at real size while you draw. Try the Pixel workspace.",
    "Every shortcut can be changed in Preferences, under Keyboard.",
    "Try the other look in Preferences. Cosy is soft, crisp is sharp.",
    "Press the name at the top to rename your drawing.",
    "You can leave the welcome sheet off. Turn it back on in Preferences.",
    "Twelve frames a second feels hand-drawn. Twenty-four feels like film.",
];

/// A tip's words, with each `{key:command}` swapped for that command's shortcut (or "the menu" when it has none).
pub fn tip_text(tip: &str, key_of: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = tip;
    while let Some(at) = rest.find("{key:") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 5..];
        match after.find('}') {
            Some(end) => {
                out.push_str(&key_of(&after[..end]).filter(|k| !k.is_empty()).unwrap_or_else(|| "the menu".to_string()));
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[at..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Which tip is up at `seconds` after the bar began, given where it began and how many presses on it have moved it on.
pub fn tip_index(start: usize, presses: usize, seconds: f64, count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    (start + presses + (seconds.max(0.0) / TIP_SECONDS) as usize) % count
}

/// What the bar says, taken from the open drawing and the view each frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub zoom: String,
    /// How the view is turned or flipped ("turned 30 degrees"), None when straight; and whether it is flipped.
    pub turned: Option<(String, bool)>,
    pub size: String,
    /// The page size is in art pixels (the Pixel workspace, or a pixel layer).
    pub pixel: bool,
    pub animated: bool,
    pub fps: String,
    pub frame: String,
    pub snap_on: bool,
}

/// The zoom as the bar says it: the page's own percent, or in the Pixel workspace the percent of an art pixel (800% is eight screen pixels to
/// each one), when the picked layer is a pixel layer of `pixel_size` stage pixels to each.
pub fn zoom_text(zoom: f64, pixel_workspace: bool, pixel_size: f64) -> String {
    let z = if pixel_workspace && pixel_size > 0.0 { zoom * 100.0 / pixel_size.max(1.0) } else { zoom * 100.0 };
    format!("{}%", z.round() as i64)
}

pub struct StatusBar {
    start: usize,
    presses: usize,
    born: Option<f64>,
}

impl Default for StatusBar {
    fn default() -> Self {
        StatusBar { start: 0, presses: 0, born: None }
    }
}

impl StatusBar {
    /// Draws the bar along the bottom of `ui`, inside the window (the panels and the canvas share what is left).
    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, f: &Facts) {
        let pal = shell.palette().clone();
        let look = shell.look();
        let m = look.metrics();
        let now = ui.input(|i| i.time);
        let born = *self.born.get_or_insert(now);
        let fill = if look == Look::Crisp { pal.panel } else { pal.bg };
        let frame = egui::Frame::NONE.fill(fill).inner_margin(egui::Margin::symmetric((m.pad + 4.0) as i8, 0));
        let show_tip = shell.prefs.show_tips;
        let text_size = m.fs_small;
        egui::Panel::bottom("shell-status-bar").frame(frame).exact_size(HEIGHT).show_separator_line(false).show(ui, |ui| {
            let bar = ui.max_rect();
            if look == Look::Crisp {
                ui.painter().line_segment([bar.left_top(), bar.right_top()], Stroke::new(1.0, pal.line));
            }
            let mut x = bar.left();
            let mut chip = |ui: &mut Ui, shell: &mut Shell, id: &str, icon: &str, text: &str, title: &str, desc: &str, cmd: Option<&str>, dim: bool| {
                let g = layout(ui.painter(), text, font(look, 600, text_size), if dim { pal.faint } else { pal.muted });
                let w = 8.0 + 14.0 + 6.0 + g.size().x + 8.0;
                let r = Rect::from_min_size(pos2(x, bar.top() + 3.0), vec2(w, bar.height() - 6.0));
                let resp = ui.interact(r, egui::Id::new(("status-chip", id)), if cmd.is_some() { Sense::click() } else { Sense::hover() });
                if cmd.is_some() {
                    crate::app::shell::pointer::hand(&resp);
                }
                let hot = resp.hovered() && cmd.is_some();
                if hot {
                    ui.painter().rect_filled(r, m.radius_small, pal.hover_bg);
                }
                let ink = if hot { pal.text } else if dim { pal.faint } else { pal.muted };
                shell.icons_mut().paint_at(ui, icon, pos2(r.left() + 8.0 + 7.0, r.center().y), 14.0, ink);
                let g = layout(ui.painter(), text, font(look, 600, text_size), ink);
                ui.painter().galley(pos2(r.left() + 8.0 + 14.0 + 6.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                x += w + 6.0;
                resp.clone().tip_full(title, Some(desc), &[]);
                if let (true, Some(c)) = (resp.clicked(), cmd) {
                    shell.request(c);
                }
            };
            chip(ui, shell, "zoom", "zoom", &f.zoom, "Zoom", "How big the canvas looks. Press to jump back to a good size.", Some("view.zoom100"), false);
            match &f.turned {
                None => chip(ui, shell, "turn", "rotate", "Straight", "Turn the page", "Hold Alt and drag on the canvas to turn the page to any angle, like a sheet on your desk. Press here to turn it a little. Only the view changes.", Some("view.turnRight"), false),
                Some((words, flip)) => chip(ui, shell, "turn", if *flip { "mirror" } else { "rotate" }, &format!("View {words}"), "The view is turned", "Only how you look at the page: your drawing and exports are not changed. Press to turn it back straight.", Some("view.resetTurn"), false),
            }
            chip(ui, shell, "size", if f.pixel { "pixel" } else { "image" }, &f.size, "Drawing size", "Press to change the page size.", Some("document.settings"), false);
            if f.animated {
                chip(ui, shell, "fps", "film", &f.fps, "Frames per second", "Press to change how many drawings show each second.", Some("document.settings"), false);
                chip(ui, shell, "frame", "timeline", &f.frame, "Current frame", "Press to bring the Timeline out in front.", Some("view.panel.timeline"), false);
            } else {
                chip(ui, shell, "anim", "film", "Add animation", "Add animation", "Give this drawing frames, a timeline and playback. What you have drawn stays as frame 1.", Some("animation.add"), false);
            }
            chip(ui, shell, "snap", "magnet", if f.snap_on { "Snap on" } else { "Snap off" }, "Snapping", "Pick what things snap to: the page, guides, the grid, other shapes, perspective lines, pixels.", Some("view.snapOptions"), !f.snap_on);
            if show_tip {
                let key_of = |id: &str| shell.registry.get_command(id).map(|c| shell.caps(&c).join("+"));
                let words = tip_text(TIPS[tip_index(self.start, self.presses, now - born, TIPS.len())], &key_of);
                let g = layout(ui.painter(), &words, font(look, 400, text_size), pal.muted);
                let room = (bar.right() - x - 24.0).max(40.0);
                // The tip is cut short at the right rather than run into the chips.
                let g = if g.size().x + 14.0 + 6.0 + 8.0 > room { crate::app::shell::widgets::layout_fit(ui.painter(), &words, font(look, 400, text_size), pal.muted, (room - 28.0).max(20.0), false) } else { g };
                let w = 8.0 + 14.0 + 6.0 + g.size().x + 8.0;
                let r = Rect::from_min_size(pos2((bar.right() - w).max(x), bar.top() + 3.0), vec2(w, bar.height() - 6.0));
                let resp = ui.interact(r, egui::Id::new("status-tip"), Sense::click());
                crate::app::shell::pointer::hand(&resp);
                if resp.hovered() {
                    ui.painter().rect_filled(r, m.radius_small, pal.hover_bg);
                }
                shell.icons_mut().paint_at(ui, "tip", pos2(r.left() + 8.0 + 7.0, r.center().y), 14.0, pal.accent);
                ui.painter().galley(pos2(r.left() + 8.0 + 14.0 + 6.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                resp.clone().tip_full("Show another tip", None, &[]);
                if resp.clicked() {
                    self.presses += 1;
                }
                // A new tip is due now and then even when nothing else is moving.
                ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tip_names_the_shortcut_of_the_command_it_mentions() {
        let keys = |id: &str| (id == "edit.undo").then(|| "Ctrl+Z".to_string());
        assert_eq!(tip_text("Made a mistake? {key:edit.undo} takes it back.", &keys), "Made a mistake? Ctrl+Z takes it back.");
        assert_eq!(tip_text("Press {key:view.nope} to go.", &keys), "Press the menu to go.");
        assert_eq!(tip_text("No keys here.", &keys), "No keys here.");
        assert_eq!(tip_text("Open {key:edit", &keys), "Open {key:edit");
    }

    #[test]
    fn every_tip_in_the_list_is_plain_words_with_no_em_dash() {
        for t in TIPS {
            assert!(!t.contains('\u{2014}'), "{t}");
            assert!(t.len() > 20);
        }
    }

    #[test]
    fn the_tip_moves_on_every_fourteen_seconds_and_when_it_is_pressed() {
        assert_eq!(tip_index(3, 0, 0.0, 14), 3);
        assert_eq!(tip_index(3, 0, 13.9, 14), 3);
        assert_eq!(tip_index(3, 0, 14.0, 14), 4);
        assert_eq!(tip_index(3, 2, 28.0, 14), 7);
        assert_eq!(tip_index(13, 0, 14.0, 14), 0, "round the list");
        assert_eq!(tip_index(0, 0, 5.0, 0), 0);
    }

    #[test]
    fn the_zoom_is_the_art_pixels_percent_in_the_pixel_workspace() {
        assert_eq!(zoom_text(1.0, false, 8.0), "100%");
        assert_eq!(zoom_text(8.0, true, 8.0), "100%");
        assert_eq!(zoom_text(11.0 * 8.0, true, 8.0), "1100%");
        assert_eq!(zoom_text(0.5, true, 0.0), "50%");
    }
}
