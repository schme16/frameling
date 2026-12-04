//! Preferences > Plugins (`src/plugins/PluginsPage.tsx`) and Preferences > Features (`src/features/FeaturesPage.tsx`): what is installed, what each
//! may do, on and off, remove, and install new ones; and the optional parts of Frameling, each with a switch.

use egui::{pos2, vec2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui};

use super::page::PageCx;
use super::plugins_link::{DoorAct, DoorLink, FeatureAct, PluginAct, PluginRow, PluginsLink};
use super::widgets::{self, cr, Btn, Change, Control, Cx};
use crate::app::files::ui;
use crate::app::shell::theme::font;

/// One line of small words, wrapped to the card.
fn small(ui: &mut Ui, cx: &Cx, text: &str, color: Color32, width: f32) {
    let m = cx.look.metrics();
    let g = ui.painter().layout_job(egui::text::LayoutJob::simple(text.to_string(), font(cx.look, 400, m.fs_small), color, width));
    let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
}

/// The chips that say what a plugin may do (`.plugin-perm`): a pill with a line round it, one with the internet in peach, one it was refused struck out.
fn chips(ui: &mut Ui, cx: &Cx, items: &[(String, bool, bool)], width: f32) {
    let f = font(cx.look, 700, 11.0);
    let mut placed: Vec<(Rect, usize, std::sync::Arc<egui::Galley>)> = Vec::new();
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let h = 20.0;
    for (i, (text, denied, _)) in items.iter().enumerate() {
        let g = ui.painter().layout_no_wrap(text.clone(), f.clone(), if *denied { cx.pal.faint } else { cx.pal.text });
        let w = g.size().x + 18.0;
        if x > 0.0 && x + w > width {
            x = 0.0;
            y += h + 6.0;
        }
        placed.push((Rect::from_min_size(pos2(x, y), vec2(w, h)), i, g));
        x += w + 6.0;
    }
    let (area, _) = ui.allocate_exact_size(vec2(width, y + h), Sense::hover());
    for (r, i, g) in placed {
        let r = r.translate(area.min.to_vec2());
        let (_, denied, net) = items[i];
        let line = if net { cx.pal.peach } else { cx.pal.line_soft };
        ui.painter().rect_stroke(r, cr(cx.pill(r.height())), Stroke::new(1.0, line), StrokeKind::Inside);
        let at = pos2(r.left() + 9.0, r.center().y - g.size().y / 2.0);
        ui.painter().galley(at, g.clone(), Color32::PLACEHOLDER);
        if denied {
            let y = r.center().y;
            ui.painter().line_segment([pos2(r.left() + 9.0, y), pos2(r.right() - 9.0, y)], Stroke::new(1.0, cx.pal.faint));
        }
    }
}

/// A switch with words beside it (`.plugin-power`): what the power is, and whether it is allowed.
fn power_row(ui: &mut Ui, cx: &mut Cx, id: Id, name: &str, label: &str, said: &str, on: bool, width: f32) -> Option<bool> {
    let m = cx.look.metrics();
    let sw = Rect::from_min_size(ui.cursor().min, vec2(widgets::SWITCH_W, widgets::SWITCH_H));
    let words_w = width - widgets::SWITCH_W - 8.0;
    let line = format!("{label}  {said}");
    let g = ui.painter().layout_job(egui::text::LayoutJob::simple(line, font(cx.look, 400, m.fs_small), cx.pal.faint, words_w));
    let h = g.size().y.max(widgets::SWITCH_H);
    let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let sw = Rect::from_min_size(r.min + vec2(0.0, (h - widgets::SWITCH_H) / 2.0), sw.size());
    let flipped = match widgets::control(ui, cx, id, sw, &Control::Switch { on }, true) {
        Some(Change::Switch(v)) => Some(v),
        _ => None,
    };
    // The label in the strong weight, then what it says in the faint one, on the same lines.
    let strong = ui.painter().layout_no_wrap(label.to_string(), font(cx.look, 700, m.fs_small), cx.pal.text);
    let at = pos2(sw.right() + 8.0, r.top() + (h - strong.size().y) / 2.0);
    let lead = strong.size().x + 8.0;
    ui.painter().galley(at, strong, Color32::PLACEHOLDER);
    let rest = ui.painter().layout_job(egui::text::LayoutJob::simple(said.to_string(), font(cx.look, 400, m.fs_small), cx.pal.faint, (words_w - lead).max(40.0)));
    ui.painter().galley(pos2(at.x + lead, at.y), rest, Color32::PLACEHOLDER);
    let _ = (name, g);
    flipped
}

