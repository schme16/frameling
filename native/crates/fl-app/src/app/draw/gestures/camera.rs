//! The camera's actions and its tool (`src/camera/ops.ts`, `canvas.ts`, `commands.ts`): add one, move it with the Camera tool (drag its
//! frame to pan, its corners to zoom, its knob to turn), put it back to the whole stage, and look through it. Every change is one undo
//! step, and says why in plain words when it can't.

use super::ui::ToWin;
use crate::app::draw::{Cx, Draw};
use crate::app::snap::angle_steps;
use eframe::egui::{self, Color32, Pos2, Stroke};
use fl_doc::camera::{camera_frame_corners, camera_layer_of, camera_view_on, canvas_camera, clamp_zoom, new_camera_layer, plain_view, set_camera_key};
use fl_doc::jv::{f, list, s};
use fl_doc::store::{Store, UiPatch, UpdateOpts};
use fl_doc::symbols::{apply_mat, invert, Mat};
use fl_pen::stream::ToolPointer;
use serde_json::Value;

const KNOB_GAP: f64 = 26.0;
const HANDLE: f64 = 6.0;

/// What an action has to say, and how it should sound.
#[derive(Clone, Debug, PartialEq)]
pub struct Say {
    pub text: String,
    pub warn: bool,
}

fn warn(t: &str) -> Say {
    Say { text: t.into(), warn: true }
}

/// The stage's camera layer, if there is one (only the stage has a camera, not symbols).
pub fn stage_camera(doc: &Value) -> Option<&Value> {
    if !list(doc, "editing").is_empty() {
        return None;
    }
    camera_layer_of(doc)
}

/// Adds a camera layer on top, holding the plain view for the whole animation, and picks it. The words come back, to be said.
pub fn add_camera(store: &mut Store) -> Option<Say> {
    if !list(store.doc(), "editing").is_empty() {
        return Some(warn("The camera belongs to the main scene. Go back out of the symbol first."));
    }
    if let Some(have) = stage_camera(store.doc()) {
        let id = s(have, "id").unwrap_or("").to_string();
        store.set_ui(UiPatch { active_layer_id: Some(Some(id)), tool: Some("camera".into()), ..Default::default() });
        return Some(warn("There is already a camera. It is picked now."));
    }
    let mut made = String::new();
    store.update("Add a camera", |d| {
        let (layer, drawing) = new_camera_layer(d.doc(), "Camera");
        made = s(&layer, "id").unwrap_or("").to_string();
        let did = s(&drawing, "id").unwrap_or("").to_string();
        d.set(&fl_doc::path!["drawings"], &did, drawing);
        d.append(&fl_doc::path!["layers"], layer);
    }, UpdateOpts::default());
    store.set_ui(UiPatch { active_layer_id: Some(Some(made)), tool: Some("camera".into()), ..Default::default() });
    Some(Say { text: "Added a camera. Drag its frame to pan, its corners to zoom and its knob to turn. Change it on another frame and it glides there.".into(), warn: false })
}

/// Sets the camera view at the playhead: changes the key there, or makes one (keeping in-betweens going). `coalesce` merges a drag into
/// one undo step.
pub fn set_view(store: &mut Store, patch: &[(&str, f64)], label: &str, coalesce: Option<&str>) -> Option<Say> {
    let Some(cam) = stage_camera(store.doc()) else { return Some(warn("Add a camera first (Animation > Camera > Add a camera).")) };
    if fl_doc::jv::has(cam, "locked") {
        return Some(warn("The camera layer is locked. Unlock it in the timeline to move it."));
    }
    let id = s(cam, "id").unwrap_or("").to_string();
    let frame = store.ui().frame;
    let now = camera_view_on(store.doc(), cam, frame).unwrap_or_else(|| plain_view(store.doc()));
    let mut next = now.clone();
    for (k, v) in patch {
        next[*k] = fl_doc::jv::num(*v);
    }
    let zoom = clamp_zoom(f(&next, "zoom"));
    next["zoom"] = fl_doc::jv::num(zoom);
    let Some(li) = list(store.doc(), "layers").iter().position(|l| s(l, "id") == Some(id.as_str())) else { return None };
    store.update(label, |d| {
        set_camera_key(d.root(), li, frame, &next);
    }, UpdateOpts { coalesce: coalesce.map(String::from), ..Default::default() });
    None
}

/// Back to the whole stage on this frame.
pub fn reset_view(store: &mut Store) -> Option<Say> {
    let p = plain_view(store.doc());
    let patch: Vec<(&str, f64)> = ["x", "y", "zoom", "rotation"].iter().map(|k| (*k, f(&p, k))).collect();
    set_view(store, &patch, "Reset the camera", None)
}

