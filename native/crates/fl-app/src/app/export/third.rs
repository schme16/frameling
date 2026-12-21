//! What the third wave of formats asks in the Export window (`options/lottie.tsx`, `options/stills.tsx`) and the "What carries over"
//! list (`CarryNotes.tsx`): Lottie's file type, dotLottie layout and pictures, a moving SVG's loop, and the lines about what in this
//! drawing a format turns into pictures or leaves out.

use super::dialog::{check, heading, note, playback, seg, Dialog, Pill, WayCmd};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use egui::Ui;
use fl_export::carries::{bakes_effects, carry_lines, carry_of, flow_export_notes, has_soft_or_shadow};
use fl_export::plan::Plan;

const FILE_NOTES: &[(&str, &str, &str)] = &[
    ("json", "Lottie (.json)", "One plain file that every Lottie player opens."),
    ("dotlottie", "dotLottie (.lottie)", "One smaller file that holds the animation and its pictures. Plays in the dotLottie players (LottieFiles, web, iOS, Android), which not every older Lottie player is."),
];

const LAYOUT_NOTES: &[(&str, &str, &str)] = &[
    ("2", "Current", "The layout the dotLottie players and LottieFiles use today. It keeps the loop setting in a tiny play script that players start with, so the repeat is kept (the web player needs to be told to run it)."),
    ("1", "Older", "The first layout, for older dotLottie players. It also carries the loop setting."),
];

const PICTURE_NOTES: &[(&str, &str, &str)] = &[
    ("balanced", "Balanced", "Sharp on high density screens and about half the size of Sharpest. Saved as WebP, which every current browser and phone plays."),
    ("sharp", "Sharpest", "Every pixel kept, saved as PNG. The biggest file, and it plays in the oldest players too."),
    ("small", "Smallest", "Half the detail, so the smallest file. Edges look a little soft on high density screens."),
];

