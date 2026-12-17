//! Exporting with a plugin (`src/plugins/PluginExportDialog.tsx` and `export.ts`): a small window that asks which frames and what size (and the
//! plugin's own options), then Frameling draws the frames exactly as the canvas shows them, hands them to the plugin, and writes the files the
//! plugin hands back. The plugin never touches the disk.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

use egui::{Context, Id};
use fl_export::plan::{plan_export, scale_choices};
use fl_export::run::{draw_frames, Progress, RunCtx, Stop};
use fl_export::settings::{ExportSettings, RangeKind};
use fl_plugins::options::clean_values;
use fl_plugins::runtime::{ExportFrame, ExporterDef, OutFile, ReqId};
use serde_json::{json, Map, Value};

use super::options_ui::{field, select, Mode};
use super::Plugins;
use crate::app::ask::{Action, Kind as AskKind, ToastOpts};
use crate::app::files::ui::{self, Kind};
use crate::app::prefs::widgets::Cx;
use crate::app::shell::Shell;

const W: f32 = 430.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Range {
    All,
    Clip(String),
    Frame,
}

impl Range {
    fn key(&self) -> String {
        match self {
            Range::All => "all".into(),
            Range::Clip(id) => format!("clip:{id}"),
            Range::Frame => "frame".into(),
        }
    }
    fn from_key(k: &str) -> Range {
        match k {
            "frame" => Range::Frame,
            k if k.starts_with("clip:") => Range::Clip(k[5..].to_string()),
            _ => Range::All,
        }
    }
}

#[derive(Clone, Debug)]
enum Target {
    File(PathBuf),
    Folder(PathBuf),
}

/// What the worker thread hands back: the frames, and what the plugin is told about them.
struct Drawn {
    frames: Vec<ExportFrame>,
    info: Value,
}

struct Drawing {
    rx: Receiver<Result<Drawn, String>>,
    progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
    target: Target,
}

enum Stage {
    Form,
    /// The frames are being drawn, on a thread of their own so the window keeps turning.
    Drawing(Drawing),
    /// The plugin has the frames and is making the files.
    Making { req: ReqId, target: Target },
}

pub struct ExportWin {
    pid: String,
    pname: String,
    def: ExporterDef,
    range: Range,
    scale: f64,
    options: Value,
    drafts: HashMap<String, String>,
    error: Option<String>,
    stage: Stage,
    // What the drawing says, read when the window opened.
    length: usize,
    clips: Vec<(String, String)>,
    scales: Vec<f64>,
    size: (f64, f64),
}

fn options_file() -> Option<PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("plugins").join("export-options.json"))
}

/// What was set for this exporter last time, checked against what it describes now.
fn remembered(pid: &str, eid: &str, options: &[Value]) -> Value {
    let all: Value = options_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    clean_values(options, all.get(format!("{pid}:{eid}")))
}

fn remember(pid: &str, eid: &str, values: &Value) {
    let Some(f) = options_file() else { return };
    let mut all: Map<String, Value> = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    all.insert(format!("{pid}:{eid}"), values.clone());
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    crate::app::shell::prefs::write_atomic(&f, serde_json::to_string_pretty(&Value::Object(all)).unwrap_or_default().as_bytes());
}

/// The clips as an exporter is told about them (`exportClips`).
pub fn export_clips(doc: &Value) -> Value {
    let word = |c: &Value| match c.get("direction").and_then(Value::as_str) {
        Some(d @ ("reverse" | "pingpong" | "pingpong-reverse")) => d.to_string(),
        _ => "forward".to_string(),
    };
    let repeat = |c: &Value| c.get("repeat").and_then(Value::as_f64).filter(|n| n.is_finite()).map(f64::round).filter(|n| (1.0..=999.0).contains(n)).unwrap_or(1.0);
    Value::Array(
        fl_doc::jv::list(doc, "clips")
            .iter()
            .map(|c| json!({ "name": c.get("name").cloned().unwrap_or(Value::Null), "start": c.get("start").cloned().unwrap_or(Value::Null), "end": c.get("end").cloned().unwrap_or(Value::Null), "loop": c.get("loop").cloned().unwrap_or(Value::Null), "direction": word(c), "repeat": fl_plugins::js::num(repeat(c)) }))
            .collect(),
    )
}

