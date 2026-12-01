//! The Slices panel (`src/pixel/slices/SlicesPanel.tsx`): every slice on the open board's pixel layers, each with its name, rectangle, 9-patch
//! borders, pivot, and (when it changes between frames) its keys. Picking a row picks the slice on the canvas too.

use super::slices::{create_slice, delete_slice, edit_slice, find_slice, key_slice, KeyWhat};
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::self_sized_scroll;
use egui::{vec2, Id, Sense, Ui};
use fl_doc::jv::{f_or, list, s};
use fl_doc::pixel_slices::{borders, default_borders, set_borders, slice_at, slice_color, slices_of, Borders, Rect, Slice};
use std::cell::RefCell;
use std::rc::Rc;

const PAD: f32 = 12.0;

pub struct SlicesPanel {
    tools: Rc<RefCell<crate::app::tool_options::ToolState>>,
    picked: Rc<RefCell<Option<String>>>,
    height: f32,
    /// The name box's own copy while it is being typed in.
    typing: Option<(String, String)>,
}

impl SlicesPanel {
    pub fn new(tools: Rc<RefCell<crate::app::tool_options::ToolState>>, picked: Rc<RefCell<Option<String>>>) -> SlicesPanel {
        SlicesPanel { tools, picked, height: 200.0, typing: None }
    }
}

impl Panel for SlicesPanel {
    fn id(&self) -> &str {
        "slices"
    }
    fn title(&self) -> &str {
        "Slices"
    }
    fn icon(&self) -> &str {
        "slice"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let before = self.height;
        let mut used = 0.0;
        self_sized_scroll(ui, &pal, "slices-panel-scroll", |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let skin = Skin::new(&pal, cx.look);
                self.body(ui, cx, skin);
            });
            used = ui.min_rect().bottom() - top;
        });
        let used = used.ceil();
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
    }
}

/// A whole-number slider, as the panel's number boxes.
fn num(ui: &mut Ui, sk: Skin, id: (&str, &str), label: &str, v: f64, lo: f64, hi: f64) -> Option<f64> {
    let spec = SliderSpec::new(lo, hi).step(1.0);
    slider(ui, sk, id, label, v, &spec, &format!("{}", v as i64), true).value.map(fl_pen::js_round)
}

