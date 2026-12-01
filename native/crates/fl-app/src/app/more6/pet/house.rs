//! Quill's house as a window of its own. It is an extra egui window (a "viewport", like the second window), so it can sit on another screen
//! and stay there while you draw. What's in it is the same house as the docked panel (`panel.rs`): the room, his things, his presents, and now
//! his tricks. What makes it a window of its own is here: where it sits and how big it is is remembered, and it is the one place that has
//! a door, since where he is (here, on the canvas, out helping) is settled for the whole app in `presence.rs` and `mascot/stage.rs`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use egui::{Context, ViewportBuilder, ViewportClass, ViewportCommand, ViewportId};
use fl_doc::store::Store;
use serde_json::{json, Value};

use super::panel::QuillPetPanel;
use super::Shared;
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::Shell;

/// The smallest it goes: the room needs this much to hold him and the door.
pub const MIN_SIZE: (f32, f32) = (320.0, 440.0);
/// How big it is the first time.
pub const START_SIZE: (f32, f32) = (400.0, 660.0);

/// Where the window was left. A place is only known where the system lets an app say or read one (not on Wayland), so it can be missing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Saved {
    pub pos: Option<(f32, f32)>,
    pub size: (f32, f32),
}

impl Saved {
    pub fn to_json(self) -> Value {
        let mut v = json!({"w": self.size.0.round(), "h": self.size.1.round()});
        if let Some((x, y)) = self.pos {
            v["x"] = json!(x.round());
            v["y"] = json!(y.round());
        }
        v
    }

    /// Reads what was saved. Anything damaged is as good as nothing.
    pub fn from_json(v: &Value) -> Option<Saved> {
        let n = |k: &str| v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite()).map(|x| x as f32);
        let size = (n("w")?, n("h")?);
        let pos = match (n("x"), n("y")) {
            (Some(x), Some(y)) => Some((x, y)),
            _ => None,
        };
        Some(Saved { pos, size })
    }
}

/// What to open the window at: the size kept in bounds, and the place only when it is somewhere a person could still reach it.
pub fn fit(saved: Option<Saved>) -> Saved {
    let Some(s) = saved else { return Saved { pos: None, size: START_SIZE } };
    let size = (s.size.0.clamp(MIN_SIZE.0, 4000.0), s.size.1.clamp(MIN_SIZE.1, 4000.0));
    // Screens to the left of or above the main one have negative places, so a few screens' worth either way counts. Past that it is a
    // screen that has gone, and the system puts the window somewhere it can be reached.
    let reach = -6000.0..16000.0;
    let pos = s.pos.filter(|(x, y)| reach.contains(x) && reach.contains(y));
    Saved { pos, size }
}

fn file() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("quill-house.json"))
}

fn read() -> Option<Saved> {
    file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| Saved::from_json(&v))
}

fn write(s: Saved) {
    if let Some(p) = file() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = crate::app::files::disk::write_atomic(&p, s.to_json().to_string().as_bytes());
    }
}

/// The window's name to egui: the same one every time, so it is the same window.
fn viewport() -> ViewportId {
    ViewportId::from_hash_of("frameling-quill-house")
}

pub struct HouseWindow {
    shared: Rc<Shared>,
    panel: QuillPetPanel,
    store: Rc<RefCell<Store>>,
    open: bool,
    /// The place and size as last saved, and as they are now (saved a moment after they stop changing).
    saved: Option<Saved>,
    now: Option<Saved>,
    changed_at: Option<Instant>,
    /// The window has been asked to come to the front.
    raise: bool,
}

impl HouseWindow {
    pub fn new(shared: Rc<Shared>, store: Rc<RefCell<Store>>) -> HouseWindow {
        let panel = QuillPetPanel::new(shared.clone(), store.clone()).windowed();
        HouseWindow { shared, panel, store, open: false, saved: read(), now: None, changed_at: None, raise: false }
    }

    /// Opens his house, or brings it to the front when it already is.
    pub fn show(&mut self) {
        if self.open {
            self.raise = true;
        }
        self.open = true;
        self.shared.window_open.set(true);
    }

    pub fn close(&mut self) {
        self.flush();
        self.open = false;
        self.shared.window_open.set(false);
    }

    /// Saves the place and size now, if they changed.
    fn flush(&mut self) {
        if let Some(n) = self.now {
            if self.saved != Some(n) {
                write(n);
                self.saved = Some(n);
            }
        }
        self.changed_at = None;
    }

