//! The colour boxes' gradients (`src/tools/gradient-wells.ts`, `wells.ts`): each box (colour A and colour B) holds a plain colour or a gradient,
//! a blend of two or more colours that is linear, radial, angular or a diamond. The box keeps the colours and the direction; a shape drawn with
//! it gets the gradient laid across its own size, and the box's plain colour always follows the gradient's first colour, so anything that only
//! understands one colour still gets a sensible one.
//!
//! Picked shapes come first: when they all hold the same gradient for the box in front, the panel shows that gradient and editing it changes
//! the shapes. Picking a shape never touches the box; an edit does (the box follows the gradient you last worked on, the same as a plain
//! colour: recolour a picked shape and the box takes that colour too). Picked shapes with different gradients show "these differ", with a way
//! to make them match. With no gradient on the selection the panel edits the box and pushes it onto the selection.
//!
//! The pure parts (laying a style on a box, what a set of shapes holds) are `fl_doc::gradient`, held to today's (`goldens/gradient-wells`).

use fl_doc::choices::Choices;
use fl_doc::gradient::{self as g, SharedColour, SharedPaint, Stop, Style};
use fl_doc::jv::{list, s};
use fl_doc::store::Store;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

use crate::app::draw::text_look;
use crate::app::draw::edit::{active_drawing, edit_active_drawing, EditCx, EditOpts};
use crate::app::shell::prefs::{config_dir, write_atomic};

/// The two boxes. The names are the old ones: `Stroke` is colour A (what the brush paints with, and the inside of a shape) and `Fill` is
/// colour B (the outline of a shape). Their ids "stroke" and "fill" are kept so saved settings still open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Well {
    Fill,
    Stroke,
}

impl Well {
    pub fn of(id: &str) -> Well {
        if id == "fill" { Well::Fill } else { Well::Stroke }
    }
    pub fn id(self) -> &'static str {
        if self == Well::Fill { "fill" } else { "stroke" }
    }
    fn at(self) -> usize {
        usize::from(self == Well::Stroke)
    }
    /// Colour A: it fills the inside of shapes and colours brush strokes, the bucket's pour and text. Colour B is the outline.
    pub fn is_a(self) -> bool {
        self == Well::Stroke
    }
    /// The part of a shape this box colours, in plain words.
    fn noun(self) -> &'static str {
        if self.is_a() { "fill" } else { "outline" }
    }
}

/// What the boxes hold between frames: a gradient each (or none), the stop the picker is changing, and the number of the gesture that
/// joins a run of changes into one undo step.
#[derive(Default, Clone, Debug)]
pub struct GradWells {
    pub fill: Option<Style>,
    pub stroke: Option<Style>,
    pub stop: [usize; 2],
    pub gesture: u64,
    /// Kept in the settings folder (the app's own boxes are; a test's are not).
    persist: bool,
}

pub type Handle = Rc<RefCell<GradWells>>;

fn file() -> Option<std::path::PathBuf> {
    config_dir().map(|d| d.join("gradient-wells.json"))
}

/// The boxes as they were left (kept so the next start has them too), each read as carefully as a file's gradient.
pub fn load() -> Handle {
    let saved = file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let mut w = GradWells { persist: true, ..Default::default() };
    if let Some(v) = saved {
        w.fill = v.get("fill").and_then(Style::from_json);
        w.stroke = v.get("stroke").and_then(Style::from_json);
    }
    Rc::new(RefCell::new(w))
}

impl GradWells {
    pub fn get(&self, w: Well) -> Option<&Style> {
        if w == Well::Fill { self.fill.as_ref() } else { self.stroke.as_ref() }
    }

    fn put(&mut self, w: Well, st: Option<Style>) {
        if w == Well::Fill { self.fill = st } else { self.stroke = st }
        self.save();
    }

    fn save(&self) {
        if !self.persist {
            return;
        }
        if let Some(p) = file() {
            let v = json!({"fill": self.fill.as_ref().map(Style::to_json), "stroke": self.stroke.as_ref().map(Style::to_json)});
            write_atomic(&p, v.to_string().as_bytes());
        }
    }

    /// One undo step per gesture: a drag, a run of picker moves, a key press. Each ends with this.
    pub fn end_gesture(&mut self) {
        self.gesture += 1;
    }

    /// X: the two boxes trade gradients (call before swapping the plain colours).
    pub fn swap(&mut self) {
        if self.fill.is_none() && self.stroke.is_none() {
            return;
        }
        std::mem::swap(&mut self.fill, &mut self.stroke);
        self.stop.swap(0, 1);
        self.save();
    }
}

/// What the panel shows for a box (`PaintView`).
#[derive(Clone, Debug, PartialEq)]
pub enum View {
    Box(Option<Style>),
    Selection { style: Style, bare: usize },
    Colour { color: String, bare: usize },
    Differ { count: usize, bare: usize },
    Colours { count: usize, bare: usize },
    Nothing { count: usize },
}

impl View {
    /// The gradient being edited for a box, or None for a plain colour (or a mix, which has no one gradient).
    pub fn style(&self) -> Option<&Style> {
        match self {
            View::Box(s) => s.as_ref(),
            View::Selection { style, .. } => Some(style),
            _ => None,
        }
    }

    /// Plain words about shapes with nothing on a side, for the panel (`bareWords`).
    pub fn bare_words(&self, w: Well) -> Option<String> {
        let noun = w.noun();
        let bare = match self {
            View::Nothing { count } => {
                return Some(if *count == 1 { format!("The picked shape has no {noun}. Click a colour to give it one.") } else { format!("None of the {count} picked shapes have a {noun}. Click a colour to give them one.") });
            }
            View::Box(_) => return None,
            View::Selection { bare, .. } | View::Colour { bare, .. } | View::Differ { bare, .. } | View::Colours { bare, .. } => *bare,
        };
        (bare > 0).then(|| if bare == 1 { format!("1 of the picked shapes has no {noun}, so it stays as it is.") } else { format!("{bare} of the picked shapes have no {noun}, so they stay as they are.") })
    }

    /// Which tile of Solid, Linear and so on is lit.
    pub fn kind(&self) -> &str {
        self.style().map_or("solid", |s| s.kind.as_str())
    }
}

/// What the gradient code needs to read and change the drawing.
pub struct Ctx<'a> {
    pub store: &'a mut Store,
    pub choices: &'a Choices,
    pub wells: &'a Handle,
    /// The Pixel workspace's boxes are on: they are plain colours, so none of this applies.
    pub pixel_wells: bool,
}

fn is_fill_or_path(sh: &Value) -> bool {
    matches!(s(sh, "type"), Some("fill") | Some("path"))
}

/// Does a text have an outline round its letters (its colour B)?
fn text_outlined(sh: &Value) -> bool {
    sh.get("outlineWidth").and_then(Value::as_f64).is_some_and(|w| w > 0.0)
}

/// Colour B on a text is its outline: a colour gives it one (2 px when it had none), and no colour takes it away.
pub fn set_text_outline(sh: &mut Value, c: Option<&str>) {
    match c {
        Some(c) => {
            if !text_outlined(sh) {
                sh["outlineWidth"] = json!(2);
            }
            sh["outlineColor"] = json!(c);
        }
        None => {
            if let Some(o) = sh.as_object_mut() {
                o.remove("outlineWidth");
            }
        }
    }
}

