//! The brush commands (`src/brushes/index.ts`): pick a starter by name, open the picker, save, update, rename and delete a brush, step
//! through them, put a tip or its parts back, and share the ones you keep. The registry lists them with today's words and keys.

use super::card::Mode;
use super::{Library, Side};
use crate::app::shell::commands::{CommandTable, Handler};
use fl_doc::brush_library as lib;
use fl_doc::jv::{list, s_or_empty};
use fl_doc::registry::Registry;
use fl_doc::store::{Store, UiPatch};
use std::cell::RefCell;
use std::rc::Rc;

/// Brings the brush options up, with the brush tool on a vector layer, so a name box has somewhere to show.
fn show_options(l: &Library, store: &Rc<RefCell<Store>>, show: &dyn Fn(&str)) {
    if l.side() == Side::Vector {
        if let Ok(mut s) = store.try_borrow_mut() {
            if s.ui().tool != "brush" {
                s.set_ui(UiPatch { tool: Some("brush".into()), ..Default::default() });
            }
        }
    }
    show("tool-options");
}

/// The brush tool and its options, which is where a brush made from your drawing shows.
fn show_brush_tool(store: &Rc<RefCell<Store>>, show: &dyn Fn(&str)) {
    if let Ok(mut s) = store.try_borrow_mut() {
        s.set_ui(UiPatch { tool: Some("brush".into()), ..Default::default() });
    }
    show("tool-options");
}