impl SlicesPanel {
    fn body(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin) {
        let all: Vec<(String, f64, f64, f64, Vec<Slice>)> = {
            let st = cx.store.borrow();
            list(st.doc(), "layers")
                .iter()
                .filter(|l| s(l, "kind") == Some("pixel") && !fl_doc::jv::has(l, "reference"))
                .map(|l| {
                    let (w, h) = crate::app::draw::dab::pixel_grid(st.doc(), l);
                    (s(l, "name").unwrap_or("").to_string(), w as f64, h as f64, f_or(l, "pixelSize", 1.0), slices_of(l))
                })
                .filter(|(.., sl)| !sl.is_empty())
                .collect()
        };
        let frame = cx.store.borrow().ui().frame;
        let picked = self.picked.borrow().clone();
        // The pixel layer you are on, if you are on one: its name, and the slices on it.
        let here: Option<(String, usize)> = {
            let st = cx.store.borrow();
            super::slices::slice_layer(&st).map(|li| {
                let l = &list(st.doc(), "layers")[li];
                (s(l, "name").unwrap_or("").to_string(), list(l, "slices").len())
            })
        };
        if here.is_none() && all.is_empty() {
            controls::tip(ui, sk, "Slices go on a pixel layer. Pick or add a pixel layer to use them.");
            return;
        }
        // Add one in the top left corner, and show them over the picture or not.
        if here.is_some() && controls::button(ui, sk, "slices-add", "+ Add slice", true, true).clicked() {
            let mut st = cx.store.borrow_mut();
            if let Some(id) = create_slice(&mut st, Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 }, None) {
                *self.picked.borrow_mut() = Some(id);
            }
        }
        ui.add_space(6.0);
        let show = self.tools.borrow().pixel.show_slices;
        if controls::toggle(ui, sk, "slices-show", "Show on canvas", show, true) {
            self.tools.borrow_mut().set_pixel(|p| p.show_slices = !show);
        }
        ui.add_space(8.0);
        if let Some((name, 0)) = &here {
            if all.is_empty() {
                controls::tip(ui, sk, &format!("No slices on {name} yet. Pick the Slice tool (Shift+S) and drag on the layer to cut one out. Slices carry a name, a 9-patch and a pivot into your game engine."));
                return;
            }
        }
        // One layer with slices, the one you are on: the plain list. Slices on other layers bring headings.
        let plain = all.len() == 1 && here.as_ref().is_some_and(|(n, c)| *c > 0 && *n == all[0].0);
        let mut action: Option<Act> = None;
        for (layer, gw, gh, _ps, slices) in &all {
            if !plain {
                controls::head(ui, sk, layer, None);
                ui.add_space(4.0);
            }
            for sl in slices {
                let now = slice_at(sl, frame);
                let open = picked.as_deref() == Some(sl.id.as_str());
                self.row(ui, sk, sl, &now, open, (*gw, *gh), frame, &mut action);
                ui.add_space(4.0);
            }
            ui.add_space(8.0);
        }
        let mut st = cx.store.borrow_mut();
        match action {
            Some(Act::Pick(id)) => *self.picked.borrow_mut() = if picked.as_deref() == Some(id.as_str()) { None } else { Some(id) },
            Some(Act::Delete(id)) => {
                delete_slice(&mut st, &id);
                if picked.as_deref() == Some(id.as_str()) {
                    *self.picked.borrow_mut() = None;
                }
            }
            Some(Act::Edit(label, id, key, f)) => {
                edit_slice(&mut st, label, &id, Some(key), f);
            }
            Some(Act::Key(id, what)) => {
                key_slice(&mut st, &id, what);
            }
            None => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&mut self, ui: &mut Ui, sk: Skin, sl: &Slice, s: &Slice, open: bool, grid: (f64, f64), frame: f64, action: &mut Option<Act>) {
        let b = borders(&s.g);
        let hex = slice_color(&s.name, s.color.as_deref());
        let dot = fl_doc::colour::parse_hex(&hex).map(|c| egui::Color32::from_rgb(c[0], c[1], c[2])).unwrap_or(sk.pal.accent);
        let info = format!("{} x {}{}{}{}", s.g.r.w, s.g.r.h, if b.is_some() { ", 9-patch" } else { "" }, if s.g.pivot.is_some() { ", pivot" } else { "" }, if sl.keys.is_some() { ", moves" } else { "" });
        let m = sk.look.metrics();
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
        let p = ui.painter();
        p.rect_filled(r, egui::CornerRadius::same(m.radius_small.round() as u8), if open { sk.pal.raised } else if resp.hovered() { sk.pal.raised.gamma_multiply(0.6) } else { sk.pal.raised.gamma_multiply(0.35) });
        p.circle_filled(r.left_center() + vec2(14.0, 0.0), 5.0, dot);
        p.text(r.left_center() + vec2(28.0, 0.0), egui::Align2::LEFT_CENTER, &s.name, font(sk.look, 700, m.fs), sk.pal.text);
        p.text(r.right_center() - vec2(34.0, 0.0), egui::Align2::RIGHT_CENTER, info, font(sk.look, 400, m.fs - 1.0), sk.pal.muted);
        let del = egui::Rect::from_center_size(r.right_center() - vec2(16.0, 0.0), vec2(24.0, 24.0));
        let del_resp = ui.interact(del, Id::unique(("slice-del", &sl.id)), Sense::click());
        p.text(del.center(), egui::Align2::CENTER_CENTER, "x", font(sk.look, 700, m.fs), if del_resp.hovered() { sk.pal.danger } else { sk.pal.muted });
        if del_resp.clicked() {
            *action = Some(Act::Delete(sl.id.clone()));
        } else if resp.clicked() {
            *action = Some(Act::Pick(sl.id.clone()));
        }
        if !open {
            return;
        }
        ui.add_space(6.0);
        let id = sl.id.clone();
        // The name.
        let mut name = match &self.typing {
            Some((tid, w)) if *tid == id => w.clone(),
            _ => s.name.clone(),
        };
        controls::head(ui, sk, "Name", None);
        ui.add_space(2.0);
        let w = ui.available_width();
        let r = controls::text_box(ui, sk, Id::unique(("slice-name", &id)), &mut name, w, false, false, true);
        if r.changed() {
            let n = name.clone();
            *action = Some(Act::Edit("Rename slice", id.clone(), format!("slice-name-{id}"), Box::new(move |s| {
                let t = n.trim();
                if !t.is_empty() {
                    s.name = t.to_string();
                }
            })));
            self.typing = Some((id.clone(), name));
        } else if !r.has_focus() {
            self.typing = None;
        }
        ui.add_space(6.0);
        let g = s.g;
        let key = |k: &str| format!("slice-{k}-{id}");
        for (what, label, v, hi) in [("x", "X", g.r.x, grid.0), ("y", "Y", g.r.y, grid.1), ("w", "Width", g.r.w, grid.0), ("h", "Height", g.r.h, grid.1)] {
            if let Some(n) = num(ui, sk, ("slice-num", what), label, v, if what == "w" || what == "h" { 1.0 } else { 0.0 }, hi.max(v)) {
                *action = Some(Act::Edit("Change slice", id.clone(), key("rect"), Box::new(move |s| match what {
                    "x" => s.g.r.x = n,
                    "y" => s.g.r.y = n,
                    "w" => s.g.r.w = n,
                    _ => s.g.r.h = n,
                })));
            }
        }
        ui.add_space(6.0);
        // The 9-patch: a stretchy middle, for a button or a panel.
        if controls::toggle(ui, sk, ("slice-nine", &id), "9-patch (stretchy middle)", b.is_some(), true) {
            let on = b.is_none();
            *action = Some(Act::Edit(if on { "Make slice a 9-patch" } else { "Make slice a plain slice" }, id.clone(), format!("slice-nine-toggle-{id}"), Box::new(move |s| {
                if on {
                    let d = default_borders(s.g.r.w, s.g.r.h);
                    set_borders(&mut s.g, d);
                } else {
                    s.g.center = None;
                }
            })));
        }
        if let Some(b) = b {
            for (what, label, v, hi) in [("left", "Left border", b.left, g.r.w - 1.0), ("right", "Right border", b.right, g.r.w - 1.0), ("top", "Top border", b.top, g.r.h - 1.0), ("bottom", "Bottom border", b.bottom, g.r.h - 1.0)] {
                if let Some(n) = num(ui, sk, ("slice-border", what), label, v, 0.0, hi.max(1.0)) {
                    *action = Some(Act::Edit("Change 9-patch borders", id.clone(), format!("slice-nine-{id}"), Box::new(move |s| {
                        if let Some(mut cur) = borders(&s.g) {
                            match what {
                                "left" => cur.left = n,
                                "right" => cur.right = n,
                                "top" => cur.top = n,
                                _ => cur.bottom = n,
                            }
                            set_borders(&mut s.g, Borders { ..cur });
                        }
                    })));
                }
            }
        }
        ui.add_space(6.0);
        // The pivot: where a standing sprite rests, in the middle of its bottom edge to begin with.
        if controls::toggle(ui, sk, ("slice-pivot", &id), "Pivot (where it stands)", g.pivot.is_some(), true) {
            let on = g.pivot.is_none();
            *action = Some(Act::Edit(if on { "Add slice pivot" } else { "Remove slice pivot" }, id.clone(), format!("slice-pivot-toggle-{id}"), Box::new(move |s| {
                s.g.pivot = if on { Some((s.g.r.x + (s.g.r.w / 2.0).floor(), s.g.r.y + s.g.r.h)) } else { None };
            })));
        }
        if let Some((px, py)) = g.pivot {
            for (what, label, v, hi) in [("x", "Pivot X", px, grid.0), ("y", "Pivot Y", py, grid.1)] {
                if let Some(n) = num(ui, sk, ("slice-pivot-num", what), label, v, 0.0, hi.max(v)) {
                    *action = Some(Act::Edit("Move slice pivot", id.clone(), format!("slice-pivot-{id}"), Box::new(move |s| {
                        if let Some((x, y)) = s.g.pivot {
                            s.g.pivot = Some(if what == "x" { (n, y) } else { (x, n) });
                        }
                    })));
                }
            }
        }
        ui.add_space(6.0);
        // Moving between frames: a key starts a new place from this frame on.
        let here = sl.keys.as_ref().is_some_and(|k| k.iter().any(|k| k.frame == frame));
        controls::head(ui, sk, "Between frames", None);
        ui.add_space(2.0);
        controls::tip(ui, sk, if sl.keys.is_some() { "This slice changes between frames. Go to a frame, move it, and that frame gets its own place." } else { "A slice stays put on every frame until you key it. Key it here, go to another frame and move it, and it moves with the animation." });
        ui.add_space(4.0);
        if controls::button(ui, sk, ("slice-key", &id), "Key it at this frame", true, !here).clicked() {
            *action = Some(Act::Key(id.clone(), KeyWhat::Add));
        }
        if sl.keys.is_some() {
            ui.add_space(4.0);
            if controls::button(ui, sk, ("slice-unkey", &id), "Remove this frame's key", true, here).clicked() {
                *action = Some(Act::Key(id.clone(), KeyWhat::Remove));
            }
            ui.add_space(4.0);
            if controls::button(ui, sk, ("slice-stop", &id), "Keep it in one place", true, true).clicked() {
                *action = Some(Act::Key(id.clone(), KeyWhat::Stop));
            }
        }
        ui.add_space(4.0);
    }
}

enum Act {
    Pick(String),
    Delete(String),
    Edit(&'static str, String, String, Box<dyn FnOnce(&mut Slice)>),
    Key(String, KeyWhat),
}

#[allow(dead_code)]
fn exists(store: &fl_doc::store::Store, id: &str) -> bool {
    find_slice(store.doc(), id).is_some()
}
