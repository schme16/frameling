//! The maths of the viewport (`src/canvas/view.ts`), kept apart from the window so it can be tested.
//!
//! A view is a zoom (screen pixels per document pixel, 1 = 100%) and a pan (where the stage's top-left corner sits, in
//! screen pixels from the top-left of the canvas area).

use super::turn::turned_size;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct View {
    pub zoom: f64,
    pub pan_x: f64,
    pub pan_y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// When the view is turned: the real window size, and the angle, so a fit leaves room for the page after the turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurnRoom {
    pub w: f64,
    pub h: f64,
    pub angle: f64,
}

pub const MIN_ZOOM: f64 = 0.05;
pub const MAX_ZOOM: f64 = 64.0;

/// The zoom levels Zoom in and Zoom out step through.
pub const ZOOM_STEPS: [f64; 21] = [0.05, 0.1, 0.125, 0.167, 0.25, 0.333, 0.5, 0.667, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0];

/// JavaScript's `Math.round`: halves go up, whatever the sign.
pub fn js_round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

pub fn clamp_zoom(z: f64) -> f64 {
    if !z.is_finite() {
        return 1.0;
    }
    z.max(MIN_ZOOM).min(MAX_ZOOM)
}

/// Screen position (inside the canvas area) to document position.
pub fn screen_to_doc(v: &View, sx: f64, sy: f64) -> Pt {
    Pt { x: (sx - v.pan_x) / v.zoom, y: (sy - v.pan_y) / v.zoom }
}

/// Document position to screen position (inside the canvas area).
pub fn doc_to_screen(v: &View, x: f64, y: f64) -> Pt {
    Pt { x: x * v.zoom + v.pan_x, y: y * v.zoom + v.pan_y }
}

/// Changes the zoom so the document point under the screen point (sx, sy) stays exactly where it is.
pub fn zoom_about(v: &View, zoom: f64, sx: f64, sy: f64) -> View {
    let z = clamp_zoom(zoom);
    let d = screen_to_doc(v, sx, sy);
    View { zoom: z, pan_x: sx - d.x * z, pan_y: sy - d.y * z }
}

/// The next zoom step in (`dir` 1) or out (`dir` -1) from the current zoom.
pub fn next_zoom_step(zoom: f64, dir: i32) -> f64 {
    let eps = 1e-3;
    if dir > 0 {
        for s in ZOOM_STEPS {
            if s > zoom * (1.0 + eps) {
                return s;
            }
        }
        return MAX_ZOOM;
    }
    for s in ZOOM_STEPS.iter().rev() {
        if *s < zoom * (1.0 - eps) {
            return *s;
        }
    }
    MIN_ZOOM
}

/// The view that shows the whole stage, centred, with some breathing room. For pixel art pass the art pixel size (document
/// pixels per art pixel; 0 for none) as `whole_px`: the zoom is rounded down so each art pixel is a whole number of screen
/// pixels, which keeps every pixel the same size.
pub fn fit_view(vw: f64, vh: f64, dw: f64, dh: f64, padding: f64, whole_px: f64, room: Option<TurnRoom>) -> View {
    let r = room.unwrap_or(TurnRoom { w: vw, h: vh, angle: 0.0 });
    // A small window gives up less of itself as margin (a tenth, up to the usual 48), so the page is not shrunk to a speck.
    let pad = padding.min(8.0f64.max(js_round(r.w.min(r.h) * 0.1)));
    let avail_w = 16.0f64.max(r.w - pad * 2.0);
    let avail_h = 16.0f64.max(r.h - pad * 2.0);
    let t = turned_size(1.0f64.max(dw), 1.0f64.max(dh), r.angle);
    let mut zoom = clamp_zoom((avail_w / t.0).min(avail_h / t.1));
    let px = whole_px;
    if px > 0.0 && zoom * px >= 1.0 {
        zoom = (zoom * px + 1e-6).floor() / px;
    }
    center_view(&View { zoom, pan_x: 0.0, pan_y: 0.0 }, vw, vh, dw, dh)
}

/// The view that shows a box of the document whole, centred, with margins. `above` is room in screen pixels kept over the
/// box (for the names written above artboards). The zoom is not rounded: this is for several boards at once.
pub fn fit_rect_view(r: &Rect, vw: f64, vh: f64, padding: f64, above: f64) -> View {
    let avail_w = 16.0f64.max(vw - padding * 2.0);
    let avail_h = 16.0f64.max(vh - padding * 2.0 - above);
    let zoom = clamp_zoom((avail_w / 1.0f64.max(r.w)).min(avail_h / 1.0f64.max(r.h)));
    View { zoom, pan_x: vw / 2.0 - (r.x + r.w / 2.0) * zoom, pan_y: (vh + above) / 2.0 - (r.y + r.h / 2.0) * zoom }
}

