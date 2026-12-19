//! Exporting layers from the Export window: each layer as its own file, or all of them in one (a sprite for each on a sheet, a picture for
//! each in a PNG sequence, one after another in a GIF or a video), or stacked as they are in the drawing with the rest left out. On its own a
//! layer comes out whole: its see-through and effects are kept, and so are its folders'; what other layers do to it (a mask over it, the
//! layer it is clipped to) is left off. Stacked, masks and clipping between the layers that go out are kept.

use crate::artboard_export::{take_files, ArtboardPlan, Mode};
use crate::plan::{doc_length, file_safe, is_animated, out_name, plan_export};
use crate::run::{run_export, run_layers, Made, Progress, RunCtx, Stop};
use crate::settings::{format_info, Content, ExportSettings, Items, RangeKind};
use fl_doc::folders::{layer_folders, layer_shown, layer_tree, TreeNode};
use fl_doc::jv::{list, s, s_or_empty, truthy};
use fl_format::load::Blobs;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;

/// A layer with a picture of its own: not the camera, and not a layer of bones.
pub fn has_picture(l: &Value) -> bool {
    s(l, "kind") != Some("camera") && !l.get("rig").is_some_and(|r| !r.is_null())
}

/// The layers that can go out, bottom first.
pub fn layers_of(doc: &Value) -> Vec<&Value> {
    list(doc, "layers").iter().filter(|l| has_picture(l)).collect()
}

/// The layers that go out until someone picks others: what is showing, without reference layers and masks (a mask is only a cutter).
pub fn usual_ids(doc: &Value) -> Vec<String> {
    layers_of(doc).into_iter().filter(|l| layer_shown(doc, l) && !truthy(l.get("reference")) && !truthy(l.get("mask"))).map(|l| s_or_empty(l, "id").to_string()).collect()
}

/// The layers these settings send out, bottom first.
pub fn chosen_ids(doc: &Value, st: &ExportSettings) -> Vec<String> {
    match st.picked_ids() {
        Some(ids) => layers_of(doc).into_iter().map(|l| s_or_empty(l, "id")).filter(|id| ids.contains(id)).map(str::to_string).collect(),
        None => usual_ids(doc),
    }
}

/// The drawing with just this layer's picture in it, shown. The camera and the bones stay, since they place the layer.
pub fn layer_doc(doc: &Value, id: &str) -> Value {
    let folders: HashSet<String> = list(doc, "layers").iter().find(|l| s(l, "id") == Some(id)).map(|l| layer_folders(doc, l).iter().map(|f| s_or_empty(f, "id").to_string()).collect()).unwrap_or_default();
    let mut d = doc.clone();
    if let Some(Value::Array(layers)) = d.get_mut("layers") {
        layers.retain(|l| s(l, "id") == Some(id) || !has_picture(l));
        if let Some(Value::Object(l)) = layers.iter_mut().find(|l| s(l, "id") == Some(id)) {
            l.insert("visible".into(), Value::Bool(true));
            for k in ["reference", "mask", "clipToBelow"] {
                l.shift_remove(k);
            }
        }
    }
    for f in folders {
        if let Some(f) = d.get_mut("folders").and_then(|all| all.get_mut(&f)) {
            f["visible"] = Value::Bool(true);
        }
    }
    d
}

/// Which clipped layers and masks among `ids` still have what they work on: a clipped layer its base, a mask something under it in its level.
/// The same walk as the renderer's plan (`fl_render::composite`). True when anything in this level goes out.
fn ties(nodes: &[TreeNode], ids: &HashSet<&str>, kept: &mut HashSet<String>) -> bool {
    // The base for clipped layers, and whether it goes out; none at the bottom of a level and after a mask.
    let (mut base, mut any) = (None, false);
    for n in nodes {
        match n {
            TreeNode::Folder { children, .. } => {
                let on = ties(children, ids, kept);
                base = Some(on);
                any |= on;
            }
            TreeNode::Layer { layer, .. } => {
                let id = s_or_empty(layer, "id");
                let on = ids.contains(id);
                let mask = truthy(layer.get("mask"));
                let clipped = !mask && truthy(layer.get("clipToBelow"));
                if on && ((mask && any) || (clipped && base == Some(true))) {
                    kept.insert(id.to_string());
                }
                if mask {
                    base = None;
                } else if !clipped {
                    base = Some(on);
                }
                any |= on;
            }
        }
    }
    any
}

