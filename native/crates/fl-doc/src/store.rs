//! The app's store: the document with Undo and Redo, plus the view's state (no undo). A port of `src/core/store.ts`.
//!
//! Every change to the document goes through [`Store::update`], which keeps patches for Undo. Changes with the same
//! `coalesce` key within 1.2 seconds of each other (dragging a slider, moving a shape) undo as one step. The steps
//! land where today's Frameling puts them: the same labels, the same merges, looks at other artboards taken along with
//! the step before them, groups folded into one, a stroke's new layer joined to the stroke.
//!
//! Unlike the TypeScript store the document is changed in place, so the one before a change is not kept: guards and
//! settlers that need it ask [`Before`], which works it out from the patches only when asked.

use std::sync::atomic::{AtomicU64, Ordering};

use fl_format::history::{HISTORY_BYTES, RestoredHistory, Step, weigh_patches};
use fl_format::load::Blobs;
use fl_format::patch::{Patch, apply_keeping_quiet, apply_patches};
use fl_format::types::BrushSettings;
use serde_json::Value;

use crate::doc::top_layer_id;
use crate::draft::{Draft, produce};
use crate::select::{FollowMemory, existing_selection, follow_selection};

/// A change to the document.
pub type Recipe = Box<dyn Fn(&mut Draft)>;

/// What a step that is rerun weighs: two small functions, whatever the drawing holds.
pub const RERUN_WEIGHT: usize = 96;
/// How many undo steps to keep when nobody has said otherwise.
pub const DEFAULT_HISTORY_STEPS: usize = 300;
/// The most and least that can be asked for.
pub const HISTORY_STEPS_RANGE: (f64, f64) = (20.0, 2000.0);
/// The newest steps always stay, whatever they weigh.
const ALWAYS_KEEP: usize = 10;
const COALESCE_MS: f64 = 1200.0;
/// How long a step waits for the change that is to join it.
const JOIN_MS: f64 = 120_000.0;

static NEXT_ENTRY_ID: AtomicU64 = AtomicU64::new(1);
/// Names each store, so two documents never share a stamp.
static NEXT_STORE_ID: AtomicU64 = AtomicU64::new(1);

fn next_id() -> u64 {
    NEXT_ENTRY_ID.fetch_add(1, Ordering::Relaxed)
}

/// The id the next step will get (for a group's mark).
fn peek_id() -> u64 {
    NEXT_ENTRY_ID.load(Ordering::Relaxed)
}

#[derive(Debug, Clone, PartialEq)]
pub struct OnionSettings {
    pub enabled: bool,
    pub before: f64,
    pub after: f64,
    pub opacity: f64,
    pub before_color: String,
    pub after_color: String,
    pub tint: bool,
    pub keys_only: Option<bool>,
    pub boards: Option<bool>,
    pub across_clips: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LightTable {
    pub frame: f64,
    pub layer_id: Option<String>,
    pub opacity: f64,
}

/// The view's state: what is selected, where the playhead is, the colours and the brush. Never undone.
#[derive(Debug, Clone, PartialEq)]
pub struct UiState {
    pub frame: f64,
    pub active_layer_id: Option<String>,
    /// Selected shape ids on the active drawing.
    pub selection: Vec<String>,
    pub tool: String,
    /// Colour A: what the brush paints with, the bucket pours and a new shape is filled with. Never none (see `stroke_on`). (Called the stroke colour before.)
    pub color: String,
    /// Colour B: the outline of a new shape, and what a right-click paints with in pixel art; None is none. (Called the fill colour before.)
    pub fill_color: Option<String>,
    /// False when colour A is set to none.
    pub stroke_on: bool,
    /// Which colour box the picker changes: `stroke` is box A and `fill` is box B (the old ids).
    pub active_well: String,
    pub brush: BrushSettings,
    pub playing: bool,
    pub loop_playback: bool,
    pub ping_pong: Option<bool>,
    pub onion: OnionSettings,
    pub light_table: Option<LightTable>,
    pub zoom: f64,
    pub pan_x: f64,
    pub pan_y: f64,
    pub file_path: Option<String>,
    pub dirty: bool,
    /// Layers picked together with the active one (Ctrl or Shift and a click in the layer list). Counts only while it holds the active
    /// layer, so a layer picked any other way leaves just that one picked (`layer_picks::picked`).
    pub layer_picks: Vec<String>,
    /// Shapes picked on other layers along with `selection`, when a pick spans layers: each layer's id and its picked shape ids. Those layers
    /// are in `layer_picks` too. It goes (with the layer picks it made) whenever the selection, the active layer or the frame changes some
    /// other way, so nothing picked out of sight is left behind.
    pub elsewhere: Vec<(String, Vec<String>)>,
}

/// `DEFAULT_BRUSH` from `src/core/doc.ts`.
pub fn default_brush() -> BrushSettings {
    serde_json::from_value(serde_json::json!({"size": 8, "thinning": 0.6, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true})).expect("the default brush reads")
}

/// `initialUi`.
pub fn initial_ui(doc: &Value) -> UiState {
    UiState {
        frame: 0.0,
        active_layer_id: top_layer_id(doc),
        selection: Vec::new(),
        tool: "brush".into(),
        color: "#1d1b26".into(),
        fill_color: Some("#ffc94a".into()),
        stroke_on: true,
        active_well: "stroke".into(),
        brush: default_brush(),
        playing: false,
        loop_playback: true,
        ping_pong: None,
        onion: OnionSettings { enabled: false, before: 2.0, after: 1.0, opacity: 0.35, before_color: "#ff6f91".into(), after_color: "#4fd1a5".into(), tint: true, keys_only: None, boards: None, across_clips: None },
        light_table: None,
        zoom: 1.0,
        pan_x: 0.0,
        pan_y: 0.0,
        file_path: None,
        dirty: false,
        layer_picks: Vec::new(),
        elsewhere: Vec::new(),
    }
}

/// Part of the view's state, for what a step puts back when it is undone or done again. Only what is set changes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UiPatch {
    pub frame: Option<f64>,
    pub active_layer_id: Option<Option<String>>,
    pub selection: Option<Vec<String>>,
    pub tool: Option<String>,
    pub playing: Option<bool>,
    pub zoom: Option<f64>,
    pub pan_x: Option<f64>,
    pub pan_y: Option<f64>,
    pub file_path: Option<Option<String>>,
    pub dirty: Option<bool>,
    pub layer_picks: Option<Vec<String>>,
    pub elsewhere: Option<Vec<(String, Vec<String>)>>,
}

