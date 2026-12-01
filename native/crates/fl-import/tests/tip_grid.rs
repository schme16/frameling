//! The picture tip editor's grid held to today's TypeScript (`test/native/pixelrest3.gen.test.ts` writes `native/goldens/pixelrest3/tip-grid.json.gz`).

use base64::Engine as _;
use fl_dab::stamp::PixelStamp;
use fl_import::brushes::tip_grid::*;
use serde_json::{json, Value};
use std::io::Read;

fn golden() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelrest3/tip-grid.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn b64(t: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(t).unwrap()
}

fn grid_of(v: &Value) -> TipGrid {
    TipGrid { w: v["w"].as_u64().unwrap() as usize, h: v["h"].as_u64().unwrap() as usize, rgba: b64(v["rgba"].as_str().unwrap()) }
}

fn dump(g: &TipGrid) -> Value {
    json!({"w": g.w, "h": g.h, "rgba": base64::engine::general_purpose::STANDARD.encode(&g.rgba)})
}

fn stamp_json(s: &PixelStamp) -> Value {
    let mut v = json!({"w": s.w, "h": s.h, "colours": s.colours, "cells": s.cells, "keep": s.keep});
    if s.soft {
        v["soft"] = json!(true);
    }
    v
}

fn same_stamp(got: &Value, want: &Value) -> bool {
    let norm = |v: &Value| {
        let mut v = v.clone();
        if v["soft"] != json!(true) {
            v.as_object_mut().unwrap().remove("soft");
        }
        v
    };
    norm(got) == norm(want)
}

#[test]
fn painting_filling_turning_and_resizing_are_todays() {
    let g = golden();
    for (n, c) in g["ops"].as_array().unwrap().iter().enumerate() {
        let grid = grid_of(&c["grid"]);
        let (w, h) = (grid.w as i64, grid.h as i64);
        assert_eq!(is_empty(&grid), c["empty"].as_bool().unwrap(), "{n}: empty");
        assert_eq!(colour_count(&grid), c["colours"].as_u64().unwrap() as usize, "{n}: colours");
        for (p, want) in [(0, 0), (w - 1, h - 1), (-1, 0), (w, 2)].iter().zip(c["cells"].as_array().unwrap()) {
            assert_eq!(json!(cell_at(&grid, p.0, p.1)), *want, "{n}: cell {p:?}");
        }
        let mut painted = grid.clone();
        paint_line(&mut painted, 0.0, 0.0, (w - 1) as f64, (h - 1) as f64, [1, 2, 3, 255]);
        paint_line(&mut painted, (w + 3) as f64, -2.0, 1.5, h as f64 / 2.0, [9, 9, 9, 255]);
        assert_eq!(dump(&painted), c["painted"], "{n}: painted");
        let col = [200, 30, 90, 180];
        let mut filled = grid.clone();
        assert_eq!(fill_from(&mut filled, w / 2, h / 2, col) as u64, c["n1"].as_u64().unwrap(), "{n}: n1");
        assert_eq!(dump(&filled), c["filled"], "{n}: filled");
        let mut filled2 = grid.clone();
        assert_eq!(fill_from(&mut filled2, 0, 0, [0, 0, 0, 0]) as u64, c["n2"].as_u64().unwrap(), "{n}: n2");
        assert_eq!(dump(&filled2), c["filled2"], "{n}: filled2");
        assert_eq!(fill_from(&mut grid.clone(), -1, 3, col) as u64, c["n3"].as_u64().unwrap());
        assert_eq!(dump(&flip_across(&grid)), c["across"], "{n}: across");
        assert_eq!(dump(&flip_down(&grid)), c["down"], "{n}: down");
        assert_eq!(dump(&turn_right(&grid)), c["turned"], "{n}: turned");
        for (d, want) in [(1, 0), (-2, 1), (0, -3), (40, 40)].iter().zip(c["shifts"].as_array().unwrap()) {
            assert_eq!(dump(&shift(&grid, d.0, d.1)), *want, "{n}: shift {d:?}");
        }
        assert_eq!(dump(&invert_shape(&grid, col)), c["inverted"], "{n}: inverted");
        for (l, want) in [128u8, 200, 1].iter().zip(c["hard"].as_array().unwrap()) {
            assert_eq!(dump(&harden(&grid, *l)), *want, "{n}: harden {l}");
        }
        let sizes = [(1, 1), (8, 8), (33, 3), (w + 1, h + 2), ((w - 3).max(1), (h - 1).max(1))];
        for (s, want) in sizes.iter().zip(c["sizes"].as_array().unwrap()) {
            assert_eq!(dump(&resize_grid(&grid, s.0 as f64, s.1 as f64)), *want, "{n}: size {s:?}");
        }
        for (colour, want) in [false, true].iter().zip(c["stamps"].as_array().unwrap()) {
            match (stamp_from_grid(&grid, *colour), want.as_object()) {
                (None, None) => {}
                (Some(t), Some(o)) => {
                    assert!(same_stamp(&stamp_json(&t.stamp), &o["stamp"]), "{n}: stamp colour={colour}\n got {}\nwant {}", stamp_json(&t.stamp), o["stamp"]);
                    assert_eq!(t.size, o["size"].as_f64().unwrap(), "{n}: size of stamp");
                }
                (a, b) => panic!("{n}: stamp colour={colour}: got {}, want {b:?}", a.is_some()),
            }
        }
    }
    for c in g["fromStamps"].as_array().unwrap() {
        let o = &c["stamp"];
        let st = PixelStamp { w: o["w"].as_u64().unwrap() as usize, h: o["h"].as_u64().unwrap() as usize, colours: o["colours"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect(), cells: o["cells"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u16).collect(), keep: o["keep"].as_bool().unwrap(), soft: o["soft"] == json!(true) };
        assert_eq!(dump(&grid_from_stamp(&st)), c["back"], "from a stamp");
    }
}

#[test]
fn a_picture_becomes_a_grid_as_todays_does() {
    let g = golden();
    assert!(g["pictures"].as_array().unwrap().len() >= 20);
    for c in g["pictures"].as_array().unwrap() {
        let (w, h) = (c["w"].as_u64().unwrap() as usize, c["h"].as_u64().unwrap() as usize);
        let got = grid_from_picture(w, h, &b64(c["px"].as_str().unwrap()), Reading::of(c["how"].as_str().unwrap()), c["hasClear"].as_bool().unwrap());
        assert_eq!(dump(&got), c["out"], "{w}x{h} {} clear={}", c["how"], c["hasClear"]);
    }
}
