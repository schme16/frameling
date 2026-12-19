//! The `artboards.*` commands (`src/artboards/commands.ts`) and the Artboard tool's pick, in the shell's table with today's ids. Their
//! keys, labels and words come from the registry; this is what each one does.

use std::rc::Rc;

use fl_doc::boards::rates::mixed_rates;
use fl_doc::boards::variation_ops::{family_of, source_of};
use fl_doc::boards::{folders, active_artboard, active_id, artboards_of, has_artboards};
use fl_doc::jv::{has, list, s_or_empty};
use fl_doc::store::{Store, UiPatch};
use fl_doc::tl::effects_edit::Node;

use super::{Ask, Boards};
use crate::app::shell::commands::{CommandTable, Handler};

/// Registers the commands the native app can do.
pub fn register(table: &mut CommandTable, b: &Rc<Boards>, choices: &fl_doc::choices::Choices) {
    let top = |st: &Store| list(st.doc(), "editing").is_empty() && st.nested_tag().is_none();
    let many = move |st: &Store| top(st) && has_artboards(st.doc());
    let can_vary = move |st: &Store| top(st) && !has(st.doc(), "sharedLayers");
    let on_variation = move |st: &Store| top(st) && has(&active_artboard(st.doc()), "variationOf");
    let has_family = move |st: &Store| top(st) && family_of(st.doc(), &active_id(st.doc())).len() > 1;
    let ok = |b: &Rc<Boards>, f: fn(&Store) -> bool| {
        let st = b.store.clone();
        move || st.try_borrow().map(|s| f(&s)).unwrap_or(true)
    };
    let _ = (&ok, &many, &can_vary);
    let gate = |b: &Rc<Boards>, f: Rc<dyn Fn(&Store) -> bool>| {
        let st = b.store.clone();
        move || st.try_borrow().map(|s| f(&s)).unwrap_or(true)
    };
    let mut add = |id: &str, h: Handler| table.register(id, h);
    let run = |b: &Rc<Boards>, f: fn(&Rc<Boards>)| {
        let b = b.clone();
        Handler::new(move || f(&b))
    };

    // The tool on the rail.
    {
        let (st, st2) = (b.store.clone(), b.store.clone());
        let h = Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui(UiPatch { tool: Some("artboard".into()), ..Default::default() });
            }
        })
        .checked(move || st2.try_borrow().map(|s| s.ui().tool == "artboard").unwrap_or(false));
        add("tools.artboard", h);
    }

    add("artboards.new", run(b, |b| {
        b.with(|o| o.new_artboard(&Default::default(), true));
        b.reveal();
    }).enabled(gate(b, Rc::new(top))));
    add("artboards.duplicate", run(b, |b| {
        b.with(|o| o.duplicate(None));
    }).enabled(gate(b, Rc::new(top))));
    add("artboards.delete", run(b, |b| {
        b.with(|o| o.delete(None));
    }).enabled(gate(b, Rc::new(many))));
    add("artboards.next", run(b, |b| step(b, 1)).enabled(gate(b, Rc::new(many))));
    add("artboards.previous", run(b, |b| step(b, -1)).enabled(gate(b, Rc::new(many))));
    add("artboards.find", run(b, |b| {
        b.find.set(true);
        b.ask(Ask::Panel("artboards"));
    }).enabled(gate(b, Rc::new(top))));
    add("artboards.zoomTo", run(b, |b| b.zoom_to(None)).enabled(gate(b, Rc::new(top))));
    add("artboards.fitAll", run(b, |b| b.ask(Ask::FitAll)).enabled(gate(b, Rc::new(many))));
    add("artboards.lineUp", run(b, |b| b.with(|o| o.arrange_all(0))).enabled(gate(b, Rc::new(many))));
    add("artboards.sameSpeed", run(b, |b| {
        let n = b.with(|o| o.same_speed_for_all());
        b.say(&format!("Every artboard now plays at {n} fps."));
    }).enabled(gate(b, Rc::new(move |s: &Store| many(s) && !has(s.doc(), "sharedLayers") && mixed_rates(s.doc())))));

    // How shots of different sizes join into one film: the fit and the picture's size. They set the same remembered answers the Export
    // dialog and the shots player read (`artboards.fit`, `artboards.pictureSize`).
    for (id, choice, value) in [
        ("artboards.fitBars", "artboards.fit", "bars"),
        ("artboards.fitFill", "artboards.fit", "fill"),
        ("artboards.pictureFirst", "artboards.pictureSize", "first"),
        ("artboards.pictureLargest", "artboards.pictureSize", "largest"),
        ("artboards.pictureCustom", "artboards.pictureSize", "custom"),
    ] {
        let ch = choices.clone();
        add(id, Handler::new(move || ch.set_choice(choice, Some(value))).enabled(gate(b, Rc::new(many))));
    }

    // Variations.
    add("artboards.makeVariation", run(b, |b| make_variation(b)).enabled(gate(b, Rc::new(can_vary))));
    for preset in ["square", "wide", "tall"] {
        // A cut of another size is framed by a camera layer of its own, and the first time it asks whether to fill the cut or fit the whole picture.
        let (b2, ch) = (b.clone(), choices.clone());
        add(&format!("artboards.variation.{preset}"), Handler::new(move || make_sized(&b2, &ch, preset)).enabled(gate(b, Rc::new(can_vary))));
    }
    add("artboards.resetVariation", run(b, |b| {
        b.with(|o| o.reset(None));
    }).enabled(gate(b, Rc::new(on_variation))));
    add("artboards.detachVariation", run(b, |b| {
        let doc = b.store.borrow().doc().clone();
        let name = s_or_empty(&active_artboard(&doc), "name").to_string();
        if b.with(|o| o.detach(None)) {
            b.say(&format!("\"{name}\" is a plain artboard now. It keeps what it shows, and no longer follows the original."));
        }
    }).enabled(gate(b, Rc::new(on_variation))));
    add("artboards.goToOriginal", run(b, |b| {
        let doc = b.store.borrow().doc().clone();
        if let Some(src) = source_of(&doc, &active_artboard(&doc)) {
            b.go(s_or_empty(&src, "id"));
        }
    }).enabled(gate(b, Rc::new(on_variation))));
    add("artboards.exportVariations", run(b, |b| {
        let doc = b.store.borrow().doc().clone();
        let ids = family_of(&doc, &active_id(&doc)).iter().map(|a| s_or_empty(a, "id").to_string()).collect();
        b.ask(Ask::ExportBoards(ids));
    }).enabled(gate(b, Rc::new(has_family))));

    // Folders. They work on the open artboard, or on the folder it is in.
    let open_folder = |st: &Store| folders::folder_of(st.doc(), &active_id(st.doc()));
    let foldered = move |st: &Store| top(st) && open_folder(st).is_some();
    add("artboards.newFolder", run(b, |b| {
        b.with(|o| o.make_folder(None));
    }).enabled(gate(b, Rc::new(top))));
    add("artboards.intoFolder", run(b, |b| {
        let n = open_node(b);
        if !b.with(|o| o.nest_node(&n)) {
            b.say("There is no folder next to this artboard to put it in.");
        }
    }).enabled(gate(b, Rc::new(many))));
    add("artboards.outOfFolder", run(b, |b| {
        let n = open_node(b);
        b.with(|o| o.outdent_node(&n));
    }).enabled(gate(b, Rc::new(foldered))));
    add("artboards.wrapFolder", run(b, |b| {
        if let Some(f) = folder_of_open(b) {
            b.with(|o| o.wrap_folder(&f));
        }
    }).enabled(gate(b, Rc::new(foldered))));
    add("artboards.ungroupFolder", run(b, |b| {
        if let Some(f) = folder_of_open(b) {
            b.with(|o| o.ungroup_folder(&f));
        }
    }).enabled(gate(b, Rc::new(foldered))));

    // Export.
    add("artboards.export", run(b, |b| b.ask(Ask::ExportBoards(Vec::new()))).enabled(gate(b, Rc::new(many))));
    let _ = artboards_of;
}

