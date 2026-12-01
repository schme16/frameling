//! Reference layers for what a video brings in as pictures to trace over (`src/reference/model.ts` and `ops.ts`: `framesPicture`,
//! `addReferenceLayer`): the pictures go in the drawing's list, and one layer at the back shows each from its own frame.

use crate::common::round;
use fl_doc::doc::{new_vector_layer, uid};
use fl_doc::draft::Draft;
use fl_format::blobs::Blobs;
use fl_format::load::js::n;
use serde_json::{Value, json};

pub const REFERENCE_FADE: f64 = 0.6;
pub const MIN_SCALE: f64 = 0.01;
pub const MAX_SCALE: f64 = 100.0;

/// A layer's name from the file it came from: "model-sheet.png" becomes "model-sheet".
pub fn name_from_file(name: &str) -> String {
    let at = name.rfind(['/', '\\']).map(|i| i + 1).unwrap_or(0);
    let b = &name[at..];
    let b = match b.rfind('.') {
        Some(i) if (1..=5).contains(&(b.len() - i - 1)) && b[i + 1..].chars().all(|c| c.is_ascii_alphanumeric()) => &b[..i],
        _ => b,
    };
    let b = b.trim();
    if b.is_empty() { "Reference".into() } else { b.into() }
}

/// A picture to show: its id, name, size and the JPEG bytes as they will be kept.
pub struct NewPicture {
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub jpeg: Vec<u8>,
}

/// Where the pictures go: the layer to add, the picture entries, and their bytes.
pub struct ReferenceLayer {
    pub id: String,
    pub layer: Value,
    pub pictures: Vec<Value>,
    pub blobs: Blobs,
}

/// Pictures as the frames of a clip: each shows from its own start frame until the next one starts, and the last one holds for
/// `last_length` frames. Placed fitted in the stage.
pub fn frames_picture(pics: &[(String, usize, usize)], starts: &[usize], last_length: usize, stage: (f64, f64)) -> Value {
    let count = pics.len().min(starts.len());
    let shots: Vec<Value> = (0..count).map(|i| if i == count - 1 { json!({"picture": pics[i].0, "start": starts[i], "length": last_length.max(1)}) } else { json!({"picture": pics[i].0, "start": starts[i]}) }).collect();
    let (pw, ph) = (pics[0].1 as f64, pics[0].2 as f64);
    let k = (stage.0 / pw.max(1.0)).min(stage.1 / ph.max(1.0));
    json!({"x": n(stage.0 / 2.0), "y": n(stage.1 / 2.0), "scale": n(k.clamp(MIN_SCALE, MAX_SCALE)), "shots": shots})
}

/// A new reference layer at the back of the stack, showing the pictures from the given frames.
pub fn make_reference_layer(name: &str, pics: Vec<NewPicture>, starts: &[usize], last_length: usize, stage: (f64, f64)) -> ReferenceLayer {
    let mut blobs = Blobs::new();
    let mut entries = Vec::new();
    let mut ids = Vec::new();
    for p in pics {
        let id = uid("p");
        let key = format!("pictures/{id}.jpg");
        blobs.insert(key.clone(), p.jpeg);
        entries.push(json!({"id": id, "name": p.name, "data": {"$blob": key}, "mime": "image/jpeg", "width": p.width, "height": p.height}));
        ids.push((id, p.width, p.height));
    }
    let mut layer = new_vector_layer(name);
    layer["reference"] = json!(true);
    layer["opacity"] = n(REFERENCE_FADE);
    layer["picture"] = frames_picture(&ids, starts, last_length, stage);
    ReferenceLayer { id: layer["id"].as_str().unwrap_or("").to_string(), layer, pictures: entries, blobs }
}

/// Adds the layer and its pictures to a draft of the open drawing (the layer goes first, so it is behind the drawing), and grows the
/// animation to `extend_to` frames when that is more than it has.
pub fn add_reference_layer(d: &mut Draft, r: &ReferenceLayer, extend_to: Option<usize>) {
    use fl_doc::path;
    if d.get(&path!["pictures"]).is_none_or(Value::is_null) {
        d.set(&path![], "pictures", json!([]));
    }
    if let Some(Value::Array(a)) = d.at(&path!["pictures"]) {
        a.extend(r.pictures.iter().cloned());
    }
    if let Some(Value::Array(a)) = d.at(&path!["layers"]) {
        a.insert(0, r.layer.clone());
    }
    if let Some(e) = extend_to {
        let len = d.get(&path!["length"]).and_then(Value::as_f64).unwrap_or(0.0);
        if e as f64 > len {
            d.set(&path![], "length", n(round(e.min(100_000) as f64)));
        }
    }
}

/// A picture of RGBA pixels as the JPEG bytes a reference keeps (quality 88, as today's).
pub fn jpeg_of(rgba: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 88).encode(&rgb, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).map_err(|_| "Frameling couldn't keep one of the pictures.".to_string())?;
    Ok(out)
}
