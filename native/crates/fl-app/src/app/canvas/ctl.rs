//! The commands that move the view (`src/canvas/controller.ts`): set it, pan, zoom about a point, step, fit, centre, 100%.
//!
//! It holds the view and the canvas area's size, and answers with the new view; the document's size comes in as an argument,
//! so none of this needs a window or a store to be tested. The canvas keeps `ui.zoom`, `ui.panX` and `ui.panY` in the store.

use super::view::*;
use serde_json::Value;

/// The canvas area. `w` and `h` are in screen points. While the view is turned this is the turn box, a little bigger than the
/// window; `room` then has the window's own size and the angle, for fits (the box is centred on the window).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub w: f64,
    pub h: f64,
    pub dpr: f64,
    pub room: Option<TurnRoom>,
}

impl Default for Viewport {
    fn default() -> Self {
        Viewport { w: 900.0, h: 600.0, dpr: 1.0, room: None }
    }
}

/// What the view maths needs to know about the document.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DocSize {
    pub w: f64,
    pub h: f64,
    /// The smallest art pixel size of any pixel layer, or 0 when there are none.
    pub art_pixel: f64,
    /// The box round every artboard, measured from the open one's corner, when there are several (an automatic fit shows them all).
    pub all_boards: Option<Rect>,
}

