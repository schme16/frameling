//! Pixel art import held to today's (`native/goldens/import/sprite`): cutting a picture, a new drawing in each of the four ways, the same
//! added to an open drawing, and a folder of pictures as frames.

mod common;

use common::*;
use fl_format::blobs::Blobs;
use fl_format::load::fnv1a;
use fl_import::common::NewDoc;
use fl_import::picture::{Picture, PictureFrame, PictureKind};
use fl_import::sequence::*;
use fl_import::sprite::*;
use serde_json::{Value, json};

fn blocks(w: usize, h: usize, bw: usize, bh: usize, gap: usize) -> Vec<u8> {
    let mut px = vec![0u8; w * h * 4];
    let cols = (w + gap) / (bw + gap);
    let rows = (h + gap) / (bh + gap);
    for r in 0..rows {
        for c in 0..cols {
            for y in 0..bh {
                for x in 0..bw {
                    if y == bh - 1 && x == 0 {
                        continue;
                    }
                    let o = ((r * (bh + gap) + y) * w + c * (bw + gap) + x) * 4;
                    px[o..o + 4].copy_from_slice(&[((c * 60 + 30) & 255) as u8, ((r * 90 + 40) & 255) as u8, ((x * 20 + y * 10) & 255) as u8, 255]);
                }
            }
        }
    }
    px
}

fn still(w: usize, h: usize, px: Vec<u8>) -> Picture {
    Picture { width: w, height: h, frames: vec![PictureFrame { pixels: px, delay: None }], kind: PictureKind::Png, notes: vec![], loops: None }
}

fn strip(sp: &Sprite) -> Value {
    json!({
        "width": sp.width, "height": sp.height,
        "frames": sp.frames.iter().map(|f| json!({"w": f.image.width, "h": f.image.height, "fnv": fnv1a(&f.image.pixels), "delay": f.delay, "name": f.name, "row": f.row})).collect::<Vec<_>>(),
        "tags": sp.tags.iter().map(|t| { let mut o = json!({"name": t.name, "from": t.from, "to": t.to, "loop": t.lp}); if let Some(d) = &t.direction { o["direction"] = json!(d); } if let Some(r) = t.repeat { o["repeat"] = json!(r); } o }).collect::<Vec<_>>(), "groups": sp.groups.iter().map(|g| json!({"name": g.0, "frames": g.1})).collect::<Vec<_>>(), "notes": sp.notes,
    })
}

fn cases() -> serde_json::Map<String, Value> {
    serde_json::from_str::<Value>(&std::fs::read_to_string(goldens("sprite").join("cases.json")).unwrap()).unwrap().as_object().unwrap().clone()
}

#[test]
fn every_picture_cuts_and_builds_the_way_today_does() {
    let want = cases();
    let animated = Picture {
        width: 8,
        height: 8,
        kind: PictureKind::Gif,
        notes: vec!["a note".into()],
        loops: None,
        frames: (0..3usize)
            .map(|k| PictureFrame { pixels: blocks(8, 8, 4, 4, 0).iter().enumerate().map(|(i, v)| if i % 5 == k { 255 - v } else { *v }).collect(), delay: Some([100.0, 100.0, 200.0][k]) })
            .collect(),
    };
    let many: Vec<u8> = (0..40usize).flat_map(|y| (0..40usize).flat_map(move |x| [(x * 6 + y % 3) as u8, (y * 6 + x % 5) as u8, ((x * y) & 255) as u8, 255])).collect();
    let pictures = [("many", still(40, 40, many)), ("sheet", still(24, 16, blocks(24, 16, 8, 8, 0))), ("gutters", still(26, 10, blocks(26, 10, 6, 6, 2))), ("animated", animated), ("odd", still(10, 6, blocks(10, 6, 3, 3, 1)))];
    let grid = |by, cw: f64, ch: f64, cols: f64, rows: f64, m: f64, sp: f64| GridSpec { by, cell_w: cw, cell_h: ch, cols, rows, margin: m, spacing: sp };
    let cuts: Vec<(&str, CutOptions)> = vec![
        ("whole", default_cut()),
        ("grid", CutOptions { cutting: Cutting::Grid(grid(GridBy::Size, 8.0, 8.0, 1.0, 1.0, 0.0, 0.0)), ..default_cut() }),
        ("gridcount", CutOptions { cutting: Cutting::Grid(grid(GridBy::Count, 24.0_f64.min(32.0), 16.0_f64.min(32.0), 2.0, 2.0, 1.0, 1.0)), order: CellOrder::Columns, align: Align::Centre, skip_blank: true }),
        ("auto", CutOptions { cutting: Cutting::Auto(AutoSpec { gutter: 2.0, tight: true, ..default_auto() }), ..default_cut() }),
    ];
    let mut checked = 0;
    for (pn, pic) in &pictures {
        for (cn, cut) in &cuts {
            if *pn == "many" && *cn != "whole" {
                continue;
            }
            let w = &want[&format!("{pn}/{cn}")];
            let sp = cut_picture(pic, cut);
            if let Some(d) = first_diff(&strip(&sp), &w["sprite"], "sprite") {
                panic!("{pn}/{cn}: {d}");
            }
            if sp.frames.is_empty() {
                continue;
            }
            for way in ["picture", "animation", "boards", "sheet"] {
                for rows in [false, true] {
                    for palette in [false, true] {
                        let mut o = BuildOptions::new(way, &format!("{pn} {cn}"));
                        o.rows_as_sprites = rows;
                        o.palette = palette;
                        if way == "animation" && *pn == "sheet" {
                            o.fps = Some(24.0);
                        }
                        let k = format!("{way}|{rows}|{palette}");
                        counter();
                        let (doc, blobs, notes) = sprite_doc(&sp, &o).unwrap();
                        let e = &w["docs"][&k];
                        if let Some(d) = first_diff(&plain(&doc, &blobs), &e["doc"], "doc") {
                            panic!("{pn}/{cn} {k}: {d}");
                        }
                        assert_eq!(json!(notes), e["notes"], "{pn}/{cn} {k}: notes");
                        // Added to a smaller open drawing.
                        counter();
                        let mut host = fl_import::new_doc(&NewDoc { name: "Host".into(), width: 20.0, height: 12.0, fps: 12.0, length: 4.0, background: Some("#ffffff".into()), pixel_size: Some(1.0) });
                        let mut hb = Blobs::new();
                        let notes = sprite_into(&mut host, &mut hb, &sp, &o, 2);
                        let e = &w["docs"][&format!("{k}|into")];
                        assert_eq!(json!(notes), e["notes"], "{pn}/{cn} {k} into: notes");
                        if let Some(d) = first_diff(&plain(&host, &hb), &e["after"], "after") {
                            panic!("{pn}/{cn} {k} into: {d}");
                        }
                        checked += 1;
                    }
                }
            }
        }
    }
    fl_doc::doc::set_uid_source(None);
    assert!(checked > 100, "{checked} builds");
}