impl UiPatch {
    fn apply(&self, ui: &mut UiState) {
        if let Some(v) = self.frame { ui.frame = v }
        if let Some(v) = &self.active_layer_id { ui.active_layer_id = v.clone() }
        if let Some(v) = &self.selection { ui.selection = v.clone() }
        if let Some(v) = &self.tool { ui.tool = v.clone() }
        if let Some(v) = self.playing { ui.playing = v }
        if let Some(v) = self.zoom { ui.zoom = v }
        if let Some(v) = self.pan_x { ui.pan_x = v }
        if let Some(v) = self.pan_y { ui.pan_y = v }
        if let Some(v) = &self.file_path { ui.file_path = v.clone() }
        if let Some(v) = self.dirty { ui.dirty = v }
        if let Some(v) = &self.layer_picks { ui.layer_picks = v.clone() }
        if let Some(v) = &self.elsewhere { ui.elsewhere = v.clone() }
    }
}

/// A look that is taken back and done again by running a recipe, not by patches.
pub struct Rerun {
    pub undo: Recipe,
    pub redo: Recipe,
}

pub struct HistoryEntry {
    /// Stays the same through undo and redo.
    pub id: u64,
    pub patches: Vec<Patch>,
    pub inverse: Vec<Patch>,
    pub label: String,
    pub coalesce: Option<String>,
    pub at: f64,
    /// A look at another artboard: never shown, never dirtying the file, never what Undo stops on.
    pub view: bool,
    pub rerun: Option<Rerun>,
    /// Roughly how much memory the step holds, in bytes.
    pub weight: usize,
    pub undo_ui: Option<UiPatch>,
    pub redo_ui: Option<UiPatch>,
    /// The layer drawn on and the layers picked when a step that adds, takes away or moves layers was made, for Undo to bring back with them.
    pub at_layers: Option<AtLayers>,
    /// The same as Undo found them, for Redo.
    pub then_layers: Option<AtLayers>,
}

/// The layer drawn on and the layers picked together.
#[derive(Debug, Clone, PartialEq)]
pub struct AtLayers {
    pub active: Option<String>,
    pub picks: Vec<String>,
}

/// Does a step change which layers there are, or their order? (A change inside one layer has a longer path.)
fn moves_layers(patches: &[Patch]) -> bool {
    patches.iter().any(|p| p.path.len() <= 2 && matches!(p.path.first(), Some(fl_format::patch::Seg::Key(k)) if k == "layers"))
}

/// One step as the History panel shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryStep {
    pub id: u64,
    pub label: String,
    pub at: f64,
}

/// Where a group of changes started (see [`Store::start_group`]).
pub struct GroupMark {
    from_id: u64,
    tag: Option<String>,
    /// Ids of the steps Redo held when the group started.
    redo: Vec<u64>,
}

/// The document before a change, worked out from the change's inverse only when somebody asks.
pub struct Before<'a> {
    now: &'a Value,
    inverse: &'a [Patch],
    made: std::cell::OnceCell<Value>,
}

impl Before<'static> {
    /// A document before a change that is already known (for a settler run on its own, as the tests do).
    pub fn given(doc: Value) -> Before<'static> {
        static NOTHING: Value = Value::Null;
        let made = std::cell::OnceCell::new();
        let _ = made.set(doc);
        Before { now: &NOTHING, inverse: &[], made }
    }
}

impl<'a> Before<'a> {
    pub fn get(&self) -> &Value {
        self.made.get_or_init(|| {
            let mut d = self.now.clone();
            let _ = apply_patches(&mut d, self.inverse);
            d
        })
    }
}

/// What a change did, for a settler that only wants to look at what it touched.
pub struct SettleContext<'a> {
    /// The patches of the change itself (not of earlier settlers, except for a settler added with `add_last_settler`).
    pub patches: &'a [Patch],
    pub before: &'a Before<'a>,
    /// Byte arrays the settler's fix needs made (a pixel drawing it copies or adds). The store makes them if the fix lands.
    pub blob_copies: &'a std::cell::RefCell<Vec<crate::doc::BlobCopy>>,
}

/// Keeps the document consistent after a change: returns what else to change, or None. Joins the same step.
pub type Settler = Box<dyn Fn(&Value, &SettleContext) -> Option<Box<dyn FnOnce(&mut Draft)>>>;
/// Refuses a change that would be lost or reach where it should not: the sentence to say why, or None.
pub type Guard = Box<dyn Fn(&Before, &Value, &[Patch]) -> Option<String>>;

/// A document edited inside the open one (a tile), with the open document and its history put aside meanwhile.
struct Nested {
    tag: String,
    parent: Value,
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    ui: (f64, Option<String>, Vec<String>, f64, f64, f64),
    follow: Option<FollowMemory>,
    merge: Box<dyn Fn(&Value, &Value) -> Value>,
}

/// A whole drawing put aside while another one is in front: its document, pictures, undo and redo, view and the number that names it.
/// What belongs to the person and not the drawing (tool, colours, brush, onion skin) stays in the store.
pub struct Parked {
    doc: Value,
    blobs: Blobs,
    ui: UiState,
    undo_stack: Vec<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    nested: Option<Nested>,
    follow: Option<FollowMemory>,
    uid: u64,
    doc_version: u64,
    hot: std::collections::HashSet<String>,
    hot_all: bool,
}

impl std::fmt::Debug for Parked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Parked({:?})", self.name())
    }
}

