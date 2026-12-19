//! Copying layers, shapes or an artboard into another open drawing: from a command (Copy to another drawing...), or by dropping a
//! layer or an artboard on that drawing's tab. The bundle is packed from the drawing in front (`fl_doc::transfer`), that drawing's tab
//! comes forward, the bundle goes in as one undo step, and then (as asked once) you stay there or go back.

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::choices::{AskOpts, ChoiceDef, ChoiceOption, Gently};
use fl_doc::transfer::{self, Bundle, Fit};

use super::*;

/// What goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    /// These layers (empty: the picked ones, or the one you're on).
    Layers(Vec<String>),
    /// The shapes selected on the canvas.
    Shapes,
    /// This artboard (empty: the open one).
    Board(String),
    /// This folder and all that is in it.
    Folder(String),
}

pub(super) struct Sending {
    bundle: Bundle,
    to: Option<u64>,
    back: u64,
    target: Rc<RefCell<Option<String>>>,
    fit: Rc<RefCell<Option<String>>>,
    asked_fit: bool,
    after: Rc<RefCell<Option<String>>>,
    put: bool,
}

fn rects_id() -> egui::Id {
    egui::Id::unique("tab-rects")
}
fn hover_id() -> egui::Id {
    egui::Id::unique("tab-drop-hover")
}
fn drop_id() -> egui::Id {
    egui::Id::unique("tab-drop")
}

/// Stands for a tab that isn't there yet: the plus and the empty part of the row after it. A drop there starts a new drawing.
pub const NEW_TAB: u64 = u64::MAX;

/// A new drawing made from what was dropped, waiting for a yes.
pub(super) struct Starting {
    after: After,
    answer: Rc<RefCell<Option<String>>>,
}

/// What a bundle holds, in words: `the layer "Cat"`.
fn named(b: &Bundle) -> String {
    let name = |v: &Value| fl_doc::jv::s_or_empty(v, "name").to_string();
    match b.kind {
        transfer::Kind::Layers if !b.folders.is_empty() => format!("the folder \"{}\"", name(&b.folders[0])),
        transfer::Kind::Layers if b.items.len() == 1 => format!("the layer \"{}\"", name(&b.items[0])),
        transfer::Kind::Layers => format!("{} layers", b.items.len()),
        transfer::Kind::Shapes => "what you selected".to_string(),
        transfer::Kind::Board => format!("the artboard \"{}\"", name(&b.items[0])),
    }
}

/// The tab row says where each tab is (but the one in front, which can't take a drop) for the drags to find.
pub fn publish_tabs(ctx: &egui::Context, rects: Vec<(u64, egui::Rect)>) {
    ctx.data_mut(|d| d.insert_temp(rects_id(), rects));
}

/// The tab under the pointer that a drag is over, if any; it lights up while the drag stays there.
pub fn over_tab(ctx: &egui::Context, p: Option<egui::Pos2>) -> Option<u64> {
    let p = p?;
    let rects: Vec<(u64, egui::Rect)> = ctx.data(|d| d.get_temp(rects_id())).unwrap_or_default();
    let id = rects.iter().find(|(_, r)| r.contains(p)).map(|(id, _)| *id);
    if let Some(id) = id {
        // The pass number is read before the data is locked: asking the context for it inside would wait on itself.
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(hover_id(), (id, pass)));
        ctx.request_repaint();
    }
    id
}

/// The tab a drag is over now (for the row to light it).
pub fn hovered_tab(ctx: &egui::Context) -> Option<u64> {
    let (id, pass): (u64, u64) = ctx.data(|d| d.get_temp(hover_id()))?;
    (ctx.cumulative_pass_nr() <= pass + 1).then_some(id)
}

/// A drag let go over a tab: what it carried goes into that drawing.
pub fn drop_on_tab(ctx: &egui::Context, tab: u64, pick: Pick) {
    ctx.data_mut(|d| d.insert_temp(drop_id(), (tab, pick)));
    ctx.request_repaint();
}

/// From a panel's menu: send this, asking which drawing when there are several.
pub fn send_asking(ctx: &egui::Context, pick: Pick) {
    drop_on_tab(ctx, 0, pick);
}

