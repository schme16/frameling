//! The engines the first wave left greyed: a web page with CSS, Unity, and Godot's sprite sheet (`src/export/engines.ts`, the Godot and
//! Unity parts of `sheet.ts`). Plain text and numbers, held to the exact text today's writes.

use crate::clip_play::direction_name;
use crate::pack::At;
use crate::plan::slug;
use crate::sheet::{animation_runs, play_extras, Animation, Cell, Layout};
use fl_format::load::js::n as jn;
use fl_geom::js::num_to_string as num;
use serde_json::{json, Map, Value};

pub struct Data<'a> {
    pub image: &'a str,
    pub layout: &'a Layout,
    pub cells: &'a [Cell],
    pub cell_of_frame: &'a [usize],
    pub animations: &'a [Animation],
    pub names: &'a [String],
}

fn round_to(n: f64, k: f64) -> f64 {
    ((n * k) + 0.5).floor() / k
}

// ---------------------------------------------------------------- Unity

/// What the Unity importer script reads: rects counted from the bottom (Unity's way), a pivot that keeps trimmed frames in place.
pub fn unity_sheet(d: &Data, pixel_art: bool) -> Value {
    let h_all = d.layout.height as f64;
    let ppu = d.cells.first().map(|c| c.source.1 as f64).unwrap_or(100.0).max(1.0);
    let frames: Vec<Value> = d
        .cells
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let at = d.layout.positions[i];
            let (w, h) = (c.image.width as f64, c.image.height as f64);
            let pivot_x = (c.source.0 as f64 / 2.0 - c.trim.x as f64) / w;
            let pivot_y = (c.trim.y as f64 + h - c.source.1 as f64 / 2.0) / h;
            json!({"name": d.names[i], "x": at.x, "y": jn(h_all - at.y as f64 - h), "w": c.image.width, "h": c.image.height, "pivotX": jn(round_to(pivot_x, 10000.0)), "pivotY": jn(round_to(pivot_y, 10000.0))})
        })
        .collect();
    let animations: Vec<Value> = d
        .animations
        .iter()
        .map(|a| {
            let runs = animation_runs(&a.frames, d.cell_of_frame);
            let mut m = Map::new();
            m.insert("name".into(), json!(a.name));
            m.insert("fps".into(), jn(a.fps));
            m.insert("loop".into(), json!(a.r#loop));
            for (k, v) in play_extras(a) {
                m.insert(k.into(), v);
            }
            m.insert("frames".into(), Value::Array(runs.iter().map(|r| json!(d.names[r.0])).collect()));
            m.insert("holds".into(), Value::Array(runs.iter().map(|r| json!(r.1)).collect()));
            Value::Object(m)
        })
        .collect();
    json!({"format": "frameling-unity", "version": 1, "image": d.image, "width": d.layout.width, "height": d.layout.height, "pixelsPerUnit": jn(ppu), "pixelArt": pixel_art, "frames": frames, "animations": animations})
}

pub const UNITY_SCRIPT_NAME: &str = "FramelingSheetImporter.cs";
pub const UNITY_ASMDEF_NAME: &str = "FramelingSheetImporter.asmdef";
/// The small editor script that slices a sheet and makes the animation clips (the same text today's writes).
pub const UNITY_SCRIPT: &str = include_str!("../assets/unity/FramelingSheetImporter.cs");
pub const UNITY_ASMDEF: &str = include_str!("../assets/unity/FramelingSheetImporter.asmdef");

// ---------------------------------------------------------------- CSS

pub fn css_id(s: &str) -> String {
    slug(&s.replace('_', "-"), "sprite")
}

/// The class prefix: a CSS name cannot start with a digit, so "2D Hero" becomes "sprite-2d-hero".
pub fn css_prefix(s: &str) -> String {
    let id = css_id(s);
    if id.starts_with(|c: char| c.is_ascii_digit()) { format!("sprite-{id}") } else { id }
}

/// Class name pieces for each name, made different where two names would give the same one ("Idle" and "idle").
pub fn css_ids(names: &[String], taken: &[String]) -> Vec<String> {
    let mut used: std::collections::HashSet<String> = taken.iter().cloned().collect();
    names
        .iter()
        .map(|n| {
            let base = css_id(n);
            let mut id = base.clone();
            let mut k = 2;
            while used.contains(&id) {
                id = format!("{base}-{k}");
                k += 1;
            }
            used.insert(id.clone());
            id
        })
        .collect()
}

fn css_names(d: &Data, separate: bool) -> (Vec<String>, Vec<String>) {
    let frames = css_ids(d.names, &[]);
    if separate {
        return (frames, Vec::new());
    }
    let taken: Vec<String> = frames.iter().map(|f| format!("frame-{f}")).collect();
    let anims: Vec<String> = d.animations.iter().map(|a| a.name.clone()).collect();
    (frames, css_ids(&anims, &taken))
}

fn pct(n: f64) -> String {
    format!("{}%", num(round_to(n, 1000.0)))
}

fn pos(at: At) -> String {
    let part = |v: u32| if v != 0 { format!("{}px", -(v as i64)) } else { "0".to_string() };
    format!("{} {}", part(at.x), part(at.y))
}

/// CSS sprites: a base class with the picture, a class per frame, and for animations a class that plays it with keyframes (held frames
/// last their full time). Use as `<div class="hero hero-run"></div>`.
pub fn css_sprites(d: &Data, prefix: &str, pixel_art: bool, separate: bool) -> String {
    let p = css_prefix(prefix);
    let (frame_ids, anim_ids) = css_names(d, separate);
    let mut out: Vec<String> = Vec::new();
    let first = d.cells.first();
    // Artboards packed together can be different sizes: one that isn't the first one's size says its own.
    let base_size = |c: &Cell| first.is_none_or(|f| (f.image.width, f.image.height) == (c.image.width, c.image.height));
    let use_class = if !d.animations.is_empty() { anim_ids[0].clone() } else { frame_ids.first().cloned().unwrap_or_else(|| "frame".into()) };
    out.push(format!("/* Made with Frameling. Use: <div class=\"{p} {p}-{use_class}\"></div> */"));
    out.push(format!(".{p} {{"));
    out.push("  display: inline-block;".into());
    out.push(format!("  background: url(\"{}\") no-repeat;", d.image));
    if let (false, Some(f)) = (separate, first) {
        out.push(format!("  width: {}px;", f.image.width));
        out.push(format!("  height: {}px;", f.image.height));
    }
    if pixel_art {
        out.push("  image-rendering: pixelated;".into());
    }
    out.push("}".into());
    out.push(String::new());
    for (i, c) in d.cells.iter().enumerate() {
        let cls = if separate { format!("{p}-{}", frame_ids[i]) } else { format!("{p}-frame-{}", frame_ids[i]) };
        let size = if separate || !base_size(c) { format!(" width: {}px; height: {}px;", c.image.width, c.image.height) } else { String::new() };
        out.push(format!(".{cls} {{ background-position: {};{size} }}", pos(d.layout.positions[i])));
    }
    for (k, anim) in d.animations.iter().enumerate() {
        // A clip that plays forward or backward N times repeats one pass with `animation-iteration-count`. Back and forth lists every
        // frame instead: `animation-direction: alternate` shows each end twice, and so does a reversed run of step-end keyframes.
        let repeat = anim.repeat.filter(|r| *r != 0.0);
        let times = if !anim.r#loop && repeat.is_some() && anim.pass.is_some() && !anim.direction.is_some_and(|x| direction_name(x).starts_with("pingpong")) { repeat.unwrap() } else { 1.0 };
        let frames: &[usize] = if times > 1.0 { anim.pass.as_ref().unwrap() } else { &anim.frames };
        let runs = animation_runs(frames, d.cell_of_frame);
        let total = frames.len() as f64;
        let name = format!("{p}-{}", anim_ids[k]);
        let seconds = round_to(total / anim.fps, 10000.0);
        out.push(String::new());
        out.push(format!(".{name} {{"));
        let shown = &d.cells[runs[0].0];
        if !base_size(shown) {
            out.push(format!("  width: {}px;", shown.image.width));
            out.push(format!("  height: {}px;", shown.image.height));
        }
        out.push(format!("  background-position: {};", pos(d.layout.positions[runs[0].0])));
        out.push(format!("  animation: {name} {}s step-end {};", num(seconds), if anim.r#loop { "infinite".to_string() } else { format!("{} forwards", num(times)) }));
        out.push("}".into());
        out.push(format!("@keyframes {name} {{"));
        let mut t = 0.0;
        for r in &runs {
            out.push(format!("  {} {{ background-position: {}; }}", pct(t / total * 100.0), pos(d.layout.positions[r.0])));
            t += r.1 as f64;
        }
        out.push(format!("  100% {{ background-position: {}; }}", pos(d.layout.positions[runs[runs.len() - 1].0])));
        out.push("}".into());
    }
    out.join("\n") + "\n"
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

/// A small page that shows every animation (or sprite) playing, to check it and copy from.
pub fn css_preview_page(d: &Data, prefix: &str, css: &str, title: &str, pixel_art: bool, separate: bool) -> String {
    let p = css_prefix(prefix);
    let (frame_ids, anim_ids) = css_names(d, separate);
    let zoom = if pixel_art { 4 } else { 1 };
    let items: Vec<String> = if separate { frame_ids.iter().map(|id| format!("{p} {p}-{id}")).collect() } else { anim_ids.iter().map(|id| format!("{p} {p}-{id}")).collect() };
    let labels: Vec<String> = if separate { d.names.to_vec() } else { d.animations.iter().map(|a| a.name.clone()).collect() };
    let figures: Vec<String> = items.iter().enumerate().map(|(i, cls)| format!("<figure><div class=\"{cls}\"></div><figcaption><code>{}</code><br>{}</figcaption></figure>", esc(&format!("<div class=\"{cls}\"></div>")), esc(&labels[i]))).collect();
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n<link rel=\"stylesheet\" href=\"{}\">\n<style>\nbody {{ font: 14px system-ui, sans-serif; margin: 24px; background: #f4f1ea; color: #1d1b26; }}\n.row {{ display: flex; flex-wrap: wrap; gap: 24px; }}\nfigure {{ margin: 0; text-align: center; }}\nfigure > div {{ zoom: {zoom}; }}\ncode {{ background: #fff; padding: 2px 6px; border-radius: 4px; }}\n</style>\n</head>\n<body>\n<h1>{}</h1>\n<div class=\"row\">\n{}\n</div>\n</body>\n</html>\n",
        esc(title),
        esc(css),
        esc(title),
        figures.join("\n")
    )
}

// ---------------------------------------------------------------- Godot

fn gd_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " "))
}

