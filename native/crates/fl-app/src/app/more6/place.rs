//! Reference pictures: Paste a picture as a reference, and Move, size and turn the reference picture (`src/reference/Placement.tsx`,
//! `ops.ts`). Placing puts a box on the picture with a handle at each corner to size it and a knob above it to turn it; dragging the
//! picture moves it. A small bar says which layer it is, has the exact numbers, Fit, Fill, Own size, Lock and Done. It only changes the
//! picture's place on its layer (`Move reference picture`, one undo step for a whole drag), and nothing is saved of the handles.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use egui::{pos2, vec2, Area, Context, Id, Key, Order, Pos2, Rect, Sense, Stroke};
use fl_doc::store::Store;
use fl_doc::tl::ops::{Behave, Ops};
use fl_doc::tl::reference_ops::*;
use fl_doc::jv::{f, list, s_or_empty};

use crate::app::ask::{Kind, Queue, ToastOpts};
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::Shell;

/// How far the turn knob sits beyond the top edge, in window pixels.
const KNOB: f32 = 30.0;

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Move,
    Scale,
    Turn,
}

struct Drag {
    part: Part,
    layer: String,
    start: Spot,
    /// Where the pointer was picked up, on the page.
    at: (f64, f64),
    /// The corner or knob that was picked up, on the page.
    grab: (f64, f64),
}

fn lp_point(lp: Spot) -> (f64, f64) {
    (lp.x, lp.y)
}

/// Reads the layer being placed, its picture and its place.
fn read(store: &Store, id: &str) -> Option<(Spot, Option<(f64, f64)>, bool, String, f64)> {
    let doc = store.doc();
    let layer = list(doc, "layers").iter().find(|l| s_or_empty(l, "id") == id)?;
    let lp = layer.get("picture").filter(|p| !p.is_null())?;
    let pic = picture_at(doc, layer, store.ui().frame).map(|p| (f(p, "width"), f(p, "height")));
    Some((spot_of(lp), pic, fl_doc::jv::truthy(layer.get("locked")), s_or_empty(layer, "name").to_string(), fl_doc::jv::f_or(layer, "opacity", 1.0)))
}

pub struct Place {
    store: Rc<RefCell<Store>>,
    asks: Queue,
    /// The layer being placed (none: not placing).
    pub placing: Rc<RefCell<Option<String>>>,
    drag: Option<Drag>,
    chip_off: egui::Vec2,
    /// A picture on the clipboard was asked for: the window reads it at the start of its next frame.
    pub paste: Rc<Cell<bool>>,
}

impl Place {
    pub fn new(store: Rc<RefCell<Store>>, asks: Queue) -> Place {
        Place { store, asks, placing: Rc::default(), drag: None, chip_off: vec2(0.0, 0.0), paste: Rc::default() }
    }

    pub fn register(&self, table: &mut CommandTable) {
        let p = self.paste.clone();
        table.register("reference.paste", Handler::new(move || p.set(true)));
        let (placing, st, st2) = (self.placing.clone(), self.store.clone(), self.store.clone());
        let placing2 = self.placing.clone();
        table.register(
            "reference.place",
            Handler::new(move || {
                if placing.borrow().is_some() {
                    *placing.borrow_mut() = None;
                    return;
                }
                let Ok(s) = st.try_borrow() else { return };
                if let Some(l) = reference_layer_to_edit(s.doc(), s.ui().active_layer_id.as_deref()) {
                    *placing.borrow_mut() = Some(s_or_empty(l, "id").to_string());
                }
            })
            .enabled(move || st2.try_borrow().map(|s| any_picture(s.doc())).unwrap_or(true))
            .checked(move || placing2.borrow().is_some()),
        );
    }

    /// Picks the placement up from a drag: changes the picture's place, a whole drag being one undo step.
    fn set(&self, layer: &str, change: Placement, key: &str) {
        let Ok(mut s) = self.store.try_borrow_mut() else { return };
        Ops::new(&mut s, Behave::default()).set_placement(layer, change, Some(format!("{key}:{layer}")));
    }

