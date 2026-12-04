//! What the second wave of formats asks in the Export window (`options/stills.tsx`, `options/video.tsx`): JPEG and WebP quality, the
//! contact sheet's page, which icons to make, and the WebM codec. Kept apart from `dialog.rs` so the first wave's window stays as it was.

use super::dialog::{check, heading, note, note_link, playback, seg, Dialog};
use crate::app::controls::{slider, Skin, SliderSpec};
use crate::app::files::ui;
use crate::app::prefs::widgets::Cx;
use crate::app::shell::widgets::{select, select_height, select_width, Select};
use egui::{vec2, Id, Sense, Ui};
use fl_export::contact::{columns_of, contact_sheet_size, dark_of, labels_of, size_of};
use fl_export::icons::{plan_favicon, plan_icons};
use fl_export::plan::{has_pixel_layers, Plan};
use fl_export::settings::FormatInfo;
use fl_export::stills::{jpeg_quality_of, webp_lossless_of, webp_quality_of, DEFAULT_JPEG_QUALITY, DEFAULT_WEBP_QUALITY};
use fl_export::video;

/// Whether "Transparent background" can be ticked for this format, and why not when it can't.
pub fn alpha_support(d: &Dialog, info: &FormatInfo) -> (bool, &'static str) {
    if info.id == "webm" {
        return match video::support("webm", d.st.webm_codec.as_deref().unwrap_or("av1"), true) {
            Ok(s) if s.alpha => (true, ""),
            _ => (false, info.no_alpha_why),
        };
    }
    (info.alpha, info.no_alpha_why)
}

/// What picking a card does to the settings besides the format (`picked` in `builtin.ts`).
pub fn picked(d: &mut Dialog, id: &str) {
    match id {
        "contact" | "icons" | "favicon" | "stickers" => d.st.scale = 1.0,
        "mp4" | "webm" | "prores" => {
            if d.st.range == fl_export::settings::RangeKind::Frame {
                d.st.range = fl_export::settings::RangeKind::All;
            }
        }
        _ => {}
    }
}

fn quality_note(q: u32) -> &'static str {
    if q >= 95 {
        "Very sharp, and a bigger file."
    } else if q >= 80 {
        "Looks the same to most eyes, with a much smaller file."
    } else if q >= 60 {
        "Small file. Soft edges and flat colours may show a little fuzz."
    } else {
        "Very small file, but it will look rough."
    }
}

fn quality_slider(ui: &mut Ui, cx: &Cx, id: &str, value: u32, enabled: bool) -> Option<u32> {
    let out = slider(ui, Skin::new(cx.pal, cx.look), id, "Quality", value as f64, &SliderSpec::new(1.0, 100.0), &value.to_string(), enabled);
    out.value.map(|v| v.round().clamp(1.0, 100.0) as u32)
}

pub(super) fn fit_pick(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, w: f32, square: bool) {
    let v = if d.st.icon_fit.as_deref() == Some("fill") { "fill" } else { "fit" };
    if let Some(n) = seg(ui, cx, "icon-fit", w, &[("fit", "Show it all"), ("fill", "Fill the square")], v) {
        d.st.icon_fit = (n == "fill").then_some(n);
    }
    let a = if square { "Icons are square. " } else { "Each app has its own shape. " };
    let b = if v == "fill" { "A drawing that is a different shape is cut off at the sides to fill it." } else { "A drawing that is a different shape keeps empty margins at the sides." };
    note(ui, cx, &format!("{a}{b}"), w);
}

fn frame_words(d: &Dialog, plan: &Plan) -> Option<String> {
    (fl_export::plan::doc_length(&d.doc) > 1).then(|| format!("Uses frame {}, the one you are looking at.", plan.range.start + 1))
}

