//! The menus on the layer column: a layer's (the "..." button and a right-click), a pair's and one half of a pair's, and a folder's
//! (`layerMenu`, `pairMenu`, `halfMenu` in `Layers.tsx`, `FolderBody` and `lookMenu` in `effects/TimelineBits.tsx`). Built from the document
//! as it is when the menu opens; each item says what it does when picked.

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::jv::{f, has, list, s, s_or_empty};
use fl_doc::settle::pairs::pair_of;
use fl_doc::store::{Store, UiPatch};
use fl_doc::tl::effects_edit::Node;
use serde_json::Value;

use super::edit::menu::{Entry, Item, SliderRow};
use super::edit::Hub;
use super::layer_extras::{is_solo, label_words, LAYER_LABELS};

/// What the panel itself has to do (its own state is out of a menu item's reach): open a name box or fold a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SideAct {
    RenameLayer(String),
    RenameFolder(String),
    ToggleFolder(String),
    /// Copy this folder, and all in it, to another open drawing.
    SendFolder(String),
}

/// Where menu items leave a [`SideAct`] for the panel.
pub type Acts = Rc<RefCell<Vec<SideAct>>>;

fn say_kind(l: &Value) -> String {
    match s(l, "kind") {
        Some("pixel") => format!("pixel layer, {}px squares", fl_doc::jv::f(l, "pixelSize").max(1.0)),
        Some("tilemap") => "tilemap layer".into(),
        Some("camera") => "camera".into(),
        _ => "vector layer".into(),
    }
}

/// A pair's name for its row: the layers' name without the "(pixels)" or "(vectors)" tag (`pairName`).
pub fn pair_name(name: &str) -> String {
    let t = name.trim_end();
    if let Some(stripped) = t.strip_suffix(')') {
        if let Some(at) = stripped.rfind('(') {
            let inner = stripped[at + 1..].trim().to_lowercase();
            if inner == "pixels" || inner == "vectors" {
                let rest = stripped[..at].trim();
                if !rest.is_empty() {
                    return rest.to_string();
                }
            }
        }
    }
    name.to_string()
}

fn half_word(l: &Value) -> &'static str {
    if s(l, "kind") == Some("pixel") { "Pixels" } else { "Vectors" }
}

/// Runs an edit that can refuse, and says why when it does.
fn run_say<F: Fn(&mut fl_doc::tl::ops::Ops) -> fl_doc::tl::ops::Outcome + 'static>(label: impl Into<String>, f: F) -> Item {
    Item::new(label, move |store: &mut Store, hub: &Rc<Hub>| {
        hub.run_say(store, |ops| f(ops));
    })
}

fn solo_item(doc: &Value, id: &str) -> Item {
    let id_ = id.to_string();
    Item::new(if is_solo(doc, id) { "Show the other layers again" } else { "Show only this layer (solo)" }, move |store, hub| {
        let mut mem = hub.solo.borrow_mut();
        hub.ops(store).toggle_solo(&id_, &mut mem);
    })
}

fn up_down(doc: &Value, l: &Value, id: &str) -> Vec<Entry> {
    let layers = list(doc, "layers");
    let total = layers.len();
    let index = layers.iter().position(|x| s_or_empty(x, "id") == id).unwrap_or(0);
    let in_folder = !s_or_empty(l, "folder").is_empty();
    let (a, b) = (id.to_string(), id.to_string());
    let mut up = run_say("Bring forward (move up)", move |o| o.step_layer(true, Some(&a)));
    let mut down = run_say("Send backward (move down)", move |o| o.step_layer(false, Some(&b)));
    if index + 1 >= total && !in_folder {
        up = up.disabled("This is the top layer already");
    }
    if index == 0 && !in_folder {
        down = down.disabled("This is the bottom layer already");
    }
    vec![Entry::Item(up), Entry::Item(down)]
}