    /// Each frame, from the main window's pass.
    pub fn frame(&mut self, ctx: &Context, shell: &mut Shell) {
        if !self.open {
            self.shared.window_open.set(false);
            return;
        }
        self.shared.window_open.set(true);
        let start = fit(self.saved);
        let mut b = ViewportBuilder::default().with_title("Quill's house").with_inner_size([start.size.0, start.size.1]).with_min_inner_size([MIN_SIZE.0, MIN_SIZE.1]).with_app_id("frameling");
        if let Some((x, y)) = start.pos {
            b = b.with_position([x, y]);
        }
        if std::mem::take(&mut self.raise) {
            ctx.send_viewport_cmd_to(viewport(), ViewportCommand::Focus);
        }
        let (pal, look) = (shell.palette().clone(), shell.look());
        let (mut closed, mut seen): (bool, Option<Saved>) = (false, None);
        let store = self.store.clone();
        let panel = &mut self.panel;
        ctx.show_viewport_immediate(viewport(), b, |ui, class| {
            if ui.input(|i| i.viewport().close_requested()) {
                closed = true;
            }
            let (outer, inner) = ui.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect));
            if let Some(inner) = inner {
                seen = Some(Saved { pos: outer.map(|o| (o.min.x, o.min.y)), size: (inner.width(), inner.height()) });
            }
            let mut body = |ui: &mut egui::Ui| {
                let mut cx = PanelCx { store: &store, shell: &mut *shell, pal: pal.clone(), look };
                panel.ui(ui, &mut cx);
            };
            if class == ViewportClass::EmbeddedWindow {
                body(ui);
            } else {
                egui::CentralPanel::default().frame(egui::Frame::new().fill(pal.panel)).show(ui, |ui| body(ui));
            }
        });
        if closed {
            self.close();
            return;
        }
        // Remember where it was put, a moment after it stops moving, so dragging it about doesn't write a file a frame.
        if let Some(s) = seen {
            let moved = self.now.map_or(true, |n| differs(n, s));
            self.now = Some(s);
            if moved && self.saved.map_or(true, |k| differs(k, s)) {
                self.changed_at = Some(Instant::now());
            }
        }
        if let Some(t) = self.changed_at {
            if t.elapsed() >= Duration::from_millis(600) {
                self.flush();
            } else {
                ctx.request_repaint_after(Duration::from_millis(650));
            }
        }
    }
}

/// Whether two places or sizes are different enough to be worth remembering (a pixel of wobble is not).
pub fn differs(a: Saved, b: Saved) -> bool {
    let far = |p: f32, q: f32| (p - q).abs() >= 1.0;
    let pos = match (a.pos, b.pos) {
        (Some((x, y)), Some((u, v))) => far(x, u) || far(y, v),
        (None, None) => false,
        _ => true,
    };
    pos || far(a.size.0, b.size.0) || far(a.size.1, b.size.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_time_it_opens_at_its_own_size_wherever_the_system_likes() {
        assert_eq!(fit(None), Saved { pos: None, size: START_SIZE });
    }

    #[test]
    fn where_it_was_left_is_where_it_comes_back() {
        let s = Saved { pos: Some((2100.0, 140.0)), size: (420.0, 700.0) };
        assert_eq!(fit(Some(s)), s);
        // A screen to the left of the main one has a negative place and is fine.
        let left = Saved { pos: Some((-1500.0, 20.0)), size: (420.0, 700.0) };
        assert_eq!(fit(Some(left)), left);
    }

    #[test]
    fn a_size_that_is_too_small_or_silly_is_brought_into_bounds() {
        let tiny = fit(Some(Saved { pos: None, size: (10.0, 10.0) }));
        assert_eq!(tiny.size, MIN_SIZE);
        let huge = fit(Some(Saved { pos: None, size: (90000.0, 90000.0) }));
        assert_eq!(huge.size, (4000.0, 4000.0));
    }

    #[test]
    fn a_place_nobody_could_reach_is_dropped_but_the_size_is_kept() {
        for pos in [(-9000.0, 10.0), (20.0, -9000.0), (99999.0, 0.0), (0.0, 40000.0)] {
            let got = fit(Some(Saved { pos: Some(pos), size: (400.0, 600.0) }));
            assert_eq!(got.pos, None, "{pos:?}");
            assert_eq!(got.size, (400.0, 600.0));
        }
    }

    #[test]
    fn it_survives_the_file_and_damage_in_it() {
        let s = Saved { pos: Some((10.0, 20.0)), size: (400.0, 600.0) };
        assert_eq!(Saved::from_json(&s.to_json()), Some(s));
        let no_place = Saved { pos: None, size: (400.0, 600.0) };
        assert_eq!(Saved::from_json(&no_place.to_json()), Some(no_place));
        assert_eq!(Saved::from_json(&json!({"w": 400.0})), None);
        assert_eq!(Saved::from_json(&json!({"w": "wide", "h": 5})), None);
        assert_eq!(Saved::from_json(&json!([1, 2])), None);
        assert_eq!(Saved::from_json(&json!({"w": 400.0, "h": 600.0, "x": 5.0})).map(|s| s.pos), Some(None), "half a place is no place");
    }

    #[test]
    fn a_pixel_of_wobble_is_not_a_change() {
        let a = Saved { pos: Some((10.0, 20.0)), size: (400.0, 600.0) };
        assert!(!differs(a, Saved { pos: Some((10.4, 19.7)), size: (400.3, 600.0) }));
        assert!(differs(a, Saved { pos: Some((12.0, 20.0)), size: (400.0, 600.0) }));
        assert!(differs(a, Saved { pos: Some((10.0, 20.0)), size: (400.0, 640.0) }));
        assert!(differs(a, Saved { pos: None, size: (400.0, 600.0) }));
    }
}