/// The size part of the window for the formats that have their own (icons, favicons and the contact sheet). False for the others.
pub fn size_section(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, plan: &Plan, w: f32) -> bool {
    match d.st.format.as_str() {
        "icons" => {
            heading(ui, cx, "What to make", w);
            let mut parts = d.st.icon_files.unwrap_or_default();
            let before = parts;
            for (id, label, field) in [
                ("icons-png", "A PNG at every size (16 to 1024)", 0),
                ("icons-ico", "Windows icon (.ico)", 1),
                ("icons-icns", "Mac icon (.icns)", 2),
                ("icons-mobile", "iPhone, iPad and Android sizes", 3),
            ] {
                let on = [parts.png, parts.ico, parts.icns, parts.mobile][field];
                if let Some(v) = check(ui, cx, id, on, label, true, "", w) {
                    match field {
                        0 => parts.png = v,
                        1 => parts.ico = v,
                        2 => parts.icns = v,
                        _ => parts.mobile = v,
                    }
                }
            }
            if parts != before {
                d.st.icon_files = Some(parts);
            }
            fit_pick(ui, cx, d, w, true);
            if let Some(t) = frame_words(d, plan) {
                note(ui, cx, &t, w);
            }
            note(ui, cx, "Every size is drawn fresh from your drawing, so the small ones stay sharp.", w);
            true
        }
        "favicon" => {
            heading(ui, cx, "What you get", w);
            note(ui, cx, "favicon.ico, small PNGs, an iPhone touch icon, the 192 and 512 icons for Android, a manifest and the lines to paste into your page.", w);
            fit_pick(ui, cx, d, w, true);
            if let Some(t) = frame_words(d, plan) {
                note(ui, cx, &t, w);
            }
            true
        }
        "contact" => {
            heading(ui, cx, "The page", w);
            let size = size_of(&d.st);
            if let Some(n) = seg(ui, cx, "contact-size", w, &[("small", "Small"), ("medium", "Medium"), ("large", "Large")], size) {
                d.st.contact_size = (n != "medium").then_some(n);
            }
            let auto = contact_sheet_size(&d.doc, plan.count, &fl_export::settings::ExportSettings { contact_columns: None, ..d.st.clone() }).1.columns;
            let auto_label = format!("Automatic ({auto})");
            let numbers = [1u32, 2, 3, 4, 5, 6, 8, 10, 12, 16, 20];
            let mut labels: Vec<String> = vec![auto_label];
            labels.extend(numbers.iter().map(|n| n.to_string()));
            let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            let cols = columns_of(&d.st);
            let selected = numbers.iter().position(|n| *n == cols).map_or(0, |i| i + 1);
            ui::words(ui, "Pictures per row", 700, cx.look.metrics().fs, cx.pal.text, cx.look, w);
            ui::gap(ui, 4.0);
            let width = select_width(ui.painter(), cx.look, &refs, w).min(w);
            let (r, _) = ui.allocate_exact_size(vec2(width, select_height(cx.look)), Sense::hover());
            if let Some(i) = select(ui, cx.look, cx.pal, &Select { id: Id::unique("export-contact-columns"), labels: &refs, selected, enabled: true }, r) {
                d.st.contact_columns = (i > 0).then(|| numbers[i - 1] as f64);
            }
            ui::gap(ui, 8.0);
            let page = if dark_of(&d.st) { "dark" } else { "light" };
            if let Some(n) = seg(ui, cx, "contact-page", w, &[("light", "Light page"), ("dark", "Dark page")], page) {
                d.st.contact_page = (n == "dark").then_some(n);
            }
            if let Some(v) = check(ui, cx, "contact-labels", labels_of(&d.st), "Number under each picture", true, "", w) {
                d.st.contact_labels = (!v).then_some(false);
            }
            true
        }
        _ => false,
    }
}