/// The first part both lists share: rename, duplicate, delete, then up and down.
fn basics(doc: &Value, l: &Value, acts: &Acts, thing: &str) -> Vec<Entry> {
    let id = s_or_empty(l, "id").to_string();
    let total = list(doc, "layers").len();
    let (a, b, c) = (id.clone(), id.clone(), acts.clone());
    let mut out = vec![
        Entry::Item(Item::new("Rename", move |_, _| c.borrow_mut().push(SideAct::RenameLayer(a.clone()))).hint("F2")),
        Entry::Item(run_say(format!("Duplicate {thing}"), move |o| o.duplicate_layer(Some(&b)))),
    ];
    let d = id.clone();
    let mut del = run_say(format!("Delete {thing}"), move |o| o.delete_layer(Some(&d))).danger();
    if total < 2 {
        del = del.disabled("You need at least one layer");
    }
    out.push(Entry::Item(del));
    out.push(Entry::Item(Item::command("Merge down", "layers.mergeDown", None).enabled(crate::app::layers::merge::below(doc, &id).is_some())));
    out.push(Entry::Item(Item::command(format!("Copy {thing} to another drawing..."), "layers.copyToDrawing", None)));
    out.push(Entry::Item(Item::command(format!("Export {thing}..."), "layers.exportPicked", None)));
    // Another artboard to send it to: copy or move it there in one step.
    if super::edit::to_board::can(doc, Some(&id)) {
        out.push(Entry::Item(Item::command(format!("Copy {thing} to artboard..."), "layers.copyToArtboard", None)));
        out.push(Entry::Item(Item::command(format!("Move {thing} to artboard..."), "layers.moveToArtboard", None)));
    }
    out.push(Entry::Sep);
    out.extend(up_down(doc, l, &id));
    out
}

/// How see-through a layer is, as a slider you drag in the menu (`OpacitySlider`).
fn opacity_slider(l: &Value) -> Entry {
    let id = s_or_empty(l, "id").to_string();
    let now = if l.get("opacity").is_some() { f(l, "opacity") } else { 1.0 };
    let layer = id.clone();
    Entry::Slider(SliderRow {
        id,
        label: "See-through".into(),
        percent: (now * 100.0).round(),
        set: Rc::new(move |store, hub, v| {
            hub.run_say(store, |o| o.set_layer_opacity(&layer, v / 100.0));
        }),
    })
}

/// The effects of a layer as rows with a tick for each one that is on: a click turns it on or off for this layer. Then the Layer window.
fn effect_items(l: &Value) -> Vec<Entry> {
    use crate::app::effects::menu::{self, State};
    let id = s_or_empty(l, "id").to_string();
    let mut out = vec![Entry::Heading(menu::heading(l))];
    for (info, state) in menu::rows(l) {
        let (a, kind) = (id.clone(), info.kind);
        let label = if state == State::Paused { format!("{} (off for now)", info.label) } else { info.label.to_string() };
        out.push(Entry::Item(Item::new(label, move |store, hub| menu::toggle(store, hub, &a, kind)).checked(state == State::On)));
    }
    let a = id;
    out.push(Entry::Item(Item::new("Edit effects...", move |_, hub| hub.open_layer_window(&a))));
    out
}

/// The look entries for a layer's menu (`lookMenu`): effects and blend, clipping, masks and folders.
fn look_items(doc: &Value, l: &Value) -> Vec<Entry> {
    let id = s_or_empty(l, "id").to_string();
    let is_mask = has(l, "mask");
    let mut out = vec![Entry::Sep, Entry::Item(Item::new("Effects and blend...", |_, hub| hub.show_panel("effects")))];
    out.extend(effect_items(l));
    out.push(Entry::Item(Item::command("Clip to the layer below", "layers.clipToBelow", None).checked(has(l, "clipToBelow"))));
    if is_mask {
        let on = has(l, "visible");
        out.push(Entry::Item(Item::command(if on { "Turn this mask off (keeps it)" } else { "Turn this mask on" }, "layers.maskOnOff", None)));
        out.push(Entry::Item(Item::command(if s(l, "mask") == Some("show") { "Flip it: hide where painted" } else { "Flip it: show where painted" }, "layers.flipMask", None)));
        out.push(Entry::Item(Item::command("Take the mask off for good", "layers.removeMask", None)));
    } else {
        out.push(Entry::Item(Item::command("Add a mask to this layer", "layers.addMask", None).enabled(s(l, "kind") != Some("camera"))));
        out.push(Entry::Item(Item::command("Use this layer as a mask", "layers.useAsMask", None)));
    }
    out.push(Entry::Item(Item::command("Put in the folder next to it", "layers.intoFolder", None)));
    let in_folder = !s_or_empty(l, "folder").is_empty();
    if in_folder {
        out.push(Entry::Item(Item::command("Take out of its folder", "layers.outOfFolder", None)));
    }
    let _ = (doc, &id);
    out.push(Entry::Item(Item::command(if in_folder { "Put in a new folder inside it" } else { "Put in a new folder" }, "layers.newFolder", None)));
    out
}

