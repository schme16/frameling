//! A plugin's own tools in the tool rail (`addPluginTool` in `src/plugins/manager.ts`). Pointer events go to the plugin, one at a time; what comes
//! back (edits, a picture to show, a hint) is checked and used by `fl-plugins` when it arrives. Nothing of the plugin's runs in the window.

use std::collections::HashMap;
use std::rc::Rc;

use fl_doc::registry::{Command, Tool};
use fl_pen::stream::{Out, ToolPointer};
use fl_plugins::drawlist::handle_at;
use fl_plugins::pipe::{Kind, Pipe};
use fl_plugins::runtime::{ReqId, ToolDef};
use serde_json::{json, Value};

use super::Plugins;
use crate::app::ask::ToastOpts;
use crate::app::shell::commands::Handler;
use crate::app::shell::Shell;
use crate::app::snap::{snap_pt, SnapCx, SnapSettings};

/// Is this the id of a tool a plugin added (`plugin.<id>.tool.<tool>`)?
pub fn is_plugin_tool(id: &str) -> bool {
    id.starts_with("plugin.") && id.contains(".tool.")
}

pub fn tool_id(pid: &str, id: &str) -> String {
    format!("plugin.{pid}.tool.{id}")
}

pub struct ToolEntry {
    pub pid: String,
    pub pname: String,
    pub def: ToolDef,
    pipe: Pipe<(Kind, Value)>,
    /// The request the plugin has not answered yet.
    inflight: Option<ReqId>,
    /// The handle being dragged, which stays the one named until the release.
    dragging: Option<String>,
    /// The handle the pointer is over.
    over: Option<String>,
    /// Where the pointer last was (so a key press has a place): snapped x, y, then raw x, y.
    last: (f64, f64, f64, f64),
    zoom: f64,
}

#[derive(Default)]
pub struct Tools {
    pub entries: HashMap<String, ToolEntry>,
    /// The tool the stroke now going is for.
    held: Option<String>,
}

impl Tools {
    /// The handle to draw a little bigger on the canvas: the one dragged, or else the one the pointer is over.
    pub fn hot(&self, current: &str) -> Option<String> {
        self.entries.get(current).and_then(|e| e.dragging.clone().or_else(|| e.over.clone()))
    }
}

fn key_name(k: Kind) -> &'static str {
    match k {
        Kind::Down => "down",
        Kind::Move => "move",
        Kind::Up => "up",
        Kind::Hover => "hover",
        Kind::Cancel => "cancel",
        Kind::Leave => "leave",
        Kind::Key => "key",
    }
}

