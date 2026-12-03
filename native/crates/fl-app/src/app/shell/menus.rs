//! The menu bar, as lists of command ids (`src/ui/menus.ts`). Menus are built from the registry: an id nobody has registered is
//! left out, so a feature that isn't there yet never leaves a dead entry. Commands that register under a menu's categories and
//! aren't listed anywhere turn up at the bottom of that menu on their own. The lists themselves are data (`menus.json`, written
//! from `MENUS` and `SUBMENUS`), so the order, labels and separators are the ones the Electron app has.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use fl_doc::registry::{Command, Registry};
use serde_json::Value;

use super::localecmp::locale_compare;
use super::palette::one_of_each;

/// What View > Quill's house gets in the native app beyond today's entries, grouped under headings.
pub const QUILL_NATIVE: &[&str] = &[
    "heading:Play with him",
    "quillPet.trick",
    "quillPet.toss",
    "quillPet.throw",
    "quillPet.plane",
    "heading:Draw together",
    "quillPet.doodleTogether",
    "quillPet.hangDoodles",
    "quillPet.focus15",
    "quillPet.focus25",
    "quillPet.focusStop",
    "quillPet.roomItems",
    "heading:How his room is",
    "quillPet.coWork",
    "quillPet.sounds",
    "quillPet.weather",
    "quillPet.lamp",
    "quillPet.personality",
];

#[derive(Clone, Debug, Default)]
pub struct MenuDef {
    /// The menu's id: features add items by this name, so it stays put even when the words on screen change.
    pub label: String,
    /// What the menu bar says, when that isn't the id.
    pub title: Option<String>,
    pub items: Vec<String>,
    /// Registered commands in these categories that aren't named anywhere else show up at the end.
    pub categories: Vec<String>,
    pub fixed: bool,
    pub leave_out: Vec<String>,
}

impl MenuDef {
    pub fn title(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.label)
    }
}

#[derive(Clone, Debug, Default)]
pub struct SubmenuDef {
    pub label: String,
    pub items: Vec<String>,
    /// Commands nobody names whose id starts with one of these join it at the end.
    pub prefixes: Vec<String>,
    /// Commands nobody names in these categories join it at the end.
    pub categories: Vec<String>,
    pub fixed: bool,
    pub leave_out: Vec<String>,
}

/// What is read from `menus.json`: the lists, what features added to them and what the menus leave out on purpose.
#[derive(Default)]
pub struct MenuData {
    pub menus: Vec<MenuDef>,
    pub subs: HashMap<String, SubmenuDef>,
    pub contributed: HashMap<String, Vec<String>>,
    pub left_out: HashSet<String>,
    /// Commands that only mean something once a drawing has animation, and how (`animationGate.ts`).
    pub gate: Gate,
}

