//! The dock on the screen: the state a window shows it with (what is being carried, where the pointer can drop, the menu, the name box),
//! and the calls that tie the model, the panels and the shell together. The zones and tabs are drawn in `view.rs`, the floating
//! windows in `floats.rs`, what lies over everything in `overlays.rs`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use egui::{Context, Pos2, Rect, Ui, Vec2, ViewportId, pos2};
use fl_doc::registry::Registry;
use fl_doc::store::Store;

use super::drag::{AreaInfo, DragKind, DragState, HitEl, StripInfo, target_at_els, Hit};
use super::fit::Folds;
use super::info::Info;
use super::lock::LockKind;
use super::menus::Menu;
use super::toolrail::plan::ToolTable;
use super::toolrail::ui::RailUi;
use super::toast::Toast;
use super::model::*;
use super::panel::{Panel, PanelCx, Panels};
use super::state::{DockModel, PanelMeta};
use crate::app::shell::Shell;
use crate::app::shell::theme::{Look, Metrics, Palette};

/// What commands and the screen share, kept apart from the model so a command can ask for a name box or the panel list without the
/// screen being drawn.
#[derive(Default)]
pub struct Shared {
    /// The panels are put away for room to draw (Hide all panels). Not kept: a new session starts with them back.
    pub away: Cell<bool>,
    /// The panel last clicked in or tabbed into, which the "this panel" commands act on.
    pub last_panel: RefCell<Option<String>>,
    pub picker: Cell<bool>,
    pub ask: RefCell<Option<Ask>>,
    /// Notes a command wants said at the bottom of the window, and menu acts it wants done (a command has no window to draw in).
    pub notes: RefCell<Vec<String>>,
    pub pending: RefCell<Vec<super::menus::Act>>,
    /// What the person answered about the windows when putting the panels back, waiting to be done (the choices store answers later).
    pub back_answers: RefCell<Vec<String>>,
    /// The remembered answer about windows is to leave them (kept from the choices store each frame, so a menu can say whether anything would change).
    pub leave_windows: Cell<bool>,
    /// The rail's commands, asked for and waiting to be done; and what they need to know to be on or ticked.
    pub rail_cmds: RefCell<Vec<String>>,
    pub mirror: RefCell<super::toolrail::commands::Mirror>,
}

/// A name box wanted: for a panel, a window, or a new workspace.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Panel(String),
    Float(String),
    SaveWorkspace,
    /// A group of the tool rail.
    ToolGroup(String),
}

/// A place a drop can land, recorded as the zones, tab bars and windows are drawn (in screen coordinates, so a drop can cross windows).
#[derive(Clone, Debug)]
pub struct Region {
    pub rect: Rect,
    pub edge: Option<Zone>,
    pub strip: Option<(Rect, StripInfo)>,
    pub area: Option<AreaInfo>,
    /// A floating window's whole box: when the pointer is in one, nothing under it counts.
    pub in_float: Option<String>,
}

/// A panel or window being carried.
#[derive(Clone, Debug)]
pub struct Drag {
    pub state: DragState,
    /// The window the pointer went down in (it keeps the pointer while the button is held).
    pub from: ViewportId,
    /// For a window carried by its title bar: which one.
    pub float: Option<String>,
}

/// A window being moved by the system (by its title bar). The system gives no pointer events while it does, so what the window does
/// (where it is, when it stops) says where the pointer is and when it let go.
#[derive(Clone, Debug)]
pub struct FloatMove {
    pub id: String,
    /// Where in the window the pointer took hold.
    pub grab: Vec2,
    pub last: Option<Rect>,
    pub changed: Instant,
    pub moved: bool,
}

#[derive(Clone, Debug)]
pub struct ZoneSplit {
    pub zone: Zone,
    pub start_size: f64,
    pub start: f32,
}

#[derive(Clone, Debug)]
pub struct GroupSplit {
    pub zone: Zone,
    pub boundary: usize,
    pub start_first: f64,
    pub start: f32,
    pub extent: f32,
}

