//! Hooks that write down what a plugin did, so a run can be checked line by line (and compared with what today's TypeScript wrote).

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::draft::produce;
use fl_doc::shape_kinds::ShapeKinds;
use fl_format::blobs::Blobs;
use serde_json::{json, Value};

use crate::app_rules::AppSet;
use crate::ops::{apply_checked, OpsCx};
use crate::runtime::*;
use crate::watchdog::Trip;
use crate::wire::Msg;

/// A document as today's TypeScript writes one for a golden (pixel drawings with their bytes in the value as `{"$u8": [..]}`), as the native
/// store holds it: pixel bytes in `blobs` under `drawing:<id>`.
pub fn ts_to_native(doc: &Value) -> (Value, Blobs) {
    let mut out = doc.clone();
    let mut blobs = Blobs::new();
    if let Some(Value::Object(ds)) = out.get_mut("drawings") {
        for (id, d) in ds.iter_mut() {
            if let Some(px) = d.get("pixels").and_then(|p| p.get("$u8")).and_then(Value::as_array) {
                let bytes: Vec<u8> = px.iter().map(|n| n.as_u64().unwrap_or(0) as u8).collect();
                let key = format!("drawing:{id}");
                blobs.insert(key.clone(), bytes);
                d["pixels"] = json!({ "$blob": key });
            }
        }
    }
    (out, blobs)
}

/// The other way, for comparing with a golden.
pub fn native_to_ts(doc: &Value, blobs: &Blobs) -> Value {
    let mut out = doc.clone();
    if let Some(Value::Object(ds)) = out.get_mut("drawings") {
        for d in ds.values_mut() {
            let key = d.get("pixels").and_then(|p| p.get("$blob")).and_then(Value::as_str).map(str::to_string);
            if let Some(k) = key {
                let bytes: Vec<Value> = blobs.get(&k).map(|b| b.iter().map(|x| json!(*x)).collect()).unwrap_or_default();
                d["pixels"] = json!({ "$u8": bytes, "t": "Uint8ClampedArray" });
            }
        }
    }
    out
}

/// What happened, in order: one entry for each time the plugin made the app do something.
pub type Transcript = Rc<RefCell<Vec<Value>>>;

pub struct Recording {
    pub log: Transcript,
    /// The lines of the plugin's code that problems named.
    pub lines: Rc<RefCell<Vec<u32>>>,
    pub doc: Rc<RefCell<Value>>,
    pub blobs: Rc<RefCell<Blobs>>,
    pub state: UiSnapshot,
    pub pick: Option<PickedFile>,
    pub diagnostics: bool,
    /// The commands `app.commands()` lists, and what pressing one says.
    pub app_commands: Vec<Value>,
}

impl Recording {
    pub fn new(doc: Value) -> Recording {
        let (doc, blobs) = ts_to_native(&doc);
        Recording {
            log: Rc::new(RefCell::new(Vec::new())),
            lines: Rc::new(RefCell::new(Vec::new())),
            doc: Rc::new(RefCell::new(doc)),
            blobs: Rc::new(RefCell::new(blobs)),
            state: UiSnapshot { frame: 0.0, active_layer_id: None, selection: Vec::new(), drawing_id: None },
            pick: None,
            diagnostics: false,
            app_commands: Vec::new(),
        }
    }

    fn put(&self, v: Value) {
        self.log.borrow_mut().push(v);
    }
}

fn def_json(d: &CommandDef) -> Value {
    let mut o = json!({ "id": d.id, "label": d.label });
    if let Some(x) = &d.description {
        o["description"] = json!(x);
    }
    if !d.keys.is_empty() {
        o["keys"] = json!(d.keys);
    }
    o
}

