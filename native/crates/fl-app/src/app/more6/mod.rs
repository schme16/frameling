//! Commands, sixth pass: what the fourth pass left in View, File and Help. Each piece is in its own file, each answers the commands the
//! catalogue lists for it, and the window holds one [`Pass6`] that gives them their frame.

pub mod lost;
pub mod pen_check;
pub mod pen_live;
pub mod pet;
pub mod place;
pub mod popout;
pub mod screen;
pub mod versions;

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::store::Store;

use crate::app::shell::Shell;

pub struct Pass6 {
    lost: lost::Lost,
    lost_watch: lost::Watch,
    screen: screen::Screen,
    versions: versions::Versions,
    place: place::Place,
    popout: popout::Popout,
    pub pet: Rc<pet::Shared>,
    /// His house as a window of its own.
    house: pet::house::HouseWindow,
    pub pen_check: pen_check::PenCheck,
    store: Rc<RefCell<Store>>,
    last_version: u64,
    last_drew: std::time::Instant,
}

impl Pass6 {
    pub fn new(shell: &mut Shell, store: Rc<RefCell<Store>>) -> Pass6 {
        let lost = lost::Lost::new(store.clone(), shell.asks.clone());
        lost.register(&mut shell.commands);
        let screen = screen::Screen::new(shell.prefs_win.choices.clone(), shell.asks.clone());
        screen.register(&mut shell.commands);
        let versions = versions::Versions::new(store.clone(), shell.prefs_win.choices.clone(), shell.asks.clone());
        versions.register(&mut shell.commands);
        let place = place::Place::new(store.clone(), shell.asks.clone());
        place.register(&mut shell.commands);
        let popout = popout::Popout::new(store.clone(), shell.prefs_win.choices.clone());
        popout.register(&mut shell.commands);
        let pen_check = pen_check::PenCheck::new().with_memory();
        pen_check.register(&mut shell.commands);
        let pet = pet::Shared::new();
        // He settles in before he notes you've arrived, so he can see that the day is new.
        pet.settle_in(crate::app::files::disk::now_ms(), &shell.prefs_win.choices);
        pet.visit();
        pet::register(&mut shell.commands, &pet, Rc::new(|| true), &shell.prefs_win.choices, &shell.asks);
        let house = pet::house::HouseWindow::new(pet.clone(), store.clone());
        Pass6 { lost, lost_watch: lost::Watch::new(), screen, versions, place, popout, pet, house, pen_check, store: store.clone(), last_version: 0, last_drew: std::time::Instant::now() }
    }

    /// The Marks pen, so the second window can show the marks.
    pub fn set_marks(&mut self, m: crate::app::marks::Shared) {
        self.popout.marks = Some(m);
    }

    /// Each frame: the hints that watch the drawing, the screen, and what the commands asked of the window.
    pub fn frame(&mut self, ctx: &egui::Context, shell: &mut Shell, files: &mut crate::app::files::ctl::Files, main_through: bool) -> Vec<crate::app::files::ctl::HostAction> {
        let mut acts = Vec::new();
        if self.place.paste.take() {
            self.place.paste_picture(ctx);
        }
        self.versions.frame(ctx, shell, files, &mut acts);
        self.popout.frame(ctx, main_through);
        self.house.frame(ctx, shell);
        self.pen_check.show(ctx, shell);
        // He notices what you do: a stroke every so often counts, and so does playing.
        if let Ok(st) = self.store.try_borrow() {
            if st.doc_version != self.last_version {
                self.last_version = st.doc_version;
                // Opening a file isn't you drawing: only a change you made holds off a present.
                if st.ui().dirty {
                    self.pet.edited();
                }
                if st.ui().dirty && self.last_drew.elapsed().as_secs() >= 2 {
                    self.last_drew = std::time::Instant::now();
                    self.pet.tell(pet::model::PetEvent::Drew);
                }
            }
        }
        // A present he made you, opened as a drawing of your own.
        if let Some(id) = self.pet.open_doc.take() {
            let present = self.pet.pet.borrow().presents.iter().find(|p| p.id == id).cloned();
            if let Some(p) = present {
                let doc = pet::gifts::doc_of_present(&p);
                files.guard(crate::app::files::ctl::After::Make { doc, blobs: Default::default(), label: "drawing from Quill".into() }, shell, &mut acts);
                self.pet.open_present_mark(&id);
                self.pet.note_fuss(pet::Fuss::Given);
                *self.pet.said.borrow_mut() = self.pet.pick_line("pet.present.opened", &[]);
            }
        }
        if pet::frame(&self.pet, &self.store, &shell.asks, shell.prefs.show_quill) {
            // His house is a window of its own now: the commands, the toast's Have a look and a scratch all bring it up.
            self.house.show();
        }
        self.lost_watch.frame(ctx, &self.lost);
        if self.lost.recentre.take() {
            shell.request("view.center");
        }
        let (scale, onboarded, busy) = (shell.prefs.ui_scale, shell.prefs.onboarded, shell.asks.has_sheet());
        if let Some(n) = self.screen.frame(ctx, scale, onboarded, busy) {
            shell.prefs.ui_scale = n;
            shell.prefs_changed();
        }
        acts
    }

    /// Over the canvas: the handles and the bar of Move, size and turn the reference picture. `to_win` and `to_doc` are the canvas's view.
    pub fn overlays(&mut self, ctx: &egui::Context, shell: &Shell, canvas: egui::Rect, to_win: &dyn Fn((f64, f64)) -> egui::Pos2, to_doc: &dyn Fn(egui::Pos2) -> (f64, f64), zoom: f64) {
        self.place.handles(ctx, shell, canvas, to_win, to_doc, zoom);
        self.place.bar(ctx, shell, canvas);
    }
}