#[test]
fn a_run_of_pictures_becomes_equal_frames() {
    let w = &cases()["sequence"];
    let decoded: Vec<DecodedPicture> = (0..3usize).map(|i| DecodedPicture { path: format!("dir/walk-{}.png", i + 1), width: 6 + (i % 2) * 2, height: 5, pixels: blocks(6 + (i % 2) * 2, 5, 3, 2, 0) }).collect();
    let seq = sequence_sprite(&decoded, SequenceTiming { fps: 12.0, hold: 2.0, reverse: true }).unwrap();
    if let Some(d) = first_diff(&strip(&seq), &w["sprite"], "sprite") {
        panic!("{d}");
    }
    counter();
    let mut o = BuildOptions::new("animation", "walk");
    o.fps = Some(12.0);
    let (doc, blobs, notes) = sprite_doc(&seq, &o).unwrap();
    if let Some(d) = first_diff(&plain(&doc, &blobs), &w["doc"], "doc") {
        panic!("{d}");
    }
    assert_eq!(json!(notes), w["notes"]);
    fl_doc::doc::set_uid_source(None);
}

#[test]
fn the_plan_for_a_folder_of_pictures_reads_the_same() {
    let w = &cases()["plan"];
    let names: Vec<String> = ["b/frame10.png", "b/frame2.PNG", "b/frame1.png", "b/notes.txt", "b/._frame1.png", "b/Thumbs.db", "b/frame4.png", "c/run-0001.jpg", "c/run-0002.jpg", "c/run-0004.jpg", "a.gif", "x_7.webp", "readme", "__MACOSX/z.png"].iter().map(|s| s.to_string()).collect();
    let plan = plan_sequence(&names);
    let plan_json = json!({
        "pictures": plan.pictures, "others": plan.others, "overLimit": plan.over_limit,
        "runs": plan.runs.iter().map(|r| json!({"label": r.label, "key": r.key, "paths": r.paths})).collect::<Vec<_>>(),
        "gaps": plan.gaps.iter().map(|g| json!({"from": g.from, "to": g.to})).collect::<Vec<_>>(),
    });
    if let Some(d) = first_diff(&plan_json, &w["plan"], "plan") {
        panic!("{d}");
    }
    let facts = FoundFacts { picked: plan.pictures.clone(), unreadable: vec![("b/frame4.png".into(), "damaged or not a picture".into())], sizes: vec![(10, 10), (10, 10), (12, 8)] };
    let f = found_summary(&plan, &facts);
    assert_eq!(json!({"found": f.found, "left": f.left, "notes": f.notes}), w["found"]);
    let one = found_summary(&plan_sequence(&["x.png".to_string()]), &FoundFacts { picked: vec!["x.png".into()], unreadable: vec![], sizes: vec![(4, 4)] });
    assert_eq!(json!({"found": one.found, "left": one.left, "notes": one.notes}), w["foundOne"]);
    let r = sequence_report("walk", true, 5, (10, 12), &plan, &facts.unreadable, &["n1".to_string()]);
    assert_eq!(json!({"headline": r.headline, "left": r.left, "info": r.info}), w["report"]);
    for row in w["cmp"].as_array().unwrap() {
        let (x, y) = (row[0].as_str().unwrap(), row[1].as_str().unwrap());
        assert_eq!(natural_compare(x, y) as i32 as i64, row[2].as_i64().unwrap(), "{x} vs {y}");
    }
    let runs: Vec<String> = names.iter().map(|n| run_of(n)).collect();
    assert_eq!(json!(runs), w["runs"]);
    let g = gaps_in(&["a1.png", "a2.png", "a5.png", "a9.png"].map(String::from));
    assert_eq!(json!(g.iter().map(|g| json!({"from": g.from, "to": g.to})).collect::<Vec<_>>()), w["gaps"]);
}