/// The drawing with just these layers in it, shown, stacked as they are. A mask or clipping stays when what it works on goes out too, and
/// is let go of when it doesn't, so it never lands on another layer. The camera and the bones stay, since they place the layers.
pub fn merged_doc(doc: &Value, ids: &[String]) -> Value {
    let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let mut kept = HashSet::new();
    ties(&layer_tree(doc), &set, &mut kept);
    let folders: HashSet<String> = list(doc, "layers").iter().filter(|l| set.contains(s_or_empty(l, "id"))).flat_map(|l| layer_folders(doc, l)).map(|f| s_or_empty(f, "id").to_string()).collect();
    let mut d = doc.clone();
    if let Some(Value::Array(layers)) = d.get_mut("layers") {
        layers.retain(|l| set.contains(s_or_empty(l, "id")) || !has_picture(l));
        for l in layers.iter_mut().filter(|l| set.contains(s_or_empty(l, "id"))) {
            let tied = kept.contains(s_or_empty(l, "id"));
            let Some(l) = l.as_object_mut() else { continue };
            l.shift_remove("reference");
            // A mask that is switched off stays off.
            if !(tied && truthy(l.get("mask"))) {
                l.insert("visible".into(), Value::Bool(true));
            }
            if !tied {
                l.shift_remove("mask");
                l.shift_remove("clipToBelow");
            }
        }
    }
    for f in folders {
        if let Some(f) = d.get_mut("folders").and_then(|all| all.get_mut(&f)) {
            f["visible"] = Value::Bool(true);
        }
    }
    d
}

/// A name for each of these layers that is safe in a file and unlike the others, whatever the case ("Arm", then "arm-2").
pub fn layer_names(doc: &Value, ids: &[String]) -> Vec<String> {
    let mut taken: HashSet<String> = HashSet::new();
    ids.iter()
        .map(|id| {
            let name = list(doc, "layers").iter().find(|l| s(l, "id") == Some(id.as_str())).and_then(|l| s(l, "name")).unwrap_or("");
            let base = file_safe(name, "Layer");
            let free = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") }).find(|c| !taken.contains(&c.to_lowercase())).unwrap_or_else(|| base.clone());
            taken.insert(free.to_lowercase());
            free
        })
        .collect()
}

/// Why a way of sending layers out doesn't go with this format, or None when it does.
pub fn layers_off(mode: Mode, st: &ExportSettings) -> Option<&'static str> {
    let together = matches!(st.format.as_str(), "sheet" | "gif" | "apng" | "webp" | "pngseq" | "contact" | "stickers" | "mp4" | "webm" | "prores");
    (mode == Mode::Joined && !together).then_some("Pick a sprite sheet, an animation or a video for this")
}

/// How these settings send layers out: the way picked, or the one that suits the format. One when the settings are not for layers.
pub fn layers_mode(doc: &Value, st: &ExportSettings) -> Mode {
    if st.items != Items::Layers {
        return Mode::One;
    }
    // A sheet is for putting many on one picture, and an animation of a still layer would only have the one frame.
    let suits = if st.format == "sheet" || (format_info(&st.format).animated && !is_animated(doc) && doc_length(doc) < 2) { Mode::Joined } else { Mode::Each };
    let picked = Mode::from_word(st.items_as.as_deref()).map(|m| if matches!(m, Mode::Each | Mode::Merged) { m } else { Mode::Joined }).unwrap_or(suits);
    if layers_off(picked, st).is_some() { Mode::Each } else { picked }
}

/// The settings one layer goes out with, and the drawing it is drawn from: named after the export, then the layer.
pub fn one_layer(doc: &Value, id: &str, layer: &str, st: &ExportSettings, alone: bool) -> (Value, ExportSettings) {
    let mut d = layer_doc(doc, id);
    d["name"] = Value::String(format!("{}-{layer}", file_safe(s_or_empty(doc, "name"), "Untitled")));
    // A name typed for one layer alone is just that name.
    let name = crate::plan::typed_name(st).map(|t| if alone { t } else { format!("{t}-{layer}") });
    (d, ExportSettings { name, ..st.clone() })
}

