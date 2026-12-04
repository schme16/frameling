//! The canvas's own settings, which Preferences holds: what the wheel does, whether Ctrl takes bigger zoom steps, how fast the
//! wheel zooms, and whether a tap of Space plays (`canvas.wheel`, `canvas.wheelCtrl`, `canvas.zoomSpeed`, `canvas.spaceTap` in
//! `src/canvas/choices.ts`); and the person's own shortcut changes, which the canvas's key reading goes through.

use fl_doc::choices::Choices;
use fl_doc::keys::Overrides;

use crate::app::canvas::wheel::{WheelCtrl, WheelMode, ZoomSpeed};
use crate::app::canvas::CanvasView;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanvasSettings {
    pub wheel_mode: WheelMode,
    pub wheel_ctrl: WheelCtrl,
    pub zoom_speed: ZoomSpeed,
    /// A quick tap of Space plays or pauses (`play`), or does nothing (`pan-only`).
    pub space_tap_plays: bool,
}

impl CanvasSettings {
    /// What the remembered answers (or their usual ones) say. An answer nobody knows is the usual one.
    pub fn read(c: &Choices) -> CanvasSettings {
        let get = |id: &str| c.current_choice(id).unwrap_or_default();
        CanvasSettings {
            wheel_mode: if get("canvas.wheel") == "scroll" { WheelMode::Scroll } else { WheelMode::Zoom },
            wheel_ctrl: if get("canvas.wheelCtrl") == "bigger" { WheelCtrl::Bigger } else { WheelCtrl::Same },
            zoom_speed: match get("canvas.zoomSpeed").as_str() {
                "slow" => ZoomSpeed::Slow,
                "fast" => ZoomSpeed::Fast,
                _ => ZoomSpeed::Normal,
            },
            space_tap_plays: get("canvas.spaceTap") != "pan-only",
        }
    }

    /// Hands them to the canvas, with the person's shortcut changes on top of the set they picked.
    pub fn apply(&self, canvas: &mut CanvasView, overrides: &Overrides) {
        canvas.wheel_mode = self.wheel_mode;
        canvas.wheel_ctrl = self.wheel_ctrl;
        canvas.zoom_speed = self.zoom_speed;
        canvas.space_tap_plays = self.space_tap_plays;
        if &canvas.overrides != overrides {
            canvas.overrides = overrides.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::prefs::choices;
    use crate::app::shell::data;

    #[test]
    fn the_usual_answers_are_the_canvas_defaults() {
        let (_, defs) = data::load_catalogue();
        let c = choices::load(&defs, false);
        let s = CanvasSettings::read(&c);
        assert_eq!(s, CanvasSettings { wheel_mode: WheelMode::Zoom, wheel_ctrl: WheelCtrl::Same, zoom_speed: ZoomSpeed::Normal, space_tap_plays: true });
        assert_eq!((CanvasView::new().wheel_mode, CanvasView::new().wheel_ctrl, CanvasView::new().zoom_speed), (s.wheel_mode, s.wheel_ctrl, s.zoom_speed));
    }

    #[test]
    fn each_answer_reaches_the_canvas() {
        let (_, defs) = data::load_catalogue();
        let c = choices::load(&defs, false);
        c.set_choice("canvas.wheel", Some("scroll"));
        c.set_choice("canvas.wheelCtrl", Some("bigger"));
        c.set_choice("canvas.zoomSpeed", Some("fast"));
        c.set_choice("canvas.spaceTap", Some("pan-only"));
        let mut canvas = CanvasView::new();
        let mut own = Overrides::new();
        own.insert("view.zoomIn".into(), vec!["Mod+K".into()]);
        CanvasSettings::read(&c).apply(&mut canvas, &own);
        assert_eq!((canvas.wheel_mode, canvas.wheel_ctrl, canvas.zoom_speed, canvas.space_tap_plays), (WheelMode::Scroll, WheelCtrl::Bigger, ZoomSpeed::Fast, false));
        assert_eq!(canvas.overrides, own);
    }

    #[test]
    fn an_unknown_answer_is_the_usual_one() {
        let (_, defs) = data::load_catalogue();
        let c = choices::load(&defs, false);
        c.set_choice("canvas.wheel", Some("sideways"));
        c.set_choice("canvas.zoomSpeed", Some("warp"));
        let s = CanvasSettings::read(&c);
        assert_eq!((s.wheel_mode, s.zoom_speed), (WheelMode::Zoom, ZoomSpeed::Normal));
    }
}
