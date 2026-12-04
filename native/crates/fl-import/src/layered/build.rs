//! A layered file's layers as Frameling pixel layers and folders: names, order, opacity, blend, visibility and clipping kept, each
//! picture held for the length of the drawing (`src/import/layered/build.ts`).

use super::model::*;
use crate::common::{Placed, pixel_drawing, trim_pixels};
use crate::pieces::{Pieces, STILL_LENGTH};
use fl_doc::doc::{new_pixel_layer, new_vector_layer, uid};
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
            Node::Layer(_) | Node::Text(_) => layers += 1,
        }
    }
    (layers, groups)
}

/// How many layers came in as words you can edit.
pub fn count_text(nodes: &[Node]) -> usize {
    nodes.iter().map(|x| match x {
        Node::Group(g) => count_text(&g.children),
        Node::Text(_) => 1,
        Node::Layer(_) => 0,
    }).sum()
}

/// A text layer's words as a text shape (`textShapeOf`, over `newTextShape`).
fn text_shape_of(t: &TextNode) -> Value {
    let nn = fl_format::load::js::n;
    let mut s = Map::new();
    s.insert("id".into(), json!(uid("t")));
    s.insert("type".into(), json!("text"));
    s.insert("text".into(), json!(t.text));
    s.insert("font".into(), json!(t.font));
    s.insert("size".into(), nn(t.size));
    s.insert("weight".into(), nn(t.weight));
    s.insert("color".into(), json!(t.color));
    s.insert("align".into(), json!(t.align));
    s.insert("lineHeight".into(), nn(t.line_height));
    s.insert("letterSpacing".into(), nn(t.letter_spacing));
    s.insert("opacity".into(), json!(1));
    s.insert("transform".into(), json!({"x": nn(t.x), "y": nn(t.y), "scaleX": nn(t.scale_x), "scaleY": 1, "rotation": nn(t.rotation), "skew": 0}));
    if t.italic {
        s.insert("italic".into(), json!(true));
    }
    Value::Object(s)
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
                Node::Text(t) => {
                    let mut layer = new_vector_layer(&t.name);
                    layer["visible"] = json!(!t.hidden);
                    layer["opacity"] = n(t.opacity);
                    if t.blend != "normal" {
                        layer["blend"] = json!(t.blend);
                    }
                    if t.clip {
                        layer["clipToBelow"] = json!(true);
                    }
                    if t.locked {
                        layer["locked"] = json!(true);
                    }
                    if let Some(f) = folder {
                        layer["folder"] = json!(f);
                    }
                    let id = uid("v");
                    out.drawings.insert(id.clone(), json!({"id": id, "kind": "vector", "shapes": [text_shape_of(t)]}));
                    layer["cels"].as_array_mut().unwrap().push(json!({"id": uid("c"), "start": 0, "length": n(length), "drawingId": id}));
                    out.layers.push(layer);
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
