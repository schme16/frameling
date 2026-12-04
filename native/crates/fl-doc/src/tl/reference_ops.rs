//! Reference pictures: where one sits on the page, and which picture shows on which frames (`src/reference/model.ts` and `ops.ts`). Fit,
//! fill and put back to its own size are one undo step each, called "Fit reference to the page", "Fill the page with the reference" and
//! "Reset reference picture"; a picture from a frame on is "Picture from frame N" and taking it away "Remove picture at frame N". Held to
//! `goldens/timeline-edit` (`script-reference-*`).

use serde_json::{json, Value};

use super::ops::Ops;
use crate::doc::find_layer;
use crate::jv::{f, has, list, num, s_or_empty};

pub const MIN_SCALE: f64 = 0.01;
pub const MAX_SCALE: f64 = 100.0;

fn clamp_scale(k: f64) -> f64 {
    k.clamp(MIN_SCALE, MAX_SCALE)
}

/// `fitPlacement`: as big as it can go without cropping, in the middle of the stage: `(x, y, scale)`.
pub fn fit_placement(pic: (f64, f64), stage: (f64, f64)) -> (f64, f64, f64) {
    let k = (stage.0 / pic.0.max(1.0)).min(stage.1 / pic.1.max(1.0));
    (stage.0 / 2.0, stage.1 / 2.0, clamp_scale(k))
}

/// `fillPlacement`: fills the stage, cropping what is left over.
pub fn fill_placement(pic: (f64, f64), stage: (f64, f64)) -> (f64, f64, f64) {
    let k = (stage.0 / pic.0.max(1.0)).max(stage.1 / pic.1.max(1.0));
    (stage.0 / 2.0, stage.1 / 2.0, clamp_scale(k))
}

/// `normaliseTurn`: a turn kept between -180 and 180, with no negative zero.
pub fn normalise_turn(t: f64) -> f64 {
    let mut r = ((((t + 180.0) % 360.0) + 360.0) % 360.0) - 180.0;
    if r == -180.0 && t > 0.0 {
        r = 180.0;
    }
    if r == 0.0 { 0.0 } else { fl_geom::js::round(r * 1000.0) / 1000.0 }
}

/// A change to where a picture sits: the numbers given are set (a scale of 0 or less is refused), the others stay.
#[derive(Clone, Copy, Debug, Default)]
pub struct Placement {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub scale: Option<f64>,
    pub turn: Option<f64>,
}

/// `withPlacement`: the layer's picture with the change made.
pub fn with_placement(lp: &Value, change: Placement) -> Value {
    let mut next = lp.clone();
    let set = |next: &mut Value, k: &str, v: f64| next[k] = num(v);
    if let Some(x) = change.x.filter(|v| v.is_finite()) {
        set(&mut next, "x", x);
    }
    if let Some(y) = change.y.filter(|v| v.is_finite()) {
        set(&mut next, "y", y);
    }
    if let Some(k) = change.scale.filter(|v| v.is_finite() && *v > 0.0) {
        set(&mut next, "scale", clamp_scale(k));
    }
    if let Some(t) = change.turn.filter(|v| v.is_finite()) {
        let t = normalise_turn(t);
        if t != 0.0 {
            set(&mut next, "turn", t);
        } else if let Value::Object(o) = &mut next {
            o.shift_remove("turn");
        }
    }
    next
}