impl Parked {
    /// The drawing as it would be saved (what is open inside it, a tile say, merged in).
    pub fn root_doc(&self) -> std::borrow::Cow<'_, Value> {
        match &self.nested {
            None => std::borrow::Cow::Borrowed(&self.doc),
            Some(n) => std::borrow::Cow::Owned((n.merge)(&n.parent, &self.doc)),
        }
    }
    pub fn pictures(&self) -> &Blobs {
        &self.blobs
    }
    pub fn ui(&self) -> &UiState {
        &self.ui
    }
    /// The file it was opened from or saved to.
    pub fn file_path(&self) -> Option<&str> {
        self.ui.file_path.as_deref()
    }
    pub fn dirty(&self) -> bool {
        self.ui.dirty
    }
    /// The drawing's own id (not the tab's).
    pub fn doc_id(&self) -> &str {
        self.root_ref().get("id").and_then(Value::as_str).unwrap_or("")
    }
    pub fn name(&self) -> &str {
        self.root_ref().get("name").and_then(Value::as_str).unwrap_or("")
    }
    fn root_ref(&self) -> &Value {
        match &self.nested {
            None => &self.doc,
            Some(n) => &n.parent,
        }
    }
    /// How many changes the drawing had when it was put aside, for matching a save that was cut from it.
    pub fn doc_version(&self) -> u64 {
        self.doc_version
    }
    pub fn can_undo(&self) -> bool {
        self.undo_stack.iter().any(|e| !e.view)
    }
    pub fn can_redo(&self) -> bool {
        self.redo_stack.iter().any(|e| !e.view)
    }
    /// Roughly the memory its undo and redo steps hold.
    pub fn history_weight(&self) -> usize {
        self.undo_stack.iter().chain(self.redo_stack.iter()).map(|e| e.weight).sum()
    }
    /// Lets go of its oldest undo steps, then its farthest redo steps, until its history holds at most `bytes` (the last few steps
    /// of each always stay). Returns how many steps went. Used to share one memory budget among the drawings open in tabs.
    pub fn trim_history_to(&mut self, bytes: usize) -> usize {
        let mut weight = self.history_weight();
        let mut gone = 0;
        while weight > bytes && self.undo_stack.len() > ALWAYS_KEEP {
            weight -= self.undo_stack.remove(0).weight;
            gone += 1;
        }
        while weight > bytes && self.redo_stack.len() > ALWAYS_KEEP {
            weight -= self.redo_stack.remove(0).weight;
            gone += 1;
        }
        gone
    }
    /// Says the drawing was saved to `path` (a save that finished while another drawing was in front).
    pub fn mark_saved(&mut self, path: &str) {
        self.ui.file_path = Some(path.to_string());
        self.ui.dirty = false;
    }
    /// Says the drawing now lives at `path`, still unsaved if it was.
    pub fn set_file_path(&mut self, path: &str) {
        self.ui.file_path = Some(path.to_string());
    }
    /// Gives it a new id (a Save as copy that finished while it was behind).
    pub fn set_doc_id(&mut self, id: &str) {
        let target = match &mut self.nested {
            Some(n) => &mut n.parent,
            None => &mut self.doc,
        };
        if let Value::Object(o) = target {
            o.insert("id".into(), Value::String(id.into()));
        }
    }
}

/// Options for [`Store::update`].
#[derive(Default)]
pub struct UpdateOpts {
    pub coalesce: Option<String>,
    pub view: bool,
    pub rerun: Option<Rerun>,
}

pub struct Store {
    doc: Value,
    pub blobs: Blobs,
    ui: UiState,
    undo_stack: Vec<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    nested: Option<Nested>,
    follow: Option<FollowMemory>,
    settlers: Vec<Settler>,
    last_settlers: Vec<Settler>,
    guards: Vec<Guard>,
    blocked: Option<String>,
    join_to: Option<u64>,
    join_at: f64,
    view_change: bool,
    /// Groups started and not yet ended.
    groups_open: usize,
    /// The Redo steps a change inside a group cleared, kept in case the group is taken back.
    parked_redo: Option<Vec<HistoryEntry>>,
    last_patches: Vec<Patch>,
    history_steps: usize,
    /// Milliseconds since 1970: the clock steps are stamped with (tests set their own).
    pub clock: Box<dyn Fn() -> f64>,
    /// How many times a whole document has been put in.
    pub loads: u64,
    /// A parked drawing was just brought back: the canvas keeps its zoom and pan instead of fitting the page (`take_restored_view`).
    restored_view: bool,
    /// How many times Undo has run, so a watcher can tell a step taken back from a step made.
    pub undos: u64,
    /// Bumped on every change, so a view can tell it needs drawing again.
    pub version: u64,
    /// Counts only the changes to the document itself (an edit, Undo, Redo, opening one), not to the look of things (frame, zoom),
    /// so a panel that draws from the document can keep what it worked out until this moves.
    pub doc_version: u64,
    /// This store's own number (see `stamp`).
    uid: u64,
    /// Vector drawings of this size (bytes of JSON) or more are kept packed while nobody is working on them (`None`: never).
    pack_min: Option<usize>,
    /// Drawings opened or made since they were last packed: the only ones that may need packing.
    hot: std::collections::HashSet<String>,
    /// Every drawing may need packing (a document just put in, or a patch that replaced the whole table).
    hot_all: bool,
}

/// The drawings a list of patches reaches into (`None` for a patch that replaces the whole table).
fn drawings_touched(patches: &[Patch], hot: &mut std::collections::HashSet<String>, all: &mut bool) {
    for p in patches {
        if p.path.first().is_some_and(|k| k.is_key("drawings")) {
            match p.path.get(1) {
                Some(id) => {
                    hot.insert(id.as_key());
                }
                None => *all = true,
            }
        }
    }
}

/// The drawings on show at `frame`: what each layer's key under the playhead holds.
fn drawings_showing(doc: &Value, frame: f64) -> std::collections::HashSet<String> {
    let mut out = std::collections::HashSet::new();
    for l in crate::doc::layers(doc) {
        if let Some(i) = crate::doc::cel_at(l, frame) {
            if let Some(id) = l["cels"][i].get("drawingId").and_then(Value::as_str) {
                out.insert(id.to_string());
            }
        }
    }
    out
}

fn system_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}

/// `runStep` in place: a step that is rerun runs its recipe; any other applies its patches. Returns the patches.
fn run_step(doc: &mut Value, e: &HistoryEntry, undo: bool) -> Vec<Patch> {
    if let Some(r) = &e.rerun {
        let (p, _) = produce(doc, |d| if undo { (r.undo)(d) } else { (r.redo)(d) });
        return p;
    }
    let (patches, opposite) = if undo { (&e.inverse, &e.patches) } else { (&e.patches, &e.inverse) };
    let _ = apply_keeping_quiet(doc, patches, opposite);
    patches.clone()
}

impl Store {
    pub fn new(doc: Value) -> Self {
        let ui = initial_ui(&doc);
        // FRAMELING_PACK_ALL=1 packs every vector drawing there is, the way a huge document would be: how the tests look for a place
        // that reads a drawing without asking for it.
        let pack_min = std::env::var_os("FRAMELING_PACK_ALL").map(|_| 0);
        let mut store = Store {
            doc,
            blobs: Blobs::new(),
            ui,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            nested: None,
            follow: None,
            settlers: Vec::new(),
            last_settlers: Vec::new(),
            guards: Vec::new(),
            blocked: None,
            join_to: None,
            join_at: 0.0,
            view_change: false,
            groups_open: 0,
            parked_redo: None,
            last_patches: Vec::new(),
            history_steps: DEFAULT_HISTORY_STEPS,
            clock: Box::new(system_ms),
            loads: 0,
            restored_view: false,
            undos: 0,
            version: 0,
            doc_version: 0,
            uid: NEXT_STORE_ID.fetch_add(1, Ordering::Relaxed),
            pack_min,
            hot: Default::default(),
            hot_all: pack_min.is_some(),
        };
        store.compact();
        store
    }

