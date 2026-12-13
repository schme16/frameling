//! Right-click a tile to flip it: the picture, its collision shapes and its terrain edges all flip together, and Duplicate flipped
//! leaves the original as it was.

use fl_doc::doc::BlobCopy;
use fl_doc::tiles::model::{add_tile, duplicate_flipped, find_tile, flip_pixels, flip_tile, tile_size};
use fl_doc::tiles::shapes::{flip_shapes, Shape};
use fl_doc::tiles::terrain::flipped_bit;
use fl_format::load::Blobs;
use serde_json::{json, Value};

fn px(v: &[u8]) -> Vec<u8> {
    v.iter().flat_map(|&n| [n, 0, 0, 255]).collect()
}

fn bytes_of(doc: &Value, blobs: &Blobs, made: &[BlobCopy], key: u32) -> Vec<u8> {
    let t = find_tile(doc, key).unwrap();
    let id = t["frames"][0]["drawingId"].as_str().unwrap();
    let k = doc["drawings"][id]["pixels"]["$blob"].as_str().unwrap();
    made.iter().rev().find(|m| m.to == k).and_then(|m| m.made.as_ref().map(|b| (**b).clone())).or_else(|| blobs.get(k).cloned()).unwrap()
}

#[test]
fn pixels_flip_across_and_up_and_down() {
    // 2 x 2: 1 2 / 3 4
    let p = px(&[1, 2, 3, 4]);
    assert_eq!(flip_pixels(&p, 2, 2, true), px(&[2, 1, 4, 3]));
    assert_eq!(flip_pixels(&p, 2, 2, false), px(&[3, 4, 1, 2]));
}

#[test]
fn shapes_and_terrain_edges_follow_the_flip() {
    let b = flip_shapes(&[Shape::Box { x: 0.0, y: 2.0, w: 4.0, h: 6.0 }], 16.0, 16.0, true);
    assert_eq!(b, vec![Shape::Box { x: 12.0, y: 2.0, w: 4.0, h: 6.0 }]);
    let b = flip_shapes(&[Shape::Box { x: 0.0, y: 2.0, w: 4.0, h: 6.0 }], 16.0, 16.0, false);
    assert_eq!(b, vec![Shape::Box { x: 0.0, y: 8.0, w: 4.0, h: 6.0 }]);
    let p = flip_shapes(&[Shape::Polygon(vec![(0.0, 0.0), (16.0, 0.0), (0.0, 16.0)])], 16.0, 16.0, true);
    assert_eq!(p, vec![Shape::Polygon(vec![(16.0, 16.0), (0.0, 0.0), (16.0, 0.0)])], "mirrored and still going round the same way");
    assert_eq!(flipped_bit("top-left", true), "top-right");
    assert_eq!(flipped_bit("top-left", false), "bottom-left");
    assert_eq!(flipped_bit("right", false), "right");
}

fn doc() -> Value {
    json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 32, "height": 32, "fps": 12, "length": 1, "layers": [], "drawings": {}, "clips": [], "markers": [],
        "tileset": {"tileWidth": 2, "tileHeight": 2, "tiles": []}})
}

#[test]
fn flipping_a_tile_flips_its_picture_shapes_and_edges() {
    let mut d = doc();
    let mut made = Vec::new();
    let key = add_tile(&mut d, &mut made, Some("Ramp"), Some(px(&[1, 2, 3, 4])), None);
    let mut blobs = Blobs::new();
    for m in made.drain(..) {
        m.apply(&mut blobs);
    }
    let i = 0;
    d["tileset"]["tiles"][i]["collision"] = json!({"shapes": [{"kind": "box", "x": 0, "y": 0, "w": 1, "h": 2}]});
    d["tileset"]["tiles"][i]["terrain"] = json!({"id": 1, "bits": {"left": 1, "top-left": 1}});
    assert_eq!(tile_size(&d), (2.0, 2.0));
    assert!(flip_tile(&mut d, &blobs, &mut made, key, true));
    assert_eq!(bytes_of(&d, &blobs, &made, key), px(&[2, 1, 4, 3]));
    assert_eq!(d["tileset"]["tiles"][i]["collision"]["shapes"][0]["x"].as_f64(), Some(1.0));
    let bits = d["tileset"]["tiles"][i]["terrain"]["bits"].as_object().unwrap();
    assert!(bits.contains_key("right") && bits.contains_key("top-right") && !bits.contains_key("left"));
    assert!(!flip_tile(&mut d, &blobs, &mut made, 999, true), "no such tile");
}

#[test]
fn duplicate_flipped_leaves_the_original_alone() {
    let mut d = doc();
    let mut made = Vec::new();
    let key = add_tile(&mut d, &mut made, Some("Ramp"), Some(px(&[1, 2, 3, 4])), None);
    let mut blobs = Blobs::new();
    for m in made.drain(..) {
        m.apply(&mut blobs);
    }
    let copy = duplicate_flipped(&mut d, &blobs, &mut made, key, false).unwrap();
    assert_ne!(copy, key);
    assert_eq!(bytes_of(&d, &blobs, &made, key), px(&[1, 2, 3, 4]), "the original is untouched");
    assert_eq!(bytes_of(&d, &blobs, &made, copy), px(&[3, 4, 1, 2]), "the copy is flipped up and down");
    assert_eq!(d["tileset"]["tiles"][1]["key"].as_u64(), Some(copy as u64), "the copy sits just after it");
}
