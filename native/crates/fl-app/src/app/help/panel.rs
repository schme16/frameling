//! The Help panel of the dock (`HelpPanel` in `HelpBrowser.tsx`): the same browser in a narrow column, a search at the top and a
//! button that opens the big window on the topic being read.

use egui::{Id, Rect, Sense, Ui, pos2, vec2};

use super::{ArticleOut, Help};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::prefs::widgets::{Cx, cr};
use crate::app::shell::pointer::PointerExt;
use crate::app::shell::theme::Mode;

pub struct HelpPanel {
    help: Help,
}

impl HelpPanel {
    pub fn new() -> HelpPanel {
        HelpPanel { help: Help { compact: true, ..Help::default() } }
    }
}

impl Panel for HelpPanel {
    fn id(&self) -> &str {
        "help"
    }
    fn title(&self) -> &str {
        "Help"
    }
    fn icon(&self) -> &str {
        "help"
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let pal = cx.pal.clone();
        let look = cx.look;
        let m = look.metrics();
        let mode = if pal.mode == Mode::Dark { Mode::Dark } else { Mode::Light };
        let (reduce_motion, show_quill) = (cx.shell.prefs.reduce_motion, cx.shell.prefs.show_quill);
        let reg = cx.shell.registry.clone();
        super::ensure_bodies(&reg);
        let full = ui.max_rect();
        ui.allocate_rect(full, Sense::hover());
        let mut command = None;
        let mut expand: Option<Option<String>> = None;
        let mut go: Option<(String, Option<String>)> = None;
        let mut back = false;
        {
            let mut icx = Cx { pal: &pal, look, icons: cx.shell.icons_mut() };
            // The search, and the button that opens the big window.
            let box_h = m.control_h + 2.0;
            let btn = Rect::from_min_size(pos2(full.right() - 8.0 - 30.0, full.top() + 8.0), vec2(30.0, 30.0));
            let box_r = Rect::from_min_size(pos2(full.left() + 8.0, full.top() + 8.0), vec2(full.width() - 8.0 - 4.0 - 8.0 - 30.0, box_h));
            self.help.search_box(ui, &mut icx, box_r);
            let bresp = ui.interact(btn, Id::unique("help-panel-expand"), Sense::click()).hand();
            if bresp.hovered() {
                ui.painter().rect_filled(btn, cr(m.radius_small), pal.hover_bg);
            }
            icx.icons.paint_at(ui, "workspace", btn.center(), 16.0, pal.muted);
            if bresp.clicked() {
                expand = Some(self.help.nav.topic.clone());
            }
            let body = Rect::from_min_max(pos2(full.left(), box_r.bottom() + 6.0), full.max);
            if !self.help.query.trim().is_empty() {
                go = self.help.results(ui, &mut icx, body, &reg, show_quill);
            } else if let Some(t) = self.help.nav.topic.clone().and_then(|id| reg.get_help(&id)) {
                match self.help.article(ui, &mut icx, body, &reg, &t, mode, reduce_motion) {
                    Some(ArticleOut::Back) => back = true,
                    Some(ArticleOut::Click(c)) => match c {
                        super::view::Click::Help(l) => go = Some((l.topic, l.anchor)),
                        super::view::Click::Url(u) => ui.ctx().open_url(egui::OpenUrl::new_tab(u)),
                        super::view::Click::Command(id) => command = Some(id),
                    },
                    None => {}
                }
            } else if let Some(id) = self.help.contents(ui, &mut icx, body, &reg) {
                go = Some((id, None));
            }
        }
        if let Some((id, anchor)) = go {
            self.help.go(&reg, &id, anchor.as_deref());
        }
        if back {
            self.help.back();
        }
        if let Some(id) = command {
            cx.shell.request(&id);
        }
        if let Some(topic) = expand {
            let q = self.help.query.clone();
            cx.shell.open_help(topic.as_deref(), None, (!q.trim().is_empty()).then_some(q.as_str()));
        }
    }
}