/// One plugin as a card (`.plugin-item`): its name and switch, what it is, what it may do, and what went wrong.
fn card(pc: &mut PageCx, p: &PluginRow, link: &mut PluginsLink) {
    let (pal, look) = (pc.cx.pal.clone(), pc.cx.look);
    let m = look.metrics();
    let width = pc.ui.available_width();
    let inner = width - 26.0;
    let net = fl_plugins::manifest::Permission::Network;
    let fill = if p.enabled { pal.raised } else { pal.panel_2 };
    let resp = egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, pal.line)).corner_radius(cr(m.radius)).inner_margin(egui::Margin { left: 12, right: 12, top: 10, bottom: 10 }).show(pc.ui, |ui| {
        ui.set_width(inner);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        // The head: the icon, the name, the version and how it is doing, then the switch and the bin.
        let (head, _) = ui.allocate_exact_size(vec2(inner, 28.0), Sense::hover());
        pc.cx.icons.paint_at(ui, "plugin", pos2(head.left() + 9.0, head.center().y), 18.0, pal.text);
        let g = ui.painter().layout_no_wrap(p.name.clone(), font(look, 800, m.fs), pal.text);
        let name_at = pos2(head.left() + 26.0, head.center().y - g.size().y / 2.0);
        let mut x = name_at.x + g.size().x + 8.0;
        ui.painter().galley(name_at, g, Color32::PLACEHOLDER);
        let put = |ui: &mut Ui, text: &str, on: bool, x: &mut f32| {
            let tg = ui.painter().layout_no_wrap(text.to_string(), font(look, 700, 11.0), if on { pal.chosen_fg } else { pal.muted });
            let r = Rect::from_min_size(pos2(*x, head.center().y - (tg.size().y + 2.0) / 2.0), vec2(tg.size().x + 16.0, tg.size().y + 2.0));
            ui.painter().rect_filled(r, cr(pc.cx.pill(r.height())), if on { pal.chosen_bg } else { pal.panel_2 });
            ui.painter().galley(pos2(r.left() + 8.0, r.center().y - tg.size().y / 2.0), tg, Color32::PLACEHOLDER);
            *x += r.width() + 8.0;
        };
        put(ui, &p.version, false, &mut x);
        if p.enabled {
            put(ui, p.status, p.status == "On", &mut x);
        }
        let bin = Rect::from_center_size(pos2(head.right() - 14.0, head.center().y), vec2(28.0, 28.0));
        let bin_resp = ui.interact(bin, pc.salt.with(("plugin-bin", &p.id)), Sense::click());
        if bin_resp.hovered() {
            ui.painter().rect_filled(bin, cr(m.radius_small), pal.hover_bg);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        pc.cx.icons.paint_at(ui, "trash", bin.center(), 16.0, pal.muted);
        let bin_resp = bin_resp.on_hover_text(format!("Remove {}", p.name));
        if bin_resp.clicked() {
            link.acts.push(PluginAct::Remove(p.id.clone()));
        }
        let sw = Rect::from_center_size(pos2(bin.left() - 8.0 - widgets::SWITCH_W / 2.0, head.center().y), vec2(widgets::SWITCH_W, widgets::SWITCH_H));
        if let Some(Change::Switch(on)) = widgets::control(ui, pc.cx, pc.salt.with(("plugin-on", &p.id)), sw, &Control::Switch { on: p.enabled }, true) {
            link.acts.push(PluginAct::Enable(p.id.clone(), on));
        }
        if !p.description.is_empty() {
            ui::gap(ui, 6.0);
            small(ui, pc.cx, &p.description, pal.muted, inner);
        }
        if !p.author.is_empty() {
            ui::gap(ui, 6.0);
            small(ui, pc.cx, &format!("By {}", p.author), pal.faint, inner);
        }
        if let Some((_, allowed, _)) = p.powers.iter().find(|(perm, _, _)| *perm == net) {
            ui::gap(ui, 6.0);
            let said = if *allowed { format!("Allowed: {}", p.sites.join(", ")) } else { "Off".to_string() };
            if let Some(v) = power_row(ui, pc.cx, pc.salt.with(("plugin-net", &p.id)), &p.name, "Use the internet", &said, *allowed, inner) {
                link.acts.push(PluginAct::Power(p.id.clone(), net, v));
            }
        }
        // What it may do, in chips; the powers that need a yes of their own have a switch each.
        ui::gap(ui, 8.0);
        let plain: Vec<(String, bool, bool)> = p.powers.iter().filter(|(perm, _, switch)| !*switch && *perm != net).map(|(perm, ok, _)| (if *ok { perm.label().to_string() } else { format!("{} (not allowed)", perm.label()) }, !*ok, false)).collect();
        if p.powers.is_empty() {
            chips(ui, pc.cx, &[("Commands only".to_string(), false, false)], inner);
        } else if !plain.is_empty() {
            chips(ui, pc.cx, &plain, inner);
        }
        let switches: Vec<&(fl_plugins::manifest::Permission, bool, bool)> = p.powers.iter().filter(|(_, _, switch)| *switch).collect();
        for (perm, allowed, _) in &switches {
            ui::gap(ui, 6.0);
            let said = if *allowed { "Allowed" } else { "Off: the parts that need it do not run" };
            if let Some(v) = power_row(ui, pc.cx, pc.salt.with(("plugin-power", &p.id, perm.as_str())), &p.name, perm.label(), said, *allowed, inner) {
                link.acts.push(PluginAct::Power(p.id.clone(), *perm, v));
            }
        }
        if !switches.is_empty() {
            if let Some(v) = &p.granted_for {
                ui::gap(ui, 6.0);
                small(ui, pc.cx, &format!("Allowed for version {v}. A newer version that asks for more will ask again."), pal.faint, inner);
            }
        }
        if let Some(d) = &p.diag {
            ui::gap(ui, 6.0);
            small(ui, pc.cx, d, pal.faint, inner);
        }
        if let Some(problem) = &p.problem {
            ui::gap(ui, 8.0);
            let (r, _) = ui.allocate_exact_size(vec2(inner, 18.0), Sense::hover());
            pc.cx.icons.paint_at(ui, "warning", pos2(r.left() + 7.0, r.center().y), 14.0, pal.danger);
            let g = ui.painter().layout_job(egui::text::LayoutJob::simple(problem.clone(), font(look, 400, m.fs_small), pal.danger, inner - 22.0));
            ui.painter().galley(pos2(r.left() + 22.0, r.top()), g, Color32::PLACEHOLDER);
            ui.allocate_space(vec2(0.0, 0.0));
        }
    });
    pc.mark(&p.name, resp.response.rect);
    ui::gap(pc.ui, 10.0);
}

