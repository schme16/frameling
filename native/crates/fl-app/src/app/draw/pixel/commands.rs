//! The pixel tools' commands (`src/pixel/habits.ts`, `src/pixel/commands.ts`, `src/dab/commands.ts`): picking the pixel tools, a bigger or
//! smaller brush, the next and previous palette colour, swapping colours A and B, mirror drawing, and the pixel brush's switches. The registry
//! already lists them with today's words and keys; this says the native app does them.

use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::tool_options::ToolState;
use fl_doc::colour::parse_hex;
use fl_doc::jv::s;
use fl_doc::store::{Store, UiPatch};
use fl_pixel::palette::{exact_index, nearest_index};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// The most a pencil, eraser or shading size goes with the keys; the dither and the spray go to 32.
pub const MAX_BRUSH: f64 = 24.0;
pub const MAX_DITHER: f64 = 32.0;
/// The spacings the closer and wider commands step through, as shares of the size.
pub const SPACING_STEPS: [f64; 6] = [0.1, 0.25, 0.5, 1.0, 1.5, 2.5];

/// Which size a tool's size key changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeOf {
    Brush,
    Dab,
    Eraser,
    Dither,
    Spray,
    Jumble,
}

pub fn size_setting_for(tool: &str) -> Option<SizeOf> {
    Some(match tool {
        "brush" => SizeOf::Dab,
        "pencil" | "shade" => SizeOf::Brush,
        "eraser" => SizeOf::Eraser,
        "dither" => SizeOf::Dither,
        "spray" => SizeOf::Spray,
        "jumble" => SizeOf::Jumble,
        _ => return None,
    })
}

/// One step of the size key. The brush counts in ones up to ten, then in tenths of itself.
pub fn brush_step(now: f64, dir: i32) -> f64 {
    let base = if dir > 0 { now } else { now - 1.0 };
    1.0f64.max((base * 0.1).round())
}

/// The new size one step bigger (dir 1) or smaller (-1), or none when nothing changes. `reach` is how far the brush slider goes on this canvas.
/// `ps` is how many page pixels wide the layer's pixels are: sizes count page pixels, so the caps and the steps of the small tools are
/// that many times bigger (one step is one art pixel).
pub fn step_size(which: SizeOf, now: f64, dir: i32, reach: f64, ps: f64) -> Option<f64> {
    let max = match which {
        SizeOf::Dither | SizeOf::Spray | SizeOf::Jumble => MAX_DITHER * ps,
        SizeOf::Brush | SizeOf::Dab => reach,
        SizeOf::Eraser => MAX_BRUSH * ps,
    };
    let by = if matches!(which, SizeOf::Brush | SizeOf::Dab) { brush_step(now, dir).max(ps) } else { ps };
    let next = if now > max && dir > 0 { now } else { max.min(1.0f64.max(now + dir as f64 * by)) };
    (next != now).then_some(next)
}

/// The palette colour one step along (wrapping round the ends), starting from the one in use or its nearest.
pub fn step_palette_colour(n: usize, index: Option<usize>, dir: i32) -> Option<usize> {
    if n == 0 {
        return None;
    }
    Some(match index {
        None => if dir > 0 { 0 } else { n - 1 },
        Some(i) => ((i as i64 + dir as i64).rem_euclid(n as i64)) as usize,
    })
}

/// The next spacing in the list (or the one before), staying at the ends.
pub fn step_spacing(now: f64, by: i32) -> f64 {
    if by > 0 {
        SPACING_STEPS.iter().copied().find(|s| *s > now + 1e-9).unwrap_or(SPACING_STEPS[SPACING_STEPS.len() - 1])
    } else {
        SPACING_STEPS.iter().rev().copied().find(|s| *s < now - 1e-9).unwrap_or(SPACING_STEPS[0])
    }
}

/// The index of the palette colour a colour is, or the nearest one it will snap to.
pub fn palette_index_of(p: &fl_pixel::palette::Palette, colour: &str) -> Option<usize> {
    let c = parse_hex(colour)?;
    let rgb = p.rgb();
    let at = exact_index(&rgb, c[0], c[1], c[2]);
    if at >= 0 {
        return Some(at as usize);
    }
    let near = nearest_index(&rgb, c[0], c[1], c[2]);
    (near >= 0).then_some(near as usize)
}

fn on_pixel_layer(store: &Store) -> bool {
    super::super::on_pixel_layer(store)
}

pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, tools: &Rc<RefCell<ToolState>>, cmds: &Rc<RefCell<Vec<super::super::clip::ToolCmd>>>) {
    // Picking the tools only the pixel side has.
    for id in ["pixel-brush", "shade", "dither", "spray", "jumble", "gradient", "lasso-fill", "pixel-select", "pixel-select-lasso", "pixel-select-polygon", "pixel-select-magnetic", "pixel-select-wand"] {
        let (st, tool) = (store.clone(), id.to_string());
        let (st2, tool2) = (store.clone(), id.to_string());
        let h = Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.set_ui(UiPatch { tool: Some(tool.clone()), ..Default::default() });
            }
        })
        .checked(move || st2.try_borrow().map(|s| s.ui().tool == tool2).unwrap_or(false));
        let st3 = store.clone();
        let h = if id.starts_with("pixel-select") || id == "lasso-fill" { h.enabled(move || st3.try_borrow().map(|s| on_pixel_layer(&s)).unwrap_or(true)) } else { h };
        table.register(&format!("tools.{id}"), h);
    }
    // Flipping the drawing (or just the selected pixels), and inverting the selection.
    for (id, cmd) in [("pixel.flipH", super::super::clip::ToolCmd::Flip { horizontal: true }), ("pixel.flipV", super::super::clip::ToolCmd::Flip { horizontal: false }), ("select.invert", super::super::clip::ToolCmd::Invert)] {
        let (q, c, st) = (cmds.clone(), cmd, store.clone());
        table.register(id, Handler::new(move || q.borrow_mut().push(c.clone())).enabled(move || st.try_borrow().map(|s| on_pixel_layer(&s)).unwrap_or(true)));
    }
    // Pixel text kept as words, painted into the pixels for good.
    {
        let (q, st) = (cmds.clone(), store.clone());
        table.register("text.pixelBake", Handler::new(move || q.borrow_mut().push(super::super::clip::ToolCmd::BakePixelText)).enabled(move || st.try_borrow().map(|s| on_pixel_layer(&s)).unwrap_or(true)));
    }
    // Turning the drawing by a quarter, half or any angle (the angle has a window of its own: `pixel.rotate`), and outlines.
    {
        use super::super::clip::{PixelOp, ToolCmd};
        for (id, op) in [("pixel.rotateRight", PixelOp::Quarter(1)), ("pixel.rotateLeft", PixelOp::Quarter(3)), ("pixel.rotate180", PixelOp::Quarter(2)), ("pixel.outline", PixelOp::Outline { inside: false }), ("pixel.outlineInside", PixelOp::Outline { inside: true })] {
            let (q, st) = (cmds.clone(), store.clone());
            table.register(id, Handler::new(move || q.borrow_mut().push(ToolCmd::PixelOp(op))).enabled(move || st.try_borrow().map(|s| on_pixel_layer(&s)).unwrap_or(true)));
        }
    }
    // `brush.fromSelection` (Ctrl+Alt+B) is in `brushes/commands.rs`: pixels here, shapes there.
    // A bigger or smaller brush for the tool in hand.
    for (id, dir) in [("pixel.sizeUp", 1), ("pixel.sizeDown", -1)] {
        let (st, ts) = (store.clone(), tools.clone());
        let (st2, ts2) = (store.clone(), tools.clone());
        let step = move |store: &Store, t: &ToolState| -> Option<(SizeOf, f64)> {
            let which = size_setting_for(&store.ui().tool)?;
            let (gw, gh) = (fl_doc::jv::f(store.doc(), "width"), fl_doc::jv::f(store.doc(), "height"));
            let reach = fl_doc::tool_options::brush_range(gw, gh, 1.0).max;
            let now = match which {
                SizeOf::Brush => t.pixel.brush_size,
                SizeOf::Dab => t.brush.get("size").and_then(Value::as_f64).unwrap_or(6.0),
                SizeOf::Eraser => t.pixel.eraser_size,
                SizeOf::Dither => t.pixel.dither_size,
                SizeOf::Spray => t.pixel.spray_size,
                SizeOf::Jumble => t.pixel.jumble_size,
            };
            let ps = crate::app::draw::pixel::layer_pixel_size(store.doc(), store.ui().active_layer_id.as_deref());
            step_size(which, now, dir, reach, ps).map(|n| (which, n))
        };
        let step2 = step.clone();
        let h = Handler::new(move || {
            let (Ok(s), Ok(mut t)) = (st.try_borrow(), ts.try_borrow_mut()) else { return };
            let Some((which, n)) = step(&s, &t) else { return };
            match which {
                SizeOf::Brush => t.set_pixel(|p| p.brush_size = n),
                SizeOf::Dab => t.set_brush_fields(&[("size", json!(n))]),
                SizeOf::Eraser => t.set_pixel(|p| p.eraser_size = n),
                SizeOf::Dither => t.set_pixel(|p| p.dither_size = n),
                SizeOf::Spray => t.set_pixel(|p| p.spray_size = n),
                SizeOf::Jumble => t.set_pixel(|p| p.jumble_size = n),
            }
        })
        .enabled(move || match (st2.try_borrow(), ts2.try_borrow()) {
            (Ok(s), Ok(t)) => on_pixel_layer(&s) && step2(&s, &t).is_some(),
            _ => true,
        })
        .repeats();
        table.register(id, h);
    }
    // The next and previous palette colour.
    for (id, dir) in [("pixel.nextColor", 1), ("pixel.previousColor", -1)] {
        let st = store.clone();
        let st2 = store.clone();
        let h = Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let p = super::edit::doc_palette(s.doc());
            let cur = if s.ui().active_well == "fill" { s.ui().fill_color.clone() } else { Some(s.ui().color.clone()) };
            let at = cur.as_deref().and_then(|c| palette_index_of(&p, c));
            let Some(next) = step_palette_colour(p.colors.len(), at, dir) else { return };
            let c = p.colors[next].clone();
            s.set_ui_with(|ui| {
                if ui.active_well == "fill" {
                    ui.fill_color = Some(c.clone());
                } else {
                    ui.color = c.clone();
                    ui.stroke_on = true;
                }
            });
        })
        .enabled(move || st2.try_borrow().map(|s| on_pixel_layer(&s)).unwrap_or(true));
        table.register(id, h);
    }
    // Colours A and B trade places.
    let st = store.clone();
    table.register(
        "pixel.swapPaintBack",
        Handler::new(move || {
            let Ok(mut s) = st.try_borrow_mut() else { return };
            let Some(back) = s.ui().fill_color.clone().filter(|c| !c.is_empty()) else { return };
            let paint = s.ui().color.clone();
            s.set_ui_with(|ui| {
                ui.color = back;
                ui.fill_color = Some(paint);
                ui.stroke_on = true;
            });
        }),
    );
    // The Gradient tool's switches: how it steps, which colours it uses, and its shape.
    {
        use fl_pixel::dither::GradientDither;
        use fl_pixel::gradient::{GradientColours, GradientShape};
        let (ts, st) = (tools.clone(), store.clone());
        table.register(
            "pixel.gradientDither",
            Handler::new(move || {
                if let Ok(mut t) = ts.try_borrow_mut() {
                    let at = GradientDither::ALL.iter().position(|g| g.0 == t.pixel.gradient_dither).unwrap_or(0);
                    let next = GradientDither::ALL[(at + 1) % GradientDither::ALL.len()].0;
                    t.set_pixel(|p| p.gradient_dither = next);
                }
            })
            .enabled(move || st.try_borrow().map(|s| on_pixel_layer(&s)).unwrap_or(true)),
        );
        let (ts, st) = (tools.clone(), store.clone());
        table.register(
            "pixel.gradientColours",
            Handler::new(move || {
                if let Ok(mut t) = ts.try_borrow_mut() {
                    let at = GradientColours::ALL.iter().position(|g| g.0 == GradientColours::of(&t.pixel.gradient_colours)).unwrap_or(0);
                    let next = GradientColours::ALL[(at + 1) % GradientColours::ALL.len()].1.to_string();
                    t.set_pixel(|p| p.gradient_colours = next);
                }
            })
            .enabled(move || st.try_borrow().map(|s| on_pixel_layer(&s)).unwrap_or(true)),
        );
        // Radial, angular and diamond each switch on from linear and back to it.
        for (id, shape) in [("pixel.gradientRadial", GradientShape::Radial), ("pixel.gradientAngular", GradientShape::Angular), ("pixel.gradientDiamond", GradientShape::Diamond)] {
            let (ts, ts2, st) = (tools.clone(), tools.clone(), store.clone());
            let h = Handler::new(move || {
                if let Ok(mut t) = ts.try_borrow_mut() {
                    let now = GradientShape::of(&t.pixel.gradient_shape);
                    t.set_pixel(|p| p.gradient_shape = if now == shape { "linear" } else { shape.id() }.to_string());
                }
            })
            .checked(move || ts2.try_borrow().map(|t| GradientShape::of(&t.pixel.gradient_shape) == shape).unwrap_or(false))
            .enabled(move || st.try_borrow().map(|s| on_pixel_layer(&s)).unwrap_or(true));
            table.register(id, h);
        }
    }
    // The pixel brush's switches.
    let brush_cmd = |table: &mut CommandTable, id: &str, tools: &Rc<RefCell<ToolState>>, store: &Rc<RefCell<Store>>, run: Rc<dyn Fn(&mut ToolState)>, checked: Rc<dyn Fn(&ToolState) -> bool>| {
        let (ts, ts2, st) = (tools.clone(), tools.clone(), store.clone());
        let h = Handler::new(move || {
            if let Ok(mut t) = ts.try_borrow_mut() {
                run(&mut t);
            }
        })
        .checked(move || st.try_borrow().map(|s| s.ui().tool == "pixel-brush").unwrap_or(false) && ts2.try_borrow().map(|t| checked(&t)).unwrap_or(false));
        table.register(id, h);
    };
    let flag = |t: &ToolState, k: &str| t.brush.get(k).and_then(Value::as_bool).unwrap_or(false);
    let num = |t: &ToolState, k: &str, d: f64| t.brush.get(k).and_then(Value::as_f64).unwrap_or(d);
    for (id, tip) in [("pixelbrush.tip.round", "round"), ("pixelbrush.tip.square", "square")] {
        brush_cmd(table, id, tools, store, Rc::new(move |t| t.set_brush_fields(&[("tip", json!(tip))])), Rc::new(move |t| t.brush.get("tip").and_then(Value::as_str) == Some(tip)));
    }
    brush_cmd(table, "pixelbrush.smooth", tools, store, Rc::new(move |t| { let a = flag(t, "aliased"); t.set_brush_fields(&[("aliased", json!(!a))]) }), Rc::new(move |t| !flag(t, "aliased")));
    brush_cmd(table, "pixelbrush.follow", tools, store, Rc::new(move |t| { let a = flag(t, "follow"); t.set_brush_fields(&[("follow", json!(!a))]) }), Rc::new(move |t| flag(t, "follow")));
    brush_cmd(table, "pixelbrush.scatter", tools, store, Rc::new(move |t| { let a = num(t, "scatter", 0.0); t.set_brush_fields(&[("scatter", json!(if a > 0.0 { 0.0 } else { 0.5 }))]) }), Rc::new(move |t| num(t, "scatter", 0.0) > 0.0));
    brush_cmd(table, "pixelbrush.spacing.closer", tools, store, Rc::new(move |t| { let n = step_spacing(num(t, "spacing", 0.25), -1); t.set_brush_fields(&[("spacing", json!(n))]) }), Rc::new(|_| false));
    brush_cmd(table, "pixelbrush.spacing.wider", tools, store, Rc::new(move |t| { let n = step_spacing(num(t, "spacing", 0.25), 1); t.set_brush_fields(&[("spacing", json!(n))]) }), Rc::new(|_| false));
    let _ = s;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_keys_count_in_ones_then_in_tenths() {
        assert_eq!(brush_step(1.0, 1), 1.0);
        assert_eq!(brush_step(10.0, 1), 1.0);
        assert_eq!(brush_step(40.0, 1), 4.0);
        assert_eq!(brush_step(40.0, -1), 4.0);
        assert_eq!(step_size(SizeOf::Brush, 1.0, 1, 24.0, 1.0), Some(2.0));
        assert_eq!(step_size(SizeOf::Brush, 1.0, -1, 24.0, 1.0), None);
        assert_eq!(step_size(SizeOf::Eraser, 24.0, 1, 24.0, 1.0), None);
        assert_eq!(step_size(SizeOf::Dither, 31.0, 1, 24.0, 1.0), Some(32.0));
        assert_eq!(step_size(SizeOf::Brush, 30.0, 1, 24.0, 1.0), None, "past the reach the keys leave a typed size alone");
    }

    #[test]
    fn the_colour_keys_wrap_round() {
        assert_eq!(step_palette_colour(4, Some(3), 1), Some(0));
        assert_eq!(step_palette_colour(4, Some(0), -1), Some(3));
        assert_eq!(step_palette_colour(4, None, 1), Some(0));
        assert_eq!(step_palette_colour(4, None, -1), Some(3));
        assert_eq!(step_palette_colour(0, None, 1), None);
    }

    #[test]
    fn spacing_steps_stay_at_the_ends() {
        assert_eq!(step_spacing(0.25, 1), 0.5);
        assert_eq!(step_spacing(0.25, -1), 0.1);
        assert_eq!(step_spacing(0.1, -1), 0.1);
        assert_eq!(step_spacing(2.5, 1), 2.5);
        assert_eq!(step_spacing(0.3, 1), 0.5);
    }
}