/// The same zoom, with the stage centred in the canvas area.
pub fn center_view(v: &View, vw: f64, vh: f64, dw: f64, dh: f64) -> View {
    View { zoom: v.zoom, pan_x: (vw - dw * v.zoom) / 2.0, pan_y: (vh - dh * v.zoom) / 2.0 }
}

/// The view that fills the canvas area with a box of the document (for the Zoom tool's drag-a-box).
pub fn zoom_to_rect(r: &Rect, vw: f64, vh: f64, padding: f64) -> View {
    let zoom = clamp_zoom((16.0f64.max(vw - padding * 2.0) / 1.0f64.max(r.w)).min(16.0f64.max(vh - padding * 2.0) / 1.0f64.max(r.h)));
    View { zoom, pan_x: vw / 2.0 - (r.x + r.w / 2.0) * zoom, pan_y: vh / 2.0 - (r.y + r.h / 2.0) * zoom }
}

/// Keeps a little of the stage in sight, so it can't be panned off into the void.
pub fn clamp_pan(v: &View, vw: f64, vh: f64, dw: f64, dh: f64, keep: f64) -> View {
    let w = dw * v.zoom;
    let h = dh * v.zoom;
    let kx = keep.min(w).min(vw / 2.0);
    let ky = keep.min(h).min(vh / 2.0);
    View { zoom: v.zoom, pan_x: (vw - kx).min((kx - w).max(v.pan_x)), pan_y: (vh - ky).min((ky - h).max(v.pan_y)) }
}

/// How big a bite one wheel notch takes out of the zoom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomStep {
    Fine,
    Normal,
    Coarse,
}

impl ZoomStep {
    pub fn from_name(s: &str) -> ZoomStep {
        match s {
            "fine" => ZoomStep::Fine,
            "coarse" => ZoomStep::Coarse,
            _ => ZoomStep::Normal,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            ZoomStep::Fine => "fine",
            ZoomStep::Normal => "normal",
            ZoomStep::Coarse => "coarse",
        }
    }
    /// How much smaller or bigger a careful or a sweeping wheel step is than the usual one.
    pub fn scale(self) -> f64 {
        match self {
            ZoomStep::Fine => 0.4,
            ZoomStep::Normal => 1.0,
            ZoomStep::Coarse => 2.2,
        }
    }
}

/// How much one wheel unit zooms: a 100 pixel notch is about +25%. A pinch's units are tiny, so each counts for more.
pub const WHEEL_ZOOM_RATE: f64 = 0.0022;
/// What a notch says on the usual wheel. A wheel that says something else is scaled to this (see `wheel::NotchLearner`).
pub const USUAL_NOTCH_PX: f64 = 100.0;
pub const PINCH_ZOOM_RATE: f64 = 0.01;
/// The most one single wheel event may change the zoom by, either way (x1.8 in, or the same step out).
pub const MAX_WHEEL_EVENT_FACTOR: f64 = 1.8;