    /// A number that names the document as it stands right now: it is new after every edit, Undo, Redo and open, and no other store
    /// ever has the same. Never 0. A cache that wants to know a drawing is the same one it made something from can ask this instead of
    /// going through the drawing.
    pub fn stamp(&self) -> u64 {
        (self.uid << 40) ^ (self.doc_version + 1)
    }

    pub fn doc(&self) -> &Value {
        &self.doc
    }
    pub fn ui(&self) -> &UiState {
        &self.ui
    }

    pub fn add_settler(&mut self, s: Settler) {
        self.settlers.push(s);
    }
    /// A settler that runs after all the others, whatever order they were added in, and is given the change's patches
    /// plus everything the earlier settlers did (variations needs to see what pairs did to the original).
    pub fn add_last_settler(&mut self, s: Settler) {
        self.last_settlers.push(s);
    }
    pub fn add_guard(&mut self, g: Guard) {
        self.guards.push(g);
    }
    /// The sentence of the last refused change, taken (the app shows it as a note).
    pub fn take_blocked(&mut self) -> Option<String> {
        self.blocked.take()
    }

    /// The patches of the newest change (an edit, Undo or Redo), for anything that mirrors the document elsewhere.
    pub fn last_patches(&self) -> &[Patch] {
        &self.last_patches
    }
    /// True when the newest change was only a look at another artboard.
    pub fn last_change_was_view(&self) -> bool {
        self.view_change
    }

    /// Preferences says how many steps to keep. Lowering it drops the oldest straight away.
    pub fn set_history_steps(&mut self, n: f64) {
        self.history_steps = n.clamp(HISTORY_STEPS_RANGE.0, HISTORY_STEPS_RANGE.1).round() as usize;
        self.trim_history();
    }
    pub fn history_steps(&self) -> usize {
        self.history_steps
    }

    fn weigh(&self, p: &[Patch]) -> usize {
        weigh_patches(p, &self.blobs)
    }

    /// Changes the document. `label` names the step ("Undo Draw stroke").
    pub fn update(&mut self, label: &str, recipe: impl FnOnce(&mut Draft), opts: UpdateOpts) {
        let (mut patches, mut inverse) = produce(&mut self.doc, recipe);
        if patches.is_empty() {
            return;
        }
        for g in &self.guards {
            let before = Before { now: &self.doc, inverse: &inverse, made: Default::default() };
            if let Some(why) = g(&before, &self.doc, &patches) {
                let _ = apply_patches(&mut self.doc, &inverse);
                self.blocked = Some(why);
                return;
            }
        }
        let own_len = patches.len();
        let mut settled = false;
        let copies = std::cell::RefCell::new(Vec::new());
        let ordinary = self.settlers.len();
        for (at, s) in self.settlers.iter().chain(self.last_settlers.iter()).enumerate() {
            // The last ones see what the earlier settlers did as well as the change itself.
            let seen = if at < ordinary { own_len } else { patches.len() };
            // Every inverse so far, newest first, takes the document as it is now back to before the change.
            let fix = {
                let before = Before { now: &self.doc, inverse: &inverse, made: Default::default() };
                let ctx = SettleContext { patches: &patches[..seen], before: &before, blob_copies: &copies };
                s(&self.doc, &ctx)
            };
            let Some(fix) = fix else {
                copies.borrow_mut().clear();
                continue;
            };
            {
                let (p2, i2) = produce(&mut self.doc, fix);
                if p2.is_empty() {
                    copies.borrow_mut().clear();
                    continue;
                }
                for c in copies.borrow_mut().drain(..) {
                    c.apply(&mut self.blobs);
                }
                settled = true;
                patches.extend(p2);
                inverse.splice(0..0, i2);
            }
        }
        let now = (self.clock)();
        let w = self.weigh(&patches) + self.weigh(&inverse);
        let join_to = self.join_to.take();
        let last = self.undo_stack.last_mut();
        let joining = !opts.view && join_to.is_some() && last.as_ref().is_some_and(|l| Some(l.id) == join_to) && now - self.join_at < JOIN_MS;
        match last {
            Some(last) if joining => {
                last.patches.extend(patches.iter().cloned());
                last.inverse.splice(0..0, inverse);
                last.at = now;
                last.label = label.to_string();
                last.coalesce = opts.coalesce;
                last.weight += w;
            }
            Some(last) if opts.coalesce.is_some() && !opts.view && last.coalesce == opts.coalesce && now - last.at < COALESCE_MS => {
                last.patches.extend(patches.iter().cloned());
                last.inverse.splice(0..0, inverse);
                last.at = now;
                last.weight += w;
            }
            _ if opts.rerun.is_some() && opts.view && !settled => {
                self.undo_stack.push(HistoryEntry { id: next_id(), patches: Vec::new(), inverse: Vec::new(), label: label.to_string(), coalesce: None, at: now, view: true, rerun: opts.rerun, weight: RERUN_WEIGHT, undo_ui: None, redo_ui: None, at_layers: None, then_layers: None });
            }
            _ => {
                self.undo_stack.push(HistoryEntry { id: next_id(), patches: patches.clone(), inverse, label: label.to_string(), coalesce: opts.coalesce, at: now, view: opts.view, rerun: None, weight: w, undo_ui: None, redo_ui: None, at_layers: None, then_layers: None });
            }
        }
        // Joined and dragged-out changes keep what the first of them found.
        if !opts.view && moves_layers(&patches) {
            let now = self.at_layers();
            if let Some(last) = self.undo_stack.last_mut().filter(|l| l.at_layers.is_none()) {
                last.at_layers = Some(now);
            }
        }
        self.trim_history();
        if self.groups_open > 0 && self.parked_redo.is_none() && !self.redo_stack.is_empty() {
            self.parked_redo = Some(std::mem::take(&mut self.redo_stack));
        }
        self.redo_stack.clear();
        self.last_patches = patches;
        if self.pack_min.is_some() {
            drawings_touched(&self.last_patches, &mut self.hot, &mut self.hot_all);
            self.compact();
        }
        self.view_change = opts.view;
        // Looking around leaves the file as clean as it was.
        if !opts.view {
            self.ui.dirty = true;
        }
        self.version += 1;
        self.doc_version += 1;
    }