fn choices(list: &[(&'static str, &'static str, &'static str)]) -> Vec<(&'static str, &'static str)> {
    list.iter().map(|c| (c.0, c.1)).collect()
}

fn note_of(list: &[(&'static str, &'static str, &'static str)], id: &str) -> &'static str {
    list.iter().find(|c| c.0 == id).map_or("", |c| c.2)
}

const AI_FRAME_NOTES: &[(&str, &str, &str)] = &[
    ("one", "This frame", "Illustrator opens the frame you are looking at, with your layers and folders as real Illustrator layers."),
    ("files", "One file per frame", "A zip with a .ai file for every frame, each with real layers."),
    ("artboards", "One artboard per frame", "Every frame sits side by side as an artboard in one Illustrator file, with the same layers all the way through."),
    ("pages", "Pages", "One PDF page per frame in a single file. Illustrator asks which page to open and brings it in as groups, without the layer names."),
];

/// What a format asks before "What to export": Illustrator's choice of what a several-frame animation becomes (`IllustratorFrames`).
/// True when it drew something.
pub fn before(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) -> bool {
    if d.st.format != "ai" || fl_export::plan::doc_length(&d.doc) <= 1 {
        return false;
    }
    heading(ui, cx, "Several frames in Illustrator", w);
    let how = fl_export::settings::ai_frames_of(&d.st).to_string();
    if let Some(v) = seg(ui, cx, "ai-frames", w, &choices(AI_FRAME_NOTES), &how) {
        d.st.ai_frames = (v != "one").then_some(v);
    }
    let how = fl_export::settings::ai_frames_of(&d.st).to_string();
    note(ui, cx, note_of(AI_FRAME_NOTES, &how), w);
    true
}

/// A format's own Size part, when it has one (Lottie has no size: shapes stay shapes). True when it drew something.
pub fn size_section(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, plan: &Plan, w: f32) -> bool {
    if d.st.format == "stickers" {
        heading(ui, cx, "Which apps", w);
        for sv in fl_export::stickers::STICKER_SERVICES {
            let on = fl_export::stickers::sticker_pick(d.st.sticker_for.as_deref()).iter().any(|x| x.id == sv.id);
            let label = format!("{} ({} \u{d7} {}, {})", sv.title, sv.size, sv.tall(), if sv.kind == fl_export::stickers::StickerType::Webp { "WebP" } else { "PNG" });
            if let Some(v) = check(ui, cx, &format!("sticker-{}", sv.id), on, &label, true, "", w) {
                d.st.sticker_for = Some(fl_export::stickers::sticker_toggle(d.st.sticker_for.as_deref(), sv.id, v));
            }
        }
        super::more::fit_pick(ui, cx, d, w, false);
        note(ui, cx, "Each frame becomes one picture. Pick a clip, or \u{201c}This frame\u{201d}, for a single sticker. Apps change their rules now and then, so check yours.", w);
        return true;
    }
    if d.st.format != "lottie" {
        return false;
    }
    note(ui, cx, "No size to pick: shapes stay shapes, so a Lottie player draws it sharp at whatever size it's shown.", w);
    heading(ui, cx, "File type", w);
    let file = d.st.lottie_file.clone().unwrap_or_else(|| "json".into());
    if let Some(v) = seg(ui, cx, "lottie-file", w, &choices(FILE_NOTES), &file) {
        d.st.lottie_file = (v != "json").then_some(v);
    }
    let file = d.st.lottie_file.clone().unwrap_or_else(|| "json".into());
    note(ui, cx, note_of(FILE_NOTES, &file), w);
    if file == "dotlottie" {
        ui::gap(ui, 8.0);
        heading(ui, cx, "dotLottie layout", w);
        let layout = if d.st.dot_lottie_version == Some(1.0) { "1" } else { "2" };
        if let Some(v) = seg(ui, cx, "lottie-layout", w, &choices(LAYOUT_NOTES), layout) {
            d.st.dot_lottie_version = (v == "1").then_some(1.0);
        }
        let layout = if d.st.dot_lottie_version == Some(1.0) { "1" } else { "2" };
        note(ui, cx, note_of(LAYOUT_NOTES, layout), w);
        ui::gap(ui, 8.0);
        playback(ui, cx, d, plan, w, false);
    }
    let found = d.features();
    let soft = has_soft_or_shadow(found);
    let as_pictures = d.st.lottie_soft.as_deref() == Some("pictures");
    if soft {
        ui::gap(ui, 8.0);
        if let Some(v) = check(ui, cx, "lottie-soft", as_pictures, "Draw Soften and Shadow as pictures, so every player shows them (a bigger file)", true, "", w) {
            d.st.lottie_soft = v.then(|| "pictures".to_string());
        }
    }
    if bakes_effects(d.features(), "lottie") || (as_pictures && soft) {
        ui::gap(ui, 8.0);
        heading(ui, cx, "Pictures from effects", w);
        let look = d.st.lottie_pictures.clone().unwrap_or_else(|| "balanced".into());
        if let Some(v) = seg(ui, cx, "lottie-pictures", w, &choices(PICTURE_NOTES), &look) {
            d.st.lottie_pictures = Some(v);
        }
        let look = d.st.lottie_pictures.clone().unwrap_or_else(|| "balanced".into());
        note(ui, cx, note_of(PICTURE_NOTES, &look), w);
    }
    true
}

/// What the format adds after the rest: a moving SVG's loop.
pub fn after(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, plan: &Plan, w: f32) {
    if d.st.format == "svganim" {
        ui::gap(ui, 12.0);
        playback(ui, cx, d, plan, w, false);
    }
}

/// Formats whose "What carries over" comes from the table (the ones whose writers keep to it).
pub fn carries_from_table(format: &str) -> bool {
    matches!(format, "lottie" | "svganim" | "pdf" | "ai" | "stickers")
}

/// The formats that explain themselves in a box of their own (`LayeredNotes.tsx`): what they keep, in a sentence or two, and where the full help is.
/// (Format, the box's heading, the words, the help topic, the link's words.)
const LAYERED_NOTES: &[(&str, &str, &str, &str, &str)] = &[
    ("psd", "For Photoshop", "Every layer becomes a Photoshop layer with its name, blend mode, opacity and visibility. Folders become groups and clipped layers stay clipped. Effects are baked into the pixels.", "export-psd", "What comes across"),
    ("prores", "ProRes", "Apple ProRes 4444 in a .mov, for video editors. Tick Transparent background to keep the see-through parts. Made with FFmpeg on this computer.", "export-prores", "More about ProRes"),
    ("pdf", "PDF", "Shapes stay sharp vectors, and each layer is a PDF layer you can turn on and off in Acrobat. A page for every frame (pick \"This frame\" for one page).", "export-pdf", "What comes across"),
    ("ai", "For Illustrator", "Illustrator opens it as its own file, with every shape editable, your layers and folders as real Illustrator layers, gradients as gradients and your text as live text (it needs the text's font installed, or it shows another one). Hidden layers and folders come in hidden. Other programs read it as a PDF, with letter outlines and without the hidden layers.", "export-illustrator", "How to open it"),
];

/// The box that says what a PDF or Illustrator file keeps, and how many layers come in as pictures. True when the format has one (its
/// own summary then stands in for the "What carries over" one, which keeps only its warnings).
pub fn layered_note(ui: &mut Ui, cx: &mut Cx, d: &Dialog, w: f32) -> bool {
    let Some(&(_, legend, text, help, link)) = LAYERED_NOTES.iter().find(|n| n.0 == d.st.format) else { return false };
    heading(ui, cx, legend, w);
    if super::dialog::note_link(ui, cx, egui::Id::unique("export-layered-help"), text, link, w) {
        crate::app::help::ask(ui.ctx(), help, None);
    }
    let n = if matches!(d.st.format.as_str(), "pdf" | "ai") { fl_export::pdf::picture_count(&d.doc, 0, d.st.format == "ai") } else { 0 };
    if n > 0 {
        note(ui, cx, &picture_words(n), w);
    }
    ui::gap(ui, 8.0);
    true
}

/// "3 layers have pixels, effects, clipping, a mask or bending on bones, so they come in as pictures rather than shapes."
pub fn picture_words(n: usize) -> String {
    let (who, they, what) = if n == 1 { ("One layer has".to_string(), "it comes", "a picture") } else { (format!("{n} layers have"), "they come", "pictures") };
    format!("{who} pixels, effects, clipping, a mask or bending on bones, so {they} in as {what} rather than shapes.")
}

/// The summary of what the format keeps, then a line for each thing in this drawing that won't come across as it is.
pub fn carry_block(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    let id = d.st.format.clone();
    let c = carry_of(&id);
    note(ui, cx, c.summary, w);
    warn_lines(ui, cx, &carry_lines(&d.doc, d.features(), &id), w);
}

/// Lines about what won't come across, in the warm colour.
pub fn warn_lines(ui: &mut Ui, cx: &mut Cx, lines: &[String], w: f32) {
    for line in lines {
        ui::words(ui, line, 400, cx.look.metrics().fs_small, cx.pal.peach, cx.look, w);
        ui::gap(ui, 4.0);
    }
}

/// What the clip flow's inputs and checks do in a sprite sheet: Godot's script carries them, other engines and separate pictures have no flow.
pub fn sheet_flow_notes(ui: &mut Ui, cx: &mut Cx, d: &Dialog, w: f32) {
    let godot = d.st.sheet.engine.as_deref() == Some("godot") && !super::dialog::packed_artboards(d) && d.st.sheet.content != fl_export::settings::Content::Separate;
    warn_lines(ui, cx, &flow_export_notes(&d.doc, if godot { "godot" } else { "other" }), w);
}

/// "Your ways out": the export choices this drawing keeps under a name, one click to bring one back (`SavedWays.tsx`).
pub fn ways_block(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32) {
    use fl_export::ways::{clean_name, plain_settings, same_settings, way_named, MAX_WAYS};
    use egui::Id;
    use fl_doc::jv::s;
    heading(ui, cx, "Your ways out", w);
    let now = plain_settings(&serde_json::to_value(d.settings()).unwrap_or_default());
    let named = way_named(&d.ways, &d.way_name).is_some();
    let full = d.ways.len() >= MAX_WAYS && !named;
    if !d.ways.is_empty() {
        let items: Vec<Pill> = d.ways.iter().map(|x| Pill::on(s(x, "name").unwrap_or(""))).collect();
        let on = d.ways.iter().position(|x| x.get("settings").is_some_and(|st| same_settings(st, &now)));
        if let Some(i) = super::dialog::pills(ui, cx, "ways", w, &items, on) {
            if let Some(st) = d.ways[i].get("settings").cloned() {
                if let Ok(mut picked) = serde_json::from_value::<fl_export::settings::ExportSettings>(st) {
                    picked.loop_touched = false;
                    d.st = picked;
                }
            }
        }
        let forget: Vec<(String, String)> = d.ways.iter().map(|x| (s(x, "id").unwrap_or("").to_string(), s(x, "name").unwrap_or("").to_string())).collect();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(12.0, 2.0);
            for (id, name) in forget {
                if super::dialog::link(ui, cx, Id::unique(("export-forget", &id)), &format!("Forget {name}"), true) {
                    d.way_cmd = Some(WayCmd::Forget(id.clone()));
                    d.ways.retain(|x| s(x, "id") != Some(id.as_str()));
                }
            }
        });
        ui::gap(ui, 4.0);
    }
    if d.naming {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let mut text = std::mem::take(&mut d.way_name);
            ui::input(ui, cx, Id::unique("export-way-name"), &mut text, w - 190.0, "The sprite sheet, the web video...");
            text.truncate(fl_export::ways::MAX_WAY_NAME);
            d.way_name = text;
            let go = !clean_name(&d.way_name).is_empty() && !full;
            if super::dialog::link(ui, cx, Id::unique("export-way-save"), if named { "Update it" } else { "Save" }, go) {
                let name = clean_name(&d.way_name);
                d.way_cmd = Some(WayCmd::Save(name));
                d.naming = false;
                d.way_name.clear();
            }
            if super::dialog::link(ui, cx, Id::unique("export-way-cancel"), "Cancel", true) {
                d.naming = false;
            }
        });
    } else if super::dialog::link(ui, cx, Id::unique("export-way-new"), "Save these choices as...", true) {
        d.naming = true;
    }
    ui::gap(ui, 4.0);
    let words = if full {
        format!("A drawing keeps {MAX_WAYS} ways. Forget one to make room.")
    } else if !d.ways.is_empty() {
        "They stay in this drawing. Ctrl+Shift+E repeats the last one.".to_string()
    } else {
        "Keep a set of choices with this drawing, so you can send it out the same way again: a sprite sheet for the game, a GIF for the web page.".to_string()
    };
    note(ui, cx, &words, w);
}

#[cfg(test)]
mod layered_tests {
    use super::picture_words;

    #[test]
    fn the_picture_count_reads_as_a_person_would_say_it() {
        assert_eq!(picture_words(1), "One layer has pixels, effects, clipping, a mask or bending on bones, so it comes in as a picture rather than shapes.");
        assert!(picture_words(3).starts_with("3 layers have pixels") && picture_words(3).contains("they come in as pictures"));
    }
}