#[derive(Default)]
pub struct UiState {
    pub drag: Option<Drag>,
    pub regions: Vec<Region>,
    pub prev_regions: Vec<Region>,
    pub zone_split: Option<ZoneSplit>,
    pub group_split: Option<GroupSplit>,
    pub menu: Option<Menu>,
    pub more: Option<(Zone, usize)>,
    pub folds_x: Folds,
    pub folds_y: Folds,
    pub float_moves: HashMap<String, FloatMove>,
    pub picker_query: String,
    pub picker_cur: usize,
    pub rename_text: String,
    pub rename_open: Option<Ask>,
    /// Where the main window's picture starts on the screen (its inner top left), when the system says.
    pub origin: Vec2,
    /// Floating windows that were closed by the system's own button: told to the model next frame.
    pub closed: Vec<String>,
    pub save_at: Option<Instant>,
    /// What the screens looked like when each window was last seen: the size of its monitor.
    pub screens: HashMap<String, Vec2>,
    /// The text of the last note about a float that could not be placed, so it is said once.
    pub noted: bool,
    /// The main window's canvas room and where the Panels button is, for the drop bands and the list that hangs from it.
    pub canvas: Option<Rect>,
    pub panels_button: Option<Rect>,
    /// Where the window being drawn starts on the screen, so a drop can cross windows.
    pub cur_origin: Vec2,
    /// Where each floating window really is (the system's say), and the box last handed to it.
    pub float_rects: HashMap<String, Rect>,
    pub float_sent: HashMap<String, (f32, f32, f32, f32)>,
    pub box_dirty: Option<Instant>,
    pub float_age: HashMap<String, u32>,
    /// The monitor each window was on when the dock was last saved (read from the file).
    pub saved_screens: HashMap<String, Rect>,
    /// The three boxes the tool rail's drop rules read, as last drawn.
    pub rail_geo: Option<super::toolrail::drop::RailGeometry>,
    pub toast: Option<Toast>,
    /// The Properties sections that are folded, and the one that was last asked for.
    pub folded: std::collections::HashSet<String>,
    /// How far the right side's rail is scrolled, and how tall its places were last time.
    pub rail_scroll: f32,
    pub rail_content: f32,
    /// A splitter or a window's grip has the keyboard (this frame, and the one the shell will read keys in next).
    pub moving_now: bool,
    pub last_section: Option<String>,
    /// A section that was just asked for: Properties scrolls it into view once.
    pub scroll_to: Option<String>,
    /// How tall each Properties section was last frame (header and body), for working out where a dragged one lands.
    pub sect_h: HashMap<String, f32>,
    /// How far down its header the pointer took hold of the section being dragged.
    pub sect_grab: f32,
    /// A section was drawn following the pointer this frame, so the little chip that follows it is left out.
    pub reorder_live: bool,
    /// The section that was being reordered last frame: when it lands, it is not asked for (opened, scrolled to) as a new one.
    pub sect_was: Option<String>,
    /// Sections a tutorial step wants in view: opened, then scrolled to together once their places are known.
    pub reveal: Vec<String>,
    pub reveal_seen: Vec<Rect>,
    /// The sections asked for go to the top of the list, whatever their size.
    pub reveal_top: bool,
    /// A section asked for at the top is asked for again for a few more frames: a section is measured as it is drawn, so it grows
    /// after the first scroll and the first landing is a little off.
    pub reveal_hold: Option<(String, u8)>,
    /// The right side is Properties (or the rail): one group, never Top and Bottom ones. Set as the main window draws.
    pub one_group_right: bool,
    /// Whether the floating windows were last told to stay above the main window.
    pub floats_on_top: Option<bool>,
}

pub struct Dock {
    pub model: Rc<RefCell<DockModel>>,
    pub shared: Rc<Shared>,
    pub panels: Panels,
    pub info: Info,
    /// id -> (title, icon), from the registry.
    pub titles: HashMap<String, (String, String)>,
    pub st: UiState,
    /// The tool rail: what it shows, what is carried on it, the pull-out.
    pub rail: RailUi,
}

/// What a frame draws with.
pub struct Env<'a> {
    pub shell: &'a mut Shell,
    pub store: &'a Rc<RefCell<Store>>,
}