    /// Changes the document without a step in the history (somebody else's notes). False while a tile is open, or when nothing changed.
    pub fn update_quiet(&mut self, recipe: impl FnOnce(&mut Draft)) -> bool {
        if self.nested.is_some() {
            return false;
        }
        let (patches, _) = produce(&mut self.doc, recipe);
        if patches.is_empty() {
            return false;
        }
        self.last_patches = patches;
        self.view_change = false;
        self.ui.dirty = true;
        self.version += 1;
        self.doc_version += 1;
        true
    }

    /// The next change joins the step just made, so the two are one Undo (a stroke that had to make a layer first).
    pub fn join_next(&mut self, undo_ui: Option<UiPatch>, redo_ui: Option<UiPatch>) {
        let last = self.undo_stack.last_mut();
        self.join_to = last.as_ref().filter(|l| !l.view).map(|l| l.id);
        self.join_at = (self.clock)();
        if let Some(last) = last {
            if undo_ui.is_some() {
                last.undo_ui = undo_ui;
            }
            if redo_ui.is_some() {
                last.redo_ui = redo_ui;
            }
        }
    }

    /// Stops waiting for a change to join. If none came, the waiting step is taken back quietly (no Redo). True when it did that.
    pub fn end_join(&mut self) -> bool {
        let id = self.join_to.take();
        let Some(id) = id else { return false };
        if self.undo_stack.last().map(|l| l.id) != Some(id) {
            return false;
        }
        let last = self.undo_stack.pop().expect("checked above");
        let _ = apply_patches(&mut self.doc, &last.inverse);
        self.after_history(Some(last.inverse.clone()));
        if let Some(u) = &last.undo_ui {
            self.set_ui(u.clone());
        }
        true
    }

    /// Starts a group: everything from now until `end_group` or `abort_group` becomes one step, or none.
    pub fn start_group(&mut self) -> GroupMark {
        if let Some(last) = self.undo_stack.last_mut() {
            last.coalesce = None;
        }
        self.join_to = None;
        self.groups_open += 1;
        GroupMark { from_id: peek_id(), tag: self.nested.as_ref().map(|n| n.tag.clone()), redo: self.redo_stack.iter().map(|e| e.id).collect() }
    }

    /// Where the group's steps start in the undo stack, when they are all steps of the open drawing.
    fn group_start(&self, mark: &GroupMark) -> Option<usize> {
        if self.nested.as_ref().map(|n| &n.tag) != mark.tag.as_ref() {
            return None;
        }
        let mut at = self.undo_stack.len();
        while at > 0 && self.undo_stack[at - 1].id >= mark.from_id {
            at -= 1;
        }
        (at < self.undo_stack.len()).then_some(at)
    }

    /// Ends the group by folding its steps into one, named `label`. Returns how many it folded (0 when nothing changed).
    pub fn end_group(&mut self, mark: &GroupMark, label: &str) -> usize {
        self.close_group();
        let Some(at) = self.group_start(mark) else { return 0 };
        let n = self.undo_stack.len() - at;
        if self.undo_stack[at..].iter().any(|e| e.view || e.rerun.is_some()) {
            return n;
        }
        let at_layers = self.undo_stack[at..].iter().find_map(|e| e.at_layers.clone());
        let rest: Vec<HistoryEntry> = self.undo_stack.drain(at + 1..).collect();
        let now = (self.clock)();
        let first = &mut self.undo_stack[at];
        for e in rest {
            first.patches.extend(e.patches);
            first.inverse.splice(0..0, e.inverse);
            first.weight += e.weight;
        }
        first.at_layers = at_layers;
        first.label = label.to_string();
        first.coalesce = None;
        first.at = now;
        n
    }

    /// Ends the group by taking everything it did back, as if it never happened. Redo is as it was. Returns how many steps.
    pub fn abort_group(&mut self, mark: GroupMark) -> usize {
        // The Redo a change in the group cleared belongs to the outermost group.
        let parked = if self.groups_open <= 1 { self.parked_redo.take() } else { None };
        self.close_group();
        let Some(at) = self.group_start(&mark) else {
            if parked.is_some() {
                self.parked_redo = parked;
            }
            return 0;
        };
        let steps: Vec<HistoryEntry> = self.undo_stack.drain(at..).collect();
        let mut patches = Vec::new();
        for e in steps.iter().rev() {
            patches.extend(run_step(&mut self.doc, e, true));
        }
        // Redo goes back to what it held when the group started.
        // Redo goes back to what it held when the group started, less any step redone since (it is done now).
        if let Some(p) = parked {
            self.redo_stack = p;
        }
        self.redo_stack.retain(|e| mark.redo.contains(&e.id));
        self.after_history(Some(patches));
        steps.len()
    }

    fn close_group(&mut self) {
        self.groups_open = self.groups_open.saturating_sub(1);
        if self.groups_open == 0 {
            self.parked_redo = None;
        }
    }

    /// Changes the view's state (no undo). Moving the playhead keeps the selection on the same shapes in the next key.
    pub fn set_ui(&mut self, p: UiPatch) {
        let was_frame = self.ui.frame;
        let was_layer = self.ui.active_layer_id.clone();
        let was_selection = self.ui.selection.clone();
        let was_elsewhere = (!self.ui.elsewhere.is_empty() && p.elsewhere.is_none()).then(|| self.ui.elsewhere.clone());
        p.apply(&mut self.ui);
        if let Some(gone) = was_elsewhere.filter(|_| p.selection.is_some() || self.ui.active_layer_id != was_layer || self.ui.frame != was_frame) {
            self.ui.elsewhere.clear();
            // The layer picks the pick made go with it; ones picked in the layer list as well stay.
            let made = |id: &String| was_layer.as_ref() == Some(id) || gone.iter().any(|(l, _)| l == id);
            if p.layer_picks.is_none() && self.ui.layer_picks.iter().all(made) {
                self.ui.layer_picks.clear();
            }
        }
        if let Some(frame) = p.frame {
            if frame != was_frame && p.selection.is_none() && self.ui.active_layer_id == was_layer {
                if let Some((sel, mem)) = follow_selection(&self.doc, self.ui.active_layer_id.as_deref(), &was_selection, was_frame, frame, self.follow.as_ref()) {
                    self.ui.selection = sel;
                    self.follow = Some(mem);
                }
            }
            // The playhead moved on: what was open behind it can be packed again.
            if frame != was_frame {
                self.compact_with(false);
            }
        }
        self.version += 1;
    }

    /// Changes view state that [`UiPatch`] doesn't cover (colours, the brush, onion skins).
    pub fn set_ui_with(&mut self, f: impl FnOnce(&mut UiState)) {
        f(&mut self.ui);
        self.version += 1;
    }

