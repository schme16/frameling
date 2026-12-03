//! The Clip section of Properties (`ClipPanel.tsx`): how the clip you clicked on the timeline plays (which way, how often), in plain
//! words, so nobody has to find the right-click menu on a small chip. The edits are the same ones the clip's menu makes
//! (`set_clip_direction`, `set_clip_repeat`), so there is one set of rules.

use std::cell::RefCell;
use std::rc::Rc;

use egui::Ui;
use fl_doc::jv::{f, list, s_or_empty};
use fl_doc::tl::edit::Repeat;
use fl_doc::tl::{clip_direction_word, id_of};
use serde_json::Value;

use super::edit::Hub;
use super::grid_menus::{clip_plays, DIRECTIONS};
use super::TimelinePanel;
use crate::app::controls::{self, slider, Skin, SliderSpec};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::widgets::themed_scroll;

const PAD: f32 = 12.0;
/// The most a clip can repeat (`MAX_REPEAT`).
const MAX_REPEAT: f64 = 999.0;

/// How the repeat reads, in plain words (`repeatWords`).
pub fn repeat_words(direction: &str, plays: f64) -> String {
    let bounce = direction == "pingpong" || direction == "pingpong-reverse";
    if plays.is_infinite() {
        return "Forever".into();
    }
    let n = fl_geom::js::num_to_string(plays);
    match (bounce, plays as i64) {
        (false, 1) => "Once".into(),
        (false, _) => format!("{n} times"),
        (true, 1) => "There only".into(),
        (true, 2) => "There and back".into(),
        (true, 3) => "3 ways (there, back, there)".into(),
        (true, _) => format!("{n} ways"),
    }
}

/// The three ways to repeat, in the order the choice shows them.
fn mode_of(plays: f64) -> usize {
    if plays.is_infinite() { 0 } else if plays == 1.0 { 1 } else { 2 }
}

enum Act {
    Direction(String, &'static str),
    Repeat(String, Repeat),
    Everything,
    OpenFlow,
}

pub struct ClipPanel {
    tl: Rc<RefCell<TimelinePanel>>,
    hub: Rc<Hub>,
    /// Brings the Clip flow panel forward, and whether there is one to bring (it is a feature that can be off).
    open_flow: Rc<dyn Fn()>,
    has_flow: Rc<dyn Fn() -> bool>,
    height: f32,
}

impl ClipPanel {
    pub fn new(tl: Rc<RefCell<TimelinePanel>>, hub: Rc<Hub>, open_flow: Rc<dyn Fn()>, has_flow: Rc<dyn Fn() -> bool>) -> ClipPanel {
        ClipPanel { tl, hub, open_flow, has_flow, height: 0.0 }
    }