impl DocSize {
    pub fn of(doc: &Value) -> DocSize {
        let num = |k: &str| doc.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        let mut px = 0.0f64;
        for l in doc.get("layers").and_then(Value::as_array).into_iter().flatten() {
            if l.get("kind").and_then(Value::as_str) == Some("pixel") {
                let ps = l.get("pixelSize").and_then(Value::as_f64).unwrap_or(1.0);
                px = if px != 0.0 { px.min(ps) } else { ps };
            }
        }
        DocSize { w: num("width"), h: num("height"), art_pixel: px, all_boards: super::boards::all_boards_rect(doc) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewCtl {
    pub view: View,
    pub vp: Viewport,
    auto_fit: bool,
    /// Tile mode is on: the page has a copy on every side, so the fit takes in all nine.
    pub tile: bool,
}

impl Default for ViewCtl {
    fn default() -> Self {
        ViewCtl { view: View { zoom: 1.0, pan_x: 0.0, pan_y: 0.0 }, vp: Viewport::default(), auto_fit: true, tile: false }
    }
}

impl ViewCtl {
    /// True while the view is just "fit to window" (so a window resize should refit it).
    pub fn is_auto_fit(&self) -> bool {
        self.auto_fit
    }

    /// Sets the view, wherever it is: you can pan as far as you like, and Fit (Ctrl+0) always brings the page back. `user` marks it as
    /// the person's own doing, which stops the view following window resizes. Returns whether the view changed.
    pub fn set_view(&mut self, v: View, user: bool) -> bool {
        if user {
            self.auto_fit = false;
        }
        if v == self.view || !(v.zoom.is_finite() && v.pan_x.is_finite() && v.pan_y.is_finite()) {
            return false;
        }
        self.view = v;
        true
    }

    pub fn pan_by(&mut self, dx: f64, dy: f64) -> bool {
        let v = self.view;
        self.set_view(View { zoom: v.zoom, pan_x: v.pan_x + dx, pan_y: v.pan_y + dy }, true)
    }

    /// Zooms to an exact level, keeping the screen point (default: the middle of the canvas) still.
    pub fn zoom_to(&mut self, zoom: f64, at: Option<(f64, f64)>) -> bool {
        let (sx, sy) = at.unwrap_or((self.vp.w / 2.0, self.vp.h / 2.0));
        let v = zoom_about(&self.view, clamp_zoom(zoom), sx, sy);
        self.set_view(v, true)
    }

    pub fn zoom_by(&mut self, factor: f64, at: Option<(f64, f64)>) -> bool {
        self.zoom_to(self.view.zoom * factor, at)
    }

    /// Next zoom step in (1) or out (-1).
    pub fn zoom_step(&mut self, dir: i32, at: Option<(f64, f64)>) -> bool {
        self.zoom_to(next_zoom_step(self.view.zoom, dir), at)
    }

    /// Zooms about a document point (for the Zoom tool's click).
    pub fn zoom_at_doc(&mut self, zoom: f64, doc_x: f64, doc_y: f64) -> bool {
        let v = self.view;
        self.zoom_to(zoom, Some((doc_x * v.zoom + v.pan_x, doc_y * v.zoom + v.pan_y)))
    }

    pub fn zoom_to_doc_rect(&mut self, r: &Rect) -> bool {
        let v = zoom_to_rect(r, self.vp.w, self.vp.h, 16.0);
        self.set_view(v, true)
    }

    /// Fit the whole stage in the window. `auto` is for a document opening or the window changing size (the several artboards
    /// fit is not here yet: the page is fitted).
    pub fn fit(&mut self, auto: bool, doc: &DocSize) -> bool {
        // An automatic fit (a drawing opening, the window changing size) shows every artboard when there are several; the Fit
        // command itself fits the open page. Tile mode fits all nine copies.
        let v = match (&doc.all_boards, auto && !self.tile) {
            (Some(all), true) => fit_rect_view(all, self.vp.w, self.vp.h, 48.0, super::boards::NAME_ROOM),
            _ if self.tile => {
                let v = fit_view(self.vp.w, self.vp.h, doc.w * 3.0, doc.h * 3.0, 48.0, doc.art_pixel, self.vp.room);
                View { zoom: v.zoom, pan_x: v.pan_x + doc.w * v.zoom, pan_y: v.pan_y + doc.h * v.zoom }
            }
            _ => fit_view(self.vp.w, self.vp.h, doc.w, doc.h, 48.0, doc.art_pixel, self.vp.room),
        };
        let changed = self.set_view(v, false);
        self.auto_fit = true;
        changed
    }

    /// The view of a drawing that was put away comes back as it was left. It keeps following the window's size only if it was the fitted one.
    pub fn restore(&mut self, v: View, doc: &DocSize) {
        let mut fitted = *self;
        fitted.fit(true, doc);
        let near = |a: f64, b: f64| (a - b).abs() < 0.5;
        let was_fit = (fitted.view.zoom - v.zoom).abs() < 1e-6 && near(fitted.view.pan_x, v.pan_x) && near(fitted.view.pan_y, v.pan_y);
        self.view = v;
        self.auto_fit = was_fit;
    }

    pub fn center(&mut self, doc: &DocSize) -> bool {
        let v = center_view(&self.view, self.vp.w, self.vp.h, doc.w, doc.h);
        self.set_view(v, true)
    }

    pub fn zoom100(&mut self, doc: &DocSize) -> bool {
        let v = center_view(&View { zoom: 1.0, pan_x: 0.0, pan_y: 0.0 }, self.vp.w, self.vp.h, doc.w, doc.h);
        self.set_view(v, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::canvas::testutil::*;

    #[test]
    fn replays_the_controller_goldens() {
        let scenarios = golden("controller");
        assert!(scenarios.len() >= 40);
        let mut steps = 0;
        for (i, sc) in scenarios.iter().enumerate() {
            let pixel_sizes: Vec<f64> = sc["pixelSizes"].as_array().unwrap().iter().map(n).collect();
            let art = pixel_sizes.iter().copied().fold(0.0f64, |m, p| if m != 0.0 { m.min(p) } else { p });
            let doc = DocSize { w: n(&sc["width"]), h: n(&sc["height"]), art_pixel: art, all_boards: None };
            let mut ctl = ViewCtl::default();
            ctl.fit(true, &doc);
            for (k, step) in sc["log"].as_array().unwrap().iter().enumerate() {
                let op = &step["op"];
                let at = format!("scenario {i} step {k} {}", op["kind"]);
                let at_pt = || match (op.get("sx"), op.get("sy")) {
                    (Some(sx), Some(sy)) => Some((n(sx), n(sy))),
                    _ => None,
                };
                match op["kind"].as_str().unwrap() {
                    "viewport" => {
                        let room = (!op["room"].is_null()).then(|| TurnRoom { w: n(&op["room"]["w"]), h: n(&op["room"]["h"]), angle: n(&op["room"]["angle"]) });
                        ctl.vp = Viewport { w: n(&op["w"]), h: n(&op["h"]), dpr: n(&op["dpr"]), room };
                        if ctl.is_auto_fit() {
                            ctl.fit(true, &doc);
                        }
                    }
                    "fit" => {
                        ctl.fit(false, &doc);
                    }
                    "fitAuto" => {
                        ctl.fit(true, &doc);
                    }
                    "zoom100" => {
                        ctl.zoom100(&doc);
                    }
                    "center" => {
                        ctl.center(&doc);
                    }
                    "zoomStep" => {
                        ctl.zoom_step(n(&op["dir"]) as i32, at_pt());
                    }
                    "zoomTo" => {
                        ctl.zoom_to(n(&op["zoom"]), None);
                    }
                    "zoomBy" => {
                        ctl.zoom_by(n(&op["factor"]), at_pt());
                    }
                    "panBy" => {
                        ctl.pan_by(n(&op["dx"]), n(&op["dy"]));
                    }
                    "setView" => {
                        let v = &op["v"];
                        ctl.set_view(View { zoom: n(&v["zoom"]), pan_x: n(&v["panX"]), pan_y: n(&v["panY"]) }, op["user"].as_bool().unwrap());
                    }
                    "zoomAtDoc" => {
                        ctl.zoom_at_doc(n(&op["zoom"]), n(&op["x"]), n(&op["y"]));
                    }
                    "zoomToDocRect" => {
                        let r = &op["r"];
                        ctl.zoom_to_doc_rect(&Rect { x: n(&r["x"]), y: n(&r["y"]), w: n(&r["w"]), h: n(&r["h"]) });
                    }
                    other => panic!("unknown op {other}"),
                }
                let want = &step["view"];
                assert_close(&at, ctl.view.zoom, n(&want["zoom"]), 1e-12);
                assert_close(&at, ctl.view.pan_x, n(&want["panX"]), 1e-9);
                assert_close(&at, ctl.view.pan_y, n(&want["panY"]), 1e-9);
                assert_eq!(ctl.is_auto_fit(), step["auto"].as_bool().unwrap(), "{at}");
                steps += 1;
            }
        }
        assert!(steps > 400, "{steps}");
    }
    fn doc_of(w: f64, h: f64) -> DocSize {
        DocSize { w, h, art_pixel: 0.0, all_boards: None }
    }

    #[test]
    fn you_can_pan_as_far_as_you_like() {
        // Zoomed right in on a small page, with other artboards far off to every side of it.
        let mut ctl = ViewCtl { vp: Viewport { w: 1000.0, h: 600.0, dpr: 1.0, room: None }, ..Default::default() };
        for (dx, dy) in [(90_000.0, 0.0), (-90_000.0, 0.0), (0.0, 90_000.0), (0.0, -90_000.0)] {
            ctl.set_view(View { zoom: 32.0, pan_x: 0.0, pan_y: 0.0 }, true);
            assert!(ctl.pan_by(dx, dy));
            assert_eq!((ctl.view.pan_x, ctl.view.pan_y), (dx, dy));
            // Zooming out there keeps the spot under the pointer where it is.
            ctl.zoom_by(0.5, Some((500.0, 300.0)));
            assert_eq!((ctl.view.pan_x, ctl.view.pan_y), (500.0 - (500.0 - dx) * 0.5, 300.0 - (300.0 - dy) * 0.5));
        }
        // Fit brings the page back, and a view that isn't a number is never taken.
        let doc = doc_of(16.0, 16.0);
        ctl.fit(false, &doc);
        let home = ctl.view;
        assert!(home.pan_x > 0.0 && home.pan_x < 1000.0);
        assert!(!ctl.set_view(View { zoom: f64::NAN, ..home }, true));
        assert_eq!(ctl.view, home);
    }

    #[test]
    fn a_drawing_brought_back_keeps_the_view_it_was_left_with() {
        let doc = doc_of(1280.0, 720.0);
        let mut ctl = ViewCtl { vp: Viewport { w: 1000.0, h: 600.0, dpr: 1.0, room: None }, ..Default::default() };
        ctl.fit(true, &doc);
        // Zoomed in by hand and put aside: it comes back there, and a window resize no longer refits it.
        let mine = View { zoom: 3.0, pan_x: -200.0, pan_y: -90.0 };
        ctl.fit(true, &doc);
        ctl.restore(mine, &doc);
        assert_eq!(ctl.view, mine);
        assert!(!ctl.is_auto_fit());
    }

    #[test]
    fn a_fitted_drawing_brought_back_is_still_fitted_so_it_follows_the_window() {
        let doc = doc_of(1280.0, 720.0);
        let mut ctl = ViewCtl { vp: Viewport { w: 1000.0, h: 600.0, dpr: 1.0, room: None }, ..Default::default() };
        ctl.fit(true, &doc);
        let fitted = ctl.view;
        ctl.zoom_to(5.0, None);
        ctl.restore(fitted, &doc);
        assert_eq!(ctl.view, fitted);
        assert!(ctl.is_auto_fit());
    }
}
