//! "Name" and "What to export" in the Export window: what the files are called, and whether the drawing's frames, its layers or its artboards
//! go out. Layers have their tick list here; the artboards' own row is `artboards.rs`. The plans and the files are `fl_export::layer_export`.

use super::artboards;
use super::dialog::{heading, link, note, pills, Dialog, Pill};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use egui::{Id, Ui};
use fl_doc::boards::{active_artboard, artboard_doc, artboards_of};
use fl_doc::jv::{s, s_or_empty};
use fl_export::artboard_export::{settings_of_one, ArtboardPlan, Mode};
use fl_export::layer_export::{chosen_ids, layer_names, layers_mode, merged_doc, layers_of, layers_off, layers_summary, one_layer, plan_layers, together_settings, usual_ids, LayerSet};
use fl_export::plan::{extension_of, out_name, Plan, plan_export, sheet_name, typed_name};
use fl_export::settings::{format_info, ExportSettings, Items};
use std::cell::RefCell;
use std::rc::Rc;

/// The longest name that can be typed: short enough for every disk with a layer's name after it.
const MAX_NAME: usize = 100;

/// What the window worked out last for its name and its layers, so it does not do it again every frame.
#[derive(Default)]
pub struct Cache {
    layers: RefCell<Option<(String, Rc<(Option<ArtboardPlan>, Plan)>)>>,
    names: RefCell<Option<(String, String)>>,
}

/// The text in the name box, and the name it was filled from (so a saved way that brings a name shows it).
#[derive(Default)]
pub struct NameBox {
    text: String,
    from: Option<Option<String>>,
}

/// What really goes out: what was picked, unless this drawing doesn't have it.
pub fn kind(d: &Dialog) -> Items {
    match d.st.items {
        Items::Artboards if artboards_of(&d.doc).len() < 2 => Items::Frames,
        k => k,
    }
}

/// How several layers or artboards go out. One for frames.
pub fn mode(d: &Dialog) -> Mode {
    match kind(d) {
        Items::Frames => Mode::One,
        Items::Layers => layers_mode(&d.doc, &d.st),
        Items::Artboards => artboards::mode(d),
    }
}

/// The ids that go out, in the drawing's order.
pub fn chosen(d: &Dialog) -> Vec<String> {
    match kind(d) {
        Items::Frames => Vec::new(),
        Items::Layers => chosen_ids(&d.doc, &d.st),
        Items::Artboards => artboards::chosen(d),
    }
}

/// One layer on its own: it is a plain export of one thing, so it is asked for as one file.
pub fn lone_layer(d: &Dialog) -> Option<String> {
    if kind(d) != Items::Layers || mode(d) != Mode::Each {
        return None;
    }
    let mut ids = chosen(d);
    if ids.len() == 1 { ids.pop() } else { None }
}

/// Several files come out, each on its own: they go into a folder or a zip.
pub fn many_files(d: &Dialog) -> bool {
    mode(d) == Mode::Each && lone_layer(d).is_none()
}

/// The settings change what goes out, and forget how and which went out before.
pub fn set_kind(d: &mut Dialog, k: Items) {
    if d.st.items == k {
        return;
    }
    // A layer is mostly empty, so it starts see-through; going back puts the tick back as it was.
    if k == Items::Layers {
        d.before_layers = Some(d.st.transparent);
        d.st.transparent = true;
    } else if let Some(was) = d.before_layers.take() {
        d.st.transparent = was;
    }
    (d.st.items, d.st.items_as, d.st.item_ids) = (k, None, None);
}

fn key(d: &Dialog) -> String {
    format!("{}|{}", d.frame(), serde_json::to_string(&d.settings()).unwrap_or_default())
}