fn truthy_str(v: Option<&Value>) -> bool {
    v.and_then(Value::as_str).is_some_and(|t| !t.is_empty())
}

/// The plain colour a shape holds on one side, or None when it holds none there (`colourOf`).
/// The text among `ids` with only some of its words highlighted, and which.
fn highlighted_words(ids: &[String]) -> Option<(String, (usize, usize))> {
    ids.iter().find_map(|i| text_look::highlighted(Some(i)).map(|r| (i.clone(), r)))
}

/// Colours a text: only its highlighted words when `words` names it, else all of it, and then no word keeps a colour of its own.
fn recolour_text(sh: &mut Value, c: &str, words: &Option<(String, (usize, usize))>) {
    let range = words.as_ref().filter(|(i, _)| Some(i.as_str()) == s(sh, "id")).map(|w| w.1);
    fl_text::parts::change(sh, range, &fl_text::parts::Look { color: Some(c.to_string()), ..Default::default() });
}

fn colour_of(sh: &Value, w: Well) -> Option<String> {
    let t = s(sh, "type");
    // Words highlighted in a text show their own colour.
    if w.is_a() && t == Some("text") && text_look::highlighted(s(sh, "id")).is_some() {
        return text_look::shown(sh).0.color.or_else(|| s(sh, "color").map(String::from));
    }
    let col = if w.is_a() {
        match t {
            Some("path") => sh.get("fill").and_then(Value::as_str),
            Some("fill") | Some("text") | Some("stroke") => s(sh, "color"),
            _ => None,
        }
    } else {
        match t {
            Some("path") => sh.get("stroke").filter(|x| !x.is_null()).and_then(|x| x.get("color")).and_then(Value::as_str),
            Some("text") if text_outlined(sh) => s(sh, "outlineColor"),
            _ => None,
        }
    };
    col.map(String::from)
}

fn gradient_on<'a>(sh: &'a Value, w: Well) -> Option<&'a Value> {
    let key = match (s(sh, "type"), w) {
        (Some("fill"), _) => "gradient",
        (_, Well::Stroke) => "fillGradient",
        (_, Well::Fill) => "strokeGradient",
    };
    sh.get(key).filter(|x| !x.is_null())
}

