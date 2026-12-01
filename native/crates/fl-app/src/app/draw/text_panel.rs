//! The Text panel in the dock (`src/text/TextPanel.tsx`): the picked text's words in a box, a button to type on the canvas, and under them the
//! same font, look, curve, animation and Convert to shapes fields the Tool options show for the Text tool. With no text picked (or
//! several) it says so and offers the Text tool.

use std::cell::RefCell;
use std::rc::Rc;

use egui::{pos2, vec2, Id, Rect, Sense, Ui};
use fl_doc::jv::s;
use serde_json::json;

use super::clip::ToolCmd;
use super::text_ops as ops;
use crate::app::ask::ToastOpts;
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::shell::theme::font;
use crate::app::shell::widgets::self_sized_scroll;
use crate::app::tool_options::ToolOptionsPanel;

const PAD: f32 = 12.0;

pub struct TextPanel {
    fields: ToolOptionsPanel,
    cmds: Rc<RefCell<Vec<ToolCmd>>>,
    height: f32,
    /// The words box's own copy while it is being typed in, so the caret is not thrown about by the round trip through the document.
    typing: Option<(String, String)>,
}

impl TextPanel {
    pub fn new(fields: ToolOptionsPanel, cmds: Rc<RefCell<Vec<ToolCmd>>>) -> TextPanel {
        TextPanel { fields, cmds, height: 200.0, typing: None }
    }
}

impl Panel for TextPanel {
    fn id(&self) -> &str {
        "text"
    }
    fn title(&self) -> &str {
        "Text"
    }
    fn icon(&self) -> &str {
        "text"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.height)
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let before = self.height;
        let mut used = 0.0;
        self_sized_scroll(ui, &pal, "text-panel-scroll", |ui| {
            let top = ui.cursor().top();
            egui::Frame::NONE.inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let skin = Skin::new(&pal, cx.look);
                self.body(ui, cx, skin);
            });
            used = ui.min_rect().bottom() - top;
        });
        let used = used.ceil();
        if used > 0.0 && (used - before).abs() > 0.5 {
            self.height = used;
            ui.ctx().request_repaint();
        }
    }
}

impl TextPanel {
    fn body(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>, sk: Skin) {
        let picked = ops::selected_texts(&cx.store.borrow());
        if picked.len() != 1 {
            self.typing = None;
            let said = if picked.len() > 1 { format!("{} texts picked. Pick just one to change it here.", picked.len()) } else { "Pick the Text tool (T), click on the page and type. Pick some text to change its words, font and animations here.".to_string() };
            controls::tip(ui, sk, &said);
            ui.add_space(8.0);
            if controls::button(ui, sk, "text-panel-tool", "Use the Text tool", true, true).clicked() {
                cx.shell.request("tools.text");
            }
            return;
        }
        let t = picked[0].clone();
        let id = s(&t, "id").unwrap_or("").to_string();
        controls::head(ui, sk, "Words", None);
        ui.add_space(4.0);
        let doc_words = s(&t, "text").unwrap_or("").to_string();
        // What the box holds: its own copy while it has the keys, otherwise the document's.
        let mut words = match &self.typing {
            Some((tid, w)) if *tid == id => w.clone(),
            _ => doc_words.clone(),
        };
        let m = sk.look.metrics();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
        ui.painter().rect_filled(r, egui::CornerRadius::same(m.radius_small.round() as u8), sk.pal.raised);
        let te = egui::TextEdit::multiline(&mut words)
            .id(Id::unique(("text-panel-words", &id)))
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(font(sk.look, 400, m.fs))
            .text_color(sk.pal.text)
            .hint_text(egui::RichText::new("Type the words here").color(sk.pal.faint));
        let resp = ui.put(Rect::from_min_max(pos2(r.left() + 8.0, r.top() + 6.0), pos2(r.right() - 8.0, r.bottom() - 6.0)), te);
        if resp.has_focus() {
            ui.painter().rect_stroke(r.expand(1.0), egui::CornerRadius::same(m.radius_small.round() as u8), egui::Stroke::new(2.0, sk.pal.focus), egui::StrokeKind::Inside);
        }
        if resp.changed() {
            let w = words.clone();
            if let Err(why) = ops::update_texts(&mut cx.store.borrow_mut(), "Change text", Some(format!("tx-text-{id}")), Some(&id), move |t| t["text"] = json!(w)) {
                cx.shell.asks.toast(why, ToastOpts::default());
            }
        }
        self.typing = resp.has_focus().then(|| (id.clone(), words));
        ui.add_space(6.0);
        if controls::button(ui, sk, "text-panel-type", "Type on the canvas", true, true).clicked() {
            self.cmds.borrow_mut().push(ToolCmd::TypeInto(id.clone()));
        }
        ui.add_space(controls::FIELD_GAP);
        self.fields.text_fields(ui, cx, sk);
    }
}