    pub fn can_undo(&self) -> bool {
        self.undo_stack.iter().any(|e| !e.view)
    }
    pub fn can_redo(&self) -> bool {
        self.redo_stack.iter().any(|e| !e.view)
    }
    fn last_real(stack: &[HistoryEntry]) -> Option<&HistoryEntry> {
        stack.iter().rev().find(|e| !e.view)
    }
    pub fn undo_label(&self) -> Option<&str> {
        Self::last_real(&self.undo_stack).map(|e| e.label.as_str())
    }
    pub fn redo_label(&self) -> Option<&str> {
        Self::last_real(&self.redo_stack).map(|e| e.label.as_str())
    }

    /// Drops the oldest steps until the history is within the number asked for, and within its memory budget.
    pub fn trim_history(&mut self) {
        if self.undo_stack.len() > self.history_steps {
            let n = self.undo_stack.len() - self.history_steps;
            self.undo_stack.drain(..n);
        }
        let mut weight: usize = self.undo_stack.iter().map(|e| e.weight).sum();
        let mut drop = 0;
        while self.undo_stack.len() - drop > ALWAYS_KEEP && weight > HISTORY_BYTES {
            weight -= self.undo_stack[drop].weight;
            drop += 1;
        }
        self.undo_stack.drain(..drop);
    }

    /// How much memory the undo history holds, roughly, in bytes.
    pub fn history_weight(&self) -> usize {
        self.undo_stack.iter().map(|e| e.weight).sum()
    }

    /// Ids of the steps Undo and Redo would take next.
    pub fn history_ids(&self) -> (Option<u64>, Option<u64>) {
        (Self::last_real(&self.undo_stack).map(|e| e.id), Self::last_real(&self.redo_stack).map(|e| e.id))
    }

    /// The steps you can see: done ones oldest first, then undone ones in the order Redo would put them back.
    pub fn history_list(&self) -> (Vec<HistoryStep>, Vec<HistoryStep>) {
        let view = |e: &HistoryEntry| HistoryStep { id: e.id, label: e.label.clone(), at: e.at };
        (self.undo_stack.iter().filter(|e| !e.view).map(view).collect(), self.redo_stack.iter().rev().filter(|e| !e.view).map(view).collect())
    }

    /// Goes to just after the step `id` (or before the first, with None) in one go. False when there is no such step.
    pub fn jump_to_step(&mut self, id: Option<u64>) -> bool {
        let done_at = match id {
            None => Some(-1),
            Some(id) => self.undo_stack.iter().position(|e| e.id == id).map(|i| i as i64),
        };
        if let Some(done_at) = done_at {
            if self.undo_stack.len() as i64 - 1 == done_at {
                return true;
            }
            while self.undo_stack.len() as i64 - 1 > done_at {
                let e = self.undo_stack.pop().expect("longer than done_at");
                run_step(&mut self.doc, &e, true);
                self.redo_stack.push(e);
            }
        } else {
            let id = id.expect("None is handled above");
            if !self.redo_stack.iter().any(|e| e.id == id) {
                return false;
            }
            loop {
                let mut e = self.redo_stack.pop().expect("the step is in redo");
                run_step(&mut self.doc, &e, false);
                e.coalesce = None;
                let hit = e.id == id;
                self.undo_stack.push(e);
                if hit {
                    break;
                }
            }
        }
        self.after_history(None);
        true
    }

    /// The document as it stood just after the step `id` (or before the first, with None), changing nothing.
    pub fn doc_at_step(&self, id: Option<u64>) -> Option<Value> {
        let mut doc = self.doc.clone();
        let done_at = match id {
            None => Some(-1i64),
            Some(id) => self.undo_stack.iter().position(|e| e.id == id).map(|i| i as i64),
        };
        if let Some(done_at) = done_at {
            for i in ((done_at + 1) as usize..self.undo_stack.len()).rev() {
                run_step(&mut doc, &self.undo_stack[i], true);
            }
            return Some(doc);
        }
        let at = self.redo_stack.iter().position(|e| Some(e.id) == id)?;
        for i in (at..self.redo_stack.len()).rev() {
            run_step(&mut doc, &self.redo_stack[i], false);
        }
        Some(doc)
    }

    pub fn undo(&mut self) {
        if !self.can_undo() {
            return;
        }
        // Looks at other artboards on top go back first.
        let mut patches = Vec::new();
        let mut undo_ui = None;
        let found = self.at_layers();
        let mut back = None;
        self.join_to = None;
        self.undos += 1;
        loop {
            let mut e = self.undo_stack.pop().expect("can_undo");
            if e.at_layers.is_some() {
                e.then_layers = Some(found.clone());
                back = e.at_layers.clone();
            }
            patches.extend(run_step(&mut self.doc, &e, true));
            if e.undo_ui.is_some() {
                undo_ui = e.undo_ui.clone();
            }
            let view = e.view;
            self.redo_stack.push(e);
            if !view {
                break;
            }
        }
        self.after_history(Some(patches));
        self.go_to_layers(back);
        if let Some(u) = undo_ui {
            self.set_ui(u);
        }
    }

    pub fn redo(&mut self) {
        if !self.can_redo() {
            return;
        }
        // Looks that come before the step go first, so it lands on the artboard it was made on.
        let mut patches = Vec::new();
        let mut redo_ui = None;
        let mut back = None;
        loop {
            let mut e = self.redo_stack.pop().expect("can_redo");
            patches.extend(run_step(&mut self.doc, &e, false));
            if e.redo_ui.is_some() {
                redo_ui = e.redo_ui.clone();
            }
            e.coalesce = None;
            back = e.then_layers.clone().or(back);
            let view = e.view;
            self.undo_stack.push(e);
            if !view {
                break;
            }
        }
        self.after_history(Some(patches));
        self.go_to_layers(back);
        if let Some(u) = redo_ui {
            self.set_ui(u);
        }
    }

    fn at_layers(&self) -> AtLayers {
        AtLayers { active: self.ui.active_layer_id.clone(), picks: self.ui.layer_picks.clone() }
    }

    /// Goes back to the layer that was drawn on and the layers that were picked, those that are there.
    fn go_to_layers(&mut self, to: Option<AtLayers>) {
        let Some(to) = to else { return };
        let here = |id: &str| crate::doc::find_layer(&self.doc, Some(id)).is_some();
        let picks: Vec<String> = to.picks.iter().filter(|p| here(p)).cloned().collect();
        let active = to.active.filter(|a| here(a)).map(Some);
        self.set_ui(UiPatch { active_layer_id: active, layer_picks: Some(picks), ..Default::default() });
    }

