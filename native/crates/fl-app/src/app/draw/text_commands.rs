//! The Text commands, handed to the shell's table (`src/text/commands.ts`): Convert text to shapes, Put text on a curve and Take it off,
//! one per animation, and Swap fonts. The palette, the menus and the keys run them one way.

use super::text_ops as ops;
use crate::app::ask::{Queue, ToastOpts};
use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::choices::{AskOpts, Choices, Gently};
use fl_doc::store::Store;
use fl_text::anim::TEXT_ANIMS;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The Swap fonts window is asked for by raising this; the window (`swap_ui.rs`) lowers it.
pub type OpenSwap = Rc<Cell<bool>>;

fn has_text(store: &Rc<RefCell<Store>>) -> impl Fn() -> bool + 'static {
    let st = store.clone();
    move || st.try_borrow().map(|s| !ops::selected_texts(&s).is_empty()).unwrap_or(true)
}

pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, choices: &Choices, asks: &Queue, open_swap: &OpenSwap) {
    // Convert to shapes.
    let (st, q) = (store.clone(), asks.clone());
    table.register(
        "text.toShapes",
        Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let said = ops::convert_selected(&mut s, &fl_particles::kind::kinds());
            if !said.is_empty() {
                q.toast(&said, ToastOpts::default());
            }
        })
        .enabled(has_text(store)),
    );
    // Words on a curve.
    let (st, q, ch) = (store.clone(), asks.clone(), choices.clone());
    let (st2, st3) = (store.clone(), store.clone());
    table.register(
        "text.onPath",
        Handler::new(move || {
            let Ok(s) = st.try_borrow() else { return };
            if let Some(why) = ops::why_no_text_on_path(&s) {
                q.toast(why, ToastOpts::default());
                return;
            }
            // A closed shape has two natural answers (round the outside or round the inside), so it is the only one that asks.
            let closed = ops::picked_for_path(&s).1.first().and_then(fl_doc::on_path::curve_of_shape).is_some_and(|c| c.closed == Some(true));
            drop(s);
            let (st, q) = (st.clone(), q.clone());
            let _ = ch.with_choice(
                "text.pathSide",
                move |side| {
                    if let Ok(mut s) = st.try_borrow_mut() {
                        if let Err(why) = ops::put_on_curve(&mut s, side == "inside") {
                            q.toast(why, ToastOpts::default());
                        }
                    }
                },
                &AskOpts { matters: Some(closed), gently: Some(Gently::Yes) },
            );
        })
        .enabled(move || st2.try_borrow().map(|s| ops::why_no_text_on_path(&s).is_none()).unwrap_or(true))
        .reason(move || st3.try_borrow().ok().and_then(|s| ops::why_no_text_on_path(&s)).map(String::from)),
    );
    let (st, q, st2, st3) = (store.clone(), asks.clone(), store.clone(), store.clone());
    table.register(
        "text.offPath",
        Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            match ops::take_off_curve(&mut s) {
                Ok(()) => {
                    q.toast("The words are on a straight line again. They are still grouped with the curve; ungroup to move them apart.", ToastOpts::default());
                }
                Err(why) => {
                    q.toast(why, ToastOpts::default());
                }
            }
        })
        .enabled(move || st2.try_borrow().map(|s| ops::why_no_text_off_path(&s).is_none()).unwrap_or(true))
        .reason(move || st3.try_borrow().ok().and_then(|s| ops::why_no_text_off_path(&s)).map(String::from)),
    );
    // One per animation.
    for a in TEXT_ANIMS {
        let (st, q) = (store.clone(), asks.clone());
        table.register(
            &format!("text.animate.{}", a.kind.id()),
            Handler::new(move || {
                let Ok(mut s) = st.try_borrow_mut() else { return };
                match ops::add_animator(&mut s, a.kind, None) {
                    Ok(()) => {
                        q.toast(&format!("Added {}. Change its timing in the Tool options.", a.label), ToastOpts::default());
                    }
                    Err(why) => {
                        q.toast(why, ToastOpts::default());
                    }
                }
            })
            .enabled(has_text(store)),
        );
    }
    // Swap fonts opens its window.
    let open = open_swap.clone();
    table.register("text.swapFonts", Handler::new(move || open.set(true)));
    register_pixel(table, store, asks);
}

/// The pixel text commands (`src/text/pixel/commands.ts`): the Text tool for a pixel layer, the two pixel fonts, bold, and the size.
fn register_pixel(table: &mut CommandTable, store: &Rc<RefCell<Store>>, asks: &Queue) {
    use super::pixel_text::bigger;
    use super::text_look::{set_pixel_look, shown_style};
    use fl_text::parts::Look;
    use fl_text::pixel::PixelFont;
    let (st, q) = (store.clone(), asks.clone());
    table.register(
        "text.pixelType",
        Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let on_pixel = super::edit::active_layer(s.doc(), s.ui().active_layer_id.as_deref()).0.is_some_and(|i| fl_doc::jv::s(&fl_doc::jv::list(s.doc(), "layers")[i], "kind") == Some("pixel"));
            if !on_pixel {
                q.toast("Pixel text goes on a pixel layer. Pick one in the timeline, or add one with Pixel in the Layers header.", ToastOpts::default());
                return;
            }
            s.set_ui(fl_doc::store::UiPatch { tool: Some("text".into()), ..Default::default() });
            q.toast("Click on the picture, type, and press Esc to finish.", ToastOpts::default());
        }),
    );
    for (id, font) in [("classic", PixelFont::Classic), ("tiny", PixelFont::Tiny)] {
        let f2 = font.clone();
        table.register(&format!("text.pixelFont.{id}"), Handler::new(move || set_pixel_look(Look { font: Some(font.id().to_string()), ..Default::default() })).checked(move || shown_style().0.font == f2));
    }
    table.register("text.pixelBold", Handler::new(|| set_pixel_look(Look { bold: Some(!shown_style().0.bold), ..Default::default() })).checked(|| shown_style().0.bold));
    table.register("text.pixelBigger", Handler::new(|| bigger(1)).enabled(|| shown_style().0.can_grow(1)));
    table.register("text.pixelSmaller", Handler::new(|| bigger(-1)).enabled(|| shown_style().0.can_grow(-1)));
}
