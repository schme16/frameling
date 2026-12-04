//! A scripted pen for pictures, clips and timing: `FRAMELING_DAB_DEMO=script.json frameling` opens a made-up pixel drawing, picks the
//! pixel brush, and draws the script's strokes through the same path a real pen takes (the tool is told what the pen did, one frame at a
//! time), then says how long the frames took and quits.
//!
//! ```json
//! { "doc": {"width": 3840, "height": 2160, "pixelSize": 1, "background": "#ffffff"},
//!   "brush": { ...a dab brush as it is saved... }, "colour": "#d64034", "back": "#ffc94a",
//!   "strokes": [ {"path": [[x, y, pressure], ...], "speed": 3.0, (or "events": [[ms, x, y, pressure], ...]) "brush": {...optional...}, "colour": "#..."} ],
//!   "zoom": 1.0, "eventMs": 4, "frameMs": 16.667,
//!   "frames": "dir", "shot": "after.png", "report": "times.json" }
//! ```
//!
//! `speed` is pixels per millisecond along the path. With no `frameMs` the pen runs on the real clock (what the timing wants); with it
//! the pen moves that much each frame whatever the frame took (what a clip wants, with `frames` writing a picture of every frame).

use fl_doc::store::Store;
use fl_pen::buttons::PointerType;
use fl_pen::stream::{Out, ToolPointer};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Instant;

struct Stroke {
    /// The pen's samples, each at its own time (ms from the stroke's start).
    events: Vec<(f64, ToolPointer)>,
    brush: Option<Value>,
    colour: Option<String>,
    /// Another tool for this stroke (`soft-brush`, `smudge`, `charcoal`...), and its options (`medium`, `paper`, `size`, `hardness`, `flow`).
    tool: Option<String>,
    media: Option<Value>,
}

/// A sweep of the view after the strokes: the zoom and the pan go through these keys, one step a frame, and the frames are timed.
struct Sweep {
    frames: usize,
    zoom: Vec<f64>,
    pan: Vec<(f64, f64)>,
    /// Zoom about a point: the document point and the screen point it stays on (the pan is then worked out from the zoom).
    anchor: Option<((f64, f64), (f64, f64))>,
}

enum Stage {
    /// Waiting for the canvas to be up (a few frames).
    Start(u32),
    /// Drawing stroke `i`, `at` ms in; whether the pen is down yet.
    Stroke { i: usize, at: f64, down: bool, next: usize },
    /// The stroke is on the page; a few frames to settle before the next.
    Settle { i: usize, left: u32 },
    /// Moving the view, frame `i`.
    Sweep(usize),
    /// The last picture is being taken.
    Closing(u32),
    Done,
}

pub struct Demo {
    strokes: Vec<Stroke>,
    stage: Stage,
    event_ms: f64,
    frame_ms: Option<f64>,
    frames_dir: Option<PathBuf>,
    shot: Option<PathBuf>,
    report: Option<PathBuf>,
    zoom: Option<f64>,
    last: Option<Instant>,
    /// Wall time between frames while a stroke was going, and what the app itself spent (the card's wait left out), in ms.
    walls: Vec<f64>,
    cpus: Vec<f64>,
    /// The stroke the pictures are of now, and which picture of it this is.
    cur: (usize, usize),
    /// What sending the card its rows cost each frame, what the tool's own work cost each frame, and what a frame with no stroke cost.
    pub live_ms: Vec<f64>,
    pub apply_ms: Vec<f64>,
    idle: Vec<f64>,
    /// The frames right after a stroke ended: the layer is written and the page is drawn again with it.
    after: Vec<f64>,
    /// The first of those frames after each stroke: the one the pen lift lands in.
    lift: Vec<f64>,
    /// The wall time of the same frames (the card's wait in).
    lift_wall: Vec<f64>,
    /// Where in `apply_ms` each stroke's pen-down frame is: the frame the stroke starts from the drawing.
    down_at: Vec<usize>,
    /// The wall time of the last of the settling frames: nothing changed in it, so what any frame costs here at least.
    floor_wall: Vec<f64>,
    /// The tool the script starts on, the sweep, and what its frames cost (wall time between frames, what the app spent).
    tool: String,
    sweep: Option<Sweep>,
    sweep_walls: Vec<f64>,
    sweep_cpus: Vec<f64>,
    /// What building the picture's scene cost on each sweep frame, in ms (`note_scene`).
    sweep_scene: Vec<f64>,
}