impl Files {
    /// Packs what goes, then sends it to `to`, or asks which drawing when there are several others.
    pub(super) fn start_send(&mut self, pick: Pick, to: Option<u64>, acts: &mut Vec<HostAction>) {
        if self.sending.is_some() || self.starting.is_some() {
            return;
        }
        let made = {
            let s = self.store.borrow();
            let (doc, ui) = (s.doc(), s.ui());
            match &pick {
                Pick::Layers(ids) => {
                    let ids = if ids.is_empty() { fl_doc::layer_picks::picked(doc, ui) } else { ids.clone() };
                    transfer::take_layers(doc, &s.blobs, &ids)
                }
                Pick::Folder(id) => transfer::take_folder(doc, &s.blobs, id),
                Pick::Shapes => transfer::take_shapes(doc, &s.blobs, crate::app::draw::clip::selected_shapes(&s)),
                Pick::Board(id) => {
                    let id = if id.is_empty() { fl_doc::boards::active_id(doc) } else { id.clone() };
                    transfer::take_board(doc, &s.blobs, &id)
                }
            }
        };
        let bundle = match made {
            Ok(b) => b,
            Err(why) => return acts.push(HostAction::Hint(why)),
        };
        if to == Some(NEW_TAB) {
            return self.ask_start(bundle, acts);
        }
        let others: Vec<(u64, String)> = self.tabs.tabs.iter().enumerate().filter(|(i, _)| *i != self.tabs.active).map(|(_, t)| (t.id, t.info.shown())).collect();
        if others.is_empty() {
            return acts.push(HostAction::Hint("There's no other drawing open to copy it to. Open one or start a new one (File > New), then try again.".into()));
        }
        let to = to.filter(|t| others.iter().any(|(id, _)| id == t)).or_else(|| (others.len() == 1).then(|| others[0].0));
        let target = Rc::new(RefCell::new(None));
        if to.is_none() {
            let what = named(&bundle);
            let options = others.iter().map(|(id, name)| ChoiceOption { once: Some(true), ..ChoiceOption::new(&id.to_string(), name) }).collect();
            let mut def = ChoiceDef::new("tabs.sendTo", "Copy to another drawing", &format!("Copy {what} into which drawing?"), options, &others[0].0.to_string(), "Drawings");
            def.must_ask = Some(true);
            self.choices.register_choice(def);
            let (t, ctx) = (target.clone(), self.ctx.clone());
            let _ = self.choices.choose("tabs.sendTo", move |v| {
                *t.borrow_mut() = Some(v);
                ctx.request_repaint();
            });
        }
        let back = self.tabs.front().id;
        self.sending = Some(Sending { bundle, to, back, target, fit: Rc::new(RefCell::new(None)), asked_fit: false, after: Rc::new(RefCell::new(None)), put: false });
        self.ctx.request_repaint();
    }

    /// Something was let go on the plus or the empty part of the row: asks whether to start a new drawing with a copy of it.
    fn ask_start(&mut self, bundle: Bundle, acts: &mut Vec<HostAction>) {
        let made = transfer::start_new(&bundle, self.store.borrow().doc());
        let (doc, blobs) = match made {
            Ok(m) => m,
            Err(why) => return acts.push(HostAction::Hint(why)),
        };
        let what = named(&bundle);
        let loaded = Box::new(Loaded { doc, manifest: Value::Null, warnings: Vec::new(), blobs, history: None });
        // It has no file yet, so it shows as unsaved and closing it asks.
        let after = After::Load { path: None, loaded, dirty: true, recent: false, hint: Some(format!("A new drawing, started with {what}.")) };
        // The question names what was dropped, so it is worded afresh each time.
        let plain = self.choices.get_choice_def("tabs.dropNew");
        if let Some(plain) = &plain {
            let mut def = (**plain).clone();
            def.title = "Make a new drawing?".into();
            def.question = if bundle.kind == transfer::Kind::Board {
                format!("Make a new drawing from {what}? It gets a copy of everything on it, with the same page size, speed and background.")
            } else {
                format!("Make a new drawing that starts with {what}? It gets a copy, and the same page size, speed, length and background as this drawing.")
            };
            self.choices.register_choice(def);
        }
        let answer = Rc::new(RefCell::new(None));
        let (a, ctx) = (answer.clone(), self.ctx.clone());
        let _ = self.choices.choose("tabs.dropNew", move |v| {
            *a.borrow_mut() = Some(v);
            ctx.request_repaint();
        });
        // Preferences keeps the plain wording.
        if let Some(plain) = plain {
            self.choices.register_choice((*plain).clone());
        }
        self.starting = Some(Starting { after, answer });
        self.ctx.request_repaint();
    }

    /// Opens the new drawing in a tab once the answer is yes. A no, or a sheet closed without an answer, drops it.
    fn start_frame(&mut self) {
        let Some(s) = self.starting.take() else { return };
        let answer = s.answer.borrow().clone();
        match answer.as_deref() {
            Some("make") => self.tab_ops.push(tabs_impl::TabOp::Open(s.after)),
            None if self.dialog_up() => self.starting = Some(s),
            _ => {}
        }
    }