/// `putShot`: puts a picture on `frame` and from there on (until the next shot). A shot before it that was set to run past this frame is
/// cut short, and one that starts exactly here is replaced. A new list in order.
pub fn put_shot(shots: &[Value], frame: f64, picture: &str, length: Option<f64>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for sh in shots {
        if f(sh, "start") == frame {
            continue;
        }
        if f(sh, "start") < frame && sh.get("length").is_some_and(|l| !l.is_null()) && f(sh, "start") + f(sh, "length") > frame {
            let mut cut = sh.clone();
            cut["length"] = num(frame - f(sh, "start"));
            out.push(cut);
        } else {
            out.push(sh.clone());
        }
    }
    let mut shot = json!({"picture": picture, "start": num(frame)});
    if let Some(l) = length {
        shot["length"] = num(l);
    }
    out.push(shot);
    out.sort_by(|a, b| f(a, "start").partial_cmp(&f(b, "start")).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// `dropShot`: takes away the shot that starts on `frame`, so the one before it holds on (or the frame goes empty).
pub fn drop_shot(shots: &[Value], frame: f64) -> Vec<Value> {
    shots.iter().filter(|sh| f(sh, "start") != frame).cloned().collect()
}

/// `referenceLayerToEdit`: the active layer if it has a picture, else the first layer that does (from the top).
pub fn reference_layer_to_edit<'a>(doc: &'a Value, active: Option<&str>) -> Option<&'a Value> {
    match find_layer(doc, active) {
        Some(l) if l.get("picture").is_some_and(|p| !p.is_null()) => Some(l),
        _ => list(doc, "layers").iter().rev().find(|l| l.get("picture").is_some_and(|p| !p.is_null())),
    }
}

/// Does any layer hold a picture (`anyPicture`)?
pub fn any_picture(doc: &Value) -> bool {
    list(doc, "layers").iter().any(|l| l.get("picture").is_some_and(|p| !p.is_null()))
}

/// The picture a layer holds first (for fitting and the layer's size): its first shot's, as `(width, height)`.
fn first_picture_size(doc: &Value, layer: &Value) -> Option<(f64, f64)> {
    let first = list(layer.get("picture")?, "shots").first()?;
    let pic = list(doc, "pictures").iter().find(|p| s_or_empty(p, "id") == s_or_empty(first, "picture"))?;
    Some((f(pic, "width"), f(pic, "height")))
}

/// The layer's index when it holds a picture.
fn picture_layer(doc: &Value, id: &str) -> Option<usize> {
    list(doc, "layers").iter().position(|l| s_or_empty(l, "id") == id && l.get("picture").is_some_and(|p| !p.is_null()))
}

impl<'a> Ops<'a> {
    /// `fitPicture`: fits the picture in the page, or fills the page with it (turn goes back to none). One undo step.
    pub fn fit_picture(&mut self, layer_id: &str, fill: bool) {
        let Some(li) = picture_layer(self.store.doc(), layer_id) else { return };
        let doc = self.store.doc();
        let Some(pic) = first_picture_size(doc, &list(doc, "layers")[li]) else { return };
        let stage = (f(doc, "width"), f(doc, "height"));
        let (x, y, scale) = if fill { fill_placement(pic, stage) } else { fit_placement(pic, stage) };
        let next = with_placement(&list(doc, "layers")[li]["picture"], Placement { x: Some(x), y: Some(y), scale: Some(scale), turn: Some(0.0) });
        let label = if fill { "Fill the page with the reference" } else { "Fit reference to the page" };
        self.plain(label, None, move |d, _| {
            if let Some(slot) = d.at(&crate::path!["layers", li, "picture"]) {
                *slot = next;
            }
        });
    }

    /// `resetPicture`: back to its own size, in the middle of the page, not turned. One undo step.
    pub fn reset_picture(&mut self, layer_id: &str) {
        let Some(li) = picture_layer(self.store.doc(), layer_id) else { return };
        let doc = self.store.doc();
        let next = with_placement(&list(doc, "layers")[li]["picture"], Placement { x: Some(f(doc, "width") / 2.0), y: Some(f(doc, "height") / 2.0), scale: Some(1.0), turn: Some(0.0) });
        self.plain("Reset reference picture", None, move |d, _| {
            if let Some(slot) = d.at(&crate::path!["layers", li, "picture"]) {
                *slot = next;
            }
        });
    }