/// The look a frame draws with, taken once so the drawing code doesn't ask the shell for it again and again.
#[derive(Clone)]
pub struct Skin {
    pub pal: Palette,
    pub look: Look,
    pub m: Metrics,
    pub locked: bool,
}

/// A panel that answers a right-click with a menu of its own (the timeline's rows) says so for this frame, so the dock doesn't open its
/// panel menu on top of it. The panel calls this while it draws; the dock looks after the panel is drawn.
pub fn claim_right_click(ctx: &Context) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("right-click-claimed"), frame));
}

pub fn right_click_claimed(ctx: &Context) -> bool {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<u64>(egui::Id::new("right-click-claimed"))) == Some(frame)
}

impl Dock {
    /// The dock for the panels the registry knows, with the layout that was saved (or the one that comes with the app).
    pub fn new(registry: &Registry, saved: Option<&serde_json::Value>) -> Dock {
        let defs = registry.all_panels();
        let metas: Vec<PanelMeta> = defs.iter().map(|p| PanelMeta::from_def(p)).collect();
        let mut model = DockModel::from_saved(saved, metas, IdGen::live());
        model.sync_panels();
        let info = Info::load();
        let saved_screens = saved.and_then(|s| s.get("floatScreens")).and_then(serde_json::Value::as_object).map(|o| {
            o.iter().filter_map(|(id, v)| Some((id.clone(), Rect::from_min_size(pos2(v["x"].as_f64()? as f32, v["y"].as_f64()? as f32), Vec2::new(v["w"].as_f64()? as f32, v["h"].as_f64()? as f32))))).collect::<HashMap<_, _>>()
        }).unwrap_or_default();
        let mut panels = Panels::default();
        let rows: Vec<(String, String, String, String)> = defs.iter().map(|p| (p.id.clone(), p.title.clone(), p.icon.clone(), info.info_for(&p.id, &p.title).blurb)).collect();
        panels.fill_placeholders(&rows);
        let titles = defs.iter().map(|p| (p.id.clone(), (p.title.clone(), p.icon.clone()))).collect();
        let rail = RailUi::new(ToolTable::new(registry.all_tools()));
        Dock { model: Rc::new(RefCell::new(model)), shared: Rc::new(Shared::default()), panels, info, titles, st: UiState { saved_screens, ..UiState::default() }, rail }
    }

    /// A panel that comes after the start (a plugin's shape section in Properties): the dock lists it, places it, and draws `body` for it.
    pub fn add_panel(&mut self, def: &fl_doc::registry::PanelDef, info: super::info::PanelInfo, body: Box<dyn Panel>) {
        {
            let mut m = self.model.borrow_mut();
            if !m.panels.iter().any(|p| p.id == def.id) {
                m.panels.push(PanelMeta::from_def(def));
            }
            m.sync_panels();
        }
        self.info.register(&def.id, info);
        self.titles.insert(def.id.clone(), (def.title.clone(), def.icon.clone()));
        self.panels.plug(body);
    }

    /// Takes such a panel away again.
    pub fn remove_panel(&mut self, id: &str) {
        {
            let mut m = self.model.borrow_mut();
            m.panels.retain(|p| p.id != id);
            m.sync_panels();
        }
        self.panels.unplug(id);
        self.titles.remove(id);
    }

    /// A tool came or went (a plugin's, or a feature switched): the rail looks at the registry again.
    pub fn sync_tools(&mut self, registry: &fl_doc::registry::Registry) {
        let now = registry.all_tools();
        let same = now.len() == self.rail.table.tools.len() && now.iter().zip(&self.rail.table.tools).all(|(a, b)| a.id == b.id);
        if !same {
            self.rail.table = ToolTable::new(now);
        }
    }

    /// Plugs a part's panel in, in place of its placeholder.
    pub fn plug(&mut self, p: Box<dyn Panel>) {
        self.titles.entry(p.id().to_string()).or_insert_with(|| (p.title().to_string(), p.icon().to_string()));
        self.panels.plug(p);
    }

    pub fn title_of(&self, layout: &Layout, id: &str) -> String {
        name_of(layout, id, self.titles.get(id).map_or(id, |t| t.0.as_str()))
    }

    pub fn icon_of(&self, id: &str) -> String {
        self.titles.get(id).map(|t| t.1.clone()).unwrap_or_else(|| "help".into())
    }