impl Ctx<'_> {
    fn selected(&self) -> Vec<Value> {
        let ui = self.store.ui();
        if ui.selection.is_empty() {
            return Vec::new();
        }
        let Some(d) = active_drawing(self.store.doc(), ui.active_layer_id.as_deref(), ui.frame).filter(|d| s(d, "kind") == Some("vector")) else { return Vec::new() };
        let d = &*d;
        list(d, "shapes").iter().filter(|x| ui.selection.iter().any(|i| Some(i.as_str()) == s(x, "id"))).cloned().collect()
    }

    /// The selected shapes that can hold a paint on this side (a plain fill or outline counts: it just has no gradient).
    fn paint_targets(&self, w: Well) -> Vec<Value> {
        self.selected()
            .into_iter()
            .filter(|x| match s(x, "type") {
                Some("fill") => w.is_a(),
                Some("path") => if w.is_a() { truthy_str(x.get("fill")) } else { x.get("stroke").is_some_and(|k| !k.is_null()) },
                _ => false,
            })
            .collect()
    }

    /// The selected shapes that hold a plain colour on this side (a gradient shape counts by its first colour).
    fn colour_targets(&self, w: Well) -> Vec<Value> {
        if self.pixel_wells {
            return Vec::new();
        }
        self.selected().into_iter().filter(|x| colour_of(x, w).is_some()).collect()
    }

    /// Picked paths that hold nothing on this side. A shape that cannot hold the side at all (text has no outline) is not counted.
    fn bare_targets(&self, w: Well) -> Vec<Value> {
        if self.pixel_wells {
            return Vec::new();
        }
        self.selected()
            .into_iter()
            .filter(|x| match s(x, "type") {
                Some("path") => {
                    if w.is_a() {
                        !truthy_str(x.get("fill"))
                    } else {
                        x.get("stroke").is_none_or(Value::is_null)
                    }
                }
                Some("text") => !w.is_a() && !text_outlined(x),
                _ => false,
            })
            .collect()
    }

    /// The gradient in a box, or None when it holds a plain colour (or none).
    pub fn well_gradient(&self, w: Well) -> Option<Style> {
        let ui = self.store.ui();
        let on = if w == Well::Fill { ui.fill_color.as_deref().is_some_and(|c| !c.is_empty()) } else { ui.stroke_on };
        if !on {
            return None;
        }
        self.wells.borrow().get(w).cloned()
    }

    /// What the selection holds on one side.
    pub fn selection_paint(&self, w: Well) -> SharedPaint {
        let t = self.paint_targets(w);
        g::shared_paint(&t.iter().map(|x| gradient_on(x, w)).collect::<Vec<_>>())
    }

    /// Which paint the panel is showing for a box: the selection's gradient or colour, a mix, nothing at all, or the box's own (`paintView`).
    pub fn view(&self, w: Well) -> View {
        let shared = self.selection_paint(w);
        let col = match shared {
            SharedPaint::Same(_) | SharedPaint::Differ(_) => SharedColour::None,
            _ => g::shared_colour(&self.colour_targets(w).iter().filter_map(|x| colour_of(x, w)).collect::<Vec<_>>()),
        };
        let bare = self.bare_targets(w).len();
        match (shared, col) {
            (SharedPaint::Same(style), _) => View::Selection { style, bare },
            (SharedPaint::Differ(count), _) => View::Differ { count, bare },
            (_, SharedColour::Same(color)) => View::Colour { color, bare },
            (_, SharedColour::Differ(count)) => View::Colours { count, bare },
            _ if bare > 0 => View::Nothing { count: bare },
            _ => View::Box(self.well_gradient(w)),
        }
    }

    // ------------------------------------------------------------ changing the drawing

    fn edit_shapes(&mut self, label: &str, coalesce: String, f: impl FnOnce(&mut Vec<Value>) + 'static) -> bool {
        let mut tracing = None;
        let mut cx = EditCx { choices: self.choices, tracing: &mut tracing, answers: None };
        let r = edit_active_drawing(self.store, &mut cx, label, EditOpts { coalesce: Some(&coalesce), adds: false, pixel: false, tilemap: false }, move |d, t| {
            if let Some(Value::Array(shapes)) = d.at(&fl_doc::path!["drawings", &t.drawing_id, "shapes"]) {
                f(shapes);
            }
        });
        r.hint().is_none()
    }

    fn set_box_colour(&mut self, w: Well, c: &str) {
        self.store.set_ui_with(|ui| {
            if w == Well::Fill {
                ui.fill_color = Some(c.to_string());
            } else {
                ui.color = c.to_string();
                ui.stroke_on = true;
            }
        });
    }

    /// Recolours the selected shapes on the active drawing to match the boxes (one undo step per burst): the old plain recolour, for when
    /// a box's colour changed by anything other than a pick.
    pub fn apply_to_selection(&mut self, w: Well) {
        let ids: Vec<String> = self.selected().iter().filter_map(|x| s(x, "id").map(String::from)).collect();
        if ids.is_empty() || self.pixel_wells {
            return;
        }
        let ui = self.store.ui();
        let (b, a) = (fl_doc::colour::colour_b(ui), fl_doc::colour::colour_a(ui));
        let label = if w.is_a() { "Change colour A" } else { "Change colour B" };
        let key = format!("recolour-{}-{}", w.id(), self.wells.borrow().gesture);
        let words = highlighted_words(&ids);
        self.edit_shapes(label, key, move |shapes| {
            for sh in shapes.iter_mut().filter(|x| ids.iter().any(|i| Some(i.as_str()) == s(x, "id"))) {
                let t = s(sh, "type").map(String::from);
                if w.is_a() {
                    match (t.as_deref(), &a) {
                        (Some("text"), Some(c)) => recolour_text(sh, c, &words),
                        (Some("fill") | Some("stroke"), Some(c)) => sh["color"] = json!(c),
                        (Some("path"), f) => sh["fill"] = f.as_ref().map_or(Value::Null, |c| json!(c)),
                        _ => {}
                    }
                } else {
                    match (t.as_deref(), &b) {
                        (Some("text"), c) => set_text_outline(sh, c.as_deref()),
                        (Some("path"), None) => sh["stroke"] = Value::Null,
                        (Some("path"), Some(c)) => {
                            if sh.get("stroke").is_some_and(|k| !k.is_null()) {
                                sh["stroke"]["color"] = json!(c);
                            } else {
                                sh["stroke"] = json!({"color": c, "width": 2, "join": "round", "cap": "round"});
                            }
                        }
                        _ => {}
                    }
                }
            }
        });
    }

    /// Sets the colour of the box in front (`setActiveColor`): picked shapes that hold a plain colour on this side come first, then shapes
    /// with nothing there; otherwise the box changes and the selection takes it.
    pub fn set_active_colour(&mut self, c: &str) {
        // In the Pixel workspace the colour in front is always colour A here.
        let w = if self.pixel_wells { Well::Stroke } else { Well::of(&self.store.ui().active_well.clone()) };
        self.set_colour_in(w, c);
    }

    /// Sets the colour of one named box (the palette's "use as colour A / B" does this whichever box is in front); the picked shapes follow.
    pub fn set_colour_in(&mut self, w: Well, c: &str) {
        if self.pixel_wells {
            // Highlighted pixel words take the colour; the rest of the words keep theirs.
            if w.is_a() {
                let old = self.store.ui().color.clone();
                text_look::colour_pixel_words(&old, c);
            }
            self.set_box_colour(w, c);
            return;
        }
        match self.view(w) {
            View::Colour { .. } | View::Colours { .. } => return self.write_colour(w, c),
            View::Nothing { .. } => return self.give_bare(w, c, None),
            _ => {}
        }
        let changed = {
            let ui = self.store.ui();
            if w == Well::Fill { ui.fill_color.as_deref() != Some(c) } else { ui.color != c || !ui.stroke_on }
        };
        if !changed {
            return;
        }
        self.set_box_colour(w, c);
        self.apply_to_selection(w);
    }

    /// The box in front changed colour by something that set it directly (the eyedropper): the picked shapes take it, the way a pick does.
    /// `before` is what the box held, so a pick that changed nothing leaves the drawing alone.
    pub fn follow_box_change(&mut self, before: &str) {
        if self.pixel_wells {
            return;
        }
        let w = Well::of(&self.store.ui().active_well.clone());
        let Some(now) = fl_doc::colour::active_colour(self.store.ui()) else { return };
        if now == before {
            return;
        }
        if self.view(w).style().is_some() {
            return self.set_stop_colour(w, &now);
        }
        match self.view(w) {
            View::Colour { .. } | View::Colours { .. } => self.write_colour(w, &now),
            View::Nothing { .. } => self.give_bare(w, &now, None),
            _ => self.apply_to_selection(w),
        }
    }

    /// Gives the picked shapes this plain colour on one side, and the box too. Only the shapes that hold a colour there change. The box stops
    /// being a gradient, as the shapes have stopped being one.
    pub fn write_colour(&mut self, w: Well, c: &str) {
        let targets = self.colour_targets(w);
        if targets.is_empty() {
            return;
        }
        if self.wells.borrow().get(w).is_some() {
            self.wells.borrow_mut().put(w, None);
        }
        self.set_box_colour(w, c);
        let low = c.to_lowercase();
        let ids: Vec<String> = targets.iter().filter_map(|x| s(x, "id").map(String::from)).collect();
        let words = highlighted_words(&ids);
        // Highlighted words may be in several colours, so only a plain match means nothing to do.
        if words.is_none() && targets.iter().all(|x| colour_of(x, w).is_some_and(|k| k.to_lowercase() == low)) {
            return;
        }
        let (label, key) = (if w.is_a() { "Change colour A" } else { "Change colour B" }, format!("recolour-{}-{}", w.id(), self.wells.borrow().gesture));
        let c = c.to_string();
        self.edit_shapes(label, key, move |shapes| {
            for sh in shapes.iter_mut().filter(|x| ids.iter().any(|i| Some(i.as_str()) == s(x, "id"))) {
                match s(sh, "type") {
                    Some("path") => {
                        if w.is_a() {
                            sh["fill"] = json!(c);
                        } else if sh.get("stroke").is_some_and(|k| !k.is_null()) {
                            sh["stroke"]["color"] = json!(c);
                        }
                    }
                    Some("text") if !w.is_a() => set_text_outline(sh, Some(&c)),
                    Some("text") => recolour_text(sh, &c, &words),
                    Some("fill") | Some("stroke") => sh["color"] = json!(c),
                    _ => {}
                }
            }
        });
    }

    /// Picked shapes with nothing on this side take this colour there (a stroke-only line gets a fill), and the box follows the edit.
    pub fn give_bare(&mut self, w: Well, c: &str, coalesce: Option<String>) {
        let targets = self.bare_targets(w);
        if self.wells.borrow().get(w).is_some() {
            self.wells.borrow_mut().put(w, None);
        }
        self.set_box_colour(w, c);
        if targets.is_empty() {
            return;
        }
        let ids: Vec<String> = targets.iter().filter_map(|x| s(x, "id").map(String::from)).collect();
        let (label, key) = (if w.is_a() { "Change colour A" } else { "Change colour B" }, coalesce.unwrap_or_else(|| format!("recolour-{}-{}", w.id(), self.wells.borrow().gesture)));
        let c = c.to_string();
        self.edit_shapes(label, key, move |shapes| {
            for sh in shapes.iter_mut().filter(|x| matches!(s(x, "type"), Some("path" | "text")) && ids.iter().any(|i| Some(i.as_str()) == s(x, "id"))) {
                if s(sh, "type") == Some("text") {
                    set_text_outline(sh, Some(&c));
                } else if w.is_a() {
                    sh["fill"] = json!(c);
                } else {
                    sh["stroke"] = json!({"color": c, "width": 2, "join": "round", "cap": "round"});
                }
            }
        });
    }

    /// Picked shapes with different plain colours: give every one of them the first one's colour.
    pub fn match_colours(&mut self, w: Well) {
        if let Some(c) = self.colour_targets(w).first().and_then(|x| colour_of(x, w)) {
            self.write_colour(w, &c);
        }
    }

    // ------------------------------------------------------------ gradients

    /// Keeps the box's plain colour on the gradient's first colour.
    fn sync_plain(&mut self, w: Well, st: &Style) {
        let c = st.first_color();
        self.set_box_colour(w, &c);
    }

    fn plain_of_box(&self, w: Well) -> String {
        let ui = self.store.ui();
        (if w == Well::Fill { ui.fill_color.clone().filter(|c| !c.is_empty()) } else { ui.stroke_on.then(|| ui.color.clone()) }).unwrap_or_else(|| ui.color.clone())
    }

    fn first_selected_style(&self, w: Well) -> Option<Style> {
        self.paint_targets(w).iter().find_map(|x| gradient_on(x, w).map(g::style_of))
    }

    fn clamp_stop(&self, w: Well, want: Option<usize>, len: usize) {
        let mut ws = self.wells.borrow_mut();
        let i = want.unwrap_or(ws.stop[w.at()]);
        ws.stop[w.at()] = i.min(len.saturating_sub(1));
    }

    /// Switches a box between a plain colour and a gradient of a kind (`setPaintKind`). `kind` is `solid` or a gradient kind.
    pub fn set_paint_kind(&mut self, w: Well, kind: &str) {
        let mut v = self.view(w);
        if matches!(v, View::Nothing { .. }) {
            // Nothing there to blend: Solid is what it is, and a gradient starts by giving the shapes the box's colour.
            if kind == "solid" {
                return;
            }
            let c = self.plain_of_box(w);
            let key = format!("gradient-{}-{}", w.id(), self.wells.borrow().gesture);
            self.give_bare(w, &c, Some(key));
            v = self.view(w);
        }
        if let View::Colour { .. } | View::Colours { .. } = v {
            // Plain colours on the picked shapes: Solid is what they already are, a gradient starts from the first colour.
            if kind == "solid" {
                return;
            }
            let plain = match &v {
                View::Colour { color, .. } => color.clone(),
                _ => self.colour_targets(w).first().and_then(|x| colour_of(x, w)).unwrap_or_default(),
            };
            self.adopt(w, g::new_style(kind, &plain), Some(0), true);
            return;
        }
        if !matches!(v, View::Box(_)) {
            // The picked shapes' own gradient changes, and the box takes it up too.
            let base = if let View::Selection { style, .. } = &v { Some(style.clone()) } else { self.first_selected_style(w) };
            if kind == "solid" {
                self.wells.borrow_mut().put(w, None);
                self.write_selection(w, &|_| None, false);
            } else if let Some(mut b) = base {
                b.kind = kind.to_string();
                let stop = self.wells.borrow().stop[w.at()];
                self.adopt(w, b, Some(stop), matches!(v, View::Differ { .. }));
            }
            return;
        }
        let plain = self.plain_of_box(w);
        if kind == "solid" {
            self.wells.borrow_mut().put(w, None);
        } else {
            let cur = self.wells.borrow().get(w).cloned();
            let st = match cur {
                Some(mut c) => {
                    c.kind = kind.to_string();
                    c
                }
                None => g::new_style(kind, &plain),
            };
            self.wells.borrow_mut().put(w, Some(st.clone()));
            self.clamp_stop(w, None, st.stops.len());
            self.sync_plain(w, &st);
        }
        self.apply_gradient_to_selection(w, false);
    }

    /// Changes the gradient being shown (`edit`): the selection's own, or the box's. A mix has no one gradient, so it does nothing.
    fn edit(&mut self, w: Well, f: impl FnOnce(&Style) -> Style, stop: Option<usize>, place: bool) {
        match self.view(w) {
            View::Selection { style, .. } => {
                let next = f(&style);
                self.adopt(w, next, stop, place);
            }
            View::Box(Some(cur)) => {
                let next = f(&cur);
                self.wells.borrow_mut().put(w, Some(next.clone()));
                self.clamp_stop(w, stop, next.stops.len());
                self.sync_plain(w, &next);
                self.apply_gradient_to_selection(w, place);
            }
            _ => {}
        }
    }

    /// Gives the picked shapes this gradient and makes it the box's too, so the next shape drawn gets what you are looking at.
    fn adopt(&mut self, w: Well, next: Style, stop: Option<usize>, place: bool) {
        self.wells.borrow_mut().put(w, Some(next.clone()));
        self.clamp_stop(w, stop, next.stops.len());
        self.sync_plain(w, &next);
        let n = next.clone();
        self.write_selection(w, &move |_| Some(n.clone()), place);
    }

    pub fn match_gradients(&mut self, w: Well) {
        if let Some(b) = self.first_selected_style(w) {
            self.adopt(w, b, Some(0), true);
        }
    }

    /// Changes the selected shapes' own gradient on one side: `next` says what each should hold (a style, or None for a plain colour).
    fn write_selection(&mut self, w: Well, next: &dyn Fn(Option<&Value>) -> Option<Style>, place: bool) {
        let keep: Vec<String> = self.paint_targets(w).iter().filter_map(|x| s(x, "id").map(String::from)).collect();
        if keep.is_empty() {
            return;
        }
        let label = if next(None).is_some() { "Change gradient" } else if w.is_a() { "Change colour A" } else { "Change colour B" };
        // What each shape should hold is worked out here, from what it holds now, so the edit itself is plain data.
        let plan: Vec<(String, Option<Value>, Option<String>)> = self
            .paint_targets(w)
            .iter()
            .map(|sh| {
                let had = gradient_on(sh, w);
                let style = next(had);
                let laid = style.as_ref().and_then(|st| lay(sh, had, st, place));
                let plain = laid.as_ref().map(|l| g::first_color(&g::sorted_stops(list(l, "stops")))).or_else(|| had.map(|h| g::first_color(&g::sorted_stops(list(h, "stops")))));
                (s(sh, "id").unwrap_or("").to_string(), laid, plain)
            })
            .collect();
        let key = format!("gradient-{}-{}", w.id(), self.wells.borrow().gesture);
        self.edit_shapes(label, key, move |shapes| {
            for sh in shapes.iter_mut().filter(|x| is_fill_or_path(x)) {
                let Some((_, laid, plain)) = plan.iter().find(|p| Some(p.0.as_str()) == s(sh, "id")) else { continue };
                let t = s(sh, "type").map(String::from);
                let (gkey, plain_key) = if t.as_deref() == Some("fill") { ("gradient", "color") } else if w.is_a() { ("fillGradient", "fill") } else { ("strokeGradient", "stroke") };
                match laid {
                    Some(l) => sh[gkey] = l.clone(),
                    None => {
                        if let Some(o) = sh.as_object_mut() {
                            o.remove(gkey);
                        }
                    }
                }
                if let Some(c) = plain {
                    if t.as_deref() == Some("fill") {
                        sh["color"] = json!(c);
                    } else if w.is_a() {
                        if truthy_str(sh.get(plain_key)) {
                            sh["fill"] = json!(c);
                        }
                    } else if sh.get("stroke").is_some_and(|k| !k.is_null()) {
                        sh["stroke"]["color"] = json!(c);
                    }
                }
            }
        });
    }

    /// The selected shapes take the box's gradient (or lose theirs, for a plain colour). A shape that already has a gradient keeps where its
    /// ends are, so recolouring doesn't undo a direction set on the canvas (`applyGradientToSelection`).
    pub fn apply_gradient_to_selection(&mut self, w: Well, place: bool) {
        let ids: Vec<String> = self.selected().iter().filter(|x| is_fill_or_path(x)).filter_map(|x| s(x, "id").map(String::from)).collect();
        if ids.is_empty() {
            return;
        }
        let style = self.well_gradient(w);
        let label = if style.is_some() { "Change gradient" } else if w.is_a() { "Change colour A" } else { "Change colour B" };
        let key = format!("gradient-{}-{}", w.id(), self.wells.borrow().gesture);
        // Placed from what each shape holds now.
        let plan: Vec<(String, Option<Value>)> = self
            .selected()
            .iter()
            .filter(|x| is_fill_or_path(x))
            .map(|sh| {
                let applies = match s(sh, "type") {
                    Some("fill") => w.is_a(),
                    _ => if w.is_a() { truthy_str(sh.get("fill")) } else { sh.get("stroke").is_some_and(|k| !k.is_null()) },
                };
                (s(sh, "id").unwrap_or("").to_string(), if applies { style.as_ref().and_then(|st| lay(sh, gradient_on(sh, w), st, place)) } else { None })
            })
            .collect();
        self.edit_shapes(label, key, move |shapes| {
            for sh in shapes.iter_mut() {
                let Some((_, laid)) = plan.iter().find(|p| Some(p.0.as_str()) == s(sh, "id")) else { continue };
                let t = s(sh, "type").map(String::from);
                if t.as_deref() == Some("fill") && w.is_a() {
                    match laid {
                        Some(l) => {
                            sh["color"] = json!(g::first_color(&g::sorted_stops(list(l, "stops"))));
                            sh["gradient"] = l.clone();
                        }
                        None => {
                            sh.as_object_mut().map(|o| o.remove("gradient"));
                        }
                    }
                } else if t.as_deref() == Some("path") {
                    let key = if w.is_a() { "fillGradient" } else { "strokeGradient" };
                    match laid {
                        Some(l) => sh[key] = l.clone(),
                        None => {
                            sh.as_object_mut().map(|o| o.remove(key));
                        }
                    }
                }
            }
        });
    }

    /// What the picker, the swatches and the recent colours do (`ColorsPanel.tsx`): on a gradient the marker being edited takes the colour,
    /// otherwise the box in front does (and the picked shapes with it).
    pub fn pick_colour(&mut self, c: &str) {
        let w = Well::of(&self.store.ui().active_well.clone());
        if !self.pixel_wells && self.view(w).style().is_some() {
            self.set_stop_colour(w, c);
        } else {
            self.set_active_colour(c);
        }
    }

    /// X: colours A and B trade places (and gradients), and the picked shapes follow (`swapColors`).
    pub fn swap_boxes(&mut self) {
        if self.pixel_wells {
            self.store.set_ui_with(fl_doc::colour::swap_colours);
            return;
        }
        let had = {
            let ws = self.wells.borrow();
            ws.fill.is_some() || ws.stroke.is_some()
        };
        self.wells.borrow_mut().swap();
        self.store.set_ui_with(fl_doc::colour::swap_colours);
        // Both sides of the picked shapes change together, so one Undo takes the swap back.
        let mark = self.store.start_group();
        self.apply_to_selection(Well::Fill);
        self.apply_to_selection(Well::Stroke);
        if had {
            self.apply_gradient_to_selection(Well::Fill, false);
            self.apply_gradient_to_selection(Well::Stroke, false);
        }
        self.store.end_group(&mark, "Swap colours A and B");
        self.wells.borrow_mut().end_gesture();
    }

    /// Shift+D: the default pair, on the picked shapes too (`resetColors`).
    pub fn reset_boxes(&mut self, a: &str, b: &str) {
        self.store.set_ui_with(|ui| fl_doc::colour::reset_colours(ui, a, b));
        if !self.pixel_wells {
            let mark = self.store.start_group();
            self.apply_to_selection(Well::Fill);
            self.apply_to_selection(Well::Stroke);
            self.store.end_group(&mark, "Reset colours A and B");
            self.wells.borrow_mut().end_gesture();
        }
    }

    /// /: the box in front becomes none, and the picked shapes lose that side (`setActiveNone`).
    pub fn set_none(&mut self) {
        let w = Well::of(&self.store.ui().active_well.clone());
        self.store.set_ui_with(fl_doc::colour::set_active_none);
        if !self.pixel_wells {
            self.apply_to_selection(w);
        }
    }

    // ------------------------------------------------------------ the stops

    pub fn select_stop(&mut self, w: Well, i: usize) {
        self.wells.borrow_mut().stop[w.at()] = i;
    }

    /// The marker being edited takes this colour.
    pub fn set_stop_colour(&mut self, w: Well, c: &str) {
        let at = self.wells.borrow().stop[w.at()];
        let c = c.to_string();
        self.edit(
            w,
            move |st| {
                let mut n = st.clone();
                let i = at.min(n.stops.len() - 1);
                n.stops[i].color = c;
                n
            },
            None,
            false,
        );
    }

    /// Adds a stop at `at` (0 to 1) in the colour the gradient already has there, and picks it.
    pub fn add_stop(&mut self, w: Well, at: f64) {
        let Some(st) = self.view(w).style().cloned() else { return };
        let t = at.clamp(0.0, 1.0);
        let mut stops = st.stops.clone();
        stops.push(Stop { at: t, color: g::color_at(&st.stops, t) });
        stops.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
        let idx = stops.iter().position(|x| x.at == t);
        self.edit(w, move |x| Style { stops, ..x.clone() }, idx, false);
    }

    /// Moves a stop along the bar. Returns its new index (stops stay in order).
    pub fn move_stop(&mut self, w: Well, i: usize, at: f64) -> usize {
        let Some(st) = self.view(w).style().cloned() else { return i };
        let Some(cur) = st.stops.get(i).cloned() else { return i };
        let moved = Stop { at: at.clamp(0.0, 1.0), color: cur.color };
        let mut stops = st.stops.clone();
        stops[i] = moved.clone();
        stops.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
        let ni = stops.iter().position(|x| x.at == moved.at && x.color == moved.color).unwrap_or(i);
        self.edit(w, move |x| Style { stops, ..x.clone() }, Some(ni), false);
        ni
    }

    /// Takes a stop away. A gradient keeps at least two.
    pub fn remove_stop(&mut self, w: Well, i: usize) {
        let Some(st) = self.view(w).style().cloned() else { return };
        if st.stops.len() <= 2 {
            return;
        }
        self.edit(w, move |x| Style { stops: x.stops.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, s)| s.clone()).collect(), ..x.clone() }, Some(i.saturating_sub(1)), false);
    }

    pub fn set_angle(&mut self, w: Well, angle: f64) {
        let a = (((angle + 0.5).floor() % 360.0) + 360.0) % 360.0;
        self.edit(w, move |x| Style { angle: a, ..x.clone() }, None, true);
    }

    /// Turns the colours round, end to end.
    pub fn reverse_stops(&mut self, w: Well) {
        self.edit(
            w,
            |x| {
                let mut stops: Vec<Stop> = x.stops.iter().map(|s| Stop { at: 1.0 - s.at, color: s.color.clone() }).collect();
                stops.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
                Style { stops, ..x.clone() }
            },
            None,
            false,
        );
    }

    /// A box set to none drops its gradient, so turning it back on starts from a plain colour; picking shapes brings forward the side that
    /// has the gradient and starts the marker choice again at the first colour (`followPick`).
    pub fn follow_pick(&mut self, last: &mut String) {
        let pick = self.store.ui().selection.join(",");
        if &pick == last {
            return;
        }
        *last = pick.clone();
        if pick.is_empty() {
            return;
        }
        let rank = |me: &Ctx, w: Well| match me.selection_paint(w) {
            SharedPaint::Same(_) | SharedPaint::Differ(_) => 2,
            _ if !me.colour_targets(w).is_empty() => 1,
            _ => 0,
        };
        let now = Well::of(&self.store.ui().active_well.clone());
        let other = if now == Well::Fill { Well::Stroke } else { Well::Fill };
        if rank(self, other) > rank(self, now) {
            self.store.set_ui_with(|ui| ui.active_well = other.id().to_string());
        }
        let mut ws = self.wells.borrow_mut();
        ws.stop = [0, 0];
    }

    /// Picking a tool brings the box it paints with to the front (`pickTool`), so a swatch click changes the colour about to be painted with. Only when the
    /// tool changed since last time, so a box the person then picks by hand stays.
    pub fn follow_tool(&mut self, last: &mut String) {
        let tool = self.store.ui().tool.clone();
        if &tool == last {
            return;
        }
        *last = tool.clone();
        if let Some(w) = fl_doc::colour::well_for_tool(&tool, self.pixel_wells) {
            if self.store.ui().active_well != w {
                self.store.set_ui_with(|ui| ui.active_well = w.to_string());
            }
        }
    }

    /// A box set to none drops its gradient (the store changed).
    pub fn keep_boxes_honest(&mut self) {
        let ui = self.store.ui();
        let (no_fill, no_stroke) = (ui.fill_color.as_deref().is_none_or(str::is_empty), !ui.stroke_on);
        let mut ws = self.wells.borrow_mut();
        if ws.fill.is_some() && no_fill {
            ws.put(Well::Fill, None);
        }
        if ws.stroke.is_some() && no_stroke {
            ws.put(Well::Stroke, None);
        }
    }
}

