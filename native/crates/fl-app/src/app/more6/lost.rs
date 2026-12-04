//! Where did my drawing go? (`src/canvas/lostHint.ts`): the command that finds why a frame looks empty and offers the one-click fix, and
//! the gentle hint that does the same a moment after you land on such a frame (each cause mentioned once for a drawing, so it never nags).
//! The finding is `fl_doc::lost`.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use fl_doc::lost::{find_lost, fix_lost, lost_fix_label, lost_message, nearest_shown, Env, LostCause};
use fl_doc::pose::Kinds;
use fl_doc::shape_kinds::ShapeBox;
use fl_doc::store::{Store, UiPatch};
use serde_json::Value;

use crate::app::ask::{Action, Queue, ToastOpts};
use crate::app::shell::commands::{CommandTable, Handler};

/// How long the frame has to stay put before it's checked (scrubbing past empty frames says nothing).
pub const WAIT: Duration = Duration::from_millis(700);

/// The box of a pixel drawing's painted pixels, in art pixels on the grid (moved by the drawing's own place), or none when it is empty.
pub fn pixel_box(store: &Store, d: &Value) -> Option<ShapeBox> {
    let key = fl_doc::doc::blob_key(d.get("pixels")?)?;
    let bytes = store.blobs.get(key)?;
    let (w, h) = (fl_doc::jv::f(d, "width") as usize, fl_doc::jv::f(d, "height") as usize);
    if w == 0 || h == 0 || bytes.len() < w * h * 4 {
        return None;
    }
    let b = fl_pixel::transform::content_bounds(bytes, w, h)?;
    Some(ShapeBox { x: (b.x0 + fl_doc::jv::f(d, "x") as i64) as f64, y: (b.y0 + fl_doc::jv::f(d, "y") as i64) as f64, w: (b.x1 - b.x0 + 1) as f64, h: (b.y1 - b.y0 + 1) as f64 })
}

fn key_of(doc_id: &str, c: &LostCause) -> String {
    format!("{doc_id}:{:?}:{}", c.kind, c.layer_id)
}

/// What the command and the hint share.
#[derive(Clone)]
pub struct Lost {
    store: Rc<RefCell<Store>>,
    kinds: Rc<Kinds>,
    asks: Queue,
    /// Which drawing the told causes belong to, and the causes already mentioned.
    told: Rc<RefCell<(String, HashSet<String>)>>,
    /// A fix brought a drawing onto the page: the window centres the page when it next can.
    pub recentre: Rc<Cell<bool>>,
}

impl Lost {
    pub fn new(store: Rc<RefCell<Store>>, asks: Queue) -> Lost {
        Lost { store, kinds: Rc::new(Kinds::new()), asks, told: Rc::default(), recentre: Rc::default() }
    }

    pub fn register(&self, table: &mut CommandTable) {
        let me = self.clone();
        table.register("view.whereDidItGo", Handler::new(move || me.ask_now()));
    }

    fn causes(&self, frame: f64) -> Option<(String, Option<Vec<LostCause>>, Option<f64>)> {
        let s = self.store.try_borrow().ok()?;
        let env = Env { kinds: &self.kinds, pixel_box: &|d| pixel_box(&s, d) };
        let c = find_lost(s.doc(), &env, frame);
        let near = if matches!(&c, Some(v) if v.is_empty()) { nearest_shown(s.doc(), &env, frame) } else { None };
        Some((fl_doc::jv::s_or_empty(s.doc(), "id").to_string(), c, near))
    }

    fn tell(&self, c: LostCause, frame: f64) {
        let me = self.clone();
        let fix = Action::new(lost_fix_label(&c), {
            let c = c.clone();
            move || me.fix(&c, frame)
        });
        self.asks.toast(&lost_message(&c), ToastOpts { action: Some(fix), duration_ms: Some(9000), ..Default::default() });
    }

    fn fix(&self, c: &LostCause, frame: f64) {
        let Ok(mut s) = self.store.try_borrow_mut() else { return };
        if fix_lost(&mut s, &self.kinds, c, frame) {
            self.recentre.set(true);
        }
    }

