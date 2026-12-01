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
}

enum Stage {
    /// Waiting for the canvas to be up (a few frames).
    Start(u32),
    /// Drawing stroke `i`, `at` ms in; whether the pen is down yet.
    Stroke { i: usize, at: f64, down: bool, next: usize },
    /// The stroke is on the page; a few frames to settle before the next.
    Settle { i: usize, left: u32 },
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
        let (w, h) = (n(&s["doc"]["width"], 1280.0), n(&s["doc"]["height"], 800.0));
        let mut layer = fl_doc::doc::new_pixel_layer("Pixels", n(&s["doc"]["pixelSize"], 1.0));
        layer["id"] = json!("l1");
        let doc = json!({
            "format": "frameling", "version": 5, "id": "d_dab_demo", "name": "Pixel brush", "width": w, "height": h, "fps": 12, "length": 1,
            "background": s["doc"]["background"].as_str().unwrap_or("#ffffff"), "layers": [layer], "drawings": {}, "clips": [], "markers": [], "swatches": []
        });
        store.load(doc, Default::default(), Some("dab-demo.frameling".into()), None);
        store.set_ui_with(|ui| {
            ui.tool = super::TOOL_ID.into();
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
                    Some(e) => e.iter().map(|q| (n(&q[0], 0.0), pen_at(n(&q[1], 0.0), n(&q[2], 0.0), n(&q[3], 0.5), n(&q[0], 0.0)))).collect(),
                    None => sample(&pts, n(&st["speed"], 1.0).max(0.01), event_ms),
                };
                Stroke { events, brush: st.get("brush").filter(|b| b.is_object()).cloned(), colour: st["colour"].as_str().map(String::from) }
            })
            .collect();
        let dir = |k: &str| s[k].as_str().map(PathBuf::from);
        Some(Demo {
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
        })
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
        let tool = || super::TOOL_ID.to_string();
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
                    self.stage = Stage::Closing(if self.shot.is_some() { 8 } else { 2 });
                } else {
                    let i = *i;
                    if let Some(b) = &self.strokes[i].brush {
                        draw.dab.brush = fl_dab::spec::DabBrush::clean(b);
                    }
                    if let Some(c) = self.strokes[i].colour.clone() {
                        store.set_ui_with(|ui| ui.color = c);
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
        let report = json!({"wall": stats(&self.walls[1.min(self.walls.len())..]), "cpu": stats(&self.cpus), "idle_cpu": stats(&self.idle), "after_stroke_cpu": stats(&self.after), "lift_frame_cpu": stats(&self.lift), "lift_frames_ms": self.lift, "lift_wall": stats(&self.lift_wall), "floor_wall": stats(&self.floor_wall), "lift_wall_ms": self.lift_wall, "tool_ms": stats(&self.apply_ms), "down_frames_ms": self.down_at.iter().filter_map(|i| self.apply_ms.get(*i)).collect::<Vec<_>>(), "send_to_card_ms": stats(&self.live_ms)});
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
