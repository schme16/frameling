//! The Edit menu's placing commands, handed to the shell's table (`src/select/align-commands.ts`, `select/commands.ts`, `src/repeat/index.ts`,
//! `select/edge.ts`): Align and Space out, Type an exact position and size, the Repeat set, and Grow, shrink and feather. Each only puts an
//! `EditCmd` in the queue the drawing tools read, so keys, menus and the palette run them one way. Greyed ones say what would turn them on.

use super::cmds::{EdgeWay, EditCmd};
use super::state::{Ask, EditState};
use crate::app::dock::state::DockModel;
use crate::app::draw::clip::{selected_shapes, ToolCmd};
use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::edit_ops::{AlignKind, AlignTo, Axis, MIN_SPREAD};
use fl_doc::repeats::can_repeat;
use fl_doc::store::Store;
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;

pub type Queue = Rc<RefCell<Vec<ToolCmd>>>;

const ALIGN: [(&str, AlignKind); 6] = [
    ("select.alignLeft", AlignKind::Left),
    ("select.alignCentre", AlignKind::Centre),
    ("select.alignRight", AlignKind::Right),
    ("select.alignTop", AlignKind::Top),
    ("select.alignMiddle", AlignKind::Middle),
    ("select.alignBottom", AlignKind::Bottom),
];

/// Is the layer you're on a vector layer (what the shape commands work on)?
pub fn on_vector(store: &Store) -> bool {
    crate::app::draw::commands::merge_layer(store).is_some()
}

fn on_merge(store: &Store) -> bool {
    crate::app::draw::commands::merge_layer(store).is_some_and(|l| l.2)
}

/// How many shapes are picked on a vector layer.
pub fn picked_count(store: &Store) -> usize {
    selected_shapes(store).len()
}

/// The picked shapes a repeat can go on.
fn repeatable(store: &Store) -> usize {
    selected_shapes(store).iter().filter(|v| can_repeat(v)).count()
}

fn repeating(store: &Store) -> bool {
    selected_shapes(store).iter().any(|v| can_repeat(v) && v.get("repeat").is_some_and(|r| !matches!(r, Value::Null)))
}

/// Is exactly one symbol picked (a lone symbol keeps its own size and turn)?
fn lone_symbol(store: &Store) -> bool {
    let sel = selected_shapes(store);
    sel.len() == 1 && fl_doc::symbols::is_instance(&sel[0])
}

fn edge_ready(store: &Store) -> bool {
    // On a pixel layer it works on the pixel selection (and says so when there is none).
    crate::app::draw::on_pixel_layer(store) || (on_vector(store) && picked_count(store) > 0)
}

pub const NEED_SHAPES_OR_PIXELS: &str = "Select some shapes first, or make a pixel selection.";
pub const NEED_SOMETHING_PICKED: &str = "Select something first: pixels with the Select tool, or shapes on a vector layer.";
const NEED_REPEAT: &str = "Select a shape that repeats first.";
const NEED_SHAPE_TO_REPEAT: &str = "Select a shape on a vector layer first.";

pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, cmds: &Queue, model: &Rc<RefCell<DockModel>>, st: &Rc<EditState>, asks: &crate::app::ask::Queue, ctx: &egui::Context) {
    let can = |store: &Rc<RefCell<Store>>, f: fn(&Store) -> bool| {
        let s = store.clone();
        move || s.try_borrow().map(|s| f(&s)).unwrap_or(true)
    };
    let send = |cmds: &Queue, c: EditCmd| {
        let q = cmds.clone();
        move || q.borrow_mut().push(ToolCmd::Edit(c.clone()))
    };

    // Align: the six edges and middles, to the page or to their own box.
    for (id, kind) in ALIGN {
        let (q, st2) = (cmds.clone(), st.clone());
        table.register(
            id,
            Handler::new(move || q.borrow_mut().push(ToolCmd::Edit(EditCmd::Align { kind, wanted: st2.align_to() }))).enabled(can(store, |s| on_vector(s) && picked_count(s) > 0)).reason(|| Some(NEED_SHAPES_OR_PIXELS.to_string())),
        );
    }
    for (id, axis) in [("select.spreadAcross", Axis::Across), ("select.spreadDown", Axis::Down)] {
        table.register(id, Handler::new(send(cmds, EditCmd::Spread { axis, gap: None })).enabled(can(store, |s| picked_count(s) >= MIN_SPREAD)).reason(|| Some("Select three or more shapes first.".to_string())));
    }
    let (st1, st2) = (st.clone(), st.clone());
    table.register("select.alignToPage", Handler::new(move || st1.set_align_to(if st1.align_to() == AlignTo::Page { AlignTo::Selection } else { AlignTo::Page })).checked(move || st2.align_to() == AlignTo::Page));

    // Type an exact position and size: brings the section up and puts the keyboard on X.
    let (m, st1, st2, s2) = (model.clone(), st.clone(), st.clone(), store.clone());
    table.register(
        "select.numbers",
        Handler::new(move || {
            let mut d = m.borrow_mut();
            d.show_panel("selection-numbers");
            // Held at the top for a moment: the sections above find their heights as they come into view, which would push X off the top.
            d.reveal_at_top("selection-numbers");
            drop(d);
            st1.focus_numbers.set(true);
        })
        .enabled(move || st2.picked.try_borrow().map_or(true, |p| p.rect().is_some()) || s2.try_borrow().map_or(true, |s| !s.ui().selection.is_empty()))
        .reason(|| Some("Select something first.".to_string())),
    );

    // Repeat.
    let can_repeat_now = |s: &Store| repeatable(s) > 0 && !on_merge(s);
    let why_not_repeat = |store: Rc<RefCell<Store>>| {
        move || {
            Some(match store.try_borrow() {
                Ok(s) if repeatable(&s) > 0 => super::repeat_ops::MERGED.to_string(),
                _ => NEED_SHAPE_TO_REPEAT.to_string(),
            })
        }
    };
    for (id, c) in [("repeat.grid", EditCmd::RepeatGrid), ("repeat.ring", EditCmd::RepeatRing { upright: None }), ("repeat.mirror", EditCmd::RepeatMirror)] {
        table.register(id, Handler::new(send(cmds, c)).enabled(can(store, can_repeat_now)).reason(why_not_repeat(store.clone())));
    }
    // Reset size and turn: a lone symbol back to full size and straight.
    table.register("symbols.resetTransform", Handler::new(send(cmds, EditCmd::ResetInstance)).enabled(can(store, lone_symbol)).reason(|| Some("Select a symbol on the canvas first.".to_string())));
    // The Repeat tool: drag a ring's centre, a mirror line or a grid's step on the page, and every copy follows.
    {
        let st = store.clone();
        table.register(
            "repeat.tool",
            Handler::new(move || {
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.set_ui(fl_doc::store::UiPatch { tool: Some("repeat".into()), ..Default::default() });
                }
            })
            .enabled(can(store, on_vector))
            .reason(|| Some("Pick a vector layer first, because repeats are made of vector shapes.".to_string())),
        );
    }
    for (id, c) in [("repeat.expand", EditCmd::RepeatExpand), ("repeat.off", EditCmd::RepeatOff)] {
        table.register(id, Handler::new(send(cmds, c)).enabled(can(store, repeating)).reason(|| Some(NEED_REPEAT.to_string())));
    }

    // Grow, shrink and feather: shapes are the picked ones here; pixel selections come with the pixel work.
    for (id, way) in [("select.grow", EdgeWay::Grow), ("select.shrink", EdgeWay::Shrink), ("select.feather", EdgeWay::Feather)] {
        let (q, st1) = (cmds.clone(), st.clone());
        table.register(id, Handler::new(move || q.borrow_mut().push(ToolCmd::Edit(EditCmd::Edge { way, px: st1.reach.get() }))).enabled(can(store, edge_ready)).reason(|| Some(NEED_SOMETHING_PICKED.to_string())));
    }
    let st1 = st.clone();
    // Copy a bit bigger or smaller: the card.
    let st_offset = st.clone();
    table.register(
        "offset.card",
        Handler::new(move || st_offset.ask(Ask::Offset))
            .enabled(can(store, |s| !s.ui().selection.is_empty() && on_vector(s)))
            .reason(|| Some("Select a shape on a vector layer first.".to_string())),
    );
    // Turn a brush line into an editable one: the card.
    let st_line = st.clone();
    table.register("arrange.strokeToLine", Handler::new(move || st_line.ask(Ask::StrokeLine)).enabled(can(store, on_vector)).reason(|| Some("Pick a vector layer first, because brush lines are made on vector layers.".to_string())));
    table.register("select.edge", Handler::new(move || st1.ask(Ask::Edge)).enabled(can(store, edge_ready)).reason(|| Some(NEED_SOMETHING_PICKED.to_string())));

    // Turn by any angle: the card with the slider (`pixel.rotate`).
    let st1 = st.clone();
    table.register("pixel.rotate", Handler::new(move || st1.ask(Ask::Rotate)).enabled(can(store, crate::app::draw::on_pixel_layer)).reason(|| Some("Pick a pixel layer first.".to_string())));

    // Levels, Curves and Auto levels: the pixel layer's tones (`tone.*`).
    for (id, curves) in [("tone.levels", false), ("tone.curves", true)] {
        let st1 = st.clone();
        table.register(id, Handler::new(move || st1.ask(Ask::Tone(curves))).enabled(can(store, crate::app::draw::on_pixel_layer)).reason(|| Some("Curves and Levels change the pixels of a pixel layer. Pick one in the Layers panel, or add one.".to_string())));
    }
    let q = cmds.clone();
    table.register("tone.auto", Handler::new(move || q.borrow_mut().push(ToolCmd::PixelOp(crate::app::draw::clip::PixelOp::AutoLevels))).enabled(can(store, crate::app::draw::on_pixel_layer)).reason(|| Some("Curves and Levels change the pixels of a pixel layer. Pick one in the Layers panel, or add one.".to_string())));

    // Copy as SVG: the picked shapes as SVG text on the clipboard, for another app.
    let (s1, s2, q, ctx) = (store.clone(), store.clone(), asks.clone(), ctx.clone());
    let kinds = crate::app::draw::kinds::kinds();
    table.register(
        "edit.copySvg",
        Handler::new(move || {
            let Ok(s) = s1.try_borrow() else { return };
            let shapes = selected_shapes(&s);
            let bounds = fl_doc::shape_geom::shapes_bounds(s.doc(), &kinds, &shapes).map(|b| (b.x, b.y, b.w, b.h));
            let out = bounds.and_then(|b| fl_export::svg::shapes_to_svg(s.doc(), &s.blobs, &shapes, b));
            match out {
                None => {
                    q.toast("There is nothing in the selection that can be written as SVG.", crate::app::ask::ToastOpts { kind: Some(crate::app::ask::Kind::Warn), ..Default::default() });
                }
                Some((svg, left)) => {
                    ctx.copy_text(svg);
                    let note = if left == 0 {
                        "Copied as SVG text. Paste it into a code editor, or an app that reads SVG, such as Inkscape or Figma.".to_string()
                    } else {
                        format!("Copied as SVG text. {} in the selection (a symbol, say) couldn't be written as SVG, so {} left out.", if left == 1 { "One thing".to_string() } else { format!("{left} things") }, if left == 1 { "it was" } else { "they were" })
                    };
                    q.toast(&note, crate::app::ask::ToastOpts::default());
                }
            }
        })
        .enabled(move || s2.try_borrow().map(|s| on_vector(&s) && picked_count(&s) > 0).unwrap_or(true))
        .reason(|| Some("Select some shapes first.".to_string())),
    );

    // The page: canvas size and speed, and see-through.
    let st1 = st.clone();
    table.register("document.settings", Handler::new(move || st1.ask(Ask::PageSettings(None))));
    let (s1, s2, q) = (store.clone(), store.clone(), asks.clone());
    let see = super::page_settings::SeeThrough::default();
    table.register(
        "document.seeThrough",
        Handler::new(move || {
            if let Ok(mut s) = s1.try_borrow_mut() {
                let words = see.toggle(&mut s);
                q.toast(&words, crate::app::ask::ToastOpts::default());
            }
        })
        .checked(move || s2.try_borrow().map(|s| super::page_settings::SeeThrough::is_on(&s)).unwrap_or(false)),
    );

    // Saved selections: give the picked shapes a name, and bring them back.
    let st1 = st.clone();
    table.register("select.save", Handler::new(move || st1.ask(Ask::SaveSelection)).enabled(can(store, edge_ready)).reason(|| Some(NEED_SOMETHING_PICKED.to_string())));
    let st1 = st.clone();
    table.register("select.saved", Handler::new(move || st1.ask(Ask::Saved)));
}
