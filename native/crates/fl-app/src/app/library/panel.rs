//! The Library tab (`src/symbols/LibraryPanel.tsx`): a row for each symbol with its picture, name and use, and four small buttons (place it,
//! draw inside it, make a copy, delete it). The rows are read by `rows`, the pictures by `thumb`; every change is the same one the commands
//! make (`fl_doc::tl::symbol_ops`), so each is one undo step.

use super::rows::{self, Row, Seen};
use super::thumb;
use crate::app::controls::Skin;
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::draw::clip::ToolCmd;
use crate::app::edit::cmds::EditCmd;
use crate::app::edit::commands::Queue;
use crate::app::edit::widgets::{chip, note};
use crate::app::shell::theme::font;
use crate::app::shell::tip::TipExt;
use crate::app::shell::widgets::{layout_fit, themed_scroll};
use crate::app::timeline::edit::Hub;
use egui::{pos2, vec2, Color32, CornerRadius, Id, Key, Rect, Sense, TextureHandle, TextureOptions, Ui};
use fl_doc::shape_kinds::ShapeKinds;
use fl_doc::store::Store;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

const PAD: f32 = 12.0;
const ROW_H: f32 = 60.0;
const BTN: f32 = 26.0;

pub struct LibraryPanel {
    store: Rc<RefCell<Store>>,
    hub: Rc<Hub>,
    cmds: Queue,
    kinds: ShapeKinds,
    thumbs: HashMap<String, TextureHandle>,
    /// The document version and scale the pictures were made at, and when.
    made: (u64, u32, Option<Instant>),
    /// The symbol being renamed, and the text so far.
    renaming: Option<(String, String)>,
}

impl LibraryPanel {
    pub fn new(store: Rc<RefCell<Store>>, hub: Rc<Hub>, cmds: Queue) -> LibraryPanel {
        LibraryPanel { store, hub, cmds, kinds: crate::app::draw::kinds::kinds(), thumbs: HashMap::new(), made: (u64::MAX, 0, None), renaming: None }
    }

    /// Makes the pictures again when the drawing changed (but not more than a few times a second while it is being drawn on).
    fn refresh_thumbs(&mut self, ui: &Ui, seen: &Seen) {
        let Ok(st) = self.store.try_borrow() else { return };
        let ppp = ui.ctx().pixels_per_point();
        let want = (st.doc_version, (ppp * 100.0) as u32);
        if (self.made.0, self.made.1) == want && self.thumbs.len() == seen.rows.len() {
            return;
        }
        if self.made.2.is_some_and(|t| t.elapsed() < Duration::from_millis(400)) && self.thumbs.len() == seen.rows.len() {
            ui.ctx().request_repaint_after(Duration::from_millis(420));
            return;
        }
        self.thumbs.clear();
        for r in &seen.rows {
            if let Some(doc) = thumb::thumb_doc(st.doc(), &self.kinds, &r.id) {
                if let Some(img) = thumb::render(&doc, &st.blobs, ppp) {
                    self.thumbs.insert(r.id.clone(), ui.ctx().load_texture(format!("library-{}", r.id), img, TextureOptions::LINEAR));
                }
            }
        }
        self.made = (want.0, want.1, Some(Instant::now()));
    }
}

enum Act {
    Place(String),
    Edit(String),
    Copy(String),
    Delete(String, String),
    Rename(String, String),
    Make,
    DeleteUnused,
}

