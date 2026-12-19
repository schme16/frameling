//! "Artboards" under "What to export" in the Export window (`src/artboards/ExportPicker.tsx`): Each as its own file, All in order as one, or
//! Packed onto one sheet, and which artboards to take (`items.rs` has the choice between frames, layers and artboards). The decisions, the plans and the files are `fl_export::artboard_export` (and
//! `artboard_atlas` for the sheet); this file is the row, and what the window keeps between frames.

use super::dialog::{heading, note, pills, Dialog, Pill};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use egui::Ui;
use fl_doc::boards::fit::{picture_size_for, FitMode, PictureSize};
use fl_doc::boards::join::JoinOptions;
use fl_doc::boards::rates::rate_of;
use fl_doc::boards::variation_ops::family_of;
use fl_doc::boards::{active_id, artboards_of, size_of};
use fl_doc::jv::s_or_empty;
use fl_export::artboard_export::{artboards_mode, film_of, film_settings, mode_off, plan_artboards, speed_note, summary as plan_summary, ArtboardPlan, Film, Mode};
use fl_export::plan::{plan_export, Plan};
use std::rc::Rc;

/// How the shots of a joined film fit together. Which artboards go out, and how, is in the export settings.
#[derive(Default, Clone)]
pub struct Atlas {
    /// How shots of other sizes fit the joined picture ("bars" or "fill"), the picture's size ("first", "largest" or "custom") and the
    /// colour of the bars: the remembered answers, copied in and out by the owner of the window.
    pub fit: String,
    pub picture: String,
    pub bar: String,
    /// The typed size of a custom picture.
    pub custom_w: String,
    pub custom_h: String,
}

/// What the plan and the film were last worked out for, so the window does not do it again every frame.
#[derive(Default)]
pub struct Cache {
    plan: std::cell::RefCell<Option<(String, Option<Rc<ArtboardPlan>>)>>,
    film: std::cell::RefCell<Option<(String, Result<Rc<Film>, String>)>>,
}

/// The mode the window really is in: what was picked, unless it doesn't go with the format or there is only one artboard.
pub fn mode(d: &Dialog) -> Mode {
    if artboards_of(&d.doc).len() < 2 { Mode::One } else { artboards_mode(&d.st) }
}

/// The ticked artboards, in list order.
pub fn chosen(d: &Dialog) -> Vec<String> {
    let all: Vec<String> = artboards_of(&d.doc).iter().map(|a| s_or_empty(a, "id").to_string()).collect();
    match d.st.picked_ids() {
        Some(ids) => all.into_iter().filter(|a| ids.contains(&a.as_str())).collect(),
        None => all,
    }
}

fn custom_size(a: &Atlas) -> Option<(f64, f64)> {
    let (w, h) = (a.custom_w.parse::<f64>().ok()?, a.custom_h.parse::<f64>().ok()?);
    (w >= 1.0 && h >= 1.0).then_some((w.min(8192.0), h.min(8192.0)))
}

/// How the shots are joined, as the window is set.
pub fn join_options(a: &Atlas) -> JoinOptions {
    let picture = PictureSize::from_word(&a.picture);
    JoinOptions { fit: FitMode::from_word(&a.fit), picture: (picture, custom_size(a)), bar_choice: if a.bar.is_empty() { "background".into() } else { a.bar.clone() }, ..Default::default() }
}

fn film_key(d: &Dialog, ids: &[String]) -> String {
    format!("{ids:?}|{}|{}|{}|{}x{}|{}", d.atlas.fit, d.atlas.picture, d.atlas.bar, d.atlas.custom_w, d.atlas.custom_h, d.st.format == "sheet")
}

/// The artboards joined into one film, when the window is set to that (worked out again only when something it depends on changes).
pub fn film(d: &Dialog) -> Option<Result<Rc<Film>, String>> {
    if mode(d) != Mode::Joined {
        return None;
    }
    let ids = chosen(d);
    let key = film_key(d, &ids);
    if let Some((k, r)) = d.ab_cache.film.borrow().as_ref() {
        if *k == key {
            return Some(r.clone());
        }
    }
    let r = if ids.is_empty() { Err("Pick at least one artboard to export.".to_string()) } else { film_of(&d.doc, &ids, &d.st, &join_options(&d.atlas)).map(Rc::new) };
    *d.ab_cache.film.borrow_mut() = Some((key, r.clone()));
    Some(r)
}

