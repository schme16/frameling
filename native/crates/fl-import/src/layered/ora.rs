//! OpenRaster files (`src/import/layered/ora.ts`): the zip Krita, GIMP and MyPaint write, with a stack.xml that lists the layers (top first)
//! and one PNG each. Keeps names, order, opacity, visibility, positions, groups and blend modes. Krita's own .kra is not read: it says how to
//! get an .ora out of Krita instead.

use super::model::*;
use crate::common::{Problem, Res};
use crate::picture::decode_picture;
use crate::svg::values::parse_float;
use crate::svg::xml::{XmlEl, element_kids, local_name, parse_xml};
use std::io::Read;

const MAX_ENTRY_BYTES: u64 = 400 * 1024 * 1024;

fn op_blend(op: &str) -> Option<&'static str> {
    Some(match op {
        "svg:src-over" => "normal",
        "svg:multiply" => "multiply",
        "svg:screen" => "screen",
        "svg:overlay" => "overlay",
        "svg:darken" => "darken",
        "svg:lighten" => "lighten",
        "svg:color-dodge" => "color-dodge",
        "svg:color-burn" => "color-burn",
        "svg:hard-light" => "hard-light",
        "svg:soft-light" => "soft-light",
        "svg:difference" => "difference",
        "svg:exclusion" => "exclusion",
        "svg:hue" => "hue",
        "svg:saturation" => "saturation",
        "svg:color" => "color",
        "svg:luminosity" => "luminosity",
        "svg:plus" => "linear-dodge",
        _ => return None,
    })
}

pub fn is_zip(b: &[u8]) -> bool {
    b.len() > 30 && b[0] == 0x50 && b[1] == 0x4b && (b[2] == 3 || b[2] == 5) && (b[3] == 4 || b[3] == 6)
}

fn num(v: Option<&str>, fallback: f64) -> f64 {
    let n = parse_float(v.unwrap_or(""));
    if n.is_finite() { n } else { fallback }
}

/// A file's bytes by its name in the zip, when it is small enough.
fn entry(z: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let mut f = z.by_name(name).ok()?;
    if f.size() > MAX_ENTRY_BYTES {
        return None;
    }
    let mut out = Vec::new();
    f.read_to_end(&mut out).ok()?;
    Some(out)
}

