//! Changing the menus: what a person's changes look like when saved, how they are laid over the menus Frameling comes with, and the
//! small list operations the editor uses (`src/ui/menuEdits.ts`, and `workspaceMenus.ts` for what is kept per workspace).
//!
//! The idea is the same for the menu bar and for every menu and submenu: a list of entries. An entry is a command id, `-` (a divider),
//! `heading:words`, `sub:<key>` (a submenu) or `group:tools`, `group:panels`, `group:workspaces`. A changed list is saved whole, beside
//! `seen`: every entry the built-in list had at that moment, which is what lets a later Frameling tell "you took this out" (in `seen`,
//! not in your list) from "this is new" (not in `seen`).
//!
//! Held to `goldens/shell/menu-edits.json.gz` (`test/native/menu-edits.gen.test.ts`): damaged saves, whole scripts of the editor's
//! operations on the real menus with the shape of the menus after each step, and the list helpers over seeded cases.

use std::collections::HashMap;

use serde_json::{json, Map, Value};

use super::menus::{MenuDef, SubmenuDef};

const MAX_ENTRIES: usize = 400;
const MAX_ENTRY_LEN: usize = 120;
const MAX_TITLE: usize = 60;
const MAX_CUSTOM: usize = 40;
const MAX_KEYS: usize = 200;

/// When a new Frameling adds something to a menu you changed: put it in at the end of its group, or leave it out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewEntries {
    Add,
    Leave,
}

/// A list the person changed: their entries in their order, and what the built-in list held when they changed it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ListEdit {
    pub items: Vec<String>,
    pub seen: Vec<String>,
}

impl ListEdit {
    fn to_json(&self) -> Value {
        json!({"items": self.items, "seen": self.seen})
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomKind {
    Menu,
    Sub,
}

/// A menu (on the bar) or a submenu the person made.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomMenu {
    pub title: String,
    pub kind: CustomKind,
}

/// A small map that keeps the order things were added in (as the saved object does).
#[derive(Clone, Debug, PartialEq)]
pub struct Ordered<T>(pub Vec<(String, T)>);

impl<T> Default for Ordered<T> {
    fn default() -> Self {
        Ordered(Vec::new())
    }
}

impl<T> Ordered<T> {
    pub fn get(&self, k: &str) -> Option<&T> {
        self.0.iter().find(|(key, _)| key == k).map(|(_, v)| v)
    }
    /// Sets a key: in place when it is there, at the end when it is new.
    pub fn set(&mut self, k: &str, v: T) {
        match self.0.iter_mut().find(|(key, _)| key == k) {
            Some(slot) => slot.1 = v,
            None => self.0.push((k.to_string(), v)),
        }
    }
    pub fn remove(&mut self, k: &str) {
        self.0.retain(|(key, _)| key != k);
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.0.iter().map(|(k, _)| k)
    }
}

/// Everything saved about the menus. Keys: a menu's id (`Draw`, `my-1`), or `sub:<key>` for a submenu (`sub:tools`, `sub:my-2`).
/// Nothing saved means the menus as they came.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct MenuEdits {
    /// The menu bar: menu ids in order. A built-in menu left out of it is hidden, never lost.
    pub bar: Option<ListEdit>,
    pub lists: Ordered<ListEdit>,
    /// New words on screen for a menu or submenu.
    pub titles: Ordered<String>,
    pub custom: Ordered<CustomMenu>,
}

impl MenuEdits {
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("v".into(), json!(1));
        if !self.custom.is_empty() {
            m.insert("custom".into(), Value::Object(self.custom.0.iter().map(|(k, c)| (k.clone(), json!({"title": c.title, "kind": if c.kind == CustomKind::Menu { "menu" } else { "sub" }}))).collect()));
        }
        if let Some(b) = &self.bar {
            m.insert("bar".into(), b.to_json());
        }
        if !self.lists.is_empty() {
            m.insert("lists".into(), Value::Object(self.lists.0.iter().map(|(k, l)| (k.clone(), l.to_json())).collect()));
        }
        if !self.titles.is_empty() {
            m.insert("titles".into(), Value::Object(self.titles.0.iter().map(|(k, t)| (k.clone(), json!(t))).collect()));
        }
        Value::Object(m)
    }

    pub fn is_unchanged(&self) -> bool {
        self.bar.is_none() && self.lists.is_empty() && self.titles.is_empty() && self.custom.is_empty()
    }
}

pub fn is_custom_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("my-") else { return false };
    (1..=12).contains(&rest.chars().count()) && rest.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

pub fn is_sub_key(key: &str) -> bool {
    key.starts_with("sub:")
}