    /// Moves a send along, a step a frame: the drawing comes forward, a question is answered, it goes in, you go back (or not).
    pub(super) fn send_frame(&mut self, acts: &mut Vec<HostAction>) {
        if let Some((tab, pick)) = self.ctx.data_mut(|d| {
            let got = d.get_temp::<(u64, Pick)>(drop_id());
            d.remove::<(u64, Pick)>(drop_id());
            got
        }) {
            self.start_send(pick, Some(tab), acts);
        }
        self.start_frame();
        let Some(mut s) = self.sending.take() else { return };
        let calm = matches!(self.busy, Busy::Idle | Busy::Writing { .. }) && !self.store.borrow().swap_refused() && self.unsaved.is_none() && self.quit_sheet.is_none() && self.quit_run.is_none();
        if s.to.is_none() {
            let answer = s.target.borrow().clone();
            match answer {
                Some(v) => match v.parse::<u64>().ok().filter(|id| self.tabs.index_of(*id).is_some()) {
                    Some(id) => s.to = Some(id),
                    None => return,
                },
                // Asked and not answered yet; a sheet closed without an answer leaves the send behind.
                None if self.dialog_up() => {
                    self.sending = Some(s);
                    return;
                }
                None => return,
            }
        }
        let to = s.to.unwrap();
        if self.tabs.index_of(to).is_none() {
            return acts.push(HostAction::Hint("That drawing was closed, so nothing was copied.".into()));
        }
        if !calm || (!s.put && self.tabs.front().id != to && !self.do_switch(to)) {
            self.sending = Some(s);
            self.ctx.request_repaint();
            return;
        }
        if !s.put {
            let refused = transfer::why_not(&s.bundle, self.store.borrow().doc());
            if let Some(why) = refused {
                acts.push(HostAction::Hint(why));
                self.do_switch(s.back);
                return;
            }
            // Layers that run past the end: asked once, then remembered.
            let long = transfer::runs_long(&s.bundle, self.store.borrow().doc());
            if long && s.fit.borrow().is_none() {
                if !s.asked_fit {
                    s.asked_fit = true;
                    let (slot, ctx) = (s.fit.clone(), self.ctx.clone());
                    let _ = self.choices.with_choice(
                        "tabs.longerLayer",
                        move |v| {
                            *slot.borrow_mut() = Some(v.to_string());
                            ctx.request_repaint();
                        },
                        &AskOpts::default(),
                    );
                }
                if s.fit.borrow().is_none() {
                    self.sending = Some(s);
                    return;
                }
            }
            let fit = if s.fit.borrow().as_deref() == Some("cut") { Fit::Cut } else { Fit::Longer };
            let done = transfer::put(&mut self.store.borrow_mut(), &s.bundle, fit);
            match done {
                Ok(words) => acts.push(HostAction::Hint(words)),
                Err(why) => {
                    acts.push(HostAction::Hint(why));
                    self.do_switch(s.back);
                    return;
                }
            }
            s.put = true;
            let (slot, ctx) = (s.after.clone(), self.ctx.clone());
            let _ = self.choices.with_choice(
                "tabs.afterSend",
                move |v| {
                    *slot.borrow_mut() = Some(v.to_string());
                    ctx.request_repaint();
                },
                &AskOpts { gently: Some(Gently::Yes), ..Default::default() },
            );
        }
        let after = s.after.borrow().clone();
        match after.as_deref() {
            Some("stay") => {
                if !self.do_switch(s.back) {
                    self.sending = Some(s);
                }
            }
            Some(_) => {}
            None => self.sending = Some(s),
        }
        self.ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_over_a_tab_lights_it_and_a_drop_is_left_for_the_file_side() {
        let ctx = egui::Context::default();
        let mut seen = None;
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                publish_tabs(ui.ctx(), vec![(7, egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(100.0, 30.0)))]);
                assert_eq!(over_tab(ui.ctx(), Some(egui::pos2(500.0, 20.0))), None);
                seen = over_tab(ui.ctx(), Some(egui::pos2(50.0, 20.0)));
            });
            out.textures_delta.clear();
        }
        assert_eq!(seen, Some(7));
        assert_eq!(hovered_tab(&ctx), Some(7));
        drop_on_tab(&ctx, 7, Pick::Shapes);
        assert_eq!(ctx.data(|d| d.get_temp::<(u64, Pick)>(drop_id())), Some((7, Pick::Shapes)));
    }
}