fn mouse_at(x: f64, y: f64, time: f64) -> ToolPointer {
    ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time, tilt_x: None, tilt_y: None, twist: None }
}

fn pen_at(x: f64, y: f64, pressure: f64, time: f64) -> ToolPointer {
    ToolPointer { x, y, pressure, has_pressure: true, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Pen, time, tilt_x: None, tilt_y: None, twist: None }
}

impl Demo {
    /// Reads the script and makes the drawing it asks for. None when there is no script (or it cannot be read, which it says).
    pub fn from_env(store: &mut Store, draw: &mut crate::app::draw::Draw) -> Option<Demo> {
        let path = std::env::var_os("FRAMELING_DAB_DEMO")?;
        let text = std::fs::read_to_string(&path).map_err(|e| eprintln!("dab demo: {e}")).ok()?;
        let s: Value = serde_json::from_str(&text).map_err(|e| eprintln!("dab demo: {e}")).ok()?;
        let n = |v: &Value, d: f64| v.as_f64().unwrap_or(d);
        let tool_id = s["tool"].as_str().unwrap_or(super::TOOL_ID).to_string();
        let sweep = s["sweep"].as_object().map(|o| {
            let nums = |k: &str| o.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).unwrap_or_default();
            let pan = nums("pan").chunks(2).filter(|c| c.len() == 2).map(|c| (c[0], c[1])).collect();
            let a = nums("anchor");
            Sweep { frames: o.get("frames").and_then(Value::as_u64).unwrap_or(120) as usize, zoom: nums("zoom"), pan, anchor: (a.len() == 4).then(|| ((a[0], a[1]), (a[2], a[3]))) }
        });
        let (w, h) = (n(&s["doc"]["width"], 1280.0), n(&s["doc"]["height"], 800.0));
        if let Some(file) = s["file"].as_str() {
            // A drawing from a file, for timing a zoom and a pan on the same one Electron measures.
            let bytes = std::fs::read(file).map_err(|e| eprintln!("dab demo: {file}: {e}")).ok()?;
            let loaded = fl_format::load::load_file(&bytes).map_err(|e| eprintln!("dab demo: {file}: {e}")).ok()?;
            store.load(loaded.doc, loaded.blobs, Some("zoom-demo.frameling".into()), None);
            return Some(Demo::make(&s, Vec::new(), tool_id, sweep));
        }
        if s["chalk"].is_object() {
            // A drawing full of chalk lines (vector, paper tooth on each), for timing a zoom and a pan.
            let doc = chalk_doc(&s["chalk"], w, h, s["doc"]["background"].as_str().unwrap_or("#20242b"));
            if let Some(p) = s["chalk"]["write"].as_str() {
                let _ = std::fs::write(p, doc.to_string());
            }
            store.load(doc, Default::default(), Some("chalk-demo.frameling".into()), None);
            store.set_ui_with(|ui| ui.active_layer_id = Some("l1".into()));
            return Some(Demo::make(&s, Vec::new(), tool_id, sweep));
        }
        let mut layer = fl_doc::doc::new_pixel_layer("Pixels", n(&s["doc"]["pixelSize"], 1.0));
        layer["id"] = json!("l1");
        let doc = json!({
            "format": "frameling", "version": 5, "id": "d_dab_demo", "name": "Pixel brush", "width": w, "height": h, "fps": 12, "length": 1,
            "background": s["doc"]["background"].as_str().unwrap_or("#ffffff"), "layers": [layer], "drawings": {}, "clips": [], "markers": [], "swatches": []
        });
        store.load(doc, Default::default(), Some("dab-demo.frameling".into()), None);
        store.set_ui_with(|ui| {
            ui.tool = tool_id.clone();
            ui.active_layer_id = Some("l1".into());
            ui.color = s["colour"].as_str().unwrap_or("#d64034").into();
            ui.fill_color = Some(s["back"].as_str().unwrap_or("#ffc94a").into());
        });
        if s["brush"].is_object() {
            draw.dab.brush = fl_dab::spec::DabBrush::clean(&s["brush"]);
        }
        let event_ms = n(&s["eventMs"], 4.0).max(0.5);
        let strokes = s["strokes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|st| {
                let pts: Vec<[f64; 3]> = st["path"].as_array().into_iter().flatten().map(|p| [n(&p[0], 0.0), n(&p[1], 0.0), n(&p[2], 0.5)]).collect();
                // Either explicit samples `[ms, x, y, pressure]` (so another program can send the same ones), or a path walked at a speed.
                let events = match st["events"].as_array() {
                    Some(e) if st["mouse"].as_bool() == Some(true) => e.iter().map(|q| (n(&q[0], 0.0), mouse_at(n(&q[1], 0.0), n(&q[2], 0.0), n(&q[0], 0.0)))).collect(),
                    Some(e) => e.iter().map(|q| (n(&q[0], 0.0), pen_at(n(&q[1], 0.0), n(&q[2], 0.0), n(&q[3], 0.5), n(&q[0], 0.0)))).collect(),
                    None => sample(&pts, n(&st["speed"], 1.0).max(0.01), event_ms),
                };
                Stroke { events, brush: st.get("brush").filter(|b| b.is_object()).cloned(), colour: st["colour"].as_str().map(String::from), tool: st["tool"].as_str().map(String::from), media: st.get("media").filter(|m| m.is_object()).cloned() }
            })
            .collect();
        Some(Demo::make(&s, strokes, tool_id, sweep))
    }

    fn make(s: &Value, strokes: Vec<Stroke>, tool_id: String, sweep: Option<Sweep>) -> Demo {
        let n = |v: &Value, d: f64| v.as_f64().unwrap_or(d);
        let event_ms = n(&s["eventMs"], 4.0).max(0.5);
        let dir = |k: &str| s[k].as_str().map(PathBuf::from);
        Demo {
            strokes,
            stage: Stage::Start(30),
            event_ms,
            frame_ms: s["frameMs"].as_f64(),
            frames_dir: dir("frames"),
            shot: dir("shot"),
            report: dir("report"),
            zoom: s["zoom"].as_f64(),
            last: None,
            walls: Vec::new(),
            cpus: Vec::new(),
            cur: (0, 0),
            live_ms: Vec::new(),
            apply_ms: Vec::new(),
            idle: Vec::new(),
            after: Vec::new(),
            lift: Vec::new(),
            lift_wall: Vec::new(),
            down_at: Vec::new(),
            floor_wall: Vec::new(),
            tool: tool_id,
            sweep,
            sweep_walls: Vec::new(),
            sweep_cpus: Vec::new(),
            sweep_scene: Vec::new(),
        }
    }

    /// What the canvas spent building this frame's scene: kept while the view is sweeping.
    pub fn note_scene(&mut self, ms: f64) {
        if matches!(self.stage, Stage::Sweep(i) if i > 1) {
            self.sweep_scene.push(ms);
        }
    }

    pub fn zoom(&mut self) -> Option<f64> {
        self.zoom.take()
    }

    /// What the pen does this frame, as the pen path would hand it to the tools. `cpu_ms` is what the last frame cost the app itself.
    pub fn step(&mut self, ctx: &egui::Context, store: &mut Store, draw: &mut crate::app::draw::Draw, drawn: bool, cpu_ms: Option<f64>) -> Vec<Out> {
        ctx.request_repaint();
        let now = Instant::now();
        let wall = self.last.map(|t| now.duration_since(t).as_secs_f64() * 1000.0).unwrap_or(0.0);
        self.last = Some(now);
        let mut outs = Vec::new();
        let default_tool = self.tool.clone();
        let stroke_tool = match &self.stage {
            Stage::Stroke { i, .. } => self.strokes[*i].tool.clone().unwrap_or(default_tool),
            _ => default_tool,
        };
        let tool = || stroke_tool.clone();
        match &mut self.stage {
            Stage::Start(left) => {
                if drawn && *left < 20 {
                    if let Some(c) = cpu_ms {
                        self.idle.push(c);
                    }
                }
                if drawn {
                    *left = left.saturating_sub(1);
                }
                if *left == 0 {
                    self.stage = Stage::Settle { i: 0, left: 0 };
                }
            }
            Stage::Settle { i, left } => {
                if *left > 0 {
                    if *left == 1 {
                        self.floor_wall.push(wall);
                    }
                    if let Some(c) = cpu_ms {
                        self.after.push(c);
                        if *left == 3 && *i > 0 {
                            self.lift.push(c);
                            self.lift_wall.push(wall);
                        }
                    }
                    *left -= 1;
                    self.shoot(ctx);
                } else if *i >= self.strokes.len() {
                    self.stage = if self.sweep.is_some() { Stage::Sweep(0) } else { Stage::Closing(if self.shot.is_some() { 8 } else { 2 }) };
                } else {
                    let i = *i;
                    if let Some(b) = &self.strokes[i].brush {
                        draw.dab.brush = fl_dab::spec::DabBrush::clean(b);
                    }
                    if let Some(c) = self.strokes[i].colour.clone() {
                        store.set_ui_with(|ui| ui.color = c);
                    }
                    if let Some(t) = self.strokes[i].tool.clone() {
                        store.set_ui_with(|ui| ui.tool = t);
                    }
                    if let Some(m) = self.strokes[i].media.clone() {
                        draw.media_demo(&m);
                    }
                    self.cur = (i, 0);
                    self.stage = Stage::Stroke { i, at: -self.event_ms, down: false, next: 0 };
                }
            }
            Stage::Stroke { i, at, down, next } => {
                self.walls.push(wall);
                if let Some(c) = cpu_ms {
                    self.cpus.push(c);
                }
                let events = &self.strokes[*i].events;
                *at += self.frame_ms.unwrap_or(wall.max(1.0));
                let last = events.len() - 1;
                while *next <= last && (events[*next].0 <= *at || !*down) {
                    let (_, p) = events[*next];
                    if !*down {
                        self.down_at.push(self.apply_ms.len());
                        outs.push(Out::Down { ptr: p, tool: tool(), restore: None, pick: false, right_click: false, filtered: false, meaning: None });
                        *down = true;
                    } else if *next == last {
                        outs.push(Out::Up { ptr: p, tool: tool(), restore: None });
                    } else {
                        outs.push(Out::Move { ptr: p, catch_up: false });
                    }
                    *next += 1;
                }
                if *next > last {
                    self.stage = Stage::Settle { i: *i + 1, left: 3 };
                }
                self.shoot(ctx);
            }
            Stage::Sweep(i) => {
                let idx = *i;
                *i += 1;
                if let Some(sw) = &self.sweep {
                    if idx > 0 {
                        self.sweep_walls.push(wall);
                        if let Some(c) = cpu_ms {
                            self.sweep_cpus.push(c);
                        }
                    }
                    let t = (idx as f64 / (sw.frames.max(2) - 1) as f64).min(1.0);
                    let at = |keys: &[f64]| -> Option<f64> {
                        if keys.is_empty() {
                            return None;
                        }
                        let x = t * (keys.len() - 1) as f64;
                        let k = (x.floor() as usize).min(keys.len() - 1);
                        let (a, b) = (keys[k], keys[(k + 1).min(keys.len() - 1)]);
                        Some(a + (b - a) * (x - k as f64))
                    };
                    let zoom = at(&sw.zoom);
                    let (mut px, mut py) = (at(&sw.pan.iter().map(|p| p.0).collect::<Vec<_>>()), at(&sw.pan.iter().map(|p| p.1).collect::<Vec<_>>()));
                    if let (Some(((dx, dy), (sx, sy))), Some(z)) = (sw.anchor, zoom) {
                        px = Some(sx - dx * z);
                        py = Some(sy - dy * z);
                    }
                    store.set_ui_with(|ui| {
                        if let Some(z) = zoom {
                            ui.zoom = z;
                        }
                        if let Some(x) = px {
                            ui.pan_x = x;
                        }
                        if let Some(y) = py {
                            ui.pan_y = y;
                        }
                    });
                    let done = idx + 1 >= sw.frames;
                    self.cur = (999, idx);
                    self.shoot(ctx);
                    if done {
                        self.stage = Stage::Closing(if self.shot.is_some() { 30 } else { 2 });
                    }
                }
            }
            Stage::Closing(left) => {
                if *left == 4 {
                    if let Some(path) = self.shot.clone() {
                        shot(ctx, path);
                    }
                }
                if *left == 0 {
                    self.finish(ctx);
                    self.stage = Stage::Done;
                } else {
                    *left -= 1;
                }
            }
            Stage::Done => {}
        }
        outs
    }

    /// A picture of this frame, when the clip wants every frame.
    fn shoot(&mut self, ctx: &egui::Context) {
        if let Some(dir) = &self.frames_dir {
            let _ = std::fs::create_dir_all(dir);
            shot(ctx, dir.join(format!("s{}-{:04}.png", self.cur.0, self.cur.1)));
            self.cur.1 += 1;
        }
    }

    fn finish(&mut self, ctx: &egui::Context) {
        let stats = |v: &[f64]| {
            let mut s: Vec<f64> = v.iter().copied().filter(|x| *x > 0.0).collect();
            s.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let at = |q: f64| s.get(((s.len() as f64 - 1.0) * q).round() as usize).copied().unwrap_or(0.0);
            json!({"frames": s.len(), "median": at(0.5), "p95": at(0.95), "max": at(1.0), "over20": s.iter().filter(|x| **x > 20.0).count()})
        };
        let report = json!({"sweep_scene_ms": stats(&self.sweep_scene), "sweep_wall": stats(&self.sweep_walls), "sweep_cpu": stats(&self.sweep_cpus), "wall": stats(&self.walls[1.min(self.walls.len())..]), "cpu": stats(&self.cpus), "idle_cpu": stats(&self.idle), "after_stroke_cpu": stats(&self.after), "lift_frame_cpu": stats(&self.lift), "lift_frames_ms": self.lift, "lift_wall": stats(&self.lift_wall), "floor_wall": stats(&self.floor_wall), "lift_wall_ms": self.lift_wall, "tool_ms": stats(&self.apply_ms), "down_frames_ms": self.down_at.iter().filter_map(|i| self.apply_ms.get(*i)).collect::<Vec<_>>(), "send_to_card_ms": stats(&self.live_ms)});
        eprintln!("dab demo: frames over the strokes, in ms: {report}");
        if let Some(p) = &self.report {
            let _ = std::fs::write(p, report.to_string());
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

fn shot(ctx: &egui::Context, path: PathBuf) {
    ctx.request_screenshot(move |image| {
        let w = std::io::BufWriter::new(match std::fs::File::create(&path) {
            Ok(f) => f,
            Err(e) => return eprintln!("dab demo: {}: {e}", path.display()),
        });
        let mut enc = png::Encoder::new(w, image.width() as u32, image.height() as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut w) = enc.write_header() {
            let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
            let _ = w.write_image_data(&bytes);
        }
    });
}

/// The pen's samples along a path of control points `[x, y, pressure]`: one every `event_ms`, `speed` pixels a millisecond apart.
fn sample(pts: &[[f64; 3]], speed: f64, event_ms: f64) -> Vec<(f64, ToolPointer)> {
    if pts.len() < 2 {
        return pts.first().map(|p| vec![(0.0, pen_at(p[0], p[1], p[2], 0.0)), (event_ms, pen_at(p[0], p[1], 0.0, event_ms))]).unwrap_or_default();
    }
    let seg: Vec<f64> = pts.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).collect();
    let total: f64 = seg.iter().sum();
    let (mut out, mut t) = (Vec::new(), 0.0);
    let dur = total / speed;
    let at = |d: f64| -> [f64; 3] {
        let mut d = d;
        for (i, l) in seg.iter().enumerate() {
            if d <= *l || i == seg.len() - 1 {
                let k = if *l > 0.0 { (d / l).clamp(0.0, 1.0) } else { 0.0 };
                let (a, b) = (pts[i], pts[i + 1]);
                return [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
            }
            d -= l;
        }
        pts[pts.len() - 1]
    };
    while t < dur {
        let p = at(t * speed);
        out.push((t, pen_at(p[0], p[1], p[2], t)));
        t += event_ms;
    }
    let p = pts[pts.len() - 1];
    out.push((dur, pen_at(p[0], p[1], p[2], dur)));
    out
}

/// A drawing full of chalk lines: `{"lines": 1500, "seed": 3, "medium": "chalk", "size": 14}`. Each line is a short run of strokes across the
/// page in a pale colour, with a Paper tooth effect on its own stick, as the chalk tool draws them.
fn chalk_doc(c: &Value, w: f64, h: f64, background: &str) -> Value {
    let n = c["lines"].as_u64().unwrap_or(500) as usize;
    let mut seed = c["seed"].as_u64().unwrap_or(1) as u32;
    let mut r = move || {
        seed = seed.wrapping_add(0x6d2b79f5);
        let mut t = (seed ^ (seed >> 15)).wrapping_mul(1 | seed);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    };
    let medium = fl_media::dry::medium_of(c["medium"].as_str().unwrap_or("chalk")).unwrap_or(fl_media::dry::MEDIA[2]);
    let size = c["size"].as_f64().unwrap_or(medium.size);
    let colours = ["#f4efe6", "#e9c46a", "#8ecae6", "#f4a261", "#b5e48c", "#ffb3c1"];
    let mut shapes = Vec::new();
    for i in 0..n {
        let (mut x, mut y, mut a) = (r() * w, r() * h, r() * std::f64::consts::TAU);
        let points: Vec<Value> = (0..14)
            .map(|_| {
                let p = json!({"x": (x * 10.0).round() / 10.0, "y": (y * 10.0).round() / 10.0, "p": ((0.25 + 0.75 * r()) * 100.0).round() / 100.0});
                a += (r() - 0.5) * 0.9;
                let step = 5.0 + r() * 12.0;
                x = (x + a.cos() * step).clamp(0.0, w);
                y = (y + a.sin() * step).clamp(0.0, h);
                p
            })
            .collect();
        let values = fl_media::tooth::tooth_values(&medium, 1.0, (i % 1000) as f64, None, fl_dab::paper::PaperKind::Medium);
        shapes.push(json!({
            "id": format!("s{i}"), "type": "stroke", "points": points, "realPressure": true,
            "brush": {"size": size * (0.6 + 0.8 * r()), "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true,
                      "tip": {"kind": "chalk", "dry": medium.name, "amount": 0.75, "grain": 1}},
            "effects": [{"id": format!("fx{i}"), "kind": "tooth", "values": values}],
            "color": colours[i % colours.len()], "opacity": 1
        }));
    }
    json!({
        "format": "frameling", "version": 5, "id": "d_chalk_demo", "name": "Chalk", "width": w, "height": h, "fps": 12, "length": 1,
        "background": background,
        "layers": [{"id": "l1", "name": "Chalk", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 1, "drawingId": "d1"}]}],
        "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": shapes}}, "clips": [], "markers": [], "swatches": []
    })
}
