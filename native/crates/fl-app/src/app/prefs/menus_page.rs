//! Preferences > Menus (`MenusPage.tsx`): change what is in the menus. Move an entry with the arrows, take it out, put one back, add any
//! command to any menu, rename a menu or submenu, make menus and submenus of your own, and put it all back the way it came. The saved
//! shape and the rules for laying it over the built-in menus are `shell/menu_edits.rs` (held to today's); this page draws the lists and
//! says what the person did.

use egui::{pos2, vec2, Color32, Rect, Sense, Stroke, StrokeKind};
use fl_doc::keys;
use fl_doc::registry::Registry;

use crate::app::shell::menu_edits::{self as me, EntryKind, MenuEdits, Shape};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::{layout, with_alpha};

use super::page::PageCx;
use super::widgets::{button, cr, Btn};

/// Where the page is: the bar (nothing), a menu, or a submenu inside one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Here {
    pub menu: Option<String>,
    pub sub: Option<String>,
}

impl Here {
    fn key(&self) -> String {
        match (&self.sub, &self.menu) {
            (Some(s), _) => me::sub_key(s),
            (None, Some(m)) => m.clone(),
            _ => "bar".into(),
        }
    }
}

#[derive(Default)]
pub struct State {
    pub here: Here,
    /// The name for a new menu or submenu being typed.
    pub new_name: String,
    /// The new words for the menu or submenu being shown, as typed.
    pub rename: String,
    pub rename_for: String,
    /// The heading words being typed, and the search for a command to add.
    pub heading: String,
    pub find: String,
}

/// What the shell lends the page for a frame, and what it asks for back.
pub struct Link {
    /// The menus as they are now, and the changes behind them.
    pub shape: Shape,
    pub edits: MenuEdits,
    /// Which workspace these belong to, for the words at the top.
    pub workspace: String,
    /// The words each menu and submenu comes with, by key (`sub:<key>` for a submenu).
    pub built_in_titles: std::collections::HashMap<String, String>,
    /// A change the page made: the new changes, and for an Undo toast what they were before and what to say.
    pub change: Option<(MenuEdits, Option<(MenuEdits, String)>)>,
}

impl Link {
    pub fn new(shape: Shape, edits: MenuEdits, workspace: String, built_in_titles: std::collections::HashMap<String, String>) -> Link {
        Link { shape, edits, workspace, built_in_titles, change: None }
    }

    fn save(&mut self, next: MenuEdits) {
        self.change = Some((next, None));
    }

    /// A change with a toast to take it back.
    fn save_with_undo(&mut self, next: MenuEdits, message: &str) {
        self.change = Some((next, Some((self.edits.clone(), message.to_string()))));
    }
}

const ROW_H: f32 = 34.0;