impl Panel for LibraryPanel {
    fn id(&self) -> &str {
        "library"
    }
    fn title(&self) -> &str {
        "Library"
    }
    fn icon(&self) -> &str {
        "library"
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let seen = match self.store.try_borrow() {
            Ok(st) => rows::read(&st),
            Err(_) => return,
        };
        if !seen.tile_open {
            self.refresh_thumbs(ui, &seen);
        }
        let pal = cx.pal.clone();
        let mut acts: Vec<Act> = Vec::new();
        let mut renaming = self.renaming.take();
        themed_scroll(ui, &pal, "library-scroll", |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let sk = Skin::new(&pal, cx.look);
                if seen.tile_open {
                    note(ui, sk, "You're painting a tile right now. Press Done above the canvas to get back to your symbols.");
                    return;
                }
                if seen.rows.is_empty() {
                    note(ui, sk, "No symbols yet. A symbol is a drawing you can reuse: place it many times, give it its own little animation, and make it glide between keys with in-betweens.");
                    ui.add_space(6.0);
                    note(ui, sk, "Select something you drew and press F8 (or the button below) to make one.");
                } else {
                    for r in &seen.rows {
                        row(ui, cx, sk, r, self.thumbs.get(&r.id), &mut renaming, &mut acts);
                        ui.add_space(4.0);
                    }
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if chip(ui, sk, Id::unique("lib-make"), "Make a symbol", false, true).on_hover_text("Make the selection into a reusable symbol (F8)").clicked() {
                        acts.push(Act::Make);
                    }
                    if seen.unused > 0 && chip(ui, sk, Id::unique("lib-unused"), &format!("Delete {} unused", seen.unused), false, true).on_hover_text("Remove symbols nothing uses").clicked() {
                        acts.push(Act::DeleteUnused);
                    }
                });
            });
        });
        self.renaming = renaming;
        for a in acts {
            self.apply(a);
        }
    }
}

impl LibraryPanel {
    fn apply(&mut self, a: Act) {
        match a {
            Act::Place(id) => self.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::PlaceSymbol { id, at: None })),
            Act::Edit(id) => {
                let Ok(mut st) = self.store.try_borrow_mut() else { return };
                match self.hub.run(&mut st, |ops| ops.edit_symbol(&self.kinds, &id)) {
                    Ok(Some(note)) => self.hub.warn(&note),
                    Ok(None) => {}
                    Err(why) => self.hub.warn(&why),
                }
            }
            Act::Copy(id) => {
                if let Ok(mut st) = self.store.try_borrow_mut() {
                    self.hub.run(&mut st, |ops| ops.duplicate_symbol(&id));
                }
            }
            Act::Delete(id, name) => {
                let Ok(mut st) = self.store.try_borrow_mut() else { return };
                if self.hub.run(&mut st, |ops| ops.delete_unused(Some(&id))) > 0 {
                    self.hub.say(&format!("Deleted \"{name}\". Undo (Ctrl+Z) brings it back."));
                }
            }
            Act::Rename(id, name) => {
                if let Ok(mut st) = self.store.try_borrow_mut() {
                    self.hub.run(&mut st, |ops| ops.rename_symbol(&id, &name));
                }
            }
            Act::Make => self.hub.run_command("symbols.make"),
            Act::DeleteUnused => self.hub.run_command("symbols.deleteUnused"),
        }
    }
}

fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

/// The row was picked up: it now carries the symbol (see `drag`).
fn row_drag(ctx: &egui::Context, resp: &egui::Response, r: &Row, tex: Option<&TextureHandle>) {
    if resp.drag_started() {
        super::drag::start(ctx, super::drag::SymbolDrag { id: r.id.clone(), name: r.name.clone(), tex: tex.map(|t| t.id()) });
    }
}

