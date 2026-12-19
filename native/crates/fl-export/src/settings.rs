//! What the Export dialog collects (`src/export/types.ts`), and the cards of the formats it offers (`builtin.ts`). The settings
//! are saved as JSON in the same shape today's keep, so a settings file reads either way.

use serde::{Deserialize, Serialize};

/// A format's card, and what the plan needs to know about it.
#[derive(Clone, Copy, Debug)]
pub struct FormatInfo {
    pub id: &'static str,
    pub title: &'static str,
    pub tag: &'static str,
    pub good_for: &'static str,
    pub icon: &'static str,
    pub ext: &'static str,
    /// Needs more than one frame.
    pub animated: bool,
    /// Can leave the background see-through.
    pub alpha: bool,
    /// Where it sits among the popular formats, or None for "More formats".
    pub popular: Option<u8>,
    /// Shows its pictures one after another with no direction or repeat of its own (so a clip's play settings are baked in).
    pub baked: bool,
    /// Pictures to look at, not to play.
    pub stills: bool,
    /// Has a loop setting of its own.
    pub loops: bool,
    pub video: bool,
    /// Made by this build. Any other says `later` when it is picked.
    pub live: bool,
    /// What it says on a card that is greyed.
    pub later: &'static str,
    /// Added to the file name (`-icons`), for formats that are a set of files and not the frame itself.
    pub name_suffix: Option<&'static str>,
    /// Why "Transparent background" is off for it.
    pub no_alpha_why: &'static str,
}

const fn f(id: &'static str, title: &'static str, tag: &'static str, good_for: &'static str, icon: &'static str, ext: &'static str, animated: bool, alpha: bool) -> FormatInfo {
    FormatInfo { id, title, tag, good_for, icon, ext, animated, alpha, popular: None, baked: false, stills: false, loops: false, video: false, live: false, later: "Frameling can't make this one.", name_suffix: None, no_alpha_why: "" }
}

/// Every format today's dialog lists, in its order. The ones with `live` set are made by this build.
pub const FORMATS: &[FormatInfo] = &[
    FormatInfo { popular: Some(2), baked: true, video: true, live: true, no_alpha_why: "MP4 videos can't be see-through. Try WebM, GIF or PNG.", ..f("mp4", "MP4 video", "H.264", "Sharing and social media. Plays nearly everywhere.", "film", "mp4", true, false) },
    FormatInfo { video: true, baked: true, live: true, no_alpha_why: "This computer can't make see-through WebM. Try GIF, APNG or PNG sequence.", ..f("webm", "WebM video", "AV1", "The web, and videos with a see-through background.", "film", "webm", true, true) },
    FormatInfo { popular: Some(1), baked: true, loops: true, live: true, ..f("gif", "Animated GIF", "GIF", "Chats, forums and anywhere a video will not play.", "image", "gif", true, true) },
    FormatInfo { baked: true, loops: true, live: true, ..f("apng", "Animated PNG", "APNG", "Sharper than a GIF, with soft see-through edges.", "image", "png", true, true) },
    FormatInfo { live: true, ..f("png", "PNG picture", "This frame", "A single still picture you can use anywhere.", "image", "png", false, true) },
    FormatInfo { live: true, no_alpha_why: "JPEG pictures can't be see-through, so the background is painted in. Try PNG or WebP for a see-through picture.", ..f("jpeg", "JPEG picture", "This frame", "Forms and sites that will not take a PNG. Small files, no see-through.", "image", "jpg", false, false) },
    FormatInfo { baked: true, loops: true, live: true, ..f("webp", "WebP picture", "Still or moving", "Small pictures for chats and web pages, moving or still, with soft see-through edges.", "image", "webp", true, true) },
    FormatInfo { popular: Some(3), baked: true, stills: true, live: true, ..f("pngseq", "PNG sequence", ".zip", "Video editors and other tools that want one picture per frame.", "grid", "zip", true, true) },
    FormatInfo { live: true, ..f("svg", "SVG drawing", "This frame", "Vector art that stays sharp at any size.", "image", "svg", false, true) },
    FormatInfo { popular: Some(4), live: true, ..f("sheet", "Sprite sheet", "For games", "Godot, Unity, Phaser, PixiJS or a web page: every frame on one picture.", "grid", "png", true, true) },
    FormatInfo { baked: true, loops: true, live: true, ..f("lottie", "Lottie animation", "JSON", "Apps and websites: a small vector animation that plays at any size.", "play", "json", true, true) },
    FormatInfo { baked: true, loops: true, live: true, ..f("svganim", "Moving SVG", "Animated SVG", "A web page or an <img> tag: one file that plays by itself, sharp at any size.", "image", "svg", true, true) },
    FormatInfo { video: true, baked: true, live: true, ..f("prores", "ProRes video", ".mov 4444", "Video editors (Premiere, Final Cut, Resolve), with a see-through background.", "film", "mov", true, true) },
    FormatInfo { live: true, ..f("psd", "Photoshop layers", "PSD", "This frame with every layer kept: names, blend modes, folders.", "layers", "psd", false, true) },
    FormatInfo { baked: true, stills: true, live: true, ..f("pdf", "PDF", "Vector", "Printing and sharing sharp vector art. A page per frame, layers kept.", "vector", "pdf", true, true) },
    FormatInfo { baked: true, stills: true, live: true, ..f("ai", "Illustrator", ".ai", "Opens in Adobe Illustrator with real layers and every shape editable.", "vector", "ai", true, true) },
    FormatInfo { live: true, name_suffix: Some("-icons"), ..f("icons", "App icon set", ".zip", "An icon at every size: PNGs, a Windows .ico, a Mac .icns and the phone sizes.", "grid", "zip", false, true) },
    FormatInfo { live: true, name_suffix: Some("-favicon"), ..f("favicon", "Favicon set", ".zip", "The icon files a website needs, with the lines to paste into the page.", "image", "zip", false, true) },
    FormatInfo { baked: true, stills: true, live: true, name_suffix: Some("-stickers"), ..f("stickers", "Sticker and emoji pack", ".zip", "Slack, Teams, Discord, Telegram, WhatsApp, Signal, iMessage and LINE sizes, a folder for each.", "grid", "zip", true, true) },
    FormatInfo { baked: true, stills: true, live: true, name_suffix: Some("-contact-sheet"), no_alpha_why: "A contact sheet is a page of pictures, so each picture has a background (the page colour, or white).", ..f("contact", "Contact sheet", "All frames", "Every frame on one numbered page, for a review or a quick look.", "grid", "png", true, false) },
];