/// Picks the camera layer and the Camera tool.
pub fn pick_camera(store: &mut Store) {
    if let Some(id) = stage_camera(store.doc()).and_then(|c| s(c, "id")).map(String::from) {
        store.set_ui(UiPatch { active_layer_id: Some(Some(id)), tool: Some("camera".into()), ..Default::default() });
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Grab {
    Pan,
    Zoom,
    Turn,
}

struct Drag {
    grab: Grab,
    start: (f64, f64),
    view: Value,
    through: Option<Mat>,
    key: String,
}

#[derive(Default)]
pub struct Camera {
    drag: Option<Drag>,
    count: u64,
}

impl Camera {
    pub fn pressed(&self) -> bool {
        self.drag.is_some()
    }
}

fn knob_point(c: &[(f64, f64)], zoom: f64) -> (f64, f64) {
    // Above the middle of the top edge, away from the frame's centre.
    let mid = ((c[0].0 + c[1].0) / 2.0, (c[0].1 + c[1].1) / 2.0);
    let ctr = ((c[0].0 + c[2].0) / 2.0, (c[0].1 + c[2].1) / 2.0);
    let (dx, dy) = (mid.0 - ctr.0, mid.1 - ctr.1);
    let len = dx.hypot(dy);
    let len = if len == 0.0 { 1.0 } else { len };
    (mid.0 + dx / len * (KNOB_GAP / zoom), mid.1 + dy / len * (KNOB_GAP / zoom))
}

fn hit(p: (f64, f64), doc: &Value, view: &Value, zoom: f64) -> Grab {
    let c = camera_frame_corners(doc, view);
    let r = (HANDLE + 4.0) / zoom;
    let k = knob_point(&c, zoom);
    if (p.0 - k.0).hypot(p.1 - k.1) <= r + 2.0 / zoom {
        return Grab::Turn;
    }
    if c.iter().any(|q| (p.0 - q.0).hypot(p.1 - q.1) <= r) {
        return Grab::Zoom;
    }
    Grab::Pan
}

fn angle_deg(a: (f64, f64), b: (f64, f64)) -> f64 {
    (b.1 - a.1).atan2(b.0 - a.0) * 180.0 / std::f64::consts::PI
}

fn snap(deg: f64, on: bool) -> f64 {
    if on {
        (deg / 15.0).round() * 15.0
    } else {
        (deg * 10.0).round() / 10.0
    }
}

impl Draw {
    fn say_cam(&mut self, say: Option<Say>) {
        if let Some(sy) = say {
            self.says.push(sy.text);
        }
    }

    pub(super) fn camera_down(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let doc = cx.store.doc();
        let Some(cam) = stage_camera(doc) else { return self.hints.push("Add a camera first (Animation > Camera > Add a camera).".into()) };
        if fl_doc::jv::has(cam, "locked") {
            return self.hints.push("The camera layer is locked. Unlock it in the timeline to move it.".into());
        }
        let Some(view) = camera_view_on(doc, cam, cx.store.ui().frame) else { return self.hints.push("The camera has no key on this frame. Add one in the timeline first.".into()) };
        let through = canvas_camera(doc, cx.store.ui().frame, cx.camera);
        let grab = if through.is_some() { Grab::Pan } else { hit((e.x, e.y), doc, &view, cx.zoom) };
        self.gest.camera.count += 1;
        let key = format!("camera-{}", self.gest.camera.count);
        self.gest.camera.drag = Some(Drag { grab, start: (e.x, e.y), view, through, key });
        self.live_changed = true;
    }

    pub(super) fn camera_move(&mut self, e: &ToolPointer, cx: &mut Cx) {
        let Some(d) = self.gest.camera.drag.as_ref() else { return };
        let (grab, start, v, through, key) = (d.grab, d.start, d.view.clone(), d.through, d.key.clone());
        let say = if let Some(th) = through {
            // The tool gets stage points through the camera as it is now; map them back through the camera as it was, so the scene
            // follows the pointer without feeding back on itself.
            let now = canvas_camera(cx.store.doc(), cx.store.ui().frame, cx.camera).unwrap_or(th);
            let (nx, ny) = apply_mat(&now, e.x, e.y);
            let raw = apply_mat(&invert(&th), nx, ny);
            let a = apply_mat(&th, start.0, start.1);
            let b = apply_mat(&th, raw.0, raw.1);
            if e.shift {
                set_view(cx.store, &[("zoom", f(&v, "zoom") * 2f64.powf(-(b.1 - a.1) / 200.0))], "Zoom the camera", Some(&key))
            } else if e.alt {
                set_view(cx.store, &[("rotation", snap(f(&v, "rotation") + (b.0 - a.0) * 0.3, false))], "Turn the camera", Some(&key))
            } else {
                set_view(cx.store, &[("x", f(&v, "x") - (raw.0 - start.0)), ("y", f(&v, "y") - (raw.1 - start.1))], "Move the camera", Some(&key))
            }
        } else if grab == Grab::Pan {
            set_view(cx.store, &[("x", f(&v, "x") + (e.x - start.0)), ("y", f(&v, "y") + (e.y - start.1))], "Move the camera", Some(&key))
        } else if grab == Grab::Zoom {
            let c = (f(&v, "x"), f(&v, "y"));
            let r0 = (start.0 - c.0).hypot(start.1 - c.1);
            let r0 = if r0 == 0.0 { 1.0 } else { r0 };
            let r1 = 1f64.max((e.x - c.0).hypot(e.y - c.1));
            set_view(cx.store, &[("zoom", f(&v, "zoom") * (r0 / r1))], "Zoom the camera", Some(&key))
        } else {
            let c = (f(&v, "x"), f(&v, "y"));
            let turn = angle_deg(c, (e.x, e.y)) - angle_deg(c, start);
            let steps = {
                let sc = self.snap_cx(cx.store);
                angle_steps(&sc)
            };
            set_view(cx.store, &[("rotation", snap(f(&v, "rotation") + turn, e.shift && steps))], "Turn the camera", Some(&key))
        };
        self.say_cam(say);
        self.live_changed = true;
    }

    pub(super) fn camera_up(&mut self) {
        self.gest.camera.drag = None;
        self.live_changed = true;
    }

    /// The frame of what the camera sees, with the handles when the Camera tool is in hand (`drawCameraFrame`, the dimmed look).
    pub(super) fn camera_paint(&self, painter: &egui::Painter, to: ToWin, zoom: f64, store: &Store, ink: Color32, tool: &str) {
        let ui = store.ui();
        if ui.playing || !list(store.doc(), "editing").is_empty() {
            return;
        }
        let Some(cam) = stage_camera(store.doc()).filter(|c| c.get("visible") != Some(&Value::Bool(false))) else { return };
        let Some(view) = camera_view_on(store.doc(), cam, ui.frame) else { return };
        let active = ui.active_layer_id.as_deref() == s(cam, "id") && tool == "camera";
        let c = camera_frame_corners(store.doc(), &view);
        let pts: Vec<Pos2> = c.iter().map(|p| to(*p)).collect();
        painter.add(egui::Shape::closed_line(pts.clone(), Stroke::new(2.0, ink)));
        let label = format!("Camera {}%", (f(&view, "zoom") * 100.0).round());
        let g = painter.layout_no_wrap(label, egui::FontId::proportional(11.0), Color32::WHITE);
        let tab = egui::Rect::from_min_size(pts[0] - egui::vec2(0.0, 16.0), egui::vec2(g.size().x + 10.0, 16.0));
        painter.rect_filled(tab, 0.0, ink);
        painter.galley(tab.min + egui::vec2(5.0, 1.0), g, Color32::WHITE);
        if !active {
            return;
        }
        for p in &pts {
            let r = egui::Rect::from_center_size(*p, egui::vec2(HANDLE as f32 * 2.0, HANDLE as f32 * 2.0));
            painter.rect(r, 0.0, Color32::WHITE, Stroke::new(1.5, ink), egui::StrokeKind::Middle);
        }
        let k = knob_point(&c, zoom);
        let mid = ((c[0].0 + c[1].0) / 2.0, (c[0].1 + c[1].1) / 2.0);
        painter.line_segment([to(mid), to(k)], Stroke::new(1.5, ink));
        painter.circle(to(k), 6.0, Color32::from_rgb(0xff, 0xc9, 0x4a), Stroke::new(1.5, Color32::from_rgb(0x1d, 0x1b, 0x26)));
    }
}

use crate::app::ask::{Queue as Asks, ToastOpts};
use crate::app::canvas::commands::{Act, Queue as Acts, Shared};
use crate::app::shell::commands::{CommandTable, Handler};
use std::cell::RefCell;
use std::rc::Rc;

/// The camera's commands (`src/camera/commands.ts`): add one, pick it, put it back to the whole stage, and look through it.
pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, asks: &Asks, acts: &Acts, shared: &Rc<Shared>) {
    let has_camera = |st: &Rc<RefCell<Store>>| {
        let st = st.clone();
        move || st.try_borrow().map(|s| stage_camera(s.doc()).is_some()).unwrap_or(true)
    };
    let tell = |asks: &Asks, say: Option<Say>| {
        if let Some(sy) = say {
            asks.toast(&sy.text, ToastOpts { kind: Some(if sy.warn { crate::app::ask::Kind::Warn } else { crate::app::ask::Kind::Success }), ..Default::default() });
        }
    };
    let (st, st2, q) = (store.clone(), store.clone(), asks.clone());
    table.register(
        "camera.add",
        Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                tell(&q, add_camera(&mut s));
            }
        })
        .enabled(move || st2.try_borrow().map(|s| list(s.doc(), "editing").is_empty() && stage_camera(s.doc()).is_none()).unwrap_or(true)),
    );
    let (st, q) = (store.clone(), asks.clone());
    table.register(
        "camera.reset",
        Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                tell(&q, reset_view(&mut s));
            }
        })
        .enabled(has_camera(store)),
    );
    let st = store.clone();
    table.register(
        "camera.pick",
        Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                pick_camera(&mut s);
            }
        })
        .enabled(has_camera(store)),
    );
    let (q, sh) = (acts.clone(), shared.clone());
    table.register("camera.lookThrough", Handler::new(move || q.borrow_mut().push(Act::LookThrough)).enabled(has_camera(store)).checked(move || sh.settings.get().through_camera));
    let (q, sh) = (acts.clone(), shared.clone());
    table.register("camera.whilePlaying", Handler::new(move || q.borrow_mut().push(Act::CameraWhilePlaying)).checked(move || sh.settings.get().camera_while_playing));
}
