//! Quill's house (`src/quillpet/`): the one panel where he lives when the pet is on, called Quill everywhere. He gets on with whatever he's
//! doing, you can give him a scratch, and it shows how well you two know each other. Three tabs: the Room (him, and how close you are),
//! His things (drawings you gave him, kept as little pictures) and Presents (what he made you). Nothing here nags, and nothing here goes
//! down. What he remembers is `model.rs`, kept in this computer's own file.

pub mod model;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use egui::{pos2, vec2, Color32, Id, Rect, Sense, TextureHandle, TextureOptions, Ui};
use fl_doc::choices::Choices;
use fl_doc::jv::{f, list, s_or_empty};
use fl_doc::store::Store;
use jiff::tz::TimeZone;
use serde_json::{json, Value};

use self::model::*;
use crate::app::ask::{Queue, ToastOpts};
use crate::app::controls::{self, Skin};
use crate::app::dock::panel::{Panel, PanelCx};
use crate::app::edit::widgets::chip;
use crate::app::files::quill::Quill;
use crate::app::mascot::timing::Beat;
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::shell::widgets::themed_scroll;

/// The choice that shows or hides your own work in his room.
pub const YOURS_CHOICE: &str = "quill.yours";
/// How big the little pictures of what you give him are.
pub const THING_SIZE: f64 = 72.0;
/// How much of a drawing he'll hang on to, in characters of JSON.
pub const SOURCE_BUDGET: usize = 180_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Room,
    Things,
    Presents,
}

pub const TABS: [(Tab, &str); 3] = [(Tab::Room, "Room"), (Tab::Things, "His things"), (Tab::Presents, "Presents")];

/// What a fuss was, so he answers in kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fuss {
    Stroked,
    Given,
}

/// What the panel, the commands and the window share.
pub struct Shared {
    pub pet: RefCell<PetState>,
    count: RefCell<DayCount>,
    pub tab: Cell<Tab>,
    fuss: Cell<Option<(Instant, Fuss)>>,
    tz: TimeZone,
    /// A command wants the house opened (the window does it: it holds the dock).
    pub open_house: Cell<bool>,
    /// A command wants this frame given to him.
    pub give: Cell<bool>,
    pub pat: Cell<bool>,
}

fn file() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("quill-pet.json"))
}