/// What a format adds after the rest (`After` in the registry): quality, the WebM codec, a moving WebP's loop.
pub fn after(ui: &mut Ui, cx: &mut Cx, d: &mut Dialog, plan: &Plan, w: f32) {
    match d.st.format.as_str() {
        "jpeg" => {
            ui::gap(ui, 12.0);
            heading(ui, cx, "Quality", w);
            let q = jpeg_quality_of(&d.st);
            if let Some(v) = quality_slider(ui, cx, "export-jpeg-quality", q, true) {
                d.st.jpeg_quality = (v != DEFAULT_JPEG_QUALITY).then_some(v as f64);
            }
            if q == DEFAULT_JPEG_QUALITY {
                note(ui, cx, quality_note(q), w);
            } else if note_link(ui, cx, Id::unique("export-jpeg-back"), quality_note(q), &format!("Back to {DEFAULT_JPEG_QUALITY}"), w) {
                d.st.jpeg_quality = None;
            }
        }
        "webp" => {
            ui::gap(ui, 12.0);
            if plan.count > 1 {
                playback(ui, cx, d, plan, w, false);
                ui::gap(ui, 12.0);
            }
            heading(ui, cx, "Quality", w);
            let lossless = webp_lossless_of(&d.st, has_pixel_layers(&d.doc));
            if let Some(v) = check(ui, cx, "webp-lossless", lossless, "Lose nothing (lossless): exact pixels, a bigger file", true, "", w) {
                d.st.webp_lossless = Some(v);
            }
            let q = webp_quality_of(&d.st);
            if let Some(v) = quality_slider(ui, cx, "export-webp-quality", q, !lossless) {
                d.st.webp_quality = (v != DEFAULT_WEBP_QUALITY).then_some(v as f64);
            }
            let words = if lossless {
                "Best for pixel art and flat colours: every pixel stays exactly as drawn."
            } else if q != DEFAULT_WEBP_QUALITY {
                "Lower is smaller but blurrier."
            } else {
                "A good balance of looks and size for drawings with soft shading."
            };
            note(ui, cx, words, w);
        }
        "webm" => {
            ui::gap(ui, 12.0);
            heading(ui, cx, "Video codec", w);
            let pref = d.st.webm_codec.as_deref().unwrap_or("av1").to_string();
            if let Some(n) = seg(ui, cx, "webm-codec", w, &[("av1", "AV1"), ("vp9", "VP9")], &pref) {
                d.st.webm_codec = (n != "av1").then_some(n);
            }
            let pref = d.st.webm_codec.as_deref().unwrap_or("av1").to_string();
            match video::support("webm", &pref, d.st.transparent) {
                Ok(s) => note(ui, cx, &video::webm_codec_note(&s, d.st.transparent), w),
                Err(e) => note(ui, cx, &e, w),
            }
            note(ui, cx, "VP9 plays almost everywhere. AV1 makes smaller files, but some players and browsers cannot play it.", w);
        }
        "mp4" => {
            if fl_doc::jv::list(&d.doc, "audio").is_empty() {
                return;
            }
            ui::gap(ui, 12.0);
            note(ui, cx, "The sound on your timeline goes into the video.", w);
        }
        _ => {}
    }
}

/// The line at the foot of the window for the formats that say more than "N frames, W x H" (`summary` in the registry).
pub fn summary(d: &Dialog, plan: &Plan) -> Option<String> {
    if let Some(t) = super::artboards::summary(d) {
        return Some(t);
    }
    match d.st.format.as_str() {
        "icons" => {
            let set = plan_icons(d.st.icon_files.unwrap_or_default(), "x");
            let files = set.pngs.len() + usize::from(set.ico.is_some()) + usize::from(set.icns.is_some());
            if files == 0 {
                return Some("Tick at least one thing to make.".into());
            }
            let (lo, hi) = (set.sizes.first()?, set.sizes.last()?);
            Some(format!("{files} file{}, {lo} to {hi} pixels, from frame {}", if files == 1 { "" } else { "s" }, plan.range.start + 1))
        }
        "favicon" => {
            let f = plan_favicon();
            Some(format!("{} files in a zip, {} to {} pixels, from frame {}", f.pngs.len() + 4, f.sizes.first()?, f.sizes.last()?, plan.range.start + 1))
        }
        "stickers" => {
            let n = fl_export::stickers::sticker_pick(d.st.sticker_for.as_deref()).len();
            Some(format!("{} picture{} for each of {n} app{}, {} in all", plan.count, if plan.count == 1 { "" } else { "s" }, if n == 1 { "" } else { "s" }, plan.count * n))
        }
        "contact" => {
            let (_, l) = contact_sheet_size(&d.doc, plan.count, &d.st);
            Some(format!("{} frame{} on one page, {} \u{d7} {} px", plan.count, if plan.count == 1 { "" } else { "s" }, l.width, l.height))
        }
        _ => None,
    }
}