    /// After Undo or Redo: keeps the selected shapes that are still there.
    fn after_history(&mut self, patches: Option<Vec<Patch>>) {
        self.view_change = false;
        if let Some(p) = patches {
            self.last_patches = p;
        }
        if self.pack_min.is_some() {
            drawings_touched(&self.last_patches, &mut self.hot, &mut self.hot_all);
            self.compact();
        }
        let keep = existing_selection(&self.doc, self.ui.active_layer_id.as_deref(), self.ui.frame, &self.ui.selection);
        if keep.len() != self.ui.selection.len() {
            self.ui.selection = keep;
        }
        self.ui.dirty = true;
        self.version += 1;
        self.doc_version += 1;
    }

    /// Edits another document for a while (a tile), with its own history. The open one waits until `exit_nested`.
    pub fn enter_nested(&mut self, doc: Value, tag: &str, merge: Box<dyn Fn(&Value, &Value) -> Value>, ui: Option<UiPatch>) {
        if self.nested.is_some() {
            self.exit_nested();
        }
        let u = &self.ui;
        let parent = std::mem::replace(&mut self.doc, doc);
        self.nested = Some(Nested {
            tag: tag.to_string(),
            parent,
            undo: std::mem::take(&mut self.undo_stack),
            redo: std::mem::take(&mut self.redo_stack),
            ui: (u.frame, u.active_layer_id.clone(), u.selection.clone(), u.zoom, u.pan_x, u.pan_y),
            follow: self.follow.take(),
            merge,
        });
        self.ui.frame = 0.0;
        self.ui.selection.clear();
        self.ui.active_layer_id = top_layer_id(&self.doc);
        self.ui.playing = false;
        if let Some(p) = ui {
            p.apply(&mut self.ui);
        }
        self.version += 1;
        self.doc_version += 1;
    }

    /// Goes back to the open document. Returns the nested document as it was left (the caller merges it).
    pub fn exit_nested(&mut self) -> Option<Value> {
        let n = self.nested.take()?;
        let child = std::mem::replace(&mut self.doc, n.parent);
        self.undo_stack = n.undo;
        self.redo_stack = n.redo;
        self.follow = n.follow;
        let (frame, layer, selection, zoom, pan_x, pan_y) = n.ui;
        let ui = &mut self.ui;
        (ui.frame, ui.active_layer_id, ui.selection, ui.zoom, ui.pan_x, ui.pan_y, ui.playing) = (frame, layer, selection, zoom, pan_x, pan_y, false);
        self.version += 1;
        self.doc_version += 1;
        Some(child)
    }

    /// What is being edited inside the open document ("tile:3"), or None.
    pub fn nested_tag(&self) -> Option<&str> {
        self.nested.as_ref().map(|n| n.tag.as_str())
    }