impl Plugins {
    /// "Export <name>..." was chosen: the window opens.
    pub fn open_export(&self, pid: &str, pname: &str, def: &ExporterDef) {
        if self.export.borrow().is_some() {
            return;
        }
        let st = self.shared.store.borrow();
        let doc = st.root_doc().into_owned();
        let length = fl_export::plan::doc_length(&doc);
        let scales = scale_choices(&doc);
        let clips: Vec<(String, String)> = fl_doc::jv::list(&doc, "clips").iter().map(|c| (c.get("id").and_then(Value::as_str).unwrap_or("").to_string(), c.get("name").and_then(Value::as_str).unwrap_or("").to_string())).collect();
        let first_clip = clips.first().map(|c| c.0.clone());
        *self.export.borrow_mut() = Some(ExportWin {
            pid: pid.to_string(),
            pname: pname.to_string(),
            def: def.clone(),
            range: if length > 1 { Range::All } else { Range::Frame },
            scale: if scales.contains(&1.0) { 1.0 } else { scales.first().copied().unwrap_or(1.0) },
            options: remembered(pid, &def.id, &def.options),
            drafts: HashMap::new(),
            error: None,
            stage: Stage::Form,
            length,
            clips,
            scales,
            size: (fl_doc::doc::num(&doc, "width"), fl_doc::doc::num(&doc, "height")),
        });
        let _ = first_clip;
        self.shared.ctx.request_repaint();
    }

    fn emit_export(&self, name: &'static str, payload: Value) {
        for rt in self.mgr.borrow_mut().runtimes.values_mut() {
            let p = payload.clone();
            rt.emit(name, move || p);
        }
    }