fn layers_plan(d: &Dialog) -> Rc<(Option<ArtboardPlan>, Plan)> {
    let key = key(d);
    if let Some((k, p)) = d.item_cache.layers.borrow().as_ref() {
        if *k == key {
            return p.clone();
        }
    }
    let (st, ids) = (d.settings(), chosen(d));
    let plan = match (mode(d), lone_layer(d)) {
        (Mode::Joined, _) => plan_export(&LayerSet::new(&d.doc, &ids, d.frame()).strip(), &together_settings(&st), 0),
        (Mode::Merged, _) => plan_export(&merged_doc(&d.doc, &ids), &st, d.frame()),
        (_, Some(id)) => {
            let (doc, one) = one_layer(&d.doc, &id, &layer_names(&d.doc, &ids)[0], &st, true);
            plan_export(&doc, &one, d.frame())
        }
        _ => plan_export(&d.doc, &st, d.frame()),
    };
    let p = Rc::new((plan_layers(&d.doc, &st, d.frame()), plan));
    *d.item_cache.layers.borrow_mut() = Some((key, p.clone()));
    p
}

/// The plan of what goes out: the layers', the joined film's, or the open drawing's.
pub fn base_plan(d: &Dialog) -> Plan {
    if kind(d) != Items::Layers {
        return artboards::base_plan(d);
    }
    let both = layers_plan(d);
    let mut p = both.1.clone();
    p.problem = both.0.as_ref().and_then(|a| a.problem.clone());
    p
}

/// The line at the foot of the window while layers or artboards go out.
pub fn summary(d: &Dialog) -> Option<String> {
    match kind(d) {
        Items::Layers => layers_plan(d).0.as_ref().map(layers_summary),
        _ => artboards::summary(d),
    }
}

/// The note for a format that makes one frame.
pub fn single_frame_note(d: &Dialog, frame: usize) -> String {
    if mode(d) == Mode::Merged {
        return if fl_export::plan::doc_length(&d.doc) > 1 { format!("The ticked layers as they look on frame {}, the one you are looking at.", frame + 1) } else { "The ticked layers as they look now.".into() };
    }
    if kind(d) == Items::Layers {
        return if fl_export::plan::doc_length(&d.doc) > 1 { format!("Each layer as it looks on frame {}, the one you are looking at.", frame + 1) } else { "Each layer as it looks now.".into() };
    }
    artboards::single_frame_note(d, frame)
}

// ---------------------------------------------------------------- the name

/// "Saves as Hero.gif.", or the first of the files and how many more.
fn saves_as(names: &[String], total: usize, data_too: bool) -> String {
    let more = total.saturating_sub(names.len());
    let list = match names {
        [] => return String::new(),
        [a] if more == 0 => a.clone(),
        [a, b] if more == 0 => format!("{a} and {b}"),
        _ => format!("{} and {more} more", names.join(", ")),
    };
    format!("Saves as {list}{}.", if data_too { ", with the data beside it" } else { "" })
}

/// What the files will be called, as the window is set.
pub fn file_names(d: &Dialog) -> String {
    let key = format!("{}|{:?}", key(d), mode(d));
    if let Some((k, t)) = d.item_cache.names.borrow().as_ref() {
        if *k == key {
            return t.clone();
        }
    }
    let st = d.settings();
    let sheet = st.format == "sheet";
    let typed = typed_name(&st).is_some();
    let file = |plan_name: &str| match sheet {
        true => format!("{}.png", if typed { plan_name.to_string() } else { sheet_name(plan_name, "sprites") }),
        false => format!("{plan_name}.{}", extension_of(&st)),
    };
    let ids = chosen(d);
    let (names, total) = match (kind(d), mode(d)) {
        (Items::Artboards, Mode::Atlas) => (vec![format!("{}.png", fl_export::artboard_atlas::atlas_name(s(&d.doc, "name").unwrap_or(""), typed_name(&st), &st.sheet))], 1),
        (Items::Artboards, Mode::Each) => {
            let one = |id: &String| {
                let doc = artboard_doc(&d.doc, id);
                let frame = crate::app::boards::underlay::remembered_frame(id, fl_export::plan::doc_length(&doc));
                file(&plan_export(&doc, &settings_of_one(&d.doc, id, &st), frame).name)
            };
            (ids.iter().take(2).map(one).collect(), ids.len())
        }
        (Items::Layers, Mode::Each) if ids.len() != 1 => {
            let names = layer_names(&d.doc, &ids);
            let one = |(id, n): (&String, &String)| {
                let (doc, one) = one_layer(&d.doc, id, n, &st, false);
                file(&plan_export(&doc, &one, d.frame()).name)
            };
            (ids.iter().zip(&names).take(2).map(one).collect(), ids.len())
        }
        _ => (vec![file(&base_plan(d).name)], 1),
    };
    let t = saves_as(&names, total, sheet && st.sheet.engine_id() != "none");
    *d.item_cache.names.borrow_mut() = Some((key, t.clone()));
    t
}