fn open_node(b: &Rc<Boards>) -> Node {
    Node::Layer(active_id(b.store.borrow().doc()))
}

fn folder_of_open(b: &Rc<Boards>) -> Option<String> {
    let st = b.store.borrow();
    folders::folder_of(st.doc(), &active_id(st.doc()))
}

/// The artboard `by` steps along the list from the open one, round the end.
fn step(b: &Rc<Boards>, by: i64) {
    let doc = b.store.borrow().doc().clone();
    let l = artboards_of(&doc);
    let open = active_id(&doc);
    let i = l.iter().position(|a| s_or_empty(a, "id") == open).unwrap_or(0) as i64;
    let n = l.len() as i64;
    let to = s_or_empty(&l[(((i + by) % n + n) % n) as usize], "id").to_string();
    b.go(&to);
}

fn make_variation(b: &Rc<Boards>) {
    if let Some(why) = fl_doc::boards::shared::why_no_variation(b.store.borrow().doc()) {
        b.say(why);
        return;
    }
    if let Some(id) = b.with(|o| o.make_variation(None)) {
        b.go(&id);
        let doc = b.store.borrow().doc().clone();
        if let Some(a) = fl_doc::boards::find_artboard(&doc, &id) {
            let root = fl_doc::boards::find_artboard(&doc, s_or_empty(&a, "variationOf")).map(|r| s_or_empty(&r, "name").to_string()).unwrap_or_default();
            b.say(&format!("Made \"{}\". It follows \"{root}\": change things here and only those things differ.", s_or_empty(&a, "name")));
        }
    }
}

