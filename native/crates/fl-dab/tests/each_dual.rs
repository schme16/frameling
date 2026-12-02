//! A second brush laid through each dab of the first (`laid.each`, how Procreate's dual brush speckles a line): one dab comes out
//! speckled, a run of them fills in, and the size range holds a pattern brush as wide as the page.

use fl_dab::dynamics::Sense;
use fl_dab::path::Pt;
use fl_dab::soft::EdgeMode;
use fl_dab::spec::{DabBrush, SIZE_RANGE, SIZE_SLIDER_MAX};
use fl_dab::stroke::{BufferSurface, DabParams, DabStroke};
use serde_json::json;

/// A 4 by 4 picture of which a quarter of the cells hold paint, one every other row and column.
fn sparse_tip() -> serde_json::Value {
    let mut cells = vec![0; 16];
    for y in (0..4).step_by(2) {
        for x in (0..4).step_by(2) {
            cells[y * 4 + x] = 1;
        }
    }
    json!({ "w": 4, "h": 4, "colours": ["#000000ff"], "cells": cells })
}

fn brush(each: bool) -> DabBrush {
    DabBrush::clean(&json!({
        "tip": "square", "size": 40, "hardness": 1, "spacing": 0.05, "aliased": false,
        "dual": { "tip": "round", "size": 1, "density": 1, "cut": false,
            "laid": { "tip": "picture", "picture": sparse_tip(), "size": 1.5, "spacing": 0.5, "scatter": 1, "angleJitter": 1, "each": each } }
    }))
}

fn paint(b: DabBrush, from: f64, to: f64) -> Vec<u8> {
    let p = { let mut p = DabParams::new(b, [0, 0, 0, 255], EdgeMode::Smooth); p.seed = Some(3.0); p };
    let mut s = DabStroke::new(BufferSurface::new(vec![0; 120 * 60 * 4], 120, 60), p);
    let sense = Sense { pressure: Some(1.0), speed: Some(0.1), ..Sense::default() };
    let mut x = from;
    while x <= to {
        s.move_to(Pt { x, y: 30.0 }, 40.0, 1.0, &sense);
        x += 1.0;
    }
    s.finish();
    s.surface().pixels.clone()
}

/// The share of pixels in the box x 40..80, y 15..45 that carry any paint, and that are nearly solid.
fn covered(px: &[u8]) -> (f64, f64) {
    let (mut any, mut solid, mut n) = (0, 0, 0);
    for y in 15..45 {
        for x in 40..80 {
            let a = px[(y * 120 + x) * 4 + 3];
            n += 1;
            any += (a > 10) as usize;
            solid += (a > 230) as usize;
        }
    }
    (any as f64 / n as f64, solid as f64 / n as f64)
}

#[test]
fn one_dab_through_a_speckled_second_brush_comes_out_speckled() {
    let (any, solid) = covered(&paint(brush(true), 60.0, 60.0));
    assert!(any > 0.3 && solid < 0.6, "a lone dab should be paint in places and clear in others: {any} {solid}");
}

#[test]
fn a_run_of_dabs_fills_the_middle_of_the_line_in() {
    let (_, solid_one) = covered(&paint(brush(true), 60.0, 60.0));
    let (_, solid_run) = covered(&paint(brush(true), 20.0, 100.0));
    assert!(solid_run > solid_one + 0.2 && solid_run > 0.8, "a lone dab {solid_one}, a run {solid_run}");
}

#[test]
fn laid_once_over_the_whole_line_the_second_brush_does_not_fill_in_the_same_way() {
    // The same brush laid as one mask over the line stays as speckled over a long run as over a short one; each-dab fills in.
    let (_, each) = covered(&paint(brush(true), 20.0, 100.0));
    let (_, mask) = covered(&paint(brush(false), 20.0, 100.0));
    assert!(each > mask, "each {each}, mask {mask}");
}

#[test]
fn the_format_holds_a_brush_as_wide_as_the_page_but_the_sliders_stop_at_three_hundred() {
    assert_eq!(SIZE_SLIDER_MAX, 300.0);
    assert!(SIZE_RANGE.1 >= 2000.0);
    assert_eq!(DabBrush::clean(&json!({ "size": 1500 })).size, 1500.0);
    assert_eq!(DabBrush::clean(&json!({ "size": 9000 })).size, SIZE_RANGE.1);
}