#[derive(Default)]
pub struct Gate {
    pub categories: Vec<String>,
    pub doors: Vec<String>,
    pub only: Vec<String>,
    pub makes: Vec<String>,
    /// `ANIMATION_ONLY` of `animationOnly.ts`, entries as `kind:id`.
    pub hidden_on_still: Vec<String>,
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

impl MenuData {
    pub fn from_json(v: &Value) -> MenuData {
        let menus = v["menus"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|m| MenuDef {
                        label: m["label"].as_str().unwrap_or("").into(),
                        title: m["title"].as_str().map(str::to_string),
                        items: strs(&m["items"]),
                        categories: strs(&m["categories"]),
                        fixed: m["fixed"].as_bool().unwrap_or(false),
                        leave_out: strs(&m["leaveOut"]),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let subs = v["submenus"]
            .as_object()
            .map(|o| {
                o.iter()
                    .map(|(k, s)| {
                        (
                            k.clone(),
                            SubmenuDef {
                                label: s["label"].as_str().unwrap_or("").into(),
                                items: strs(&s["items"]),
                                prefixes: strs(&s["prefixes"]),
                                categories: strs(&s["categories"]),
                                fixed: s["fixed"].as_bool().unwrap_or(false),
                                leave_out: strs(&s["leaveOut"]),
                            },
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let contributed = v["contributed"].as_object().map(|o| o.iter().map(|(k, l)| (k.clone(), strs(l))).collect()).unwrap_or_default();
        MenuData {
            menus,
            subs,
            contributed,
            left_out: strs(&v["leftOut"]).into_iter().collect(),
            gate: Gate {
                categories: strs(&v["gate"]["categories"]),
                doors: strs(&v["gate"]["doors"]),
                only: strs(&v["gate"]["only"]),
                makes: strs(&v["gate"]["makes"]),
                hidden_on_still: strs(&v["animationOnly"]),
            },
        }
    }

    /// Puts a command that only the native app has next to one it sits beside (the menus in `menus.json` are today's).
    pub fn add_after(&mut self, menu: &str, after: &str, id: &str) {
        if let Some(m) = self.menus.iter_mut().find(|m| m.label == menu) {
            if let Some(at) = m.items.iter().position(|i| i == after) {
                if !m.items.iter().any(|i| i == id) {
                    m.items.insert(at + 1, id.to_string());
                }
            }
        }
    }

    /// Adds commands that only the native app has to the end of a submenu, once each (the submenus in `menus.json` are today's).
    pub fn extend_sub(&mut self, sub: &str, ids: &[&str]) {
        if let Some(s) = self.subs.get_mut(sub) {
            for id in ids {
                if *id == "-" || id.starts_with("heading:") || !s.items.iter().any(|i| i == id) {
                    s.items.push((*id).to_string());
                }
            }
        }
    }

    fn contributed_for(&self, key: &str) -> &[String] {
        self.contributed.get(key).map(Vec::as_slice).unwrap_or(&[])
    }

    /// A menu's entries: the listed ones, then what features added (unless the list is already final).
    fn menu_items(&self, m: &MenuDef) -> Vec<String> {
        if m.fixed { m.items.clone() } else { m.items.iter().chain(self.contributed_for(&m.label)).cloned().collect() }
    }

    /// What a submenu lists: its own entries, then what features added (unless the list is already final).
    fn sub_items(&self, key: &str) -> Vec<String> {
        match self.subs.get(key) {
            None => Vec::new(),
            Some(s) if s.fixed => s.items.clone(),
            Some(s) => s.items.iter().chain(self.contributed_for(&format!("sub:{key}"))).cloned().collect(),
        }
    }

    pub fn animation_kind(&self, c: &Command) -> AnimationKind {
        let g = &self.gate;
        if g.doors.contains(&c.id) {
            return AnimationKind::Open;
        }
        if g.makes.contains(&c.id) {
            return AnimationKind::Makes;
        }
        if self.is_animation_only_command(c) {
            return AnimationKind::Offers;
        }
        if g.categories.contains(&c.category) || g.only.contains(&c.id) { AnimationKind::Needs } else { AnimationKind::Open }
    }

    fn only(&self, kind: &str, id: &str) -> bool {
        self.gate.hidden_on_still.iter().any(|e| e.strip_prefix(kind).and_then(|r| r.strip_prefix(':')) == Some(id))
    }

    pub fn is_animation_only_menu(&self, label: &str) -> bool {
        self.only("menu", label)
    }

    fn is_animation_only_command(&self, c: &Command) -> bool {
        if self.only("command", &c.id) || self.only("category", &c.category) {
            return true;
        }
        if let Some(p) = c.id.strip_prefix("view.panel.") {
            return self.only("panel", p);
        }
        if let Some(t) = c.id.strip_prefix("tools.") {
            return self.only("tool", t);
        }
        false
    }
}

/// Which kind a command is on a drawing with no animation (`animationGate.ts`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AnimationKind {
    /// Not about animation, or the way in: works as it always did.
    Open,
    /// Asks for a frame or the timeline: turns animation on first.
    Makes,
    /// Part of what a still leaves out of sight.
    Offers,
    /// Only means something with frames: greyed on a still.
    Needs,
}

pub enum MenuItem {
    Command(Rc<Command>),
    Separator,
    Heading(String),
    Submenu { label: String, items: Vec<MenuItem> },
}

/// What resolving a menu looks at in the app.
pub struct ResolveCtx<'a> {
    pub data: &'a MenuData,
    pub registry: &'a Registry,
    /// Does a tool for these layer kinds work on the layer that is picked?
    pub tool_enabled: &'a dyn Fn(&[String]) -> bool,
    /// Ids of the saved workspaces, in order.
    pub workspaces: Vec<String>,
    /// Commands the app makes itself from tools, panels and workspaces (`isDynamicCommand`).
    pub dynamic: &'a HashSet<String>,
    /// Commands the person took out of every menu.
    pub hidden: HashSet<String>,
}

impl ResolveCtx<'_> {
    /// `visible` is for drawing a menu: the Tools menu then lists only the tools that work on the layer you are on, each name once.
    pub fn expand(&self, entry: &str, visible: bool) -> Vec<String> {
        if entry.starts_with("heading:") {
            return Vec::new();
        }
        if let Some(key) = entry.strip_prefix("sub:") {
            return self.data.sub_items(key).iter().filter(|e| *e != "-").flat_map(|e| self.expand(e, false)).collect();
        }
        match entry {
            "group:tools" => {
                let tools = self.registry.all_tools();
                let tools: Vec<_> = if visible {
                    let usable: Vec<_> = tools.iter().filter(|t| (self.tool_enabled)(&t.layers)).cloned().collect();
                    one_of_each(&usable, |t| t.label.clone(), |_| true)
                } else {
                    tools
                };
                tools.iter().map(|t| format!("tools.{}", t.id)).collect()
            }
            "group:panels" => self.registry.all_panels().iter().map(|p| format!("view.panel.{}", p.id)).collect(),
            "group:workspaces" => self.workspaces.iter().map(|w| format!("view.workspace.{w}")).collect(),
            _ => vec![entry.to_string()],
        }
    }

    /// Every command id named in any menu, so the auto-added ones don't repeat across menus.
    pub fn listed_ids(&self, menus: &[MenuDef]) -> HashSet<String> {
        let mut s: HashSet<String> = self.hidden.clone();
        for m in menus {
            for e in self.data.menu_items(m) {
                s.extend(self.expand(&e, false));
            }
        }
        s
    }

    fn strays(&self, all: &[Rc<Command>], keep: impl Fn(&Command) -> bool, named: &HashSet<String>) -> Vec<Rc<Command>> {
        let mut extra: Vec<Rc<Command>> = all.iter().filter(|c| keep(c) && c.hidden != Some(true) && !named.contains(&c.id) && !self.dynamic.contains(&c.id) && !self.data.left_out.contains(&c.id)).cloned().collect();
        extra.sort_by(|a, b| locale_compare(&a.label, &b.label));
        extra
    }

    /// The entries to show for a menu: named commands that exist, then any extra registered commands in the menu's categories.
    /// Separators are tidied so there are never two in a row, or one at either end.
    pub fn resolve_menu(&self, menu: &MenuDef, menus: &[MenuDef], all: &[Rc<Command>], named: &HashSet<String>) -> Vec<MenuItem> {
        let mut out: Vec<MenuItem> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        // Prefixes the submenus here claim, so their stray commands don't also land at the bottom of the menu.
        let claimed: Vec<&String> = menu.items.iter().filter_map(|e| e.strip_prefix("sub:")).filter_map(|k| self.data.subs.get(k)).flat_map(|s| &s.prefixes).collect();
        let claimed_cats: Vec<&String> = menu.items.iter().filter_map(|e| e.strip_prefix("sub:")).filter_map(|k| self.data.subs.get(k)).flat_map(|s| &s.categories).collect();
        for e in self.data.menu_items(menu) {
            if e == "-" {
                out.push(MenuItem::Separator);
                continue;
            }
            if let Some(h) = e.strip_prefix("heading:") {
                out.push(MenuItem::Heading(h.to_string()));
                continue;
            }
            if let Some(key) = e.strip_prefix("sub:") {
                let Some(sub) = self.data.subs.get(key) else { continue };
                let def = MenuDef { label: sub.label.clone(), title: None, categories: Vec::new(), items: self.data.sub_items(key), fixed: true, leave_out: sub.leave_out.clone() };
                let mut inner = self.resolve_menu(&def, menus, all, named);
                for c in self.strays(all, |c| sub.prefixes.iter().any(|p| c.id.starts_with(p.as_str())) || sub.categories.contains(&c.category), named) {
                    inner.push(MenuItem::Command(c));
                }
                if !inner.is_empty() {
                    out.push(MenuItem::Submenu { label: sub.label.clone(), items: inner });
                }
                continue;
            }
            for id in self.expand(&e, true) {
                let Some(c) = self.registry.get_command(&id) else { continue };
                if seen.contains(&id) || menu.leave_out.contains(&id) {
                    continue;
                }
                seen.insert(id);
                out.push(MenuItem::Command(c));
            }
        }
        let extra = self.strays(all, |c| menu.categories.contains(&c.category) && !seen.contains(&c.id) && !claimed.iter().any(|p| c.id.starts_with(p.as_str())) && !claimed_cats.contains(&&c.category), named);
        if !extra.is_empty() {
            out.push(MenuItem::Separator);
            out.extend(extra.into_iter().map(MenuItem::Command));
        }
        tidy(out)
    }

    /// The menus that have anything in them, as the bar shows them. A drawing with no animation (`still`) leaves the animation
    /// entries out of every menu but Add animation, which is the way in.
    pub fn resolve_menus(&self, still: bool) -> Vec<(MenuDef, Vec<MenuItem>)> {
        let menus = &self.data.menus;
        let named = self.listed_ids(menus);
        let all = self.registry.all_commands();
        menus
            .iter()
            .filter(|m| !still || !self.data.is_animation_only_menu(&m.label))
            .map(|m| {
                let items = self.resolve_menu(m, menus, &all, &named);
                (m.clone(), if still { self.without_animation(items) } else { items })
            })
            .filter(|(m, items)| !items.is_empty() || m.label.starts_with("my-"))
            .collect()
    }

    /// The entries a drawing with no animation shows: everything that is not about frames, with submenus that would be empty gone.
    pub fn without_animation(&self, items: Vec<MenuItem>) -> Vec<MenuItem> {
        let kept: Vec<MenuItem> = items
            .into_iter()
            .flat_map(|it| match it {
                MenuItem::Command(c) => {
                    // Turn animation off has nothing to do on a still, so only the way in stays.
                    if self.data.animation_kind(&c) == AnimationKind::Open && c.id != "animation.remove" { vec![MenuItem::Command(c)] } else { vec![] }
                }
                MenuItem::Submenu { label, items } => {
                    let inner = self.without_animation(items);
                    if inner.iter().any(|i| matches!(i, MenuItem::Command(_) | MenuItem::Submenu { .. })) { vec![MenuItem::Submenu { label, items: inner }] } else { vec![] }
                }
                other => vec![other],
            })
            .collect();
        tidy(kept)
    }
}

fn is_break(it: Option<&MenuItem>) -> bool {
    matches!(it, Some(MenuItem::Separator | MenuItem::Heading(_)))
}

/// No separator at either end or two in a row, and a heading only when something follows it under it.
fn tidy(list: Vec<MenuItem>) -> Vec<MenuItem> {
    let keep: Vec<bool> = (0..list.len()).map(|i| !matches!(list[i], MenuItem::Heading(_)) || (list.get(i + 1).is_some() && !is_break(list.get(i + 1)))).collect();
    let mut out: Vec<MenuItem> = Vec::new();
    for (it, k) in list.into_iter().zip(keep) {
        if !k {
            continue;
        }
        // A separator right before a heading is redundant: the heading draws its own gap.
        if matches!(it, MenuItem::Separator) && (out.is_empty() || is_break(out.last())) {
            continue;
        }
        if matches!(it, MenuItem::Heading(_)) && matches!(out.last(), Some(MenuItem::Separator)) {
            out.pop();
        }
        out.push(it);
    }
    while matches!(out.last(), Some(MenuItem::Separator)) {
        out.pop();
    }
    out
}
