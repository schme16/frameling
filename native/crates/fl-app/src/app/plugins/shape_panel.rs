//! Properties for a shape a plugin made (`src/plugins/PluginShapePanel.tsx`): who made it, a form for its settings ("Change settings") and, when
//! the plugin is off, a "Turn it on" button. The form is described by the plugin (the same kinds of option as an export) and drawn here. Changing a
//! setting asks the plugin to draw the shape again; what the person did to it with the ordinary tools stays.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use egui::{Id, Ui};
use fl_doc::store::Store;
use fl_plugins::options::clean_values;
use fl_plugins::shapes::{picked_plugin_shape, Picked};
use serde_json::{json, Value};

use super::options_ui::{field, Mode};
use super::Plugins;
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::files::ui::{self, Kind};
use crate::app::prefs::widgets::Cx;

pub const SECTION: &str = "plugin-shape";

pub struct PluginShapePanel {
    plugins: Weak<Plugins>,
    store: Rc<RefCell<Store>>,
    drafts: HashMap<String, String>,
    /// The shape the half-typed words belong to.
    inst: String,
    h: f32,
}

impl PluginShapePanel {
    pub fn new(plugins: Weak<Plugins>, store: Rc<RefCell<Store>>) -> PluginShapePanel {
        PluginShapePanel { plugins, store, drafts: HashMap::new(), inst: String::new(), h: 120.0 }
    }

    fn picked(&self) -> Option<Picked> {
        let st = self.store.borrow();
        picked_plugin_shape(st.doc(), &st.ui().selection, st.ui().active_layer_id.as_deref(), st.ui().frame)
    }
}

impl Panel for PluginShapePanel {
    fn id(&self) -> &str {
        SECTION
    }
    fn title(&self) -> &str {
        "Plugin shape"
    }
    fn icon(&self) -> &str {
        "plugin"
    }
    fn section_height(&self) -> Option<f32> {
        Some(self.h)
    }

    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let (pal, look) = (cx.pal.clone(), cx.look);
        let m = look.metrics();
        let top = ui.cursor().top();
        let width = (ui.available_width() - 28.0).max(120.0);
        let picked = self.picked();
        let plugins = self.plugins.upgrade();
        let mut turn_on: Option<String> = None;
        let mut change: Option<(String, String, String, Value, String)> = None;
        let mut open_panel: Option<String> = None;
        egui::Frame::new().inner_margin(egui::Margin { left: 14, right: 14, top: 8, bottom: 10 }).show(ui, |ui| {
            ui.set_width(width);
            let Some(p) = picked else {
                ui::words(ui, "Select a shape that a plugin made.", 400, m.fs, pal.faint, look, width);
                return;
            };
            if p.inst != self.inst {
                self.inst = p.inst.clone();
                self.drafts.clear();
            }
            let Some(pl) = plugins else { return };
            let (name, enabled, running, def) = {
                let mgr = pl.mgr.borrow();
                let item = mgr.list.iter().find(|x| x.manifest.id == p.plugin_id);
                let rt = mgr.runtimes.get(&p.plugin_id);
                let def = rt.and_then(|r| r.shape_kinds.iter().find(|k| k.kind == p.kind).cloned());
                (item.map(|i| i.manifest.name.clone()), item.is_some_and(|i| i.enabled), rt.is_some(), def)
            };
            let Some(name) = name else {
                ui::words(ui, &format!("This shape was made by the \"{}\" plugin, which isn't installed here. It is still an ordinary shape: move, colour and change it like any other.", p.plugin_id), 400, m.fs, pal.text, look, width);
                return;
            };
            let kind_label = def.as_ref().map_or(p.kind.clone(), |d| d.label.clone());
            ui::words(ui, &format!("{kind_label} made by {name}"), 400, m.fs - 1.0, pal.faint, look, width);
            ui::gap(ui, 8.0);
            let icons = &mut *cx.shell;
            let mut ccx = Cx { pal: &pal, look, icons: icons.icons_mut() };
            if !running || !enabled {
                ui::words(ui, &format!("{name} is off, so its settings can't be changed. The shape still works like any other."), 400, m.fs, pal.text, look, width);
                ui::gap(ui, 8.0);
                if ui::btn(ui, &mut ccx, Id::unique("plugin-shape-on"), "Turn it on", Kind::Primary, true) {
                    turn_on = Some(p.plugin_id.clone());
                }
                return;
            }
            let Some(def) = def else {
                ui::words(ui, &format!("{name} isn't allowed to draw shapes right now, so its settings can't be changed. You can allow it in Preferences, Plugins."), 400, m.fs, pal.text, look, width);
                return;
            };
            if def.options.is_empty() {
                let has_panel = pl.shared.panels.borrow().iter().any(|x| x.plugin_id == p.plugin_id);
                if has_panel {
                    if ui::btn(ui, &mut ccx, Id::unique("plugin-shape-settings"), "Change settings", Kind::Plain, true) {
                        open_panel = Some(p.plugin_id.clone());
                    }
                } else {
                    ui::words(ui, "This shape has no settings to change.", 400, m.fs, pal.faint, look, width);
                }
            } else {
                ui::words(ui, "Change settings", 700, m.fs, pal.faint, look, width);
                ui::gap(ui, 6.0);
                let shown = clean_values(&def.options, Some(&Value::Object(p.props.clone())));
                let busy = pl.redraw_busy();
                for o in &def.options {
                    let id = o["id"].as_str().unwrap_or("").to_string();
                    let cur = shown.get(&id).cloned().unwrap_or(Value::Null);
                    if let Some(v) = ui.add_enabled_ui(!busy, |ui| field(ui, &mut ccx, &p.inst, o, &cur, &mut self.drafts, Mode::OnLeave, width)).inner {
                        let mut next = shown.clone();
                        next[&id] = v;
                        let mut props = p.props.clone();
                        if let Some(c) = clean_values(&def.options, Some(&next)).as_object() {
                            for (k, v) in c {
                                props.insert(k.clone(), v.clone());
                            }
                        }
                        change = Some((p.plugin_id.clone(), p.kind.clone(), p.inst.clone(), Value::Object(props), p.drawing_id.clone()));
                        // What was typed is now the shape's own.
                        self.drafts.remove(&format!("{}:{id}", p.inst));
                    }
                }
                if let Some((inst, why)) = pl.shared.shape_error.borrow().clone() {
                    if inst == p.inst {
                        ui::words(ui, &why, 600, m.fs, pal.danger, look, width);
                    }
                }
            }
            ui::gap(ui, 4.0);
            ui::words(ui, "Move, scale and turn it with the usual tools. Changing a setting keeps that.", 400, m.fs - 1.0, pal.faint, look, width);
        });
        if let Some(pl) = self.plugins.upgrade() {
            if let Some(id) = turn_on {
                pl.turn_on(&id);
            }
            if let Some(id) = open_panel {
                pl.open_panel_of(&id);
            }
            if let Some((pid, kind, inst, props, did)) = change {
                pl.redraw_shape(&pid, &kind, &inst, &props, Some(&did));
            }
        }
        self.h = (ui.cursor().top() - top + 6.0).clamp(60.0, 700.0);
        let _ = json!(null);
    }
}
