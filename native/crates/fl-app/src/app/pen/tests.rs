//! The pen path from the queue to what a tool is told, played with made-up strokes (a real pen is not in the room).

use super::sample::{RawPen, Source, bits};
use super::*;
use fl_pen::stream::Out;

fn ctx() -> egui::Context {
    egui::Context::default()
}

fn input() -> PenInput {
    let mut p = PenInput::start(&ctx());
    // No window: the listeners that need one never start, and the tests push samples themselves.
    p.window_seen = true;
    p.settings = PenSettings::default();
    p
}

fn pen_at(x: f32, y: f32, pressure: f32, touching: bool) -> RawPen {
    RawPen { pos: Some([x, y]), pressure, touching, buttons: if touching { bits::TIP } else { 0 }, tilt: Some([10.0, -20.0]), source: Source::X11, ..Default::default() }
}

fn proc<'a>(p: &'a mut PenInput, tool: &'a str) -> Vec<Out> {
    let cx = ProcessCtx { tool, zoom: 1.0, effect: None, hover_drag: false, paint_wells: true, hand: false, alt_press: Default::default(), modifiers: Default::default() };
    p.process(&cx, &|pos| (pos.x as f64, pos.y as f64)).to_vec()
}

#[test]
fn a_fast_stroke_keeps_every_sample_it_had_in_one_frame() {
    let mut p = input();
    // 40 reports between two frames: down, 38 moves, up.
    p.push_sample(pen_at(0.0, 0.0, 0.0, false));
    for i in 0..38 {
        p.push_sample(pen_at(i as f32 * 3.0, (i as f32 / 4.0).sin() * 20.0, 0.1 + i as f32 / 60.0, true));
    }
    p.push_sample(pen_at(120.0, 0.0, 0.0, false));
    p.take_frame(clock());
    assert_eq!(p.frame().raw.len(), 40);
    let outs = proc(&mut p, "pencil");
    // One hover, a press, a move for each of the other 37 (the first is the press), a release.
    let downs = outs.iter().filter(|o| matches!(o, Out::Down { .. })).count();
    let moves = outs.iter().filter(|o| matches!(o, Out::Move { catch_up: false, .. })).count();
    let ups = outs.iter().filter(|o| matches!(o, Out::Up { .. })).count();
    assert_eq!((downs, moves, ups), (1, 37, 1), "{outs:?}");
    // Each move carries its own pressure (after the curve, which is a straight line here), not one for the frame.
    let pressures: Vec<f64> = outs.iter().filter_map(|o| if let Out::Move { ptr, catch_up: false } = o { Some(ptr.pressure) } else { None }).collect();
    assert!(pressures.windows(2).all(|w| w[1] > w[0]), "{pressures:?}");
    // The pen's tilt reaches the tool.
    if let Some(Out::Down { ptr, .. }) = outs.iter().find(|o| matches!(o, Out::Down { .. })) {
        assert_eq!((ptr.tilt_x, ptr.tilt_y), (Some(10.0), Some(-20.0)));
        assert!(ptr.has_pressure);
    }
}

#[test]
fn the_default_stabiliser_trails_the_pen_and_the_stroke_still_ends_where_it_lifted() {
    let mut p = input();
    p.push_sample(pen_at(0.0, 0.0, 0.5, true));
    for i in 1..=20 {
        p.push_sample(pen_at(i as f32 * 2.0, 0.0, 0.5, true));
    }
    p.push_sample(pen_at(40.0, 0.0, 0.0, false));
    p.take_frame(clock());
    let outs = proc(&mut p, "brush");
    let Some(Out::Down { filtered, .. }) = outs.first() else { panic!("{outs:?}") };
    assert!(*filtered, "a brush has the light stabiliser on");
    // While the pen is moving the brush is behind it ...
    let xs: Vec<f64> = outs.iter().filter_map(|o| if let Out::Move { ptr, catch_up: false } = o { Some(ptr.x) } else { None }).collect();
    assert!(xs.iter().all(|x| *x <= 40.0) && xs[5] < 10.0 + 2.0 * 6.0, "{xs:?}");
    // ... and the line ends at the pen.
    let Some(Out::Up { ptr, .. }) = outs.last() else { panic!("{outs:?}") };
    assert!((ptr.x - 40.0).abs() < 1e-9);
}

#[test]
fn a_pen_with_no_position_of_its_own_takes_the_pointers_path() {
    let mut p = input();
    let mut s = pen_at(0.0, 0.0, 0.3, true);
    s.pos = None;
    p.push_sample(s);
    p.push_sample(s);
    p.push_sample(s);
    let mut raw = egui::RawInput::default();
    raw.events = vec![egui::Event::PointerMoved(egui::pos2(10.0, 10.0)), egui::Event::PointerMoved(egui::pos2(20.0, 10.0)), egui::Event::PointerMoved(egui::pos2(30.0, 10.0))];
    p.raw_input_hook(&raw);
    p.take_frame(clock());
    let xs: Vec<f32> = p.frame().raw.iter().map(|s| s.pos.unwrap()[0]).collect();
    assert_eq!(xs, vec![10.0, 20.0, 30.0]);
    // The pen drives the pointer too: the mouse's copy of it is not a second stroke.
    assert!(p.frame().raw.iter().all(|s| s.source.is_pen()));
}

