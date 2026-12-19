//! A few switches in the palette that live with the tool settings: the pen's eraser end and stabilizer (`src/tablet/index.ts`), the paint
//! bucket seeing lines on all layers (`src/tools/fill.ts`), and what is remembered between launches (`src/tools/rememberUi.ts`).

use super::state::{PenPatch, ToolState};
use crate::app::ask::{Queue, ToastOpts};
use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::choices::Choices;
use fl_doc::store::Store;
use fl_doc::tool_options::PencilTip;
use fl_pixel::px::BrushShape;
use std::cell::RefCell;
use std::rc::Rc;

/// The tool whose pen options the stabilizer command changes: the one in hand, when it is a pen tool.
fn pen_tool(store: &Store) -> Option<String> {
    let t = &store.ui().tool;
    fl_pen::settings::PEN_TOOLS.contains(&t.as_str()).then(|| t.clone())
}

pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, tools: &Rc<RefCell<ToolState>>, choices: &Choices, asks: &Queue, start_pair: crate::app::colours::StartPair) {
    // The pen's eraser end: flip the pen over and it erases.
    let (ts, ts2) = (tools.clone(), tools.clone());
    table.register(
        "pen.eraserEnd",
        Handler::new(move || {
            if let Ok(mut t) = ts.try_borrow_mut() {
                let mut next = t.pen.clone();
                next.pen.eraser_end = !next.pen.eraser_end;
                t.set_pen_settings(next);
            }
        })
        .checked(move || ts2.try_borrow().map(|t| t.pen.pen.eraser_end).unwrap_or(false)),
    );
    // The stabilizer for the tool in hand: off, or 40.
    let (ts, st, ts2, st2, st3) = (tools.clone(), store.clone(), tools.clone(), store.clone(), store.clone());
    table.register(
        "pen.stabilizer",
        Handler::new(move || {
            let Some(tool) = st.try_borrow().ok().and_then(|s| pen_tool(&s)) else { return };
            if let Ok(mut t) = ts.try_borrow_mut() {
                let now = t.pen.tool(&tool).map_or(0.0, |p| p.stabilizer);
                t.set_pen(&tool, PenPatch { stabilizer: Some(if now > 0.0 { 0.0 } else { 40.0 }), ..Default::default() });
            }
        })
        .enabled(move || st2.try_borrow().map(|s| pen_tool(&s).is_some()).unwrap_or(false))
        .checked(move || {
            let Some(tool) = st3.try_borrow().ok().and_then(|s| pen_tool(&s)) else { return false };
            ts2.try_borrow().map(|t| t.pen.tool(&tool).is_some_and(|p| p.stabilizer > 0.0)).unwrap_or(false)
        }),
    );
    register_pencil_tip(table, store, tools, asks);
    // The grain of chalk and charcoal grows with the stick, or stays one size.
    let (st, ts, st2, ts2, st3, ts3) = (store.clone(), tools.clone(), store.clone(), tools.clone(), store.clone(), tools.clone());
    table.register(
        "brush.grainFollow",
        Handler::new(move || super::toggle_grain_follow(&st, &ts))
            .enabled(move || matches!((st2.try_borrow(), ts2.try_borrow()), (Ok(s), Ok(t)) if super::grain_follow_now(&s, &t).is_some()))
            .checked(move || matches!((st3.try_borrow(), ts3.try_borrow()), (Ok(s), Ok(t)) if super::grain_follow_now(&s, &t) == Some(true))),
    );
    // The paint bucket on a pixel layer: only the touching pixels, and a smooth edge.
    let (ts, ts2) = (tools.clone(), tools.clone());
    table.register(
        "fill.onlyTouching",
        Handler::new(move || {
            if let Ok(mut t) = ts.try_borrow_mut() {
                t.set_fill(|f| f.all_of_colour = !f.all_of_colour);
            }
        })
        .checked(move || ts2.try_borrow().map(|t| !t.fill.all_of_colour).unwrap_or(false)),
    );
    let (ts, ts2) = (tools.clone(), tools.clone());
    table.register(
        "fill.smoothEdge",
        Handler::new(move || {
            if let Ok(mut t) = ts.try_borrow_mut() {
                t.set_fill(|f| f.smooth = !f.smooth);
            }
        })
        .checked(move || ts2.try_borrow().map(|t| t.fill.smooth).unwrap_or(false)),
    );
    // The paint bucket sees lines on all layers.
    let (ts, ts2) = (tools.clone(), tools.clone());
    table.register(
        "fill.allLayers",
        Handler::new(move || {
            if let Ok(mut t) = ts.try_borrow_mut() {
                t.set_fill(|f| f.all_layers = !f.all_layers);
            }
        })
        .checked(move || ts2.try_borrow().map(|t| t.fill.all_layers).unwrap_or(false)),
    );
    // Whether the onion skin comes back on at launch.
    let (c1, c2, q) = (choices.clone(), choices.clone(), asks.clone());
    table.register(
        "settings.rememberOnion",
        Handler::new(move || {
            let now = c1.current_choice("memory.onion").as_deref() != Some("fresh");
            c1.set_choice("memory.onion", Some(if now { "fresh" } else { "remember" }));
            q.toast(if now { "The onion skin will start off at launch." } else { "The onion skin will come back on at launch, if you left it on." }, ToastOpts::default());
        })
        .checked(move || c2.current_choice("memory.onion").as_deref() != Some("fresh")),
    );
    // Everything remembered back to how a new install has it, now and for next time.
    let (st, ts, q) = (store.clone(), tools.clone(), asks.clone());
    table.register(
        "settings.forgetDrawing",
        Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let start = fl_doc::ui_memory::read_remembered(&fl_doc::ui_memory::remembered_of(&fl_doc::store::initial_ui(s.doc())), s.ui());
            s.set_ui_with(|ui| fl_doc::ui_memory::apply_remembered(ui, &start, true));
            // The colours go back to the pair the Starting colours preference names.
            let (a, b) = start_pair.borrow().clone();
            s.set_ui_with(|ui| fl_doc::colour::reset_colours(ui, &a, &b));
            drop(s);
            if let Ok(mut t) = ts.try_borrow_mut() {
                t.set_remembered(None);
            }
            q.toast("Brush, colours, onion skin and looping are back to the starting values.", ToastOpts::default());
        }),
    );
    // The ways of selecting, as the keys that name them have them (`src/select/commands.ts`): the Select tool for the kind of layer you are on.
    let on_pixel = |st: &Store| crate::app::draw::on_pixel_layer(st);
    for (id, vector, pixel) in [("select.box", Some("select"), Some("pixel-select")), ("select.lasso", Some("select-lasso"), Some("pixel-select-lasso")), ("select.magnetic", Some("select-magnetic"), Some("pixel-select-magnetic")), ("select.wand", None, Some("pixel-select-wand"))] {
        let (st, q, st2) = (store.clone(), asks.clone(), store.clone());
        let mut h = Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let tool = if on_pixel(&s) {
                pixel
            } else if id == "select.box" && crate::app::draw::on_tile_layer(&s) {
                Some("tile-select")
            } else {
                vector
            };
            match tool {
                Some(t) => s.set_ui(fl_doc::store::UiPatch { tool: Some(t.to_string()), ..Default::default() }),
                None => {
                    q.toast("The magic wand picks pixels by colour, so it works on pixel layers.", ToastOpts::default());
                }
            }
        });
        if vector.is_none() {
            h = h.enabled(move || st2.try_borrow().map(|s| on_pixel(&s)).unwrap_or(true));
        }
        table.register(id, h);
    }
    // The Hand: dragging moves the page (the canvas does that for any tool that doesn't draw).
    let (st, st2) = (store.clone(), store.clone());
    table.register(
        "tools.hand",
        Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui(fl_doc::store::UiPatch { tool: Some("hand".into()), ..Default::default() });
            }
        })
        .checked(move || st2.try_borrow().map(|s| s.ui().tool == "hand").unwrap_or(false)),
    );
}