/// A set of layers as the pictures of one export.
pub struct LayerSet<'a> {
    pub root: &'a Value,
    pub ids: Vec<String>,
    pub names: Vec<String>,
    /// The frame every layer is drawn at.
    pub frame: usize,
}

impl<'a> LayerSet<'a> {
    pub fn new(root: &'a Value, ids: &[String], frame: usize) -> LayerSet<'a> {
        LayerSet { root, ids: ids.to_vec(), names: layer_names(root, ids), frame }
    }

    /// The drawing of picture N.
    pub fn doc_of(&self, n: usize) -> Value {
        layer_doc(self.root, self.ids.get(n).map_or("", String::as_str))
    }

    /// The drawing the export is planned on: a frame for each layer, with a marker naming it, and none of the animation's own clips or sound.
    pub fn strip(&self) -> Value {
        let mut d = self.root.clone();
        d["length"] = json!(self.ids.len().max(1));
        d["animated"] = json!(true);
        d["clips"] = json!([]);
        d["markers"] = self.names.iter().enumerate().map(|(i, n)| json!({"id": format!("layer-{i}"), "frame": i, "name": n})).collect();
        if let Some(o) = d.as_object_mut() {
            for k in ["audio", "inOut", "flow", "editing"] {
                o.shift_remove(k);
            }
        }
        d
    }
}

/// The settings for layers all in one: every one of them, and on a sheet each is a sprite of its own.
pub fn together_settings(st: &ExportSettings) -> ExportSettings {
    let mut s = ExportSettings { range: RangeKind::All, clip_id: None, ..st.clone() };
    s.sheet.content = Content::Separate;
    s.sheet.separate_files = false;
    s
}

/// The plan for a layers export. None when the settings are for something else.
pub fn plan_layers(doc: &Value, st: &ExportSettings, current_frame: usize) -> Option<ArtboardPlan> {
    let mode = layers_mode(doc, st);
    if mode == Mode::One {
        return None;
    }
    let ids = chosen_ids(doc, st);
    let blank = ArtboardPlan { mode, files: 0, frames: 0, size: None, frame_size: None, sizes_vary: false, problem: None };
    if ids.is_empty() {
        return Some(ArtboardPlan { problem: Some("Pick at least one layer to export.".into()), ..blank });
    }
    if mode == Mode::Joined {
        let mut p = plan_export(&LayerSet::new(doc, &ids, current_frame).strip(), &together_settings(st), 0);
        if format_info(&st.format).video && ids.len() < 2 {
            p.problem = Some("A video needs at least two pictures. Tick another layer, or pick a picture format.".into());
        }
        return Some(ArtboardPlan { files: 1, frames: p.count, size: Some((p.width, p.height)), problem: p.problem, ..blank });
    }
    if mode == Mode::Merged {
        let p = plan_export(&merged_doc(doc, &ids), st, current_frame);
        return Some(ArtboardPlan { files: 1, frames: p.count, size: Some((p.width, p.height)), problem: p.problem, ..blank });
    }
    // Every layer is the drawing's size and length, so one plan is all of theirs.
    let p = plan_export(doc, st, current_frame);
    let mut problem = p.problem;
    if problem.is_none() && st.format == "prores" && ids.len() > 1 {
        problem = Some(PRORES_ONE.into());
    }
    Some(ArtboardPlan { files: ids.len(), frames: p.count * ids.len(), frame_size: Some((p.width, p.height)), problem, ..blank })
}

const PRORES_ONE: &str = "ProRes makes one film at a time. Tick one layer, or pick another format.";

/// The line at the foot of the window for a layers export.
pub fn layers_summary(a: &ArtboardPlan) -> String {
    match (a.mode, a.size) {
        (Mode::Joined, Some((w, h))) => format!("{} layer{} in one, {w} \u{d7} {h} px each", a.frames, if a.frames == 1 { "" } else { "s" }),
        (Mode::Merged, Some((w, h))) => format!("{} frame{}, {w} \u{d7} {h} px, just the ticked layers", a.frames, if a.frames == 1 { "" } else { "s" }),
        _ => crate::artboard_export::summary(a),
    }
}

pub struct LayersJob<'a> {
    pub root: &'a Value,
    pub ids: &'a [String],
    pub blobs: &'a Blobs,
    pub settings: &'a ExportSettings,
    pub frame: usize,
    pub cancel: &'a AtomicBool,
    pub progress: &'a (dyn Fn(Progress) + Sync),
    pub threads: u16,
}