/// The key a list is saved under, for a menu id or a submenu key.
pub fn sub_key(key: &str) -> String {
    format!("sub:{key}")
}

fn is_keyed(e: &str) -> bool {
    e != "-"
}

// ---------------------------------------------------------------- reading what was saved

fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

fn clean(v: &Value, max: usize) -> Option<String> {
    let s = v.as_str()?;
    (!s.is_empty() && utf16_len(s) <= max && !s.chars().any(|c| (c as u32) < 0x20)).then(|| s.to_string())
}

fn sanitize_list(raw: &Value) -> Option<ListEdit> {
    let obj = raw.as_object()?;
    let items = obj.get("items")?.as_array()?;
    let items: Vec<String> = items.iter().filter_map(|e| clean(e, MAX_ENTRY_LEN)).take(MAX_ENTRIES).collect();
    let seen: Vec<String> = match obj.get("seen") {
        Some(Value::Array(a)) => a.iter().filter_map(|e| clean(e, MAX_ENTRY_LEN)).take(MAX_ENTRIES * 2).collect(),
        _ => Vec::new(),
    };
    Some(ListEdit { items, seen })
}

/// Turns whatever was saved (an older version, hand-edited, damaged) into good edits. Anything it can't make sense of is left out.
pub fn sanitize_menu_edits(raw: &Value) -> MenuEdits {
    let Some(raw) = raw.as_object() else { return MenuEdits::default() };
    let mut out = MenuEdits::default();
    if let Some(Value::Object(c)) = raw.get("custom") {
        for (id, c) in c.iter().take(MAX_CUSTOM) {
            if !is_custom_id(id) {
                continue;
            }
            let Some(c) = c.as_object() else { continue };
            let Some(title) = c.get("title").and_then(|t| clean(t, MAX_TITLE)) else { continue };
            let kind = match c.get("kind").and_then(Value::as_str) {
                Some("menu") => CustomKind::Menu,
                Some("sub") => CustomKind::Sub,
                _ => continue,
            };
            let t = title.trim();
            out.custom.set(id, CustomMenu { title: if t.is_empty() { "My menu".into() } else { t.to_string() }, kind });
        }
    }
    // An entry naming a submenu or menu of your own that is gone would be a dead end.
    let custom = out.custom.clone();
    let ok = |e: &str| !(e.starts_with("sub:my-") && custom.get(&e[4..]).is_none());
    if let Some(b) = raw.get("bar").and_then(sanitize_list) {
        out.bar = Some(ListEdit { items: b.items.into_iter().filter(|e| !is_custom_id(e) || custom.get(e).is_some_and(|c| c.kind == CustomKind::Menu)).collect(), seen: b.seen });
    }
    if let Some(Value::Object(l)) = raw.get("lists") {
        for (key, v) in l.iter().take(MAX_KEYS) {
            let base = if is_sub_key(key) { &key[4..] } else { key.as_str() };
            if clean(&Value::String(key.clone()), MAX_ENTRY_LEN).is_none() || (is_custom_id(base) && custom.get(base).is_none()) {
                continue;
            }
            if let Some(l) = sanitize_list(v) {
                out.lists.set(key, ListEdit { items: l.items.into_iter().filter(|e| ok(e)).collect(), seen: l.seen });
            }
        }
    }
    if let Some(Value::Object(t)) = raw.get("titles") {
        for (key, v) in t.iter().take(MAX_KEYS) {
            let title = clean(v, MAX_TITLE).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            if let Some(title) = title {
                if clean(&Value::String(key.clone()), MAX_ENTRY_LEN).is_some() {
                    out.titles.set(key, title);
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- laying the changes over the built-in menus

/// Where an entry goes in `items` to sit where the built-in list has it: after the nearest entry before it there that `items` still has,
/// else at the end.
fn place_at(items: &[String], defaults: &[String], entry: &str) -> usize {
    let keyed: Vec<&String> = defaults.iter().filter(|e| is_keyed(e)).collect();
    let at = keyed.iter().position(|e| e.as_str() == entry);
    if let Some(i) = at {
        for j in (0..i).rev() {
            if let Some(p) = items.iter().rposition(|x| x == keyed[j]) {
                return p + 1;
            }
        }
    }
    match at {
        Some(0) => 0,
        _ => items.len(),
    }
}

/// Your list, with what is new in the built-in list put in: an entry the built-in list has that you have not seen goes in after the entry
/// it follows there (or at the end), unless `mode` is `Leave`. Entries you took out stay out, and entries that name something that is not
/// there any more are kept. The second list is the built-in entries that ended up not in the list, so they don't turn up again at the bottom.
pub fn merge_list(defaults: &[String], edit: &ListEdit, mode: NewEntries) -> (Vec<String>, Vec<String>) {
    let mut items = edit.items.clone();
    if mode == NewEntries::Add {
        let seen: std::collections::HashSet<&String> = edit.seen.iter().collect();
        let mut have: std::collections::HashSet<String> = items.iter().cloned().collect();
        for entry in defaults.iter().filter(|e| is_keyed(e)) {
            if seen.contains(entry) || have.contains(entry) {
                continue;
            }
            let at = place_at(&items, defaults, entry);
            items.insert(at, entry.clone());
            have.insert(entry.clone());
        }
    }
    let now: std::collections::HashSet<&String> = items.iter().collect();
    let left_out = defaults.iter().filter(|e| is_keyed(e) && !now.contains(e)).cloned().collect();
    (items, left_out)
}

/// Puts an entry you took out back where the built-in list has it.
pub fn put_entry_back(items: &[String], defaults: &[String], entry: &str) -> Vec<String> {
    if items.iter().any(|e| e == entry) {
        return items.to_vec();
    }
    insert_entry(items, place_at(items, defaults, entry) as i64, entry)
}

/// Built-in entries that are not in your list: what you took out, which can each be put back.
pub fn taken_out(items: &[String], defaults: &[String]) -> Vec<String> {
    defaults.iter().filter(|e| is_keyed(e) && !items.contains(e)).cloned().collect()
}

/// The menus as they are now: the ones Frameling comes with, with the person's changes laid over them.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub menus: Vec<MenuDef>,
    pub subs: HashMap<String, SubmenuDef>,
    /// Entries taken out of every place, so their commands do not come back at the bottom of a menu.
    pub hidden: Vec<String>,
    /// What each list was before any change, by key (the bar is `bar`), with what features added.
    pub defaults: HashMap<String, Vec<String>>,
    /// What each list is now, by key, as the editor shows it (features' additions included, hidden menus not in `bar`).
    pub lists: HashMap<String, Vec<String>>,
}

pub fn shape_menus(built_menus: &[MenuDef], built_subs: &HashMap<String, SubmenuDef>, edits: &MenuEdits, mode: NewEntries, contributed: &dyn Fn(&str) -> Vec<String>) -> Shape {
    let mut defaults: HashMap<String, Vec<String>> = HashMap::new();
    let mut hidden: Vec<String> = Vec::new();
    let mut lists: HashMap<String, Vec<String>> = HashMap::new();
    let mut subs: HashMap<String, SubmenuDef> = HashMap::new();
    let title_of = |key: &str, fallback: &str| edits.titles.get(key).cloned().unwrap_or_else(|| fallback.to_string());

    let mut sub_names: Vec<&String> = built_subs.keys().collect();
    sub_names.sort();
    for k in sub_names {
        let def = &built_subs[k];
        let key = sub_key(k);
        let all: Vec<String> = def.items.iter().cloned().chain(contributed(&key)).collect();
        defaults.insert(key.clone(), all.clone());
        match edits.lists.get(&key) {
            None => {
                lists.insert(key.clone(), all);
                subs.insert(k.clone(), SubmenuDef { label: title_of(&key, &def.label), ..def.clone() });
            }
            Some(edit) => {
                let (items, left) = merge_list(&all, edit, mode);
                lists.insert(key.clone(), items.clone());
                hidden.extend(left);
                subs.insert(k.clone(), SubmenuDef { label: title_of(&key, &def.label), items, fixed: true, ..def.clone() });
            }
        }
    }
    for (id, c) in &edits.custom.0 {
        if c.kind != CustomKind::Sub {
            continue;
        }
        let key = sub_key(id);
        defaults.insert(key.clone(), Vec::new());
        let items = edits.lists.get(&key).map(|l| l.items.clone()).unwrap_or_default();
        lists.insert(key.clone(), items.clone());
        subs.insert(id.clone(), SubmenuDef { label: title_of(&key, &c.title), items, fixed: true, ..Default::default() });
    }

    let mut built: Vec<(String, MenuDef)> = Vec::new();
    for m in built_menus {
        let all: Vec<String> = m.items.iter().cloned().chain(contributed(&m.label)).collect();
        defaults.insert(m.label.clone(), all.clone());
        let label = title_of(&m.label, m.title.as_deref().unwrap_or(&m.label));
        let title = (label != m.label).then_some(label);
        let with_title = |mut d: MenuDef| {
            if let Some(t) = &title {
                d.title = Some(t.clone());
            }
            d
        };
        match edits.lists.get(&m.label) {
            None => {
                lists.insert(m.label.clone(), all);
                built.push((m.label.clone(), with_title(m.clone())));
            }
            Some(edit) => {
                let (items, left) = merge_list(&all, edit, mode);
                lists.insert(m.label.clone(), items.clone());
                hidden.extend(left);
                built.push((m.label.clone(), with_title(MenuDef { items, fixed: true, ..m.clone() })));
            }
        }
    }
    let mut custom_menus: Vec<(String, MenuDef)> = Vec::new();
    for (id, c) in &edits.custom.0 {
        if c.kind != CustomKind::Menu {
            continue;
        }
        defaults.insert(id.clone(), Vec::new());
        let items = edits.lists.get(id).map(|l| l.items.clone()).unwrap_or_default();
        lists.insert(id.clone(), items.clone());
        custom_menus.push((id.clone(), MenuDef { label: id.clone(), title: Some(title_of(id, &c.title)), categories: Vec::new(), items, fixed: true, leave_out: Vec::new() }));
    }

    let bar_defaults: Vec<String> = built_menus.iter().map(|m| m.label.clone()).collect();
    defaults.insert("bar".into(), bar_defaults.clone());
    let find = |id: &str| built.iter().chain(custom_menus.iter()).find(|(k, _)| k == id).map(|(_, m)| m);
    let mut order = bar_defaults.clone();
    if let Some(bar) = &edits.bar {
        let (items, left) = merge_list(&bar_defaults, bar, mode);
        order = items.into_iter().filter(|id| find(id).is_some()).collect();
        for id in left {
            if let Some((_, m)) = built.iter().find(|(k, _)| *k == id) {
                hidden.extend(m.items.iter().cloned());
            }
        }
    }
    for (id, _) in &custom_menus {
        if !order.contains(id) {
            order.push(id.clone());
        }
    }
    let menus: Vec<MenuDef> = order.iter().filter_map(|id| find(id).cloned()).collect();
    lists.insert("bar".into(), menus.iter().map(|m| m.label.clone()).collect());
    let mut seen = std::collections::HashSet::new();
    hidden.retain(|h| seen.insert(h.clone()));
    Shape { menus, subs, hidden, defaults, lists }
}

// ---------------------------------------------------------------- the editor's changes

fn tidy(e: MenuEdits) -> MenuEdits {
    e
}

/// The edits with this list set: dropped when it is the built-in list again, so putting everything back leaves nothing saved.
pub fn set_list(edits: &MenuEdits, key: &str, items: &[String], built_in: &[String]) -> MenuEdits {
    let mut next = edits.clone();
    let base = if is_sub_key(key) { &key[4..] } else { key };
    let is_custom = is_custom_id(base);
    let seen: Vec<String> = built_in.iter().filter(|e| is_keyed(e)).cloned().collect();
    if key != "bar" {
        if !is_custom && items == built_in {
            next.lists.remove(key);
        } else {
            next.lists.set(key, ListEdit { items: items.iter().take(MAX_ENTRIES).cloned().collect(), seen });
        }
    } else if items == built_in {
        next.bar = None;
    } else {
        next.bar = Some(ListEdit { items: items.iter().take(MAX_ENTRIES).cloned().collect(), seen });
    }
    tidy(next)
}

/// New words for a menu or submenu. Empty words, or the built-in ones, put the built-in name back.
pub fn rename_key(edits: &MenuEdits, key: &str, title: &str, built_in: &str) -> MenuEdits {
    let t: String = title.trim().chars().take(MAX_TITLE).collect();
    let base = if is_sub_key(key) { &key[4..] } else { key };
    let mut next = edits.clone();
    if let Some(c) = edits.custom.get(base) {
        if t.is_empty() {
            return edits.clone();
        }
        next.custom.set(base, CustomMenu { title: t, kind: c.kind });
        return tidy(next);
    }
    if t.is_empty() || t == built_in {
        next.titles.remove(key);
    } else {
        next.titles.set(key, t);
    }
    tidy(next)
}

/// The next unused id for something of your own.
pub fn new_custom_id(edits: &MenuEdits) -> String {
    (1..).map(|n| format!("my-{n}")).find(|id| edits.custom.get(id).is_none()).unwrap()
}

fn clip_title(title: &str, fallback: &str) -> String {
    let t: String = title.trim().chars().take(MAX_TITLE).collect();
    if t.is_empty() { fallback.to_string() } else { t }
}

/// A menu of your own, at the end of the bar. `bar` is the bar as it is now.
pub fn add_custom_menu(edits: &MenuEdits, title: &str, bar: &[String], built_in_bar: &[String]) -> (MenuEdits, String) {
    let id = new_custom_id(edits);
    let mut with = edits.clone();
    with.custom.set(&id, CustomMenu { title: clip_title(title, "My menu"), kind: CustomKind::Menu });
    let mut items = bar.to_vec();
    items.push(id.clone());
    (set_list(&with, "bar", &items, built_in_bar), id)
}

/// A submenu of your own, at the end of the list `key` (a menu or a submenu's key as the editor has it open). `items` is that list now.
pub fn add_custom_sub(edits: &MenuEdits, title: &str, key: &str, items: &[String], built_in: &[String]) -> (MenuEdits, String) {
    let id = new_custom_id(edits);
    let mut with = edits.clone();
    with.custom.set(&id, CustomMenu { title: clip_title(title, "My submenu"), kind: CustomKind::Sub });
    let mut list = items.to_vec();
    list.push(format!("sub:{id}"));
    (set_list(&with, key, &list, built_in), id)
}

/// Takes a menu or submenu of your own away, and every place that listed it.
pub fn remove_custom(edits: &MenuEdits, id: &str) -> MenuEdits {
    let Some(c) = edits.custom.get(id) else { return edits.clone() };
    let entry = if c.kind == CustomKind::Sub { format!("sub:{id}") } else { id.to_string() };
    let mut out = edits.clone();
    out.custom.remove(id);
    let sub = format!("sub:{id}");
    out.lists = Ordered(edits.lists.0.iter().filter(|(k, _)| k != id && *k != sub).map(|(k, l)| (k.clone(), ListEdit { items: l.items.iter().filter(|e| **e != entry).cloned().collect(), seen: l.seen.clone() })).collect());
    out.titles.remove(id);
    out.titles.remove(&sub);
    if let Some(b) = &edits.bar {
        out.bar = Some(ListEdit { items: b.items.iter().filter(|e| **e != entry).cloned().collect(), seen: b.seen.clone() });
    }
    tidy(out)
}

/// One menu or submenu back to how it came: its list and its name. (The bar is `bar`.)
pub fn put_back(edits: &MenuEdits, key: &str) -> MenuEdits {
    let mut out = edits.clone();
    out.lists.remove(key);
    out.titles.remove(key);
    if key == "bar" {
        out.bar = None;
    }
    tidy(out)
}

/// Which keys have been changed, for marking them in the editor.
pub fn changed_keys(e: &MenuEdits) -> std::collections::BTreeSet<String> {
    let mut s: std::collections::BTreeSet<String> = e.lists.keys().chain(e.titles.keys()).cloned().collect();
    if e.bar.is_some() {
        s.insert("bar".into());
    }
    s
}

// List operations. `to` is the position the entry ends up at.

pub fn move_entry(items: &[String], from: i64, to: i64) -> Vec<String> {
    if from < 0 || from >= items.len() as i64 {
        return items.to_vec();
    }
    let at = to.clamp(0, items.len() as i64 - 1);
    if at == from {
        return items.to_vec();
    }
    let mut out = items.to_vec();
    let e = out.remove(from as usize);
    out.insert(at as usize, e);
    out
}

pub fn remove_entry(items: &[String], at: i64) -> Vec<String> {
    if at < 0 || at >= items.len() as i64 {
        return items.to_vec();
    }
    items.iter().enumerate().filter(|(i, _)| *i as i64 != at).map(|(_, e)| e.clone()).collect()
}

pub fn insert_entry(items: &[String], at: i64, entry: &str) -> Vec<String> {
    let mut out = items.to_vec();
    out.insert(at.clamp(0, items.len() as i64) as usize, entry.to_string());
    out
}

/// Where a drop goes when an entry is dragged: `middles` are the rows' vertical middles, `y` the pointer. Gives the gap (0 to rows.len())
/// the pointer is in.
pub fn drop_gap(middles: &[f64], y: f64) -> usize {
    let mut gap = 0;
    while gap < middles.len() && y > middles[gap] {
        gap += 1;
    }
    gap
}

/// The index a dragged entry ends up at when it is dropped in `gap` (gaps count the dragged row itself).
pub fn lands_at(from: i64, gap: i64) -> i64 {
    if gap > from { gap - 1 } else { gap }
}

// What an entry is called in the editor.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Command,
    Divider,
    Heading,
    Submenu,
    Group,
}

pub fn entry_kind(entry: &str) -> EntryKind {
    if entry == "-" {
        EntryKind::Divider
    } else if entry.starts_with("heading:") {
        EntryKind::Heading
    } else if entry.starts_with("sub:") {
        EntryKind::Submenu
    } else if entry.starts_with("group:") {
        EntryKind::Group
    } else {
        EntryKind::Command
    }
}

pub fn group_words(entry: &str) -> String {
    match entry {
        "group:tools" => "Every tool".into(),
        "group:panels" => "Every panel".into(),
        "group:workspaces" => "Every workspace".into(),
        _ => entry.get(6..).unwrap_or("").to_string(),
    }
}

/// Commands a list names that are not there right now (a feature that is off, a plugin that is gone, a command from an older version).
pub fn missing_commands(items: &[String], has: &dyn Fn(&str) -> bool) -> Vec<String> {
    items.iter().filter(|e| entry_kind(e) == EntryKind::Command && !has(e)).cloned().collect()
}

// ---------------------------------------------------------------- what is kept per workspace

/// What a workspace file or saved workspace brings: the changes, or nothing at all.
pub fn clean_brought(raw: &Value) -> Option<MenuEdits> {
    let e = sanitize_menu_edits(raw);
    (!e.is_unchanged()).then_some(e)
}

/// The person's own changes in each workspace, made safe. An entry that is empty is kept: in a workspace that brings changes of its own
/// it means "the person put the menus back".
pub fn sanitize_menu_map(raw: &Value) -> Ordered<MenuEdits> {
    let mut out = Ordered::default();
    let Some(o) = raw.as_object() else { return out };
    for (id, v) in o.iter().take(64) {
        let ok_id = !id.is_empty() && id.chars().count() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') && id != "__proto__";
        if ok_id && v.is_object() {
            out.set(id, sanitize_menu_edits(v));
        }
    }
    out
}

/// What to keep as the person's own changes after they set `next`. None means nothing needs keeping (the same as what the workspace brings,
/// or no changes in a workspace that brings none).
pub fn own_after(next: &MenuEdits, brought: Option<&MenuEdits>) -> Option<MenuEdits> {
    let clean = sanitize_menu_edits(&next.to_json());
    if clean.is_unchanged() {
        return brought.map(|_| MenuEdits::default());
    }
    if brought.is_some_and(|b| clean.to_json().to_string() == b.to_json().to_string()) {
        return None;
    }
    Some(clean)
}

/// The map with one workspace's entry set or removed. None when nothing is left, so the saved state stays small.
pub fn with_menu_entry(map: Option<&Ordered<MenuEdits>>, id: &str, own: Option<MenuEdits>) -> Option<Ordered<MenuEdits>> {
    let mut out = map.cloned().unwrap_or_default();
    match own {
        Some(e) => out.set(id, e),
        None => out.remove(id),
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn golden() -> Value {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../goldens/shell/menu-edits.json.gz")).unwrap();
        let mut text = String::new();
        flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    fn strs(v: &Value) -> Vec<String> {
        v.as_array().map(|a| a.iter().map(|x| x.as_str().unwrap().to_string()).collect()).unwrap_or_default()
    }

    struct Base {
        menus: Vec<MenuDef>,
        subs: HashMap<String, SubmenuDef>,
        contributed: HashMap<String, Vec<String>>,
    }

    fn base(g: &Value) -> Base {
        let b = &g["base"];
        let menus = b["menus"].as_array().unwrap().iter().map(|m| MenuDef { label: m["label"].as_str().unwrap().into(), title: m["title"].as_str().map(str::to_string), items: strs(&m["items"]), categories: strs(&m["categories"]), fixed: false, leave_out: Vec::new() }).collect();
        let subs = b["subs"].as_object().unwrap().iter().map(|(k, s)| (k.clone(), SubmenuDef { label: s["label"].as_str().unwrap().into(), items: strs(&s["items"]), prefixes: strs(&s["prefixes"]), categories: strs(&s["categories"]), fixed: false, leave_out: Vec::new() })).collect();
        let contributed = b["contributed"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), strs(v))).collect();
        Base { menus, subs, contributed }
    }

    /// The shape as the golden writes it.
    fn shape_json(s: &Shape) -> Value {
        let sorted = |m: &HashMap<String, Vec<String>>| -> Value { Value::Object(m.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<Map<_, _>>()) };
        let mut hidden = s.hidden.clone();
        hidden.sort();
        json!({
            "menus": s.menus.iter().map(|m| json!({"label": m.label, "title": m.title, "items": m.items, "fixed": m.fixed})).collect::<Vec<_>>(),
            "subs": Value::Object(s.subs.iter().map(|(k, d)| (k.clone(), json!({"label": d.label, "items": d.items, "fixed": d.fixed}))).collect::<Map<_, _>>()),
            "hidden": hidden,
            "defaults": sorted(&s.defaults),
            "lists": sorted(&s.lists),
        })
    }

    fn want_shape(v: &Value) -> Value {
        let mut v = v.clone();
        let mut h = strs(&v["hidden"]);
        h.sort();
        v["hidden"] = json!(h);
        v
    }

    fn shape(b: &Base, e: &MenuEdits, mode: NewEntries) -> Shape {
        shape_menus(&b.menus, &b.subs, e, mode, &|k| b.contributed.get(k).cloned().unwrap_or_default())
    }

    /// Keys in a golden's edits are compared as objects: the same entries and the same lists, whatever order a map is written in.
    fn same(got: &Value, want: &Value, what: &str) {
        assert_eq!(got, want, "{what}");
    }

    #[test]
    fn damaged_saves_are_repaired_as_today_does() {
        let g = golden();
        for c in g["sanitize"].as_array().unwrap() {
            let raw = if c["raw"] == json!("__undefined__") { Value::Null } else { c["raw"].clone() };
            let got = sanitize_menu_edits(&raw);
            same(&got.to_json(), &c["out"], &format!("{}", c["raw"].to_string().chars().take(120).collect::<String>()));
            assert_eq!(got.is_unchanged(), c["unchanged"].as_bool().unwrap());
        }
    }

    #[test]
    fn the_editors_operations_leave_what_today_leaves() {
        let g = golden();
        let b = base(&g);
        let mut steps_run = 0;
        for script in g["scripts"].as_array().unwrap() {
            let mut e = MenuEdits::default();
            for st in script["steps"].as_array().unwrap() {
                let step = &st["step"];
                let key = step["key"].as_str().unwrap_or("").to_string();
                let sh = shape(&b, &e, NewEntries::Add);
                let items = sh.lists.get(&key).cloned().unwrap_or_default();
                let built_in = sh.defaults.get(&key).cloned().unwrap_or_default();
                let i = |k: &str| step[k].as_i64().unwrap();
                let mut note = Value::Null;
                match step["op"].as_str().unwrap() {
                    "move" => e = set_list(&e, &key, &move_entry(&items, i("from"), i("to")), &built_in),
                    "remove" => e = set_list(&e, &key, &remove_entry(&items, i("at")), &built_in),
                    "insert" => e = set_list(&e, &key, &insert_entry(&items, i("at"), step["entry"].as_str().unwrap()), &built_in),
                    "putEntryBack" => e = set_list(&e, &key, &put_entry_back(&items, &built_in, step["entry"].as_str().unwrap()), &built_in),
                    "rename" => e = rename_key(&e, &key, step["title"].as_str().unwrap(), step["builtIn"].as_str().unwrap()),
                    "addMenu" => {
                        let (n, id) = add_custom_menu(&e, step["title"].as_str().unwrap(), sh.lists.get("bar").unwrap(), sh.defaults.get("bar").unwrap());
                        e = n;
                        note = json!(id);
                    }
                    "addSub" => {
                        let (n, id) = add_custom_sub(&e, step["title"].as_str().unwrap(), &key, &items, &built_in);
                        e = n;
                        note = json!(id);
                    }
                    "removeCustom" => e = remove_custom(&e, step["id"].as_str().unwrap()),
                    "putBack" => e = put_back(&e, &key),
                    "sanitizeAgain" => e = sanitize_menu_edits(&e.to_json()),
                    other => panic!("{other}"),
                }
                same(&e.to_json(), &st["edits"], &format!("edits after {step}"));
                assert_eq!(note, st["note"], "{step}");
                assert_eq!(changed_keys(&e).into_iter().collect::<Vec<_>>(), strs(&st["changed"]), "{step}");
                same(&shape_json(&shape(&b, &e, NewEntries::Add)), &want_shape(&st["shape"]), &format!("shape after {step}"));
                same(&shape_json(&shape(&b, &e, NewEntries::Leave)), &want_shape(&st["shapeLeave"]), &format!("shape (leave new) after {step}"));
                let after = shape(&b, &e, NewEntries::Add);
                let mut away = Map::new();
                for (k, def) in &after.defaults {
                    if let Some(l) = after.lists.get(k) {
                        let t = taken_out(l, def);
                        if !t.is_empty() {
                            away.insert(k.clone(), json!(t));
                        }
                    }
                }
                same(&Value::Object(away), &st["takenOut"], &format!("taken out after {step}"));
                steps_run += 1;
            }
        }
        assert!(steps_run > 50);
    }

    #[test]
    fn menus_as_they_come_are_the_plain_lists() {
        let g = golden();
        let b = base(&g);
        let plain = shape_json(&shape(&b, &MenuEdits::default(), NewEntries::Add));
        same(&plain, &want_shape(&g["plain"]), "plain");
    }

    #[test]
    fn merging_and_putting_back_follow_the_built_in_list() {
        let g = golden();
        for c in g["lists"].as_array().unwrap() {
            let defaults = strs(&c["defaults"]);
            let edit = ListEdit { items: strs(&c["edit"]["items"]), seen: strs(&c["edit"]["seen"]) };
            for (mode, key) in [(NewEntries::Add, "add"), (NewEntries::Leave, "leave")] {
                let (items, left) = merge_list(&defaults, &edit, mode);
                assert_eq!(items, strs(&c[key]["items"]), "{c} {key}");
                assert_eq!(left, strs(&c[key]["leftOut"]), "{c} {key}");
            }
            assert_eq!(put_entry_back(&edit.items, &defaults, c["entry"].as_str().unwrap()), strs(&c["back"]), "{c}");
        }
    }

    #[test]
    fn dragging_lands_where_today_lands() {
        let g = golden();
        for c in g["drops"].as_array().unwrap() {
            let middles: Vec<f64> = c["middles"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            let (y, from, to, at) = (c["y"].as_f64().unwrap(), c["from"].as_i64().unwrap(), c["to"].as_i64().unwrap(), c["at"].as_i64().unwrap());
            let gap = drop_gap(&middles, y);
            assert_eq!(gap as u64, c["gap"].as_u64().unwrap(), "{c}");
            assert_eq!(lands_at(from, gap as i64), c["lands"].as_i64().unwrap(), "{c}");
            let items = strs(&c["items"]);
            assert_eq!(move_entry(&items, from, to), strs(&c["moved"]), "{c}");
            assert_eq!(insert_entry(&items, at, "new"), strs(&c["inserted"]), "{c}");
            assert_eq!(remove_entry(&items, from), strs(&c["removed"]), "{c}");
        }
    }

    #[test]
    fn entries_are_named_as_today_names_them() {
        let g = golden();
        for c in g["kinds"].as_array().unwrap() {
            let k = match entry_kind(c["e"].as_str().unwrap()) {
                EntryKind::Command => "command",
                EntryKind::Divider => "divider",
                EntryKind::Heading => "heading",
                EntryKind::Submenu => "submenu",
                EntryKind::Group => "group",
            };
            assert_eq!(k, c["kind"].as_str().unwrap(), "{c}");
            if let Some(w) = c["words"].as_str() {
                assert_eq!(group_words(c["e"].as_str().unwrap()), w);
            }
        }
        let m = &g["missing"];
        let has = strs(&m["has"]);
        assert_eq!(missing_commands(&strs(&m["items"]), &|id| has.iter().any(|h| h == id)), strs(&m["out"]));
    }

    #[test]
    fn what_a_workspace_keeps_is_as_today_keeps_it() {
        let g = golden();
        for c in g["own"].as_array().unwrap() {
            let next = sanitize_menu_edits(&c["next"]);
            let brought = c["brought"].as_object().map(|_| sanitize_menu_edits(&c["brought"]));
            let own = own_after(&next, brought.as_ref()).map(|e| e.to_json()).unwrap_or(Value::Null);
            same(&own, &c["out"], &format!("{c}"));
            same(&clean_brought(&c["next"]).map(|e| e.to_json()).unwrap_or(Value::Null), &c["clean"], "clean");
        }
        for c in g["withEntry"].as_array().unwrap() {
            let map = c["map"].as_object().map(|_| sanitize_menu_map(&c["map"]));
            let own = c["own"].as_object().map(|_| sanitize_menu_edits(&c["own"]));
            let out = with_menu_entry(map.as_ref(), c["id"].as_str().unwrap(), own).map(|m| Value::Object(m.0.iter().map(|(k, e)| (k.clone(), e.to_json())).collect())).unwrap_or(Value::Null);
            same(&out, &c["out"], &format!("{c}"));
        }
        for c in g["mapSan"].as_array().unwrap() {
            let out = Value::Object(sanitize_menu_map(&c["raw"]).0.iter().map(|(k, e)| (k.clone(), e.to_json())).collect());
            same(&out, &c["out"], &format!("{c}"));
        }
    }

    #[test]
    fn custom_ids_are_the_ones_the_editor_makes() {
        assert!(is_custom_id("my-1") && is_custom_id("my-abc123def456") && !is_custom_id("my-") && !is_custom_id("my-1234567890123") && !is_custom_id("My-1") && !is_custom_id("my-a b"));
    }
}