    /// Asks where to put it, then starts drawing the frames.
    fn start_export(&self, w: &mut ExportWin) {
        w.error = None;
        if !self.mgr.borrow().runtimes.contains_key(&w.pid) {
            w.error = Some(format!("\"{}\" is turned off.", w.pname));
            return;
        }
        let (doc, blobs, frame) = {
            let st = self.shared.store.borrow();
            let mut doc = st.root_doc().into_owned();
            crate::app::files::names::name_after_file(&mut doc, st.ui().file_path.as_deref());
            (doc, st.blobs.clone(), st.ui().frame.max(0.0) as usize)
        };
        let settings = ExportSettings {
            format: "pngseq".into(),
            range: match w.range {
                Range::All => RangeKind::All,
                Range::Clip(_) => RangeKind::Clip,
                Range::Frame => RangeKind::Frame,
            },
            clip_id: if let Range::Clip(id) = &w.range { Some(id.clone()) } else { None },
            scale: w.scale,
            transparent: w.def.transparent,
            ..ExportSettings::default()
        };
        let mut plan = plan_export(&doc, &settings, frame);
        if let Some(p) = &plan.problem {
            w.error = Some(p.clone());
            return;
        }
        // A clip that plays another way is told to the plugin as its settings, so the pictures stay in plain order.
        plan.order = None;
        let target = match pick_target(&w.def, &plan.name) {
            Some(t) => t,
            None => return,
        };
        let (tx, rx) = channel();
        let progress = Arc::new(Mutex::new(Progress { done: 0, total: plan.count, label: "Getting ready".into() }));
        let cancel = Arc::new(AtomicBool::new(false));
        let (p2, c2, ctx) = (progress.clone(), cancel.clone(), self.shared.ctx.clone());
        let name = plan.name.clone();
        std::thread::Builder::new()
            .name("plugin-export".into())
            .spawn(move || {
                let wake = ctx.clone();
                let report = |p: Progress| {
                    *p2.lock().unwrap() = p;
                    wake.request_repaint();
                };
                let threads = std::thread::available_parallelism().map(|n| (n.get() / 2).clamp(1, 4) as u16).unwrap_or(1);
                let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    match draw_frames(&RunCtx { doc: &doc, blobs: &blobs, settings: &settings, current_frame: frame, cancel: &c2, progress: &report, threads }) {
                        Ok((plan, raw)) => {
                            let numbers: Vec<usize> = raw.iter().map(|f| f.frame).collect();
                            let frames: Vec<ExportFrame> = raw.into_iter().map(|f| ExportFrame { width: f.width, height: f.height, data: f.rgba }).collect();
                            let info = json!({
                                "name": name,
                                "fps": fl_doc::jv::f_or(&doc, "fps", 12.0),
                                "width": plan.width,
                                "height": plan.height,
                                "scale": settings.scale,
                                "frameNumbers": numbers,
                                "clips": export_clips(&doc),
                                "markers": fl_doc::jv::list(&doc, "markers").iter().map(|m| json!({ "name": m.get("name").cloned().unwrap_or(Value::Null), "frame": m.get("frame").cloned().unwrap_or(Value::Null) })).collect::<Vec<_>>(),
                            });
                            Ok(Drawn { frames, info })
                        }
                        Err(Stop::Cancelled) => Err(String::new()),
                        Err(Stop::Problem(p)) => Err(p),
                    }
                }))
                .unwrap_or_else(|_| Err("Something went wrong while drawing the frames. Please try again.".into()));
                let _ = tx.send(out);
                ctx.request_repaint();
            })
            .expect("a thread to export on");
        w.stage = Stage::Drawing(Drawing { rx, progress, cancel, target });
        self.emit_export("export.started", json!({ "format": format!("plugin:{}:{}", w.pid, w.def.id), "name": w.def.label }));
    }

    /// The files came back (or the plugin said why not): write them where the person said.
    pub fn export_finished(&self, pid: &str, req: ReqId, result: Result<Vec<OutFile>, String>, shell: &mut Shell) {
        let mut slot = self.export.borrow_mut();
        let Some(w) = slot.as_mut() else { return };
        let Stage::Making { req: want, target, .. } = &w.stage else { return };
        if w.pid != pid || *want != req {
            return;
        }
        let target = target.clone();
        let event = json!({ "format": format!("plugin:{}:{}", w.pid, w.def.id), "name": w.def.label });
        let outcome = result.and_then(|files| write_files(&w.pname, &w.def, &target, &files));
        match outcome {
            Ok((shown, first)) => {
                let mut e = event.clone();
                e["ok"] = json!(true);
                e["cancelled"] = json!(false);
                self.emit_export("export.finished", e);
                let name = first.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                shell.asks.toast(&format!("Exported {name}."), ToastOpts { kind: Some(AskKind::Success), action: Some(Action::new("Show in folder", move || crate::app::files::saver::show_in_folder(&shown))), duration_ms: Some(9000), ..Default::default() });
                *slot = None;
            }
            Err(e) => {
                let mut ev = event;
                ev["ok"] = json!(false);
                ev["error"] = json!(e.chars().take(200).collect::<String>());
                drop(slot);
                self.emit_export("export.finished", ev);
                if let Some(w) = self.export.borrow_mut().as_mut() {
                    w.stage = Stage::Form;
                    w.error = Some(e);
                }
            }
        }
    }

    /// Once a frame: the window, and moving on when the frames are drawn.
    pub fn show_export(self: &Rc<Self>, ctx: &Context, shell: &mut Shell) {
        // Frames drawn: hand them to the plugin.
        let ready = {
            let mut slot = self.export.borrow_mut();
            let Some(w) = slot.as_mut() else { return };
            match &w.stage {
                Stage::Drawing(d) => match d.rx.try_recv() {
                    Ok(r) => Some((r, d.target.clone())),
                    Err(TryRecvError::Empty) => {
                        ctx.request_repaint_after(std::time::Duration::from_millis(60));
                        None
                    }
                    Err(TryRecvError::Disconnected) => Some((Err("The drawing stopped. Please try again.".into()), d.target.clone())),
                },
                _ => None,
            }
        };
        if let Some((r, target)) = ready {
            let mut slot = self.export.borrow_mut();
            let Some(w) = slot.as_mut() else { return };
            match r {
                Ok(drawn) => {
                    let options = clean_values(&w.def.options, Some(&w.options));
                    remember(&w.pid, &w.def.id, &options);
                    let sent = self.mgr.borrow_mut().runtimes.get_mut(&w.pid).map(|rt| rt.run_export(&w.def.id, drawn.frames, drawn.info, Some(&options)));
                    match sent {
                        Some(Ok(req)) => w.stage = Stage::Making { req, target },
                        Some(Err(e)) => {
                            w.stage = Stage::Form;
                            w.error = Some(e);
                        }
                        None => {
                            w.stage = Stage::Form;
                            w.error = Some(format!("\"{}\" is turned off.", w.pname));
                        }
                    }
                }
                Err(e) => {
                    w.stage = Stage::Form;
                    // A cancel says nothing.
                    w.error = (!e.is_empty()).then_some(e);
                    if w.error.is_none() {
                        let ev = json!({ "format": format!("plugin:{}:{}", w.pid, w.def.id), "name": w.def.label, "ok": false, "cancelled": true });
                        drop(slot);
                        self.emit_export("export.finished", ev);
                    }
                }
            }
        }
        // The window.
        let (pal, look) = (shell.palette().clone(), shell.look());
        let mut slot = self.export.borrow_mut();
        let Some(w) = slot.as_mut() else { return };
        // A plugin turned off while the window is open (or while it works) ends it.
        if matches!(w.stage, Stage::Making { .. }) && !self.mgr.borrow().runtimes.contains_key(&w.pid) {
            w.stage = Stage::Form;
            w.error = Some(format!("\"{}\" was turned off.", w.pname));
        }
        let busy = !matches!(w.stage, Stage::Form);
        let mut close = false;
        let mut go = false;
        let mut learn = false;
        ui::raise(ctx, "plugin-export");
        if ui::backdrop(ctx, &pal, "plugin-export") || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            close = true;
        }
        let mut cx = Cx { pal: &pal, look, icons: shell.icons_mut() };
        let (progress, kind) = match &w.stage {
            Stage::Drawing(d) => (Some(d.progress.lock().unwrap().clone()), 0),
            Stage::Making { .. } => (Some(Progress { done: 0, total: 0, label: format!("{} is making the files", w.pname) }), 1),
            Stage::Form => (None, 2),
        };
        let _ = kind;
        ui::window(ctx, &mut cx, "plugin-export", W, true, |ui, cx| {
            let (pal, look) = (cx.pal.clone(), cx.look);
            let m = look.metrics();
            let inner = W - 44.0;
            egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 6 }).show(ui, |ui| {
                ui.set_width(inner);
                ui::words(ui, &format!("Export {}", w.def.label), 800, 17.0, pal.text, look, inner);
                ui::gap(ui, 8.0);
                let by = match &w.def.description {
                    Some(d) if !d.is_empty() => format!("From the {} plugin. {d}", w.pname),
                    _ => format!("From the {} plugin.", w.pname),
                };
                ui::words(ui, &by, 400, m.fs - 1.0, pal.faint, look, inner);
                ui::gap(ui, 12.0);
                ui::words(ui, "Frames", 700, m.fs, pal.text, look, inner);
                ui::gap(ui, 4.0);
                let mut opts: Vec<(String, String)> = vec![("all".into(), format!("The whole animation ({} frames)", w.length))];
                for (id, name) in &w.clips {
                    opts.push((format!("clip:{id}"), format!("Clip: {name}")));
                }
                opts.push(("frame".into(), "Just this frame".into()));
                if let Some(v) = select(ui, cx, Id::unique("plugin-export-range"), &opts, &w.range.key(), inner.min(320.0), !busy) {
                    w.range = Range::from_key(&v);
                }
                ui::gap(ui, 10.0);
                ui::words(ui, "Size", 700, m.fs, pal.text, look, inner);
                ui::gap(ui, 4.0);
                let sizes: Vec<(String, String)> = w
                    .scales
                    .iter()
                    .map(|s| (format!("{s}"), format!("{} x {} ({})", (w.size.0 * s).round(), (w.size.1 * s).round(), if *s < 1.0 { format!("{}%", (s * 100.0).round()) } else { format!("{s}x") })))
                    .collect();
                if let Some(v) = select(ui, cx, Id::unique("plugin-export-size"), &sizes, &format!("{}", w.scale), inner.min(320.0), !busy) {
                    w.scale = v.parse().unwrap_or(w.scale);
                }
                ui::gap(ui, 12.0);
                if !w.def.options.is_empty() {
                    ui::words(ui, &format!("{} options", w.pname), 700, m.fs, pal.faint, look, inner);
                    ui::gap(ui, 6.0);
                    let key = format!("{}:{}", w.pid, w.def.id);
                    for o in w.def.options.clone() {
                        let id = o["id"].as_str().unwrap_or("").to_string();
                        let cur = w.options.get(&id).cloned().filter(|v| !v.is_null()).unwrap_or_else(|| o["default"].clone());
                        if busy {
                            continue;
                        }
                        if let Some(v) = field(ui, cx, &key, &o, &cur, &mut w.drafts, Mode::Live, inner) {
                            if let Some(map) = w.options.as_object_mut() {
                                map.insert(id, v);
                            }
                        }
                    }
                }
                if let Some(p) = &progress {
                    ui::words(ui, &format!("{}...", p.label), 400, m.fs, pal.text, look, inner);
                    ui::gap(ui, 4.0);
                    let (r, _) = ui.allocate_exact_size(egui::vec2(inner, 8.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 4.0, pal.bg);
                    let f = if p.total > 0 { (p.done as f32 / p.total as f32).clamp(0.0, 1.0) } else { 0.5 };
                    ui.painter().rect_filled(egui::Rect::from_min_size(r.min, egui::vec2(r.width() * f, r.height())), 4.0, pal.sunny);
                    ui::gap(ui, 8.0);
                }
                if let Some(e) = &w.error {
                    ui::words(ui, e, 600, m.fs, pal.danger, look, inner);
                    ui::gap(ui, 8.0);
                }
                ui::gap(ui, 4.0);
                ui::line(ui, &pal, inner);
                ui::gap(ui, 10.0);
            });
            egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 22, top: 0, bottom: 16 }).show(ui, |ui| {
                ui.set_width(inner);
                ui.horizontal(|ui| {
                    if ui::btn_icon(ui, cx, Id::unique("plugin-export-learn"), "help", "Learn more", Kind::Quiet) {
                        learn = true;
                    }
                    ui::right_aligned(ui, inner - 120.0, 34.0, |ui| {
                        if ui::btn(ui, cx, Id::unique("plugin-export-go"), "Export", Kind::Primary, !busy) {
                            go = true;
                        }
                        ui.add_space(8.0);
                        if ui::btn(ui, cx, Id::unique("plugin-export-cancel"), "Cancel", Kind::Plain, true) {
                            close = true;
                        }
                    });
                });
            });
        });
        if learn {
            drop(slot);
            self.hub.run_command("help.contents");
            return;
        }
        if go {
            let mut win = slot.take().expect("the window");
            drop(slot);
            self.start_export(&mut win);
            *self.export.borrow_mut() = Some(win);
            return;
        }
        if close {
            if let Some(w) = slot.as_mut() {
                match &w.stage {
                    Stage::Drawing(d) => {
                        d.cancel.store(true, Ordering::Relaxed);
                    }
                    Stage::Making { .. } => {
                        // The plugin is told to stop by being left alone: what it hands back is not written.
                    }
                    Stage::Form => {}
                }
            }
            *slot = None;
        }
    }
}

