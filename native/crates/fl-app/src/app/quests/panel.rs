//! The Quests panel (`QuestsPanel.tsx`): every quest with its badge, whether it is open yet, and where you were up to.

use super::catalogue::{catalogue, group_quests, is_unlocked, quest_by_id};
use super::runtime::{Cmd, QState};
use super::ui::medal;
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::files::quill::{Qx, says};
use crate::app::mascot::{lines, scripts, stage};
use crate::app::prefs::widgets::{Btn, Cx, btn_size, button, cr};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::layout;
use egui::{Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::cell::RefCell;
use std::rc::Rc;

pub struct QuestsPanel {
    st: Rc<RefCell<QState>>,
    height: f32,
}

impl QuestsPanel {
    pub fn new(st: Rc<RefCell<QState>>) -> QuestsPanel {
        QuestsPanel { st, height: 0.0 }
    }
}

fn wrap(p: &egui::Painter, text: &str, f: egui::FontId, color: Color32, width: f32, lh: f32) -> std::sync::Arc<egui::Galley> {
    let mut j = egui::text::LayoutJob::simple(text.to_string(), f, color, width);
    for s in &mut j.sections {
        s.format.line_height = Some(lh);
    }
    p.layout_job(j)
}

impl Panel for QuestsPanel {
    fn id(&self) -> &str {
        "quests"
    }
    fn title(&self) -> &str {
        "Quests"
    }
    fn icon(&self) -> &str {
        "quest"
    }

    fn section_height(&self) -> Option<f32> {
        (self.height > 0.0).then_some(self.height)
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let (pal, look) = (cx.pal.clone(), cx.look);
        let m = look.metrics();
        let ctx = ui.ctx().clone();
        let mut st = self.st.borrow_mut();
        st.quill.ensure(&ctx);
        let on = cx.shell.prefs.show_quill;
        let mut c = Cx { pal: &pal, look, icons: cx.shell.icons_mut() };
        let progress = st.progress().clone();
        let list: Vec<_> = catalogue().quests.iter().filter(|q| q.features.iter().all(|f| !f.starts_with("stream-"))).collect();
        let earned = list.iter().filter(|q| q.badge.as_ref().is_some_and(|b| progress.badges.contains(&b.id))).count();
        let total = list.iter().filter(|q| q.badge.is_some()).count();
        let all_done = !list.is_empty() && list.iter().all(|q| progress.completed.contains(&q.id));
        let mut cmds: Vec<Cmd> = Vec::new();
        let width = ui.available_width() - 24.0;
        let mut h_used = 0.0;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                let p = ui.painter().clone();
                let head = layout(&p, "Quests", font(look, 700, m.fs), pal.text);
                let count = layout(&p, &format!("{earned} of {total} badges"), font(look, 400, m.fs_small), pal.muted);
                let (r, _) = ui.allocate_exact_size(vec2(width, head.size().y.max(count.size().y)), Sense::hover());
                p.galley(r.left_top(), head.clone(), Color32::PLACEHOLDER);
                p.galley(pos2(r.right() - count.size().x, r.bottom() - count.size().y), count, Color32::PLACEHOLDER);
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    if progress.active.is_some() || progress.paused.is_some() {
                        let g = wrap(ui.painter(), "Short lessons that teach by doing. Each one earns a badge.", font(look, 400, m.fs_small), pal.muted, width, m.fs_small * 1.45);
                        let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                        ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
                    } else if on {
                        stage::want(&ctx, "panel", "");
                        let here = stage::holds(&ctx, "panel", "");
                        let words = lines::line(if all_done { "quests.panel.allDone" } else { "quests.panel.intro" }, &[]);
                        let beats = if all_done { vec![crate::app::mascot::timing::Beat::new("cheer"), crate::app::mascot::timing::Beat::new("idle")] } else { scripts::one("idle") };
                        let qx = Qx { on, here, q: &st.quill };
                        says(ui, &c, &qx, width, &words, &beats, 48.0, 400);
                    } else if all_done {
                        let g = wrap(ui.painter(), "All quests done. You can do any of them again.", font(look, 400, m.fs_small), pal.muted, width, m.fs_small * 1.45);
                        let (r, _) = ui.allocate_exact_size(g.size(), Sense::hover());
                        ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
                    }
                    for g in group_quests(&list, &progress.completed) {
                        ui.add_space(10.0);
                        let p = ui.painter().clone();
                        let t = layout(&p, g.title, font(look, 600, m.fs_small), pal.muted);
                        let n = layout(&p, &format!("{}/{}", g.done, g.quests.len()), font(look, 400, m.fs_small), pal.muted);
                        let (r, _) = ui.allocate_exact_size(vec2(width, t.size().y), Sense::hover());
                        p.galley(r.left_top(), t, Color32::PLACEHOLDER);
                        p.galley(pos2(r.right() - n.size().x, r.top()), n, Color32::PLACEHOLDER);
                        for q in g.quests {
                            ui.add_space(8.0);
                            let done = progress.completed.contains(&q.id);
                            let playing = progress.active.as_deref() == Some(q.id.as_str());
                            let paused = progress.paused.as_ref().is_some_and(|x| x.id == q.id);
                            let open = is_unlocked(q, &progress);
                            let needs: Vec<String> = q.requires.iter().filter(|id| !progress.completed.contains(*id)).map(|id| quest_by_id(id).map(|x| x.title.clone()).unwrap_or_else(|| id.clone())).collect();
                            let steps = q.steps.len();
                            let step_no = if playing { progress.step } else if paused { progress.paused.as_ref().map(|x| x.step).unwrap_or(0) } else { 0 };
                            let status = if playing {
                                format!("Step {} of {}, in progress", step_no + 1, steps)
                            } else if paused {
                                format!("Put down at step {} of {}", step_no + 1, steps)
                            } else if !open && !done {
                                format!("Locked. Do \"{}\" first.", needs.first().cloned().unwrap_or_default())
                            } else if done {
                                format!("Done. Badge: {}", q.badge.as_ref().map(|b| b.name.as_str()).unwrap_or("none"))
                            } else {
                                format!("About {} minute{}, {} steps", q.minutes, if q.minutes == 1 { "" } else { "s" }, steps)
                            };
                            // The card: its medal (or icon), then the name, the summary, where you are and what to press.
                            let body_w = width - 20.0 - 42.0 - 10.0;
                            let name = layout(&p, &q.title, font(look, 700, m.fs), pal.text);
                            let sum = wrap(&p, &q.summary, font(look, 400, m.fs_small), pal.muted, body_w, m.fs_small * 1.4);
                            let stat = wrap(&p, &status, font(look, 400, 11.5), pal.faint, body_w, 11.5 * 1.35);
                            let mut btns: Vec<(Btn, Cmd)> = Vec::new();
                            if paused {
                                let mut b = Btn::new("Continue").small();
                                b.primary = true;
                                btns.push((b, Cmd::Resume));
                            }
                            if !playing && !paused {
                                let mut b = Btn::new(if done { "Do it again" } else if open { "Start" } else { "Try it anyway" }).small();
                                b.primary = open && !done;
                                btns.push((b, Cmd::Play(q.id.clone())));
                            }
                            if paused {
                                btns.push((Btn::new("Start over").small().quiet(), Cmd::Play(q.id.clone())));
                            }
                            if playing {
                                btns.push((Btn::new("Put it down").small(), Cmd::Stop));
                            }
                            let h = 10.0 + name.size().y + 3.0 + sum.size().y + 3.0 + stat.size().y + 4.0 + 24.0 + 10.0;
                            let (r, _) = ui.allocate_exact_size(vec2(width, h.max(42.0 + 20.0)), Sense::hover());
                            let locked = !open && !done;
                            p.rect_filled(r, cr(m.radius), pal.panel_2);
                            if locked {
                                // A dashed edge, drawn as short strokes.
                                dashed(&p, r, pal.line_soft);
                            } else {
                                p.rect_stroke(r, cr(m.radius), Stroke::new(1.0, pal.line_soft), StrokeKind::Inside);
                            }
                            let mc = r.left_top() + vec2(10.0, 10.0);
                            match &q.badge {
                                Some(b) => medal(&mut c, ui, mc, 42.0, b, progress.badges.contains(&b.id)),
                                None => c.icons.paint_at(ui, &q.icon, mc + vec2(21.0, 21.0), 22.0, pal.muted),
                            }
                            let bx = r.left() + 10.0 + 42.0 + 10.0;
                            let mut y = r.top() + 10.0;
                            p.galley(pos2(bx, y), name.clone(), Color32::PLACEHOLDER);
                            y += name.size().y + 3.0;
                            p.galley(pos2(bx, y), sum.clone(), Color32::PLACEHOLDER);
                            y += sum.size().y + 3.0;
                            p.galley(pos2(bx, y), stat.clone(), Color32::PLACEHOLDER);
                            y += stat.size().y + 4.0;
                            let mut x = bx;
                            for (i, (b, cmd)) in btns.iter().enumerate() {
                                let sz = btn_size(ui, &c, b);
                                if button(ui, &mut c, Id::unique(("quest-panel-btn", &q.id, i)), Rect::from_min_size(pos2(x, y), sz), b, true) {
                                    cmds.push(cmd.clone());
                                }
                                x += sz.x + 6.0;
                            }
                        }
                    }
                    if !progress.completed.is_empty() || !progress.badges.is_empty() {
                        ui.add_space(10.0);
                        let b = Btn::new("Start the quests over").small().quiet();
                        let sz = btn_size(ui, &c, &b);
                        let (r, _) = ui.allocate_exact_size(sz, Sense::hover());
                        if button(ui, &mut c, Id::unique("quest-reset"), r, &b, true) {
                            cmds.push(Cmd::ResetAll);
                        }
                    }
                    ui.add_space(14.0);
                });
            });
            h_used = ui.min_rect().height();
        });
        self.height = h_used;
        st.cmds.extend(cmds);
    }
}

/// A rounded box with a dashed edge (a locked card).
fn dashed(p: &egui::Painter, r: Rect, col: Color32) {
    let s = Stroke::new(1.0, col);
    let (a, b) = (4.0, 3.0);
    let line = |from: egui::Pos2, to: egui::Pos2| {
        let len = (to - from).length();
        let dir = (to - from) / len.max(0.001);
        let mut t = 0.0;
        while t < len {
            p.line_segment([from + dir * t, from + dir * (t + a).min(len)], s);
            t += a + b;
        }
    };
    line(r.left_top(), r.right_top());
    line(r.right_top(), r.right_bottom());
    line(r.right_bottom(), r.left_bottom());
    line(r.left_bottom(), r.left_top());
}