/// What a several-artboards export will make (None for just the open one).
pub fn plan_of(d: &Dialog) -> Option<Rc<ArtboardPlan>> {
    let m = mode(d);
    if m == Mode::One {
        return None;
    }
    let ids = chosen(d);
    let key = format!("{m:?}|{}|{}|{}", film_key(d, &ids), d.frame(), serde_json::to_string(&d.st).unwrap_or_default());
    if let Some((k, p)) = d.ab_cache.plan.borrow().as_ref() {
        if *k == key {
            return p.clone();
        }
    }
    let p = plan_artboards(&d.doc, m, &ids, &d.st, d.frame(), &|id, len| crate::app::boards::underlay::remembered_frame(id, len), &join_options(&d.atlas)).map(Rc::new);
    *d.ab_cache.plan.borrow_mut() = Some((key, p.clone()));
    p
}

/// The plan of the drawing as it will go out: the joined film when it is "all in order, as one", else the open drawing.
pub fn base_plan(d: &Dialog) -> Plan {
    let st = d.settings();
    match film(d) {
        Some(Ok(f)) => plan_export(&f.doc, &film_settings(&st), d.frame()),
        _ => plan_export(&d.doc, &st, d.frame()),
    }
}

/// The line under the window while exporting several artboards: how many files and frames, and the size.
pub fn summary(d: &Dialog) -> Option<String> {
    plan_of(d).map(|p| plan_summary(&p))
}

/// The note for a format that makes one frame (`singleFrameNote`).
pub fn single_frame_note(d: &Dialog, frame: usize) -> String {
    fl_export::artboard_export::single_frame_note(plan_of(d).as_deref(), frame)
}

/// What each artboard turns into on a packed sheet, for where it's going.
fn atlas_note(sheet: &fl_export::settings::SheetSettings) -> &'static str {
    use fl_export::settings::Content;
    match sheet.engine_id() {
        "none" => "Every ticked artboard goes on the one picture.",
        "json" => "Each artboard becomes an animation in the JSON, named after it; its clips come along as \"artboard/clip\".",
        _ if sheet.content == Content::Separate => "Each artboard is a sprite of its own, named after it.",
        "unity" => "Each artboard becomes an animation, named after it; its clips come along as \"artboard_clip\".",
        "css" => "Each artboard becomes an animation, named after it; its clips come along as \"artboard-clip\".",
        _ => "Each artboard becomes an animation, named after it; its clips come along as \"artboard/clip\".",
    }
}

/// The row under "Artboards": how they go out, which ones, and what each way needs.
pub fn row(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    let doc = d.doc.clone();
    let list = artboards_of(&doc);
    if list.len() < 2 {
        return;
    }
    let modes = [Mode::Each, Mode::Joined, Mode::Atlas];
    let labels = ["Each as its own file", "All in order, as one", "Packed onto one sheet"];
    let items: Vec<Pill> = modes.iter().zip(&labels).map(|(m, l)| Pill { label: l.to_string(), enabled: mode_off(*m, &d.st).is_none(), why: mode_off(*m, &d.st).unwrap_or_default().to_string() }).collect();
    if let Some(i) = pills(ui, cx, "artboard-mode", w, &items, modes.iter().position(|m| *m == mode(d))) {
        d.st.items_as = modes[i].word().map(str::to_string);
    }
    // What was picked but doesn't go with this format becomes a file each, and says why.
    let wanted = Mode::from_word(d.st.items_as.as_deref()).unwrap_or(Mode::Each);
    if let Some(why) = mode_off(wanted, &d.st) {
        let l = labels[modes.iter().position(|m| *m == wanted).unwrap_or(0)];
        note(ui, cx, &format!("{l}: {why}."), w);
    }
    // "This artboard and its variations": the open one and every linked copy, each as its own file.
    let family: Vec<String> = family_of(&d.doc, &active_id(&d.doc)).iter().map(|a| s_or_empty(a, "id").to_string()).collect();
    if family.len() > 1 {
        let picked = chosen(d);
        let on = picked.len() == family.len() && family.iter().all(|f| picked.contains(f));
        let items = [Pill::on(&format!("This artboard and its variations ({})", family.len()))];
        if pills(ui, cx, "artboard-family", w, &items, on.then_some(0)).is_some() {
            d.st.pick_ids(Some(family.clone()));
        }
    }
    let now = mode(d);
    // The tick boxes run along the row and wrap (`.ab-export-list`), a short gap between them.
    ui::gap(ui, 2.0);
    let picked = chosen(d);
    let mut toggled: Option<(String, bool)> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(14.0, 2.0);
        for a in list.iter() {
            let id = s_or_empty(a, "id").to_string();
            let mut on = picked.contains(&id);
            let colour = cx.pal.text;
            if ui::tick(ui, cx, egui::Id::unique(("export-check", format!("artboard-{id}"))), &mut on, s_or_empty(a, "name"), 400, colour, cx.look.metrics().fs) {
                toggled = Some((id, on));
            }
        }
    });
    if let Some((id, v)) = toggled {
        let next: Vec<String> = list.iter().map(|x| s_or_empty(x, "id").to_string()).filter(|x| if *x == id { v } else { picked.contains(x) }).collect();
        d.st.pick_ids((next.len() != list.len()).then_some(next));
    }
    ui::gap(ui, 4.0);
    let picked = chosen(d);
    let boards: Vec<&serde_json::Value> = list.iter().filter(|a| picked.iter().any(|p| p == s_or_empty(a, "id"))).collect();
    let plan = plan_of(d);
    let total = plan.as_ref().map_or(0, |p| p.frames);
    match now {
        Mode::Joined => {
            if !joined_options(ui, cx, d, &boards, total, w) {
                let t = if d.st.format == "sheet" {
                    format!("{total} frames in all. Each artboard is a frame of one sprite, in order, and they play as one animation. Their clips are left out.")
                } else {
                    format!("{total} frames in all, one artboard after another.")
                };
                note(ui, cx, &t, w);
            }
        }
        Mode::Atlas => note(ui, cx, atlas_note(&d.st.sheet), w),
        Mode::Each => note(ui, cx, &format!("{} file{}, each with its artboard's name.", picked.len(), if picked.len() == 1 { "" } else { "s" }), w),
        Mode::One | Mode::Merged => {}
    }
    let rates: Vec<(String, f64)> = boards.iter().map(|a| (s_or_empty(a, "name").to_string(), rate_of(&doc, s_or_empty(a, "id")))).collect();
    if let Some(t) = speed_note(now, &rates) {
        note(ui, cx, &t, w);
    }
}