/// Where to put the files: a folder for a plugin that makes several, else one file. With `FRAMELING_AUTOMATION_DIR` set the question is skipped.
fn pick_target(def: &ExporterDef, name: &str) -> Option<Target> {
    let ext = def.extension.as_str();
    if let Some(dir) = std::env::var_os("FRAMELING_AUTOMATION_DIR").map(PathBuf::from) {
        let _ = std::fs::create_dir_all(&dir);
        return Some(if def.multiple { Target::Folder(dir) } else { Target::File(dir.join(format!("{name}.{ext}"))) });
    }
    if def.multiple {
        return crate::app::files::picker::Picker::new().set_title(format!("Choose a folder for {}", def.label)).pick_folder().map(Target::Folder);
    }
    let picked = crate::app::files::picker::Picker::new().set_title(format!("Export {}", def.label)).set_file_name(format!("{name}.{ext}")).add_filter(&def.label, &[ext]).save_file()?;
    let has = picked.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext));
    Some(Target::File(if has { picked } else { PathBuf::from(format!("{}.{ext}", picked.display())) }))
}

/// Writes what the plugin made. Gives the place to show, and the first file.
fn write_files(pname: &str, def: &ExporterDef, target: &Target, files: &[OutFile]) -> Result<(PathBuf, PathBuf), String> {
    match target {
        Target::File(path) => {
            if files.len() != 1 {
                return Err(format!("\"{pname}\" made {} files, but this export saves one.", files.len()));
            }
            std::fs::write(path, &files[0].bytes).map_err(|e| crate::app::files::saver::friendly(&e, "save"))?;
            Ok((path.clone(), path.clone()))
        }
        Target::Folder(dir) => {
            let there: Vec<String> = files.iter().filter(|f| dir.join(&f.name).exists()).map(|f| f.name.clone()).collect();
            if !there.is_empty() && std::env::var_os("FRAMELING_AUTOMATION_DIR").is_none() {
                let message = if there.len() == 1 { format!("There's already a file called \"{}\" in that folder.", there[0]) } else { format!("{} of these files are already in that folder.", there.len()) };
                let yes = crate::app::files::picker::message().set_level(rfd::MessageLevel::Warning).set_title("Replace it?").set_description(format!("{message}\n\nReplace it with the new one?")).set_buttons(rfd::MessageButtons::YesNo).show() == rfd::MessageDialogResult::Yes;
                if !yes {
                    return Err("Nothing was saved.".into());
                }
            }
            let _ = std::fs::create_dir_all(dir);
            let mut first = dir.clone();
            for (i, f) in files.iter().enumerate() {
                let p = dir.join(&f.name);
                std::fs::write(&p, &f.bytes).map_err(|e| crate::app::files::saver::friendly(&e, "save"))?;
                if i == 0 {
                    first = p;
                }
            }
            let _ = def;
            Ok((first.clone(), first))
        }
    }
}