    /// The open document as it would be saved, with whatever is edited inside it merged in.
    pub fn root_doc(&self) -> std::borrow::Cow<'_, Value> {
        match &self.nested {
            None => std::borrow::Cow::Borrowed(&self.doc),
            Some(n) => std::borrow::Cow::Owned((n.merge)(&n.parent, &self.doc)),
        }
    }

    /// The undo and redo steps, for saving in the file (redo with the next step last). None when there are none or a
    /// tile is open. Steps that are rerun are left out for now (their patches come from running the recipe; not yet ported).
    pub fn history_for_save(&self) -> Option<(Vec<Step>, Vec<Step>)> {
        if self.nested.is_some() || (self.undo_stack.is_empty() && self.redo_stack.is_empty()) {
            return None;
        }
        let step = |e: &HistoryEntry| Step { label: e.label.clone(), at: e.at, patches: e.patches.clone(), inverse: e.inverse.clone(), view: e.view };
        Some((self.undo_stack.iter().filter(|e| e.rerun.is_none()).map(step).collect(), self.redo_stack.iter().filter(|e| e.rerun.is_none()).map(step).collect()))
    }

    /// Keeps the vector drawings nobody is working on packed (see `fl_format::packed`): the memory a big document takes drops to a
    /// fraction, and reading a drawing is the same as ever. Drawings of `min_bytes` of JSON or more; call this once the document is in.
    pub fn enable_packing(&mut self, min_bytes: usize) {
        self.pack_min = Some(min_bytes);
        self.hot_all = true;
        self.compact();
    }

    /// Is packing on?
    pub fn packing(&self) -> bool {
        self.pack_min.is_some()
    }

    /// Packs the drawings that were opened or made and are not on show at the playhead or in the change just made. Cheap when
    /// there are none (nearly always). Returns how many were packed.
    pub fn compact(&mut self) -> usize {
        self.compact_with(true)
    }

    /// `compact`; `after_change` says the change just made is still being looked at, so what it touched stays open.
    fn compact_with(&mut self, after_change: bool) -> usize {
        let Some(min) = self.pack_min else { return 0 };
        if self.nested.is_some() || (!self.hot_all && self.hot.is_empty()) {
            return 0;
        }
        let has_variations = self.doc.get("artboards").and_then(Value::as_array).is_some_and(|b| b.iter().any(|a| a.get("variationOf").is_some_and(|v| v.as_str().is_some_and(|s| !s.is_empty()))));
        if has_variations {
            // Variations compare drawing with drawing, so a document with one keeps them all open.
            fl_format::packed::unpack_all(&mut self.doc);
            self.hot.clear();
            self.hot_all = false;
            return 0;
        }
        let mut touched = std::collections::HashSet::new();
        let (mut ignore_hot, mut ignore_all) = (std::collections::HashSet::new(), false);
        if after_change {
            drawings_touched(&self.last_patches, &mut ignore_hot, &mut ignore_all);
        }
        touched.extend(ignore_hot);
        let showing = drawings_showing(&self.doc, self.ui.frame);
        let keep = |id: &str| touched.contains(id) || showing.contains(id);
        let n = if self.hot_all {
            fl_format::packed::pack_except(&mut self.doc, &keep, min)
        } else {
            let ids: Vec<String> = self.hot.iter().filter(|id| !keep(id)).cloned().collect();
            fl_format::packed::pack_ids(&mut self.doc, &ids, min)
        };
        // What stayed open (on show, or just changed) is looked at again next time.
        let stay: std::collections::HashSet<String> = match (&self.doc.get("drawings"), self.hot_all) {
            (Some(Value::Object(ds)), true) => ds.iter().filter(|(id, d)| keep(id) && !fl_format::packed::is_stub(d)).map(|(id, _)| id.clone()).collect(),
            _ => self.hot.iter().filter(|id| keep(id)).cloned().collect(),
        };
        self.hot = stay;
        self.hot_all = false;
        if n >= 64 {
            // A document was just squeezed: its old tree is garbage, and the system should have the memory back.
            fl_format::packed::release_memory();
        }
        n
    }

    /// Replaces the whole document (new or opened file). Clears history, unless the file carried its own.
    pub fn load(&mut self, doc: Value, blobs: Blobs, file_path: Option<String>, history: Option<RestoredHistory>) {
        self.nested = None;
        self.follow = None;
        self.blobs = blobs;
        let entry = |s: Step, blobs: &Blobs| HistoryEntry { id: next_id(), weight: weigh_patches(&s.patches, blobs) + weigh_patches(&s.inverse, blobs), patches: s.patches, inverse: s.inverse, label: s.label, coalesce: None, at: s.at, view: s.view, rerun: None, undo_ui: None, redo_ui: None, at_layers: None, then_layers: None };
        match history {
            Some(h) => {
                let (undo, redo) = h.as_stacks(self.history_steps);
                self.undo_stack = undo.into_iter().map(|s| entry(s, &self.blobs)).collect();
                self.redo_stack = redo.into_iter().map(|s| entry(s, &self.blobs)).collect();
            }
            None => {
                self.undo_stack.clear();
                self.redo_stack.clear();
            }
        }
        self.trim_history();
        self.loads += 1;
        self.restored_view = false;
        let u = std::mem::replace(&mut self.ui, initial_ui(&doc));
        let ui = &mut self.ui;
        ui.file_path = file_path;
        (ui.color, ui.fill_color, ui.stroke_on, ui.active_well, ui.brush, ui.tool, ui.loop_playback, ui.ping_pong, ui.onion) = (u.color, u.fill_color, u.stroke_on, u.active_well, u.brush, u.tool, u.loop_playback, u.ping_pong, u.onion);
        self.doc = doc;
        self.join_to = None;
        self.hot.clear();
        self.hot_all = true;
        self.last_patches.clear();
        self.compact();
        self.version += 1;
        self.doc_version += 1;
    }

    /// Is the store in the middle of something that a drawing must not be swapped out from under (a group of changes, a step waiting to be joined)?
    pub fn swap_refused(&self) -> bool {
        self.groups_open > 0 || self.parked_redo.is_some()
    }

    /// Puts the open drawing aside and leaves an empty page in the store, which the caller fills at once (`load`). None while a group of
    /// changes is open: switch between gestures, not in the middle of one.
    pub fn park(&mut self) -> Option<Parked> {
        if self.swap_refused() {
            return None;
        }
        let blank = Parked {
            doc: Value::Null,
            blobs: Blobs::new(),
            ui: initial_ui(&Value::Null),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            nested: None,
            follow: None,
            uid: NEXT_STORE_ID.fetch_add(1, Ordering::Relaxed),
            doc_version: self.doc_version,
            hot: Default::default(),
            hot_all: false,
        };
        self.unpark(blank).ok()
    }

    /// Brings a parked drawing to the front and hands back the one that was there. Nothing is read from disk or rebuilt: the document, its
    /// pictures, undo and redo, frame, selection, zoom and pan come back as they were left. Err (the drawing handed back) while a group of
    /// changes is open. The tool, the colours and the brush stay as the person has them.
    pub fn unpark(&mut self, incoming: Parked) -> Result<Parked, Parked> {
        if self.swap_refused() {
            return Err(incoming);
        }
        // What is nobody's business to carry over: a step waiting to be joined, the last change's patches.
        self.join_to = None;
        self.last_patches.clear();
        self.view_change = false;
        self.blocked = None;
        // Squeeze what can be squeezed before it sits there (a drawing that is open is only packed once nobody is looking at it).
        self.compact_with(false);
        let Parked { doc, blobs, ui, undo_stack, redo_stack, nested, follow, uid, doc_version, hot, hot_all } = incoming;
        // A drawing that was put away before anybody saw it (opened beside others in one go) has no view to keep: its page gets fitted.
        let seen = ui.zoom != 1.0 || ui.pan_x != 0.0 || ui.pan_y != 0.0;
        let mut leaving_ui = ui;
        // The person's own settings stay; the drawing's own go with it.
        std::mem::swap(&mut leaving_ui, &mut self.ui);
        let keep = &leaving_ui;
        let ui = &mut self.ui;
        (ui.tool, ui.color, ui.fill_color, ui.stroke_on, ui.active_well, ui.brush, ui.loop_playback, ui.ping_pong, ui.onion) = (keep.tool.clone(), keep.color.clone(), keep.fill_color.clone(), keep.stroke_on, keep.active_well.clone(), keep.brush.clone(), keep.loop_playback, keep.ping_pong, keep.onion.clone());
        ui.playing = false;
        let out = Parked {
            doc: std::mem::replace(&mut self.doc, doc),
            blobs: std::mem::replace(&mut self.blobs, blobs),
            ui: leaving_ui,
            undo_stack: std::mem::replace(&mut self.undo_stack, undo_stack),
            redo_stack: std::mem::replace(&mut self.redo_stack, redo_stack),
            nested: std::mem::replace(&mut self.nested, nested),
            follow: std::mem::replace(&mut self.follow, follow),
            uid: std::mem::replace(&mut self.uid, uid),
            doc_version: self.doc_version,
            hot: std::mem::replace(&mut self.hot, hot),
            hot_all: std::mem::replace(&mut self.hot_all, hot_all),
        };
        // The count only ever goes up, so a cache that watches it alone still sees a different drawing; the stamp differs by number anyway.
        self.doc_version = self.doc_version.max(doc_version) + 1;
        self.loads += 1;
        self.version += 1;
        self.restored_view = seen;
        Ok(out)
    }

    /// True once after a parked drawing was brought back (the canvas then keeps the view it had).
    pub fn take_restored_view(&mut self) -> bool {
        std::mem::take(&mut self.restored_view)
    }

    /// Gives the open document a new id (no undo step), for a Save as copy.
    pub fn set_doc_id(&mut self, id: &str) {
        let target = match &mut self.nested {
            Some(n) => &mut n.parent,
            None => &mut self.doc,
        };
        if let Value::Object(o) = target {
            o.insert("id".into(), Value::String(id.into()));
        }
        self.version += 1;
        self.doc_version += 1;
    }

    pub fn mark_saved(&mut self, file_path: &str) {
        self.set_ui(UiPatch { file_path: Some(Some(file_path.into())), dirty: Some(false), ..Default::default() });
    }
}