fn slices_json(s: &[fl_import::sprite::SheetSlice]) -> Value {
    use fl_import::sprite::sheet_json::{Pt, Rect};
    let r = |r: &Rect| json!({"x": r.x, "y": r.y, "w": r.w, "h": r.h});
    let p = |p: &Pt| json!({"x": p.x, "y": p.y});
    Value::Array(
        s.iter()
            .map(|s| {
                let mut o = json!({"name": s.name, "x": s.r.x, "y": s.r.y, "w": s.r.w, "h": s.r.h});
                if let Some(c) = &s.center { o["center"] = r(c); }
                if let Some(v) = &s.pivot { o["pivot"] = p(v); }
                if let Some(c) = &s.color { o["color"] = json!(c); }
                if let Some(keys) = &s.keys {
                    o["keys"] = Value::Array(keys.iter().map(|k| {
                        let mut ko = json!({"frame": k.frame, "x": k.r.x, "y": k.r.y, "w": k.r.w, "h": k.r.h});
                        if let Some(c) = &k.center { ko["center"] = r(c); }
                        if let Some(v) = &k.pivot { ko["pivot"] = p(v); }
                        ko
                    }).collect());
                }
                o
            })
            .collect(),
    )
}

#[test]
fn a_sheets_json_cuts_and_builds_the_way_today_does() {
    let all: Value = serde_json::from_str(&std::fs::read_to_string(goldens("sprite").join("sheets.json")).unwrap()).unwrap();
    let sheet = still(24, 16, blocks(24, 16, 8, 8, 0));
    let mut checked = 0;
    for (name, text) in all["texts"].as_object().unwrap() {
        let want = &all["out"][name];
        let data = read_sheet_json(text.as_str().unwrap());
        assert_eq!(data.is_some(), !want["data"].is_null(), "{name}: whether it reads");
        let Some(data) = data else { continue };
        let cells: Vec<Value> = data.cells.iter().map(|c| {
            let mut o = json!({"x": c.x, "y": c.y, "w": c.w, "h": c.h, "row": c.row, "col": c.col, "name": c.name});
            if c.rotated { o["rotated"] = json!(true); }
            if let Some(s) = c.source { o["source"] = json!({"w": s.0, "h": s.1}); }
            if let Some(s) = c.offset { o["offset"] = json!({"x": s.0, "y": s.1}); }
            if let Some(d) = c.delay { o["delay"] = json!(d); }
            o
        }).collect();
        let got = json!({"app": data.app, "cells": cells, "notes": data.notes});
        let mut w = want["data"].clone();
        for k in ["tags", "slices", "image", "size"] {
            w.as_object_mut().unwrap().remove(k);
        }
        if let Some(d) = first_diff(&got, &w, "data") {
            panic!("{name}: {d}");
        }
        let sp = cut_picture(&sheet, &CutOptions { cutting: Cutting::Json(Box::new(data)), ..default_cut() });
        if let Some(d) = first_diff(&strip(&sp), &want["sprite"], "sprite") {
            panic!("{name}: {d}");
        }
        if let Some(d) = first_diff(&slices_json(&sp.slices), &want["slices"], "slices") {
            panic!("{name}: {d}");
        }
        for way in ["picture", "animation", "boards", "sheet"] {
            for rows in [false, true] {
                let mut o = BuildOptions::new(way, &format!("json {name}"));
                o.rows_as_sprites = rows;
                o.palette = true;
                let k = format!("{way}|{rows}");
                counter();
                let (doc, blobs, notes) = sprite_doc(&sp, &o).unwrap();
                let e = &want["docs"][&k];
                if let Some(d) = first_diff(&plain(&doc, &blobs), &e["doc"], "doc") {
                    panic!("{name} {k}: {d}");
                }
                assert_eq!(json!(notes), e["notes"], "{name} {k}: notes");
                counter();
                let mut host = fl_import::new_doc(&NewDoc { name: "Host".into(), width: 20.0, height: 12.0, fps: 12.0, length: 4.0, background: Some("#ffffff".into()), pixel_size: Some(1.0) });
                let mut hb = Blobs::new();
                let notes = sprite_into(&mut host, &mut hb, &sp, &o, 2);
                let e = &want["docs"][&format!("{k}|into")];
                assert_eq!(json!(notes), e["notes"], "{name} {k} into: notes");
                if let Some(d) = first_diff(&plain(&host, &hb), &e["after"], "after") {
                    panic!("{name} {k} into: {d}");
                }
                checked += 1;
            }
        }
    }
    fl_doc::doc::set_uid_source(None);
    assert!(checked >= 48, "{checked} builds");
}