/// Reads an .ora. Gives a Problem in plain words when it can't.
pub fn read_ora(bytes: &[u8]) -> Res<LayeredFile> {
    if !is_zip(bytes) {
        return Err(Problem::new("That file isn't an OpenRaster (.ora) file: an .ora is a zip, and this isn't one."));
    }
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| Problem::new("Frameling couldn't open that file as an OpenRaster zip. It may be damaged or locked with a password."))?;
    let names: Vec<String> = z.file_names().filter_map(|n| n.ok().map(|c| c.into_owned())).collect();
    let Some(stack) = entry(&mut z, "stack.xml").filter(|_| names.iter().any(|n| n == "stack.xml")) else {
        if names.iter().any(|n| n == "maindoc.xml") {
            return Err(Problem::new("That is a Krita file (.kra), which Frameling can't read yet. In Krita choose File > Export, save it as OpenRaster (.ora) or Photoshop (.psd), and bring that in: the layers come across."));
        }
        return Err(Problem::new("That zip has no stack.xml, so it isn't an OpenRaster file."));
    };
    let root = parse_xml(&String::from_utf8_lossy(&stack).trim_start_matches('\u{feff}').to_string()).map_err(|e| {
        let mut c = e.0.chars();
        let first: String = c.next().map(|f| f.to_lowercase().collect()).unwrap_or_default();
        Problem::new(format!("The layer list in that file can't be read: {first}{}", c.as_str()))
    })?;
    if local_name(&root) != "image" {
        return Err(Problem::new("The layer list in that file isn't an OpenRaster one."));
    }
    let width = fl_geom::js::round(num(root.attr("w"), 0.0));
    let height = fl_geom::js::round(num(root.attr("h"), 0.0));
    if width < 1.0 || height < 1.0 {
        return Err(Problem::new("That file does not say how big the picture is: it is damaged."));
    }
    if width > MAX_CANVAS_SIDE as f64 || height > MAX_CANVAS_SIDE as f64 || width * height > MAX_CANVAS_PIXELS as f64 {
        return Err(Problem::new(format!("That picture is {} x {}, which is bigger than Frameling can hold. Make it smaller first.", fl_geom::js::num_to_string(width), fl_geom::js::num_to_string(height))));
    }
    let mut left = Leftovers::default();
    let Some(stack_el) = element_kids(&root).find(|k| local_name(k) == "stack") else { return Err(Problem::new("That file has no layers in its list.")) };

    fn walk(el: &XmlEl, z: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>, left: &mut Leftovers) -> Vec<Node> {
        // The file lists the top layer first; the nodes go bottom first.
        let mut out = Vec::new();
        let kids: Vec<&XmlEl> = element_kids(el).collect();
        for k in kids.into_iter().rev() {
            let ln = local_name(k);
            let name = k.attr("name").map(String::from).unwrap_or_else(|| if ln == "stack" { "Group".into() } else { "Layer".into() });
            let hidden = k.attr("visibility") == Some("hidden");
            let opacity = fl_geom::js::clamp(num(k.attr("opacity"), 1.0), 0.0, 1.0);
            let blend = match k.attr("composite-op").filter(|o| !o.is_empty()) {
                None => "normal".to_string(),
                Some(op) => match op_blend(op) {
                    Some(b) => b.to_string(),
                    None => {
                        let op = op.to_string();
                        left.add(&format!("blend:{op}"), move |n, names| {
                            let short = op.find(':').filter(|&c| op[..c].chars().all(|ch| ch.is_ascii_lowercase()) && c > 0).map(|c| &op[c + 1..]).unwrap_or(&op).to_string();
                            format!("{} ({}) used the blend mode \"{short}\", which Frameling doesn't have: they came in as normal.", plural(n, "layer"), names_of(names, n))
                        }, &name);
                        "normal".into()
                    }
                },
            };
            if ln == "stack" {
                let children = walk(k, z, left);
                out.push(Node::Group(Group { name, hidden, opacity, blend, children }));
            } else if ln == "layer" {
                let src = k.attr("src").filter(|s| !s.is_empty());
                let data = src.and_then(|s| {
                    let key = s.strip_prefix("./").or(s.strip_prefix('/')).unwrap_or(s);
                    let lower = key.to_lowercase();
                    // Only the layer pictures (and the two small files) were unpacked.
                    if lower.ends_with(".png") || key == "stack.xml" || key == "mimetype" { entry(z, key) } else { None }
                });
                let Some(data) = data else {
                    left.add("missing", |n, names| format!("{} ({}) whose picture isn't in the file.", plural(n, "layer"), names_of(names, n)), &name);
                    continue;
                };
                match decode_picture(&data) {
                    Ok(pic) => {
                        let px = pic.frames.into_iter().next().map(|f| f.pixels).unwrap_or_default();
                        out.push(Node::Layer(Raster {
                            name, hidden, locked: k.attr("edit-locked") == Some("true"), opacity, blend, clip: false,
                            x: fl_geom::js::round(num(k.attr("x"), 0.0)) as i64, y: fl_geom::js::round(num(k.attr("y"), 0.0)) as i64, width: pic.width, height: pic.height, pixels: px,
                        }));
                    }
                    Err(_) => left.add("unreadable", |n, names| format!("{} ({}) whose picture can't be read.", plural(n, "layer"), names_of(names, n)), &name),
                }
            }
        }
        out
    }
    let nodes = walk(stack_el, &mut z, &mut left);
    if nodes.is_empty() {
        return Err(Problem::new("That file has no layers that Frameling can read."));
    }
    Ok(LayeredFile { format: "ora", width: width as usize, height: height as usize, nodes, left: left.sentences(), info: Vec::new() })
}