    /// `removePictureFrom`: takes the picture that starts on `frame` away again, so the one before it holds on. The last one can't be
    /// taken away: remove the layer. False when there was nothing to take away.
    pub fn remove_picture_from(&mut self, layer_id: &str, frame: f64) -> bool {
        let Some(li) = picture_layer(self.store.doc(), layer_id) else { return false };
        let shots: Vec<Value> = list(&list(self.store.doc(), "layers")[li]["picture"], "shots").to_vec();
        if shots.len() < 2 || !shots.iter().any(|sh| f(sh, "start") == frame) {
            return false;
        }
        let kept = drop_shot(&shots, frame);
        self.plain(&format!("Remove picture at frame {}", frame + 1.0), None, move |d, _| {
            if let Some(slot) = d.at(&crate::path!["layers", li, "picture", "shots"]) {
                *slot = Value::Array(kept);
            }
        });
        true
    }

    /// `showPictureFrom`: from `frame` on, the layer shows this picture instead (a picture for each of a few frames). `entry` is the
    /// picture's record; it goes in the document's list when `is_new`. One undo step.
    pub fn show_picture_from(&mut self, layer_id: &str, frame: f64, entry: Value, is_new: bool) -> bool {
        let Some(li) = picture_layer(self.store.doc(), layer_id) else { return false };
        let shots: Vec<Value> = list(&list(self.store.doc(), "layers")[li]["picture"], "shots").to_vec();
        let id = s_or_empty(&entry, "id").to_string();
        let put = put_shot(&shots, frame, &id, None);
        let have_list = self.store.doc().get("pictures").is_some_and(|p| p.is_array());
        self.plain(&format!("Picture from frame {}", frame + 1.0), None, move |d, _| {
            if is_new {
                if !have_list {
                    d.set(&crate::path!(), "pictures", json!([]));
                }
                if !list(d.doc(), "pictures").iter().any(|p| s_or_empty(p, "id") == id) {
                    d.append(&crate::path!["pictures"], entry);
                }
            }
            if let Some(slot) = d.at(&crate::path!["layers", li, "picture", "shots"]) {
                *slot = Value::Array(put);
            }
        });
        true
    }

    /// The Show or hide the reference pictures command: if any picture layer shows, hide them all; else show them all. Each layer is
    /// shown or hidden the way the eye does it, so it is a step per layer, as today's.
    pub fn toggle_reference_pictures(&mut self) {
        let ids: Vec<(String, bool)> = list(self.store.doc(), "layers").iter().filter(|l| l.get("picture").is_some_and(|p| !p.is_null())).map(|l| (s_or_empty(l, "id").to_string(), has(l, "visible"))).collect();
        let hide = ids.iter().any(|(_, v)| *v);
        for (id, visible) in ids {
            if visible == hide {
                self.set_layer_visible(&id, !hide);
            }
        }
    }
}

// ---------------------------------------------------------------- moving, sizing and turning with the mouse

/// `shotAt`: the shot that shows on `frame`, if any.
pub fn shot_at(lp: &Value, frame: f64) -> Option<&Value> {
    let mut hit = None;
    for s in list(lp, "shots") {
        if f(s, "start") > frame {
            break;
        }
        hit = Some(s);
    }
    hit.filter(|h| h.get("length").and_then(Value::as_f64).is_none_or(|len| frame < f(h, "start") + len))
}

/// `pictureAt`: the picture a layer shows on `frame`.
pub fn picture_at<'a>(doc: &'a Value, layer: &Value, frame: f64) -> Option<&'a Value> {
    let shot = shot_at(layer.get("picture")?, frame)?;
    list(doc, "pictures").iter().find(|p| s_or_empty(p, "id") == s_or_empty(shot, "picture"))
}

/// Where a picture sits: its middle, its size as a multiple of its own, and how far it is turned (degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub turn: f64,
}

pub fn spot_of(lp: &Value) -> Spot {
    Spot { x: f(lp, "x"), y: f(lp, "y"), scale: crate::jv::f_or(lp, "scale", 1.0), turn: f(lp, "turn") }
}

type Pt = (f64, f64);