impl Plugins {
    /// Puts each plugin's tools in the registry (the rail looks there), takes away the ones that went, and gives each tool's named keys as commands.
    pub fn sync_tools(self: &Rc<Self>, shell: &mut Shell) {
        let have: Vec<(String, ToolDef)> = self.shared.tools.borrow().clone();
        let names: HashMap<String, String> = self.mgr.borrow().list.iter().map(|p| (p.manifest.id.clone(), p.manifest.name.clone())).collect();
        // Gone ones first.
        let wanted: Vec<String> = have.iter().map(|(p, d)| tool_id(p, &d.id)).collect();
        let gone: Vec<String> = self.tools.borrow().entries.keys().filter(|k| !wanted.contains(k)).cloned().collect();
        for id in gone {
            let e = self.tools.borrow_mut().entries.remove(&id);
            shell.registry.unregister_tool(&id);
            shell.registry.unregister_command(&format!("tools.{id}"));
            shell.commands.unregister(&format!("tools.{id}"));
            if let Some(e) = e {
                for k in &e.def.keys {
                    let cid = format!("{id}.key.{}", k.id);
                    shell.registry.unregister_command(&cid);
                    shell.commands.unregister(&cid);
                }
            }
            // The person is taken off a tool that is gone.
            let on_it = self.shared.store.borrow().ui().tool == id;
            if on_it {
                self.shared.store.borrow_mut().set_ui_with(|u| u.tool = "select".into());
            }
        }
        for (pid, def) in have {
            let id = tool_id(&pid, &def.id);
            let pname = names.get(&pid).cloned().unwrap_or_default();
            let same = self.tools.borrow().entries.get(&id).is_some_and(|e| e.def == def);
            if same {
                continue;
            }
            let was = self.tools.borrow_mut().entries.remove(&id);
            let icon = if shell.icons_mut().has(&def.icon) { def.icon.clone() } else { "plugin".to_string() };
            let layers: Vec<&str> = def.layers.iter().map(String::as_str).collect();
            let mut t = Tool::new(&id, &def.label, &icon, &layers);
            t.help = Some("plugin-tools".into());
            t.cursor = Some("crosshair".into());
            shell.registry.register_tool(t);
            // The command that picks it (the rail and the palette use `tools.<id>`).
            let mut c = Command::new(&format!("tools.{id}"), &def.label, "Tools");
            c.description = Some(format!("A tool from the {pname} plugin."));
            c.help = Some("plugin-tools".into());
            c.keywords = Some(vec!["plugin".into(), "tool".into(), pname.clone()]);
            shell.registry.register_command(c);
            let (st, st2, tid) = (self.shared.store.clone(), self.shared.store.clone(), id.clone());
            let tid2 = tid.clone();
            shell.commands.register(&format!("tools.{id}"), Handler::new(move || {
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.set_ui_with(|u| u.tool = tid.clone());
                }
            }).checked(move || st2.try_borrow().map(|s| s.ui().tool == tid2).unwrap_or(false)));
            // Its named keys have no key of their own: people give them keys in Preferences, and a key only does something while the tool is picked.
            for k in &def.keys {
                let cid = format!("{id}.key.{}", k.id);
                let mut c = Command::new(&cid, &format!("{}: {}", def.label, k.label), "Plugins");
                c.description = Some(format!("A key for the {} tool of the {pname} plugin. It works while that tool is picked.", def.label));
                c.help = Some("plugin-tools".into());
                c.keywords = Some(vec!["plugin".into(), "tool".into(), "key".into(), pname.clone(), def.label.clone()]);
                shell.registry.register_command(c);
                let (me, tid, kid, st) = (Rc::downgrade(self), id.clone(), k.id.clone(), self.shared.store.clone());
                let tid2 = tid.clone();
                shell.commands.register(&cid, Handler::new(move || {
                    if let Some(p) = me.upgrade() {
                        p.tool_key(&tid, &kid);
                    }
                }).enabled(move || st.try_borrow().map(|s| s.ui().tool == tid2).unwrap_or(false)));
            }
            let mut entry = ToolEntry { pid: pid.clone(), pname, def: def.clone(), pipe: Pipe::default(), inflight: None, dragging: None, over: None, last: (0.0, 0.0, 0.0, 0.0), zoom: 1.0 };
            if let Some(w) = was {
                entry.last = w.last;
                entry.zoom = w.zoom;
            }
            self.tools.borrow_mut().entries.insert(id, entry);
        }
    }

    /// A key a tool named was pressed while the tool is picked.
    fn tool_key(&self, tid: &str, kid: &str) {
        let (frame, zoom) = (self.shared.store.borrow().ui().frame, 1.0);
        let mut t = self.tools.borrow_mut();
        let Some(e) = t.entries.get_mut(tid) else { return };
        let (x, y, rx, ry) = e.last;
        let ev = json!({ "type": "key", "key": kid, "x": x, "y": y, "rawX": rx, "rawY": ry, "pressure": 0, "shift": false, "alt": false, "mod": false, "button": 0, "frame": frame, "drawingId": Value::Null, "zoom": if e.zoom > 0.0 { e.zoom } else { zoom } });
        e.pipe.push(Kind::Key, (Kind::Key, ev));
        drop(t);
        self.shared.ctx.request_repaint();
    }

    /// What the pen did this frame, for the plugin's tool that is picked. `zoom` is screen pixels per page pixel.
    pub fn apply_outs(&self, outs: &[Out], zoom: f64, snap: &SnapSettings) {
        let current = self.shared.store.borrow().ui().tool.clone();
        for o in outs {
            match o {
                Out::Down { ptr, tool, .. } if is_plugin_tool(tool) => {
                    self.tools.borrow_mut().held = Some(tool.clone());
                    self.point(tool, Kind::Down, ptr, zoom, snap);
                }
                Out::Move { ptr, .. } => {
                    let held = self.tools.borrow().held.clone();
                    if let Some(t) = held {
                        self.point(&t, Kind::Move, ptr, zoom, snap);
                    }
                }
                Out::Up { ptr, tool, .. } if is_plugin_tool(tool) => {
                    self.tools.borrow_mut().held = None;
                    self.point(tool, Kind::Up, ptr, zoom, snap);
                }
                Out::Cancel { .. } | Out::LostRelease => {
                    let held = self.tools.borrow_mut().held.take();
                    if let Some(t) = held {
                        self.plain(&t, Kind::Cancel, zoom);
                    }
                }
                Out::Hover { ptr, .. } if is_plugin_tool(&current) => self.point(&current, Kind::Hover, ptr, zoom, snap),
                _ => {}
            }
        }
    }

    /// A press, a move, a release or a hover, in page coordinates.
    fn point(&self, tool: &str, kind: Kind, p: &ToolPointer, zoom: f64, snap: &SnapSettings) {
        let st = self.shared.store.borrow();
        let (frame, active) = (st.ui().frame, st.ui().active_layer_id.clone());
        let drawing_id = super::hooks::active_drawing(&st);
        let mut t = self.tools.borrow_mut();
        let Some(e) = t.entries.get_mut(tool) else { return };
        // A press on one of the tool's handles starts a drag that keeps that handle's id until the release.
        let list = self.shared.overlays.borrow().get(&e.pid).and_then(|m| m.get(&format!("tool:{}", e.def.id)).cloned());
        let under = list.as_ref().and_then(|l| handle_at(l, p.x, p.y, zoom));
        if kind == Kind::Down {
            if let Some(u) = &under {
                e.dragging = Some(u.clone());
            }
        }
        let handle = e.dragging.clone().or_else(|| if kind == Kind::Hover { under.clone() } else { None });
        let over = e.dragging.clone().or(under.clone());
        let changed = over != e.over;
        e.over = over;
        let (x, y) = if e.def.snap {
            let cx = SnapCx::new(st.doc(), frame, &st.ui().selection, active.as_deref(), snap).with_kinds(&self.shared.kinds);
            snap_pt(&cx, (p.x, p.y), zoom, p.modifier, false, None).0
        } else {
            (p.x, p.y)
        };
        e.last = (x, y, p.x, p.y);
        e.zoom = zoom;
        let mut ev = json!({ "type": key_name(kind), "x": x, "y": y, "rawX": p.x, "rawY": p.y, "pressure": p.pressure, "shift": p.shift, "alt": p.alt, "mod": p.modifier, "button": p.button, "frame": frame, "drawingId": drawing_id, "zoom": zoom });
        if let Some(h) = handle {
            ev["handle"] = json!(h);
        }
        e.pipe.push(kind, (kind, ev));
        if kind == Kind::Up {
            e.dragging = None;
            e.over = under;
        }
        let hot = e.dragging.clone().or_else(|| e.over.clone());
        drop(t);
        drop(st);
        *self.shared.hot.borrow_mut() = hot;
        if changed || kind == Kind::Up {
            self.shared.ctx.request_repaint();
        }
    }

    /// A cancel or the pointer leaving: nothing but the kind and the frame.
    fn plain(&self, tool: &str, kind: Kind, zoom: f64) {
        let frame = self.shared.store.borrow().ui().frame;
        let mut t = self.tools.borrow_mut();
        let Some(e) = t.entries.get_mut(tool) else { return };
        e.dragging = None;
        e.over = None;
        let ev = json!({ "type": key_name(kind), "x": 0, "y": 0, "pressure": 0, "shift": false, "alt": false, "mod": false, "button": 0, "frame": frame, "drawingId": Value::Null, "zoom": zoom });
        e.pipe.push(kind, (kind, ev));
        *self.shared.hot.borrow_mut() = None;
    }

    /// Hands each tool's next event to its plugin when the one before has been answered.
    pub fn pump_tools(&self) {
        let ids: Vec<String> = self.tools.borrow().entries.keys().cloned().collect();
        for id in ids {
            loop {
                let (pid, tool, ev) = {
                    let mut t = self.tools.borrow_mut();
                    let Some(e) = t.entries.get_mut(&id) else { break };
                    let Some((_, ev)) = e.pipe.next() else { break };
                    (e.pid.clone(), e.def.id.clone(), ev)
                };
                let sent = self.mgr.borrow_mut().runtimes.get_mut(&pid).and_then(|rt| rt.tool_event(&tool, ev));
                let mut t = self.tools.borrow_mut();
                let Some(e) = t.entries.get_mut(&id) else { break };
                match sent {
                    Some(req) => {
                        e.inflight = Some(req);
                        break;
                    }
                    // Not there, not allowed, or left alone for being too slow: the event is dropped and the next one tried.
                    None => e.pipe.done(),
                }
            }
        }
    }

    /// A tool's plugin answered: the next event may go, and a hint is said.
    pub fn tool_answered(&self, pid: &str, req: ReqId, tool_id: &str, hint: Option<String>) {
        let id = super::tools::tool_id(pid, tool_id);
        let name = {
            let mut t = self.tools.borrow_mut();
            let Some(e) = t.entries.get_mut(&id) else { return };
            if e.inflight == Some(req) {
                e.inflight = None;
                e.pipe.done();
            }
            e.pname.clone()
        };
        if let Some(h) = hint {
            self.hub.asks.toast(&format!("{name}: {h}"), ToastOpts { duration_ms: Some(2600), ..Default::default() });
        }
        self.shared.ctx.request_repaint();
    }
}
