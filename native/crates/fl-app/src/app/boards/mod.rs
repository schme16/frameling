//! Artboards in the native app (`src/artboards/`): the Artboards panel, the Artboard tool on the rail, the pasteboard round the page
//! (the other boards drawn behind the open one, each with its name) and the `artboards.*` commands. What each action does to the
//! document, with today's undo steps, is `fl_doc::boards`, held to today's through the real store (`native/goldens/artboards`); this
//! folder is the screen and the keys around it.

pub mod commands;
pub mod layer_drop;
pub mod panel;
pub mod tool;
pub mod overlay;
pub mod underlay;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fl_doc::boards::ops::{BoardOps, BoardView};
use fl_doc::shape_kinds::ShapeKinds;
use fl_doc::store::{Store, UiPatch};
use serde_json::Value;

/// A thing the window is asked to do for the boards (it owns the canvas, the dock and the export window).
#[derive(Clone, Debug)]
pub enum Ask {
    /// Fit every board in the window.
    FitAll,
    /// Fill the window with the open board.
    ZoomToOpen,
    /// Open the export window on this document (a board, or every board joined into one film).
    Export(Value),
    /// Open the export window on "Each as its own file" for these artboards (none given means all of them).
    ExportBoards(Vec<String>),
    /// Show a panel.
    Panel(&'static str),
    /// Say something in a toast.
    Say(String),
    /// Run a command, as a key or the palette would.
    Run(&'static str),
}

/// What the panel, the tool and the commands share.
pub struct Boards {
    pub store: Rc<RefCell<Store>>,
    pub view: RefCell<BoardView>,
    pub kinds: ShapeKinds,
    /// "Find an artboard by name" asked for the search box.
    pub find: Cell<bool>,
    /// The tool a press began with, so its moves and lift go to it even if the rail changes meanwhile.
    pub held: Cell<bool>,
    /// The size of the canvas area, which the host keeps current.
    pub vp: Cell<(f64, f64)>,
    pub asks: RefCell<Vec<Ask>>,
    pub tool: RefCell<tool::BoardTool>,
}

impl Boards {
    pub fn new(store: Rc<RefCell<Store>>, kinds: ShapeKinds) -> Rc<Boards> {
        Rc::new(Boards { store, view: RefCell::new(BoardView::new()), kinds, find: Cell::new(false), held: Cell::new(false), vp: Cell::new((800.0, 600.0)), asks: RefCell::new(Vec::new()), tool: RefCell::new(tool::BoardTool::default()) })
    }

    /// Runs some board actions on the store.
    pub fn with<R>(&self, f: impl FnOnce(&mut BoardOps) -> R) -> R {
        let mut st = self.store.borrow_mut();
        let mut view = self.view.borrow_mut();
        let mut ops = BoardOps::new(&mut st, &mut view);
        f(&mut ops)
    }

    /// `goToArtboard(id, true)`: opens an artboard, and moves the view to show it when any of it is out of sight.
    pub fn go(&self, id: &str) {
        self.with(|o| o.go_to(id));
        self.reveal();
    }

    /// `revealActive`.
    pub fn reveal(&self) {
        let (vw, vh) = self.vp.get();
        let st = self.store.borrow();
        let (ui, doc) = (st.ui(), st.doc());
        let (w, h) = (fl_doc::jv::f(doc, "width"), fl_doc::jv::f(doc, "height"));
        let inside = ui.pan_x >= 0.0 && ui.pan_y >= 0.0 && ui.pan_x + w * ui.zoom <= vw && ui.pan_y + h * ui.zoom <= vh;
        drop(st);
        if !inside {
            self.ask(Ask::ZoomToOpen);
        }
    }

    pub fn ask(&self, a: Ask) {
        self.asks.borrow_mut().push(a);
    }

    pub fn say(&self, text: &str) {
        self.ask(Ask::Say(text.to_string()));
    }

    /// Keeps what the view remembers current: call once a frame, after anything may have changed the store (undo, a tool).
    pub fn sync(&self) {
        if let (Ok(mut st), Ok(mut v)) = (self.store.try_borrow_mut(), self.view.try_borrow_mut()) {
            v.sync(&mut st);
        }
    }

    /// `zoomToArtboard`: fills the window with the open artboard (opening another one first when `id` is given).
    pub fn zoom_to(&self, id: Option<&str>) {
        if let Some(id) = id {
            self.with(|o| o.go_to(id));
        }
        self.ask(Ask::ZoomToOpen);
    }

    /// The view that shows every board, or None with only one.
    pub fn fit_all_view(&self) -> Option<(f64, f64, f64)> {
        let st = self.store.borrow();
        let doc = st.doc();
        if !fl_doc::boards::has_artboards(doc) {
            return None;
        }
        let a = fl_doc::boards::active_artboard(doc);
        let (x, y, w, h) = fl_doc::boards::all_bounds(doc);
        let (vw, vh) = self.vp.get();
        let r = crate::app::canvas::view::Rect { x: x - fl_doc::jv::f(&a, "x"), y: y - fl_doc::jv::f(&a, "y"), w, h };
        let v = crate::app::canvas::view::fit_rect_view(&r, vw, vh, 48.0, NAME_ROOM);
        Some((v.zoom, v.pan_x, v.pan_y))
    }

    /// Puts the view where the host says (fit all, or the open board filling the window).
    pub fn set_view(&self, zoom: f64, pan_x: f64, pan_y: f64) {
        self.store.borrow_mut().set_ui(UiPatch { zoom: Some(zoom), pan_x: Some(pan_x), pan_y: Some(pan_y), ..Default::default() });
    }
}

/// Room kept above the boards for their names, in screen points.
pub const NAME_ROOM: f64 = 28.0;

fn ptr_of(p: &fl_pen::stream::ToolPointer) -> fl_doc::rig_tool::Ptr {
    fl_doc::rig_tool::Ptr { x: p.x, y: p.y, shift: p.shift, alt: p.alt, modifier: p.modifier }
}

impl Boards {
    /// Tells the Artboard tool what the pen did this frame (the store must not be borrowed).
    pub fn apply(&self, outs: &[fl_pen::stream::Out], zoom: f64) {
        use fl_pen::stream::Out;
        let current = self.store.borrow().ui().tool.clone();
        for o in outs {
            match o {
                Out::Down { ptr, tool, .. } if tool == "artboard" => {
                    self.held.set(true);
                    let mut t = std::mem::take(&mut *self.tool.borrow_mut());
                    t.down(&ptr_of(ptr), self, zoom);
                    *self.tool.borrow_mut() = t;
                }
                Out::Move { ptr, .. } if self.held.get() => {
                    let mut t = std::mem::take(&mut *self.tool.borrow_mut());
                    t.moved(&ptr_of(ptr), self, zoom);
                    *self.tool.borrow_mut() = t;
                }
                Out::Up { ptr, .. } if self.held.get() => {
                    self.held.set(false);
                    let mut t = std::mem::take(&mut *self.tool.borrow_mut());
                    t.up(&ptr_of(ptr), self, zoom);
                    *self.tool.borrow_mut() = t;
                }
                Out::Cancel { .. } => {
                    self.held.set(false);
                    self.tool.borrow_mut().cancel();
                }
                Out::Hover { ptr, .. } if current == "artboard" => {
                    let mut t = std::mem::take(&mut *self.tool.borrow_mut());
                    t.hover_to(&ptr_of(ptr), self, zoom);
                    *self.tool.borrow_mut() = t;
                }
                _ => {}
            }
        }
    }
}