/// A row: its words, a tag, and small buttons from the right. Returns the number of the button pressed.
fn row(pc: &mut PageCx, id: &str, label: &str, tag: Option<&str>, muted: bool, buttons: &[(&str, bool)]) -> Option<usize> {
    let m = pc.cx.look.metrics();
    let pal = pc.cx.pal;
    let w = pc.ui.available_width();
    let (r, _) = pc.ui.allocate_exact_size(vec2(w, ROW_H), Sense::hover());
    let p = pc.ui.painter().clone();
    p.rect_filled(r, cr(m.radius_small), with_alpha(pal.raised, 0.6));
    p.rect_stroke(r, cr(m.radius_small), Stroke::new(1.0, pal.line_soft), StrokeKind::Inside);
    let mut pressed = None;
    let mut right = r.right() - 6.0;
    for (i, (text, enabled)) in buttons.iter().enumerate().rev() {
        let bw = layout(&p, text, font(pc.cx.look, 600, m.fs_small), Color32::WHITE).size().x + 22.0;
        let br = Rect::from_min_size(pos2(right - bw, r.center().y - 12.0), vec2(bw, 24.0));
        if button(pc.ui, pc.cx, pc.salt.with((id, i)), br, &Btn::new(text).small(), *enabled) {
            pressed = Some(i);
        }
        right = br.left() - 4.0;
    }
    let fg = if muted { pal.muted } else { pal.text };
    let g = layout(&p, label, font(pc.cx.look, 600, m.fs), fg);
    p.galley(pos2(r.left() + 12.0, r.center().y - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
    if let Some(t) = tag {
        let tg = layout(&p, t, font(pc.cx.look, 700, m.fs_small), pal.chosen_fg);
        let tr = Rect::from_min_size(pos2(r.left() + 12.0 + g.size().x + 8.0, r.center().y - 9.0), vec2(tg.size().x + 14.0, 18.0));
        if tr.right() < right {
            p.rect_filled(tr, cr(9.0), pal.chosen_bg);
            p.galley(pos2(tr.left() + 7.0, tr.center().y - tg.size().y / 2.0), tg, Color32::PLACEHOLDER);
        }
    }
    pressed
}

/// A one line text box with its words, in the page's look.
fn field(pc: &mut PageCx, id: &str, text: &mut String, hint: &str, width: f32) -> egui::Response {
    let m = pc.cx.look.metrics();
    let pal = pc.cx.pal;
    let (r, _) = pc.ui.allocate_exact_size(vec2(width, m.control_h), Sense::hover());
    let p = pc.ui.painter().clone();
    p.rect_filled(r, cr(m.radius_small), pal.bg);
    let te = egui::TextEdit::singleline(text).id(pc.salt.with(id)).frame(egui::Frame::NONE).margin(0.0).font(font(pc.cx.look, 400, m.fs)).text_color(pal.text).hint_text(egui::RichText::new(hint).color(pal.faint)).desired_width(width - 20.0).align(egui::Align2::LEFT_CENTER);
    let resp = pc.ui.put(Rect::from_min_max(r.min + vec2(10.0, 3.0), r.max - vec2(8.0, 3.0)).translate(vec2(0.0, -crate::app::shell::widgets::text_lift(m.fs))), te);
    p.rect_stroke(r, cr(m.radius_small), Stroke::new(if resp.has_focus() { 2.0 } else { 1.0 }, if resp.has_focus() { pal.focus } else { pal.line }), StrokeKind::Inside);
    resp
}

/// A field and a button beside it. Returns true when the button was pressed (or Enter in the field).
fn field_and_button(pc: &mut PageCx, id: &str, text: &mut String, hint: &str, label: &str, enabled: bool) -> bool {
    let m = pc.cx.look.metrics();
    let w = pc.ui.available_width();
    let bw = layout(pc.ui.painter(), label, font(pc.cx.look, 600, m.fs), Color32::WHITE).size().x + 30.0;
    let top = pc.ui.cursor().min;
    let resp = field(pc, id, text, hint, (w - bw - 10.0).max(80.0));
    let br = Rect::from_min_size(pos2(top.x + (w - bw - 10.0).max(80.0) + 10.0, top.y), vec2(bw, m.control_h));
    let pressed = button(pc.ui, pc.cx, pc.salt.with((id, "go")), br, &Btn::new(label), enabled);
    let entered = resp.lost_focus() && pc.ui.input(|i| i.key_pressed(egui::Key::Enter)) && enabled;
    pressed || entered
}

/// The page. `st` is the page's own state, `reg` names the commands.
pub fn show(pc: &mut PageCx, st: &mut State, link: &mut Link, reg: &Registry, mac: bool) {
    let m = pc.cx.look.metrics();
    pc.title("Menus");
    pc.intro(&format!("These are the menus for {}. Each workspace keeps its own. Move things about, take out what you never use, add any command, and make menus of your own. Everything can be put back.", link.workspace));
    let key = st.here.key();
    let items: Vec<String> = link.shape.lists.get(&key).cloned().unwrap_or_default();
    let built_in: Vec<String> = link.shape.defaults.get(&key).cloned().unwrap_or_default();
    let marks = me::changed_keys(&link.edits);
    let anything = !marks.is_empty() || !link.edits.custom.is_empty();

    let menu_names: std::collections::HashMap<String, String> = link.edits.custom.0.iter().map(|(k, c)| (k.clone(), c.title.clone())).chain(link.shape.menus.iter().map(|x| (x.label.clone(), x.title().to_string()))).collect();
    let sub_names: std::collections::HashMap<String, String> = link.edits.custom.0.iter().map(|(k, c)| (k.clone(), c.title.clone())).chain(link.shape.subs.iter().map(|(k, s)| (k.clone(), s.label.clone()))).collect();
    let label_of_menu = move |id: &str| -> String { menu_names.get(id).cloned().unwrap_or_else(|| id.to_string()) };
    let label_of_sub = move |k: &str| -> String { sub_names.get(k).cloned().unwrap_or_else(|| k.to_string()) };

    // Where you are, and the way back.
    pc.ui.add_space(4.0);
    let mut go: Option<Here> = None;
    let put_this_back;
    {
        let w = pc.ui.available_width();
        let (r, _) = pc.ui.allocate_exact_size(vec2(w, m.control_h), Sense::hover());
        let mut x = r.left();
        let crumb = |pc: &mut PageCx, id: &str, text: &str, enabled: bool, x: &mut f32| -> bool {
            let bw = layout(pc.ui.painter(), text, font(pc.cx.look, 600, m.fs_small), Color32::WHITE).size().x + 22.0;
            let br = Rect::from_min_size(pos2(*x, r.top() + 2.0), vec2(bw, m.control_h - 4.0));
            let hit = button(pc.ui, pc.cx, pc.salt.with(("crumb", id)), br, &Btn { quiet: true, small: true, ..Btn::new(text) }, enabled);
            *x = br.right() + 4.0;
            hit
        };
        if crumb(pc, "bar", "Menu bar", st.here.menu.is_some(), &mut x) {
            go = Some(Here::default());
        }
        if let Some(menu) = st.here.menu.clone() {
            pc.cx.icons.paint_at(pc.ui, "chevron-right", pos2(x + 6.0, r.center().y), 12.0, pc.cx.pal.muted);
            x += 16.0;
            if crumb(pc, "menu", &label_of_menu(&menu), st.here.sub.is_some(), &mut x) {
                go = Some(Here { menu: Some(menu), sub: None });
            }
        }
        if let Some(sub) = &st.here.sub {
            pc.cx.icons.paint_at(pc.ui, "chevron-right", pos2(x + 6.0, r.center().y), 12.0, pc.cx.pal.muted);
            x += 16.0;
            let g = layout(pc.ui.painter(), &label_of_sub(sub), font(pc.cx.look, 700, m.fs_small), pc.cx.pal.text);
            pc.ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        }
        let label = if st.here.menu.is_none() { "Reset to defaults" } else { "Reset to defaults" };
        let bw = layout(pc.ui.painter(), label, font(pc.cx.look, 600, m.fs_small), Color32::WHITE).size().x + 22.0;
        let br = Rect::from_min_size(pos2(r.right() - bw, r.top() + 2.0), vec2(bw, m.control_h - 4.0));
        let can = marks.contains(&key) || (st.here.menu.is_none() && !link.edits.custom.is_empty());
        put_this_back = button(pc.ui, pc.cx, pc.salt.with("put-this-back"), br, &Btn::new(label).small(), can);
    }
    pc.ui.add_space(6.0);

    if st.here.menu.is_none() {
        bar_list(pc, st, link, &items, &built_in, &label_of_menu, &marks, &mut go);
    } else {
        entry_list(pc, st, link, &key, &items, &built_in, reg, mac, &label_of_menu, &label_of_sub, &mut go);
    }

    // The foot.
    pc.ui.add_space(14.0);
    {
        let w = pc.ui.available_width();
        let (r, _) = pc.ui.allocate_exact_size(vec2(w, m.control_h), Sense::hover());
        let label = "Reset all menus to defaults";
        let bw = layout(pc.ui.painter(), label, font(pc.cx.look, 600, m.fs), Color32::WHITE).size().x + 30.0;
        let br = Rect::from_min_size(r.min, vec2(bw, m.control_h));
        pc.mark("Reset menus to defaults", br);
        if button(pc.ui, pc.cx, pc.salt.with("put-all-back"), br, &Btn::new(label), anything) {
            link.save_with_undo(MenuEdits::default(), "The menus are back the way they came.");
            go = Some(Here::default());
        }
        let note = if anything { "Changed menus have a \"Changed\" tag." } else { "The menus are as they came." };
        let g = layout(pc.ui.painter(), note, font(pc.cx.look, 400, m.fs_small), pc.cx.pal.muted);
        pc.ui.painter().galley(pos2(br.right() + 12.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    }
    if put_this_back {
        let what = match (&st.here.sub, &st.here.menu) {
            (Some(s), _) => label_of_sub(s),
            (None, Some(mn)) => label_of_menu(mn),
            _ => "The menu bar".to_string(),
        };
        let mut next = me::put_back(&link.edits, &key);
        // The bar back also takes the menus of your own away with it, as the Electron page does for them.
        if st.here.menu.is_none() && key == "bar" {
            let ids: Vec<String> = link.edits.custom.keys().cloned().collect();
            for id in ids {
                next = me::remove_custom(&next, &id);
            }
        }
        link.save_with_undo(next, &format!("{what} is back the way it came."));
    }
    if let Some(h) = go {
        st.here = h;
    }
}

#[allow(clippy::too_many_arguments)]
fn bar_list(pc: &mut PageCx, st: &mut State, link: &mut Link, items: &[String], built_in: &[String], label_of_menu: &dyn Fn(&str) -> String, marks: &std::collections::BTreeSet<String>, go: &mut Option<Here>) {
    pc.intro("These are the menus along the top, in order.");
    let n = items.len();
    for (i, id) in items.iter().enumerate() {
        let custom = link.edits.custom.get(id).is_some();
        let tag = if custom { Some("Yours") } else if marks.contains(id) { Some("Changed") } else { None };
        let remove_label = if custom { "Delete" } else { "Take off" };
        match row(pc, &format!("bar-{id}"), &label_of_menu(id), tag, false, &[("Open", true), ("Up", i > 0), ("Down", i + 1 < n), (remove_label, n > 1)]) {
            Some(0) => *go = Some(Here { menu: Some(id.clone()), sub: None }),
            Some(1) => link.save(me::set_list(&link.edits, "bar", &me::move_entry(items, i as i64, i as i64 - 1), built_in)),
            Some(2) => link.save(me::set_list(&link.edits, "bar", &me::move_entry(items, i as i64, i as i64 + 1), built_in)),
            Some(3) => {
                if custom {
                    link.save_with_undo(me::remove_custom(&link.edits, id), &format!("{} is gone.", label_of_menu(id)));
                } else {
                    link.save_with_undo(me::set_list(&link.edits, "bar", &me::remove_entry(items, i as i64), built_in), &format!("{} is off the bar.", label_of_menu(id)));
                }
            }
            _ => {}
        }
        pc.ui.add_space(3.0);
    }
    let away = me::taken_out(items, built_in);
    if !away.is_empty() {
        pc.group("Taken off the bar");
        for id in &away {
            if let Some(0) = row(pc, &format!("away-{id}"), &label_of_menu(id), None, true, &[("Put back", true)]) {
                link.save(me::set_list(&link.edits, "bar", &me::put_entry_back(items, built_in, id), built_in));
            }
            pc.ui.add_space(3.0);
        }
    }
    pc.group("Make a menu of your own");
    if field_and_button(pc, "new-menu", &mut st.new_name, "Its name", "Add the menu", true) {
        let (next, id) = me::add_custom_menu(&link.edits, &st.new_name, items, built_in);
        link.save(next);
        st.new_name.clear();
        *go = Some(Here { menu: Some(id), sub: None });
    }
}

#[allow(clippy::too_many_arguments)]
fn entry_list(pc: &mut PageCx, st: &mut State, link: &mut Link, key: &str, items: &[String], built_in: &[String], reg: &Registry, mac: bool, label_of_menu: &dyn Fn(&str) -> String, label_of_sub: &dyn Fn(&str) -> String, go: &mut Option<Here>) {
    let title = match (&st.here.sub, &st.here.menu) {
        (Some(s), _) => label_of_sub(s),
        (None, Some(mn)) => label_of_menu(mn),
        _ => String::new(),
    };
    // The words on screen for this menu: what you typed replaces the built-in name; empty puts it back.
    let built_in_title = built_in_title(link, key);
    if st.rename_for != key {
        st.rename = title.clone();
        st.rename_for = key.to_string();
    }
    pc.group("Its name");
    let changed_name = st.rename.trim() != title;
    let apply = field_and_button(pc, "rename", &mut st.rename, "Its name", "Rename", changed_name);
    if apply {
        link.save(me::rename_key(&link.edits, key, &st.rename, &built_in_title));
        st.rename_for.clear();
    }
    pc.group("What is in it");
    let n = items.len();
    if n == 0 {
        pc.intro("Nothing yet. Add a command, a divider or a submenu below.");
    }
    let can_nest = st.here.sub.is_none();
    for (i, e) in items.iter().enumerate() {
        let (label, muted, open) = match me::entry_kind(e) {
            EntryKind::Divider => ("Divider".to_string(), true, None),
            EntryKind::Heading => (format!("Heading: {}", e.strip_prefix("heading:").unwrap_or("")), true, None),
            EntryKind::Group => (me::group_words(e), false, None),
            EntryKind::Submenu => {
                let k = e.strip_prefix("sub:").unwrap_or("").to_string();
                (format!("{}  (submenu)", label_of_sub(&k)), false, (can_nest).then_some(k))
            }
            EntryKind::Command => match reg.get_command(e) {
                Some(c) => {
                    let keyed = keys::effective_keys(&c, &Default::default()).first().map(|k| format!("   {}", keys::combo_parts(k, mac).join("+"))).unwrap_or_default();
                    (format!("{}{}", c.label, keyed), false, None)
                }
                None => (format!("{e}  (not a command any more)"), true, None),
            },
        };
        let mut buttons: Vec<(&str, bool)> = Vec::new();
        if open.is_some() {
            buttons.push(("Open", true));
        }
        buttons.extend([("Up", i > 0), ("Down", i + 1 < n), ("Take out", true)]);
        let base = usize::from(open.is_some());
        match row(pc, &format!("e-{key}-{i}"), &label, None, muted, &buttons) {
            Some(0) if open.is_some() => *go = Some(Here { menu: st.here.menu.clone(), sub: open.clone() }),
            Some(b) if b == base => link.save(me::set_list(&link.edits, key, &me::move_entry(items, i as i64, i as i64 - 1), built_in)),
            Some(b) if b == base + 1 => link.save(me::set_list(&link.edits, key, &me::move_entry(items, i as i64, i as i64 + 1), built_in)),
            Some(b) if b == base + 2 => link.save(me::set_list(&link.edits, key, &me::remove_entry(items, i as i64), built_in)),
            _ => {}
        }
        pc.ui.add_space(3.0);
    }
    // What was taken out, to put back.
    let away = me::taken_out(items, built_in);
    if !away.is_empty() {
        pc.group("Taken out");
        for e in &away {
            let label = match me::entry_kind(e) {
                EntryKind::Heading => format!("Heading: {}", e.strip_prefix("heading:").unwrap_or("")),
                EntryKind::Group => me::group_words(e),
                EntryKind::Submenu => format!("{}  (submenu)", label_of_sub(e.strip_prefix("sub:").unwrap_or(""))),
                _ => reg.get_command(e).map(|c| c.label.clone()).unwrap_or_else(|| e.clone()),
            };
            if let Some(0) = row(pc, &format!("back-{key}-{e}"), &label, None, true, &[("Put back", true)]) {
                link.save(me::set_list(&link.edits, key, &me::put_entry_back(items, built_in, e), built_in));
            }
            pc.ui.add_space(3.0);
        }
    }
    // Adding.
    pc.group("Add to it");
    {
        let m = pc.cx.look.metrics();
        let w = pc.ui.available_width();
        let (r, _) = pc.ui.allocate_exact_size(vec2(w, m.control_h), Sense::hover());
        let bw = layout(pc.ui.painter(), "Add a divider", font(pc.cx.look, 600, m.fs), Color32::WHITE).size().x + 30.0;
        let br = Rect::from_min_size(r.min, vec2(bw, m.control_h));
        if button(pc.ui, pc.cx, pc.salt.with("add-divider"), br, &Btn::new("Add a divider"), true) {
            link.save(me::set_list(&link.edits, key, &me::insert_entry(items, n as i64, "-"), built_in));
        }
    }
    pc.ui.add_space(6.0);
    let has_heading = !st.heading.trim().is_empty();
    if field_and_button(pc, "add-heading", &mut st.heading, "Words for a heading", "Add a heading", has_heading) {
        let entry = format!("heading:{}", st.heading.trim());
        link.save(me::set_list(&link.edits, key, &me::insert_entry(items, n as i64, &entry), built_in));
        st.heading.clear();
    }
    pc.ui.add_space(6.0);
    if can_nest {
        if field_and_button(pc, "add-sub", &mut st.new_name, "Name for a submenu of your own", "Add a submenu", true) {
            let (next, _id) = me::add_custom_sub(&link.edits, &st.new_name, key, items, built_in);
            link.save(next);
            st.new_name.clear();
        }
        pc.ui.add_space(6.0);
    }
    // A command: type some of its name, pick it.
    let w = pc.ui.available_width();
    field(pc, "find", &mut st.find, "Find a command to add: type some of its name", w);
    let q = st.find.trim().to_lowercase();
    if !q.is_empty() {
        let mut shown = 0;
        let mut all = reg.all_commands();
        all.sort_by(|a, b| a.label.cmp(&b.label));
        for c in all.iter().filter(|c| c.hidden != Some(true) && !items.contains(&c.id) && (c.label.to_lowercase().contains(&q) || c.id.to_lowercase().contains(&q))) {
            if shown >= 8 {
                break;
            }
            pc.ui.add_space(3.0);
            if let Some(0) = row(pc, &format!("find-{}", c.id), &format!("{}   ({})", c.label, c.category), None, false, &[("Add", true)]) {
                link.save(me::set_list(&link.edits, key, &me::insert_entry(items, n as i64, &c.id), built_in));
            }
            shown += 1;
        }
        if shown == 0 {
            pc.ui.add_space(4.0);
            pc.intro("No command has those words, or it is in this menu already.");
        }
    }
}

/// What a menu or submenu is called as it came, for putting the name back (nothing for one of your own).
fn built_in_title(link: &Link, key: &str) -> String {
    let base = key.strip_prefix("sub:").unwrap_or(key);
    if me::is_custom_id(base) {
        return String::new();
    }
    link.built_in_titles.get(key).cloned().unwrap_or_default()
}
