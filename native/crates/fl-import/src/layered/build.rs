//! A layered file's layers as Frameling pixel layers and folders: names, order, opacity, blend, visibility and clipping kept, each
//! picture held for the length of the drawing (`src/import/layered/build.ts`).

use super::model::*;
use crate::common::{Placed, pixel_drawing, trim_pixels};
use crate::pieces::{Pieces, STILL_LENGTH};
use fl_doc::doc::{new_pixel_layer, uid};
use fl_format::load::js::n;
use serde_json::{Map, Value, json};

/// What a file holds, counted: pictures and groups.
pub fn count_nodes(nodes: &[Node]) -> (usize, usize) {
    let (mut layers, mut groups) = (0, 0);
    for nd in nodes {
        match nd {
            Node::Group(g) => {
                groups += 1;
                let (l, gr) = count_nodes(&g.children);
                layers += l;
                groups += gr;
            }
            Node::Layer(_) => layers += 1,
        }
    }
    (layers, groups)
}

/// How many layers came in as words you can edit (none are, yet).
pub fn count_text(_nodes: &[Node]) -> usize {
    0
}

pub fn layered_pieces(file: &LayeredFile, length: f64) -> Pieces {
    let mut out = Pieces { width: file.width as f64, height: file.height as f64, ..Default::default() };
    fn visit(nodes: &[Node], folder: Option<&str>, out: &mut Pieces, length: f64) {
        for nd in nodes {
            match nd {
                Node::Group(g) => {
                    let id = uid("f");
                    let mut f = Map::new();
                    f.insert("id".into(), json!(id));
                    f.insert("name".into(), json!(g.name));
                    f.insert("visible".into(), json!(!g.hidden));
                    f.insert("opacity".into(), n(g.opacity));
                    if g.blend != "normal" {
                        f.insert("blend".into(), json!(g.blend));
                    }
                    if let Some(p) = folder {
                        f.insert("parent".into(), json!(p));
                    }
                    out.folders.insert(id.clone(), Value::Object(f));
                    visit(&g.children, Some(&id), out, length);
                }
                Node::Layer(l) => {
                    let mut layer = new_pixel_layer(&l.name, 1.0);
                    layer["visible"] = json!(!l.hidden);
                    layer["opacity"] = n(l.opacity);
                    if l.blend != "normal" {
                        layer["blend"] = json!(l.blend);
                    }
                    if l.clip {
                        layer["clipToBelow"] = json!(true);
                    }
                    if l.locked {
                        layer["locked"] = json!(true);
                    }
                    if let Some(f) = folder {
                        layer["folder"] = json!(f);
                    }
                    let t: Option<Placed> = (l.width > 0 && l.height > 0).then(|| trim_pixels(l.pixels.clone(), l.width, l.height, l.x, l.y));
                    if let Some(t) = t.filter(|t| t.width > 0 && t.height > 0) {
                        let id = uid("p");
                        let d = pixel_drawing(&mut out.blobs, &id, t);
                        out.drawings.insert(id.clone(), d);
                        layer["cels"].as_array_mut().unwrap().push(json!({"id": uid("c"), "start": 0, "length": n(length), "drawingId": id}));
                    }
                    out.layers.push(layer);
                }
            }
        }
    }
    visit(&file.nodes, None, &mut out, length);
    out
}

pub fn default_length() -> f64 {
    STILL_LENGTH
}