fn read() -> PetState {
    file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn now_ms() -> f64 {
    crate::app::files::disk::now_ms()
}

impl Shared {
    pub fn new() -> Rc<Shared> {
        Rc::new(Shared { pet: RefCell::new(read()), count: RefCell::default(), tab: Cell::new(Tab::Room), fuss: Cell::new(None), tz: TimeZone::system(), open_house: Cell::new(false), give: Cell::new(false), pat: Cell::new(false) })
    }

    fn save(&self) {
        if let (Some(p), Ok(text)) = (file(), serde_json::to_string(&*self.pet.borrow())) {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = crate::app::files::disk::write_atomic(&p, text.as_bytes());
        }
    }

    /// Something happened that he'd care about. Returns the points it was worth.
    pub fn tell(&self, ev: PetEvent) -> f64 {
        let a = apply(&self.pet.borrow(), &self.count.borrow(), &ev, now_ms(), &self.tz);
        let gained = a.gained;
        let changed = a.pet != *self.pet.borrow();
        *self.pet.borrow_mut() = a.pet;
        *self.count.borrow_mut() = a.count;
        if changed {
            self.save();
        }
        gained
    }

    pub fn note_fuss(&self, f: Fuss) {
        self.fuss.set(Some((Instant::now(), f)));
    }

    fn since_fuss(&self) -> f64 {
        self.fuss.get().map_or(f64::INFINITY, |(t, _)| t.elapsed().as_secs_f64() * 1000.0)
    }

    pub fn let_go(&self, id: &str) {
        let next = let_go(&self.pet.borrow(), id);
        *self.pet.borrow_mut() = next;
        self.save();
    }

    pub fn let_go_present(&self, id: &str) {
        let next = let_go_of_present(&self.pet.borrow(), id);
        *self.pet.borrow_mut() = next;
        self.save();
    }

    /// The first time today counts as a visit.
    pub fn visit(&self) {
        let today = day_key(now_ms(), &self.tz);
        if self.pet.borrow().last_day != today {
            self.tell(PetEvent::Visited);
        }
    }
}

/// The shapes on the frame you're on, from the vector layers you can see. Pixel, tile and bones layers aren't something he can hold a
/// crayon to, so they're left out, and if nothing is left he keeps the picture alone.
pub fn source_of(doc: &Value, frame: f64, budget: usize) -> Option<Value> {
    let mut shapes: Vec<Value> = Vec::new();
    for layer in list(doc, "layers") {
        if s_or_empty(layer, "kind") != "vector" || layer.get("visible") == Some(&Value::Bool(false)) || fl_doc::jv::truthy(layer.get("reference")) || fl_doc::jv::truthy(layer.get("rig")) {
            continue;
        }
        let Some(i) = fl_doc::doc::cel_at(layer, frame) else { continue };
        let did = s_or_empty(&list(layer, "cels")[i], "drawingId");
        if let Some(d) = doc.get("drawings").and_then(|d| d.get(did)).filter(|d| s_or_empty(d, "kind") == "vector") {
            shapes.extend(list(d, "shapes").iter().cloned());
        }
    }
    if shapes.is_empty() {
        return None;
    }
    if serde_json::to_string(&shapes).ok()?.len() > budget {
        return None;
    }
    Some(json!({"width": f(doc, "width"), "height": f(doc, "height"), "background": doc.get("background").cloned().unwrap_or(Value::Null), "shapes": shapes}))
}

/// A small picture of the frame you're on, ready to be given. None when it can't be drawn.
pub fn thing_from_now(store: &Store, at: f64) -> Option<PetThing> {
    let doc = store.root_doc().into_owned();
    let png = crate::app::files::saver::preview_png(&doc, &store.blobs, store.ui().frame, &[THING_SIZE], 30_000)?;
    let picture = format!("data:image/png;base64,{}", crate::app::files::b64::encode(&png));
    let name = fl_doc::notes::board_of(&doc).and_then(|b| list(&doc, "artboards").iter().find(|a| s_or_empty(a, "id") == b).map(|a| s_or_empty(a, "name").to_string())).filter(|n| !n.is_empty()).or_else(|| Some(s_or_empty(&doc, "name").to_string()).filter(|n| !n.is_empty())).unwrap_or_else(|| "A drawing".into());
    let id = format!("t{:x}", at as u64);
    Some(PetThing { id, name, picture, given_at: at, source: source_of(&doc, store.ui().frame, SOURCE_BUDGET) })
}

/// The commands, and what they ask of the window.
pub fn register(table: &mut CommandTable, shared: &Rc<Shared>, show_quill: Rc<dyn Fn() -> bool>, choices: &Choices, asks: &Queue) {
    for (id, tab) in [("quillPet.open", Tab::Room), ("quillPet.things", Tab::Things), ("quillPet.presents", Tab::Presents), ("quillPet.lately", Tab::Room)] {
        let s = shared.clone();
        table.register(
            id,
            Handler::new(move || {
                s.tab.set(tab);
                s.open_house.set(true);
            }),
        );
    }
    let (s, on) = (shared.clone(), show_quill.clone());
    table.register("quillPet.pat", Handler::new(move || s.pat.set(true)).enabled(move || on()));
    let (s, on) = (shared.clone(), show_quill);
    table.register("quillPet.give", Handler::new(move || s.give.set(true)).enabled(move || on()));
    let (s, ch, asks) = (shared.clone(), choices.clone(), asks.clone());
    table.register(
        "quillPet.yours",
        Handler::new(move || {
            let hiding = ch.current_choice(YOURS_CHOICE).as_deref() != Some("hide");
            ch.set_choice(YOURS_CHOICE, Some(if hiding { "hide" } else { "show" }));
            asks.toast(if hiding { "His room is plain for now. Your work is still kept." } else { "Your work is back on his wall and floor." }, ToastOpts { duration_ms: Some(3000), ..Default::default() });
            if !hiding {
                s.tab.set(Tab::Room);
                s.open_house.set(true);
            }
        }),
    );
}

/// Each frame: what the commands asked for. Returns true when the house should be opened.
pub fn frame(shared: &Rc<Shared>, store: &Rc<RefCell<Store>>, asks: &Queue, show_quill: bool) -> bool {
    if shared.pat.take() {
        shared.tell(PetEvent::Petted);
        shared.note_fuss(Fuss::Stroked);
        shared.tab.set(Tab::Room);
        shared.open_house.set(true);
    }
    if shared.give.take() {
        let got = store.try_borrow().ok().and_then(|s| thing_from_now(&s, now_ms()));
        match got {
            Some(t) => {
                shared.tell(PetEvent::Gave(t));
                shared.note_fuss(Fuss::Given);
                shared.tab.set(Tab::Things);
                shared.open_house.set(true);
            }
            None => {
                asks.toast("Quill couldn't take that one just now. Please try again.", ToastOpts::default());
            }
        }
    }
    let _ = show_quill;
    shared.open_house.take()
}

pub struct QuillPetPanel {
    shared: Rc<Shared>,
    store: Rc<RefCell<Store>>,
    quill: Quill,
    thumbs: HashMap<String, Option<TextureHandle>>,
    active: Instant,
}

impl QuillPetPanel {
    pub fn new(shared: Rc<Shared>, store: Rc<RefCell<Store>>) -> QuillPetPanel {
        QuillPetPanel { shared, store, quill: Quill::new(), thumbs: HashMap::new(), active: Instant::now() }
    }

    fn thumb(&mut self, ctx: &egui::Context, id: &str, url: &str) -> Option<TextureHandle> {
        self.thumbs
            .entry(id.to_string())
            .or_insert_with(|| crate::app::files::b64::data_url_bytes(url).and_then(|b| crate::app::files::pictures::decode_png(&b)).map(|img| ctx.load_texture(format!("quill-thing-{id}"), img, TextureOptions::LINEAR)))
            .clone()
    }
}

fn anim_for(m: Mood, fussed: Option<Fuss>) -> &'static str {
    match (m, fussed) {
        (Mood::Proud, _) => "cheer",
        (Mood::Happy, Some(Fuss::Given)) => "holding",
        (Mood::Happy, Some(Fuss::Stroked)) => "nuzzle",
        (Mood::Happy, None) => "draw",
        (Mood::Excited, _) => "hop",
        (Mood::Asleep, _) => "sleep",
        (Mood::Sleepy, _) => "idle",
        (Mood::Curious, _) => "think",
        (Mood::Cosy, _) => "idle",
    }
}