pub fn show(pc: &mut PageCx, link: &mut PluginsLink) {
    let (pal, look) = (pc.cx.pal.clone(), pc.cx.look);
    let m = look.metrics();
    let width = pc.ui.available_width();
    pc.title("Plugins");
    pc.intro("Plugins add commands, ways to export, panels and, if you allow it, tools, shapes and guides on your canvas. Each one runs in its own sandbox, away from your files, and can only do what you allowed. Each power has its own switch below.");
    // The actions: install, the folder ones, a way back to the explanation.
    let (row, _) = pc.ui.allocate_exact_size(vec2(width, m.control_h + 16.0), Sense::hover());
    let mut x = row.left();
    let y = row.top() + 8.0;
    let put = |pc: &mut PageCx, label: &str, icon: Option<&'static str>, kind: u8, key: &str, said: Option<&str>, x: &mut f32| -> bool {
        let mut b = Btn::new(label);
        b.icon = icon;
        b.primary = kind == 0;
        b.quiet = kind == 2;
        let sz = widgets::btn_size(pc.ui, pc.cx, &b);
        let r = Rect::from_min_size(pos2(*x, y), sz);
        if let Some(s) = said {
            pc.mark(s, r);
        }
        *x += sz.x + 8.0;
        widgets::button(pc.ui, pc.cx, pc.salt.with(key), r, &b, true)
    };
    if put(pc, "Install from file...", Some("plus"), 0, "plugins.install", Some("Install from file"), &mut x) {
        link.acts.push(PluginAct::Install);
    }
    if put(pc, "Install from folder...", Some("folder"), 1, "plugins.folder", Some("Install from folder"), &mut x) {
        link.acts.push(PluginAct::InstallFolder);
    }
    if put(pc, "Show plugins folder", None, 2, "plugins.show", None, &mut x) {
        link.acts.push(PluginAct::ShowFolder);
    }
    // "How plugins work" at the right-hand end.
    let hb = {
        let mut b = Btn::new("How plugins work");
        b.icon = Some("help");
        b.quiet = true;
        b
    };
    let sz = widgets::btn_size(pc.ui, pc.cx, &hb);
    let hr = Rect::from_min_size(pos2(row.right() - sz.x, y), sz);
    if widgets::button(pc.ui, pc.cx, pc.salt.with("plugins.help"), hr, &hb, true) {
        link.acts.push(PluginAct::Help);
    }
    small(pc.ui, pc.cx, "Want to see how much memory and time your plugins use? Plugin measuring is in Preferences, Diagnostics.", pal.faint, width);
    ui::gap(pc.ui, 12.0);
    if link.rows.is_empty() {
        ui::gap(pc.ui, 6.0);
        pc.ui.label(egui::RichText::new("No plugins yet. A plugin is a .zip file with a manifest.json and one script inside. Pick \"Install from file...\" to add one.").color(pal.muted).font(font(look, 400, m.fs)));
        pc.said.push("No plugins yet".into());
        ui::gap(pc.ui, 12.0);
    }
    // The search finds the cards by what they say about what a plugin may do.
    pc.said.push("What a plugin may do".into());
    let rows = link.rows.clone();
    for p in &rows {
        card(pc, p, link);
    }
    remote_door(pc, link);
}

