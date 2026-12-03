//! Preferences > Performance (`src/gpu/GpuPage.tsx`): what the app found out about how it draws (the card, the way it talks to it,
//! whether that is good), and the settings that matter when it feels slow: hardware drawing, drawings kept ready, quick scrubbing
//! and a playback frame rate limit. Each change is applied by the app the next frame (`app/perf`).

use egui::{vec2, Color32, CornerRadius, Sense, Stroke, StrokeKind};

use super::page::PageCx;
use super::pages::Page;
use super::widgets::{Btn, Change, Control, Opt};
use crate::app::perf::report::{self, DrawMode, GpuReport};
use crate::app::perf::settings::{cap_effect, CACHE_CHOICES, FPS_CAPS, GRAIN_SIDES};
use crate::app::perf::PerfSettings;
use crate::app::shell::theme::font;

/// What the page and the app say to each other: the live settings and report in, what the person did out.
#[derive(Default)]
pub struct PerfLink {
    pub settings: PerfSettings,
    pub report: GpuReport,
    /// The bytes the picture cache holds now.
    pub kept: usize,
    /// The drawing's frame rate, for what a cap does to it.
    pub fps: f64,
    pub changed: Option<PerfSettings>,
    /// Hardware drawing switched on or off (the app makes or removes the gpu-off file and says if it could not).
    pub hardware: Option<bool>,
    pub copy_report: bool,
    pub restart: bool,
    pub check_again: bool,
}

fn note(pc: &mut PageCx, words: &str) {
    let (pal, look) = (pc.cx.pal, pc.cx.look);
    let m = look.metrics();
    let w = pc.ui.available_width();
    let g = pc.ui.painter().layout(words.to_string(), font(look, 400, m.fs_small), pal.muted, w);
    let (r, _) = pc.ui.allocate_exact_size(g.size(), Sense::hover());
    pc.ui.painter().galley(r.min, g, Color32::PLACEHOLDER);
    pc.ui.add_space(6.0);
}

/// The box that says what was found: the headline, what to try, and the facts.
fn found(pc: &mut PageCx, x: &report::Reading) {
    let (pal, look) = (pc.cx.pal, pc.cx.look);
    let m = look.metrics();
    let w = pc.ui.available_width().min(600.0);
    let inner = w - 24.0;
    let colour = if x.mode == DrawMode::Card { pal.focus } else { pal.muted };
    let head = pc.ui.painter().layout(x.headline.clone(), font(look, 700, m.fs), pal.text, inner);
    let advice: Vec<_> = x.advice.iter().map(|a| pc.ui.painter().layout(format!("\u{2022} {a}"), font(look, 400, m.fs_small), pal.text, inner)).collect();
    let facts = [("Card in use", &x.card), ("Driver", &x.driver), ("Drawing path", &x.path), ("Card memory", &x.card_memory), ("Memory held", &x.holding)];
    let fact_g: Vec<_> = facts
        .iter()
        .map(|(k, v)| {
            let v = if *k == "Memory held" { v.trim_start_matches("Frameling is holding ").trim_end_matches('.').to_string() } else { (*v).clone() };
            (pc.ui.painter().layout_no_wrap(k.to_string(), font(look, 600, m.fs_small), pal.muted), pc.ui.painter().layout(v, font(look, 400, m.fs_small), pal.text, inner - 120.0))
        })
        .collect();
    let h = 12.0 + head.size().y + 6.0 + advice.iter().map(|g| g.size().y + 3.0).sum::<f32>() + 6.0 + fact_g.iter().map(|(_, v)| v.size().y.max(16.0) + 4.0).sum::<f32>() + 12.0;
    let (r, _) = pc.ui.allocate_exact_size(vec2(w, h), Sense::hover());
    pc.mark("What Frameling found", r);
    let p = pc.ui.painter();
    p.rect_filled(r, CornerRadius::same(m.radius_small as u8), pal.raised);
    p.rect_stroke(r, CornerRadius::same(m.radius_small as u8), Stroke::new(1.0, pal.line), StrokeKind::Inside);
    p.rect_filled(egui::Rect::from_min_size(r.min, vec2(3.0, r.height())), CornerRadius::ZERO, colour);
    let mut y = r.top() + 12.0;
    let x0 = r.left() + 12.0;
    let hh = head.size().y;
    p.galley(egui::pos2(x0, y), head, Color32::PLACEHOLDER);
    y += hh + 6.0;
    for g in advice {
        let gh = g.size().y;
        p.galley(egui::pos2(x0, y), g, Color32::PLACEHOLDER);
        y += gh + 3.0;
    }
    y += 6.0;
    for (k, v) in fact_g {
        let vh = v.size().y.max(16.0);
        p.galley(egui::pos2(x0, y), k, Color32::PLACEHOLDER);
        p.galley(egui::pos2(x0 + 120.0, y), v, Color32::PLACEHOLDER);
        y += vh + 4.0;
    }
}