/// A layer's own menu.
pub fn layer_menu(doc: &Value, layer_id: &str, acts: &Acts) -> Vec<Entry> {
    let Some(l) = list(doc, "layers").iter().find(|x| s_or_empty(x, "id") == layer_id) else { return Vec::new() };
    let id = layer_id.to_string();
    let mut out = vec![Entry::Heading(format!("{} ({})", s_or_empty(l, "name"), say_kind(l)))];
    out.push(opacity_slider(l));
    out.push(Entry::Sep);
    out.extend(basics(doc, l, acts, "layer"));
    out.push(Entry::Sep);
    let visible = has(l, "visible");
    let (a, b, c) = (id.clone(), id.clone(), id.clone());
    out.push(Entry::Item(run_say(if visible { "Hide layer" } else { "Show layer" }, move |o| o.set_layer_visible(&a, !visible))));
    let locked = has(l, "locked");
    out.push(Entry::Item(run_say(if locked { "Unlock layer" } else { "Lock layer (protect it from changes)" }, move |o| o.set_layer_locked(&b, !locked))));
    if l.get("picture").is_some_and(|p| !p.is_null()) {
        out.push(Entry::Item(Item::command("Move, size and turn the picture", "reference.place", None)));
    }
    let reference = has(l, "reference");
    out.push(Entry::Item(run_say(if reference { "Export this layer again" } else { "Reference layer (leave out of exports)" }, move |o| o.set_layer_reference(&c, !reference))));
    out.push(Entry::Item(solo_item(doc, layer_id)));
    out.push(Entry::Sep);
    out.push(Entry::Heading("Colour label".into()));
    let label = s(l, "label").filter(|x| !x.is_empty());
    let a = id.clone();
    out.push(Entry::Item(Item::new("None (the usual colour)", move |store, hub| hub.ops(store).set_layer_label(&a, None)).checked(label.is_none())));
    for c in LAYER_LABELS {
        let a = id.clone();
        out.push(Entry::Item(Item::new(label_words(c), move |store, hub| hub.ops(store).set_layer_label(&a, Some(c))).checked(label == Some(c)).swatch(c)));
    }
    out.push(Entry::Sep);
    let (a, b) = (id.clone(), id.clone());
    out.push(Entry::Item(run_say("Add a vector layer above", move |o| o.add_vector_layer(Some(Some(&a))))));
    out.push(Entry::Item(run_say("Add a pixel layer above", move |o| o.add_raster_layer(Some(Some(&b)), crate::app::draw::anywhere::new_pixel_size()))));
    out.extend(look_items(doc, l));
    // A layer in a pair keeps its pair's own items at the bottom, since the timeline shows each half as a row of its own.
    if pair_of(list(doc, "layers"), l).is_some() {
        out.push(Entry::Sep);
        out.push(Entry::Heading("This layer's pair".into()));
        out.extend(pair_items(doc, l));
    }
    out
}

fn pair_items(doc: &Value, l: &Value) -> Vec<Entry> {
    let id = s_or_empty(l, "id").to_string();
    let total = list(doc, "layers").len();
    let (a, b, c) = (id.clone(), id.clone(), id.clone());
    let mut del = run_say("Delete both halves", move |o| o.delete_pair(Some(&a))).danger();
    if total < 3 {
        del = del.disabled("You need at least one layer left");
    }
    vec![
        Entry::Item(run_say("Swap which half is on top", move |o| o.swap_pair_order(&b))),
        Entry::Item(run_say("Split the pair into two layers", move |o| o.unpair_layers(Some(&c)))),
        Entry::Item(del),
    ]
}

