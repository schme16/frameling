//! The card for "Turn into an editable line" (`src/tools/StrokeLineBar.tsx`): a Smoothness slider, with the result shown on the stage as you
//! slide it. Nothing changes until the button is pressed, and then it is one undo step (`EditCmd::StrokeLine`).

use super::cmds::EditCmd;
use super::offset_card::Preview;
use super::state::{Ask, EditState};
use crate::app::draw::clip::{selected_shapes, ToolCmd};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{Context, Id, Key, Modifiers, Ui};
use fl_doc::store::Store;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

struct Form {
    smooth: f64,
    for_doc: (String, Vec<String>, f64),
    ids: HashSet<String>,
    made: Option<f64>,
    before: usize,
    after: usize,
}

pub struct StrokeLineCard {
    open: Option<Form>,
    store: Rc<RefCell<Store>>,
    cmds: super::commands::Queue,
    pub preview: Preview,
    /// The Smoothness left as it was last time, so a second line is turned the same way.
    last: Cell<f64>,
    pub dirty: Cell<bool>,
}

fn stamp(st: &Store) -> (String, Vec<String>, f64) {
    let ui = st.ui();
    (ui.active_layer_id.clone().unwrap_or_default(), ui.selection.clone(), ui.frame)
}

impl StrokeLineCard {
    pub fn new(store: Rc<RefCell<Store>>, cmds: super::commands::Queue) -> StrokeLineCard {
        StrokeLineCard { open: None, store, cmds, preview: Rc::default(), last: Cell::new(0.6), dirty: Cell::new(false) }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    fn close(&mut self) {
        self.open = None;
        if self.preview.borrow_mut().take().is_some() {
            self.dirty.set(true);
        }
    }

    pub fn show(&mut self, ctx: &Context, shell: &mut Shell, state: &Rc<EditState>) {
        let asks: Vec<Ask> = std::mem::take(&mut *state.asks.borrow_mut());
        for a in asks {
            match a {
                Ask::StrokeLine => {
                    let Ok(st) = self.store.try_borrow() else { continue };
                    let ids: HashSet<String> = selected_shapes(&st).iter().filter(|v| fl_doc::jv::s(v, "type") == Some("stroke")).filter_map(|v| fl_doc::jv::s(v, "id").map(String::from)).collect();
                    if ids.is_empty() {
                        shell.asks.toast("Select a brush line first. Only lines made with the Brush have this: pen shapes, rectangles and clean lines already have points to edit.", crate::app::ask::ToastOpts::default());
                        continue;
                    }
                    self.open = Some(Form { smooth: self.last.get(), for_doc: stamp(&st), ids, made: None, before: 0, after: 0 });
                }
                other => state.asks.borrow_mut().push(other),
            }
        }
        let Some(mut fm) = self.open.take() else { return };
        if self.store.try_borrow().is_ok_and(|st| stamp(&st) != fm.for_doc) {
            self.open = Some(fm);
            return self.close();
        }
        self.refresh(&mut fm);
        let (pal, look) = (shell.palette().clone(), shell.look());
        ui::raise(ctx, "stroke-line-card");
        let mut go = None::<bool>;
        if ui::backdrop(ctx, &pal, "stroke-line-card") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            go = Some(false);
        }
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        ui::window(ctx, &mut cx, "stroke-line-card", 420.0, true, |ui, cx| body(ui, cx, &mut fm, enter, &mut go));
        match go {
            Some(true) => {
                self.last.set(fm.smooth);
                let after = fm.after;
                self.close();
                self.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::StrokeLine { smooth: fm.smooth, ids: fm.ids.into_iter().collect(), after }));
            }
            Some(false) => self.close(),
            None => {
                self.open = Some(fm);
                if let Some(mut f) = self.open.take() {
                    self.refresh(&mut f);
                    self.open = Some(f);
                }
            }
        }
    }

    /// The picture on the stage, made again only when the slider moved.
    fn refresh(&mut self, fm: &mut Form) {
        if fm.made == Some(fm.smooth) {
            return;
        }
        fm.made = Some(fm.smooth);
        let Ok(st) = self.store.try_borrow() else { return };
        let all = crate::app::draw::active_shapes(&st);
        let ui = st.ui();
        let drawing = crate::app::draw::edit::active_drawing(st.doc(), ui.active_layer_id.as_deref(), ui.frame).as_deref().and_then(|d| fl_doc::jv::s(d, "id").map(String::from));
        let Some(id) = drawing else { return };
        if let Some((shapes, before, after, _)) = crate::app::draw::edit_cmds::turned_strokes(&all, &fm.ids, fm.smooth) {
            fm.before = before;
            fm.after = after;
            *self.preview.borrow_mut() = Some((id, shapes));
        }
        self.dirty.set(true);
    }
}

fn body(ui: &mut Ui, cx: &mut Cx, fm: &mut Form, enter: bool, go: &mut Option<bool>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = 420.0 - 44.0;
    let sk = crate::app::controls::Skin::new(&pal, look);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Turn into an editable line", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 6.0);
        let n = fm.ids.len();
        ui::words(ui, &format!("Swaps {} for {} with a few smooth points you can drag with Edit points. It keeps its width and tapered ends.", if n == 1 { "this brush line".to_string() } else { format!("these {n} brush lines") }, if n == 1 { "a shape" } else { "shapes" }), 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 10.0);
        let spec = crate::app::controls::SliderSpec::new(0.0, 100.0).step(1.0);
        if let Some(v) = crate::app::controls::slider(ui, sk, "stroke-line-smooth", "Smoothness", (fm.smooth * 100.0).round(), &spec, &format!("{}%", (fm.smooth * 100.0).round()), true).value {
            fm.smooth = v / 100.0;
        }
        ui::gap(ui, 4.0);
        ui::words(ui, "Closest to what I drew, on the left. Smoothest, on the right.", 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 8.0);
        ui::words(ui, &format!("{} points become {}.", fm.before, fm.after), 600, m.fs_small, pal.text, look, inner);
        ui::gap(ui, 4.0);
        ui::words(ui, "It can't go back to a pressure-sensitive brush line, but Undo can.", 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 8.0);
    });
    ui::line(ui, &pal, 420.0);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, 36.0, |ui| {
            if ui::btn(ui, cx, Id::unique("stroke-line-go"), "Turn into a line", ui::Kind::Primary, true) || enter {
                *go = Some(true);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("stroke-line-cancel"), "Cancel", false, false) {
                *go = Some(false);
            }
        });
    });
}