    /// The layer being placed, unless it went away (undo, a new file) or Escape was pressed.
    fn still_there(&mut self, ctx: &Context) -> Option<String> {
        let id = self.placing.borrow().clone()?;
        let ok = self.store.try_borrow().map(|s| read(&s, &id).is_some()).unwrap_or(true);
        if !ok || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            *self.placing.borrow_mut() = None;
            self.drag = None;
            return None;
        }
        Some(id)
    }

    /// The box and its handles, over the canvas. `to_win` and `to_doc` are the canvas's view.
    pub fn handles(&mut self, ctx: &Context, shell: &Shell, canvas: Rect, to_win: &dyn Fn((f64, f64)) -> Pos2, to_doc: &dyn Fn(Pos2) -> (f64, f64), zoom: f64) {
        let Some(id) = self.still_there(ctx) else { return };
        let Some((lp, Some(pic), locked, _, _)) = self.store.try_borrow().ok().and_then(|s| read(&s, &id)) else { return };
        let ink = shell.palette().grape;
        let panel = shell.palette().panel;
        let corners = corners_of(lp, pic);
        let win: Vec<Pos2> = corners.iter().map(|c| to_win(*c)).collect();
        let centre = to_win((lp.x, lp.y));
        // The knob is above the top edge, along the picture's own up, a few pixels out.
        let a = lp.turn.to_radians();
        let up = (a.sin(), -a.cos());
        let top_mid = to_win((lp.x + up.0 * pic.1 * lp.scale / 2.0, lp.y + up.1 * pic.1 * lp.scale / 2.0));
        let knob = top_mid + (top_mid - centre).normalized() * KNOB;
        let knob_doc = (lp.x + up.0 * (pic.1 * lp.scale / 2.0 + KNOB as f64 / zoom), lp.y + up.1 * (pic.1 * lp.scale / 2.0 + KNOB as f64 / zoom));
        let mut begin: Option<(Part, (f64, f64), Pos2)> = None;
        // The picture's body takes a drag as a move. Its outline is drawn on the same layer.
        let body = Rect::from_points(&win).expand(3.0);
        let body_resp = Area::new(Id::unique("reference-place-body")).order(Order::Foreground).fixed_pos(body.min).show(ctx, |ui| {
            let (_, resp) = ui.allocate_exact_size(body.size(), Sense::drag());
            // Only what is over the canvas is drawn: a picture bigger than the window has corners out of it.
            let paint = ui.painter().with_clip_rect(canvas);
            let mut ring = win.clone();
            ring.push(win[0]);
            paint.add(egui::Shape::dashed_line(&ring, Stroke::new(1.5, ink), 6.0, 4.0));
            if !locked {
                paint.line_segment([top_mid, knob], Stroke::new(1.5, ink));
            }
            resp
        });
        if body_resp.inner.drag_started() && !locked {
            if let Some(p) = body_resp.inner.interact_pointer_pos() {
                // Only the picture itself takes the press: its corners are tilted, so a spot in the box's corner may be off it.
                if hits(lp, pic, to_doc(p)) {
                    begin = Some((Part::Move, lp_point(lp), p));
                }
            }
        }
        if !locked {
            let one = |name: &str, at: Pos2, round: bool, part: Part, grab: (f64, f64)| {
                if !canvas.contains(at) {
                    return None;
                }
                let size = if round { 16.0 } else { 14.0 };
                let r = Rect::from_center_size(at, vec2(size, size));
                let resp = Area::new(Id::unique(("reference-place-handle", name))).order(Order::Foreground).fixed_pos(r.min).show(ctx, |ui| {
                    let (rr, resp) = ui.allocate_exact_size(r.size(), Sense::drag());
                    let radius = if round { size / 2.0 } else { 2.0 };
                    ui.painter().rect_filled(rr, radius, if resp.hovered() || resp.dragged() { ink } else { panel });
                    ui.painter().rect_stroke(rr, radius, Stroke::new(2.0, ink), egui::StrokeKind::Inside);
                    resp
                });
                if resp.inner.hovered() {
                    ctx.set_cursor_icon(if part == Part::Turn { egui::CursorIcon::Grab } else { egui::CursorIcon::ResizeNwSe });
                }
                if resp.inner.drag_started() {
                    if let Some(p) = resp.inner.interact_pointer_pos() {
                        return Some((part, grab, p));
                    }
                }
                None
            };
            for (i, name) in ["tl", "tr", "br", "bl"].iter().enumerate() {
                if let Some(b) = one(name, win[i], false, Part::Scale, corners[i]) {
                    begin = Some(b);
                }
            }
            if let Some(b) = one("knob", knob, true, Part::Turn, knob_doc) {
                begin = Some(b);
            }
        }
        if let Some((part, grab, p)) = begin {
            self.drag = Some(Drag { part, layer: id.clone(), start: lp, at: to_doc(p), grab });
        }
        if ctx.input(|i| i.pointer.any_released()) {
            self.drag = None;
        }
        if let Some(d) = self.drag.as_ref().filter(|d| d.layer == id) {
            if let Some(p) = ctx.pointer_latest_pos().filter(|_| ctx.input(|i| i.pointer.primary_down())) {
                let now = to_doc(p);
                let delta = (now.0 - d.at.0, now.1 - d.at.1);
                let moved = (d.grab.0 + delta.0, d.grab.1 + delta.1);
                let change = match d.part {
                    Part::Move => Placement { x: Some(d.start.x + delta.0), y: Some(d.start.y + delta.1), ..Default::default() },
                    Part::Scale => Placement { scale: Some(scale_by_drag(d.start, d.grab, moved)), ..Default::default() },
                    Part::Turn => Placement { turn: Some(turn_by_drag(d.start, d.grab, moved, ctx.input(|i| i.modifiers.shift))), ..Default::default() },
                };
                self.set(&id, change, "reference-drag");
            }
        }
        if body_resp.response.hovered() && !locked && self.drag.is_none() {
            ctx.set_cursor_icon(egui::CursorIcon::Move);
        }
    }

    /// The bar with the exact numbers, over the canvas.
    pub fn bar(&mut self, ctx: &Context, shell: &Shell, canvas: Rect) {
        let Some(id) = self.placing.borrow().clone() else { return };
        let Ok(s) = self.store.try_borrow() else { return };
        let Some((lp, pic, locked, name, opacity)) = read(&s, &id) else { return };
        drop(s);
        let (pal, look) = (shell.palette().clone(), shell.look());
        let m = look.metrics();
        let hint = if pic.is_none() { "No picture on this frame." } else if locked { "Locked. Unlock it to move it." } else { "Drag it to move, a corner to size, the knob to turn." };
        let (mut fit, mut fill, mut own, mut lock, mut done) = (false, false, false, false, false);
        let (mut x, mut y, mut size, mut turn, mut fade) = (lp.x, lp.y, lp.scale * 100.0, lp.turn, opacity * 100.0);
        let before = (x, y, size, turn, fade);
        let pos = pos2(canvas.center().x - 330.0, canvas.top() + 14.0) + self.chip_off;
        let off = &mut self.chip_off;
        Area::new(Id::unique("reference-place-bar")).order(Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            egui::Frame::new().fill(pal.panel).stroke(Stroke::new(1.0, pal.line)).corner_radius(crate::app::prefs::widgets::cr(m.radius)).shadow(pal.shadow.egui()).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.set_width(660.0);
                let head = ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&name).strong().color(pal.text));
                    ui.label(egui::RichText::new(hint).small().color(pal.muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new("Done")).clicked() {
                            done = true;
                        }
                        if ui.add(egui::Button::new(if locked { "Locked" } else { "Lock" }).selected(locked)).clicked() {
                            lock = true;
                        }
                        ui.add_enabled_ui(!locked && pic.is_some(), |ui| {
                            if ui.button("Own size").clicked() {
                                own = true;
                            }
                            if ui.button("Fill").clicked() {
                                fill = true;
                            }
                            if ui.button("Fit").clicked() {
                                fit = true;
                            }
                        });
                    });
                });
                // The top row drags the bar out of the way.
                let grab = ui.interact(head.response.rect, Id::unique("reference-place-bar-grab"), Sense::drag());
                if grab.dragged() {
                    *off += grab.drag_delta();
                }
                ui.add_space(6.0);
                ui.add_enabled_ui(!locked, |ui| {
                    ui.horizontal(|ui| {
                        for (label, v, unit, lo, hi, step, places) in [("Across", &mut x, "", -1.0e6, 1.0e6, 1.0, 1usize), ("Down", &mut y, "", -1.0e6, 1.0e6, 1.0, 1), ("Size", &mut size, "%", MIN_SCALE * 100.0, MAX_SCALE * 100.0, 5.0, 1), ("Turn", &mut turn, "deg", -180.0, 180.0, 5.0, 1), ("Fade", &mut fade, "%", 0.0, 100.0, 5.0, 0)] {
                            ui.label(egui::RichText::new(label).small().color(pal.muted));
                            ui.add(egui::DragValue::new(v).range(lo..=hi).speed(step * 0.2).max_decimals(places).suffix(if unit.is_empty() { String::new() } else { format!(" {unit}") }));
                            ui.add_space(8.0);
                        }
                    });
                });
            });
        });
        if fit || fill {
            if let Ok(mut s) = self.store.try_borrow_mut() {
                Ops::new(&mut s, Behave::default()).fit_picture(&id, fill);
            }
        }
        if own {
            if let Ok(mut s) = self.store.try_borrow_mut() {
                Ops::new(&mut s, Behave::default()).reset_picture(&id);
            }
        }
        if lock {
            if let Ok(mut s) = self.store.try_borrow_mut() {
                Ops::new(&mut s, Behave::default()).set_layer_locked(&id, !locked);
            }
        }
        if (x, y, size, turn, fade) != before && !locked {
            let round1 = |v: f64| (v * 10.0).round() / 10.0;
            let (bx, by, bs, bt, bf) = before;
            if x != bx || y != by || size != bs || turn != bt {
                self.set(&id, Placement { x: (x != bx).then_some(round1(x)), y: (y != by).then_some(round1(y)), scale: (size != bs).then_some(size / 100.0), turn: (turn != bt).then_some(turn) }, "reference-field");
            }
            if fade != bf {
                if let Ok(mut s) = self.store.try_borrow_mut() {
                    Ops::new(&mut s, Behave::default()).set_layer_opacity(&id, (fade / 100.0).clamp(0.0, 1.0));
                }
            }
        }
        if done {
            *self.placing.borrow_mut() = None;
        }
    }

    /// Paste a picture as a reference: the picture on the clipboard (a screenshot, an image copied from a web page) goes behind the
    /// drawing as a layer of its own.
    pub fn paste_picture(&self, ctx: &Context) {
        let say = |m: &str, k: Kind| {
            self.asks.toast(m, ToastOpts { kind: Some(k), duration_ms: Some(6000), ..Default::default() });
        };
        let Some(png) = clipboard_png() else {
            return say("There is no picture on the clipboard. Copy one (a screenshot works) and try again.", Kind::Info);
        };
        let name = format!("Pasted picture {}", pasted_time());
        match fl_import::reference::reference_picture(png, &name) {
            Err(e) => say(&e, Kind::Warn),
            Ok(pic) => {
                let Ok(mut st) = self.store.try_borrow_mut() else { return };
                let stage = (f(st.doc(), "width"), f(st.doc(), "height"));
                let label = fl_import::reference::name_from_file(&pic.name);
                let layer = fl_import::reference::single_reference_layer(pic, stage);
                for (k, v) in layer.blobs.iter() {
                    st.blobs.insert(k.clone(), v.clone());
                }
                st.update(&format!("Add reference \"{label}\""), |d| fl_import::reference::add_reference_layer(d, &layer, None), Default::default());
                drop(st);
                self.asks.toast(&format!("Added \"{label}\" behind your drawing as a reference. It is never exported."), Default::default());
                ctx.request_repaint();
            }
        }
    }
}

/// "9:05 AM", the local time, for the name of a pasted picture.
fn pasted_time() -> String {
    let z = jiff::Zoned::now();
    let (h, m) = (z.hour(), z.minute());
    format!("{}:{m:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
}

/// The picture on the system clipboard, as PNG bytes. None when there is none (or the clipboard can't be reached).
pub fn clipboard_png() -> Option<Vec<u8>> {
    let mut cb = arboard::Clipboard::new().ok()?;
    let img = cb.get_image().ok()?;
    encode_png(img.width as u32, img.height as u32, &img.bytes)
}

fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || rgba.len() < (w * h * 4) as usize {
        return None;
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(&rgba[..(w * h * 4) as usize]).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_of_pixels_becomes_a_png_that_reads_back() {
        let rgba: Vec<u8> = (0..4 * 3 * 4).map(|i| (i * 7) as u8).collect();
        let png = encode_png(4, 3, &rgba).unwrap();
        assert!(fl_import::reference::sniff_picture(&png) == Some("image/png"));
        assert!(fl_import::reference::reference_picture(png, "Pasted picture 9:05 AM").is_ok());
        assert!(encode_png(0, 3, &[]).is_none());
        assert!(encode_png(4, 3, &[1, 2, 3]).is_none());
    }
}