/// `cornersOf`: the picture's four corners on the stage (top left, top right, bottom right, bottom left), turned as it is.
pub fn corners_of(lp: Spot, pic: (f64, f64)) -> [Pt; 4] {
    let (hw, hh) = (pic.0 * lp.scale / 2.0, pic.1 * lp.scale / 2.0);
    let a = lp.turn.to_radians();
    let (c, s) = (a.cos(), a.sin());
    let at = |dx: f64, dy: f64| (lp.x + dx * c - dy * s, lp.y + dx * s + dy * c);
    [at(-hw, -hh), at(hw, -hh), at(hw, hh), at(-hw, hh)]
}

/// `hits`: whether a stage point is on the picture.
pub fn hits(lp: Spot, pic: (f64, f64), p: Pt) -> bool {
    let a = (-lp.turn).to_radians();
    let (dx, dy) = (p.0 - lp.x, p.1 - lp.y);
    let (lx, ly) = (dx * a.cos() - dy * a.sin(), dx * a.sin() + dy * a.cos());
    lx.abs() <= pic.0 * lp.scale / 2.0 && ly.abs() <= pic.1 * lp.scale / 2.0
}

/// `scaleByDrag`: dragging a corner. The picture grows or shrinks about its middle by how much closer or further the pointer is than
/// where it was picked up.
pub fn scale_by_drag(lp: Spot, grab: Pt, now: Pt) -> f64 {
    let d0 = (grab.0 - lp.x).hypot(grab.1 - lp.y);
    let d1 = (now.0 - lp.x).hypot(now.1 - lp.y);
    if d0 < 1e-6 {
        return lp.scale;
    }
    clamp_scale(lp.scale * (d1 / d0))
}

/// `turnByDrag`: the angle the pointer has swept about the middle. With `snap` it lands on whole steps (15 degrees).
pub fn turn_by_drag(lp: Spot, grab: Pt, now: Pt, snap: bool) -> f64 {
    let a0 = (grab.1 - lp.y).atan2(grab.0 - lp.x);
    let a1 = (now.1 - lp.y).atan2(now.0 - lp.x);
    let mut t = lp.turn + (a1 - a0) * 180.0 / std::f64::consts::PI;
    if snap {
        t = fl_geom::js::round(t / 15.0) * 15.0;
    }
    normalise_turn(t)
}