fn gd_float(n: f64) -> String {
    if n.fract() == 0.0 { format!("{n:.1}") } else { num(round_to(n, 10000.0)) }
}

/// Where the Godot files look for the sheet's picture. Godot reads a plain file name as "next to this file", so the set works in whichever
/// folder it is exported to, and goes on working when that folder is moved or copied into a project. A path given by hand is used instead.
pub fn godot_texture_path(custom: &str, picture: &str) -> String {
    let c = custom.trim().replace('\\', "/");
    if c.is_empty() {
        return picture.to_string();
    }
    if c.starts_with("res://") { c } else { format!("res://{}", c.trim_start_matches('/')) }
}

/// The .tres path next to the picture.
pub fn godot_resource_path(texture_path: &str) -> String {
    let stem = match texture_path.rfind('.') {
        Some(i) if !texture_path[i + 1..].contains(['.', '/']) && i + 1 < texture_path.len() => &texture_path[..i],
        _ => texture_path,
    };
    format!("{stem}.tres")
}

/// A Godot 4 SpriteFrames resource: every frame is an AtlasTexture cut from the sheet, every animation lists them. With
/// `native_bounce`, a looping back and forth clip lists one direction and lets Godot bounce it.
pub fn godot_sprite_frames(texture_path: &str, d: &Data, native_bounce: bool) -> String {
    let chosen: Vec<(Vec<usize>, bool, &Animation)> = d
        .animations
        .iter()
        .map(|a| match (&a.bounce, native_bounce && a.r#loop) {
            (Some(b), true) if b.trips == f64::INFINITY => (b.leg.clone(), true, a),
            _ => (a.frames.clone(), false, a),
        })
        .collect();
    let runs: Vec<Vec<(usize, usize)>> = chosen.iter().map(|c| animation_runs(&c.0, d.cell_of_frame)).collect();
    let mut used: Vec<usize> = runs.iter().flatten().map(|r| r.0).collect();
    used.sort_unstable();
    used.dedup();
    let sub_id = |cell: usize| format!("AtlasTexture_{cell}");
    let mut out: Vec<String> = Vec::new();
    out.push(format!("[gd_resource type=\"SpriteFrames\" load_steps={} format=3]", used.len() + 2));
    out.push(String::new());
    out.push(format!("[ext_resource type=\"Texture2D\" path={} id=\"1_sheet\"]", gd_string(texture_path)));
    out.push(String::new());
    for cell in &used {
        let c = &d.cells[*cell];
        let at = d.layout.positions[*cell];
        out.push(format!("[sub_resource type=\"AtlasTexture\" id=\"{}\"]", sub_id(*cell)));
        out.push("atlas = ExtResource(\"1_sheet\")".into());
        out.push(format!("region = Rect2({}, {}, {}, {})", at.x, at.y, c.image.width, c.image.height));
        // A trimmed frame is told how much was cut off, so it still sits where it was drawn.
        if c.image.width != c.source.0 || c.image.height != c.source.1 {
            out.push(format!("margin = Rect2({}, {}, {}, {})", c.trim.x, c.trim.y, c.source.0 - c.image.width, c.source.1 - c.image.height));
        }
        out.push("filter_clip = true".into());
        out.push(String::new());
    }
    out.push("[resource]".into());
    let anims: Vec<String> = chosen
        .iter()
        .enumerate()
        .map(|(ai, (_, bounces, a))| {
            let frames: Vec<String> = runs[ai].iter().map(|r| format!("{{\n\"duration\": {},\n\"texture\": SubResource(\"{}\")\n}}", gd_float(r.1 as f64), sub_id(r.0))).collect();
            let looping = if *bounces { "2".to_string() } else { a.r#loop.to_string() };
            format!("{{\n\"frames\": [{}],\n\"loop\": {},\n\"name\": &{},\n\"speed\": {}\n}}", frames.join(", "), looping, gd_string(&a.name), gd_float(a.fps))
        })
        .collect();
    out.push(format!("animations = [{}]", anims.join(", ")));
    out.push(String::new());
    out.join("\n")
}

/// One AtlasTexture resource for a single sprite cut from the sheet (icons, tiles).
pub fn godot_atlas_texture(texture_path: &str, c: &Cell, at: At) -> String {
    let mut out = vec![
        "[gd_resource type=\"AtlasTexture\" load_steps=2 format=3]".to_string(),
        String::new(),
        format!("[ext_resource type=\"Texture2D\" path={} id=\"1_sheet\"]", gd_string(texture_path)),
        String::new(),
        "[resource]".into(),
        "atlas = ExtResource(\"1_sheet\")".into(),
        format!("region = Rect2({}, {}, {}, {})", at.x, at.y, c.image.width, c.image.height),
    ];
    if c.image.width != c.source.0 || c.image.height != c.source.1 {
        out.push(format!("margin = Rect2({}, {}, {}, {})", c.trim.x, c.trim.y, c.source.0 - c.image.width, c.source.1 - c.image.height));
    }
    out.push("filter_clip = true".into());
    out.push(String::new());
    out.join("\n")
}

/// A small scene with an AnimatedSprite2D that is ready to drop into a Godot project.
pub fn godot_scene(resource_path: &str, node_name: &str, animation: &str, pixel_art: bool) -> String {
    let kept: String = node_name.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '-')).collect();
    let name = if kept.trim().is_empty() { "Sprite".to_string() } else { kept.trim().to_string() };
    let mut out = vec![
        "[gd_scene load_steps=2 format=3]".to_string(),
        String::new(),
        format!("[ext_resource type=\"SpriteFrames\" path={} id=\"1_frames\"]", gd_string(resource_path)),
        String::new(),
        format!("[node name={} type=\"AnimatedSprite2D\"]", gd_string(&name)),
        "sprite_frames = ExtResource(\"1_frames\")".into(),
        format!("animation = &{}", gd_string(animation)),
        format!("autoplay = {}", gd_string(animation)),
    ];
    // Nearest-neighbour, so pixel art stays crisp without touching the project settings.
    if pixel_art {
        out.push("texture_filter = 1".into());
    }
    out.push(String::new());
    out.join("\n")
}

/// The scene's node name from the drawing's: words run together with capitals ("Hero run" becomes "HeroRun").
pub fn godot_node_name(doc_name: &str) -> String {
    let plain: String = doc_name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
    let joined: String = plain
        .split_whitespace()
        .map(|w| {
            let mut ch = w.chars();
            ch.next().map(|f| f.to_uppercase().collect::<String>() + ch.as_str()).unwrap_or_default()
        })
        .collect();
    if joined.is_empty() { "Sprite".into() } else { joined }
}