#[test]
fn a_mouse_draws_when_no_pen_is_in_play() {
    let mut p = input();
    let mut raw = egui::RawInput::default();
    raw.events = vec![
        egui::Event::PointerMoved(egui::pos2(5.0, 5.0)),
        egui::Event::PointerButton { pos: egui::pos2(5.0, 5.0), button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() },
        egui::Event::PointerMoved(egui::pos2(9.0, 5.0)),
        egui::Event::PointerButton { pos: egui::pos2(9.0, 5.0), button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() },
    ];
    p.raw_input_hook(&raw);
    p.take_frame(clock());
    assert!(!p.frame().pen_active);
    let outs = proc(&mut p, "pencil");
    let kinds: Vec<&str> = outs.iter().map(|o| match o { Out::Hover { .. } => "hover", Out::Down { .. } => "down", Out::Move { catch_up: false, .. } => "move", Out::Move { catch_up: true, .. } => "catch up", Out::Up { .. } => "up", _ => "other" }).collect();
    // The light stabiliser walks the brush the rest of the way to where the mouse was let go, then the line ends there.
    assert_eq!(kinds, vec!["hover", "down", "move", "catch up", "catch up", "catch up", "catch up", "catch up", "up"]);
    // A mouse has no pressure.
    if let Out::Down { ptr, .. } = &outs[1] {
        assert!(!ptr.has_pressure);
        assert_eq!(ptr.pressure, 0.5);
    }
}

#[test]
fn a_barrel_button_held_over_the_page_picks_a_colour() {
    let mut p = input();
    let mut s = pen_at(50.0, 50.0, 0.0, false);
    s.buttons = bits::BARREL1;
    p.push_sample(s);
    p.take_frame(clock());
    let outs = proc(&mut p, "brush");
    let Some(Out::Down { tool, pick, .. }) = outs.first() else { panic!("{outs:?}") };
    assert_eq!((tool.as_str(), *pick), ("eyedropper", true));
}

#[test]
fn the_eraser_end_erases_and_the_tool_comes_back() {
    let mut p = input();
    let mut s = pen_at(5.0, 5.0, 0.4, true);
    s.eraser = true;
    s.buttons |= bits::ERASER;
    p.push_sample(s);
    s.pos = Some([9.0, 5.0]);
    p.push_sample(s);
    p.push_sample(RawPen { eraser: true, buttons: bits::ERASER, ..pen_at(9.0, 5.0, 0.0, false) });
    p.take_frame(clock());
    let outs = proc(&mut p, "brush");
    let Some(Out::Down { tool, restore, .. }) = outs.first() else { panic!("{outs:?}") };
    assert_eq!((tool.as_str(), restore.as_deref()), ("eraser", Some("brush")));
    assert!(matches!(outs.last(), Some(Out::Up { restore: Some(r), .. }) if r == "brush"));
}

#[test]
fn a_finger_beside_a_pen_is_a_palm_and_is_ignored() {
    let mut p = input();
    p.push_sample(pen_at(1.0, 1.0, 0.0, false));
    let touch = |phase| egui::Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(1), phase, pos: egui::pos2(300.0, 300.0), force: None };
    let mut raw = egui::RawInput::default();
    raw.events = vec![touch(egui::TouchPhase::Start), touch(egui::TouchPhase::End)];
    p.raw_input_hook(&raw);
    p.take_frame(clock());
    assert!(p.frame().raw.iter().all(|s| s.source != Source::Touch));
    assert_eq!(p.frame().touches, 0);
    // With palm rejection off, the finger counts.
    p.settings.touch.palm_rejection = false;
    p.push_sample(pen_at(1.0, 1.0, 0.0, false));
    p.raw_input_hook(&raw);
    p.take_frame(clock());
    assert!(p.frame().raw.iter().any(|s| s.source == Source::Touch));
}

#[test]
fn what_the_numbers_say_about_a_burst_of_samples() {
    let mut p = input();
    for i in 0..200 {
        let mut s = pen_at(i as f32, 0.0, 0.5, true);
        s.arrived = clock();
        p.push_sample(s);
    }
    std::thread::sleep(std::time::Duration::from_millis(3));
    p.take_frame(clock());
    assert_eq!(p.meter.samples, 200);
    assert_eq!(p.meter.per_frame(), (200, 200));
    // They waited in the queue about as long as the sleep, and no longer than a frame is allowed.
    assert!(p.meter.queue().median >= 0.002 && p.meter.queue().max < 0.5, "{:?}", p.meter.queue());
    assert!(p.meter.line(clock()).contains("samples/s"));
}

/// The report: a pen whose button the tablet sends as the middle mouse button picked a colour and panned at once. While a pen is near,
/// the middle button is the pen's (its button setting acts on it) and the canvas leaves it alone.
#[test]
fn a_pen_counts_as_near_for_half_a_second_after_it_was_seen() {
    use super::pen_near_at;
    assert!(!pen_near_at(None, 5.0), "no pen yet: the middle button pans");
    assert!(pen_near_at(Some(5.0), 5.0));
    assert!(pen_near_at(Some(5.0), 5.4), "between hover samples");
    assert!(!pen_near_at(Some(5.0), 6.0), "put down a second ago: the mouse's middle button pans again");
}