pub fn register(table: &mut CommandTable, registry: &Registry, l: &Rc<Library>, store: &Rc<RefCell<Store>>, show: Rc<dyn Fn(&str)>, pixel_cmds: &Rc<RefCell<Vec<crate::app::draw::clip::ToolCmd>>>) {
    let mut cmd = |id: &str, run: Box<dyn Fn()>, enabled: Option<Box<dyn Fn() -> bool>>| {
        let mut h = Handler::new(run);
        if let Some(e) = enabled {
            h = h.enabled(e);
        }
        table.register(id, h);
    };
    // Pick a brush by name: one command for every brush the registry lists ("Brush: Ballpoint pen").
    for c in registry.all_commands() {
        let Some(id) = c.id.strip_prefix("brush.pick.") else { continue };
        let (lb, id) = (l.clone(), id.to_string());
        cmd(&c.id, Box::new(move || void(lb.pick(&id))), None);
    }
    // The sticks: one command for each ("Stick: Chalk").
    for c in registry.all_commands() {
        let Some(stick) = c.id.strip_prefix("brush.stick.") else { continue };
        let (lb, st, sh, stick) = (l.clone(), store.clone(), show.clone(), stick.to_string());
        cmd(&c.id, Box::new(move || {
            show_options(&lb, &st, &*sh);
            if lb.side() == Side::Vector {
                lb.set_stick(&stick);
            } else {
                void(lb.refuse_words("Sticks are for the Brush on a drawing layer. On a pixel layer, use the Chalk and charcoal tool and pick its medium."));
            }
        }), None);
    }
    let (lb, st, sh) = (l.clone(), store.clone(), show.clone());
    cmd("brush.picker", Box::new(move || {
        show_options(&lb, &st, &*sh);
        lb.picker.borrow_mut().wanted = 40;
    }), None);
    let lb = l.clone();
    cmd("brush.favourite", Box::new(move || void(lb.toggle_favourite())), None);
    let (lb, st, sh) = (l.clone(), store.clone(), show.clone());
    cmd("brush.saveAs", Box::new(move || {
        show_options(&lb, &st, &*sh);
        lb.card.borrow_mut().start(Mode::Save, "", "");
    }), None);
    let (lb, lb2) = (l.clone(), l.clone());
    cmd("brush.update", Box::new(move || void(lb.update_active())), Some(Box::new(move || lb2.active_own().is_some() && lb2.state(lb2.side()).1)));
    let (lb, lb2, st, sh) = (l.clone(), l.clone(), store.clone(), show.clone());
    cmd("brush.rename", Box::new(move || {
        let Some(own) = lb.active_own() else { return };
        show_options(&lb, &st, &*sh);
        lb.card.borrow_mut().start(Mode::Rename, lib::name_of(&own), own.get("group").and_then(|g| g.as_str()).unwrap_or(""));
    }), Some(Box::new(move || lb2.active_own().is_some())));
    let (lb, lb2) = (l.clone(), l.clone());
    cmd("brush.delete", Box::new(move || void(lb.delete_active())), Some(Box::new(move || lb2.active_own().is_some())));
    for (id, by) in [("brush.next", 1), ("brush.previous", -1)] {
        let lb = l.clone();
        cmd(id, Box::new(move || lb.step(by)), None);
    }
    let (lb, lb2) = (l.clone(), l.clone());
    cmd("brush.backToHowItCame", Box::new(move || void(lb.back_to_how_it_came())), Some(Box::new(move || lb2.parts().changed)));
    for (id, what) in [("brush.resetTip", "tip"), ("brush.resetStick", "stick"), ("brush.resetPaper", "paper")] {
        let (lb, lb2) = (l.clone(), l.clone());
        cmd(id, Box::new(move || void(lb.reset(what))), Some(Box::new(move || {
            let p = lb2.parts();
            match what {
                "tip" => p.tip,
                "stick" => p.stick,
                _ => p.paper,
            }
        })));
    }
    // The tip: plain, or any of the kinds.
    let kinds: Vec<Option<&'static str>> = std::iter::once(None).chain(fl_geom::tip::TIPS.iter().map(|t| Some(t.id))).collect();
    for k in kinds {
        let id = format!("brush.tip.{}", k.unwrap_or("plain"));
        let (lb, st, sh) = (l.clone(), store.clone(), show.clone());
        cmd(&id, Box::new(move || {
            show_options(&lb, &st, &*sh);
            lb.set_tip_kind(k);
        }), None);
    }
    for (id, by) in [("brush.tipNext", 1), ("brush.tipPrevious", -1)] {
        let (lb, st) = (l.clone(), store.clone());
        cmd(id, Box::new(move || {
            lb.step_tip(by);
            if let Ok(mut s) = st.try_borrow_mut() {
                if s.ui().tool != "brush" {
                    s.set_ui(UiPatch { tool: Some("brush".into()), ..Default::default() });
                }
            }
        }), None);
    }
    // One column or two in the picker, and what this kind of layer cannot draw of the brush.
    let lb = l.clone();
    cmd("brush.rows", Box::new(move || lb.flip_rows()), None);
    let (lb, lb2, st, sh) = (l.clone(), l.clone(), store.clone(), show.clone());
    cmd("brush.kept", Box::new(move || {
        show_options(&lb, &st, &*sh);
        lb.ctx.data_mut(|d| d.insert_temp(egui::Id::unique("brush-kept").with("open"), true));
    }), Some(Box::new(move || lb2.picked_listed().is_some_and(|p| lb2.kept_for(&p, lb2.side()).iter().any(|k| !k.no_row)))));
    // Back to the usual pixel brush: a one pixel square, after a brush made from a selection.
    let (lb, lb2) = (l.clone(), l.clone());
    cmd("brush.pixelReset", Box::new(move || lb.pixel_reset()), Some(Box::new(move || lb2.has_picture_tip())));
    // A brush from the selection (Ctrl+Alt+B): the picked pixels on a pixel layer, the picked shapes as a stamp on a drawing layer.
    {
        let (lb, st, sh, q) = (l.clone(), store.clone(), show.clone(), pixel_cmds.clone());
        cmd("brush.fromSelection", Box::new(move || {
            let kind = st.try_borrow().ok().and_then(|s| {
                let doc = s.doc();
                let layer = fl_doc::doc::find_layer(doc, s.ui().active_layer_id.as_deref()).or_else(|| list(doc, "layers").last());
                layer.map(|l| s_or_empty(l, "kind").to_string())
            });
            match kind.as_deref() {
                Some("pixel") => q.borrow_mut().push(crate::app::draw::clip::ToolCmd::Edit(crate::app::edit::cmds::EditCmd::BrushFromSelection)),
                Some("vector") => {
                    if lb.make_stamp() {
                        show_brush_tool(&st, &*sh);
                    }
                }
                Some(_) => void(lb.refuse_words("Brushes can be made from a drawing layer or a pixel layer.")),
                None => void(lb.refuse_words("Pick a layer with something selected on it first.")),
            }
        }), None);
    }
    // Brushes from your own drawing: along the line, and the parts of an edged brush. Each takes the selection as its drawing.
    let (lb, st, sh) = (l.clone(), store.clone(), show.clone());
    cmd("brush.makeAlong", Box::new(move || {
        if lb.make_along() {
            show_brush_tool(&st, &*sh);
        }
    }), None);
    for (slot, _, _) in super::own::EDGED_SLOTS {
        let (lb, st, sh) = (l.clone(), store.clone(), show.clone());
        cmd(&format!("brush.edged.{slot}"), Box::new(move || {
            if lb.set_edged_piece(slot) {
                show_brush_tool(&st, &*sh);
            }
        }), None);
    }
    let (lb, lb2) = (l.clone(), l.clone());
    cmd("brush.copyText", Box::new(move || lb.copy_text()), Some(Box::new(move || lb2.has_mine())));
    let lb = l.clone();
    cmd("brush.pasteText", Box::new(move || lb.paste.borrow_mut().start()), None);
    let (lb, lb2) = (l.clone(), l.clone());
    cmd("brush.saveFile", Box::new(move || lb.save_file()), Some(Box::new(move || lb2.has_mine())));
    // The pixel brush's picture tip, and a grain or dual tip from a picture file.
    let mut pixel_brush = |id: &'static str, run: fn(&Library) -> bool| {
        let (lb, st, sh) = (l.clone(), store.clone(), show.clone());
        table.register(id, Handler::new(move || {
            // Brings the pixel brush up on a pixel layer, so its options are there to see.
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui(UiPatch { tool: Some(crate::app::draw::dab::TOOL_ID.to_string()), ..Default::default() });
            }
            sh("tool-options");
            void(run(&lb));
        }));
    };
    pixel_brush("pixelbrush.tip.picture", Library::tip_picture);
    pixel_brush("pixelbrush.grain.picture", Library::grain_from_picture);
    pixel_brush("pixelbrush.dual.picture", Library::dual_from_picture);
    // The picture tip editor, and a picture file that opens in it so it can be tidied first.
    for (id, from_file) in [("pixelbrush.picture.edit", false), ("pixelbrush.picture.file", true)] {
        let (lb, st, sh) = (l.clone(), store.clone(), show.clone());
        table.register(id, Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui(UiPatch { tool: Some(crate::app::draw::dab::TOOL_ID.to_string()), ..Default::default() });
            }
            sh("tool-options");
            if from_file {
                void(lb.picture_tip_from_file());
            } else {
                lb.edit_picture_tip();
            }
        }));
    }
    // Keeping the paper this brush is on, or letting it follow the sheet again.
    let (lb, lb2, lb3) = (l.clone(), l.clone(), l.clone());
    table.register("brush.paperKeep", Handler::new(move || lb.toggle_paper_keep()).enabled(move || lb2.can_keep_paper()).checked(move || lb3.keeps_paper()));
    // The brush settings under Size: shown or folded away.
    let fold = || egui::Id::unique("tool-more-brush").with("open");
    let (lb, lb2, st, sh) = (l.clone(), l.clone(), store.clone(), show.clone());
    table.register(
        "draw.moreBrushOptions",
        Handler::new(move || {
            show_options(&lb, &st, &*sh);
            lb.ctx.data_mut(|d| {
                let now: bool = d.get_temp(fold()).unwrap_or(false);
                d.insert_temp(fold(), !now);
            });
        })
        .checked(move || lb2.ctx.data(|d| d.get_temp::<bool>(fold()).unwrap_or(false))),
    );
}