    pub fn skin(&self, shell: &Shell) -> Skin {
        Skin { pal: shell.palette().clone(), look: shell.look(), m: shell.look().metrics(), locked: self.model.borrow().is_locked(LockKind::Panels) }
    }

    // ------------------------------------------------------------ saving

    /// Writes the dock out when something asked for it (a call that persists, or a window let go).
    pub fn save_if_due(&mut self, shell: &mut Shell) {
        let due = std::mem::take(&mut self.model.borrow_mut().save_due);
        if due {
            self.st.save_at = Some(Instant::now());
            let mut v = self.model.borrow().saved_json();
            // Which screen each window is on, so a window left on a screen that is gone can be told from one that was moved.
            if let (Some(mons), Some(o)) = (super::screens::monitors(1.0), v.as_object_mut()) {
                let screens: serde_json::Map<String, serde_json::Value> = self.st.float_rects.iter().map(|(id, r)| {
                    let m = mons[super::screens::monitor_of(*r, &mons)];
                    (id.clone(), serde_json::json!({ "x": m.min.x, "y": m.min.y, "w": m.width(), "h": m.height() }))
                }).collect();
                if !screens.is_empty() {
                    o.insert("floatScreens".into(), serde_json::Value::Object(screens));
                }
            }
            shell.set_dock_pref(v);
        }
    }

    // ------------------------------------------------------------ what is under a point

    /// Everything a drop at `p` could land on, topmost first: windows, then the bands, tab bars and zones of the main window.
    pub fn hits_at(&self, p: Pos2) -> Vec<HitEl> {
        let mut out = Vec::new();
        let mut floats = Vec::new();
        for r in self.st.prev_regions.iter().rev() {
            if !r.rect.contains(p) {
                continue;
            }
            let el = HitEl {
                in_float: r.in_float.clone(),
                edge: r.edge,
                strip: r.strip.as_ref().filter(|(sr, _)| sr.contains(p)).map(|(_, s)| s.clone()),
                area: r.area.clone(),
            };
            if r.in_float.is_some() { floats.push(el) } else { out.push(el) }
        }
        floats.extend(out);
        floats
    }

    pub fn target_at(&self, p: Pos2, exclude: Option<&str>) -> DropTarget {
        target_at_els(&self.hits_at(p), p.x as f64, p.y as f64, Hit { edges: true, strips: true, areas: true, exclude })
    }

    // ------------------------------------------------------------ carrying

    pub fn begin_panel_drag(&mut self, ctx: &Context, id: &str, label: String) {
        let at = ctx.pointer_latest_pos().unwrap_or(Pos2::ZERO);
        let state = DragState { kind: DragKind::Panel, panels: vec![id.to_string()], label, x: at.x as f64, y: at.y as f64, target: None, tools_at: None };
        self.st.drag = Some(Drag { state, from: ctx.viewport_id(), float: None });
    }

    /// Runs once a frame in the window the pointer is held in: follows the pointer, and lets go.
    pub fn follow_drag(&mut self, ctx: &Context, origin: Vec2, shell: &mut Shell) {
        let Some(d) = self.st.drag.clone() else { return };
        if d.from != ctx.viewport_id() {
            return;
        }
        ctx.request_repaint_of(ViewportId::ROOT);
        let down = ctx.input(|i| i.pointer.any_down());
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let local = ctx.pointer_latest_pos();
        let at = local.map(|p| p + origin);
        if esc {
            self.st.drag = None;
            return;
        }
        let exclude = d.float.clone();
        if let Some(p) = at {
            let target = if d.state.kind == DragKind::Group { Some(self.target_at(p, exclude.as_deref())).filter(|t| !matches!(t, DropTarget::NewFloat { .. })) } else { Some(self.target_at(p, None)) };
            if let Some(dd) = self.st.drag.as_mut() {
                dd.state.x = p.x as f64;
                dd.state.y = p.y as f64;
                dd.state.target = target;
            }
        }
        if down {
            return;
        }
        // Let go: do what the drop said.
        let d = self.st.drag.take().unwrap();
        let Some(t) = d.state.target.clone() else { return };
        let id = d.state.panels.first().cloned();
        if d.state.kind == DragKind::Panel {
            if let Some(id) = id {
                let created = self.model.borrow().layout().floats.len();
                let was_new = matches!(t, DropTarget::NewFloat { .. });
                self.model.borrow_mut().place_panel(&id, &t);
                if was_new && self.model.borrow().layout().floats.len() > created {
                    self.note_origin_unknown(shell, origin);
                }
            }
        } else if let Some(fid) = d.float {
            self.model.borrow_mut().move_float_to(&fid, &t);
        }
        ctx.request_repaint();
    }