/// The remote door's rows (`src/remotedoor/PrefsRow.tsx`): the switch, the address, the key, the port and what it has done. They show what the door
/// itself says (`link.door`, filled each frame) and leave what was done in `link.door_acts`, so they and the door's own window are one thing.
fn remote_door(pc: &mut PageCx, link: &mut PluginsLink) {
    let d = link.door.clone();
    pc.group("Remote door");
    pc.intro("Lets another program on this computer drive Frameling, for testing and automation. Off every time Frameling starts, and nothing listens until you switch it on.");
    let line = if d.running {
        if d.moved { format!("Open, on this computer only, on port {}.", d.port) } else { "Open, on this computer only. Programs that have the key can drive Frameling.".to_string() }
    } else {
        match d.problem {
            Some("port-busy") => format!("Off. Port {} is taken by another program. Pick another below.", d.port),
            Some(_) => "Off. It could not start. Try another port below.".to_string(),
            None => "Off. Nothing is listening on this computer.".to_string(),
        }
    };
    if let Some(Change::Switch(on)) = pc.row("remote.switch", "Let another program drive Frameling", Some(&line), Some(Control::Switch { on: d.running }), None) {
        link.door_acts.push(DoorAct::Switch(on));
    }
    let addr = if d.running { d.address.clone() } else { format!("http://127.0.0.1:{}", d.port) };
    let copy = Control::Field { text: addr, width: 210.0, edit: false, buttons: vec![{
        let mut b = Btn::new("Copy").small().quiet();
        b.enabled = d.running;
        b
    }] };
    if let Some(Change::Button(_)) = pc.row("remote.address", "Address", Some("Where a program sends its requests."), Some(copy), None) {
        link.door_acts.push(DoorAct::CopyAddress);
    }
    let key_hint = if d.safe { "Stream-safe mode is on, so the key stays hidden. You can still copy it." } else { "Hidden until you press Show. Every request has to carry it." };
    let shown = d.key.is_some() && !d.safe;
    let mut show = if shown { Btn::new("Hide").icon("eye-off").small().quiet() } else { Btn::new("Show").icon("eye").small().quiet() };
    show.enabled = !d.safe;
    let key = Control::Field { text: if shown { d.key.clone().unwrap_or_default() } else { "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}".to_string() }, width: if shown { 290.0 } else { 110.0 }, edit: false, buttons: vec![show, Btn::new("Copy").small().quiet(), Btn::new("Make a new one").small().quiet()] };
    if let Some(Change::Button(i)) = pc.row("remote.key", "Key (token)", Some(key_hint), Some(key), None) {
        link.door_acts.push(match i {
            0 => DoorAct::ToggleKey,
            1 => DoorAct::CopyKey,
            _ => DoorAct::Roll,
        });
    }
    let port = Control::Field { text: d.port_text.clone(), width: 90.0, edit: true, buttons: vec![Btn::new("Use this port").small().quiet()] };
    match pc.row("remote.port", "Port", Some("If another program has it, the door stays off and says so. Used the next time you switch it on."), Some(port), None) {
        Some(Change::Field(t)) => link.door_acts.push(DoorAct::Port(t)),
        Some(Change::Button(_)) => link.door_acts.push(DoorAct::UsePort),
        _ => {}
    }
    pc.row("remote.log", "What the remote door has done", Some("Each change a program made, and when. Kept only while Frameling is open, and never sent anywhere. Just looking is not listed."), None, None);
    door_log(pc, &d);
    if let Some(Change::Button(_)) = pc.row("remote.help", "How the remote door works", None, Some(Control::Buttons(vec![Btn::new("How the remote door works").icon("help").small().quiet()])), None) {
        link.door_acts.push(DoorAct::Help);
    }
}