/// What an event says in pixels. Lines and pages are made into pixels; pixels are divided back down by the screen scaling.
pub fn wheel_pixels(delta_y: f64, delta_mode: u8, dpr: f64) -> f64 {
    match delta_mode {
        1 => delta_y * 16.0,
        2 => delta_y * 400.0,
        _ => delta_y / if dpr > 0.0 { dpr } else { 1.0 },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelKind {
    Wheel,
    Pinch,
}

/// Wheel zoom: how much one wheel event changes the zoom. A mouse wheel notch is about +25% whatever the screen scaling and
/// whatever the wheel calls a notch (`notch` is how many pixels this wheel says for one). A pinch keeps its own size. `speed`
/// is the person's own multiplier. One event never changes the zoom by more than `MAX_WHEEL_EVENT_FACTOR`.
pub fn wheel_zoom_factor(delta_y: f64, delta_mode: u8, step: ZoomStep, kind: WheelKind, dpr: f64, speed: f64, notch: f64) -> f64 {
    let px = wheel_pixels(delta_y, delta_mode, dpr);
    let unit = if notch > 0.0 { USUAL_NOTCH_PX / notch } else { 1.0 };
    let rate = if kind == WheelKind::Pinch { PINCH_ZOOM_RATE * speed } else { WHEEL_ZOOM_RATE * unit * step.scale() * speed };
    let f = (-px * rate).exp();
    f.max(1.0 / MAX_WHEEL_EVENT_FACTOR).min(MAX_WHEEL_EVENT_FACTOR)
}

/// Where the stage lands on the device-pixel canvas: whole pixels, so edges are crisp.
pub fn stage_device_rect(v: &View, dw: f64, dh: f64, dpr: f64) -> Rect {
    Rect { x: js_round(v.pan_x * dpr), y: js_round(v.pan_y * dpr), w: 1.0f64.max(js_round(dw * v.zoom * dpr)), h: 1.0f64.max(js_round(dh * v.zoom * dpr)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::canvas::testutil::*;
    use serde_json::Value;

    fn view_of(v: &Value) -> View {
        View { zoom: n(&v["zoom"]), pan_x: n(&v["panX"]), pan_y: n(&v["panY"]) }
    }
    fn rect_of(v: &Value) -> Rect {
        Rect { x: n(&v["x"]), y: n(&v["y"]), w: n(&v["w"]), h: n(&v["h"]) }
    }
    fn same_view(what: &str, got: View, want: &Value) {
        let w = view_of(want);
        assert_close(what, got.zoom, w.zoom, 1e-12);
        assert_close(what, got.pan_x, w.pan_x, 1e-9);
        assert_close(what, got.pan_y, w.pan_y, 1e-9);
    }

    #[test]
    fn matches_the_view_goldens() {
        let mut count = 0;
        for (i, c) in golden("view").iter().enumerate() {
            let out = &c["out"];
            let at = format!("view case {i} {}", c["fn"]);
            match c["fn"].as_str().unwrap() {
                "clampZoom" => assert_eq!(clamp_zoom(n(&c["z"])), n(out), "{at}"),
                "nextZoomStep" => assert_eq!(next_zoom_step(n(&c["zoom"]), n(&c["dir"]) as i32), n(out), "{at}"),
                "wheelPixels" => assert_eq!(wheel_pixels(n(&c["deltaY"]), n(&c["deltaMode"]) as u8, n(&c["dpr"])), n(out), "{at}"),
                "wheelZoomFactor" => {
                    let kind = if c["kind"] == "pinch" { WheelKind::Pinch } else { WheelKind::Wheel };
                    let got = wheel_zoom_factor(n(&c["deltaY"]), n(&c["deltaMode"]) as u8, ZoomStep::from_name(c["step"].as_str().unwrap()), kind, n(&c["dpr"]), n(&c["speed"]), n(&c["notch"]));
                    assert_close(&at, got, n(out), 1e-12);
                }
                "screenToDoc" => {
                    let p = screen_to_doc(&view_of(&c["v"]), n(&c["sx"]), n(&c["sy"]));
                    assert_eq!((p.x, p.y), (n(&out["x"]), n(&out["y"])), "{at}");
                }
                "docToScreen" => {
                    let p = doc_to_screen(&view_of(&c["v"]), n(&c["x"]), n(&c["y"]));
                    assert_eq!((p.x, p.y), (n(&out["x"]), n(&out["y"])), "{at}");
                }
                "zoomAbout" => same_view(&at, zoom_about(&view_of(&c["v"]), n(&c["zoom"]), n(&c["sx"]), n(&c["sy"])), out),
                "centerView" => same_view(&at, center_view(&view_of(&c["v"]), n(&c["vw"]), n(&c["vh"]), n(&c["dw"]), n(&c["dh"])), out),
                "clampPan" => same_view(&at, clamp_pan(&view_of(&c["v"]), n(&c["vw"]), n(&c["vh"]), n(&c["dw"]), n(&c["dh"]), n(&c["keep"])), out),
                "stageDeviceRect" => {
                    let r = stage_device_rect(&view_of(&c["v"]), n(&c["dw"]), n(&c["dh"]), n(&c["dpr"]));
                    assert_eq!(r, rect_of(out), "{at}");
                }
                "fitView" => {
                    let whole = match &c["whole"] {
                        Value::Bool(true) => 1.0,
                        Value::Bool(false) => 0.0,
                        x => n(x),
                    };
                    let room = (!c["room"].is_null()).then(|| TurnRoom { w: n(&c["room"]["w"]), h: n(&c["room"]["h"]), angle: n(&c["room"]["angle"]) });
                    let got = fit_view(n(&c["vw"]), n(&c["vh"]), n(&c["dw"]), n(&c["dh"]), n(&c["padding"]), whole, room);
                    same_view(&at, got, out);
                }
                "zoomToRect" => same_view(&at, zoom_to_rect(&rect_of(&c["r"]), n(&c["vw"]), n(&c["vh"]), n(&c["padding"])), out),
                other => panic!("an unknown function in the view goldens: {other}"),
            }
            count += 1;
        }
        assert!(count > 500, "the view goldens are there ({count})");
        for (i, c) in golden("view-rect").iter().enumerate() {
            same_view(&format!("fitRectView {i}"), fit_rect_view(&rect_of(&c["r"]), n(&c["vw"]), n(&c["vh"]), n(&c["padding"]), n(&c["above"])), &c["out"]);
        }
    }

    #[test]
    fn js_round_rounds_halves_up() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(-0.4), -0.0);
        assert_eq!(js_round(0.49999999999999994), 0.0);
    }
}