pub fn show(pc: &mut PageCx, link: &mut PerfLink) -> Option<Page> {
    let mut go = None;
    let mut s = link.settings;
    let r = link.report.clone();
    pc.title("Performance");
    pc.intro("How Frameling draws, and the settings that matter when it feels slow. The top part says what it found on this computer; the rest is yours to change.");

    pc.group("What Frameling found");
    let reading = report::read(&r, link.kept, report::app_bytes(), &crate::app::perf::vram::current(r.vendor, r.device));
    found(pc, &reading);
    let btns = Control::Buttons(vec![Btn::new("Copy for a bug report").small(), Btn::new("Check again").small()]);
    if let Some(Change::Button(i)) = pc.row("perf.found-buttons", "Share what it found", None, Some(btns), None) {
        if i == 0 {
            link.copy_report = true;
        } else {
            link.check_again = true;
        }
    }

    pc.group("What you can change");
    let on = r.hardware_on();
    let hint = "Lets your graphics card do the drawing (the GPU, or hardware acceleration). It is much faster on most computers. Turn it off if the picture glitches, flickers or the window will not open. Takes a restart.";
    if let Some(Change::Switch(v)) = pc.row("perf.hardware", "Hardware drawing", Some(hint), Some(Control::Switch { on }), None) {
        link.hardware = Some(v);
    }
    if r.off_env {
        note(pc, "FRAMELING_GPU=off is set where Frameling starts, so it draws in software whatever this switch says. Remove it to use the card.");
    }
    if r.restart_needed() && !r.off_env {
        let say = if on { "Hardware drawing is on, from the next start." } else { "Software drawing, from the next start." };
        note(pc, &format!("{say} Restart Frameling to use it."));
        if pc.button("perf.restart", "Restart now", Some("Restart now")) {
            link.restart = true;
        }
    }
    note(pc, &format!("If Frameling ever will not open with hardware drawing on, make an empty file called gpu-off in {}, or start it with FRAMELING_GPU=off. Either way it starts in software, and you can turn the card back on here.", r.off_path.trim_end_matches("gpu-off").trim_end_matches(['/', '\\'])));

    let opts: Vec<Opt> = CACHE_CHOICES.iter().map(|(mb, l)| Opt::new(&mb.to_string(), l)).collect();
    let hint = "Memory for keeping each layer's picture ready, so stepping, scrubbing and playing over a drawing you have already seen does not redraw it. A bigger amount keeps more of a long or layered animation ready; it costs that much more memory, and nothing else.";
    if let Some(Change::Seg(v)) = pc.row("perf.cache", "Drawings kept ready", Some(hint), Some(Control::Seg { options: opts, value: s.cache_mb.to_string() }), None) {
        s.cache_mb = v.parse().unwrap_or(s.cache_mb);
    }
    note(pc, &format!("{} MB", s.cache_mb));

    let hint = "While you drag along the timeline: Full quality shows everything, onion skins included. Quick leaves the onion skins, ghosts and light table out until you let go, so there is less to draw each step.";
    let seg = Control::Seg { options: vec![Opt::new("full", "Full quality"), Opt::new("quick", "Quick")], value: if s.quick_scrub { "quick" } else { "full" }.into() };
    if let Some(Change::Seg(v)) = pc.row("perf.scrub", "Scrubbing the timeline", Some(hint), Some(seg), None) {
        s.quick_scrub = v == "quick";
    }

    let hint = "The most frames a second playback shows. On a computer that cannot keep up, a lower limit gives each frame more time to draw, so playback drops frames and stays in time instead of running slow. The animation's own frame rate is untouched.";
    let opts: Vec<Opt> = FPS_CAPS.iter().map(|c| Opt::new(&c.to_string(), &if *c > 0 { c.to_string() } else { "No limit".to_string() })).collect();
    if let Some(Change::Seg(v)) = pc.row("perf.cap", "Playback frame rate limit", Some(hint), Some(Control::Seg { options: opts, value: s.fps_cap.to_string() }), None) {
        s.fps_cap = v.parse().unwrap_or(0);
    }
    if s.fps_cap > 0 {
        note(pc, &format!("{} here {}", s.fps_cap, cap_effect(s.fps_cap as f64, link.fps)));
    }
    let hint = "The most a brush's paper picture keeps across when you bring brushes in from another program's file (Procreate's, for one). 1024 is as sharp as the paper in those brushes gets. 512 keeps a quarter of the memory and a little less of the fine grain. Brushes you have already brought in keep what they came with: bring the file in again to change them.";
    let opts: Vec<Opt> = GRAIN_SIDES.iter().map(|(n, l)| Opt::new(&n.to_string(), l)).collect();
    if let Some(Change::Seg(v)) = pc.row("perf.grain", "Paper picture size", Some(hint), Some(Control::Seg { options: opts, value: s.grain_side.to_string() }), None) {
        s.grain_side = v.parse().unwrap_or(s.grain_side);
    }
    note(pc, if s.grain_side == 1024 { "Across, in pixels. Each picture takes about 1 MB." } else { "Across, in pixels. Each picture takes about a quarter of a MB." });
    note(pc, "Undo steps live in General. Each step keeps a copy of what changed, so a long history is memory too.");
    if pc.button("perf.general", "Go to General", None) {
        go = Some(Page::General);
    }

    let disabled = s.is_default() && on;
    let mut put = Btn::new("Reset to defaults");
    put.enabled = !disabled;
    if let Some(Change::Button(_)) = pc.row("perf.put-back", "Reset to defaults", Some("Kept drawings, scrubbing, the limit, paper picture size and hardware drawing."), Some(Control::Buttons(vec![put])), None) {
        s = PerfSettings::default();
        if r.off_file {
            link.hardware = Some(true);
        }
    }

    if s != link.settings {
        link.changed = Some(s);
        link.settings = s;
    }
    go
}