fn void<T>(_: T) {}

/// One palette command for each brush that is not a starter ("Brush: My ink"), kept in step with the list as you save, rename and delete
/// (`syncPickCommands` in `src/brushes/presets.ts`). The starters have theirs from the start (`register`). Called every frame; it does its work
/// only when the list changed.
pub fn sync_pick_commands(l: &Rc<Library>, reg: &Registry, table: &mut CommandTable, store: &Rc<RefCell<Store>>) {
    let signature = (l.list_version(), crate::app::brush_import::library::lib().list().len());
    if l.pick_synced.get() == Some(signature) {
        return;
    }
    l.pick_synced.set(Some(signature));
    for id in l.pick_registered.borrow_mut().drain(..) {
        reg.unregister_command(&id);
        table.unregister(&id);
    }
    let all = l.every();
    // The two sides share some names (Mechanical pencil, Leaves...): the pixel one says so, so the palette never lists two the same.
    let vector_names: std::collections::HashSet<String> = all.iter().filter(|p| p.vector.is_some()).map(|p| p.name.to_lowercase()).collect();
    for p in all.iter().filter(|p| !p.builtin) {
        let id = format!("brush.pick.{}", p.id);
        let label = format!("Brush: {}{}", p.name, if p.vector.is_none() && vector_names.contains(&p.name.to_lowercase()) { " (pixels)" } else { "" });
        let mut c = fl_doc::registry::Command::new(&id, &label, "Draw");
        c.description = Some(format!("Draw with the {} brush you saved.", p.name));
        c.help = Some("brush-presets".into());
        c.keywords = Some(["brush", "preset", "saved brush", "pen", "ink", "marker", "pencil"].iter().map(|k| k.to_string()).collect());
        reg.register_command(c);
        let (lb, st, pid) = (l.clone(), store.clone(), p.id.clone());
        table.register(&id, Handler::new(move || {
            if lb.pick(&pid) && lb.side() == Side::Vector {
                if let Ok(mut s) = st.try_borrow_mut() {
                    if s.ui().tool != "brush" {
                        s.set_ui(UiPatch { tool: Some("brush".into()), ..Default::default() });
                    }
                }
            }
        }));
        l.pick_registered.borrow_mut().push(id);
    }
}