/// One half of a pair: hide, lock, rename, split off, delete, each for that half alone (`halfMenu`).
pub fn half_menu(doc: &Value, layer_id: &str, _acts: &Acts) -> Vec<Entry> {
    let layers = list(doc, "layers");
    let Some(h) = layers.iter().find(|x| s_or_empty(x, "id") == layer_id) else { return Vec::new() };
    let other = pair_of(layers, h);
    let id = layer_id.to_string();
    let (a, b, c, d) = (id.clone(), id.clone(), id.clone(), id.clone());
    let (visible, locked, onion_off) = (has(h, "visible"), has(h, "locked"), h.get("onion") == Some(&Value::Bool(false)));
    let mut out = vec![
        Entry::Heading(format!("{} half: {}", half_word(h), s_or_empty(h, "name"))),
        Entry::Item(Item::new("Draw on this half", {
            let id = id.clone();
            move |store, _| store.set_ui(fl_doc::store::UiPatch { active_layer_id: Some(Some(id.clone())), ..Default::default() })
        })),
        Entry::Sep,
        Entry::Item(run_say(if visible { "Hide this half" } else { "Show this half" }, move |o| o.set_layer_visible(&a, !visible))),
        Entry::Item(run_say(if locked { "Unlock this half" } else { "Lock this half (protect it from changes)" }, move |o| o.set_layer_locked(&b, !locked))),
        Entry::Item(run_say(if onion_off { "Show this half in the onion skin" } else { "Leave this half out of the onion skin" }, move |o| o.set_layer_onion(&c, onion_off))),
        opacity_slider(h),
        Entry::Sep,
    ];
    let (r, e, g, x) = (id.clone(), id.clone(), id.clone(), id.clone());
    let acts = _acts.clone();
    out.push(Entry::Item(Item::new("Rename this half", move |_, _| acts.borrow_mut().push(SideAct::RenameLayer(r.clone())))));
    let mut swap = run_say("Swap which half is on top", move |o| o.swap_pair_order(&e));
    if other.is_none() {
        swap = swap.disabled("This layer has no other half");
    }
    out.push(Entry::Item(swap));
    out.push(Entry::Item(run_say("Split the pair into two layers", move |o| o.unpair_layers(Some(&g)))));
    let mut del = run_say(format!("Delete this {} half", s(h, "kind").unwrap_or("vector")), move |o| o.delete_layer(Some(&x))).danger();
    if list(doc, "layers").len() < 2 {
        del = del.disabled("You need at least one layer");
    }
    let _ = d;
    out.push(Entry::Item(del));
    out
}

/// A pair's row menu: what acts on the whole pair, then each half's own (`pairMenu`).
pub fn pair_menu(doc: &Value, layer_id: &str, acts: &Acts) -> Vec<Entry> {
    let layers = list(doc, "layers");
    let Some(l) = layers.iter().find(|x| s_or_empty(x, "id") == layer_id) else { return Vec::new() };
    let Some(other) = pair_of(layers, l) else { return layer_menu(doc, layer_id, acts) };
    let total = layers.len();
    let id = layer_id.to_string();
    let both = [l, other];
    let hidden = both.iter().all(|x| !has(x, "visible"));
    let locked = both.iter().all(|x| has(x, "locked"));
    let lowest = layers.iter().position(|x| s_or_empty(x, "id") == layer_id).unwrap_or(0).min(layers.iter().position(|x| s_or_empty(x, "id") == s_or_empty(other, "id")).unwrap_or(0));
    let highest = layers.iter().position(|x| s_or_empty(x, "id") == layer_id).unwrap_or(0).max(layers.iter().position(|x| s_or_empty(x, "id") == s_or_empty(other, "id")).unwrap_or(0));
    let in_folder = !s_or_empty(l, "folder").is_empty();
    let (a, b, c, d, e, g, h2) = (id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone(), id.clone());
    let acts2 = acts.clone();
    let ra = id.clone();
    let mut del = run_say("Delete both halves", move |o| o.delete_pair(Some(&a))).danger();
    if total < 3 {
        del = del.disabled("You need at least one layer left");
    }
    let mut up = run_say("Bring forward (move up)", move |o| o.step_layer(true, Some(&b)));
    let mut down = run_say("Send backward (move down)", move |o| o.step_layer(false, Some(&c)));
    if highest + 1 >= total && !in_folder {
        up = up.disabled("This is the top layer already");
    }
    if lowest == 0 && !in_folder {
        down = down.disabled("This is the bottom layer already");
    }
    let mut out = vec![
        Entry::Heading(format!("{} (a pair: pixels and vectors)", pair_name(s_or_empty(l, "name")))),
        Entry::Item(Item::new("Rename the pair", move |_, _| acts2.borrow_mut().push(SideAct::RenameLayer(ra.clone()))).hint("F2")),
        Entry::Item(run_say("Duplicate the pair", move |o| o.duplicate_layer(Some(&d)))),
        Entry::Item(del),
        Entry::Sep,
        Entry::Item(up),
        Entry::Item(down),
        Entry::Item(run_say("Swap which half is on top", move |o| o.swap_pair_order(&e))),
        Entry::Sep,
        Entry::Item(run_say(if hidden { "Show both halves" } else { "Hide both halves" }, move |o| o.set_pair_visible(&g, hidden))),
    ];
    let lid = h2.clone();
    out.push(Entry::Item(run_say(if locked { "Unlock both halves" } else { "Lock both halves" }, move |o| o.set_pair_locked(&lid, !locked))));
    out.push(Entry::Item(run_say("Split the pair into two layers", move |o| o.unpair_layers(Some(&h2)))));
    // Pixels on the left, vectors on the right: that is the order here, too.
    let mut halves = [l, other];
    halves.sort_by_key(|x| if s(x, "kind") == Some("pixel") { 0 } else { 1 });
    for h in halves {
        let hid = s_or_empty(h, "id").to_string();
        let (v, k) = (has(h, "visible"), has(h, "locked"));
        let (p, q, r) = (hid.clone(), hid.clone(), hid.clone());
        out.push(Entry::Sep);
        out.push(Entry::Heading(format!("{} half", half_word(h))));
        out.push(Entry::Item(run_say(if v { "Hide" } else { "Show" }, move |o| o.set_layer_visible(&p, !v))));
        out.push(Entry::Item(run_say(if k { "Unlock" } else { "Lock" }, move |o| o.set_layer_locked(&q, !k))));
        out.push(Entry::Item(run_say(format!("Delete the {} half", s(h, "kind").unwrap_or("vector")), move |o| o.delete_layer(Some(&r))).danger()));
    }
    out
}