/// For "all in order, as one": the picture's size, and Fit or Fill when the shots are not all that size. True when it said the sizes differ.
fn joined_options(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, boards: &[&serde_json::Value], total: usize, w: f32) -> bool {
    let sizes: Vec<(f64, f64)> = boards.iter().map(|a| size_of(&d.doc, a)).collect();
    let shown = picture_size_for(&sizes, PictureSize::from_word(&d.atlas.picture), custom_size(&d.atlas));
    heading(ui, cx, "Picture size", w);
    let words = ["first", "largest", "custom"];
    let items = [Pill::on("First shot"), Pill::on("Largest shot"), Pill::on("Custom")];
    let at = words.iter().position(|x| *x == d.atlas.picture).unwrap_or(0);
    if let Some(i) = pills(ui, cx, "artboard-picture", w, &items, Some(at)) {
        d.atlas.picture = words[i].to_string();
        if i == 2 && custom_size(&d.atlas).is_none() {
            d.atlas.custom_w = (shown.0.round() as i64).to_string();
            d.atlas.custom_h = (shown.1.round() as i64).to_string();
        }
    }
    if d.atlas.picture == "custom" {
        let m = cx.look.metrics();
        ui.horizontal(|ui| {
            for field in 0..2 {
                if field == 1 {
                    ui::words(ui, "\u{d7}", 400, m.fs, cx.pal.muted, cx.look, 14.0);
                }
                let text = if field == 0 { &mut d.atlas.custom_w } else { &mut d.atlas.custom_h };
                let r = ui::input(ui, cx, egui::Id::unique(("export-picture", field)), text, 80.0, if field == 0 { "Width" } else { "Height" });
                if r.changed() {
                    text.retain(|c| c.is_ascii_digit());
                    text.truncate(4);
                }
            }
            ui::words(ui, "px", 400, m.fs_small, cx.pal.muted, cx.look, 30.0);
        });
        ui::gap(ui, 4.0);
    }
    let differ = sizes.iter().any(|s| (s.0.round(), s.1.round()) != (shown.0.round(), shown.1.round()));
    if !differ {
        return false;
    }
    let fits = [("bars", "Fit (bars)"), ("fill", "Fill (crop)")];
    let items: Vec<Pill> = fits.iter().map(|f| Pill::on(f.1)).collect();
    if let Some(i) = pills(ui, cx, "artboard-fit", w, &items, Some(usize::from(d.atlas.fit == "fill"))) {
        d.atlas.fit = fits[i].0.to_string();
    }
    let how = if d.atlas.fit == "fill" { "Each shot covers the picture and what hangs over is cropped." } else { "Each shot is shown whole, with bars where it does not fill the picture." };
    note(ui, cx, &format!("These artboards are not all the picture's size ({} x {}). {how} {total} frames in all.", shown.0.round(), shown.1.round()), w);
    true
}
