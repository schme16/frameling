//! The remote door's window and pill (`src/remotedoor/PrefsRow.tsx`, `RemoteBadge.tsx`): the switch, the address, the key (never drawn on the
//! screen, only copied), the port, and the list of what other programs have driven. The pill sits at the top right while the door is open and
//! glows for a moment whenever a program uses it.

use super::door::{Door, Outcome};
use super::server::Problem;
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;
use egui::{vec2, Align2, Color32, Context, CornerRadius, Id, Key, Modifiers, Sense, Stroke, StrokeKind, Ui};

const W: f32 = 520.0;

/// The pill, and the window when it is open.
pub fn show(door: &mut Door, ctx: &Context, shell: &mut Shell) {
    if door.running() {
        pill(door, ctx, shell);
    }
    if !door.window_open {
        return;
    }
    let (pal, look) = (shell.palette().clone(), shell.look());
    ui::raise(ctx, "remote-door");
    if ui::backdrop(ctx, &pal, "remote-door") || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        door.window_open = false;
        door.confirm_roll = false;
        return;
    }
    let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
    ui::window(ctx, &mut cx, "remote-door", W, true, |ui, cx| body(ui, cx, door));
}

fn pill(door: &mut Door, ctx: &Context, shell: &Shell) {
    let (pal, look) = (shell.palette().clone(), shell.look());
    let glow = door.last_driven.is_some_and(|t| t.elapsed().as_millis() < 1400);
    if glow {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    egui::Area::new(Id::NULL.with("remote-pill")).anchor(Align2::RIGHT_TOP, vec2(-14.0, 8.0)).order(egui::Order::Foreground).show(ctx, |ui| {
        let m = look.metrics();
        let text = if glow { "Remote door: in use" } else { "Remote door on" };
        let g = ui.painter().layout_no_wrap(text.to_string(), crate::app::shell::theme::font(look, 700, m.fs_small), pal.chosen_fg);
        let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 26.0, 24.0), Sense::click());
        let fill = if glow { pal.rose } else { pal.chosen_bg };
        ui.painter().rect_filled(r, CornerRadius::same(12), fill);
        ui.painter().circle_filled(egui::pos2(r.left() + 11.0, r.center().y), 3.5, pal.chosen_fg);
        ui.painter().galley(egui::pos2(r.left() + 20.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
        crate::app::shell::pointer::hand(&resp);
        if resp.clicked() {
            door.window_open = true;
        }
    });
}

fn body(ui: &mut Ui, cx: &mut Cx, door: &mut Door) {
    let (pal, look) = (cx.pal.clone(), cx.look);
    let m = look.metrics();
    let inner = W - 44.0;
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 8 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::words(ui, "Remote door", 800, 17.0, pal.text, look, inner);
        ui::gap(ui, 6.0);
        ui::words(ui, "Let another program on this computer drive Frameling, for testing and automation. It is off until you switch it on, and every time Frameling starts. Only this computer can reach it, and every request needs the key.", 400, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 12.0);
        let running = door.running();
        if running {
            ui::words(ui, &format!("On, at {}", door.address()), 700, m.fs, pal.text, look, inner);
            if door.moved() {
                ui::words(ui, "The port you asked for was taken, so it moved to the next free one.", 400, m.fs_small, pal.muted, look, inner);
            }
        } else {
            ui::words(ui, "Off", 700, m.fs, pal.text, look, inner);
            if let Some(p) = door.problem {
                let why = if p == Problem::PortBusy { "That port is taken by another program. Pick another below." } else { "It could not open. Try again." };
                ui::words(ui, why, 400, m.fs_small, pal.rose, look, inner);
            }
        }
        ui::gap(ui, 10.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if ui::io_btn(ui, cx, Id::unique("remote-switch"), if running { "Switch off" } else { "Switch on" }, !running, false) {
                door.wants().borrow_mut().toggle = Some(!running);
            }
            if running {
                if ui::io_btn(ui, cx, Id::unique("remote-addr"), "Copy the address", false, false) {
                    door.wants().borrow_mut().copy_address = true;
                }
                if ui::io_btn(ui, cx, Id::unique("remote-key"), "Copy the key", false, false) {
                    door.wants().borrow_mut().copy_key = true;
                }
            }
        });
        ui::gap(ui, 10.0);
        ui::words(ui, "Port (1024 to 65535)", 600, m.fs_small, pal.muted, look, inner);
        ui::gap(ui, 4.0);
        let (r, _) = ui.allocate_exact_size(vec2(120.0, m.control_h + 2.0), Sense::hover());
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
        let mut text = door.port_text.clone();
        let resp = ui::input(&mut child, cx, Id::unique("remote-port"), &mut text, 120.0, "47231");
        if text != door.port_text {
            door.set_port(&text);
        }
        if !door.set_port_valid() {
            ui::words(ui, "That is not a port Frameling can use.", 400, m.fs_small, pal.rose, look, inner);
        } else if running {
            ui::words(ui, "A new port takes effect the next time you switch it on.", 400, m.fs_small, pal.muted, look, inner);
        }
        let _ = resp;
        ui::gap(ui, 10.0);
        if door.confirm_roll {
            ui::words(ui, "Make a new key? The old key stops working at once. Every program that drives Frameling needs the new one.", 600, m.fs_small, pal.text, look, inner);
            ui::gap(ui, 6.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui::io_btn(ui, cx, Id::unique("remote-roll-yes"), "Make a new key", true, false) {
                    door.roll();
                    door.confirm_roll = false;
                    door.says.push("Made a new key. Copy it with Copy the key.".into());
                }
                if ui::io_btn(ui, cx, Id::unique("remote-roll-no"), "Keep the old one", false, false) {
                    door.confirm_roll = false;
                }
            });
        } else if ui::io_btn(ui, cx, Id::unique("remote-roll"), "Make a new key...", false, false) {
            door.confirm_roll = true;
        }
        ui::gap(ui, 14.0);
        ui::words(ui, "What it has done", 700, m.fs, pal.text, look, inner);
        ui::gap(ui, 4.0);
        if door.log.is_empty() {
            ui::words(ui, "Nothing yet. This list is kept only while Frameling is open, and never sent anywhere.", 400, m.fs_small, pal.muted, look, inner);
        }
        for e in door.log.iter().take(8) {
            let (mark, col) = match e.outcome {
                Outcome::Done => ("done", pal.text),
                Outcome::Refused => ("refused", pal.rose),
                Outcome::Failed => ("failed", pal.rose),
            };
            let words = format!("{}  {}  ({}){}", e.at, e.what, mark, e.note.as_ref().map(|n| format!(": {n}")).unwrap_or_default());
            ui::words(ui, &words, 400, m.fs_small, col, look, inner);
        }
    });
    ui::line(ui, &pal, W);
    egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 12, bottom: 14 }).show(ui, |ui| {
        ui.set_width(inner);
        ui::right_aligned(ui, inner, 36.0, |ui| {
            if ui::io_btn(ui, cx, Id::unique("remote-close"), "Close", false, false) {
                door.window_open = false;
                door.confirm_roll = false;
            }
        });
    });
    let _ = (Stroke::NONE, StrokeKind::Inside);
}