/// The name box: it starts as the name the drawing goes by (its file's, once it is saved), and what is typed is used just as it is.
/// In stream-safe mode a file's name is not shown: the box is empty, with a stand-in.
pub fn name_row(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    let own = if d.hide_name { String::new() } else { out_name(&d.doc, &ExportSettings::default()) };
    let hint = if d.hide_name { "My drawing" } else { own.as_str() };
    heading(ui, cx, "Name", w);
    if d.name.from.as_ref() != Some(&d.st.name) {
        d.name = NameBox { text: d.st.name.clone().unwrap_or_else(|| own.clone()), from: Some(d.st.name.clone()) };
    }
    let r = ui::input(ui, cx, Id::unique("export-name"), &mut d.name.text, w, hint);
    if r.changed() {
        if let Some((at, _)) = d.name.text.char_indices().nth(MAX_NAME) {
            d.name.text.truncate(at);
        }
        d.st.name = (!d.name.text.trim().is_empty()).then(|| d.name.text.clone());
        d.name.from = Some(d.st.name.clone());
    }
    // Left empty, the box says what will be used instead.
    if r.lost_focus() && d.st.name.is_none() {
        d.name.text = own.clone();
    }
    ui::gap(ui, 4.0);
    let hidden = d.hide_name && d.st.name.is_none();
    note(ui, cx, &if hidden { "Saves under your drawing's file name, which stream-safe mode keeps off the screen.".into() } else { file_names(d) }, w);
    if d.st.name.is_some() && link(ui, cx, Id::unique("export-own-name"), "Use the drawing's name", true) {
        d.st.name = None;
    }
}

// ---------------------------------------------------------------- what to export

/// "What to export": frames, layers or artboards, and for the last two how and which.
pub fn section(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    heading(ui, cx, "What to export", w);
    let boards = artboards_of(&d.doc).len();
    let kinds = [Items::Frames, Items::Layers, Items::Artboards];
    let off = |label: &str, on: bool, why: &str| Pill { label: label.into(), enabled: on, why: why.into() };
    let items = [Pill::on("Frames"), off("Layers", !layers_of(&d.doc).is_empty(), "There are no layers to export here"), off("Artboards", boards > 1, "This drawing has one artboard. Add another and you can export several")];
    let now = kind(d);
    if let Some(i) = pills(ui, cx, "items", w, &items, kinds.iter().position(|k| *k == now)) {
        set_kind(d, kinds[i]);
    }
    // The second row of pills is a question of its own.
    if kind(d) != Items::Frames {
        ui::gap(ui, 8.0);
    }
    match kind(d) {
        Items::Frames if boards > 1 => note(ui, cx, &format!("The whole picture, from the artboard that's open ({}).", s_or_empty(&active_artboard(&d.doc), "name")), w),
        Items::Frames => note(ui, cx, "The whole picture, every layer together.", w),
        Items::Layers => layers_row(ui, cx, d, w),
        Items::Artboards => artboards::row(ui, cx, d, w),
    }
}