/// What a tip command does for the layer in hand, as a pure choice: `pixel` says whether the pencil is on a pixel layer (round and square
/// only, kept as the pixel brush's own shape) or a vector one (round, square and chisel). `want` None means the next one round.
/// Returns the new vector tip, the new pixel shape and what to say, or None when there is nothing to change.
pub fn pencil_tip_choice(pixel: bool, vector: PencilTip, shape: BrushShape, want: Option<PencilTip>) -> Option<(PencilTip, BrushShape, String)> {
    if pixel {
        let next = match want {
            Some(PencilTip::Square) => BrushShape::Square,
            Some(PencilTip::Round) => BrushShape::Round,
            Some(PencilTip::Chisel) => return None,
            None => if shape == BrushShape::Square { BrushShape::Round } else { BrushShape::Square },
        };
        let name = if next == BrushShape::Square { "Square" } else { "Round" };
        return Some((vector, next, format!("Pencil tip: {name}")));
    }
    let next = want.unwrap_or_else(|| vector.next());
    Some((next, shape, format!("Pencil tip: {}", next.label())))
}

fn register_pencil_tip(table: &mut CommandTable, store: &Rc<RefCell<Store>>, tools: &Rc<RefCell<ToolState>>, asks: &Queue) {
    for (id, want) in [("pencil.tip", None), ("pencil.tipRound", Some(PencilTip::Round)), ("pencil.tipSquare", Some(PencilTip::Square)), ("pencil.tipChisel", Some(PencilTip::Chisel))] {
        let (st, ts, q) = (store.clone(), tools.clone(), asks.clone());
        let (st2, ts2) = (store.clone(), tools.clone());
        let mut h = Handler::new(move || {
            let pixel = st.try_borrow().map(|s| crate::app::draw::on_pixel_layer(&s)).unwrap_or(false);
            let Ok(mut t) = ts.try_borrow_mut() else { return };
            match pencil_tip_choice(pixel, t.settings.pencil_tip, t.pixel.brush_shape, want) {
                Some((tip, shape, say)) => {
                    t.set_settings(|x| x.pencil_tip = tip);
                    t.set_pixel(|p| p.brush_shape = shape);
                    q.toast(&say, ToastOpts::default());
                }
                None => {
                    q.toast("The chisel is for vector layers. On a pixel layer the pencil is Square or Round.", ToastOpts::default());
                }
            }
        });
        if let Some(w) = want {
            h = h.checked(move || {
                let pixel = st2.try_borrow().map(|s| crate::app::draw::on_pixel_layer(&s)).unwrap_or(false);
                ts2.try_borrow().map(|t| if pixel { (w == PencilTip::Round) == (t.pixel.brush_shape == BrushShape::Round) && w != PencilTip::Chisel } else { t.settings.pencil_tip == w }).unwrap_or(false)
            });
        }
        table.register(id, h);
    }
}