    /// On a desktop that does not say where windows are (Wayland), a window made by a drop goes where the system puts it.
    fn note_origin_unknown(&mut self, _shell: &mut Shell, _origin: Vec2) {}

    // ------------------------------------------------------------ the frame

    /// The main window's picture: the zones around `centre`, which draws the canvas in the room left.
    pub fn show(&mut self, ui: &mut Ui, env: &mut Env, centre: &mut dyn FnMut(&mut Ui, Rect)) {
        let ctx = ui.ctx().clone();
        self.st.prev_regions = std::mem::take(&mut self.st.regions);
        // Windows record their regions in the main window's pass too (they draw first or after: either way the last pass's are kept).
        let keep: Vec<Region> = self.st.prev_regions.iter().filter(|r| r.in_float.is_some()).cloned().collect();
        self.st.regions = keep;
        let info = ctx.input(|i| i.viewport().clone());
        self.st.origin = info.inner_rect.map_or(Vec2::ZERO, |r| r.min.to_vec2());
        self.st.cur_origin = self.st.origin;
        // Windows the system closed.
        for id in std::mem::take(&mut self.st.closed) {
            self.model.borrow_mut().close_float_window(&id);
        }
        for n in std::mem::take(&mut *self.shared.notes.borrow_mut()) {
            env.shell.say(n);
        }
        let acts = std::mem::take(&mut *self.shared.pending.borrow_mut());
        for a in acts {
            self.run_act(env.shell, a);
        }
        self.finish_put_back(env.shell);
        {
            let sk = self.skin(env.shell);
            self.run_rail_commands(env, &sk);
            self.update_rail_mirror(env, &sk);
        }
        self.shared.leave_windows.set(env.shell.prefs_win.choices.remembered_choice(super::menus::PANELS_BACK_WINDOWS).as_deref() == Some("leave"));
        let skin = self.skin(env.shell);
        let avail = ui.available_rect_before_wrap();
        self.draw_main(ui, env, &skin, avail, centre);
        self.draw_overlays(&ctx, env, &skin);
        // Carrying a panel, a window or the tools: the closed hand, over everything (`body.dock-dragging *`).
        if self.st.drag.is_some() || self.rail.drag.is_some() || self.rail.carry.is_some() {
            crate::app::shell::pointer::set(&ctx, crate::app::shell::pointer::Pointer::Grabbing);
        }
        self.follow_drag(&ctx, self.st.origin, env.shell);
        self.follow_rail_carry(&ctx);
        self.follow_tool_drag(&ctx, env, &skin);
        self.follow_float_moves(&ctx, env.shell);
        self.save_if_due(env.shell);
        // What has the keyboard decides whether the shell takes the arrow keys as shortcuts next frame.
        env.shell.env.focus_moving = std::mem::take(&mut self.st.moving_now);
    }

    /// Draws one panel's body into `rect`.
    pub fn panel_body(&mut self, ui: &mut Ui, env: &mut Env, skin: &Skin, id: &str, rect: Rect) {
        // A ground under the whole panel: right-clicking anywhere that nothing in the panel answers gives the panel's menu.
        let ground = self.menu_ground(ui, rect, id, "body");
        let body = body_rect(id, rect);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(super::right::scroll_clip(body).intersect(ui.clip_rect()));
        crate::app::quests::targets::note(ui.ctx(), &format!("panel:{id}"), rect);
        let mut cx = PanelCx { store: env.store, shell: env.shell, pal: skin.pal.clone(), look: skin.look };
        if let Some(p) = self.panels.get_mut(id) {
            p.ui(&mut child, &mut cx);
        }
        // A press anywhere in a panel makes it the one the "this panel" commands act on.
        if ui.input(|i| i.pointer.any_pressed()) && ui.input(|i| i.pointer.interact_pos()).is_some_and(|p| rect.contains(p)) {
            *self.shared.last_panel.borrow_mut() = Some(id.to_string());
        }
        self.open_menu_on(ui, &ground, id);
    }

