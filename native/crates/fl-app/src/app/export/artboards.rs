//! "Which artboards" in the Export window, for the one way this version packs several of them: **Packed onto one sheet** (`artboards.exportAtlas`):
//! every frame of every ticked artboard on one picture, with a JSON atlas that names them (`src/artboards/ExportPicker.tsx`, `export.ts`).
//! The packing is `fl_export::artboard_atlas`, held to today's. Each artboard as its own file, and all in order as one film, are the Artboards
//! panel's Export (`artboards.export`).

use super::dialog::{heading, note, pills, Dialog, Pill};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use egui::Ui;
use fl_doc::boards::artboards_of;
use fl_doc::jv::s_or_empty;
use fl_export::artboard_atlas::frames_in;
use fl_export::plan::plan_export;

/// What the window's artboard row is set to. It starts on "This artboard" for a new window.
#[derive(Default, Clone)]
pub struct Atlas {
    pub on: bool,
    /// Which artboards (None = all of them).
    pub ids: Option<Vec<String>>,
}

/// Why packing doesn't go with the format the window is on, or None when it does.
pub fn off_why(d: &Dialog) -> Option<&'static str> {
    (d.st.format != "sheet").then_some("Pick Sprite sheet for this")
}

/// The window really is set to pack: it was picked, the format is a sprite sheet, and there are several artboards.
pub fn active(d: &Dialog) -> bool {
    d.atlas.on && off_why(d).is_none() && artboards_of(&d.doc).len() > 1
}

/// The ticked artboards, in list order.
pub fn chosen(d: &Dialog) -> Vec<String> {
    let all: Vec<String> = artboards_of(&d.doc).iter().map(|a| s_or_empty(a, "id").to_string()).collect();
    match &d.atlas.ids {
        Some(ids) => all.into_iter().filter(|a| ids.contains(a)).collect(),
        None => all,
    }
}

/// The row: This artboard / Packed onto one sheet, and which ones to pack. Nothing for a drawing with one artboard.
pub fn row(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    let list = artboards_of(&d.doc);
    if list.len() < 2 {
        return;
    }
    heading(ui, cx, "Which artboards", w);
    let open = fl_doc::boards::active_artboard(&d.doc);
    let off = off_why(d);
    let items = vec![Pill { label: format!("This artboard ({})", s_or_empty(&open, "name")), enabled: true }, Pill { label: "Packed onto one sheet".into(), enabled: off.is_none() }];
    let on = Some(usize::from(active(d)));
    if let Some(i) = pills(ui, cx, "artboard-mode", w, &items, on) {
        d.atlas.on = i == 1;
    }
    if let Some(why) = off {
        note(ui, cx, &format!("Packing onto one sheet: {why}."), w);
    }
    if !active(d) {
        return;
    }
    let picked = chosen(d);
    // The tick boxes run along the row and wrap (`.ab-export-list`), a short gap between them.
    ui::gap(ui, 2.0);
    let mut toggled: Option<(String, bool)> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(14.0, 2.0);
        for a in list.iter() {
            let id = s_or_empty(a, "id").to_string();
            let mut on = picked.contains(&id);
            let colour = cx.pal.text;
            if crate::app::files::ui::tick(ui, cx, egui::Id::unique(("export-check", format!("artboard-{id}"))), &mut on, s_or_empty(a, "name"), 400, colour, cx.look.metrics().fs) {
                toggled = Some((id, on));
            }
        }
    });
    if let Some((id, v)) = toggled {
        let mut next: Vec<String> = list.iter().map(|x| s_or_empty(x, "id").to_string()).filter(|x| if *x == id { v } else { picked.contains(x) }).collect();
        if next.len() == list.len() {
            d.atlas.ids = None;
        } else {
            d.atlas.ids = Some(std::mem::take(&mut next));
        }
    }
    ui::gap(ui, 4.0);
    note(ui, cx, "Each artboard becomes an animation in the JSON, named after it; its clips come along as \"artboard/clip\".", w);
}

/// The line under the window while packing: how many frames go on the sheet, and the size of each when they all match.
pub fn summary(d: &Dialog) -> Option<String> {
    if !active(d) {
        return None;
    }
    let ids = chosen(d);
    if ids.is_empty() {
        return Some("Pick at least one artboard to export.".into());
    }
    let st = d.settings();
    let sizes: Vec<(u32, u32)> = ids
        .iter()
        .map(|id| {
            let p = plan_export(&fl_doc::boards::artboard_doc(&d.doc, id), &st, 0);
            (p.width, p.height)
        })
        .collect();
    let n = frames_in(&d.doc, &ids);
    let size = match sizes.first() {
        Some(first) if sizes.iter().all(|s| s == first) => format!(", {} \u{d7} {} px each", first.0, first.1),
        _ if sizes.len() > 1 => ", sizes vary".to_string(),
        _ => String::new(),
    };
    Some(format!("{n} frame{} on one sheet{size}", if n == 1 { "" } else { "s" }))
}