impl Hooks for Recording {
    fn get_doc(&mut self) -> Msg {
        crate::docwire::for_plugin(&self.doc.borrow(), &self.blobs.borrow())
    }
    fn get_state(&mut self) -> UiSnapshot {
        self.state.clone()
    }
    fn edit(&mut self, label: &str, ops: &Value) -> Result<(), String> {
        let kinds = ShapeKinds::new();
        let mut blobs = self.blobs.borrow_mut();
        let mut cx = OpsCx { blobs: &mut blobs, kinds: &kinds };
        let mut doc = self.doc.borrow().clone();
        let mut res = Ok(());
        produce(&mut doc, |d| res = apply_checked(d, &mut cx, &adopt_ops(ops)));
        match &res {
            Ok(()) => {
                *self.doc.borrow_mut() = doc.clone();
                let ts = native_to_ts(&doc, &blobs);
                self.put(json!({ "h": "edit", "label": label, "ok": true, "doc": ts }));
            }
            Err(e) => self.put(json!({ "h": "edit", "label": label, "ok": false, "error": e })),
        }
        res
    }
    fn notify(&mut self, message: &str, kind: &str) {
        self.put(json!({ "h": "notify", "message": message, "kind": kind }));
    }
    fn add_command(&mut self, def: &CommandDef) {
        self.put(json!({ "h": "addCommand", "def": def_json(def) }));
    }
    fn add_exporter(&mut self, d: &ExporterDef) {
        let mut def = json!({ "id": d.id, "label": d.label, "extension": d.extension, "multiple": d.multiple, "transparent": d.transparent, "options": d.options });
        if let Some(x) = &d.description {
            def["description"] = json!(x);
        }
        self.put(json!({ "h": "addExporter", "def": def }));
    }
    fn add_panel(&mut self, def: &PanelDef, ui: &Value) {
        self.put(json!({ "h": "addPanel", "def": { "id": def.id, "title": def.title }, "ui": ui }));
    }
    fn update_panel(&mut self, id: &str, ui: &Value) {
        self.put(json!({ "h": "updatePanel", "id": id, "ui": ui }));
    }
    fn problem(&mut self, message: &str, loading: bool, line: Option<u32>) {
        // The line is the engine's own to give (a different engine counts a different way in its stack), so it is kept apart from the transcript.
        if let Some(l) = line {
            self.lines.borrow_mut().push(l);
        }
        self.put(json!({ "h": "problem", "message": message, "loading": loading }));
    }
    fn loaded(&mut self) {
        self.put(json!({ "h": "loaded" }));
    }
    fn add_tool(&mut self, d: &ToolDef) {
        self.put(json!({ "h": "addTool", "def": { "id": d.id, "label": d.label, "icon": d.icon, "layers": d.layers, "snap": d.snap, "keys": d.keys.iter().map(|k| json!({ "id": k.id, "label": k.label })).collect::<Vec<_>>() } }));
    }
    fn add_shape_kind(&mut self, d: &ShapeDef) {
        self.put(json!({ "h": "addShapeKind", "def": { "kind": d.kind, "label": d.label, "options": d.options } }));
    }
    fn set_overlay(&mut self, target: &str, list: Vec<Value>) {
        self.put(json!({ "h": "setOverlay", "target": target, "list": list }));
    }
    fn place_shape(&mut self, p: &ShapePlacement) -> Result<String, String> {
        self.put(json!({ "h": "placeShape", "kind": p.kind, "props": p.props, "drawn": p.drawn, "at": { "x": p.at.0, "y": p.at.1 }, "inst": p.inst, "drawingId": p.drawing_id }));
        Ok(format!("inst-{}", self.log.borrow().len()))
    }
    fn pick_file(&mut self, extensions: &[String], title: &str) -> Option<PickedFile> {
        self.put(json!({ "h": "pickFile", "extensions": extensions, "title": title }));
        self.pick.clone()
    }
    fn subscriptions_changed(&mut self) {
        self.put(json!({ "h": "subscriptionsChanged" }));
    }
    fn watchdog(&mut self, t: Trip) {
        self.put(json!({ "h": "watchdog", "kind": match t { Trip::Stuck { .. } => "stuck", Trip::Memory { .. } => "memory" } }));
    }
    fn diagnostics(&mut self) -> bool {
        self.diagnostics
    }
    fn app_commands(&mut self) -> Vec<Value> {
        self.app_commands.clone()
    }
    fn app_run(&mut self, id: &str) -> Result<(), String> {
        self.put(json!({ "h": "appRun", "id": id }));
        Ok(())
    }
    fn app_set(&mut self, what: &AppSet) -> Result<(), String> {
        self.put(json!({ "h": "appSet", "what": what.to_json() }));
        Ok(())
    }
    fn printed(&mut self, level: &str, text: &str) {
        self.put(json!({ "h": "printed", "level": level, "text": text }));
    }
}