    /// A ground to lay under a panel's box before its widgets, so they sit above it and answer first (see `open_menu_on`).
    pub(super) fn menu_ground(&self, ui: &mut Ui, rect: Rect, id: &str, part: &str) -> egui::Response {
        ui.interact(rect, egui::Id::new(("panel-ground", id, part)), egui::Sense::click())
    }

    /// The panel's right-click menu, when the ground under it was right-clicked: a click on a button or field of the panel itself
    /// went to that, so only the empty parts, the headings and the words get here.
    pub(super) fn open_menu_on(&mut self, ui: &Ui, ground: &egui::Response, id: &str) {
        if !ground.secondary_clicked() || right_click_claimed(ui.ctx()) {
            return;
        }
        let at = ui.input(|i| i.pointer.interact_pos()).unwrap_or(ground.rect.left_bottom());
        self.st.menu = Some(Menu { at, ..super::menus::panel_menu(&self.model.borrow(), self, id) });
    }

    // ------------------------------------------------------------ calls the menus and commands make

    pub fn locked(&self) -> bool {
        self.model.borrow().is_locked(LockKind::Panels)
    }

    /// True (and a note) when the panels are locked and `doing` is refused.
    pub fn refuse(&self, shell: &mut Shell, doing: super::lock::Doing) -> bool {
        if !self.locked() {
            return false;
        }
        shell.say(super::lock::locked_reason(LockKind::Panels, doing));
        true
    }

    pub fn idle_for(&self, d: Duration) -> bool {
        self.st.save_at.is_none_or(|t| t.elapsed() > d)
    }
}

impl UiState {
    /// Where a window made from a menu goes: near where the menu was opened.
    pub fn menu_float_at(&self) -> Option<(f64, f64)> {
        None
    }
}

pub fn pos(x: f64, y: f64) -> Pos2 {
    pos2(x as f32, y as f32)
}

/// Panels that lay themselves out for a wide, short dock (along the bottom or top): a row of frames, a list, a grid that wraps, a picture,
/// or sections they put side by side (`dock/flow.rs`). The rest are built as one column, and get a column of readable width there
/// rather than being stretched across.
pub const FILLS_WIDTH: &[&str] = &["timeline", "help", "scripts", "preview", "quests", "notes", "clip-drawings", "quill-pet", "history", "tileset", "colors", "palette", "library", "lipsync", "layers", "effects", "particles", "artboards", "selection-numbers", "tool-options", "rig", "slices"];

/// Where a panel draws inside the room it has: all of it, unless the room is wide and short and the panel is one column.
pub fn body_rect(id: &str, rect: Rect) -> Rect {
    if FILLS_WIDTH.contains(&id) || !is_wide(rect) {
        return rect;
    }
    Rect::from_min_size(rect.min, egui::vec2(COLUMN_W, rect.height()))
}

pub use super::flow::{COLUMN_W, is_wide};

#[cfg(test)]
mod body_tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn one_column_panels_keep_a_readable_width_in_a_wide_dock() {
        let wide = Rect::from_min_size(pos2(10.0, 600.0), vec2(1200.0, 260.0));
        let side = Rect::from_min_size(pos2(1000.0, 40.0), vec2(280.0, 800.0));
        assert_eq!(body_rect("convert", wide).width(), COLUMN_W);
        assert_eq!(body_rect("convert", wide).min, wide.min);
        assert_eq!(body_rect("timeline", wide), wide, "the timeline uses the whole width");
        for id in ["layers", "effects", "artboards", "preview", "palette", "colors", "particles"] {
            assert_eq!(body_rect(id, wide), wide, "{id} lays its own sections out across the whole width");
        }
        assert_eq!(body_rect("convert", side), side, "a side dock is left as it is");
    }
}
