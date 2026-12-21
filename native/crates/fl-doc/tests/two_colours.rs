//! The two colour boxes, A and B: what a brush stroke, a new shape, a bucket pour and a right-click get, how X swaps them, and the keys.

use fl_doc::colour::*;
use fl_doc::store::{initial_ui, UiState};
use serde_json::{json, Value};

fn pair(a: Option<&str>, b: Option<&str>) -> UiState {
    let mut ui = initial_ui(&json!({"layers": []}));
    match a {
        Some(c) => {
            ui.color = c.into();
            ui.stroke_on = true;
        }
        None => ui.stroke_on = false,
    }
    ui.fill_color = b.map(String::from);
    ui
}

#[test]
fn a_new_shape_is_filled_with_a_and_outlined_with_b() {
    let ui = pair(Some("#112233"), Some("#ddeeff"));
    assert_eq!(shape_colours(&ui), (Some("#112233".to_string()), Some("#ddeeff".to_string())));
}

#[test]
fn a_set_to_none_leaves_the_shape_without_a_fill_and_b_set_to_none_without_an_outline() {
    assert_eq!(shape_colours(&pair(None, Some("#ddeeff"))), (None, Some("#ddeeff".to_string())));
    assert_eq!(shape_colours(&pair(Some("#112233"), None)), (Some("#112233".to_string()), None));
    assert_eq!(shape_colours(&pair(None, None)), (None, None));
    // An empty second colour is none, too.
    assert_eq!(colour_b(&pair(Some("#112233"), Some(""))), None);
}

#[test]
fn the_brush_the_pencil_and_the_bucket_paint_with_a_and_a_click_on_b_does_not_change_that() {
    let mut ui = pair(Some("#112233"), Some("#ddeeff"));
    // The brush reads `color`: colour A, whichever box is in front.
    ui.active_well = WELL_B.into();
    assert_eq!(ui.color, "#112233");
    assert_eq!(colour_a(&ui).as_deref(), Some("#112233"));
    // Picking a painting tool brings A to the front, so the next swatch click is the colour about to be painted with.
    for tool in ["brush", "pencil", "line", "fill", "shade", "dither"] {
        assert_eq!(well_for_tool(tool, false), Some(WELL_A), "{tool}");
    }
    assert_eq!(well_for_tool("select", false), None);
    assert_eq!(well_for_tool("brush", true), None, "the Pixel workspace leaves the boxes where they are");
}

#[test]
fn x_swaps_a_and_b_so_the_brush_and_the_next_shape_follow() {
    let mut ui = pair(Some("#112233"), Some("#ddeeff"));
    swap_colours(&mut ui);
    assert_eq!(ui.color, "#ddeeff", "the brush paints with what was B");
    assert_eq!(ui.fill_color.as_deref(), Some("#112233"));
    assert_eq!(shape_colours(&ui), (Some("#ddeeff".to_string()), Some("#112233".to_string())));
    swap_colours(&mut ui);
    assert_eq!((ui.color.as_str(), ui.fill_color.as_deref()), ("#112233", Some("#ddeeff")));
}

#[test]
fn the_default_pair_is_black_and_white_and_the_preference_can_bring_back_the_old_one() {
    let mut ui = pair(Some("#ff0000"), None);
    let (a, b) = start_pair("blackWhite", "#4f9a45");
    reset_colours(&mut ui, &a, &b);
    assert_eq!((ui.color.as_str(), ui.fill_color.as_deref(), ui.stroke_on), ("#000000", Some("#ffffff"), true));
    let (a, b) = start_pair("classic", "#4f9a45");
    reset_colours(&mut ui, &a, &b);
    assert_eq!((ui.color.as_str(), ui.fill_color.as_deref(), ui.stroke_on), (DEFAULT_STROKE, Some("#4f9a45"), true));
}

#[test]
fn the_keys_are_x_to_swap_shift_x_to_switch_the_box_and_shift_d_for_the_default_pair() {
    let cmds: Vec<Value> = serde_json::from_str(include_str!("../../../data/registry/commands.json")).unwrap();
    let keys = |id: &str| -> Vec<String> { cmds.iter().find(|c| c["id"] == id).unwrap()["keys"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect() };
    assert_eq!(keys("colors.swap"), ["X"]);
    assert_eq!(keys("colors.toggleWell"), ["Shift+X"]);
    assert_eq!(keys("colors.reset"), ["Shift+D"]);
    // The words are the new pair, everywhere the boxes are named.
    for id in ["colors.swap", "colors.toggleWell", "colors.reset", "colors.none", "pixel.swapPaintBack"] {
        let c = cmds.iter().find(|c| c["id"] == id).unwrap();
        let words = format!("{} {}", c["label"].as_str().unwrap(), c["description"].as_str().unwrap());
        assert!(!words.contains("Paint and Back") && !words.contains("fill and stroke") && !words.contains("Fill and stroke"), "{id}: {words}");
    }
}
