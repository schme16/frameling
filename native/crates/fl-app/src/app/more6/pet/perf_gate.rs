//! The performance gate for Quill's house: what it costs a frame with the house hidden, with a drawing playing and with the house open.
//!
//! It runs real egui frames with no window (the shell, the house, tessellation) and times them, so the numbers are CPU time per frame.
//! The tests are ignored because they write his file and time things: run them in release with a throwaway config folder,
//!
//! ```text
//! FRAMELING_CONFIG_DIR=$(mktemp -d) cargo test --release -p fl-app pet_gate -- --ignored --nocapture --test-threads=1
//! ```
//!
//! and each prints a `GATE` line with the mean and the slowest tenth of a percent in microseconds, and how many repaints he asked for.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use egui::{pos2, Context, RawInput, Rect, ViewportId};
use fl_doc::store::Store;

use super::house::HouseWindow;
use super::panel::QuillPetPanel;
use super::signals::{Seen, Watch};
use super::{frame, Shared};
use crate::app::ask::Queue;
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::host::blank_doc;
use crate::app::shell::prefs::Prefs;
use crate::app::shell::Shell;

/// How many frames each state is timed over.
const FRAMES: usize = 900;
/// The gaps in a real session are about a sixtieth of a second.
const TICK: Duration = Duration::from_millis(16);

/// What the app has for him, apart from the egui context and the clock.
struct Parts {
    shell: Shell,
    store: Rc<RefCell<Store>>,
    shared: Rc<Shared>,
    asks: Queue,
}

struct Rig {
    ctx: Context,
    time: f64,
}

/// What a state cost.
struct Cost {
    mean_us: f64,
    worst_us: f64,
    /// Frames in which he asked for another frame sooner than "never" (idle frames ask for none).
    repaints: usize,
    /// Of those, the frames that asked for the very next one (an animation running), and the longest wait he ever asked for.
    next_frame: usize,
    longest_wait_ms: u128,
}

fn parts(reduce_motion: bool) -> (Rig, Parts) {
    let ctx = Context::default();
    let shell = Shell::with_prefs(&ctx, Prefs { reduce_motion, ..Prefs::default() }, false);
    let store = Rc::new(RefCell::new(Store::new(blank_doc())));
    let asks = shell.asks.clone();
    (Rig { ctx, time: 0.0 }, Parts { shell, store, shared: Shared::new(), asks })
}

impl Rig {
    /// Times `frames` frames of `body`, which is the whole of what the app does in a frame for him.
    fn time(&mut self, frames: usize, mut body: impl FnMut(&mut egui::Ui)) -> Cost {
        let mut times = Vec::with_capacity(frames);
        let (mut repaints, mut next_frame, mut longest_wait_ms) = (0, 0, 0);
        for _ in 0..frames {
            std::thread::sleep(TICK);
            self.time += 1.0 / 60.0;
            let raw = RawInput { screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(420.0, 700.0))), time: Some(self.time), ..Default::default() };
            let start = Instant::now();
            let mut out = self.ctx.run_ui(raw, |ui| body(ui));
            let shapes = std::mem::take(&mut out.shapes);
            let _ = self.ctx.tessellate(shapes, out.pixels_per_point);
            out.textures_delta.clear();
            times.push(start.elapsed());
            if let Some(v) = out.viewport_output.get(&ViewportId::ROOT).filter(|v| v.repaint_delay < Duration::from_secs(3600)) {
                repaints += 1;
                if v.repaint_delay <= Duration::from_millis(1) {
                    next_frame += 1;
                }
                longest_wait_ms = longest_wait_ms.max(v.repaint_delay.as_millis());
            }
        }
        let total: Duration = times.iter().sum();
        times.sort();
        let worst = times[(times.len() * 999 / 1000).min(times.len() - 1)];
        Cost { mean_us: total.as_secs_f64() * 1e6 / frames as f64, worst_us: worst.as_secs_f64() * 1e6, repaints, next_frame, longest_wait_ms }
    }
}

fn say(state: &str, c: &Cost, base: &Cost) {
    println!(
        "GATE {state}: mean {:.1} us/frame ({:.3} ms over an empty frame), slowest 0.1% {:.1} us, frames asking for a repaint {} of {FRAMES} ({} for the very next frame, longest wait asked for {} ms)",
        c.mean_us,
        (c.mean_us - base.mean_us) / 1000.0,
        c.worst_us,
        c.repaints,
        c.next_frame,
        c.longest_wait_ms
    );
}