/// Each layer exported on its own, the way the window is set: every file they make, and what some file could not keep.
pub fn each_layer(job: &LayersJob) -> Result<(Vec<(String, Vec<u8>)>, Vec<String>), Stop> {
    let n = job.ids.len();
    if n == 0 {
        return Err(Stop::Problem("Pick at least one layer to export.".into()));
    }
    if job.settings.format == "prores" && n > 1 {
        return Err(Stop::Problem(PRORES_ONE.into()));
    }
    let names = layer_names(job.root, job.ids);
    let (mut files, mut notes) = (Vec::new(), Vec::new());
    for (k, (id, name)) in job.ids.iter().zip(&names).enumerate() {
        let (doc, st) = one_layer(job.root, id, name, job.settings, false);
        let step = |q: Progress| (job.progress)(Progress { done: k * 100 + q.done * 100 / q.total.max(1), total: n * 100, label: format!("{name}: {}", q.label) });
        let made = run_export(&RunCtx { doc: &doc, blobs: job.blobs, settings: &st, current_frame: job.frame, cancel: job.cancel, progress: &step, threads: job.threads })?;
        take_files(&mut files, made.output);
        notes.extend(made.notes.into_iter().map(|t| format!("{name}: {t}")));
    }
    Ok((files, notes))
}

/// Every layer as one picture of a single export, each as it looks on the frame being looked at.
pub fn layers_together(job: &LayersJob) -> Result<Made, Stop> {
    if job.ids.is_empty() {
        return Err(Stop::Problem("Pick at least one layer to export.".into()));
    }
    let set = LayerSet::new(job.root, job.ids, job.frame);
    run_layers(&RunCtx { doc: &set.strip(), blobs: job.blobs, settings: &together_settings(job.settings), current_frame: 0, cancel: job.cancel, progress: job.progress, threads: job.threads }, &set)
}