/// `presetSize`: a preset cut, from the shorter side of the original so nothing gets small.
pub fn preset_size(w: f64, h: f64, preset: &str) -> (f64, f64) {
    let side = w.min(h);
    let long = (side * 16.0 / 9.0 + 0.5).floor();
    match preset {
        "square" => (side, side),
        "wide" => (long, side),
        "tall" => (side, long),
        _ => (w, h),
    }
}

/// `makeVariationOf(undefined, preset)`: a linked copy cut to a preset size, framed on the original, and opened.
fn make_sized(b: &Rc<Boards>, choices: &fl_doc::choices::Choices, preset: &'static str) {
    if let Some(why) = fl_doc::boards::shared::why_no_variation(b.store.borrow().doc()) {
        b.say(why);
        return;
    }
    let doc = b.store.borrow().doc().clone();
    let src = active_artboard(&doc);
    let root = source_of(&doc, &src).unwrap_or_else(|| src.clone());
    let (rw, rh) = fl_doc::boards::size_of(&doc, &root);
    let size = preset_size(rw, rh, preset);
    let differs = size != (rw, rh);
    let go = {
        let b = b.clone();
        move |mode: fl_doc::boards::fit::FitMode| {
            let from = s_or_empty(&active_artboard(&b.store.borrow().doc().clone()), "id").to_string();
            let Some(id) = b.with(|o| o.make_variation_sized(Some(&from), size, mode)) else { return };
            b.go(&id);
            let doc = b.store.borrow().doc().clone();
            if let Some(a) = fl_doc::boards::find_artboard(&doc, &id) {
                let root = fl_doc::boards::find_artboard(&doc, s_or_empty(&a, "variationOf")).map(|r| s_or_empty(&r, "name").to_string()).unwrap_or_default();
                b.say(&format!("Made \"{}\". It follows \"{root}\": change things here and only those things differ.", s_or_empty(&a, "name")));
            }
        }
    };
    if differs {
        let _ = choices.with_choice("variations.frame", move |v| go(fl_doc::boards::fit::FitMode::from_word(v)), &Default::default());
    } else {
        go(fl_doc::boards::fit::FitMode::Fill);
    }
}
