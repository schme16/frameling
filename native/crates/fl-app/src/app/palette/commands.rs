//! The palette's commands (`src/pixel/index.ts`, `src/pixel/commands.ts`): load, save, make one from the drawing, the picture or the
//! swatches, reduce to it and lock a layer to it. The registry already lists them with today's words; this says the native app does them.
//! Loading and taking colours from a picture need the Palette panel's own window, so those ask the panel (`Req`).

use super::{ops, Req, Reqs};
use crate::app::ask::{Queue, ToastOpts};
use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::jv::{list, s};
use fl_doc::store::Store;
use fl_pixel::palette_io::Format;
use std::cell::RefCell;
use std::rc::Rc;

fn on_pixel_layer(store: &Store) -> bool {
    let layer = fl_doc::doc::find_layer(store.doc(), store.ui().active_layer_id.as_deref()).or_else(|| list(store.doc(), "layers").last());
    layer.is_some_and(|l| s(l, "kind") == Some("pixel"))
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, asks: &Queue, reqs: &Reqs, show: Rc<dyn Fn(&str)>) {
    for (id, req) in [("palette.import", Req::Load), ("palette.fromPicture", Req::FromPicture), ("palette.recent", Req::Recent)] {
        let (r, sh) = (reqs.clone(), show.clone());
        table.register(id, Handler::new(move || {
            r.borrow_mut().push(req);
            sh("palette");
        }));
    }
    for (id, f) in [("palette.exportGpl", Format::Gpl), ("palette.exportHex", Format::Hex), ("palette.exportPal", Format::Pal)] {
        let (st, q) = (store.clone(), asks.clone());
        table.register(id, Handler::new(move || {
            let Ok(b) = st.try_borrow() else { return };
            let p = ops::doc_palette(b.doc());
            drop(b);
            let m = ops::save_palette(&p, f);
            if !m.is_empty() {
                q.toast(&m, ToastOpts::default());
            }
        }));
    }
    let (st, q, st2) = (store.clone(), asks.clone(), store.clone());
    table.register("palette.fromSwatches", Handler::new(move || {
        let Ok(mut b) = st.try_borrow_mut() else { return };
        match ops::palette_from_swatches(b.doc()) {
            Some(p) => {
                let n = p.colors.len();
                ops::switch_palette(&mut b, &p, "Palette from swatches");
                q.toast(&format!("Made a palette of {n} colour{} from the swatches.", plural(n)), ToastOpts::default());
            }
            None => {
                q.toast("This file has no swatches of its own to use. Add some in the Swatches panel first.", ToastOpts::default());
            }
        }
    }).enabled(move || st2.try_borrow().map(|b| ops::palette_from_swatches(b.doc()).is_some()).unwrap_or(true)));
    let (st, q) = (store.clone(), asks.clone());
    table.register("palette.fromDrawing", Handler::new(move || {
        let Ok(mut b) = st.try_borrow_mut() else { return };
        match ops::palette_from_drawing(&b) {
            Ok(p) => {
                let n = p.colors.len();
                ops::switch_palette(&mut b, &p, "Palette from drawing");
                q.toast(&format!("Made a palette of {n} colour{} from this drawing.", plural(n)), ToastOpts::default());
            }
            Err(m) => {
                q.toast(&m, ToastOpts::default());
            }
        }
    }));
    let (st, q, st2) = (store.clone(), asks.clone(), store.clone());
    table.register("pixel.reduceToPalette", Handler::new(move || {
        let Ok(mut b) = st.try_borrow_mut() else { return };
        if let Err(m) = ops::reduce_frame(&mut b) {
            q.toast(m, ToastOpts::default());
        }
    }).enabled(move || st2.try_borrow().map(|b| on_pixel_layer(&b)).unwrap_or(true)));
    let (st, q, st2, st3) = (store.clone(), asks.clone(), store.clone(), store.clone());
    table.register("pixel.paletteLock", Handler::new(move || {
        let Ok(mut b) = st.try_borrow_mut() else { return };
        let Some(id) = fl_doc::doc::find_layer(b.doc(), b.ui().active_layer_id.as_deref()).or_else(|| list(b.doc(), "layers").last()).and_then(|l| s(l, "id")).map(String::from) else { return };
        match ops::toggle_lock(&mut b, &id) {
            Some(m) => {
                q.toast(m, ToastOpts::default());
            }
            None => {
                q.toast("The palette lock is for pixel layers. Pick a pixel layer in the timeline first.", ToastOpts::default());
            }
        }
    }).enabled(move || st2.try_borrow().map(|b| on_pixel_layer(&b)).unwrap_or(true)).checked(move || {
        st3.try_borrow().map(|b| fl_doc::doc::find_layer(b.doc(), b.ui().active_layer_id.as_deref()).or_else(|| list(b.doc(), "layers").last()).is_some_and(|l| s(l, "kind") == Some("pixel") && fl_doc::jv::has(l, "paletteLock"))).unwrap_or(false)
    }));
}