pub fn format_info(id: &str) -> &'static FormatInfo {
    FORMATS.iter().find(|f| f.id == id).unwrap_or(&FORMATS[0])
}

pub fn has_format(id: &str) -> bool {
    FORMATS.iter().any(|f| f.id == id)
}

/// The cards split into the popular ones (in ranked order) and the rest.
pub fn split_formats() -> (Vec<&'static FormatInfo>, Vec<&'static FormatInfo>) {
    let mut popular: Vec<&FormatInfo> = FORMATS.iter().filter(|f| f.popular.is_some()).collect();
    popular.sort_by_key(|f| f.popular);
    (popular, FORMATS.iter().filter(|f| f.popular.is_none()).collect())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum RangeKind {
    #[default]
    All,
    Clip,
    Frame,
    InOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    #[default]
    Grid,
    Packed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Content {
    #[default]
    Animation,
    Separate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum JsonStyle {
    #[default]
    Array,
    Hash,
}

/// Where a sprite sheet is going. Only the engines made by this build are listed in `ENGINES`.
pub const ENGINES: &[(&str, &str, &str, bool, bool)] = &[
    // id, title, files, game, live
    ("unity", "Unity", "Sliced sprites and animation clips", true, true),
    ("phaser", "Phaser", "Atlas and animations JSON", true, true),
    ("pixi", "PixiJS", "Spritesheet JSON with animations", true, true),
    ("css", "Web page (CSS)", "CSS classes and keyframes", false, true),
    ("json", "Any engine (JSON)", "A common JSON atlas", false, true),
    ("none", "Just the picture", "Only the PNG", false, true),
    ("godot", "Godot", "Sprite frames and a ready scene", true, true),
];

/// `SheetSettings` in types.ts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SheetSettings {
    /// 0 picks a roughly square layout.
    pub columns: u32,
    pub padding: u32,
    pub trim: bool,
    pub pot: bool,
    pub dedupe: bool,
    pub json: bool,
    pub godot: bool,
    pub godot_scene: bool,
    pub godot_path: String,
    pub engine: Option<String>,
    pub layout: Layout,
    pub extrude: u32,
    pub content: Content,
    pub separate_files: bool,
    pub json_style: JsonStyle,
    pub unity_script: bool,
}

impl Default for SheetSettings {
    fn default() -> Self {
        SheetSettings { columns: 0, padding: 0, trim: false, pot: false, dedupe: true, json: true, godot: false, godot_scene: false, godot_path: String::new(), engine: None, layout: Layout::Grid, extrude: 0, content: Content::Animation, separate_files: false, json_style: JsonStyle::Array, unity_script: true }
    }
}

impl SheetSettings {
    /// The engine, worked out from the older ticks when the settings were saved before engines existed.
    pub fn engine_id(&self) -> &str {
        match self.engine.as_deref() {
            Some(e) if ENGINES.iter().any(|x| x.0 == e) => e,
            _ if self.godot || self.godot_scene => "godot",
            _ if self.json => "json",
            _ => "none",
        }
    }

    /// The extrude is kept between 0 and 8.
    pub fn extrude_px(&self) -> u32 {
        self.extrude.min(8)
    }
}

/// `ExportSettings` in types.ts (the parts this build knows).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportSettings {
    pub format: String,
    pub range: RangeKind,
    pub clip_id: Option<String>,
    /// Output size as a multiple of the document size.
    pub scale: f64,
    pub transparent: bool,
    pub r#loop: bool,
    /// The loop setting was picked by hand, so a clip's own no longer sets it.
    pub loop_touched: bool,
    /// GIF only.
    pub dither: bool,
    pub sheet: SheetSettings,
    /// JPEG only: 1 to 100 (missing = 90).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jpeg_quality: Option<f64>,
    /// WebP only: 1 to 100 (missing = 85).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webp_quality: Option<f64>,
    /// WebP only: lose nothing (missing = yes for pixel art, no otherwise).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webp_lossless: Option<bool>,
    /// Contact sheet: `small`, `medium` (missing) or `large`; the columns (0 or missing picks them); the numbers; `light` (missing) or `dark`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_columns: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_labels: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_page: Option<String>,
    /// App icon set only: which parts to make (missing = the pictures, .ico and .icns, not the phone sizes).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_files: Option<IconParts>,
    /// Icons and favicons: a drawing that is not square is shown whole (`fit`, missing) or fills the square (`fill`). Today's keeps this
    /// as a remembered choice (`export.iconFit`), so it is a setting here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_fit: Option<String>,
    /// Lottie only.
    /// WebM only: `av1` (missing) or `vp9`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webm_codec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lottie_pictures: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lottie_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dot_lottie_version: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lottie_soft: Option<String>,
    /// Illustrator only, what several frames become: `one` (missing), `files`, `artboards` or `pages`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ai_frames: Option<String>,
    /// Stickers: the apps picked, as a comma list (missing = every app).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sticker_for: Option<String>,
    /// What goes out: the drawing's frames (missing), each of its layers, or each of its artboards.
    #[serde(skip_serializing_if = "Items::is_frames")]
    pub items: Items,
    /// How the layers or artboards go out: `each` (a file each), `joined` (in order, as one), `merged` (layers, stacked as they are) or `atlas` (artboards packed onto one sheet).
    /// Missing = whichever suits the format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items_as: Option<String>,
    /// Which layers or artboards, as a comma list of ids (missing = the layers that are showing, or every artboard).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_ids: Option<String>,
    /// The name typed for the export (missing = the drawing's own name).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// "Trim to what's visible": each picture is cut to the smallest box around its visible pixels, and an animation to one box that fits
    /// every frame (missing = no).
    #[serde(skip_serializing_if = "is_false")]
    pub trim: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// The formats that write pictures, so can leave their empty edges out.
pub fn can_trim(format: &str) -> bool {
    matches!(format, "png" | "jpeg" | "webp" | "pngseq" | "gif" | "apng" | "sheet" | "mp4" | "webm" | "prores")
}

/// What an export is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Items {
    #[default]
    Frames,
    Layers,
    Artboards,
}

impl Items {
    pub fn is_frames(&self) -> bool {
        *self == Items::Frames
    }
}

impl ExportSettings {
    /// The ids picked by hand, or None when the usual ones go out.
    pub fn picked_ids(&self) -> Option<Vec<&str>> {
        self.item_ids.as_deref().map(|t| t.split(',').filter(|x| !x.is_empty()).collect())
    }

    pub fn pick_ids(&mut self, ids: Option<Vec<String>>) {
        self.item_ids = ids.map(|l| l.join(","));
    }

    /// Whether this export leaves out the empty edges: the one option, which a sprite sheet's own older "trim" tick also counts as.
    pub fn trims(&self) -> bool {
        can_trim(&self.format) && (self.trim || (self.format == "sheet" && self.sheet.trim))
    }

    /// Turns "Trim to what's visible" on or off, for the sheet's older tick as well, so the two never disagree.
    pub fn set_trim(&mut self, on: bool) {
        self.trim = on;
        self.sheet.trim = on;
    }

    /// Back to the drawing's frames, under the drawing's own name.
    pub fn plain_items(&mut self) {
        (self.items, self.items_as, self.item_ids, self.name) = (Items::Frames, None, None, None);
    }
}

/// `IconParts` in icons.ts: which parts of an app icon set to make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IconParts {
    pub png: bool,
    pub ico: bool,
    pub icns: bool,
    pub mobile: bool,
}