/// What the app does for him every frame, whatever is on screen: the house window's frame (shut, so it does nothing), what he notices
/// about the drawing, and his own frame, which looks at what the commands asked and when he last looked up.
fn always_on(p: &mut Parts, ctx: &Context, house: &mut HouseWindow, watch: &mut Watch) {
    house.frame(ctx, &mut p.shell);
    let seen = {
        let st = p.store.borrow();
        Seen { doc_version: st.doc_version, loads: st.loads, undos: st.undos, playing: st.ui().playing, dirty: st.ui().dirty }
    };
    let _ = watch.step(&seen, 1.0);
    frame(&p.shared, &p.store, &p.asks, true);
}

/// The docked house: the panel drawn into the space it has.
fn draw_panel(p: &mut Parts, ui: &mut egui::Ui, panel: &mut QuillPetPanel) {
    let (pal, look) = (p.shell.palette().clone(), p.shell.look());
    egui::CentralPanel::default().frame(egui::Frame::new().fill(pal.panel)).show(ui, |ui| {
        let mut cx = PanelCx { store: &p.store, shell: &mut p.shell, pal: pal.clone(), look };
        panel.ui(ui, &mut cx);
    });
}

#[test]
#[ignore = "timing run: see the top of this file"]
fn pet_gate_numbers() {
    assert!(std::env::var_os("FRAMELING_CONFIG_DIR").is_some(), "set FRAMELING_CONFIG_DIR to a throwaway folder first");
    let (mut rig, mut p) = parts(false);
    let mut house = HouseWindow::new(p.shared.clone(), p.store.clone());
    let mut watch = Watch::new();
    let mut panel = QuillPetPanel::new(p.shared.clone(), p.store.clone());
    // Warm up: fonts, icons and his pictures are made on the first frames, which is not what a frame costs.
    rig.time(40, |ui| {
        let ctx = ui.ctx().clone();
        always_on(&mut p, &ctx, &mut house, &mut watch);
        draw_panel(&mut p, ui, &mut panel);
    });

    // 1. Nothing of his on screen: an empty frame, and the same frame with everything the app does for him.
    let empty = rig.time(FRAMES, |_| {});
    let hidden = rig.time(FRAMES, |ui| {
        let ctx = ui.ctx().clone();
        always_on(&mut p, &ctx, &mut house, &mut watch);
    });
    say("empty frame", &empty, &empty);
    say("house hidden", &hidden, &empty);

    // 2. A drawing is playing with his house open: his clock must not run, so he moves nothing and asks for nothing.
    p.store.borrow_mut().set_ui_with(|ui| ui.playing = true);
    // A few seconds to settle first: his hello and what he was in the middle of finish, and then there is nothing left to do.
    rig.time(300, |ui| {
        let ctx = ui.ctx().clone();
        always_on(&mut p, &ctx, &mut house, &mut watch);
        draw_panel(&mut p, ui, &mut panel);
    });
    let playing = rig.time(FRAMES, |ui| {
        let ctx = ui.ctx().clone();
        always_on(&mut p, &ctx, &mut house, &mut watch);
        draw_panel(&mut p, ui, &mut panel);
    });
    say("playing, house open", &playing, &empty);
    assert_eq!(playing.repaints, 0, "while a drawing plays he asked for frames");
    p.store.borrow_mut().set_ui_with(|ui| ui.playing = false);

    // 3. His house open and everything he does going.
    let open = rig.time(FRAMES, |ui| {
        let ctx = ui.ctx().clone();
        always_on(&mut p, &ctx, &mut house, &mut watch);
        draw_panel(&mut p, ui, &mut panel);
    });
    say("house open", &open, &empty);
    let over = (open.mean_us - empty.mean_us) / 1000.0;
    println!("GATE targets: hidden 0.00 ms and playing 0.00 ms of work from him, open under 0.4 ms. Open costs {over:.3} ms over an empty frame.");
}

#[test]
#[ignore = "timing run: see the top of this file"]
fn pet_gate_idle_asks_for_no_frames() {
    assert!(std::env::var_os("FRAMELING_CONFIG_DIR").is_some(), "set FRAMELING_CONFIG_DIR to a throwaway folder first");
    let (mut rig, mut p) = parts(false);
    let mut house = HouseWindow::new(p.shared.clone(), p.store.clone());
    let mut watch = Watch::new();
    rig.time(30, |ui| {
        let ctx = ui.ctx().clone();
        always_on(&mut p, &ctx, &mut house, &mut watch);
    });
    let hidden = rig.time(300, |ui| {
        let ctx = ui.ctx().clone();
        always_on(&mut p, &ctx, &mut house, &mut watch);
    });
    assert_eq!(hidden.repaints, 0, "with his house shut he asked for frames");
}