/// How the layers go out, and a tick for each, the top one first as in the Layers panel.
fn layers_row(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    let sheet = d.st.format == "sheet";
    let modes = [Mode::Each, Mode::Merged, Mode::Joined];
    let labels = ["Each as its own file", "Together, as you see them", if sheet { "All on one sheet" } else { "All in order, as one" }];
    let items: Vec<Pill> = modes.iter().zip(labels).map(|(m, l)| Pill { label: l.into(), enabled: layers_off(*m, &d.st).is_none(), why: layers_off(*m, &d.st).unwrap_or_default().into() }).collect();
    if let Some(i) = pills(ui, cx, "layer-mode", w, &items, modes.iter().position(|m| *m == mode(d))) {
        d.st.items_as = modes[i].word().map(str::to_string);
    }
    ui::gap(ui, 2.0);
    let doc = d.doc.clone();
    let all = layers_of(&doc);
    let picked = chosen(d);
    let mut next: Option<Vec<String>> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(14.0, 2.0);
        for l in all.iter().rev() {
            let id = s_or_empty(l, "id");
            let mut on = picked.iter().any(|p| p == id);
            let name = s(l, "name").filter(|n| !n.trim().is_empty()).unwrap_or("Layer");
            let colour = cx.pal.text;
            if ui::tick(ui, cx, Id::unique(("export-check", format!("layer-{id}"))), &mut on, name, 400, colour, cx.look.metrics().fs) {
                next = Some(all.iter().map(|x| s_or_empty(x, "id")).filter(|x| if *x == id { on } else { picked.iter().any(|p| p == x) }).map(str::to_string).collect());
            }
        }
    });
    if all.len() > 3 {
        ui::gap(ui, 4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if link(ui, cx, Id::unique("export-layers-all"), "Tick all", picked.len() < all.len()) {
                next = Some(all.iter().map(|x| s_or_empty(x, "id").to_string()).collect());
            }
            if link(ui, cx, Id::unique("export-layers-none"), "Tick none", !picked.is_empty()) {
                next = Some(Vec::new());
            }
        });
    }
    if let Some(ids) = next {
        // Ticked back to the layers that show: that is the usual set again, so it follows the drawing.
        d.st.pick_ids((ids != usual_ids(&doc)).then_some(ids));
    }
    ui::gap(ui, 4.0);
    let words = match mode(d) {
        Mode::Joined if sheet => "Each layer is a sprite of its own, named after the layer.",
        Mode::Joined if d.st.format == "pngseq" => "Each layer is a picture in the zip, named after the layer.",
        Mode::Joined => "Each layer is one picture, from the bottom layer up.",
        _ => "Each file is named after its layer.",
    };
    if mode(d) == Mode::Merged {
        note(ui, cx, "The ticked layers on top of each other, as they are in your drawing, with the rest left out. Masks and clipping between them are kept.", w);
    } else {
        note(ui, cx, &format!("{words} A layer comes out whole: masks and clipping from other layers are left off."), w);
    }
}

/// What is being exported, for the progress window and the message after ("3 layers as PNG picture").
pub fn said(kind: Items, n: usize, format: &str) -> String {
    let what = if kind == Items::Layers { "layer" } else { "artboard" };
    format!("{n} {what}{} as {}", if n == 1 { "" } else { "s" }, format_info(format).title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_names_the_first_files_and_counts_the_rest() {
        let n = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(saves_as(&n(&["Hero.gif"]), 1, false), "Saves as Hero.gif.");
        assert_eq!(saves_as(&n(&["hero.png"]), 1, true), "Saves as hero.png, with the data beside it.");
        assert_eq!(saves_as(&n(&["a.png", "b.png"]), 2, false), "Saves as a.png and b.png.");
        assert_eq!(saves_as(&n(&["a.png", "b.png"]), 5, false), "Saves as a.png, b.png and 3 more.");
        assert_eq!(saves_as(&[], 0, false), "", "nothing ticked: the foot of the window says so");
    }
}