impl Default for IconParts {
    fn default() -> Self {
        IconParts { png: true, ico: true, icns: true, mobile: false }
    }
}

impl Default for ExportSettings {
    fn default() -> Self {
        ExportSettings {
            format: "png".into(),
            range: RangeKind::All,
            clip_id: None,
            scale: 1.0,
            transparent: false,
            r#loop: true,
            loop_touched: false,
            dither: false,
            sheet: SheetSettings::default(),
            jpeg_quality: None,
            webp_quality: None,
            webp_lossless: None,
            contact_size: None,
            contact_columns: None,
            contact_labels: None,
            contact_page: None,
            icon_files: None,
            icon_fit: None,
            webm_codec: None,
            lottie_pictures: None,
            lottie_file: None,
            dot_lottie_version: None,
            lottie_soft: None,
            ai_frames: None,
            sticker_for: None,
            items: Items::Frames,
            items_as: None,
            item_ids: None,
            name: None,
            trim: false,
        }
    }
}

/// What an Illustrator file does with several frames (`aiFramesOf`): `one` (the frame being looked at), `files` (a zip with a .ai for each),
/// `artboards` (side by side in one file) or `pages` (a PDF page each, in a file Illustrator opens as a PDF).
pub fn ai_frames_of(s: &ExportSettings) -> &str {
    match s.ai_frames.as_deref() {
        Some(f @ ("files" | "artboards" | "pages")) if s.format == "ai" => f,
        _ => "one",
    }
}