/// A folder's menu.
pub fn folder_menu(folder: &Value, n: usize, collapsed: bool, first_layer: Option<&str>, acts: &Acts) -> Vec<Entry> {
    let id = s_or_empty(folder, "id").to_string();
    let (a, b) = (id.clone(), id.clone());
    let (acts1, acts2, acts3) = (acts.clone(), acts.clone(), acts.clone());
    let sf = id.clone();
    let wrap = id.clone();
    let out = id.clone();
    let has_parent = !s_or_empty(folder, "parent").is_empty();
    let first = first_layer.map(str::to_string);
    let (c, d, e) = (id.clone(), id.clone(), id.clone());
    let nest = Item::new("Put in the folder next to it", move |store: &mut Store, hub: &Rc<Hub>| {
        if !hub.run(store, |ops| ops.nest_node(&Node::Folder(c.clone()))) {
            hub.say("There is no folder next to this one to put it in, or that would go too deep.");
        }
    });
    let mut out_item = Item::new("Take out of its folder", move |store: &mut Store, hub: &Rc<Hub>| {
        hub.run(store, |ops| ops.outdent_node(&Node::Folder(d.clone())));
    });
    if !has_parent {
        out_item = out_item.disabled("This folder is not inside another one");
    }
    vec![
        Entry::Heading(format!("{} (folder, {n} layer{})", s_or_empty(folder, "name"), if n == 1 { "" } else { "s" })),
        Entry::Item(Item::new("Rename", move |_, _| acts1.borrow_mut().push(SideAct::RenameFolder(a.clone()))).hint("F2")),
        Entry::Item(Item::new("See-through, blend and effects...", move |store: &mut Store, hub: &Rc<Hub>| {
            if let Some(id) = &first {
                store.set_ui(UiPatch { active_layer_id: Some(Some(id.clone())), ..Default::default() });
            }
            hub.show_panel("effects");
        })),
        Entry::Item(Item::new(if collapsed { "Unfold" } else { "Fold (hide its layers here)" }, move |_, _| acts2.borrow_mut().push(SideAct::ToggleFolder(b.clone())))),
        Entry::Sep,
        Entry::Item(Item::new("Put in a new folder", move |store: &mut Store, hub: &Rc<Hub>| {
            hub.run(store, |ops| ops.wrap_folder(&wrap));
        })),
        Entry::Item(nest),
        Entry::Item(out_item),
        Entry::Item(Item::new("Copy the folder to another drawing...", move |_, _| acts3.borrow_mut().push(SideAct::SendFolder(sf.clone())))),
        Entry::Item(Item::new("Export these layers...", move |store: &mut Store, hub: &Rc<Hub>| {
            crate::app::layers::pick_folder(store, &out);
            hub.run_command("layers.exportPicked");
        })),
        Entry::Sep,
        Entry::Item(Item::new("Take the layers out (remove folder)", move |store: &mut Store, hub: &Rc<Hub>| {
            hub.run(store, |ops| ops.ungroup_folder(&e));
        })),
    ]
}

/// The labels of the items in a menu, for the tests.
#[cfg(test)]
pub fn labels(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|e| match e {
            Entry::Item(i) => Some(i.label.clone()),
            Entry::Heading(h) => Some(format!("# {h}")),
            Entry::Slider(sl) => Some(format!("~ {}", sl.label)),
            Entry::Sep => None,
        })
        .collect()
}

#[cfg(test)]
pub fn item<'a>(entries: &'a [Entry], label: &str) -> &'a Item {
    entries
        .iter()
        .find_map(|e| match e {
            Entry::Item(i) if i.label == label => Some(i),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no item {label:?} in {:?}", labels(entries)))
}