#[cfg(test)]
mod tip_tests {
    use super::*;

    #[test]
    fn the_cycle_goes_round_square_chisel_on_a_vector_layer() {
        let mut tip = PencilTip::Round;
        let mut seen = vec![];
        for _ in 0..4 {
            let (n, _, say) = pencil_tip_choice(false, tip, BrushShape::Square, None).unwrap();
            seen.push(say);
            tip = n;
        }
        assert_eq!(seen, ["Pencil tip: Square", "Pencil tip: Chisel", "Pencil tip: Round", "Pencil tip: Square"]);
    }

    #[test]
    fn a_pixel_layer_flips_between_square_and_round_and_leaves_the_vector_tip_alone() {
        let (v, s, say) = pencil_tip_choice(true, PencilTip::Chisel, BrushShape::Square, None).unwrap();
        assert_eq!((v, s, say.as_str()), (PencilTip::Chisel, BrushShape::Round, "Pencil tip: Round"));
        let (_, s, _) = pencil_tip_choice(true, PencilTip::Round, BrushShape::Round, None).unwrap();
        assert_eq!(s, BrushShape::Square);
        assert_eq!(pencil_tip_choice(true, PencilTip::Round, BrushShape::Square, Some(PencilTip::Chisel)), None);
        let (_, s, _) = pencil_tip_choice(true, PencilTip::Round, BrushShape::Square, Some(PencilTip::Round)).unwrap();
        assert_eq!(s, BrushShape::Round);
    }

    #[test]
    fn a_picked_tip_on_a_vector_layer_leaves_the_pixel_shape_alone() {
        let (v, s, _) = pencil_tip_choice(false, PencilTip::Round, BrushShape::Round, Some(PencilTip::Square)).unwrap();
        assert_eq!((v, s), (PencilTip::Square, BrushShape::Round));
    }
}