/// One symbol's row.
fn row(ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin, r: &Row, tex: Option<&TextureHandle>, renaming: &mut Option<(String, String)>, acts: &mut Vec<Act>) {
    let m = sk.look.metrics();
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW_H), if r.self_nest { Sense::hover() } else { Sense::drag() });
    let p = ui.painter().clone();
    let fade = if r.self_nest { 0.5 } else { 1.0 };
    let mix = |c: Color32| c.gamma_multiply(fade);
    p.rect_filled(rect, cr(m.radius_small), if resp.hovered() { sk.pal.raised } else { sk.pal.panel_2 });
    if r.self_nest {
        resp.tip("You're inside this symbol, so it can't be placed here.");
    } else {
        // Pick the row up anywhere that is not a button, and let go over the canvas.
        row_drag(ui.ctx(), &resp, r, tex);
    }
    // The picture, on a backdrop that shows its edges in both themes.
    let tr = Rect::from_min_size(pos2(rect.left() + 6.0, rect.center().y - thumb::SIDE as f32 / 2.0), vec2(thumb::SIDE as f32, thumb::SIDE as f32));
    p.rect_filled(tr, cr(m.radius_small), sk.pal.bg);
    if let Some(t) = tex {
        p.image(t.id(), tr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), mix(Color32::WHITE));
    }
    // The four buttons, from the right.
    let mut x = rect.right() - 4.0;
    let mut button = |ui: &mut Ui, cx: &mut PanelCx<'_>, icon: &str, tip: &str, enabled: bool, id: &str| -> bool {
        x -= BTN;
        let br = Rect::from_min_size(pos2(x, rect.center().y - BTN / 2.0), vec2(BTN, BTN));
        let rr = ui.interact(br, Id::unique(("lib-btn", &r.id, id)), if enabled { Sense::click() } else { Sense::hover() });
        if enabled && rr.hovered() {
            ui.painter().rect_filled(br, cr(m.radius_small), sk.pal.panel_2);
        }
        let colour = if enabled { if rr.hovered() { sk.pal.text } else { sk.pal.muted } } else { sk.pal.faint.gamma_multiply(0.6) };
        cx.shell.icons_mut().paint_at(ui, icon, br.center(), 15.0, colour);
        let clicked = enabled && rr.clicked();
        rr.tip(tip);
        clicked
    };
    // Right to left, so they read plus, pencil, copy, bin from the left.
    let del = button(ui, cx, "trash", if r.uses > 0 { "Still in use. Delete its copies on the canvas first." } else { "Delete" }, r.uses == 0, "del");
    let dup = button(ui, cx, "duplicate", "Make a copy to change separately", true, "dup");
    let edit = button(ui, cx, "pencil", "Draw inside it", true, "edit");
    let place = button(ui, cx, "plus", "Place on the canvas (or drag the row there)", !r.self_nest, "place");
    if place {
        acts.push(Act::Place(r.id.clone()));
    }
    if edit {
        acts.push(Act::Edit(r.id.clone()));
    }
    if dup {
        acts.push(Act::Copy(r.id.clone()));
    }
    if del {
        acts.push(Act::Delete(r.id.clone(), r.name.clone()));
    }
    // The name (click to change it) and how it is used.
    let text_l = tr.right() + 10.0;
    let text_w = (x - text_l - 6.0).max(30.0);
    let name_r = Rect::from_min_size(pos2(text_l, rect.top() + 6.0), vec2(text_w, 20.0));
    match renaming {
        Some((id, text)) if *id == r.id => {
            let te = egui::TextEdit::singleline(text).id(Id::unique(("lib-name", &r.id))).font(font(sk.look, 600, m.fs)).text_color(sk.pal.text).desired_width(text_w);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(name_r));
            let resp = child.add(te);
            crate::app::controls::focus_when_opened(&child, &resp);
            let (enter, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
            if esc || (!enter && resp.lost_focus() && !crate::app::controls::away_keeps()) {
                *renaming = None;
            } else if enter || resp.lost_focus() {
                acts.push(Act::Rename(r.id.clone(), text.clone()));
                *renaming = None;
            }
        }
        _ => {
            let g = layout_fit(&p, &r.name, font(sk.look, 600, m.fs), mix(sk.pal.text), text_w, false);
            p.galley(pos2(name_r.left(), name_r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            let nr = ui.interact(name_r, Id::unique(("lib-name-hit", &r.id)), if r.self_nest { Sense::click() } else { Sense::click_and_drag() });
            if nr.clicked() {
                *renaming = Some((r.id.clone(), r.name.clone()));
            }
            if !r.self_nest {
                row_drag(ui.ctx(), &nr, r, tex);
            }
            nr.tip("Click to rename. Drag the row onto the canvas to place it.");
        }
    }
    // The line under the name wraps to a second line rather than being cut, as it does in the Electron app.
    let g = p.layout(rows::meta(r), font(sk.look, 400, m.fs_small), mix(sk.pal.faint), text_w);
    p.galley(pos2(text_l, name_r.bottom() + 2.0), g, Color32::PLACEHOLDER);
}