/// A gradient style laid on a shape: it keeps where its ends are when only the colours changed, unless `place` is set (`lay`).
fn lay(sh: &Value, had: Option<&Value>, style: &Style, place: bool) -> Option<Value> {
    if let Some(h) = had.filter(|h| s(h, "kind") == Some(style.kind.as_str()) && !place) {
        let mut out = h.clone();
        out["stops"] = g::stops_json(&sorted(&style.stops));
        return Some(out);
    }
    let paths: Vec<fl_format::types::SubPath> = serde_json::from_value(sh.get("paths").cloned().unwrap_or(Value::Null)).ok()?;
    let b = fl_geom::hit::paths_bounds(&paths)?;
    Some(g::place_gradient(style, (b.x0, b.y0, b.x1, b.y1)))
}

fn sorted(stops: &[Stop]) -> Vec<Stop> {
    let mut v = stops.to_vec();
    v.iter_mut().for_each(|x| x.at = x.at.clamp(0.0, 1.0));
    v.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
    v
}

/// A newly drawn shape with the boxes' gradients on it, when they hold gradients (`withWellGradients`). `fill` and `stroke` are the boxes'.
pub fn with_well_gradients(shape: &mut Value, fill: Option<&Style>, stroke: Option<&Style>) {
    let paths: Option<Vec<fl_format::types::SubPath>> = shape.get("paths").and_then(|p| serde_json::from_value(p.clone()).ok());
    let Some(b) = paths.as_ref().and_then(|p| fl_geom::hit::paths_bounds(p)) else { return };
    let place = |st: &Style| g::place_gradient(st, (b.x0, b.y0, b.x1, b.y1));
    match s(shape, "type") {
        Some("path") => {
            if let (true, Some(st)) = (truthy_str(shape.get("fill")), fill) {
                shape["fillGradient"] = place(st);
            }
            if let (true, Some(st)) = (shape.get("stroke").is_some_and(|k| !k.is_null()), stroke) {
                shape["strokeGradient"] = place(st);
            }
        }
        Some("fill") => {
            if let Some(st) = fill {
                shape["gradient"] = place(st);
            }
        }
        _ => {}
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use fl_doc::store::UiPatch;

    fn doc() -> Value {
        let rect = |id: &str, x: f64, fill: &str| json!({"id": id, "type": "path", "paths": [{"closed": true, "points": [{"x": x, "y": 10.0}, {"x": x + 40.0, "y": 10.0}, {"x": x + 40.0, "y": 50.0}, {"x": x, "y": 50.0}]}], "fill": fill, "stroke": {"color": "#000000", "width": 2, "join": "round", "cap": "round"}, "opacity": 1});
        json!({"format": "frameling", "version": 5, "id": "d", "name": "t", "width": 200, "height": 100, "fps": 12, "length": 1, "background": "#ffffff",
            "layers": [{"id": "l1", "name": "L", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 1, "drawingId": "d1"}]}],
            "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [rect("a", 0.0, "#ff0000"), rect("b", 100.0, "#00ff00")]}}, "clips": [], "markers": [], "swatches": []})
    }

    struct T {
        store: Store,
        choices: Choices,
        wells: Handle,
    }

    impl T {
        fn new() -> T {
            let mut store = Store::new(doc());
            store.set_ui(UiPatch { active_layer_id: Some(Some("l1".into())), selection: Some(vec!["a".into(), "b".into()]), ..Default::default() });
            T { store, choices: Choices::new(fl_doc::owners::Owners::new(), None), wells: Rc::default() }
        }
        fn ctx(&mut self) -> Ctx<'_> {
            Ctx { store: &mut self.store, choices: &self.choices, wells: &self.wells, pixel_wells: false }
        }
        fn shape(&self, id: &str) -> Value {
            list(&self.store.doc()["drawings"]["d1"], "shapes").iter().find(|x| s(x, "id") == Some(id)).cloned().unwrap()
        }
        fn steps(&self) -> usize {
            self.store.history_list().0.len()
        }
    }

    #[test]
    fn a_gradient_tile_gives_the_picked_shapes_a_gradient_each_laid_on_their_own_size() {
        let mut t = T::new();
        t.ctx().set_paint_kind(Well::Stroke, "linear");
        let (a, b) = (t.shape("a")["fillGradient"].clone(), t.shape("b")["fillGradient"].clone());
        assert_eq!(a["kind"], "linear");
        assert_eq!(b["kind"], "linear");
        // Each is laid across its own box: the first colour at the left edge, the last at the right.
        assert_eq!((a["from"]["x"].as_f64(), a["to"]["x"].as_f64()), (Some(0.0), Some(40.0)));
        assert_eq!((b["from"]["x"].as_f64(), b["to"]["x"].as_f64()), (Some(100.0), Some(140.0)));
        assert_eq!(t.steps(), 1);
        assert_eq!(t.store.history_list().0[0].label, "Change gradient");
        // What they share is what the panel shows, and the box holds it too, so the next shape drawn gets it.
        assert!(matches!(t.ctx().view(Well::Stroke), View::Selection { .. }));
        assert_eq!(t.wells.borrow().stroke.as_ref().map(|s| s.kind.as_str()), Some("linear"));
    }

    #[test]
    fn the_marker_being_edited_changes_every_picked_shape_in_one_step() {
        let mut t = T::new();
        t.ctx().set_paint_kind(Well::Stroke, "radial");
        t.wells.borrow_mut().end_gesture();
        let before = t.steps();
        t.ctx().select_stop(Well::Stroke, 1);
        t.ctx().set_stop_colour(Well::Stroke, "#123456");
        t.ctx().set_stop_colour(Well::Stroke, "#123457");
        assert_eq!(t.steps(), before + 1, "a run of changes is one step");
        for id in ["a", "b"] {
            let stops = t.shape(id)["fillGradient"]["stops"].clone();
            assert_eq!(stops[1]["color"], "#123457", "{id}");
        }
        // The plain colour on the shape follows the first colour of the gradient.
        assert_eq!(t.shape("a")["fill"], t.shape("a")["fillGradient"]["stops"][0]["color"]);
    }

    #[test]
    fn a_plain_colour_recolours_the_picked_shapes_and_the_box_follows() {
        let mut t = T::new();
        t.store.set_ui(UiPatch { selection: Some(vec!["a".into()]), ..Default::default() });
        // Colour A is the inside of a shape.
        t.store.set_ui_with(|u| u.active_well = "stroke".into());
        t.ctx().set_active_colour("#abcdef");
        assert_eq!(t.shape("a")["fill"], "#abcdef");
        assert_eq!(t.shape("b")["fill"], "#00ff00", "only the picked shape changes");
        assert_eq!(t.store.ui().color, "#abcdef");
        // Colour B is the outline.
        t.store.set_ui_with(|u| u.active_well = "fill".into());
        t.ctx().set_active_colour("#112233");
        assert_eq!(t.shape("a")["stroke"]["color"], "#112233");
        assert_eq!(t.shape("b")["stroke"]["color"], "#000000");
        assert_eq!(t.store.ui().fill_color.as_deref(), Some("#112233"));
    }

    #[test]
    fn a_brush_stroke_takes_colour_a_because_that_is_what_painted_it() {
        let mut t = T::new();
        t.store.set_ui(UiPatch { selection: Some(vec!["a".into()]), ..Default::default() });
        let mut shape = t.shape("a");
        shape["type"] = json!("stroke");
        shape["color"] = json!("#ff0000");
        t.store.set_ui_with(|u| u.active_well = "stroke".into());
        assert_eq!(colour_of(&shape, Well::Stroke).as_deref(), Some("#ff0000"));
        assert_eq!(colour_of(&shape, Well::Fill), None);
    }

    #[test]
    fn different_gradients_say_so_and_can_be_made_to_match() {
        let mut t = T::new();
        t.store.set_ui(UiPatch { selection: Some(vec!["a".into()]), ..Default::default() });
        t.ctx().set_paint_kind(Well::Stroke, "linear");
        t.store.set_ui(UiPatch { selection: Some(vec!["b".into()]), ..Default::default() });
        t.ctx().set_paint_kind(Well::Stroke, "radial");
        t.ctx().set_stop_colour(Well::Stroke, "#0000ff");
        t.store.set_ui(UiPatch { selection: Some(vec!["a".into(), "b".into()]), ..Default::default() });
        assert!(matches!(t.ctx().view(Well::Stroke), View::Differ { count: 2, .. }), "{:?}", t.ctx().view(Well::Stroke));
        t.ctx().match_gradients(Well::Stroke);
        assert_eq!(t.shape("a")["fillGradient"]["kind"], t.shape("b")["fillGradient"]["kind"]);
        assert!(matches!(t.ctx().view(Well::Stroke), View::Selection { .. }));
    }

    #[test]
    fn stops_are_added_moved_reversed_and_removed_in_order() {
        let mut t = T::new();
        t.ctx().set_paint_kind(Well::Stroke, "linear");
        t.ctx().add_stop(Well::Stroke, 0.5);
        assert_eq!(t.ctx().view(Well::Stroke).style().map(|s| s.stops.len()), Some(3));
        assert_eq!(t.wells.borrow().stop[1], 1, "the new stop is the one picked");
        let at = t.ctx().move_stop(Well::Stroke, 1, 0.9);
        assert_eq!(at, 1, "it stays between the other two");
        t.ctx().reverse_stops(Well::Stroke);
        let st = t.ctx().view(Well::Stroke).style().cloned().unwrap();
        assert!((st.stops[0].at - 0.0).abs() < 1e-9 && (st.stops[1].at - 0.1).abs() < 1e-9, "{:?}", st.stops);
        t.ctx().remove_stop(Well::Stroke, 1);
        t.ctx().remove_stop(Well::Stroke, 0);
        assert_eq!(t.ctx().view(Well::Stroke).style().map(|s| s.stops.len()), Some(2), "a gradient keeps at least two");
    }

    #[test]
    fn solid_takes_the_gradient_off_the_picked_shapes() {
        let mut t = T::new();
        t.ctx().set_paint_kind(Well::Stroke, "diamond");
        t.ctx().set_paint_kind(Well::Stroke, "solid");
        assert!(t.shape("a").get("fillGradient").is_none());
        assert!(t.wells.borrow().stroke.is_none());
        assert!(matches!(t.ctx().view(Well::Stroke), View::Colours { .. } | View::Colour { .. }));
    }

    #[test]
    fn a_new_shape_gets_the_boxes_gradient_across_its_own_size() {
        let mut shape = doc()["drawings"]["d1"]["shapes"][1].clone();
        let st = fl_doc::gradient::new_style("linear", "#ff0000");
        with_well_gradients(&mut shape, Some(&st), None);
        assert_eq!(shape["fillGradient"]["from"]["x"].as_f64(), Some(100.0));
        assert!(shape.get("strokeGradient").is_none());
    }

    fn put_boxes(t: &mut T, a: &str, b: &str) {
        t.store.set_ui_with(|u| {
            u.color = a.into();
            u.stroke_on = true;
            u.fill_color = Some(b.into());
        });
    }

    #[test]
    fn swapping_a_and_b_swaps_the_picked_shapes_too_in_one_undo_step() {
        let mut t = T::new();
        t.store.set_ui(UiPatch { selection: Some(vec!["a".into()]), ..Default::default() });
        // Shape "a" is filled red (A) and outlined black (B).
        put_boxes(&mut t, "#ff0000", "#000000");
        let before = t.steps();
        t.ctx().swap_boxes();
        assert_eq!((t.store.ui().color.as_str(), t.store.ui().fill_color.as_deref()), ("#000000", Some("#ff0000")));
        assert_eq!(t.shape("a")["fill"], "#000000");
        assert_eq!(t.shape("a")["stroke"]["color"], "#ff0000");
        assert_eq!(t.shape("b")["fill"], "#00ff00", "shapes that are not picked stay");
        assert_eq!(t.steps(), before + 1, "both sides change in one step");
        t.store.undo();
        assert_eq!((t.shape("a")["fill"].as_str(), t.shape("a")["stroke"]["color"].as_str()), (Some("#ff0000"), Some("#000000")));
        // Two swaps in a row are two steps, not one run together (the boxes are not part of Undo, so put them back first).
        put_boxes(&mut t, "#ff0000", "#000000");
        t.ctx().swap_boxes();
        t.ctx().swap_boxes();
        assert_eq!(t.steps(), before + 2);
    }

    #[test]
    fn a_colour_set_in_a_named_box_reaches_the_picked_shapes_whichever_box_is_in_front() {
        let mut t = T::new();
        t.store.set_ui(UiPatch { selection: Some(vec!["a".into()]), ..Default::default() });
        t.store.set_ui_with(|u| u.active_well = "stroke".into());
        // The palette's "use as colour B" while A is in front.
        t.ctx().set_colour_in(Well::Fill, "#123456");
        assert_eq!(t.shape("a")["stroke"]["color"], "#123456");
        assert_eq!(t.shape("a")["fill"], "#ff0000");
        assert_eq!(t.store.ui().fill_color.as_deref(), Some("#123456"));
        t.ctx().set_colour_in(Well::Stroke, "#654321");
        assert_eq!(t.shape("a")["fill"], "#654321");
        assert_eq!(t.shape("b")["fill"], "#00ff00");
    }

    #[test]
    fn two_quick_swatch_clicks_are_two_undo_steps_once_the_gesture_ends() {
        let mut t = T::new();
        t.store.set_ui(UiPatch { selection: Some(vec!["a".into()]), ..Default::default() });
        t.store.set_ui_with(|u| u.active_well = "stroke".into());
        let before = t.steps();
        t.ctx().pick_colour("#111111");
        t.wells.borrow_mut().end_gesture();
        t.ctx().pick_colour("#222222");
        assert_eq!(t.steps(), before + 2);
        assert_eq!(t.shape("a")["fill"], "#222222");
    }

    #[test]
    fn pixel_work_and_pixel_layers_are_not_recoloured_by_a_swap() {
        let mut t = T::new();
        t.store.set_ui(UiPatch { selection: Some(vec!["a".into()]), ..Default::default() });
        put_boxes(&mut t, "#ff0000", "#000000");
        // The Pixel workspace's boxes are plain colours: the shape stays as it is.
        let mut c = Ctx { store: &mut t.store, choices: &t.choices, wells: &t.wells, pixel_wells: true };
        c.swap_boxes();
        c.set_colour_in(Well::Stroke, "#abcdef");
        assert_eq!(t.shape("a")["fill"], "#ff0000");
        assert_eq!(t.store.ui().color, "#abcdef");
        // A pixel layer's selection is not a list of shapes at all.
        t.store.update("pixel", |d| { d.put_key(&fl_doc::path!["drawings", "d1"], "kind", Some(json!("pixel"))); }, Default::default());
        let steps = t.steps();
        t.ctx().swap_boxes();
        assert_eq!(t.steps(), steps, "nothing to recolour on a pixel drawing");
    }

    #[test]
    fn a_colour_set_from_outside_reaches_the_picked_shapes_only_when_it_changed() {
        let mut t = T::new();
        t.store.set_ui(UiPatch { selection: Some(vec!["a".into()]), ..Default::default() });
        t.store.set_ui_with(|u| u.active_well = "stroke".into());
        put_boxes(&mut t, "#ff0000", "#000000");
        let steps = t.steps();
        t.ctx().follow_box_change("#ff0000");
        assert_eq!(t.steps(), steps, "same colour as before: nothing to do");
        t.store.set_ui_with(|u| u.color = "#0000ff".into());
        t.ctx().follow_box_change("#ff0000");
        assert_eq!(t.shape("a")["fill"], "#0000ff");
        assert_eq!(t.shape("b")["fill"], "#00ff00");
    }

    #[test]
    fn swapping_the_boxes_trades_their_gradients() {
        let mut t = T::new();
        t.ctx().set_paint_kind(Well::Stroke, "linear");
        t.ctx().swap_boxes();
        assert!(t.wells.borrow().stroke.is_none());
        assert_eq!(t.wells.borrow().fill.as_ref().map(|s| s.kind.as_str()), Some("linear"));
    }

    #[test]
    fn picking_a_painting_tool_brings_box_a_forward_so_a_swatch_changes_what_it_paints() {
        let mut t = T::new();
        // Colour B is in front when the bucket is picked: colour A comes forward, as the bucket pours A.
        t.store.set_ui_with(|u| u.active_well = "fill".into());
        t.store.set_ui_with(|u| u.tool = "fill".into());
        let mut last = String::new();
        t.ctx().follow_tool(&mut last);
        assert_eq!(t.store.ui().active_well, "stroke");
        // A box picked by hand while the same tool is on stays.
        t.store.set_ui_with(|u| u.active_well = "fill".into());
        t.ctx().follow_tool(&mut last);
        assert_eq!(t.store.ui().active_well, "fill");
        // The brush paints with A too.
        t.store.set_ui_with(|u| u.tool = "brush".into());
        t.ctx().follow_tool(&mut last);
        assert_eq!(t.store.ui().active_well, "stroke");
        // In the Pixel workspace no tool moves them.
        assert_eq!(fl_doc::colour::well_for_tool("fill", true), None);
        // Tools that use neither box leave it alone.
        t.store.set_ui_with(|u| u.active_well = "fill".into());
        t.store.set_ui_with(|u| u.tool = "select".into());
        t.ctx().follow_tool(&mut last);
        assert_eq!(t.store.ui().active_well, "fill");
    }
}

#[cfg(test)]
mod text_outline_tests {
    use super::*;

    #[test]
    fn colour_b_gives_text_an_outline_changes_it_and_takes_it_away() {
        let mut t = json!({"type": "text", "color": "#ff0000"});
        assert_eq!(colour_of(&t, Well::Fill), None, "no outline yet");
        set_text_outline(&mut t, Some("#00ff00"));
        assert_eq!((t["outlineWidth"].as_f64(), t["color"].as_str()), (Some(2.0), Some("#ff0000")), "a 2 px outline; the letters keep their colour");
        assert_eq!(colour_of(&t, Well::Fill).as_deref(), Some("#00ff00"));
        t["outlineWidth"] = json!(9);
        set_text_outline(&mut t, Some("#0000ff"));
        assert_eq!((t["outlineWidth"].as_f64(), t["outlineColor"].as_str()), (Some(9.0), Some("#0000ff")), "a thicker outline keeps its width");
        set_text_outline(&mut t, None);
        assert!(t.get("outlineWidth").is_none());
        assert_eq!(colour_of(&t, Well::Fill), None);
    }
}