    /// The clip picked on the timeline, if it is still in the document.
    fn picked(&self, doc: &Value) -> Option<Value> {
        let id = self.tl.try_borrow().ok().and_then(|t| t.tl.clip_id.clone())?;
        list(doc, "clips").iter().find(|c| id_of(c) == id).cloned()
    }
}

fn body(ui: &mut Ui, sk: Skin, clip: Option<&Value>, flow: bool, acts: &mut Vec<Act>) {
    let Some(c) = clip else {
        controls::tip(ui, sk, "Click a clip on the timeline to see and change how it plays: forward, backward or back and forth, and how many times. Drag across frames in the clips row to make one.");
        if flow {
            ui.add_space(8.0);
            if controls::button(ui, sk, "clip-open-flow", "Open Clip flow", false, true).on_hover_text("How your clips lead into each other, for games").clicked() {
                acts.push(Act::OpenFlow);
            }
        }
        return;
    };
    let id = id_of(c).to_string();
    let (start, end) = (f(c, "start").min(f(c, "end")), f(c, "start").max(f(c, "end")));
    let dir = clip_direction_word(c).to_string();
    let plays = clip_plays(c);
    let bounce = dir == "pingpong" || dir == "pingpong-reverse";
    controls::head(ui, sk, s_or_empty(c, "name"), Some(&format!("frames {} to {} ({})", start + 1.0, end + 1.0, end - start + 1.0)));
    ui.add_space(8.0);
    let words: Vec<&str> = DIRECTIONS.iter().map(|d| d.1).collect();
    let now = DIRECTIONS.iter().position(|d| d.0 == dir).unwrap_or(0);
    if let Some(i) = controls::choice_rows(ui, sk, "clip-direction", "Plays", &words, now, true, 2) {
        acts.push(Act::Direction(id.clone(), DIRECTIONS[i].0));
    }
    ui.add_space(8.0);
    let once = if bounce { "There only" } else { "Once" };
    let times = if bounce { "A number of ways" } else { "A number of times" };
    let mode = mode_of(plays);
    if let Some(i) = controls::choice_rows(ui, sk, "clip-repeat", "Repeat", &["Forever", once, times], mode, true, 3) {
        acts.push(Act::Repeat(id.clone(), match i {
            0 => Repeat::Forever,
            1 => Repeat::Times(1.0),
            _ => Repeat::Times(if mode == 2 { plays } else { 2.0 }),
        }));
    }
    if mode == 2 {
        ui.add_space(6.0);
        let spec = SliderSpec::new(2.0, 24.0).curved(MAX_REPEAT).step(1.0);
        if let Some(v) = slider(ui, sk, "clip-times", if bounce { "Ways" } else { "Times" }, plays, &spec, &fl_geom::js::num_to_string(plays), true).value {
            acts.push(Act::Repeat(id.clone(), Repeat::Times(v.round().clamp(1.0, MAX_REPEAT))));
        }
        if bounce {
            controls::tip(ui, sk, "Repeat 3 = there, back, there");
        }
    }
    ui.add_space(8.0);
    let joined = format!("Now: {}, {}.{} Games and sprite sheets read this too.", DIRECTIONS[now].1.to_lowercase(), repeat_words(&dir, plays).to_lowercase(), if bounce && plays.is_finite() { " Back and forth counts each direction as one." } else { "" });
    controls::tip(ui, sk, &joined);
    ui.add_space(8.0);
    if controls::button(ui, sk, "clip-everything", "Play everything again", false, true).clicked() {
        acts.push(Act::Everything);
    }
    if flow {
        ui.add_space(6.0);
        if controls::button(ui, sk, "clip-open-flow-2", "Open Clip flow", false, true).on_hover_text("How your clips lead into each other, for games").clicked() {
            acts.push(Act::OpenFlow);
        }
    }
}

impl Panel for ClipPanel {
    fn id(&self) -> &str {
        "clip-play"
    }
    fn title(&self) -> &str {
        "Clip"
    }
    fn icon(&self) -> &str {
        "timeline"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let clip = match cx.store.try_borrow() {
            Ok(st) => self.picked(st.doc()),
            Err(_) => return,
        };
        let (pal, before, mut used) = (cx.pal.clone(), self.height, 0.0);
        let flow = (self.has_flow)();
        let mut acts: Vec<Act> = Vec::new();
        themed_scroll(ui, &pal, "clip-play-scroll", |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let sk = Skin::new(&pal, cx.look);
                body(ui, sk, clip.as_ref(), flow, &mut acts);
            });
            used = ui.min_rect().bottom() - top;
        });
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
        for a in acts {
            match a {
                Act::OpenFlow => (self.open_flow)(),
                Act::Everything => self.hub.pick_clip(None),
                Act::Direction(id, d) => {
                    if let Ok(mut st) = cx.store.try_borrow_mut() {
                        self.hub.run_say(&mut st, |o| o.set_clip_direction(&id, d));
                    }
                }
                Act::Repeat(id, r) => {
                    if let Ok(mut st) = cx.store.try_borrow_mut() {
                        self.hub.run_say(&mut st, |o| o.set_clip_repeat(&id, r));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_repeat_reads_in_plain_words() {
        assert_eq!(repeat_words("forward", f64::INFINITY), "Forever");
        assert_eq!(repeat_words("forward", 1.0), "Once");
        assert_eq!(repeat_words("forward", 4.0), "4 times");
        assert_eq!(repeat_words("pingpong", 1.0), "There only");
        assert_eq!(repeat_words("pingpong", 2.0), "There and back");
        assert_eq!(repeat_words("pingpong-reverse", 3.0), "3 ways (there, back, there)");
        assert_eq!(repeat_words("pingpong", 5.0), "5 ways");
    }

    #[test]
    fn forever_once_and_a_number_are_three_modes() {
        assert_eq!([mode_of(f64::INFINITY), mode_of(1.0), mode_of(3.0)], [0, 1, 2]);
    }
}