/// The list under the log row: when, what, how it went, newest first (`.rd-log`).
fn door_log(pc: &mut PageCx, d: &DoorLink) {
    let (pal, look) = (pc.cx.pal.clone(), pc.cx.look);
    let m = look.metrics();
    if d.log.is_empty() {
        small(pc.ui, pc.cx, "Nothing has been driven yet.", pal.faint, pc.ui.available_width());
        ui::gap(pc.ui, 8.0);
        return;
    }
    let w = pc.ui.available_width();
    for e in d.log.iter().take(12) {
        let (out, col) = match e.outcome {
            "done" => ("done", pal.muted),
            "refused" => ("not now", pal.text),
            _ => ("did not work", pal.text),
        };
        let what = match &e.note {
            Some(n) => format!("{}  {}", e.what, n),
            None => e.what.clone(),
        };
        let p = pc.ui.painter().clone();
        let tg = p.layout_no_wrap(e.at.clone(), font(look, 400, m.fs_small), pal.faint);
        let og = p.layout_no_wrap(out.to_string(), font(look, if e.outcome == "done" { 400 } else { 700 }, m.fs_small), col);
        let wg = p.layout_job(egui::text::LayoutJob::simple(what, font(look, 400, m.fs_small), pal.text, (w - 70.0 - og.size().x - 16.0).max(40.0)));
        let h = wg.size().y.max(og.size().y) + 8.0;
        let (r, _) = pc.ui.allocate_exact_size(vec2(w, h), Sense::hover());
        p.line_segment([pos2(r.left(), r.top()), pos2(r.right(), r.top())], Stroke::new(1.0, pal.line));
        p.galley(pos2(r.left(), r.top() + 4.0), tg, Color32::PLACEHOLDER);
        p.galley(pos2(r.left() + 70.0, r.top() + 4.0), wg, Color32::PLACEHOLDER);
        p.galley(pos2(r.right() - og.size().x, r.top() + 4.0), og, Color32::PLACEHOLDER);
    }
    ui::gap(pc.ui, 8.0);
}

pub fn show_features(pc: &mut PageCx, link: &mut PluginsLink) {
    pc.title("Features");
    pc.intro("Turn off the parts of Frameling you do not use, to keep things simple. Your drawings keep all their data either way, and a feature can come back whenever you like.");
    pc.group("Turn parts of Frameling on or off");
    // Before the app has filled them in, the list is the one the TypeScript lists, all on.
    let rows: Vec<super::plugins_link::FeatureRow> = if link.features.is_empty() {
        super::index::tables().features.iter().map(|f| super::plugins_link::FeatureRow { id: f.id.clone(), name: f.name.clone(), about: f.about.clone(), on: true }).collect()
    } else {
        link.features.clone()
    };
    for f in rows.iter().filter(|f| !f.id.starts_with("stream-") && f.id != "quill-reacts" && f.id != "prompt-jar") {
        if let Some(Change::Switch(on)) = pc.row(&format!("feature.{}", f.id), &f.name, Some(&f.about), Some(Control::Switch { on: f.on }), None) {
            link.feature_acts.push(FeatureAct::Set(f.id.clone(), on));
        }
    }
    if let Some(said) = link.feature_said.clone() {
        pc.intro(&said);
    }
    if rows.iter().any(|f| !f.on) {
        if let Some(Change::Button(_)) = pc.row("features.allon", "Turn everything back on", None, Some(Control::Buttons(vec![Btn::new("Turn everything back on")])), None) {
            link.feature_acts.push(FeatureAct::AllOn);
        }
    }
    pc.intro("If you open a drawing that uses a feature that is off, Frameling asks if you want it back. If you say no, nothing is lost.");
    if let Some(Change::Button(_)) = pc.row("features.help", "How features work", None, Some(Control::Buttons(vec![Btn::new("How features work").icon("help").quiet()])), None) {
        link.feature_acts.push(FeatureAct::Help);
    }
}