impl<'a> Ops<'a> {
    /// `setPlacement`: moves, sizes or turns the picture. Dragging passes a `coalesce` key so a whole drag is one undo step.
    pub fn set_placement(&mut self, layer_id: &str, change: Placement, coalesce: Option<String>) {
        let Some(li) = picture_layer(self.store.doc(), layer_id) else { return };
        let next = with_placement(&list(self.store.doc(), "layers")[li]["picture"], change);
        self.plain("Move reference picture", coalesce, move |d, _| {
            if let Some(slot) = d.at(&crate::path!["layers", li, "picture"]) {
                *slot = next;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_it_all_and_fill_covers_the_page() {
        assert_eq!(fit_placement((400.0, 200.0), (200.0, 200.0)), (100.0, 100.0, 0.5));
        assert_eq!(fill_placement((400.0, 200.0), (200.0, 200.0)), (100.0, 100.0, 1.0));
        assert_eq!(fit_placement((1.0, 1.0), (1000000.0, 1.0)).2, 1.0);
        assert_eq!(fit_placement((1.0, 1.0), (1000000.0, 1000000.0)).2, MAX_SCALE);
    }

    #[test]
    fn turns_stay_between_a_half_turn_either_way() {
        assert_eq!(normalise_turn(190.0), -170.0);
        assert_eq!(normalise_turn(360.0), 0.0);
        assert_eq!(normalise_turn(180.0), 180.0);
        assert_eq!(normalise_turn(-180.0), -180.0);
    }

    #[test]
    fn a_shot_set_on_a_frame_cuts_short_the_one_before() {
        let shots = vec![json!({"picture": "a", "start": 0, "length": 10})];
        let put = put_shot(&shots, 4.0, "b", None);
        assert_eq!(put, vec![json!({"picture": "a", "start": 0, "length": 4}), json!({"picture": "b", "start": 4})]);
        assert_eq!(drop_shot(&put, 4.0), vec![json!({"picture": "a", "start": 0, "length": 4})]);
    }

    #[test]
    fn the_shot_showing_on_a_frame_and_its_picture() {
        let lp = json!({"shots": [{"picture": "a", "start": 0, "length": 3}, {"picture": "b", "start": 5}]});
        assert_eq!(shot_at(&lp, 2.0).unwrap()["picture"], "a");
        assert!(shot_at(&lp, 3.0).is_none(), "the first one ran out and the next has not begun");
        assert_eq!(shot_at(&lp, 9.0).unwrap()["picture"], "b");
        let doc = json!({"pictures": [{"id": "b", "width": 40, "height": 20}]});
        let layer = json!({"picture": lp});
        assert_eq!(picture_at(&doc, &layer, 6.0).unwrap()["width"], 40);
        assert!(picture_at(&doc, &layer, 1.0).is_none());
    }

    #[test]
    fn corners_follow_the_turn_and_hits_agree_with_them() {
        let lp = Spot { x: 100.0, y: 50.0, scale: 2.0, turn: 90.0 };
        let c = corners_of(lp, (40.0, 20.0));
        // Half the picture is 40 across and 20 down; a quarter turn swaps them.
        assert!((c[0].0 - 120.0).abs() < 1e-9 && (c[0].1 - 10.0).abs() < 1e-9, "{c:?}");
        assert!((c[2].0 - 80.0).abs() < 1e-9 && (c[2].1 - 90.0).abs() < 1e-9, "{c:?}");
        assert!(hits(lp, (40.0, 20.0), (100.0, 50.0)));
        assert!(hits(lp, (40.0, 20.0), (115.0, 85.0)));
        assert!(!hits(lp, (40.0, 20.0), (150.0, 50.0)));
    }

    #[test]
    fn dragging_a_corner_sizes_and_the_knob_turns() {
        let lp = Spot { x: 0.0, y: 0.0, scale: 1.0, turn: 0.0 };
        assert!((scale_by_drag(lp, (10.0, 0.0), (20.0, 0.0)) - 2.0).abs() < 1e-9);
        assert_eq!(scale_by_drag(lp, (0.0, 0.0), (20.0, 0.0)), 1.0);
        assert_eq!(scale_by_drag(lp, (10.0, 0.0), (1e9, 0.0)), MAX_SCALE);
        assert!((turn_by_drag(lp, (10.0, 0.0), (0.0, 10.0), false) - 90.0).abs() < 1e-9);
        assert_eq!(turn_by_drag(lp, (10.0, 0.0), (10.0, 3.0), true), 15.0);
        assert_eq!(turn_by_drag(Spot { turn: 170.0, ..lp }, (10.0, 0.0), (0.0, 10.0), false), -100.0);
    }

    #[test]
    fn a_whole_drag_is_one_undo_step_named_move_reference_picture() {
        use crate::store::Store;
        use crate::tl::ops::Behave;
        let doc = json!({"id": "d", "width": 100, "height": 100, "length": 4, "pictures": [{"id": "p", "width": 10, "height": 10}], "drawings": {}, "layers": [{"id": "L", "name": "Ref", "kind": "vector", "visible": true, "opacity": 1, "cels": [], "picture": {"x": 50, "y": 50, "scale": 1, "shots": [{"picture": "p", "start": 0}]}}]});
        let mut s = Store::new(doc);
        for x in [52.0, 55.0, 60.0] {
            Ops::new(&mut s, Behave::default()).set_placement("L", Placement { x: Some(x), ..Default::default() }, Some("reference-drag:L".into()));
        }
        assert_eq!(s.doc()["layers"][0]["picture"]["x"], 60);
        assert_eq!(s.undo_label(), Some("Move reference picture"));
        s.undo();
        assert_eq!(s.doc()["layers"][0]["picture"]["x"], 50);
        assert!(!s.can_undo());
    }
}