/// Ops as the plugin sent them keep their bytes as `$u8`; nothing to do here, but this is where a different spelling would be turned.
fn adopt_ops(ops: &Value) -> Value {
    ops.clone()
}

/// A value from a golden, with its typed arrays (`{"$u8": [numbers]}`) turned into the form the engine hands over (`{"$u8": "<base64>"}`).
pub fn wire_from_golden(v: &Value) -> Value {
    match v {
        Value::Object(o) if o.get("$u8").is_some_and(Value::is_array) => {
            let bytes: Vec<u8> = o["$u8"].as_array().unwrap().iter().map(|n| n.as_u64().unwrap_or(0) as u8).collect();
            crate::wire::u8_value(o.get("t").and_then(Value::as_str).unwrap_or("Uint8Array"), &bytes)
        }
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), wire_from_golden(x))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(wire_from_golden).collect()),
        _ => v.clone(),
    }
}

/// The other way: bytes in the engine's form as the golden writes them.
pub fn golden_from_wire(v: &Value) -> Value {
    match v {
        Value::Object(o) if o.get("$u8").is_some_and(Value::is_string) => {
            let bytes = crate::wire::bytes_of(v).unwrap_or_default();
            json!({ "$u8": bytes.iter().map(|b| json!(*b)).collect::<Vec<_>>(), "t": o.get("t").cloned().unwrap_or(json!("Uint8Array")) })
        }
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), golden_from_wire(x))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(golden_from_wire).collect()),
        _ => v.clone(),
    }
}

/// Two values are the same when their numbers are equal as numbers (5 and 5.0) and their objects have the same keys, in any order.
pub fn same(a: &Value, b: &Value) -> Result<(), String> {
    fn go(a: &Value, b: &Value, path: &mut Vec<String>) -> Result<(), String> {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => {
                let (x, y) = (x.as_f64().unwrap_or(f64::NAN), y.as_f64().unwrap_or(f64::NAN));
                if x == y || (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0) { Ok(()) } else { Err(format!("{}: {x} vs {y}", path.join("."))) }
            }
            (Value::Object(x), Value::Object(y)) => {
                for (k, v) in x {
                    path.push(k.clone());
                    match y.get(k) {
                        Some(w) => go(v, w, path)?,
                        None => return Err(format!("{}: only in the first", path.join("."))),
                    }
                    path.pop();
                }
                for k in y.keys() {
                    if !x.contains_key(k) {
                        path.push(k.clone());
                        return Err(format!("{}: only in the second", path.join(".")));
                    }
                }
                Ok(())
            }
            (Value::Array(x), Value::Array(y)) => {
                if x.len() != y.len() {
                    return Err(format!("{}: {} items vs {}", path.join("."), x.len(), y.len()));
                }
                for (i, (v, w)) in x.iter().zip(y).enumerate() {
                    path.push(i.to_string());
                    go(v, w, path)?;
                    path.pop();
                }
                Ok(())
            }
            _ if a == b => Ok(()),
            _ => Err(format!("{}: {} vs {}", path.join("."), short(a), short(b))),
        }
    }
    fn short(v: &Value) -> String {
        let s = v.to_string();
        if s.len() > 160 { format!("{}...", &s[..160]) } else { s }
    }
    go(a, b, &mut Vec::new())
}
