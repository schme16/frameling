//! The card for "Copy a bit bigger or smaller" (`src/tools/OffsetBar.tsx`, `offset.ts`): pick bigger or smaller, slide the distance and watch
//! the copy on the stage. Nothing changes until the button is pressed, and then it is one undo step (`EditCmd::Offset`). The distance and
//! the corners last used are kept, so the card starts where you left off.

use super::cmds::EditCmd;
use super::offset_path::{offset_shapes, problem_words, Corners, Keep, MAX_OFFSET};
use super::state::{Ask, EditState};
use crate::app::draw::clip::{selected_shapes, ToolCmd};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{Context, Id, Key, Modifiers, Ui};
use fl_doc::store::Store;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

/// What the stage shows while the card is open: the shapes of the drawing as they will be, and which drawing.
pub type Preview = Rc<RefCell<Option<(String, Vec<Value>)>>>;

struct Form {
    out: bool,
    px: f64,
    corners: Corners,
    /// The drawing and picked shapes it was opened for: anything else changing closes it.
    for_doc: (String, Vec<String>, f64),
    ids: HashSet<String>,
    /// What the preview was last made for.
    made: Option<(bool, f64, bool)>,
    problem: Option<&'static str>,
}

pub struct OffsetCard {
    open: Option<Form>,
    store: Rc<RefCell<Store>>,
    cmds: super::commands::Queue,
    pub preview: Preview,
    last: Cell<(f64, bool)>,
    /// The stage needs to show something different.
    pub dirty: Cell<bool>,
}

fn stamp(st: &Store) -> (String, Vec<String>, f64) {
    let ui = st.ui();
    (ui.active_layer_id.clone().unwrap_or_default(), ui.selection.clone(), ui.frame)
}

impl OffsetCard {
    pub fn new(store: Rc<RefCell<Store>>, cmds: super::commands::Queue) -> OffsetCard {
        OffsetCard { open: None, store, cmds, preview: Rc::default(), last: Cell::new((6.0, true)), dirty: Cell::new(false) }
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
                Ask::Offset => {
                    let Ok(st) = self.store.try_borrow() else { continue };
                    let picked = selected_shapes(&st);
                    if picked.is_empty() {
                        drop(st);
                        shell.asks.toast("Pick a shape on a vector layer first, then copy it a bit bigger or smaller.", crate::app::ask::ToastOpts::default());
                        continue;
                    }
                    let ids = crate::app::draw::pick::with_groups(&crate::app::draw::active_shapes(&st), &picked.iter().filter_map(|v| fl_doc::jv::s(v, "id").map(String::from)).collect::<Vec<_>>()).into_iter().collect();
                    let (d, round) = self.last.get();
                    self.open = Some(Form { out: true, px: d, corners: if round { Corners::Round } else { Corners::Sharp }, for_doc: stamp(&st), ids, made: None, problem: None });
                }
                other => state.asks.borrow_mut().push(other),
            }
        }
        let Some(mut fm) = self.open.take() else { return };
        // Anything else changing the drawing or the picked shapes ends it, so the preview never outlives what it was made for.
        if self.store.try_borrow().is_ok_and(|st| stamp(&st) != fm.for_doc) {
            self.open = Some(fm);
            return self.close();
        }
        self.refresh(&mut fm);
        let (pal, look) = (shell.palette().clone(), shell.look());
        ui::raise(ctx, "offset-card");
        let mut go = None::<bool>;
        if ui::backdrop(ctx, &pal, "offset-card") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            go = Some(false);
        }
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        ui::window(ctx, &mut cx, "offset-card", 420.0, true, |ui, cx| body(ui, cx, &mut fm, enter, &mut go));
        match go {
            Some(true) => {
                let d = if fm.out { fm.px.round() } else { -fm.px.round() };
                self.last.set((fm.px, fm.corners == Corners::Round));
                self.close();
                self.cmds.borrow_mut().push(ToolCmd::Edit(EditCmd::Offset { d, corners: fm.corners, replace: None }));
            }
            Some(false) => self.close(),
            None => {
                self.open = Some(fm);
                self.refresh_self();
            }
        }
    }

    /// The picture on the stage, made again only when the way, the distance or the corners changed.
    fn refresh(&mut self, fm: &mut Form) {
        let want = (fm.out, fm.px.round(), fm.corners == Corners::Round);
        if fm.made == Some(want) {
            return;
        }
        fm.made = Some(want);
        let Ok(st) = self.store.try_borrow() else { return };
        let d = if fm.out { want.1 } else { -want.1 };
        let all = crate::app::draw::active_shapes(&st);
        let ui = st.ui();
        let drawing = crate::app::draw::edit::active_drawing(st.doc(), ui.active_layer_id.as_deref(), ui.frame).as_deref().and_then(|d| fl_doc::jv::s(d, "id").map(String::from));
        match (offset_shapes(&all, &fm.ids, d, fm.corners, Keep::Copy), drawing) {
            (Ok(o), Some(id)) => {
                fm.problem = None;
                *self.preview.borrow_mut() = Some((id, o.shapes));
            }
            (Err(p), _) => {
                fm.problem = Some(problem_words(&p, d));
                *self.preview.borrow_mut() = None;
            }
            _ => {}
        }
        self.dirty.set(true);
    }

    fn refresh_self(&mut self) {
        if let Some(mut fm) = self.open.take() {
            self.refresh(&mut fm);
            self.open = Some(fm);
        }
    }
}

