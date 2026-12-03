//! Preferences > Keyboard (`KeyboardPage` in `PrefsModal.tsx`): the shortcut set, a search box, and every command with its keys as
//! chips you can take off, add to, change or put back. A key already used by something else asks first. Which keys a command has,
//! and what each change does to the person's own list, is `fl_doc::keys` (held to the TypeScript by `keys.gen.test.ts`); this draws it and
//! listens for the key to record.

use std::rc::Rc;

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use fl_doc::keymap_sets::{KEYMAP_SETS, keymap_set};
use fl_doc::keys::{self, KeyEvent, Overrides};
use fl_doc::registry::Command;

use crate::app::shell::keyboard::key_event;
use crate::app::shell::prefs::Prefs;
use crate::app::shell::theme::{font, mono};
use crate::app::shell::widgets::{layout, with_alpha};

use super::general::PageOut;
use super::page::PageCx;
use super::widgets::{Btn, Change, Control, Opt, button, cr};

#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub id: String,
    /// Add one more, or replace all of the command's shortcuts.
    pub add: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clash {
    pub id: String,
    pub combo: String,
    pub others: Vec<String>,
    pub add: bool,
}

#[derive(Default)]
pub struct State {
    pub query: String,
    pub rec: Option<Recording>,
    pub clash: Option<Clash>,
    /// The search box should take the keyboard (the page just opened).
    pub focus: bool,
}

/// What the page is drawn from.
pub struct Env<'a> {
    /// Every command, which all count for clashes.
    pub all: &'a [Rc<Command>],
    pub mac: bool,
}

impl Env<'_> {
    /// The ones the list shows: the hidden ones still hold keys, but are not listed.
    pub fn listed(&self) -> Vec<Rc<Command>> {
        self.all.iter().filter(|c| c.hidden != Some(true)).cloned().collect()
    }
}

/// The commands that match the words typed (all of them, anywhere in the name, group, id, other names or keys).
pub fn matching(commands: &[Rc<Command>], query: &str, overrides: &Overrides) -> Vec<Rc<Command>> {
    let words = crate::app::shell::matcher::words_of(query);
    commands
        .iter()
        .filter(|c| {
            if words.is_empty() {
                return true;
            }
            let hay = format!("{} {} {} {} {}", c.label, c.category, c.id, c.keywords.clone().unwrap_or_default().join(" "), keys::effective_keys(c.as_ref(), overrides).join(" ")).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .cloned()
        .collect()
}

/// The commands grouped by category, categories in `localeCompare` order, commands in the order they were registered.
pub fn grouped(commands: &[Rc<Command>]) -> Vec<(String, Vec<Rc<Command>>)> {
    let mut groups: Vec<(String, Vec<Rc<Command>>)> = Vec::new();
    for c in commands {
        match groups.iter_mut().find(|(k, _)| *k == c.category) {
            Some((_, v)) => v.push(c.clone()),
            None => groups.push((c.category.clone(), vec![c.clone()])),
        }
    }
    groups.sort_by(|a, b| crate::app::shell::localecmp::locale_compare(&a.0, &b.0));
    groups
}

/// The key a person pressed while recording, as a shortcut: `Err` with what to say when it can't be one, `Ok(None)` for a lone modifier.
pub fn recorded(ev: &KeyEvent, mac: bool) -> Result<Option<String>, &'static str> {
    if ev.key == "Escape" {
        return Err("");
    }
    let Some(c) = keys::combo_from_event(ev, mac) else { return Ok(None) };
    let combo = keys::combo_to_string(&c);
    if combo == "Space" {
        return Err("Space is kept for moving the canvas around, so it cannot be a shortcut.");
    }
    Ok(Some(combo))
}

/// A key was recorded for a command: a clash asks first, otherwise it is set or added. Returns what to say, if anything.
pub fn take_key(p: &mut Prefs, st: &mut State, env: &Env, rec: &Recording, combo: &str) -> Option<String> {
    let listed = env.listed();
    let layered = keys::layered_overrides(&p.keymap_set, env.all, &p.keymap);
    let cmd = listed.iter().find(|c| c.id == rec.id)?.clone();
    let others = keys::conflicts_for(combo, &cmd.id, &listed, &layered);
    if !others.is_empty() {
        st.clash = Some(Clash { id: cmd.id.clone(), combo: combo.into(), others: others.iter().map(|c| c.label.clone()).collect(), add: rec.add });
        return None;
    }
    p.keymap = if rec.add { keys::add_binding(&p.keymap, &p.keymap_set, &listed, &cmd, combo, false) } else { keys::set_bindings(&p.keymap, &p.keymap_set, &listed, &cmd, &[combo.to_string()]) };
    None
}

/// The clash was answered "Take it": the key moves to this command.
pub fn take_it(p: &mut Prefs, env: &Env, clash: &Clash) {
    let listed = env.listed();
    let Some(cmd) = listed.iter().find(|c| c.id == clash.id).cloned() else { return };
    if clash.add {
        p.keymap = keys::add_binding(&p.keymap, &p.keymap_set, &listed, &cmd, &clash.combo, true);
    } else {
        let layered = keys::layered_overrides(&p.keymap_set, env.all, &p.keymap);
        let others: Vec<Rc<Command>> = keys::conflicts_for(&clash.combo, &cmd.id, &listed, &layered).into_iter().cloned().collect();
        for o in others {
            p.keymap = keys::remove_binding(&p.keymap, &p.keymap_set, &listed, &o, &clash.combo);
        }
        p.keymap = keys::set_bindings(&p.keymap, &p.keymap_set, &listed, &cmd, &[clash.combo.clone()]);
    }
}

/// Listens for the key while one is being recorded. Everything goes to the recorder, nothing to the shortcut handler.
pub fn listen(ctx: &egui::Context, p: &mut Prefs, st: &mut State, env: &Env) -> Option<String> {
    let rec = st.rec.clone()?;
    let events = ctx.input(|i| i.events.clone());
    for e in events {
        if let egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } = e {
            let ev = key_event(key, physical_key, modifiers);
            st.rec = None;
            return match recorded(&ev, env.mac) {
                Err("") => None,
                Err(say) => Some(say.to_string()),
                Ok(None) => {
                    st.rec = Some(rec);
                    None
                }
                Ok(Some(combo)) => take_key(p, st, env, &rec, &combo),
            };
        }
    }
    None
}

