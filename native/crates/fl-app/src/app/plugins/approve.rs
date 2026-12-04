//! "Install this plugin?" (`src/plugins/ApproveDialog.tsx`): who made it, what it asks to do, and (for the powers that need a yes of their own, and
//! the internet) a separate switch for each, all off until the person turns them on. A plugin they refuse a power keeps running with that part
//! switched off.

use std::rc::Rc;

use egui::{vec2, Context, Id, Sense};
use fl_plugins::manager::Verb;
use fl_plugins::manifest::{elevated_in, Permission};

use super::Plugins;
use crate::app::files::ui::{self, Kind};
use crate::app::prefs::widgets::{self, Cx, Change, Control};
use crate::app::shell::Shell;

const W: f32 = 470.0;

enum Do {
    Cancel,
    Grant,
    Learn,
}

pub fn show(p: &Rc<Plugins>, ctx: &Context, shell: &mut Shell) {
    let (manifest, verb) = {
        let mgr = p.mgr.borrow();
        let Some(a) = &mgr.approval else {
            p.asking.borrow_mut().clear();
            return;
        };
        (a.manifest.clone(), a.verb)
    };
    let (pal, look) = (shell.palette().clone(), shell.look());
    let elevated = elevated_in(&manifest);
    let wants_net = manifest.has(Permission::Network);
    let asks: Vec<Permission> = manifest.permissions.iter().copied().filter(|x| *x != Permission::Network && !elevated.contains(x)).collect();
    let mut choices: Vec<Permission> = elevated.clone();
    if wants_net {
        choices.push(Permission::Network);
    }
    let mut act: Option<Do> = None;
    ui::raise(ctx, "plugin-approve");
    if ui::backdrop(ctx, &pal, "plugin-approve") || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        act = Some(Do::Cancel);
    }
    let mut on = p.asking.borrow().clone();
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    ui::window(ctx, &mut cx, "plugin-approve", W, true, |ui, cx| {
        let (pal, look) = (cx.pal.clone(), cx.look);
        let m = look.metrics();
        let inner = W - 44.0;
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
            ui.set_width(inner);
            ui::words(ui, &format!("{} plugin", verb.word()), 800, 17.0, pal.text, look, inner);
            ui::gap(ui, 12.0);
            ui::words(ui, &format!("{}  {}", manifest.name, manifest.version), 700, m.fs + 1.0, pal.text, look, inner);
            if !manifest.author.is_empty() {
                ui::words(ui, &format!("By {}", manifest.author), 400, m.fs - 1.0, pal.faint, look, inner);
            }
            if !manifest.description.is_empty() {
                ui::gap(ui, 6.0);
                ui::words(ui, &manifest.description, 400, m.fs, pal.text, look, inner);
            }
            ui::gap(ui, 12.0);
            let head = if !asks.is_empty() { "It asks to:" } else if !choices.is_empty() { "It also asks for:" } else { "It only adds commands. It asks for nothing else." };
            ui::words(ui, head, 700, m.fs, pal.text, look, inner);
            for perm in &asks {
                ui::gap(ui, 5.0);
                ui::words(ui, &format!("{}. {}", perm.label(), perm.detail()), 400, m.fs, pal.text, look, inner);
            }
            if !choices.is_empty() {
                ui::gap(ui, 10.0);
                ui::words(ui, "These are real powers. Switch on only what you want this plugin to have. It still works without them, with those parts left out. You can change your mind any time in Preferences, Plugins.", 700, m.fs - 1.0, pal.focus, look, inner);
                for perm in &choices {
                    ui::gap(ui, 10.0);
                    let flip = {
                        let (r, _) = ui.allocate_exact_size(vec2(inner, 0.0), Sense::hover());
                        let top = r.min;
                        let sw = egui::Rect::from_min_size(top + vec2(0.0, 2.0), vec2(widgets::SWITCH_W, widgets::SWITCH_H));
                        let id = Id::unique(("approve", perm.as_str()));
                        let is_on = on.contains(perm);
                        let flip = widgets::control(ui, cx, id, sw, &Control::Switch { on: is_on }, true);
                        ui.scope_builder(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(top + vec2(widgets::SWITCH_W + 12.0, 0.0), vec2(inner - widgets::SWITCH_W - 12.0, 400.0))), |ui| {
                            let w = inner - widgets::SWITCH_W - 12.0;
                            ui::words(ui, if *perm == Permission::Network { "Let it use the internet" } else { perm.label() }, 700, m.fs, pal.text, look, w);
                            ui::words(ui, perm.detail(), 400, m.fs - 1.0, pal.text, look, w);
                            let mut risk = String::new();
                            if *perm == Permission::Network {
                                risk.push_str(&format!("Only these sites: {}. ", manifest.network.join(", ")));
                            }
                            risk.push_str(perm.risk().unwrap_or(""));
                            ui::words(ui, &risk, 400, m.fs - 1.0, pal.faint, look, w);
                        });
                        flip
                    };
                    if let Some(Change::Switch(v)) = flip {
                        if v {
                            on.push(*perm);
                        } else {
                            on.retain(|x| x != perm);
                        }
                    }
                }
            }
            ui::gap(ui, 12.0);
            ui::words(ui, "Plugins run in a sandbox, away from your files and the rest of Frameling.", 400, m.fs - 1.0, pal.faint, look, inner);
            ui::gap(ui, 14.0);
            ui::line(ui, &pal, inner);
            ui::gap(ui, 10.0);
        });
        egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 0, bottom: 16 }).show(ui, |ui| {
            ui.set_width(inner);
            ui.horizontal(|ui| {
                if ui::btn_icon(ui, cx, Id::unique("approve-learn"), "help", "Learn more", Kind::Quiet) {
                    act = Some(Do::Learn);
                }
                ui::right_aligned(ui, inner - 120.0, 34.0, |ui| {
                    let label = if choices.is_empty() { verb.word().to_string() } else if on.is_empty() { format!("{} without them", verb.word()) } else { format!("{} and allow", verb.word()) };
                    if ui::btn_ring(ui, cx, Id::unique("approve-go"), &label, Kind::Primary) {
                        act = Some(Do::Grant);
                    }
                    ui.add_space(8.0);
                    if ui::btn(ui, cx, Id::unique("approve-cancel"), "Cancel", Kind::Plain, true) {
                        act = Some(Do::Cancel);
                    }
                });
            });
        });
    });
    *p.asking.borrow_mut() = on.clone();
    let _ = Verb::Install;
    match act {
        None => {}
        Some(Do::Learn) => p.hub.run_command("help.contents"),
        Some(Do::Cancel) => {
            p.mgr.borrow_mut().answer(None, &mut *p.host_mut());
            p.asking.borrow_mut().clear();
        }
        Some(Do::Grant) => {
            let net = on.contains(&Permission::Network);
            let chosen: Vec<Permission> = on.iter().copied().filter(|x| *x != Permission::Network).collect();
            p.mgr.borrow_mut().answer(Some((chosen, net)), &mut *p.host_mut());
            p.asking.borrow_mut().clear();
        }
    }
}