/// One frame comes out: the format is a still, or "This frame" is picked, or an Illustrator file is set to one frame.
pub fn one_frame_only(s: &ExportSettings) -> bool {
    !format_info(&s.format).animated || s.range == RangeKind::Frame || (s.format == "ai" && ai_frames_of(s) == "one")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cards_come_in_todays_order() {
        let (popular, more) = split_formats();
        assert_eq!(popular.iter().map(|f| f.id).collect::<Vec<_>>(), ["gif", "mp4", "pngseq", "sheet"]);
        assert_eq!(more.first().map(|f| f.id), Some("webm"));
        assert_eq!(FORMATS.len(), 20);
    }

    #[test]
    fn settings_saved_before_engines_still_read() {
        let s: ExportSettings = serde_json::from_str(r#"{"format":"sheet","scale":2,"sheet":{"columns":3,"json":true}}"#).unwrap();
        assert_eq!(s.sheet.engine_id(), "json");
        assert_eq!(s.sheet.columns, 3);
        assert!(s.sheet.dedupe);
        let none: SheetSettings = serde_json::from_str(r#"{"json":false}"#).unwrap();
        assert_eq!(none.engine_id(), "none");
    }

    #[test]
    fn the_items_and_the_name_are_only_written_once_picked() {
        let plain = serde_json::to_value(ExportSettings::default()).unwrap();
        assert!(["items", "itemsAs", "itemIds", "name"].iter().all(|k| plain.get(k).is_none()), "older settings stay as they were");
        let mut s = ExportSettings { items: Items::Layers, items_as: Some("each".into()), name: Some("Hero".into()), ..Default::default() };
        s.pick_ids(Some(vec!["a".into(), "b".into()]));
        let back: ExportSettings = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.picked_ids(), Some(vec!["a", "b"]));
        s.pick_ids(Some(vec![]));
        assert_eq!(s.picked_ids(), Some(vec![]), "nothing ticked is not the same as never picked");
        s.plain_items();
        assert_eq!(s, ExportSettings::default());
    }
}