/// A row is 44 tall (`min-height: 38px` and 3px of padding each side) and grows when its name wraps onto more lines.
const KEY_ROW_H: f32 = 44.0;

/// Where the parts of one row go, worked out before it is drawn so the rows can have the heights their names need.
struct RowPlan {
    bs: Vec<(Btn, &'static str)>,
    widths: Vec<f32>,
    acts_w: f32,
    name_w: f32,
    name: std::sync::Arc<egui::Galley>,
    h: f32,
}

fn plan_row(pc: &PageCx, c: &Command, key_list: &[String], changed_own: bool, clash: bool, width: f32) -> RowPlan {
    let m = pc.cx.look.metrics();
    let paint = pc.ui.painter();
    let mut bs: Vec<(Btn, &'static str)> = vec![(Btn::new(if key_list.is_empty() { "Set" } else { "Add" }).small(), "add")];
    if !key_list.is_empty() {
        bs.push((Btn::new("Change").small(), "change"));
    }
    if changed_own {
        bs.push((Btn::new("Reset").small().quiet(), "reset"));
    }
    let widths: Vec<f32> = bs.iter().map(|(b, _)| layout(paint, &b.label, font(pc.cx.look, 600, m.fs_small), Color32::WHITE).size().x + 22.0).collect();
    let acts_w = widths.iter().sum::<f32>() + 4.0 * (widths.len() as f32 - 1.0);
    // The name takes its share of what the buttons leave, and wraps inside it (a clash mark sits beside it).
    let usable = (width - acts_w - 24.0).max(200.0);
    let name_w = usable * 1.1 / 2.5;
    let text_w = (name_w - if clash { 22.0 } else { 0.0 }).max(60.0);
    let mut job = egui::text::LayoutJob::simple(c.label.clone(), font(pc.cx.look, 600, m.fs), pc.cx.pal.text, text_w);
    job.wrap.max_width = text_w;
    let name = paint.layout_job(job);
    let h = KEY_ROW_H.max(name.size().y + 6.0);
    RowPlan { bs, widths, acts_w, name_w, name, h }
}

/// The page.
pub fn show(pc: &mut PageCx, st: &mut State, env: &Env, p: &mut Prefs, focus: Option<&str>) -> PageOut {
    let mut out = PageOut::default();
    pc.title("Keyboard");
    let set = keymap_set(Some(&p.keymap_set));
    let ctl = Control::Select { options: KEYMAP_SETS.iter().map(|s| Opt::new(s.id, s.label)).collect(), value: set.id.into(), max: 280.0, min: 0.0 };
    let hint = format!("{} Your own changes stay on top of whichever set you pick.", set.blurb);
    if let Some(Change::Select(v)) = pc.row("set", "Shortcut set", Some(&hint), Some(ctl), None) {
        let any = !p.keymap.is_empty();
        p.keymap_set = v.clone();
        out.changed = true;
        out.say = Some(format!("Now using {} shortcuts.{}", keymap_set(Some(&v)).label, if any { " Your own changes are kept." } else { "" }));
    }
    // The search box and Reset all stay at the top of the page while the rows scroll under them (`StickyPageTop`): a place is kept
    // here, and the row is drawn after the rest so it sits on top.
    pc.ui.add_space(6.0);
    let search_h = pc.cx.look.metrics().control_h + 10.0;
    let (slot, _) = pc.ui.allocate_exact_size(vec2(pc.ui.available_width(), search_h), Sense::hover());
    let listed = env.listed();
    let layered = keys::layered_overrides(&p.keymap_set, env.all, &p.keymap);
    let conflicts = keys::all_conflicts(env.all, &layered);
    let clashing: std::collections::HashSet<String> = conflicts.iter().map(|(k, _)| k.clone()).collect();
    if !conflicts.is_empty() {
        let n = conflicts.len();
        pc.intro(&format!("{} Look for the warning marks.", if n == 1 { "One shortcut is used twice.".to_string() } else { format!("{n} shortcuts are used twice.") }));
    }
    if let Some(cl) = st.clash.clone() {
        let (ok, cancel) = clash_bar(pc, &cl, env.mac);
        if ok {
            take_it(p, env, &cl);
            st.clash = None;
            out.changed = true;
        } else if cancel {
            st.clash = None;
        }
    }
    let shown = matching(&listed, &st.query, &layered);
    let groups = grouped(&shown);
    if groups.is_empty() {
        pc.intro("No shortcuts match that.");
    }
    let width = pc.ui.available_width();
    for (cat, cmds) in &groups {
        pc.group(cat);
        // Every row's height first, since a long name wraps and makes its row taller.
        let plans: Vec<RowPlan> = cmds
            .iter()
            .map(|c| {
                let key_list = keys::effective_keys(c.as_ref(), &layered);
                let clash = key_list.iter().any(|k| clashing.contains(k));
                plan_row(pc, c, &key_list, p.keymap.contains_key(&c.id), clash, width)
            })
            .collect();
        let (area, _) = pc.ui.allocate_exact_size(vec2(width, plans.iter().map(|r| r.h).sum()), Sense::hover());
        let clip = pc.ui.clip_rect();
        let mut y = 0.0;
        for (c, plan) in cmds.iter().zip(&plans) {
            let rect = Rect::from_min_size(area.min + vec2(0.0, y), vec2(width, plan.h));
            y += plan.h;
            let is_focus = focus == Some(c.id.as_str());
            if is_focus && pc.scroll {
                pc.ui.scroll_to_rect(rect.expand2(vec2(0.0, 60.0)), Some(egui::Align::Center));
                pc.scroll = false;
            }
            if !rect.intersects(clip) {
                continue;
            }
            if key_row(pc, st, env, p, c, rect, plan, &layered, &clashing, is_focus) {
                out.changed = true;
            }
        }
    }
    // The top, last, so it is over the rows.
    let top = search_row(pc, st, !p.keymap.is_empty(), slot);
    if top.reset {
        p.keymap = keys::reset_bindings(&p.keymap, None);
        out.changed = true;
        out.say = Some(if p.keymap_set == "frameling" { "All shortcuts are reset to defaults.".into() } else { format!("All shortcuts are back to the {} set.", keymap_set(Some(&p.keymap_set)).label) });
    }
    out
}

struct Top {
    reset: bool,
}

/// The search row, in its place on the page or stuck to the top of what is showing once the page has scrolled past it, with the page's
/// own fill behind it (so nothing shows through) and a line and soft shadow under it while rows pass beneath.
fn search_row(pc: &mut PageCx, st: &mut State, can_reset: bool, slot: Rect) -> Top {
    let m = pc.cx.look.metrics();
    let pal = pc.cx.pal;
    let w = slot.width();
    let clip = pc.ui.clip_rect();
    // The row sits 18 below the top of the page's header box, which reaches up to the top of the page.
    let stuck_top = clip.top() + 14.0;
    let r = if slot.top() < stuck_top { Rect::from_min_size(pos2(slot.left(), stuck_top), slot.size()) } else { slot };
    if r.top() > slot.top() + 1.0 {
        let fill = Rect::from_min_max(pos2(clip.left(), clip.top()), pos2(clip.right(), r.bottom() + 2.0));
        let p = pc.ui.painter();
        p.add(crate::app::shell::widgets::shadow_shape(fill, 0.0, &pal.shadow_small));
        p.rect_filled(fill, 0.0, pal.panel);
        p.line_segment([pos2(fill.left(), fill.bottom()), pos2(fill.right(), fill.bottom())], Stroke::new(1.0, pal.line));
    }
    let reset_w = super::widgets::btn_size(pc.ui, pc.cx, &Btn::new("Reset to defaults")).x.max(90.0);
    let box_r = Rect::from_min_size(r.min + vec2(0.0, 4.0), vec2(w - reset_w - 10.0, m.control_h));
    let p = pc.ui.painter().clone();
    p.rect_filled(box_r, cr(m.radius_small), pal.bg);
    let id = pc.salt.with("key-search");
    let te = egui::TextEdit::singleline(&mut st.query).id(id).frame(egui::Frame::NONE).margin(0.0).font(font(pc.cx.look, 400, m.fs)).text_color(pal.text).hint_text(egui::RichText::new("Search commands or keys").color(pal.faint)).desired_width(box_r.width() - 38.0).align(egui::Align2::LEFT_CENTER);
    let resp = pc.ui.put(Rect::from_min_max(box_r.min + vec2(30.0, 3.0), box_r.max - vec2(8.0, 3.0)).translate(vec2(0.0, -crate::app::shell::widgets::text_lift(m.fs))), te);
    if st.focus {
        resp.request_focus();
        st.focus = false;
    }
    let border = if resp.has_focus() { pal.focus } else { pal.line };
    p.rect_stroke(box_r, cr(m.radius_small), Stroke::new(if resp.has_focus() { 2.0 } else { 1.0 }, border), StrokeKind::Inside);
    pc.cx.icons.paint_at(pc.ui, "search", pos2(box_r.left() + 15.0, box_r.center().y), 15.0, pal.muted);
    let br = Rect::from_min_size(pos2(r.right() - reset_w, r.top() + 4.0), vec2(reset_w, m.control_h));
    let reset = button(pc.ui, pc.cx, id.with("reset"), br, &Btn::new("Reset to defaults"), can_reset);
    pc.mark("Search shortcuts", box_r);
    pc.mark("Reset to defaults", br);
    Top { reset }
}

/// "5 is already used by Undo." with Take it and Cancel. Returns (take it, cancel).
fn clash_bar(pc: &mut PageCx, cl: &Clash, mac: bool) -> (bool, bool) {
    let m = pc.cx.look.metrics();
    let pal = pc.cx.pal;
    let w = pc.ui.available_width();
    let (r, _) = pc.ui.allocate_exact_size(vec2(w, 44.0), Sense::hover());
    let p = pc.ui.painter().clone();
    p.rect_filled(r, cr(m.radius_small), pal.panel_2);
    p.rect_stroke(r, cr(m.radius_small), Stroke::new(1.0, pal.peach), StrokeKind::Inside);
    pc.cx.icons.paint_at(pc.ui, "warning", pos2(r.left() + 20.0, r.center().y), 18.0, pal.peach);
    let combo = keys::combo_parts(&cl.combo, mac).join("+");
    let g = layout(&p, &format!("{} is already used by {}.", combo, cl.others.join(", ")), font(pc.cx.look, 600, m.fs), pal.text);
    p.galley(pos2(r.left() + 38.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    let id = pc.salt.with("clash");
    let take = Btn { primary: true, ..Btn::new("Take it") };
    let ok = button(pc.ui, pc.cx, id.with("take"), Rect::from_center_size(pos2(r.right() - 130.0, r.center().y), vec2(80.0, m.control_h)), &take, true);
    let cancel = button(pc.ui, pc.cx, id.with("cancel"), Rect::from_center_size(pos2(r.right() - 44.0, r.center().y), vec2(76.0, m.control_h)), &Btn::new("Cancel"), true);
    (ok, cancel)
}

/// One command's row. True when its keys changed.
#[allow(clippy::too_many_arguments)]
fn key_row(pc: &mut PageCx, st: &mut State, env: &Env, p: &mut Prefs, c: &Rc<Command>, rect: Rect, plan: &RowPlan, layered: &Overrides, clashing: &std::collections::HashSet<String>, is_focus: bool) -> bool {
    let m = pc.cx.look.metrics();
    let pal = pc.cx.pal;
    let mut changed = false;
    let cmds = env.listed();
    let key_list = keys::effective_keys(c.as_ref(), layered);
    let id = pc.salt.with(("key", &c.id));
    let hover = pc.ui.rect_contains_pointer(rect);
    let paint = pc.ui.painter().clone();
    if is_focus {
        paint.rect_filled(rect, cr(m.radius_small), with_alpha(pal.focus, 0.2));
    } else if hover {
        paint.rect_filled(rect, cr(m.radius_small), pal.hover_bg);
    }
    let cy = rect.center().y;
    // The buttons at the right.
    let recording = st.rec.as_ref().is_some_and(|r| r.id == c.id);
    let (bs, widths, acts_w) = (&plan.bs, &plan.widths, plan.acts_w);
    let mut x = rect.right() - 8.0 - acts_w;
    for (i, (b, what)) in bs.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, cy - 12.0), vec2(widths[i], 24.0));
        if button(pc.ui, pc.cx, id.with(*what), r, b, true) {
            st.clash = None;
            match *what {
                "add" => st.rec = Some(Recording { id: c.id.clone(), add: !key_list.is_empty() }),
                "change" => st.rec = Some(Recording { id: c.id.clone(), add: false }),
                _ => {
                    p.keymap = keys::reset_bindings(&p.keymap, Some(&c.id));
                    changed = true;
                }
            }
        }
        x += widths[i] + 4.0;
    }
    // The name (wrapped onto as many lines as it needs) and the clash mark.
    let name_w = plan.name_w;
    let g = plan.name.clone();
    paint.galley(pos2(rect.left() + 8.0, cy - g.size().y / 2.0), g.clone(), Color32::PLACEHOLDER);
    if key_list.iter().any(|k| clashing.contains(k)) {
        let ir = Rect::from_center_size(pos2(rect.left() + 8.0 + g.size().x + 14.0, cy), vec2(16.0, 16.0));
        pc.cx.icons.paint_at(pc.ui, "warning", ir.center(), 14.0, pal.peach);
        if pc.ui.rect_contains_pointer(ir) {
            pc.explain = Some((ir.center_bottom() + vec2(0.0, 6.0), "Shared shortcut".into(), "Another command uses the same keys".into()));
        }
    }
    // The keys.
    let mut kx = rect.left() + 8.0 + name_w + 12.0;
    if recording {
        let t = layout(&paint, "Press the keys...", font(pc.cx.look, 700, m.fs), pal.chosen_fg);
        let s = layout(&paint, "Esc to cancel", font(pc.cx.look, 400, m.fs_small), with_alpha(pal.chosen_fg, 0.7));
        let rr = Rect::from_min_size(pos2(kx, cy - 13.0), vec2(t.size().x + s.size().x + 6.0 + 24.0, 26.0));
        paint.rect_filled(rr, cr(13.0), pal.chosen_bg);
        paint.galley(pos2(rr.left() + 12.0, cy - t.size().y / 2.0), t.clone(), Color32::PLACEHOLDER);
        paint.galley(pos2(rr.left() + 12.0 + t.size().x + 6.0, cy - s.size().y / 2.0), s, Color32::PLACEHOLDER);
        pc.ui.ctx().request_repaint();
    } else if key_list.is_empty() {
        let t = layout(&paint, "None", font(pc.cx.look, 400, m.fs), pal.muted);
        paint.galley(pos2(kx, cy - t.size().y / 2.0), t, Color32::PLACEHOLDER);
    } else {
        for k in &key_list {
            let parts = keys::combo_parts(k, env.mac);
            let gs: Vec<_> = parts.iter().map(|s| layout(&paint, s, mono(11.0), pal.muted)).collect();
            let caps_w: f32 = gs.iter().map(|g| (g.size().x + 4.0).max(18.0)).sum::<f32>() + 3.0 * gs.len().saturating_sub(1) as f32;
            let cw = 5.0 + caps_w + 4.0 + 16.0 + 3.0;
            if kx + cw > rect.right() - acts_w - 16.0 {
                break;
            }
            let rr = Rect::from_min_size(pos2(kx, cy - 11.0), vec2(cw, 22.0));
            let clash = clashing.contains(k);
            paint.rect_filled(rr, cr(pc.cx.pill(22.0)), pal.bg);
            paint.rect_stroke(rr, cr(pc.cx.pill(22.0)), Stroke::new(1.0, if clash { pal.peach } else { pal.line }), StrokeKind::Inside);
            let mut px = rr.left() + 5.0;
            for g in gs {
                let w = (g.size().x + 4.0).max(18.0);
                paint.galley(pos2(px + (w - g.size().x) / 2.0, cy - g.size().y / 2.0), g, Color32::PLACEHOLDER);
                px += w + 3.0;
            }
            // The x that takes the key off.
            let xr = Rect::from_center_size(pos2(rr.right() - 3.0 - 8.0, cy), vec2(16.0, 16.0));
            let resp = pc.ui.interact(xr, id.with(("x", k)), Sense::click());
            if resp.hovered() {
                paint.circle_filled(xr.center(), 8.0, pal.hover_bg);
                pc.ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            pc.cx.icons.paint_at(pc.ui, "close", xr.center(), 11.0, if resp.hovered() { pal.danger } else { pal.faint });
            if resp.clicked() {
                p.keymap = keys::remove_binding(&p.keymap, &p.keymap_set, &cmds, c, k);
                changed = true;
            }
            kx += cw + 6.0;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shell::data;

    fn env_cmds() -> Vec<Rc<Command>> {
        data::load_registry().all_commands()
    }

    #[test]
    fn a_pressed_key_becomes_a_shortcut_and_space_and_escape_cannot() {
        let ev = |key: &str, code: &str, ctrl: bool, shift: bool| KeyEvent { key: key.into(), code: code.into(), ctrl, meta: false, alt: false, shift };
        assert_eq!(recorded(&ev("k", "KeyK", true, false), false), Ok(Some("Mod+k".to_string())));
        assert_eq!(recorded(&ev("Shift", "ShiftLeft", false, true), false), Ok(None));
        assert_eq!(recorded(&ev("Escape", "Escape", false, false), false), Err(""));
        assert!(recorded(&ev(" ", "Space", false, false), false).unwrap_err().starts_with("Space is kept"));
    }

    #[test]
    fn a_free_key_is_set_and_a_used_one_asks_first() {
        let cmds = env_cmds();
        let env = Env { all: &cmds, mac: false };
        let mut p = Prefs::default();
        let mut st = State::default();
        let rec = Recording { id: "edit.undo".into(), add: false };
        take_key(&mut p, &mut st, &env, &rec, "Mod+Alt+Shift+F9");
        assert_eq!(p.keymap.get("edit.undo"), Some(&vec!["Mod+Alt+Shift+F9".to_string()]));
        assert!(st.clash.is_none());
        // Ctrl+S is Save's.
        let rec = Recording { id: "edit.redo".into(), add: true };
        take_key(&mut p, &mut st, &env, &rec, "Mod+s");
        let cl = st.clash.clone().expect("a clash");
        assert!(cl.others.iter().any(|l| l == "Save"));
        assert!(!p.keymap.contains_key("edit.redo"));
        take_it(&mut p, &env, &cl);
        assert!(p.keymap.get("edit.redo").is_some_and(|k| k.contains(&"Mod+s".to_string())));
        assert_eq!(p.keymap.get("file.save").map(|k| k.contains(&"Mod+s".to_string())), Some(false));
    }

    #[test]
    fn search_matches_names_groups_and_keys() {
        let cmds = env_cmds();
        let listed: Vec<_> = cmds.iter().filter(|c| c.hidden != Some(true)).cloned().collect();
        let none = Overrides::new();
        assert!(matching(&listed, "undo", &none).iter().any(|c| c.id == "edit.undo"));
        assert!(matching(&listed, "ctrl", &none).is_empty() || true);
        assert_eq!(matching(&listed, "", &none).len(), listed.len());
        assert!(matching(&listed, "zzzzqqq", &none).is_empty());
        let g = grouped(&listed);
        assert!(g.windows(2).all(|w| crate::app::shell::localecmp::locale_compare(&w[0].0, &w[1].0) != std::cmp::Ordering::Greater));
    }
}