/// The name the whole set goes under when it lands in one zip.
pub fn set_file_name(doc: &Value, st: &ExportSettings, what: &str) -> String {
    crate::plan::typed_name(st).unwrap_or_else(|| format!("{}-{what}", out_name(doc, st)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::Output;

    fn rect(id: &str, x: f64, fill: &str) -> Value {
        let points: Vec<Value> = [(x, 0.0), (x + 10.0, 0.0), (x + 10.0, 20.0), (x, 20.0)].iter().map(|p| json!({"x": p.0, "y": p.1})).collect();
        json!({"id": id, "type": "path", "paths": [{"closed": true, "points": points}], "fill": fill, "stroke": null, "opacity": 1})
    }

    /// Two boxes side by side on layers of their own, a guide, a mask over the lot, and a layer that is hidden inside a hidden folder.
    fn doc() -> Value {
        let layer = |id: &str, name: &str| json!({"id": id, "name": name, "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": format!("c{id}"), "start": 0, "length": 1, "drawingId": format!("d{id}")}]});
        let mut guide = layer("g", "Guide");
        guide["reference"] = json!(true);
        let mut mask = layer("m", "Cutter");
        mask["mask"] = json!("show");
        let mut hidden = layer("h", "arm");
        hidden["visible"] = json!(false);
        hidden["folder"] = json!("f");
        let mut b = layer("b", "Arm");
        b["clipToBelow"] = json!(true);
        let drawing = |id: &str, x: f64, fill: &str| json!({"id": format!("d{id}"), "kind": "vector", "shapes": [rect(&format!("s{id}"), x, fill)]});
        json!({"id": "doc", "name": "Hero", "width": 20, "height": 20, "fps": 12, "length": 1, "background": "#ffffff", "clips": [], "markers": [], "symbols": {},
            "folders": {"f": {"id": "f", "name": "Spare", "visible": false, "opacity": 1}},
            "layers": [layer("a", "Body"), b, guide, hidden, mask, {"id": "cam", "name": "Camera", "kind": "camera", "visible": false, "locked": false, "opacity": 1, "cels": []}],
            "drawings": {"da": drawing("a", 0.0, "#ff0000"), "db": drawing("b", 10.0, "#0000ff"), "dg": drawing("g", 0.0, "#00ff00"), "dh": drawing("h", 10.0, "#00ff00"), "dm": drawing("m", 0.0, "#000000")}})
    }

    fn st(format: &str) -> ExportSettings {
        ExportSettings { format: format.into(), items: Items::Layers, transparent: true, ..Default::default() }
    }

    fn ids(l: &[&str]) -> Vec<String> {
        l.iter().map(|x| x.to_string()).collect()
    }

    fn job<'a>(root: &'a Value, ids: &'a [String], blobs: &'a Blobs, st: &'a ExportSettings, cancel: &'a AtomicBool) -> LayersJob<'a> {
        LayersJob { root, ids, blobs, settings: st, frame: 0, cancel, progress: &|_| {}, threads: 0 }
    }

    fn pixel(png: &[u8], x: u32, y: u32) -> [u8; 4] {
        let img = crate::pngio::decode_png(png).unwrap();
        let i = ((y * img.width + x) * 4) as usize;
        img.rgba[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn the_layers_that_show_go_out_until_others_are_picked() {
        let d = doc();
        assert_eq!(usual_ids(&d), ["a", "b"]);
        let mut s = st("png");
        assert_eq!(chosen_ids(&d, &s), ["a", "b"]);
        s.pick_ids(Some(ids(&["h", "a", "gone", "cam"])));
        assert_eq!(chosen_ids(&d, &s), ["a", "h"], "in the drawing's order, without one that is gone or has no picture");
        assert_eq!(layer_names(&d, &ids(&["b", "h"])), ["Arm", "arm-2"], "a disk that ignores case keeps both");
    }

    #[test]
    fn each_layer_is_a_file_of_its_own_and_comes_out_whole() {
        let (d, blobs, cancel) = (doc(), Blobs::default(), AtomicBool::new(false));
        let s = st("png");
        let l = ids(&["a", "b", "h"]);
        let (files, _) = each_layer(&job(&d, &l, &blobs, &s, &cancel)).unwrap();
        assert_eq!(files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["Hero-Body.png", "Hero-Arm.png", "Hero-arm-2.png"]);
        assert_eq!((pixel(&files[0].1, 4, 10), pixel(&files[0].1, 15, 10)[3]), ([255, 0, 0, 255], 0));
        assert_eq!(pixel(&files[1].1, 15, 10), [0, 0, 255, 255], "clipped to the body on the canvas, whole here");
        assert_eq!(pixel(&files[2].1, 15, 10), [0, 255, 0, 255], "a hidden layer that is ticked is drawn");
        let named = ExportSettings { name: Some("Knight.png".into()), ..s };
        let (files, _) = each_layer(&job(&d, &l[..1], &blobs, &named, &cancel)).unwrap();
        assert_eq!(files[0].0, "Knight-Body.png");
    }

    #[test]
    fn together_the_picked_layers_are_stacked_and_the_rest_is_left_out() {
        let (mut d, blobs, cancel) = (doc(), Blobs::default(), AtomicBool::new(false));
        let mut s = st("png");
        s.items_as = Some("merged".into());
        assert_eq!(layers_mode(&d, &s), Mode::Merged);
        let picture = |d: &Value, l: &[&str]| {
            let m = merged_doc(d, &ids(l));
            let made = run_export(&RunCtx { doc: &m, blobs: &blobs, settings: &s, current_frame: 0, cancel: &cancel, progress: &|_| {}, threads: 0 }).unwrap();
            let Output::File { name, bytes } = made.output else { panic!("one picture") };
            assert_eq!(name, "Hero.png");
            (pixel(&bytes, 4, 10), pixel(&bytes, 15, 10))
        };
        const NONE: [u8; 4] = [0; 4];
        // The body at the left and the arm at the right. The arm is clipped to the body, so with it there the arm shows nowhere.
        assert_eq!(picture(&d, &["a", "b"]), ([255, 0, 0, 255], NONE));
        assert_eq!(picture(&d, &["b"]), (NONE, [0, 0, 255, 255]), "without the body there is nothing to clip to");
        assert_eq!(picture(&d, &["a", "h"]), ([255, 0, 0, 255], [0, 255, 0, 255]), "a hidden layer in a hidden folder is shown");
        assert_eq!(picture(&d, &["b", "g"]), ([0, 255, 0, 255], [0, 0, 255, 255]), "not clipped to the guide that happens to be there");
        // The mask covers the left half: it cuts when something under it goes out, keeps to itself when switched off, and is drawn alone.
        assert_eq!(picture(&d, &["a", "h", "m"]), ([255, 0, 0, 255], NONE));
        assert_eq!(picture(&d, &["m"]), ([0, 0, 0, 255], NONE));
        d["layers"][4]["visible"] = json!(false);
        assert_eq!(picture(&d, &["a", "h", "m"]), ([255, 0, 0, 255], [0, 255, 0, 255]));
        s.pick_ids(Some(ids(&["a", "h"])));
        let p = plan_layers(&d, &s, 0).unwrap();
        assert_eq!((p.files, layers_summary(&p).as_str()), (1, "1 frame, 20 \u{d7} 20 px, just the ticked layers"));
        s.pick_ids(Some(Vec::new()));
        assert!(plan_layers(&d, &s, 0).unwrap().problem.is_some());
    }

    #[test]
    fn trimmed_layers_are_each_cut_to_their_own_art() {
        let (d, blobs, cancel) = (doc(), Blobs::default(), AtomicBool::new(false));
        let l = ids(&["a", "b"]);
        let size = |s: &ExportSettings| {
            let (files, _) = each_layer(&job(&d, &l, &blobs, s, &cancel)).unwrap();
            files.iter().map(|f| crate::pngio::decode_png(&f.1).map(|i| (i.width, i.height)).unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(size(&st("png")), [(20, 20), (20, 20)]);
        // Each box is 10 wide and 20 tall, at the left for the body and the right for the arm.
        assert_eq!(size(&ExportSettings { trim: true, ..st("png") }), [(10, 20), (10, 20)]);
    }

    #[test]
    fn a_sheet_has_a_sprite_for_each_layer_under_its_name() {
        let (d, blobs, cancel) = (doc(), Blobs::default(), AtomicBool::new(false));
        let mut s = st("sheet");
        s.name = Some("Knight Parts".into());
        assert_eq!(layers_mode(&d, &s), Mode::Joined);
        let l = ids(&["a", "b"]);
        let Output::Files { files, main, .. } = layers_together(&job(&d, &l, &blobs, &s, &cancel)).unwrap().output else { panic!("a set of files") };
        assert_eq!(main, "Knight Parts.png");
        let json = String::from_utf8(files.iter().find(|f| f.0 == "Knight Parts.json").unwrap().1.clone()).unwrap();
        assert!(json.contains("\"Body\"") && json.contains("\"Arm\""), "{json}");
        let Output::File { name, bytes } = layers_together(&job(&d, &l, &blobs, &st("pngseq"), &cancel)).unwrap().output else { panic!("one zip") };
        assert_eq!(name, "Hero.zip");
        let zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut inside: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        inside.sort();
        assert_eq!(inside, ["Hero-Arm.png", "Hero-Body.png"]);
    }

    #[test]
    fn the_way_out_suits_the_format_until_one_is_picked() {
        let d = doc();
        assert_eq!(layers_mode(&d, &ExportSettings::default()), Mode::One);
        assert_eq!((layers_mode(&d, &st("png")), layers_mode(&d, &st("gif"))), (Mode::Each, Mode::Joined));
        let mut moving = d.clone();
        moving["length"] = json!(12);
        assert_eq!(layers_mode(&moving, &st("gif")), Mode::Each, "each layer has an animation of its own");
        let joined = ExportSettings { items_as: Some("joined".into()), ..st("svg") };
        assert_eq!(layers_mode(&d, &joined), Mode::Each, "an SVG can't hold them all, so it is a file each");
        let p = plan_layers(&d, &st("png"), 0).unwrap();
        assert_eq!((p.files, p.frames, layers_summary(&p).as_str()), (2, 2, "2 files, 2 frames in all, 20 \u{d7} 20 px each"));
        assert_eq!(layers_summary(&plan_layers(&d, &st("gif"), 0).unwrap()), "2 layers in one, 20 \u{d7} 20 px each");
        let none = ExportSettings { item_ids: Some(String::new()), ..st("png") };
        assert_eq!(plan_layers(&d, &none, 0).unwrap().problem.as_deref(), Some("Pick at least one layer to export."));
    }
}