    /// The command: says why, or where the nearest drawing is when this frame really is empty.
    pub fn ask_now(&self) {
        let frame = self.store.try_borrow().map(|s| s.ui().frame).unwrap_or(0.0);
        let Some((_, causes, near)) = self.causes(frame) else { return };
        match causes {
            None => {
                self.asks.toast("Your drawing is showing on this frame. Lost the page? Press Ctrl+0 to fit it in the window.", Default::default());
            }
            Some(v) if !v.is_empty() => self.tell(v[0].clone(), frame),
            Some(_) => match near {
                None => {
                    self.asks.toast("Nothing is drawn yet, on any frame.", Default::default());
                }
                Some(n) => {
                    let st = self.store.clone();
                    let go = Action::new("Go there", move || {
                        if let Ok(mut s) = st.try_borrow_mut() {
                            s.set_ui(UiPatch { frame: Some(n), playing: Some(false), ..Default::default() });
                        }
                    });
                    self.asks.toast(&format!("Nothing is drawn on this frame. The nearest drawing is on frame {}.", n as i64 + 1), ToastOpts { action: Some(go), ..Default::default() });
                }
            },
        }
    }

    /// The hint: checks the frame, once for each cause in a drawing.
    fn check_new(&self) {
        let frame = self.store.try_borrow().map(|s| s.ui().frame).unwrap_or(0.0);
        let Some((id, causes, _)) = self.causes(frame) else { return };
        let mut told = self.told.borrow_mut();
        if told.0 != id {
            *told = (id.clone(), HashSet::new());
        }
        let Some(v) = causes.filter(|v| !v.is_empty()) else { return };
        let Some(c) = v.iter().find(|x| !told.1.contains(&key_of(&id, x))).cloned() else { return };
        for x in &v {
            told.1.insert(key_of(&id, x));
        }
        drop(told);
        self.tell(c, frame);
    }
}

/// Watches for landing on a frame that looks empty (`installLostHint`): the frame, the drawing and playing, as they were last time.
pub struct Watch {
    last: Option<(f64, String, bool)>,
    due: Option<Instant>,
}

impl Watch {
    pub fn new() -> Watch {
        Watch { last: None, due: None }
    }

    pub fn frame(&mut self, ctx: &egui::Context, lost: &Lost) {
        let Ok(s) = lost.store.try_borrow() else { return };
        let now = (s.ui().frame, fl_doc::jv::s_or_empty(s.doc(), "id").to_string(), s.ui().playing);
        drop(s);
        let prev = self.last.replace(now.clone());
        if now.2 {
            self.due = None;
        } else if let Some(p) = prev {
            // Landing on a frame, opening a drawing, or stopping playback. Hiding a layer yourself is on purpose, so edits don't count.
            if now.0 != p.0 || now.1 != p.1 || p.2 {
                self.due = Some(Instant::now() + WAIT);
                ctx.request_repaint_after(WAIT);
            }
        }
        if let Some(at) = self.due {
            if Instant::now() >= at {
                self.due = None;
                lost.check_new();
            } else {
                ctx.request_repaint_after(at - Instant::now());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_doc::lost::LostKind;
    use serde_json::json;

    #[test]
    fn a_pixel_drawing_is_boxed_by_what_is_painted() {
        let mut st = Store::new(json!({"id": "d", "layers": [], "drawings": {}}));
        let mut px = vec![0u8; 4 * 4 * 4];
        px[(2 * 4 + 1) * 4 + 3] = 255;
        px[(3 * 4 + 2) * 4 + 3] = 255;
        st.blobs.insert("b1".into(), px);
        let d = json!({"kind": "pixel", "width": 4, "height": 4, "x": 10, "y": 20, "pixels": {"$blob": "b1"}});
        let b = pixel_box(&st, &d).unwrap();
        assert_eq!((b.x, b.y, b.w, b.h), (11.0, 22.0, 2.0, 2.0));
        let empty = json!({"kind": "pixel", "width": 4, "height": 4, "pixels": {"$blob": "none"}});
        assert!(pixel_box(&st, &empty).is_none());
    }

    #[test]
    fn each_cause_is_told_once_for_a_drawing() {
        let c = LostCause { kind: LostKind::HiddenLayer, layer_id: "L1".into(), layer_name: "Ink".into(), folder_id: None, mask_id: None, shape_ids: vec![], bounds: None };
        assert_eq!(key_of("d1", &c), key_of("d1", &c));
        assert_ne!(key_of("d1", &c), key_of("d2", &c));
    }
}