fn body(ui: &mut Ui, cx: &mut Cx, fm: &mut Form, enter: bool, go: &mut Option<bool>) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = 420.0 - 44.0;
    let sk = crate::app::controls::Skin::new(&pal, look);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Copy a bit bigger or smaller", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 6.0);
        let n = fm.ids.len();
        ui::words(ui, &format!("Makes a copy of {} the same distance away all the way round. Good for an outline round a character, or a second line.", if n == 1 { "this shape".to_string() } else { format!("these {n} shapes") }), 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 10.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (out, label) in [(true, "Bigger"), (false, "Smaller")] {
                if super::widgets::chip(ui, sk, Id::unique(("offset-way", label)), label, fm.out == out, true).clicked() {
                    fm.out = out;
                }
            }
        });
        ui::gap(ui, 10.0);
        let spec = crate::app::controls::SliderSpec::new(1.0, 60.0).step(1.0);
        if let Some(v) = crate::app::controls::slider(ui, sk, "offset-distance", "Distance", fm.px.clamp(1.0, 60.0), &spec, &format!("{} px", fm.px.round()), true).value {
            fm.px = v;
        }
        ui::gap(ui, 6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (c, label) in [(Corners::Round, "Round"), (Corners::Sharp, "Sharp")] {
                if super::widgets::chip(ui, sk, Id::unique(("offset-corners", label)), label, fm.corners == c, true).clicked() {
                    fm.corners = c;
                }
            }
        });
        ui::gap(ui, 8.0);
        let words = fm.problem.map(String::from).unwrap_or_else(|| (if fm.out { "The copy goes behind the original." } else { "The copy goes in front of the original." }).to_string());
        ui::words(ui, &words, 400, m.fs_small, pal.muted, look, inner);
        let _ = MAX_OFFSET;
        ui::gap(ui, 8.0);
    });
    ui::line(ui, &pal, 420.0);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, 36.0, |ui| {
            let ok = fm.problem.is_none();
            if ui::btn(ui, cx, Id::unique("offset-go"), "Make the copy", ui::Kind::Primary, ok) || (enter && ok) {
                *go = Some(true);
            }
            ui.add_space(8.0);
            if ui::io_btn(ui, cx, Id::unique("offset-cancel"), "Cancel", false, false) {
                *go = Some(false);
            }
        });
    });
}