impl Panel for QuillPetPanel {
    fn id(&self) -> &str {
        "quill-pet"
    }
    fn title(&self) -> &str {
        "Quill"
    }
    fn icon(&self) -> &str {
        "heart"
    }
    fn ui(&mut self, ui: &mut Ui, cx: &mut PanelCx<'_>) {
        let (pal, look) = (cx.pal.clone(), cx.look);
        let sk = Skin::new(&pal, look);
        self.quill.ensure(ui.ctx());
        let pet = self.shared.pet.borrow().clone();
        let tab = self.shared.tab.get();
        let (playing, since_edit) = self.store.try_borrow().map(|s| (s.ui().playing, if s.ui().dirty { 30_000.0 } else { f64::INFINITY })).unwrap_or((false, f64::INFINITY));
        let fussed = self.shared.fuss.get().filter(|_| self.shared.since_fuss() < 4000.0).map(|(_, f)| f);
        // Left alone, he dozes: how long since anything moved in this window.
        if ui.ctx().input(|i| i.pointer.velocity() != egui::Vec2::ZERO || i.pointer.any_down() || !i.events.is_empty()) {
            self.active = Instant::now();
        }
        let since_input = self.active.elapsed().as_secs_f64() * 1000.0;
        let mood = mood_now(NowCtx { since_input, since_edit, playing, just_finished: false, just_fussed: fussed.is_some(), days_away: 0.0 });
        let mut acts: Vec<Act> = Vec::new();
        enum Act {
            Tab(Tab),
            Pat,
            Give,
            Go(String),
            GoPresent(String),
            OpenPresent(String),
        }
        themed_scroll(ui, &pal, "quill-pet-scroll", |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                controls::head(ui, sk, "Quill", None);
                ui.horizontal_wrapped(|ui| {
                    for (t, label) in TABS {
                        let text = if t == Tab::Presents && unopened_count(&pet) > 0 { format!("{label} ({})", unopened_count(&pet)) } else { label.to_string() };
                        if chip(ui, sk, Id::unique(("quill-tab", label)), &text, tab == t, true).clicked() {
                            acts.push(Act::Tab(t));
                        }
                    }
                });
                ui.add_space(8.0);
                match tab {
                    Tab::Room => {
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
                        ui.painter().rect_filled(r, 10.0, pal.raised);
                        let side = self.quill.drawn(110.0);
                        let at = pos2(r.center().x - side / 2.0, r.bottom() - side - 6.0);
                        self.quill.paint(&ui.painter().with_clip_rect(r), at, &[Beat::new(anim_for(mood, fussed))], 110.0);
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
                        ui.add_space(6.0);
                        controls::tip(ui, sk, mood_words(mood));
                        let stage = stage_of(pet.closeness);
                        ui.add_space(4.0);
                        controls::head(ui, sk, stage.name, None);
                        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
                        ui.painter().rect_filled(bar, 4.0, pal.raised);
                        ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * stage_progress(pet.closeness) as f32, bar.height())), 4.0, pal.accent);
                        match next_stage(pet.closeness) {
                            Some((n, to_go)) => controls::tip(ui, sk, &format!("{} more together to be {}.", to_go.ceil(), n.name.to_lowercase())),
                            None => controls::tip(ui, sk, "As close as friends get."),
                        }
                        ui.add_space(6.0);
                        controls::tip(ui, sk, &format!("{} day{} drawing together. {} thing{} of yours in his corner.", pet.days, if pet.days == 1.0 { "" } else { "s" }, pet.things.len(), if pet.things.len() == 1 { "" } else { "s" }));
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            if chip(ui, sk, Id::unique("quill-pat"), "Give him a scratch", false, true).clicked() {
                                acts.push(Act::Pat);
                            }
                            if chip(ui, sk, Id::unique("quill-give"), "Give him this drawing", false, true).clicked() {
                                acts.push(Act::Give);
                            }
                        });
                    }
                    Tab::Things => {
                        controls::tip(ui, sk, "Drawings you gave him. He keeps a little picture of each, for as long as you like.");
                        ui.add_space(6.0);
                        if chip(ui, sk, Id::unique("quill-give2"), "Give him this drawing", false, true).clicked() {
                            acts.push(Act::Give);
                        }
                        ui.add_space(8.0);
                        if pet.things.is_empty() {
                            controls::tip(ui, sk, "He has nothing of yours yet. Give him a drawing and he'll keep a little picture of it.");
                        }
                        ui.horizontal_wrapped(|ui| {
                            for t in pet.things.iter().rev() {
                                let tex = self.thumb(ui.ctx(), &t.id, &t.picture);
                                ui.vertical(|ui| {
                                    let (r, resp) = ui.allocate_exact_size(vec2(THING_SIZE as f32, THING_SIZE as f32), Sense::click());
                                    ui.painter().rect_filled(r, 6.0, pal.raised);
                                    if let Some(tx) = &tex {
                                        ui.painter().image(tx.id(), r.shrink(2.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                    }
                                    resp.on_hover_text(format!("{}. Click to let it go.", t.name)).clicked().then(|| acts.push(Act::Go(t.id.clone())));
                                });
                            }
                        });
                    }
                    Tab::Presents => {
                        controls::tip(ui, sk, "What he made you. He never asks if you've opened one.");
                        ui.add_space(6.0);
                        if pet.presents.is_empty() {
                            controls::tip(ui, sk, "Nothing yet. He may make you something when you two know each other a little better.");
                        }
                        for p in pet.presents.iter().rev() {
                            let tex = self.thumb(ui.ctx(), &p.id, &p.picture);
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                                ui.painter().rect_filled(r, 6.0, pal.raised);
                                if let Some(tx) = &tex {
                                    ui.painter().image(tx.id(), r.shrink(2.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                }
                                ui.vertical(|ui| {
                                    controls::tip(ui, sk, &p.name);
                                    ui.horizontal(|ui| {
                                        if !p.opened && chip(ui, sk, Id::unique(("quill-open", p.id.as_str())), "Mark as seen", false, true).clicked() {
                                            acts.push(Act::OpenPresent(p.id.clone()));
                                        }
                                        if chip(ui, sk, Id::unique(("quill-letgo", p.id.as_str())), "Let it go", false, true).clicked() {
                                            acts.push(Act::GoPresent(p.id.clone()));
                                        }
                                    });
                                });
                            });
                        }
                    }
                }
            });
        });
        for a in acts {
            match a {
                Act::Tab(t) => self.shared.tab.set(t),
                Act::Pat => self.shared.pat.set(true),
                Act::Give => self.shared.give.set(true),
                Act::Go(id) => {
                    self.shared.let_go(&id);
                    self.thumbs.remove(&id);
                }
                Act::GoPresent(id) => {
                    self.shared.let_go_present(&id);
                    self.thumbs.remove(&id);
                }
                Act::OpenPresent(id) => {
                    let next = open_present(&self.shared.pet.borrow(), &id);
                    *self.shared.pet.borrow_mut() = next;
                    self.shared.save();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shapes_he_can_hold_a_crayon_to_are_the_ones_on_the_visible_vector_layers() {
        let doc = json!({"width": 100, "height": 50, "background": "#fff", "layers": [
            {"id": "a", "kind": "vector", "visible": true, "cels": [{"start": 0, "length": 4, "drawingId": "d1"}]},
            {"id": "b", "kind": "vector", "visible": false, "cels": [{"start": 0, "length": 4, "drawingId": "d2"}]},
            {"id": "c", "kind": "pixel", "visible": true, "cels": [{"start": 0, "length": 4, "drawingId": "d3"}]},
            {"id": "r", "kind": "vector", "visible": true, "reference": true, "cels": [{"start": 0, "length": 4, "drawingId": "d2"}]}
        ], "drawings": {"d1": {"kind": "vector", "shapes": [{"id": "s1"}]}, "d2": {"kind": "vector", "shapes": [{"id": "s2"}]}, "d3": {"kind": "pixel"}}});
        let src = source_of(&doc, 1.0, SOURCE_BUDGET).unwrap();
        assert_eq!(src["shapes"], json!([{"id": "s1"}]));
        assert_eq!((src["width"].as_f64(), src["height"].as_f64()), (Some(100.0), Some(50.0)));
        assert!(source_of(&doc, 9.0, SOURCE_BUDGET).is_none(), "nothing drawn on that frame");
        assert!(source_of(&doc, 1.0, 5).is_none(), "too big to keep");
    }
}
