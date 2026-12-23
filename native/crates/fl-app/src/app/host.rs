//! The app's window: the shell around the dock, with the canvas in the middle of it. Opens a file from the command line, from the Open
//! dialog or dropped on it. The rest of the app's parts (the timeline, the tools) plug into the dock as panels (`dock.plug`), and do
//! not change this file beyond that line.

use crate::app::canvas::args::Args;
use crate::app::canvas::load::{Opened, Opening};
use crate::app::canvas::CanvasView;
use crate::app::canvas::commands::Act;
use crate::app::dock::{Dock, Env};
use crate::app::files::ctl::{After, Files, HostAction};
use fl_doc::owners::Owners;
use fl_doc::registry::Registry;
use fl_doc::store::{Store, UiPatch};
use serde_json::json;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use crate::app::shell::prefs::{ModePref, Prefs};
use crate::app::shell::Shell;
use crate::app::shell::commands::Handler;
use crate::app::timeline::TimelinePanel;
use crate::app::dock::timeline_panel::TimelineDock;

/// A page with nothing on it, for before a file is opened.
pub fn blank_doc() -> serde_json::Value {
    json!({
        "format": "frameling", "version": 5, "id": "d_blank", "name": "Untitled", "width": 1280, "height": 720, "fps": 12, "length": 1,
        "background": "#ffffff", "layers": [], "drawings": {}, "clips": [], "markers": [], "swatches": []
    })
}

/// Where a screenshot run has got to.
struct Shot {
    path: PathBuf,
    /// Frames drawn with the picture settled, so the card has really finished before it is taken.
    settled: u32,
    asked: bool,
}

pub struct App {
    /// The selection's right-click menu on the canvas, while it is open.
    sel_menu: Option<crate::app::draw::sel_menu::SelMenu>,
    /// Tile mode's neighbour slots: the menu a right-click on one of the copies opens.
    slots_ui: crate::app::tiles::slots_ui::SlotUi,
    /// Puts the timeline away on a still picture and brings it back with animation.
    still_timeline: crate::app::dock::still_timeline::StillTimeline,
    /// Quill's first-run hello.
    onboarding: crate::app::onboarding::ui::Onboarding,
    /// A name for the drawing a quest is about to put on the page, once it has.
    pending_name: Option<(String, String, std::time::Instant)>,
    /// "Meet Quill again" was chosen.
    meet: Rc<std::cell::Cell<bool>>,
    /// Pen events made on purpose (a quest's "Show me how" clicking the bucket), given to the tools with the pen's own next frame.
    scripted: Vec<fl_pen::stream::Out>,
    /// A scripted hand, for pictures and clips (`pen_script.rs`).
    pen_script: Option<crate::app::pen_script::PenScript>,
    /// What editing in the timeline needs besides the document (see `timeline::edit`).
    hub: Rc<crate::app::timeline::edit::Hub>,
    /// Shared with the shell's command handlers, which ask it whether a command is on or ticked. Never borrowed across a frame.
    pub store: Rc<RefCell<Store>>,
    pub shell: Shell,
    pub canvas: CanvasView,
    /// The grids, guides and rulers over the page.
    overlays: crate::app::canvas::overlays::Overlays,
    /// The dock's revision the menu changes were last read at.
    menus_rev: u64,
    pub dock: Dock,
    /// The window's height, for Fit layers.
    window_h: Rc<std::cell::Cell<f32>>,
    /// The timeline, which the dock shows as a panel (`TimelineDock`) and this window reads (its fit, its stats).
    pub timeline: Rc<RefCell<TimelinePanel>>,
    #[allow(dead_code)]
    pub registry: Registry,
    opening: Option<Opening>,
    /// What to tell the person about the file (opening it, or why it would not open).
    status: Option<String>,
    args: Args,
    shot: Option<Shot>,
    started: Option<f64>,
    pending_args: bool,
    scrub: Scrub,
    perf: Perf,
    /// Every raw sample the pen sends, read once a frame (`pen/`): the drawing tools read it; `--pen-debug` draws it.
    pub pen: crate::app::pen::PenInput,
    /// The brush, the pencil and the eraser (`draw/`): they read what the pen path made of the frame's samples.
    pub draw: crate::app::draw::Draw,
    /// The bone, pose and weights tools (`rig/`): they read what the pen path made of the frame's samples, as the drawing tools do.
    pub rig: crate::app::rig::Rig,
    rig_acts: Rc<crate::app::rig::actions::Acts>,
    /// The artboards (`boards/`): the panel, the Artboard tool, the pasteboard and the `artboards.*` commands.
    boards: Rc<crate::app::boards::Boards>,
    /// The font maker (`font/`): the letters as they are now, for the panel and the lines on the canvas; and its export window.
    font: Rc<crate::app::font::FontMaker>,
    font_export: crate::app::font::export::FontExport,
    /// The quests: the guide card, the ring, the badge card and the panel.
    quests: crate::app::quests::runtime::Quests,
    /// The clip flow (`flow/`): the panel and Try it.
    flow: Rc<crate::app::flow::Flow>,
    /// Moves whenever what is being drawn changed, so the canvas draws it again.
    live_ver: u64,
    /// A stroke was just lifted: its numbers are printed once the frame that settled it is over (with `--stats`).
    /// Frames left before the summary is printed (a stroke or drag was let go: the frames after it, which draw the page again, count too).
    summary_in: u8,
    /// How long putting the last stroke into the document took, in ms.
    settle_ms: f64,
    /// How long the panels and the canvas took to lay out and draw last frame, in ms.
    dock_ms: f64,
    /// New, Open, Save, the unsaved-changes question, Open recent and Recover unsaved work (`files/`).
    pub files: Files,
    /// File > Export: the Export window and its worker (`export/`).
    pub export: crate::app::export::Export,
    /// File > Import and the drop: Aseprite, layered files, pictures, sequences and video (`imports/`).
    imports: crate::app::imports::Imports,
    /// Brush files from other programs: Add brushes from a file, and the drop (`brush_import/`).
    brush_import: crate::app::brush_import::BrushImport,
    /// Swap fonts: the command raises the flag, the window (`draw/swap_ui.rs`) reads the drawing's fonts and lowers it.
    swap: crate::app::draw::swap_ui::SwapWindow,
    /// The Layer window: one layer's name, see-through, blend and effects (double-click a layer, or Layers > Layer settings).
    layer_win: crate::app::effects::layer_window::LayerWindow,
    open_swap: crate::app::draw::text_commands::OpenSwap,
    /// Performance: the settings (shared with their commands), what the graphics system said at start, and a Copy report asked for.
    perf_set: crate::app::perf::PerfHandle,
    gpu: crate::app::perf::report::GpuReport,
    copy_gpu_report: Rc<std::cell::Cell<bool>>,
    /// The remote door: the server, its log and its window, and whether it is open (for the checked command).
    door: crate::app::remote::door::Door,
    door_on: Rc<std::cell::Cell<bool>>,
    /// Commands a harness asked for some frames after the start (`--run id@N`), and the frames so far.
    delayed_runs: Vec<(u32, String)>,
    /// What the help-media harness asked for while filming (`--cmd-file`).
    feed: crate::app::cmd_feed::CmdFeed,
    frames_seen: u32,
    /// The colour boxes' gradients, and the pick they were last brought up to date for.
    grad_wells: crate::app::colours::gradients::Handle,
    last_pick: String,
    /// The tool the colour boxes last followed (`follow_tool`).
    last_tool: String,
    /// The Repeat tool's grip on a repeat's handles.
    repeat_tool: crate::app::edit::repeat_tool::RepeatTool,
    /// The colours used lately and the highlight colour the theme goes with (the Colours panel and the tools share them).
    recent: Rc<RefCell<crate::app::colours::Recent>>,
    start_pair: crate::app::colours::StartPair,
    /// The pencil's and eraser's sizes and the pen options the Tool options panel changes, and the version of them last copied over.
    tool_state: Rc<RefCell<crate::app::tool_options::ToolState>>,
    /// The Pixel workspace is showing (the Palette panel shows colours A and B).
    wells: Rc<std::cell::Cell<bool>>,
    tool_version: u64,
    /// What a tool holds that Undo takes back before the drawing (a shape's points not yet placed): tools plug in here (`edit/`).
    /// Whether a lasso or polygon is left open, which Undo takes a corner back from first.
    lasso_open: Rc<std::cell::Cell<bool>>,
    undo_hooks: Rc<crate::app::edit::UndoHooks>,
    /// What the placing commands share, and Canvas size and speed (`edit/`).
    edit_state: Rc<crate::app::edit::state::EditState>,
    page_settings: crate::app::edit::page_settings::PageSettings,
    snap_options: crate::app::snap::options::SnapOptions,
    /// The fourth pass of small commands and the windows they open (`help_cmds.rs`).
    more: crate::app::help_cmds::More,
    pass6: crate::app::more6::Pass6,
    /// The thin bar along the bottom.
    status_bar: crate::app::status::StatusBar,
    saved_window: crate::app::edit::saved::SavedWindow,
    edge_card: crate::app::edit::edge_card::EdgeCard,
    rotate_card: crate::app::edit::rotate_card::RotateCard,
    tone_card: crate::app::edit::tone_card::ToneCard,
    brushes: Rc<crate::app::brushes::Library>,
    /// What the UI remembered for the next launch, as last seen.
    last_remembered: Option<serde_json::Value>,
    /// What every tool's size was last frame, so a change on one can spread to the rest (`tool_options/size_link.rs`).
    size_link: crate::app::tool_options::size_link::SizeLink,
    offset_card: crate::app::edit::offset_card::OffsetCard,
    /// Notes the Notes tool started and the pin each belongs to, once the question was answered.
    note_pins: std::rc::Rc<std::cell::RefCell<Vec<(f64, f64, String)>>>,
    /// Marks the pen finished and where each belongs, once the question was answered.
    /// The card of the open note, and the markers that open it.
    note_card: crate::app::notes::card::Card,
    mark_pins: std::rc::Rc<std::cell::RefCell<Vec<(serde_json::Value, String)>>>,
    /// The tool wheel: a ring of twelve places opened by a held key or a pen button (`app/wheel`).
    wheel: crate::app::wheel::Wheel,
    /// The colour wheel, the tool wheel's sibling: a ring of colours opened by Shift and the backtick key or a pen button. It is the same ring
    /// with its places made from the recent colours and the drawing's own (`wheel/colours.rs`), and `last_look` holds them as it last drew them.
    colour_wheel: crate::app::wheel::Wheel,
    /// The colours on the ring the last time it was drawn, in order (what a pick takes from).
    colour_ring: Vec<Option<String>>,
    /// Colours you have pinned to places of the colour wheel (`colour-wheel.json`).
    colour_pins: crate::app::wheel::colours::Pins,
    /// A tool or a colour is being carried toward a wheel, which is open to drop it on.
    stroke_line_card: crate::app::edit::stroke_line_card::StrokeLineCard,
    /// Sound: import, the rows in the timeline, hearing it as it plays (`sound/`).
    sound: Rc<crate::app::sound::Sound>,
    /// Lip sync: the commands, the panel and its two windows (`lipsync/`).
    lipsync: Rc<crate::app::lipsync::LipSync>,
    /// Looking for updates, telling the makers, and what a crash leaves (`release/`).
    release: crate::app::release::Release,
    /// Send with a code, Receive with a code, live review and its card (`sharing/`).
    sharing: crate::app::sharing::Sharing,
    /// Plugins and Scripts: the Plugins page, the question before one comes in, its commands, panels and guides, and the Scripts panel (`plugins/`).
    plugins: Rc<crate::app::plugins::Plugins>,
    /// The streaming parts: the audience gate, votes, guesses, the prompt jar, dares, Twitch and Stream control (`stream/`).
    stream: Rc<crate::app::stream::Stream>,
    /// Recolour the whole drawing: the window with the palette beside its picker (`colours/recolour.rs`).
    recolour: crate::app::colours::recolour::RecolourWindow,
    /// The Timers panel's clock, chime and cheer (`timers/`).
    timers: crate::app::timers::Timers,
    /// A tablet's buttons, keys and dials, and what they do (`tablet/`).
    tablet: Rc<RefCell<crate::app::tablet::Tablet>>,
    /// The tile workspace: the Tileset panel, the tile tools' state and the commands (`tiles/`).
    tiles: crate::app::tiles::TileHub,
    /// What tile mode was when the tile state and the view last agreed.
    tile_sync: bool,
    /// The document the tile state is for (a new one starts it afresh).
    tile_loads: u64,
    ways: Rc<crate::app::ways::Ways>,
    /// Turn into pixels and Turn into shapes (`convert/`).
    convert: Rc<crate::app::convert::Convert>,
    /// The picture tip editor (`brushes/tip_editor.rs`).
    tip_editor: crate::app::brushes::tip_editor::TipEditor,
}

/// A tool or colour carried toward a wheel: which wheel it is for, and when the wheel opened.
#[derive(Clone)]

/// A scrub along the timeline for the pictures of a clip.
#[derive(Default)]
struct Scrub {
    step: usize,
    settle: u32,
    asked: bool,
    saved: Arc<AtomicUsize>,
}

/// What a performance run has measured.
#[derive(Default)]
struct Perf {
    frames: u32,
    worst: f64,
    total: f64,
    over20: u32,
    done: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Args) -> App {
        fl_text::fonts::find_system_fonts_soon();
        let registry = Registry::new(Owners::new());
        let canvas = CanvasView::new();
        canvas.register(&registry);
        let store = Rc::new(RefCell::new(Store::new(blank_doc())));
        // A big drawing nobody is working on is kept squeezed (`fl_format::packed`): `FRAMELING_NO_PACK=1` turns that off.
        if std::env::var_os("FRAMELING_NO_PACK").is_none() {
            fl_format::packed::set_release_hook(crate::app::release_memory);
            store.borrow_mut().enable_packing(fl_format::packed::MIN_PACK_BYTES);
        }
        // New paper tooth pictures get a few milliseconds a frame, so zooming a drawing full of chalk stays smooth and sharpens as it settles.
        fl_render::tooth::set_slice_ms(std::env::var("FRAMELING_TOOTH_SLICE_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(8.0));
        // A picture can ask for a theme without touching the person's settings file.
        let mut shell = match args.theme.as_deref() {
            Some(t) => Shell::with_prefs(&cc.egui_ctx, Prefs { theme: if t == "light" { ModePref::Light } else { ModePref::Dark }, ..Prefs::default() }, false),
            None => Shell::new(&cc.egui_ctx),
        };
        // For pictures of the shell: a few commands that work, beside the greyed ones.
        if let Some(v) = std::env::var_os("FRAMELING_SHELL_DEMO") {
            shell.register_demo(v == "all", |id| log::info!("ran {id}"));
        }
        shell.add_native_features();
        hand_over(&registry, &mut shell, &store);
        let mut draw = crate::app::draw::Draw::new();
        // From the shell's registry: it holds the tools already, where `registry` may not yet. Empty, no stroke would find its other half.
        draw.tool_layers = shell.registry.all_tools().iter().map(|t| (t.id.clone(), t.layers.clone())).collect();
        debug_assert!(draw.tool_layers.contains_key("shade"), "the tools are registered before the canvas asks which layers they draw on");
        // The tile workspace: its state is shared by the tools, the panel, the options and the commands.
        let tile_hub = crate::app::tiles::TileHub::default();
        draw.tile.tiles = tile_hub.tiles.clone();
        crate::app::tiles::commands::register(&mut shell.commands, &store, &tile_hub, &shell.prefs_win.choices);
        crate::app::draw::commands::register(&mut shell.commands, &store, &shell.prefs_win.choices, &shell.asks, &draw.cmds, &draw.clip_has);
        let tool_state = Rc::new(RefCell::new(crate::app::tool_options::ToolState::load()));
        // The brush, colours, looping and onion skin come back as they were left.
        {
            let mut b = store.borrow_mut();
            let saved = fl_doc::ui_memory::read_remembered(&tool_state.borrow().remembered(), &fl_doc::store::initial_ui(b.doc()));
            if saved.as_object().is_some_and(|o| !o.is_empty()) {
                let keep_onion = shell.prefs_win.choices.current_choice("memory.onion").as_deref() != Some("fresh");
                b.set_ui_with(|ui| fl_doc::ui_memory::apply_remembered(ui, &saved, keep_onion));
            }
            // Colours nobody has picked yet start as the Starting colours preference says (black and white unless it says otherwise).
            if saved.get("color").is_none() {
                let (a, bb) = crate::app::colours::start_pair_of(shell.prefs.start_colours.id(), shell.palette());
                b.set_ui_with(|ui| fl_doc::colour::reset_colours(ui, &a, &bb));
            }
        }
        let wells = Rc::new(std::cell::Cell::new(false));
        crate::app::draw::pixel::commands::register(&mut shell.commands, &store, &tool_state, &draw.cmds);
        crate::app::draw::pixel::brush_cmds::register(&mut shell.commands, &store, &tool_state, &shell.asks);
        // The file commands replace the canvas's plain Open: they know about unsaved work and the recent list.
        let files = Files::new(&cc.egui_ctx, store.clone(), shell.prefs_win.choices.clone());
        files.register(&mut shell);
        // Undo, Redo and Go back or forward 10 steps, with the step named in the menu and the palette.
        let undo_hooks = Rc::new(crate::app::edit::UndoHooks::default());
        let lasso_open = Rc::new(std::cell::Cell::new(false));
        // A press still in hand is called off first of all.
        undo_hooks.plug(Rc::new(crate::app::edit::PressInHand { pressing: draw.pressing.clone(), cmds: draw.cmds.clone() }));
        undo_hooks.plug(Rc::new(crate::app::edit::OpenLasso { open: lasso_open.clone(), cmds: draw.cmds.clone() }));
        // Corners of a collision shape are taken back one at a time before the drawing is.
        undo_hooks.plug(Rc::new(crate::app::edit::OpenLasso { open: draw.tile.shape.draft_open.clone(), cmds: draw.cmds.clone() }));
        // A transform that is open and changed is put back before the drawing's own last step is.
        undo_hooks.plug(Rc::new(crate::app::draw::transform::PutBackFirst { open: draw.xf.open.clone(), cmds: draw.cmds.clone() }));
        // Pasted or moved pixels still floating go back before the drawing's last step does.
        undo_hooks.plug(Rc::new(crate::app::edit::FloatingPixels { open: draw.px.float_open.clone(), cmds: draw.cmds.clone() }));
        crate::app::edit::register(&mut shell.commands, &store, &undo_hooks);
        let mut export = crate::app::export::Export::new(&cc.egui_ctx, store.clone());
        export.register(&mut shell);
        let imports = crate::app::imports::Imports::new(&cc.egui_ctx, store.clone(), shell.prefs_win.choices.clone());
        imports.register(&mut shell);
        let brush_import = crate::app::brush_import::BrushImport::new(&cc.egui_ctx);
        brush_import.register(&mut shell);
        let sharing = crate::app::sharing::Sharing::new(&cc.egui_ctx, store.clone(), shell.prefs_win.choices.clone());
        sharing.register(&mut shell);
        shell.enable_blur();
        let timeline = Rc::new(RefCell::new(TimelinePanel::new()));
        timeline.borrow().register(&mut shell.commands);
        let overlays = crate::app::canvas::overlays::Overlays::new();
        crate::app::canvas::overlays::register(&mut shell.commands, &overlays, &store);
        let camera_shared = {
            let (acts, shared) = canvas.handles();
            crate::app::draw::gestures::camera::register(&mut shell.commands, &store, &shell.asks, &acts, &shared);
            shared
        };
        // Editing in the timeline: the remembered answers and toasts it needs, and every edit command.
        let hub = crate::app::timeline::edit::Hub::new(shell.prefs_win.choices.clone(), shell.asks.clone());
        timeline.borrow_mut().set_hub(hub.clone());
        // Sound: the audio commands, and the rows under the layers.
        let sound = crate::app::sound::Sound::new(&cc.egui_ctx, store.clone(), hub.clone());
        crate::app::sound::commands::register(&mut shell.commands, &sound);
        timeline.borrow_mut().sounds = Some(Rc::new(RefCell::new(crate::app::sound::rows::Rows::new(sound.clone()))));
        crate::app::timeline::edit::commands::register(&mut shell.commands, &store, &timeline, &hub);
        // Copy, Cut and Paste mean the keys while the pointer is over the timeline.
        {
            let (tl, hub) = (timeline.clone(), hub.clone());
            shell.clipboard_route = Some(Rc::new(move |id| {
                if !tl.try_borrow().map(|p| p.frames_hot).unwrap_or(false) {
                    return None;
                }
                match id {
                    "edit.copy" => Some("timeline.copyKeys"),
                    "edit.cut" => Some("timeline.cutKeys"),
                    "edit.paste" => hub.clip.borrow().is_some().then_some("timeline.pasteKeys"),
                    _ => None,
                }
            }));
        }
        let mut dock = Dock::new(&shell.registry, shell.dock_pref());
        // The Tool options panel starts closed now that the tool bar has its main settings. A saved layout that is still the app's own is
        // tidied the first time; one the person arranged stays, and so does a panel they open again afterwards.
        if !shell.prefs.tool_options_tidied {
            shell.prefs.tool_options_tidied = true;
            shell.prefs_changed();
            dock.model.borrow_mut().close_untouched_tool_options();
        }
        dock.register_commands(&mut shell);
        // A part with a panel of its own plugs it in here, in place of the placeholder.
        dock.plug(Box::new(TimelineDock::new(timeline.clone())));
        let lipsync = crate::app::lipsync::LipSync::new(&cc.egui_ctx, store.clone(), hub.clone(), sound.clone(), dock.model.clone());
        crate::app::lipsync::commands::register(&mut shell.commands, &lipsync);
        dock.plug(Box::new(crate::app::lipsync::panel::LipSyncPanel::new(lipsync.clone())));
        let plugins = crate::app::plugins::Plugins::new(&cc.egui_ctx, store.clone(), hub.clone());
        plugins.register(&mut shell);
        dock.plug(Box::new(crate::app::plugins::scripts::ScriptsPanel::new(plugins.clone())));
        let recent = Rc::new(RefCell::new(crate::app::colours::Recent::load()));
        let start_pair = Rc::new(RefCell::new(crate::app::colours::start_pair_of(shell.prefs.start_colours.id(), shell.palette())));
        let grad_wells = crate::app::colours::gradients::load();
        crate::app::colours::register(&mut shell.commands, &store, start_pair.clone(), &grad_wells, &shell.prefs_win.choices, &wells);
        dock.plug(Box::new(crate::app::colours::ColoursPanel::new(recent.clone(), start_pair.clone(), grad_wells.clone(), wells.clone())));
        dock.plug(Box::new(crate::app::layers::LayersPanel::new(hub.clone())));
        dock.plug(Box::new(crate::app::effects::EffectsPanel::new(hub.clone())));
        crate::app::effects::commands::register(&mut shell.commands, &store, &hub, &dock.model);
        dock.plug(Box::new(crate::app::particles::panel::ParticlesPanel::new()));
        crate::app::particles::commands::register(&mut shell.commands, &store, &shell.prefs_win.choices, &shell.asks, &dock.model);
        dock.plug(Box::new(crate::app::history::HistoryPanel));
        dock.plug(Box::new(crate::app::help::panel::HelpPanel::new()));
        // Bones: the commands, the Rig panel and the tools' options (the tools themselves are fed from the pen, below).
        let rig = crate::app::rig::Rig::new();
        let rig_acts = crate::app::rig::actions::Acts::new(store.clone(), rig.tools.clone(), shell.prefs_win.choices.clone(), hub.clone(), crate::app::draw::kinds::kinds());
        crate::app::rig::commands::register(&mut shell.commands, &rig_acts);
        dock.plug(Box::new(crate::app::rig::panel::RigPanel::new(rig_acts.clone())));
        // Artboards and the clip flow: their commands, panels and the tool.
        let boards = crate::app::boards::Boards::new(store.clone(), crate::app::draw::kinds::kinds());
        crate::app::boards::commands::register(&mut shell.commands, &boards, &shell.prefs_win.choices);
        crate::app::draw::pixel::way_cmds::register(&mut shell.commands, &boards, &shell.asks);
        let ways = crate::app::ways::Ways::new(boards.clone(), shell.asks.clone());
        crate::app::ways::register(&mut shell.commands, &ways);
        let convert = {
            let tl = timeline.clone();
            crate::app::convert::Convert::new(store.clone(), shell.asks.clone(), Rc::new(move || tl.try_borrow().ok().and_then(|t| t.tl.clip_id.clone())))
        };
        crate::app::convert::register(&mut shell.commands, &convert);
        dock.plug(Box::new(crate::app::convert::panel::ConvertPanel::new(convert.clone())));
        dock.plug(Box::new(crate::app::boards::panel::ArtboardsPanel::new(boards.clone())));
        let flow = crate::app::flow::Flow::new(fl_doc::flow_ops::FlowOps::new(store.clone(), shell.prefs_win.choices.clone()), timeline.clone());
        {
            let model = dock.model.clone();
            crate::app::flow::commands::register(&mut shell.commands, &flow, Rc::new(move || model.borrow_mut().show_panel("clip-flow")));
        }
        dock.plug(Box::new(crate::app::flow::panel::FlowPanel::new(flow.clone())));
        {
            let (open, has) = (dock.model.clone(), dock.model.clone());
            dock.plug(Box::new(crate::app::timeline::clip_panel::ClipPanel::new(timeline.clone(), hub.clone(), Rc::new(move || open.borrow_mut().show_panel("clip-flow")), Rc::new(move || has.borrow().panel("clip-flow").is_some()))));
        }
        dock.plug(Box::new(crate::app::edit::symbol_panel::SymbolPanel::new(store.clone(), hub.clone())));
        dock.plug(Box::new(crate::app::camera::panel::CameraPanel::new(store.clone(), hub.clone(), camera_shared)));
        dock.plug(Box::new(crate::app::library::panel::LibraryPanel::new(store.clone(), hub.clone(), draw.cmds.clone())));
        {
            let trim = Rc::new(crate::app::edit::trim_panel::TrimShared::default());
            crate::app::edit::trim_panel::register(&mut shell.commands, &store, &hub, &trim);
            crate::app::edit::animation_cmds::register(&mut shell.commands, &store, &hub);
            crate::app::help_cmds::register_reference(&mut shell.commands, &store, &hub);
            dock.plug(Box::new(crate::app::edit::trim_panel::TrimPanel::new(store.clone(), hub.clone(), trim)));
        }
        {
            let model = dock.model.clone();
            crate::app::timeline::edit::symbols::register(&mut shell.commands, &store, &timeline, &hub, Rc::new(move |id: &str| model.borrow_mut().show_panel(id)));
        }
        let font = crate::app::font::FontMaker::new(store.clone(), boards.clone(), true);
        crate::app::font::register(&mut shell, &font);
        let font_export = crate::app::font::export::FontExport::new(font.clone());
        font_export.register(&mut shell);
        dock.plug(Box::new(crate::app::font::panel::FontPanel::new(font.clone())));
        dock.plug(Box::new(crate::app::draw::pixel::slices_panel::SlicesPanel::new(boards.clone(), tool_state.clone(), draw.slice.picked.clone())));
        dock.plug(Box::new(crate::app::draw::text_panel::TextPanel::new(crate::app::tool_options::ToolOptionsPanel::for_text_panel(tool_state.clone(), shell.prefs_win.choices.clone()), draw.cmds.clone())));
        let brushes = crate::app::brushes::Library::new(store.clone(), tool_state.clone(), shell.asks.clone(), cc.egui_ctx.clone(), shell.prefs_win.choices.clone());
        let brushes_for_editor = brushes.clone();
        {
            let model = dock.model.clone();
            crate::app::brushes::commands::register(&mut shell.commands, &shell.registry, &brushes, &store, Rc::new(move |id: &str| model.borrow_mut().show_panel(id)), &draw.cmds);
        }
        let edit_state = Rc::new(crate::app::edit::state::EditState::default());
        dock.plug(Box::new(crate::app::tool_options::ToolOptionsPanel::new(tool_state.clone(), shell.prefs_win.choices.clone()).with_boards(boards.clone()).with_rig(rig_acts.clone()).with_view(overlays.opts.clone()).with_library(brushes.clone()).with_tiles(tile_hub.clone()).with_marks(draw.marks.clone()).with_numbers(edit_state.clone(), draw.cmds.clone())));
        dock.plug(Box::new(crate::app::tiles::panel::TilesetPanel::new(tile_hub.clone())));
        let pal_reqs: crate::app::palette::Reqs = Default::default();
        dock.plug(Box::new(crate::app::palette::PalettePanel::new(shell.prefs_win.choices.clone(), recent.clone(), wells.clone(), grad_wells.clone()).with_reqs(pal_reqs.clone())));
        {
            let model = dock.model.clone();
            crate::app::palette::commands::register(&mut shell.commands, &store, &shell.asks, &pal_reqs, Rc::new(move |id: &str| model.borrow_mut().show_panel(id)));
        }
        let find_drawing = Rc::new(std::cell::Cell::new(false));
        dock.plug(Box::new(crate::app::drawings::DrawingsPanel::new(timeline.clone(), hub.clone(), find_drawing.clone())));
        dock.register_drawings(&mut shell, find_drawing);
        // Align, Position and size, the Repeat set and Grow, shrink and feather: commands for the drawing tools, and their Properties sections.
        crate::app::edit::commands::register(&mut shell.commands, &store, &draw.cmds, &dock.model, &edit_state, &shell.asks.clone(), &cc.egui_ctx);
        dock.plug(Box::new(crate::app::edit::panels::AlignPanel::new(store.clone(), draw.cmds.clone(), edit_state.clone())));
        dock.plug(Box::new(crate::app::edit::panels::PositionPanel::new(store.clone(), draw.cmds.clone(), edit_state.clone())));
        dock.plug(Box::new(crate::app::edit::repeat_panel::RepeatPanel::new(store.clone(), draw.cmds.clone())));
        crate::app::tool_options::line_cmds::register(&mut shell.commands, &store, &tool_state);
        crate::app::tool_options::misc_cmds::register(&mut shell.commands, &store, &tool_state, &shell.prefs_win.choices, &shell.asks, start_pair.clone());
        let quests = crate::app::quests::runtime::Quests::new(store.clone(), crate::app::quests::runtime::Hooks { tool_state: tool_state.clone(), dock: dock.model.clone() });
        quests.register(&mut shell);
        // "Meet Quill again": the hello from the first start, on any day.
        crate::app::plugins::feature_cmds::register(&mut shell.commands, &shell.plugins_link, &shell.prefs_win.choices, &shell.asks);
        let more = crate::app::help_cmds::More::new(&mut shell, dock.model.clone(), store.clone(), overlays.opts.clone(), hub.clone());
        let mut pass6 = crate::app::more6::Pass6::new(&mut shell, store.clone());
        pass6.set_marks(draw.marks.clone());
        dock.plug(Box::new(crate::app::more6::pet::QuillPetPanel::new(pass6.pet.clone(), store.clone())));
        {
            let centre = more.centre.clone();
            dock.plug(Box::new(crate::app::notes::NotesPanel::new(store.clone(), hub.clone(), more.notes.clone(), Rc::new(move || centre.get()))));
        }
        let snap_options = crate::app::snap::options::SnapOptions::new(overlays.opts.clone(), store.clone());
        crate::app::snap::commands::register(&mut shell.commands, &overlays.opts, &store, &snap_options.open);
        let meet = Rc::new(std::cell::Cell::new(false));
        {
            let m = meet.clone();
            shell.commands.register("help.meetQuill", Handler::new(move || m.set(true)));
        }
        // The Tool wheel command opens the ring where the pointer is, left open to click a place (holding the key does the rest).
        let wheel = crate::app::wheel::Wheel::new(crate::app::wheel::places::load());
        {
            let ask = wheel.ask.clone();
            shell.commands.register("view.toolWheel", Handler::new(move || ask.set(true)));
        }
        let colour_wheel = crate::app::wheel::Wheel::new(Default::default());
        {
            let ask = colour_wheel.ask.clone();
            shell.commands.register("view.colourWheel", Handler::new(move || ask.set(true)));
        }
        dock.plug(Box::new(crate::app::quests::panel::QuestsPanel::new(quests.st.clone())));
        crate::app::tool_options::mirror_ui::register(&mut shell.commands, &tool_state, &shell.asks);
        crate::app::draw::media::commands::register(&mut shell.commands, &store, &tool_state);
        {
            let shared = crate::app::preview::Shared::load();
            let model = dock.model.clone();
            crate::app::preview::register(&mut shell.commands, &shared, Rc::new(move |id: &str| model.borrow_mut().show_panel(id)));
            dock.plug(Box::new(crate::app::preview::PreviewPanel::new(store.clone(), shared, boards.clone())));
        }
        crate::app::draw::flatten::register(&mut shell.commands, &draw.cmds);
        crate::app::draw::pixel::slices::register(&mut shell.commands, &store, &tool_state, &draw.slice.picked);
        crate::app::draw::dab::retouch::register(&mut shell.commands, &store, &tool_state, &draw.cmds, &shell.prefs_win.choices, &shell.asks);
        crate::app::marks::register(&mut shell.commands, &store, &hub, &draw.marks);
        crate::app::draw::gestures::record_tool::register(&mut shell.commands, &store, &draw.cmds, &draw.rec_latest, &shell.asks);
        let open_swap = crate::app::draw::text_commands::OpenSwap::default();
        crate::app::draw::text_commands::register(&mut shell.commands, &store, &shell.prefs_win.choices, &shell.asks, &open_swap);
        let (perf_set, copy_gpu_report) = (crate::app::perf::register(&mut shell.commands), Rc::new(std::cell::Cell::new(false)));
        crate::app::perf::register_report(&mut shell.commands, &copy_gpu_report);
        let gpu = cc.wgpu_render_state.as_ref().map(|s| crate::app::perf::report::GpuReport::from_adapter(&s.adapter.get_info(), crate::app::perf::report::started_off())).unwrap_or_default();
        let door = crate::app::remote::door::Door::new();
        let door_on = Rc::new(std::cell::Cell::new(false));
        crate::app::remote::register(&mut shell.commands, &door.wants(), &door_on);
        let window_h = Rc::new(std::cell::Cell::new(900.0));
        dock.register_fit_layers(&mut shell, timeline.clone(), window_h.clone());
        if let Some(h) = args.timeline_h {
            dock.model.borrow_mut().resize_zone(crate::app::dock::model::Zone::Bottom, h as f64, false);
        }
        crate::app::dock::demo::apply(&mut dock);
        let store_for_dialogs = store.clone();
        let store_for_cards = store.clone();
        let draw_cmds_for_dialogs = draw.cmds.clone();
        // A picture, measuring or perf run leaves no crash marker and has no cards over what it shoots.
        let quiet = args.shot.is_some() || args.scrub_dir.is_some() || args.perf || args.save_test.is_some() || args.show.is_some() || args.help.is_some() || args.prefs.is_some() || args.ask.is_some() || args.pen_debug || std::env::var_os("FRAMELING_DAB_DEMO").is_some();
        // Nor is a folder offered a git set-up while a script is driving the app.
        files.git.quiet.set(quiet || args.cmd_file.is_some() || std::env::var_os("FRAMELING_PEN_SCRIPT").is_some());
        let graphics = cc.wgpu_render_state.as_ref().map(|s| {
            let i = s.adapter.get_info();
            format!("{} ({:?})", i.name, i.backend)
        });
        let release = crate::app::release::Release::new(&mut shell, graphics, quiet);
        let stream = crate::app::stream::Stream::new(&cc.egui_ctx, store.clone(), hub.clone(), shell.prefs_win.choices.clone());
        crate::app::stream::commands::register(&mut shell.commands, &stream);
        crate::app::stream::walk::register_walk(&mut shell.commands, &stream, quests.st.clone());
        release.set_rescue(files.rescuer());
        draw.grad_wells = Some(grad_wells.clone());
        // What only the native app has: Recolour with the palette beside the picker, the Timers panel, and the tablet's own buttons.
        let recolour = crate::app::colours::recolour::RecolourWindow::new(store.clone(), recent.clone());
        recolour.register(&mut shell.commands);
        let timers = crate::app::timers::Timers::new(shell.prefs_win.choices.clone(), shell.asks.clone(), sound.clone(), stream.timer.clone());
        timers.register(&mut shell.commands);
        dock.plug(Box::new(crate::app::timers::TimersPanel::new(timers.st.clone())));
        let tablet = Rc::new(RefCell::new(crate::app::tablet::load()));
        shell.pen_link.tablet = tablet.clone();
        // `scripts/command-coverage.sh`: what is still waiting. Writes the commands with no handler and the panels that are only a
        // stand-in, one per line, then the app carries on.
        if let Some(path) = std::env::var_os("FRAMELING_COVERAGE_FILE") {
            let mut lines: Vec<String> = shell.registry.all_commands().iter().filter(|c| shell.commands.get(&c.id).is_none()).map(|c| format!("command\t{}", c.id)).collect();
            lines.extend(shell.registry.all_panels().iter().filter(|p| dock.panels.is_stand_in(&p.id)).map(|p| format!("panel\t{}", p.id)));
            lines.push("done".into());
            let _ = std::fs::write(path, lines.join("\n"));
        }
        let mut app = App { colour_wheel, colour_ring: Vec::new(), colour_pins: crate::app::wheel::colours::load(), sel_menu: None, slots_ui: Default::default(), still_timeline: Default::default(), onboarding: Default::default(), pending_name: None, meet: meet.clone(), scripted: Vec::new(), store, shell, canvas, overlays, menus_rev: u64::MAX, dock, window_h, timeline, registry, layer_win: crate::app::effects::layer_window::LayerWindow::new(hub.clone()), hub, opening: None, status: None, shot: args.shot.clone().map(|path| Shot { path, settled: 0, asked: false }), args: args.clone(), started: None, pending_args: true, scrub: Scrub::default(), perf: Perf::default(), pen: crate::app::pen::PenInput::start(&cc.egui_ctx), draw, rig, rig_acts, boards, font, font_export, flow, live_ver: 0, summary_in: 0, settle_ms: 0.0, dock_ms: 0.0, files, export, imports, brush_import, swap: Default::default(), open_swap, recent, start_pair, tool_state, wells, tool_version: 0, lasso_open, undo_hooks: undo_hooks.clone(), page_settings: crate::app::edit::page_settings::PageSettings::new(store_for_dialogs.clone()), saved_window: crate::app::edit::saved::SavedWindow::new(store_for_dialogs, draw_cmds_for_dialogs.clone()), edge_card: crate::app::edit::edge_card::EdgeCard::new(draw_cmds_for_dialogs.clone()), edit_state, sound, lipsync, release, sharing, plugins, quests, stream, perf_set, gpu, copy_gpu_report, door, door_on, delayed_runs: Vec::new(), frames_seen: 0, grad_wells: grad_wells.clone(), last_pick: String::new(), last_tool: String::new(), repeat_tool: Default::default(), recolour, timers, tablet, snap_options, rotate_card: crate::app::edit::rotate_card::RotateCard::new(draw_cmds_for_dialogs.clone()), last_remembered: None, brushes, more, tone_card: crate::app::edit::tone_card::ToneCard::new(draw_cmds_for_dialogs.clone()), tiles: tile_hub, tile_sync: false, tile_loads: 0, feed: crate::app::cmd_feed::CmdFeed::new(args.cmd_file.clone()), pass6, status_bar: Default::default(), ways, pen_script: crate::app::pen_script::PenScript::from_env(), offset_card: crate::app::edit::offset_card::OffsetCard::new(store_for_cards.clone(), draw_cmds_for_dialogs.clone()), note_pins: Default::default(), stroke_line_card: crate::app::edit::stroke_line_card::StrokeLineCard::new(store_for_cards, draw_cmds_for_dialogs), convert, tip_editor: crate::app::brushes::tip_editor::TipEditor::new(brushes_for_editor), mark_pins: Default::default(), note_card: Default::default(), wheel, size_link: Default::default() };
        app.pen.set_debug(args.pen_debug);
        // Left drag moves the page until the drawing tools are here; with the pen overlay on, it would move the page under every stroke.
        if args.pen_debug {
            app.canvas.hand_tool = false;
        }
        app.timeline.borrow_mut().clean = args.clean;
        app.canvas.stats_visible = args.stats;
        // `--perf` on its own scrubs a made-up drawing; with a drawing given it scrubs that one (effects, say, in the app window).
        if args.perf && args.path.is_none() {
            let doc = crate::app::canvas::perf_doc::perf_doc(600, 40);
            app.store.borrow_mut().load(doc, Default::default(), Some("perf-600x40.frameling".into()), None);
        }
        // Every dialog follows "Pressing beside a dialog" (`ui.backdropClick`).
        crate::app::files::ui::set_backdrop_choices(app.shell.prefs_win.choices.clone());
        crate::app::controls::set_away_choices(app.shell.prefs_win.choices.clone());
        // A scripted pen for pictures and timing of the pixel brush (`FRAMELING_DAB_DEMO`, see `draw/dab/demo.rs`).
        app.draw.dab.demo = crate::app::draw::dab::demo::Demo::from_env(&mut app.store.borrow_mut(), &mut app.draw);
        if args.shot.is_some() || args.scrub_dir.is_some() || args.perf || app.draw.dab.demo.is_some() || app.pen_script.is_some() {
            app.files.never_ask_on_close();
        }
        if args.dirty {
            app.store.borrow_mut().set_ui(UiPatch { dirty: Some(true), ..Default::default() });
        }
        if let Some(name) = &args.show {
            if name.starts_with("export") || name.starts_with("timelapse") {
                app.export.show_named(name);
            } else if let Some(step) = name.strip_prefix("onboarding") {
                // `--show onboarding` or `onboarding:themes`, for pictures of the hello.
                app.onboarding.open_at(step.trim_start_matches(':'));
            } else if let Some(which) = name.strip_prefix("pencheck:") {
                app.pass6.pen_check.show_named(which);
            } else if name == "page" {
                app.edit_state.ask(crate::app::edit::state::Ask::PageSettings(None));
            } else {
                app.files.show_named(name);
            }
        } else if app.shell.prefs.show_welcome && args.path.is_none() && args.shot.is_none() && args.scrub_dir.is_none() && !args.perf && !args.pen_debug && args.save_test.is_none() && args.ask.is_none() && args.prefs.is_none() && args.help.is_none() && app.draw.dab.demo.is_none() {
            // The very first start is Quill's hello (the Preferences say it has been seen once it has). Every start after that shows the start screen,
            // as today's does (the Show welcome preference turns it off). A harness, or a drawing asked for on the command line, goes straight to the work.
            if app.shell.prefs.onboarded || std::env::var_os("FRAMELING_NO_HELLO").is_some() {
                app.files.open_welcome();
            } else {
                app.onboarding.open(true);
            }
        } else if !app.shell.prefs.onboarded && std::env::var_os("FRAMELING_NO_HELLO").is_none() && args.path.is_none() && args.shot.is_none() && args.scrub_dir.is_none() && !args.perf && !args.pen_debug && args.save_test.is_none() && args.ask.is_none() && args.prefs.is_none() && args.help.is_none() && app.draw.dab.demo.is_none() && std::env::var_os("FRAMELING_QUEST").is_none() {
            app.onboarding.open(true);
        }
        // The drawings that were open last time: asked about once, then remembered (a restart reopens them without asking).
        if args.path.is_none() && args.shot.is_none() && args.scrub_dir.is_none() && !args.perf && !args.pen_debug && args.save_test.is_none() && args.ask.is_none() && args.prefs.is_none() && args.help.is_none() && app.draw.dab.demo.is_none() && args.shot.is_none() {
            app.files.start_reopen();
        }
        if std::env::var_os("FRAMELING_AUDIT_EDIT").is_some() {
            for line in crate::app::edit::audit::report(&app.shell) {
                println!("AUDIT {line}");
            }
        }
        if std::env::var_os("FRAMELING_AUDIT_ALL").is_some() {
            for line in crate::app::edit::audit::missing(&app.shell) {
                println!("MISSING {line}");
            }
            for id in app.shell.commands.registered_twice() {
                println!("TWICE {id}");
            }
        }
        if let Some(path) = args.save_test.clone() {
            app.files.start_save_test(path);
        }
        if let Some(path) = args.path.clone() {
            app.open(path, &cc.egui_ctx);
        }
        // For pictures and clips: `FRAMELING_QUEST=first-animation` starts that quest (and brings its panel up with `FRAMELING_QUEST_PANEL=1`).
        if let Ok(id) = std::env::var("FRAMELING_QUEST") {
            app.quests.st.borrow_mut().cmds.push(crate::app::quests::runtime::Cmd::Play(id));
        }
        if let Some(secs) = std::env::var("FRAMELING_QUEST_SHOWME").ok().and_then(|v| v.parse::<f64>().ok()) {
            let mut q = app.quests.st.borrow_mut();
            q.show_me_at = Some(q.now_ms() + secs * 1000.0);
        }
        if std::env::var_os("FRAMELING_QUEST_PANEL").is_some() {
            app.dock.model.borrow_mut().show_panel("quests");
        }
        app
    }

    /// What the app knows that the quests' checks look at and the document does not say.
    fn quest_probe(&self) -> crate::app::quests::types::Probe {
        use crate::app::draw::bucket::Gap;
        use fl_pixel::ink::Symmetry;
        let mut p = crate::app::quests::types::Probe::new();
        p.turned = self.canvas.turn_chip().is_some();
        let ts = self.tool_state.borrow();
        p.symmetry = match ts.pixel.symmetry {
            Symmetry::Off => "off",
            Symmetry::H => "h",
            Symmetry::V => "v",
            Symmetry::Both => "both",
        }
        .into();
        p.fill_gap = Some(
            match ts.fill.gap {
                Gap::None => "none",
                Gap::Small => "small",
                Gap::Medium => "medium",
                Gap::Large => "large",
            }
            .into(),
        );
        p.export_format = self.export.open_format();
        p.export_open = p.export_format.is_some();
        p.tile_mode = self.overlays.opts.get().tile_mode;
        p.editing_tile = self.store.try_borrow().map(|s| s.nested_tag().is_some_and(|t| t.starts_with("tile:"))).unwrap_or(false);
        p.looking_through = self.canvas.settings.through_camera;
        p.golive = self.stream.golive_snapshot(self.shell.prefs.stream_safe);
        p
    }

    /// The quests, once a frame: what the person did, the ring and the card, and what they ask the window for.
    fn quests_frame(&mut self, ctx: &egui::Context) {
        self.quests.set_probe(self.quest_probe());
        if let Some(r) = self.dock.st.canvas {
            crate::app::quests::targets::note(ctx, "canvas", r);
        }
        {
            let mut q = self.quests.st.borrow_mut();
            q.frame(ctx, &mut self.shell);
            crate::app::quests::ui::show(ctx, &mut self.shell, &mut q, self.dock.st.canvas);
        }
        for r in self.quests.take_host() {
            let (doc, blobs, label) = match r {
                crate::app::quests::runtime::HostReq::MakeDoc { doc, blobs, label } => (doc, blobs, label),
                crate::app::quests::runtime::HostReq::LoadTemplate(id) => match crate::app::files::templates::all().iter().find(|t| t.id == id) {
                    Some(t) => {
                        let (doc, blobs) = t.make();
                        (doc, blobs, t.name.clone())
                    }
                    None => continue,
                },
                // One click of a tool, as a pen would make it (the real tool does it, so Undo takes it back).
                crate::app::quests::runtime::HostReq::Click { tool, x, y } => {
                    use fl_pen::buttons::PointerType;
                    use fl_pen::stream::{Out, ToolPointer};
                    let ptr = ToolPointer { x, y, pressure: 0.5, has_pressure: false, shift: false, alt: false, modifier: false, button: 0, pointer_type: PointerType::Mouse, time: 0.0, tilt_x: None, tilt_y: None, twist: None };
                    self.scripted.push(Out::Down { ptr, tool: tool.to_string(), restore: None, pick: false, right_click: false, filtered: false, meaning: None });
                    self.scripted.push(Out::Up { ptr, tool: tool.to_string(), restore: None });
                    ctx.request_repaint();
                    continue;
                }
                crate::app::quests::runtime::HostReq::ExportFormat(f) => {
                    self.export.show_named(&format!("export:{f}"));
                    continue;
                }
                // The tile steps: the real ops and tools do these, so Undo takes them back.
                crate::app::quests::runtime::HostReq::Tile(req) => {
                    use crate::app::quests::runtime::TileReq;
                    let key = {
                        let st = self.store.borrow();
                        let t = self.tiles.tiles.borrow();
                        let tiles = fl_doc::tiles::model::tiles_of(st.doc());
                        if fl_doc::tiles::model::find_tile(st.doc(), t.ui.brush).is_some() { t.ui.brush } else { tiles.first().map_or(0, |x| fl_doc::jv::f(x, "key") as u32) }
                    };
                    match req {
                        TileReq::Pick if key != 0 => self.tiles.tiles.borrow_mut().pick_tile(&mut self.store.borrow_mut(), key),
                        TileReq::Open if key != 0 => {
                            let mut t = self.tiles.tiles.borrow_mut();
                            t.edit_tile(&mut self.store.borrow_mut(), key);
                            t.ui.tile_mode = true;
                        }
                        TileReq::Stamp if key != 0 => {
                            let zoom = self.canvas.zoom();
                            let mut store = self.store.borrow_mut();
                            self.tiles.tiles.borrow_mut().pick_tile(&mut store, key);
                            let mut cx = crate::app::draw::Cx { store: &mut store, choices: &self.shell.prefs_win.choices, pen: &self.pen.settings, zoom, camera: false };
                            self.draw.tile_stamp_demo(key, &mut cx);
                        }
                        _ => {}
                    }
                    ctx.request_repaint();
                    continue;
                }
            };
            let mut acts = Vec::new();
            self.files.guard(crate::app::files::ctl::After::Make { doc, blobs, label }, &mut self.shell, &mut acts);
            self.do_acts(acts);
        }
    }

    /// Reads a file on a worker.
    pub fn open(&mut self, path: PathBuf, ctx: &egui::Context) {
        // Aseprite, layered files, pictures and videos are brought in, not opened as a Frameling file.
        if crate::app::imports::Imports::handles(&path) {
            self.imports.open_path(path);
            return;
        }
        // A brush file handed over by name (the command line, Open with): the window that lists its brushes.
        if crate::app::brush_import::handles(&path) {
            self.brush_import.drop_files(&[path]);
            return;
        }
        // Another file is being read: this one waits its turn, so neither is lost.
        if self.opening.as_ref().is_some_and(|o| o.path.is_some()) {
            self.files.open_several(vec![path.to_string_lossy().into_owned()]);
            return;
        }
        self.status = Some(format!("Opening {}...", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        let ctx = ctx.clone();
        self.opening = Some(Opening::file(path, move || ctx.request_repaint()));
    }

    /// Lands what is lifted or half-drawn (a press in the middle, lifted pixels, a pixel selection) before another drawing comes to the front.
    fn land_for_switch(&mut self) {
        let mut store = self.store.borrow_mut();
        let (camera, zoom) = (crate::app::canvas::compose::through_camera(&self.canvas.settings, store.ui().playing), self.canvas.zoom());
        let mut cx = crate::app::draw::Cx { store: &mut store, choices: &self.shell.prefs_win.choices, pen: &self.pen.settings, zoom, camera };
        self.draw.cancel(&mut cx);
        self.draw.set_pixel_selection(None, &mut cx);
    }

    /// Puts down pixels being moved, a transform or words being typed, as their own undo step.
    fn land_loose(&mut self) {
        {
            let mut store = self.store.borrow_mut();
            let (camera, zoom) = (crate::app::canvas::compose::through_camera(&self.canvas.settings, store.ui().playing), self.canvas.zoom());
            let mut cx = crate::app::draw::Cx { store: &mut store, choices: &self.shell.prefs_win.choices, pen: &self.pen.settings, zoom, camera };
            self.draw.land_loose(&mut cx);
        }
        self.shell.loose = self.draw.is_loose();
    }

    /// What the file side asked the window to do.
    fn do_acts(&mut self, acts: Vec<HostAction>) {
        let ctx = self.files_ctx();
        for a in acts {
            match a {
                HostAction::OpenDialog => self.open_dialog(&ctx),
                HostAction::Open(p) => self.open(p, &ctx),
                HostAction::Hint(h) => self.canvas.hint(h),
                HostAction::Tell(t) => self.canvas.hint_long(t),
                HostAction::Fresh => {
                    // A new drawing starts plainly: tile mode off, and the pencil for pixel art, the brush for the rest.
                    let mut o = self.overlays.opts.get();
                    o.tile_mode = false;
                    self.overlays.opts.set(o);
                    let tool = crate::app::files::new_doc::fresh_tool(self.store.borrow().doc());
                    self.store.borrow_mut().set_ui(fl_doc::store::UiPatch { tool: Some(tool.to_string()), ..Default::default() });
                }
                HostAction::Quit => {
                    if crate::app::help_cmds::RESTARTING.load(Ordering::SeqCst) {
                        crate::app::perf::report::RESTART.store(true, Ordering::SeqCst);
                        crate::app::help_cmds::set_reopen(self.store.borrow().ui().file_path.clone());
                        crate::app::help_cmds::MANY_TABS.store(self.files.tabs.len() > 1, Ordering::SeqCst);
                    }
                    self.files.allow_close_now()
                }
            }
        }
    }

    fn files_ctx(&self) -> egui::Context {
        self.files.context()
    }

    fn open_dialog(&mut self, ctx: &egui::Context) {
        if self.opening.is_some() {
            return;
        }
        let start = self.store.borrow().ui().file_path.as_ref().and_then(|p| std::path::Path::new(p).parent().map(PathBuf::from));
        let ctx = ctx.clone();
        self.opening = Some(Opening::dialog(start, move || ctx.request_repaint()));
    }

    fn take_opened(&mut self) {
        let Some(o) = self.opening.as_ref().and_then(Opening::poll) else { return };
        let asked = self.opening.take().and_then(|o| o.path);
        match o {
            Opened::File { path, loaded, ms } => {
                self.status = None;
                if self.args.stats {
                    eprintln!("opened {}: read and unpacked in {:.0} ms, in the window {:.0} ms after launch", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), ms, crate::app::prof::since_launch_ms());
                    crate::app::prof::note_opened();
                }
                // Bringing it in asks about unsaved work first, and puts the file on the recent list.
                let hint = (self.shot.is_none()).then(|| format!("Opened {} in {:.0} ms", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), ms));
                let mut acts = Vec::new();
                self.files.guard(After::Load { path: Some(path.to_string_lossy().into_owned()), loaded, dirty: false, recent: true, hint }, &mut self.shell, &mut acts);
                self.do_acts(acts);
                self.pending_args = true;
            }
            Opened::Failed { path, message } => {
                self.status = None;
                self.tell_would_not_open(&path, &message);
            }
            // With a file named, the reading itself broke off; without, the Open dialog was closed.
            Opened::Cancelled => {
                self.status = None;
                if let Some(path) = asked {
                    self.tell_would_not_open(&path, "Frameling could not read that file.");
                }
            }
        }
    }

    /// Says a file would not open. One of several is named at the end, once the rest are in. Over a drawing it is a note that goes away by
    /// itself, never words left across the picture; with nothing open yet it stays in the middle of the window.
    fn tell_would_not_open(&mut self, path: &std::path::Path, why: &str) {
        if self.files.would_not_open(path, why) {
            return;
        }
        let blank = crate::app::dock::timeline_panel::is_placeholder(self.store.borrow().doc());
        if blank {
            self.status = Some(why.to_string());
        } else {
            self.canvas.hint_long(why);
        }
    }

    /// The command line's own wishes for the view (the screenshot run), once a file is in.
    /// `--edit-symbol symbolId:instanceId`: opens the symbol for editing from that instance on the open frame, the way double-clicking it does.
    fn edit_symbol_for_picture(&mut self, spec: &str) {
        let Some((sym, inst)) = spec.split_once(':') else { return };
        let mut st = self.store.borrow_mut();
        let frame = st.ui().frame;
        let doc = st.doc().clone();
        let origin = doc.get("symbols").and_then(|s| s.get(sym)).map(fl_doc::symbols::origin_of).unwrap_or((0.0, 0.0));
        let mut found = None;
        for layer in fl_doc::jv::list(&doc, "layers") {
            let Some(ci) = fl_doc::doc::cel_at(layer, frame) else { continue };
            let Some(did) = fl_doc::jv::list(layer, "cels").get(ci).and_then(|c| fl_doc::jv::s(c, "drawingId")) else { continue };
            let hit = fl_format::packed::drawing(&doc, did).and_then(|d| fl_doc::jv::list(&d, "shapes").iter().find(|s| fl_doc::jv::s(s, "id") == Some(inst)).map(|s| s.get("transform").cloned()));
            if let Some(t) = hit {
                found = t;
                break;
            }
        }
        let Some(t) = found else { return eprintln!("--edit-symbol: no instance {inst} on this frame") };
        let m = fl_doc::symbols::transform_matrix(&t, origin);
        let at = json!({"instanceId": inst, "matrix": m, "frame": frame, "activeLayerId": st.ui().active_layer_id});
        let sym = sym.to_string();
        st.update("Edit symbol", |d| { fl_doc::symbols::enter_symbol(d.root(), &sym, &at); }, Default::default());
        let layer = st.doc().get("layers").and_then(serde_json::Value::as_array).and_then(|l| l.last()).and_then(|l| l.get("id")).and_then(serde_json::Value::as_str).map(str::to_string);
        st.set_ui(UiPatch { frame: Some(0.0), active_layer_id: Some(layer), selection: Some(Vec::new()), ..Default::default() });
    }

    fn apply_args(&mut self, ctx: &egui::Context) {
        // Not until the drawing that was opened has been put in (it gets its tab on the file side's next step).
        if !self.pending_args || self.opening.is_some() || self.files.switch_pending() {
            return;
        }
        self.pending_args = false;
        self.sound.apply_env();
        let a = self.args.clone();
        let length = self.store.borrow().doc().get("length").and_then(serde_json::Value::as_f64).unwrap_or(1.0);
        if let Some(f) = a.frame {
            self.store.borrow_mut().set_ui(UiPatch { frame: Some((f - 1.0).clamp(0.0, length - 1.0)), ..Default::default() });
        }
        if let Some(w) = &a.workspace {
            self.dock.model.borrow_mut().apply_workspace(w);
        }
        if let Some((paint, back)) = a.colours.clone() {
            self.store.borrow_mut().set_ui_with(|ui| {
                ui.color = paint;
                ui.stroke_on = true;
                if back.is_some() {
                    ui.fill_color = back;
                }
            });
        }
        if a.onion {
            self.store.borrow_mut().set_ui_with(|ui| ui.onion.enabled = true);
        }
        if a.through_camera {
            self.canvas.set_through_camera(true);
        }
        if a.flip {
            self.canvas.run(Act::Flip);
        }
        if let Some(t) = a.turn {
            self.canvas.turn_to(&mut self.store.borrow_mut(), t);
        }
        if let Some(z) = a.zoom {
            self.canvas.zoom_to_at_open(&mut self.store.borrow_mut(), z);
        }
        if a.timeline_fit {
            self.timeline.borrow_mut().zoom_fit(length);
        }
        if a.open_all {
            let ids: Vec<String> = fl_doc::jv::list(self.store.borrow().doc(), "layers").iter().filter_map(|l| fl_doc::jv::s(l, "id").map(str::to_string)).collect();
            for id in ids {
                self.timeline.borrow_mut().tl.toggle_open(&id, Some(true));
            }
        }
        if let Some(spec) = &a.edit_symbol {
            self.edit_symbol_for_picture(spec);
        }
        // `--run id` asks for a command at start; `--run id@N` waits N frames first (a picture that needs one command to land before the next).
        for id in &a.run {
            match id.split_once('@').and_then(|(c, n)| Some((c, n.parse::<u32>().ok()?))) {
                Some((c, n)) => self.delayed_runs.push((n, c.to_string())),
                None => self.shell.request(id),
            }
        }
        if a.play_ms.is_some() {
            self.store.borrow_mut().set_ui(UiPatch { playing: Some(true), ..Default::default() });
        }
        if let Some(q) = &a.ask {
            let (id, how) = q.split_once(':').unwrap_or((q.as_str(), ""));
            let opts = fl_doc::choices::AskOpts { matters: None, gently: (how == "toast").then_some(fl_doc::choices::Gently::Yes) };
            if let Err(e) = self.shell.prefs_win.choices.with_choice(id, |_| {}, &opts) {
                eprintln!("--ask: {e}");
            }
        }
        if let Some(h) = &a.help {
            match h.strip_prefix('?') {
                Some(words) => self.shell.open_help(None, None, Some(words)),
                None => {
                    let (topic, anchor) = match h.split_once('#') {
                        Some((t, a)) => (t, Some(a)),
                        None => (h.as_str(), None),
                    };
                    self.shell.open_help((topic != "contents").then_some(topic), anchor, None);
                }
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if let Some(p) = &a.prefs {
            match (p.split_once('#'), p.split_once(':')) {
                // `pen#words`: the page, scrolled to the row with those words and lit.
                (Some((page, words)), _) => self.shell.open_prefs_lit(page, words),
                (None, Some((page, words))) => self.shell.open_prefs(page, Some(words)),
                (None, None) => self.shell.open_prefs(p, None),
            }
            // A picture run has no window manager to hand the window the keyboard, which the search box wants.
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    /// The scripted hand, one step at a time with a few frames between, so every step is drawn before the next.
    fn pen_script_frame(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;
        let Some(mut ps) = self.pen_script.take() else { return };
        ctx.request_repaint();
        let ready = !(self.opening.is_some() || self.pending_args || self.canvas.stats.drawn == 0 || self.dock.st.canvas.is_none());
        if !ready {
            self.pen_script = Some(ps);
            return;
        }
        if ps.wait > 0 {
            ps.wait -= 1;
            self.pen_script = Some(ps);
            return;
        }
        // A picture asked for must be saved before the script goes on.
        if ps.saved.load(Ordering::SeqCst) < ps.asked {
            self.pen_script = Some(ps);
            return;
        }
        let Some(step) = ps.steps.get(ps.at).cloned() else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            self.pen_script = Some(ps);
            return;
        };
        ps.at += 1;
        ps.wait = 4;
        let rect = self.dock.st.canvas.expect("checked");
        let mods = step.get("mods").cloned().unwrap_or(serde_json::Value::Null);
        if let Some(t) = step.get("tool").and_then(serde_json::Value::as_str) {
            self.store.borrow_mut().set_ui(UiPatch { tool: Some(t.to_string()), ..Default::default() });
        }
        if let Some(c) = step.get("cmd").and_then(serde_json::Value::as_str) {
            self.shell.request(c);
        }
        if step.get("enter").is_some() {
            self.draw.enter = true;
        }
        if step.get("realtime").is_some() {
            ps.real = Some(std::time::Instant::now());
        }
        if let Some(n) = step.get("wait").and_then(serde_json::Value::as_u64) {
            ps.wait = n as u32;
        }
        // A made-up pen reading, a key, a dial turn or a tablet button for Check my pen (`{"rawpen": {"x": 400, "y": 500, "pressure": 0.6,
        // "tilt": [10, -5], "twist": 30, "buttons": 2, "touching": true}}`, `{"key": "Ctrl+Z"}`, `{"scroll": "up"}`, `{"pad": 3}`).
        if let Some(r) = step.get("rawpen").and_then(serde_json::Value::as_object) {
            let f = |k: &str| r.get(k).and_then(serde_json::Value::as_f64);
            let pair = |k: &str| r.get(k).and_then(serde_json::Value::as_array).filter(|a| a.len() == 2).map(|a| [a[0].as_f64().unwrap_or(0.0) as f32, a[1].as_f64().unwrap_or(0.0) as f32]);
            let now = ctx.input(|i| i.time);
            let pen = crate::app::pen::sample::RawPen {
                t: now,
                pos: f("x").zip(f("y")).map(|(x, y)| [x as f32, y as f32]),
                pressure: f("pressure").unwrap_or(0.0) as f32,
                tilt: pair("tilt"),
                twist: f("twist").map(|v| v as f32),
                buttons: f("buttons").unwrap_or(0.0) as u32,
                touching: r.get("touching").and_then(serde_json::Value::as_bool).unwrap_or(false),
                eraser: r.get("eraser").and_then(serde_json::Value::as_bool).unwrap_or(false),
                ..Default::default()
            };
            self.pass6.pen_check.feed(&[pen], now);
        }
        {
            use crate::app::tablet::trigger::{Dir, Trigger};
            let mut got = Vec::new();
            if let Some(k) = step.get("key").and_then(serde_json::Value::as_str) {
                got.push(Trigger::Key(k.to_string()));
            }
            if let Some(d) = step.get("scroll").and_then(serde_json::Value::as_str) {
                got.push(Trigger::Scroll(match d { "down" => Dir::Down, "left" => Dir::Left, "right" => Dir::Right, _ => Dir::Up }));
            }
            if let Some(n) = step.get("pad").and_then(serde_json::Value::as_u64) {
                got.push(Trigger::Pad(n as u8));
            }
            if !got.is_empty() {
                self.pass6.pen_check.note_triggers(&got);
            }
        }
        for kind in ["down", "move", "up", "hover"] {
            let Some(xy) = step.get(kind).and_then(serde_json::Value::as_array).filter(|a| a.len() == 2) else { continue };
            let p = self.canvas.window_to_art(egui::pos2(xy[0].as_f64().unwrap_or(0.0) as f32, xy[1].as_f64().unwrap_or(0.0) as f32), rect);
            ps.clock = ps.real.map_or(ps.clock + 8.0, |t| t.elapsed().as_secs_f64() * 1000.0);
            let tool = self.store.borrow().ui().tool.clone();
            if let Some(o) = crate::app::pen_script::event(kind, crate::app::pen_script::pointer(p.0, p.1, &mods, ps.clock), &tool) {
                self.scripted.push(o);
            }
        }
        if let Some(name) = step.get("shot").and_then(serde_json::Value::as_str) {
            let (saved, done) = (ps.saved.clone(), ctx.clone());
            let path = ps.dir.join(format!("{:03}-{name}.png", ps.at));
            ps.asked += 1;
            ps.wait = 6;
            ctx.request_screenshot(move |image| {
                if let Err(e) = save_png(&path, &image) {
                    eprintln!("could not write {}: {e}", path.display());
                }
                saved.fetch_add(1, Ordering::SeqCst);
                done.request_repaint();
            });
        }
        self.pen_script = Some(ps);
    }

    /// A scrub of the playhead from the first frame to the last, a picture at each step (for a clip of the timeline in use).
    fn scrub_shots(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.args.scrub_dir.clone() else { return };
        if self.opening.is_some() || self.pending_args || self.canvas.stats.drawn == 0 {
            return;
        }
        let steps = self.args.scrub_steps.unwrap_or(60).max(2);
        let saved = self.scrub.saved.load(Ordering::SeqCst);
        if saved >= steps {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        ctx.request_repaint();
        if !self.scrub.asked {
            let length = fl_doc::jv::f(self.store.borrow().doc(), "length");
            // Out along the timeline and back again.
            let t = self.scrub.step as f64 / (steps as f64 - 1.0);
            let fr = ((if t < 0.5 { t * 2.0 } else { 2.0 - 2.0 * t }) * (length - 1.0)).round();
            self.store.borrow_mut().set_ui(UiPatch { frame: Some(fr), playing: Some(false), ..Default::default() });
            self.scrub.settle += 1;
            if self.scrub.settle >= if self.scrub.step == 0 { 10 } else { 4 } {
                self.scrub.asked = true;
                self.scrub.settle = 0;
                let (saved, done) = (self.scrub.saved.clone(), ctx.clone());
                let path = dir.join(format!("{:04}.png", self.scrub.step));
                let _ = std::fs::create_dir_all(&dir);
                ctx.request_screenshot(move |image| {
                    if let Err(e) = save_png(&path, &image) {
                        eprintln!("could not write {}: {e}", path.display());
                    }
                    saved.fetch_add(1, Ordering::SeqCst);
                    done.request_repaint();
                });
            }
        } else if saved > self.scrub.step {
            self.scrub.step += 1;
            self.scrub.asked = false;
        }
    }

    /// What the harness wrote since last frame (`--cmd-file`): a command, a frame, a workspace, a help topic or a Preferences page.
    /// What the status bar says, from the open drawing and how the canvas is looking at it.
    fn status_facts(&self) -> crate::app::status::Facts {
        use fl_doc::jv::{f_or, s as jstr};
        let st = self.store.borrow();
        let (doc, ui) = (st.doc(), st.ui());
        let (w, h) = (f_or(doc, "width", 0.0), f_or(doc, "height", 0.0));
        let layer = fl_doc::doc::find_layer(doc, ui.active_layer_id.as_deref()).or_else(|| doc.get("layers").and_then(|l| l.as_array()).and_then(|l| l.last()));
        let pixel_size = layer.filter(|l| jstr(l, "kind") == Some("pixel")).map_or(0.0, |l| f_or(l, "pixelSize", 1.0).max(1.0));
        let in_pixel_ws = self.dock.model.borrow().current_workspace().is_some_and(|ws| ws.id == "pixel") && pixel_size > 0.0;
        let units = self.shell.prefs.units.as_str();
        let dpi = f_or(doc, "dpi", 96.0);
        let plain = if units == "px" { format!("{} x {}", w.round(), h.round()) } else { fl_doc::edit_ops::format_size(w, h, units, dpi) };
        let size = if in_pixel_ws {
            format!("{} x {} pixels", (w / pixel_size).round(), (h / pixel_size).round())
        } else if pixel_size > 1.0 {
            format!("{plain} ({} x {} pixels)", (w / pixel_size).round(), (h / pixel_size).round())
        } else {
            plain
        };
        let turn = self.canvas.turn;
        let turned = crate::app::canvas::turn::is_turned(&turn).then(|| (crate::app::canvas::turn::describe_turn(&turn), turn.flip));
        let (fps, length) = (f_or(doc, "fps", 12.0), f_or(doc, "length", 1.0));
        crate::app::status::Facts {
            zoom: crate::app::status::zoom_text(self.canvas.zoom(), in_pixel_ws, pixel_size),
            turned,
            size,
            pixel: pixel_size > 0.0,
            animated: fl_doc::animation::is_animated(doc),
            fps: format!("{} fps", fl_geom::js::num_to_string(fps)),
            frame: format!("Frame {} of {}", ui.frame.round() as i64 + 1, length.round() as i64),
            snap_on: self.overlays.opts.get().snap,
        }
    }

    fn feed_frame(&mut self, ctx: &egui::Context) {
        use crate::app::cmd_feed::Want;
        if !self.feed.on() {
            return;
        }
        ctx.request_repaint_after(crate::app::cmd_feed::CmdFeed::poll_every());
        for want in self.feed.take() {
            match want {
                Want::Run(id) => self.shell.request(&id),
                Want::Frame(f) => {
                    let length = self.store.borrow().doc().get("length").and_then(serde_json::Value::as_f64).unwrap_or(1.0);
                    self.store.borrow_mut().set_ui(UiPatch { frame: Some((f - 1.0).clamp(0.0, length - 1.0)), ..Default::default() });
                }
                Want::Workspace(w) => {
                    let _ = self.dock.model.borrow_mut().apply_workspace(&w);
                }
                Want::Help(h) => {
                    let (topic, anchor) = match h.split_once('#') {
                        Some((t, a)) => (t.to_string(), Some(a.to_string())),
                        None => (h.clone(), None),
                    };
                    self.shell.open_help(Some(topic.as_str()), anchor.as_deref(), None);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                Want::Prefs(p) => {
                    match p.split_once(':') {
                        Some((page, words)) => self.shell.open_prefs(page, Some(words)),
                        None => self.shell.open_prefs(&p, None),
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                Want::Panel(id) => self.dock.model.borrow_mut().reveal_at_top(&id),
                Want::Open(path) => self.open(path, ctx),
                Want::Ask(q) => {
                    let (id, how) = q.split_once(':').unwrap_or((q.as_str(), ""));
                    let opts = fl_doc::choices::AskOpts { matters: None, gently: (how == "toast").then_some(fl_doc::choices::Gently::Yes) };
                    if let Err(e) = self.shell.prefs_win.choices.with_choice(id, |_| {}, &opts) {
                        eprintln!("--cmd-file ask: {e}");
                    }
                }
            }
        }
    }

    /// Scrubs the made-up drawing from end to end, one frame per screen frame, and says how long the frames took.
    fn perf_run(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if !self.args.perf || self.perf.done || self.opening.is_some() {
            return;
        }
        ctx.request_repaint();
        let length = fl_doc::jv::f(self.store.borrow().doc(), "length");
        if self.perf.frames > 20 {
            if let Some(cpu) = frame.info().cpu_usage {
                let ms = cpu as f64 * 1000.0;
                self.perf.worst = self.perf.worst.max(ms);
                self.perf.total += ms;
                if ms > 20.0 {
                    self.perf.over20 += 1;
                }
            }
        }
        let n = self.perf.frames.saturating_sub(20) as f64;
        self.perf.frames += 1;
        let at = (n % length).floor();
        self.store.borrow_mut().set_ui(UiPatch { frame: Some(at), playing: Some(false), ..Default::default() });
        // Two passes along the drawing, and at least 120 frames, so a short drawing is not all start-up.
        if n >= (length * 2.0).max(120.0) {
            self.perf.done = true;
            let s = self.timeline.borrow().stats;
            let scrubbed = (self.perf.frames - 20) as f64;
            let of = if self.args.path.is_some() { format!("{} frames of {}", length, self.store.borrow().doc().get("name").and_then(|n| n.as_str()).unwrap_or("the drawing")) } else { "600 frames x 40 layers".to_string() };
            eprintln!("perf: {scrubbed} frames scrubbed over {of}: whole frame mean {:.2} ms, worst {:.2} ms, {} over 20 ms; timeline alone worst {:.2} ms; working out the whole drawing once took {:.1} ms ({} time(s))", self.perf.total / scrubbed, self.perf.worst, self.perf.over20, s.worst_ms, s.rebuild_ms, s.rebuilds);
            eprintln!("prof: {}", crate::app::prof::take_line());
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn shoot(&mut self, ctx: &egui::Context) {
        let Some(shot) = self.shot.as_mut() else { return };
        let now = ctx.input(|i| i.time);
        let started = *self.started.get_or_insert(now);
        // Playing for a while first, if asked.
        if let Some(ms) = self.args.play_ms {
            if self.store.borrow().ui().playing && (now - started) * 1000.0 < ms {
                return;
            }
            self.store.borrow_mut().set_ui(UiPatch { playing: Some(false), ..Default::default() });
        }
        // A command still waiting its frames (`--run id@N`) comes first: the picture is of what it shows.
        if self.opening.is_some() || self.pending_args || !self.delayed_runs.is_empty() || self.canvas.stats.drawn == 0 || self.plugins.demo_busy() || self.brush_import.busy() {
            shot.settled = 0;
            return;
        }
        if self.shell.fonts_pending() {
            return;
        }
        shot.settled += 1;
        if shot.settled == 8 && !shot.asked {
            shot.asked = true;
            let store = self.store.borrow();
            let ui = store.ui();
            let adapter = format!("{} (first picture after {:.0} ms, zoom {}, pan {}, {}, frame {}, turn {} flip {}, canvas {})", self.canvas.adapter().unwrap_or("?"), self.canvas.stats.first_ms, ui.zoom, ui.pan_x, ui.pan_y, ui.frame + 1.0, self.canvas.turn.angle, self.canvas.turn.flip, self.dock.st.canvas.map(|r| format!("{},{},{},{}", r.min.x.round(), r.min.y.round(), r.width().round(), r.height().round())).unwrap_or_default());
            let (path, done) = (shot.path.clone(), ctx.clone());
            ctx.request_screenshot(move |image| {
                match save_png(&path, &image) {
                    Ok(()) => eprintln!("wrote {} ({}x{}) on {adapter}", path.display(), image.width(), image.height()),
                    Err(e) => eprintln!("could not write {}: {e}", path.display()),
                }
                done.send_viewport_cmd(egui::ViewportCommand::Close);
                done.request_repaint();
            });
        }
        ctx.request_repaint();
    }
}

fn save_png(path: &std::path::Path, image: &egui::ColorImage) -> anyhow::Result<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, image.width() as u32, image.height() as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header()?;
    let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
    w.write_image_data(&bytes)?;
    Ok(())
}

impl App {
    /// The colour boxes: one set to none drops its gradient, and picking shapes brings forward the side that has the gradient.
    fn wells_frame(&mut self) {
        let Ok(mut st) = self.store.try_borrow_mut() else { return };
        let mut ctx = crate::app::colours::gradients::Ctx { store: &mut st, choices: &self.shell.prefs_win.choices, wells: &self.grad_wells, pixel_wells: self.wells.get() };
        ctx.keep_boxes_honest();
        ctx.follow_tool(&mut self.last_tool);
        ctx.follow_pick(&mut self.last_pick);
    }

    /// The remote door: what other programs asked, the pill and its window, and the words it has for the person.
    fn door_frame(&mut self, ctx: &egui::Context) {
        self.door.sync_prefs(ctx, &mut self.shell);
        self.door.frame(ctx, &mut self.shell, &self.store, &self.plugins.scripts);
        self.door_on.set(self.door.running());
        crate::app::remote::ui::show(&mut self.door, ctx, &mut self.shell);
        for m in self.door.says.drain(..) {
            self.shell.asks.toast(&m, crate::app::ask::ToastOpts::default());
        }
    }

    /// Performance: what the settings ask of the canvas and the cache, the Performance page's link, and what it was asked to do.
    fn perf_frame(&mut self, ctx: &egui::Context) {
        use crate::app::perf::report;
        let scrubbing = self.timeline.try_borrow().map(|t| t.scrubbing()).unwrap_or(false);
        self.canvas.set_perf(self.perf_set.get(), scrubbing);
        if self.shell.prefs_win.open {
            let fps = self.store.borrow().doc().get("fps").and_then(serde_json::Value::as_f64).unwrap_or(12.0);
            let l = &mut self.shell.perf_link;
            l.settings = self.perf_set.get();
            l.report = self.gpu.clone().with_switches();
            l.kept = fl_render::cache::stats().bytes;
            l.fps = fps;
        }
        crate::app::prefs::settings_file::frame(&mut self.shell, ctx);
        // The workspaces the Workspaces page lists, and what it asked to do with them.
        crate::app::prefs::workspaces_page::sync(&mut self.shell.ws_link, &self.dock.model.borrow());
        self.shell.ws_link.chrome = self.shell.prefs.float_chrome.id().to_string();
        let mut link = std::mem::take(&mut self.shell.ws_link);
        crate::app::prefs::workspaces_page::frame(&mut self.shell, &self.dock.model, &mut link, ctx);
        self.shell.ws_link = link;
        // The snapping choices the Snapping page shows and changes (the canvas's own view options, kept as the options window keeps them).
        if self.shell.prefs_win.open {
            self.shell.snap_link.opts = self.overlays.opts.get();
            if let Ok(s) = self.store.try_borrow() {
                self.shell.snap_link.here = crate::app::snap::commands::current_context(&s);
            }
        }
        if let Some(o) = self.shell.snap_link.changed.take() {
            crate::app::canvas::overlays::Overlays::set(&self.overlays.opts, |v| *v = o);
        }
        if let Some(c) = self.shell.perf_link.changed.take() {
            self.perf_set.set(c);
            crate::app::perf::settings::save(&c);
            fl_render::cache::set_budget(c.cache_bytes());
            c.apply_grain_side();
        }
        if let Some(on) = self.shell.perf_link.hardware.take() {
            if let Err(e) = report::set_hardware(on) {
                self.shell.say(e);
            }
        }
        let copy = std::mem::take(&mut self.shell.perf_link.copy_report) | self.copy_gpu_report.take();
        if copy {
            let text = report::report_text(&self.gpu.clone().with_switches(), fl_render::cache::stats().bytes, &self.perf_set.get(), env!("CARGO_PKG_VERSION"));
            ctx.copy_text(text);
            self.shell.say("Copied. Paste it into a bug report.".into());
        }
        if std::mem::take(&mut self.shell.perf_link.restart) {
            report::RESTART.store(true, std::sync::atomic::Ordering::SeqCst);
            self.shell.request("file.quit");
        }
        // A restart stands only while the quit it began is still waiting on something.
        crate::app::help_cmds::watch_restart(self.files.quit_waiting());
    }
}

impl eframe::App for App {
    /// The mouse and finger events, before egui reads them: each is a sample of the pen's queue.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        // A tablet's learned buttons, keys and dials first: what they send never reaches the pen path, the shortcuts or the canvas.
        let (pressed, down) = self.pen.take_buttons();
        let express = |v: Vec<crate::app::pen::sample::PenButton>| -> Vec<u8> { v.into_iter().filter_map(|b| if let crate::app::pen::sample::PenButton::Express(n) = b { Some(n) } else { None }).collect() };
        let (mut pad, pad_down) = (express(pressed), express(down));
        let check_open = self.pass6.pen_check.is_open();
        // A pen's button that reaches the window as a key, a mouse button or a tablet button (the pen check found out which) is the pen's
        // button: what it sent is taken out of the frame, and the pen path reads it as that button.
        self.pen.take_learned(raw, &pad_down, check_open);
        pad.retain(|n| !self.pen.learned_pad_taken(*n));
        // While Check my pen is open it sees everything a tablet sends and nothing runs: a dial turned to find it must not also zoom the page.
        let ran = if check_open {
            let now = raw.time.unwrap_or(0.0);
            self.pass6.pen_check.note_events(&mut raw.events, &pad, now);
            Vec::new()
        } else {
            self.tablet.borrow_mut().intercept(&mut raw.events, &pad)
        };
        for id in ran {
            self.shell.request(&id);
        }
        if std::mem::take(&mut self.tablet.borrow_mut().dirty) {
            crate::app::tablet::save(&self.tablet.borrow());
        }
        self.pen.raw_input_hook(raw);
    }

    /// The window is closing properly: this run leaves no crash behind, and a restart for an update starts the new copy.
    fn on_exit(&mut self) {
        self.door.close(None);
        self.release.on_exit();
        crate::app::files::disk::flush_later();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        crate::app::dock::demo::select(&self.store);
        let ctx = ui.ctx().clone();
        // Drawings kept squeezed and opened to look at are let go of once nobody has looked for a few seconds; one wake-up per few
        // seconds while there are any, none after.
        {
            const IDLE: std::time::Duration = std::time::Duration::from_secs(6);
            fl_format::packed::trim_idle(IDLE);
            if fl_format::packed::cache_stats().0 > 0 {
                ctx.request_repaint_after(IDLE + std::time::Duration::from_secs(1));
            }
        }
        if self.args.stats {
            // How often the window is redrawn, every 5 seconds (an app at rest should be near nothing).
            use std::sync::atomic::{AtomicU64, Ordering};
            static FRAMES: AtomicU64 = AtomicU64::new(0);
            static SINCE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
            FRAMES.fetch_add(1, Ordering::Relaxed);
            if FRAMES.load(Ordering::Relaxed) == 1 {
                eprintln!("first frame {:.0} ms after launch", crate::app::prof::since_launch_ms());
            }
            let mut since = SINCE.lock().unwrap();
            let t = since.get_or_insert_with(std::time::Instant::now);
            if t.elapsed().as_secs_f64() >= 5.0 {
                eprintln!("redraws: {} in {:.1} s; prof: {}", FRAMES.swap(0, Ordering::Relaxed), t.elapsed().as_secs_f64(), crate::app::prof::take_line());
                *since = Some(std::time::Instant::now());
            }
        }
        let _pre = crate::app::prof::span("pre");
        self.pen_frame(&ctx, frame);
        self.take_opened();
        self.boards_frame(&ctx);
        // What answers to questions left to do, and what edits asked of the timeline panel's own state.
        self.timeline.borrow_mut().apply_wants();
        self.canvas.clip_id = self.timeline.borrow().tl.clip_id.clone();
        self.hub.run_pending(&mut self.store.borrow_mut());
        self.sound.frame(&ctx);
        self.timers.frame(&ctx);
        self.lipsync.frame();
        self.plugins.frame(&mut self.shell, &ctx);
        self.stream.frame(&mut self.canvas, self.shell.prefs.reduce_motion);
        // Going live with OBS follows its switch, its address and Stream-safe in the preferences, and may switch Stream-safe on.
        if self.stream.obs_frame(&mut self.shell.prefs) {
            self.shell.prefs_changed();
        }
        // Reviewers' names stay covered while the audience can see, and while OBS says it is streaming or recording.
        self.sharing.set_streaming_signals(self.stream.audience_on(), self.stream.obs_on_air());
        // What a plugin added to the tool rail or to Properties, and what it took away.
        self.dock.sync_tools(&self.shell.registry);
        if let Some(on) = self.plugins.take_section_change() {
            self.plugin_shape_section(on);
        }
        // A file dropped on the window opens; a sound file dropped on it is added as a sound; pictures, Aseprite, Photoshop and video go to the importers.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(first) = dropped.first().cloned() {
            if crate::app::sound::Sound::is_sound_file(&first) {
                self.sound.import_path(&first, 0.0);
            } else if !self.brush_import.drop_files(&dropped) && !self.imports.drop_files(&dropped) {
                // Several drawings dropped together: one tab each.
                let docs = drawings_among(&dropped);
                if docs.len() > 1 {
                    self.files.open_several(docs);
                } else {
                    self.open(first, &ctx);
                }
            }
        }
        // The shell first: it reads the keys, runs what they and the palette asked for, and lays its theme on egui.
        {
            let store = self.store.borrow();
            // `isAnimated`: the drawing's own say, else more than one frame. The blank start page is never an animation: it has no
            // timeline, so frames, playback and the frame keys stay off there.
            self.shell.env.animated = !crate::app::dock::timeline_panel::is_placeholder(store.doc()) && fl_export::plan::is_animated(store.doc());
            self.shell.env.reasons = reason_cx(&store);
        }
        // A still picture keeps its timeline put away; animation brings it back (`dock::still_timeline`). Not on the blank start page,
        // and not while a tile is open (a tile is drawn as a still picture of its own).
        {
            let (placeholder, nested) = self.store.try_borrow().map(|s| (crate::app::dock::timeline_panel::is_placeholder(s.doc()), s.nested_tag().is_some())).unwrap_or((true, true));
            if !placeholder && !nested {
                let animated = self.shell.env.animated;
                let mut away = self.shell.prefs.timeline_put_away;
                if self.still_timeline.follow(animated, &mut self.dock.model.borrow_mut(), &mut away) {
                    self.shell.prefs.timeline_put_away = away;
                    self.shell.prefs_changed();
                }
            }
        }
        // The menu changes the dock keeps with the workspace (and the ones the Menus page just made, which it keeps there).
        {
            let mut m = self.dock.model.borrow_mut();
            if std::mem::take(&mut self.shell.menu_edits_dirty) {
                m.set_workspace_menus(&self.shell.menu_edits);
            } else if m.revision != self.menus_rev {
                self.menus_rev = m.revision;
                let now = m.menu_edits();
                self.shell.sync_menu_edits(now);
                let id = m.state.workspace_id.clone();
                self.shell.workspace_name = m.list_workspaces().into_iter().find(|w| w.id == id).map(|w| w.name).unwrap_or_else(|| "this workspace".into());
            }
        }
        // A question or sheet from the file side takes the keys, so Escape closes it and nothing else.
        self.shell.env.modal_up = self.files.dialog_up() || self.pass6.pen_check.is_open();
        // The canvas reads the keys the shell left, and it is drawn before any sheet: while one is up they are the sheet's.
        self.canvas.overlay_up = self.shell.overlay_up();
        let loose = self.draw.is_loose();
        self.shell.loose = loose;
        // A press in the layers, the timeline or the artboards is about to change what the moved pixels are on.
        if loose && pressed_on_structure(&ctx) {
            self.land_loose();
        }
        self.shell.begin(&ctx);
        if self.shell.has_held() {
            self.land_loose();
            self.shell.run_held(&ctx);
        }
        // Quill: any input wakes him, and less motion keeps him still.
        crate::app::mascot::stage::note_input(&ctx);
        crate::app::mascot::stage::set_still(&ctx, self.shell.prefs.reduce_motion);
        // A switch of drawing is about to run: what is lifted or half-drawn lands first, so it goes into the drawing it was made on.
        if self.files.switch_pending() {
            self.land_for_switch();
        }
        // The file commands that just ran: New, Save, Close... and what is being saved in the background.
        let acts = {
            let _p = crate::app::prof::span("files.frame");
            self.files.reading = self.opening.as_ref().is_some_and(|o| o.path.is_some());
            self.files.frame(&mut self.shell)
        };
        self.do_acts(acts);
        // What Preferences holds for the canvas: the wheel, Ctrl, zoom speed, the Space tap and the person's own keys; and the undo length.
        crate::app::prefs::canvas_link::CanvasSettings::read(&self.shell.prefs_win.choices).apply(&mut self.canvas, self.shell.layered_overrides());
        {
            let steps = self.shell.prefs.history_steps;
            let mut store = self.store.borrow_mut();
            if store.history_steps() as f64 != steps {
                store.set_history_steps(steps);
            }
        }
        self.perf_frame(&ctx);
        self.door_frame(&ctx);
        self.wells_frame();
        drop(_pre);
        self.frames_seen += 1;
        let now = self.frames_seen;
        for (_, id) in self.delayed_runs.iter().filter(|(n, _)| *n <= now) {
            self.shell.request(id);
        }
        self.delayed_runs.retain(|(n, _)| *n > now);
        self.feed_frame(&ctx);
        let p = self.shell.palette();
        let rgb = |c: egui::Color32| [c.r(), c.g(), c.b()];
        self.canvas.colours = crate::app::canvas::backdrop::CanvasColours::from_tokens(rgb(p.canvas_bg), rgb(p.raised), rgb(p.text), self.shell.mode() == crate::app::shell::theme::Mode::Dark);
        self.canvas.colours.surround = self.shell.surround_kind().map(|k| crate::app::canvas::surround::Surround::new(k, &crate::app::canvas::surround::Tokens { canvas_bg: rgb(p.canvas_bg), accent: rgb(p.accent), text: rgb(p.text), chosen_bg: rgb(p.chosen_bg), rose: rgb(p.rose), sky: rgb(p.sky), light: self.shell.mode() == crate::app::shell::theme::Mode::Light }));
        let (text_col, faint) = (p.text, p.muted);
        self.window_h.set(ctx.content_rect().height());
        self.shell.top_bar(ui);
        {
            // One tab for each open drawing, in a row of its own under the menus.
            let (pal, look) = (self.shell.palette().clone(), self.shell.look());
            let m = look.metrics();
            let fill = if look == crate::app::shell::theme::Look::Crisp { pal.panel } else { pal.bg };
            let frame = egui::Frame::NONE.fill(fill).inner_margin(egui::Margin::symmetric((m.pad + 4.0) as i8, 0));
            let (files, shell) = (&mut self.files, &mut self.shell);
            egui::Panel::top("tabs-row").frame(frame).exact_size(crate::app::tabs::view::ROW_H).show_separator_line(false).show(ui, |ui| {
                files.tabs_row(ui, shell);
                if look == crate::app::shell::theme::Look::Crisp {
                    let r = ui.max_rect();
                    ui.painter().line_segment([egui::pos2(ui.clip_rect().left(), r.bottom() - 0.5), egui::pos2(ui.clip_rect().right(), r.bottom() - 0.5)], egui::Stroke::new(1.0, pal.line));
                }
            });
        }
        if self.shell.prefs.status_bar {
            let facts = self.status_facts();
            self.status_bar.show(ui, &mut self.shell, &facts);
        }
        let state = frame.wgpu_render_state().cloned();
        let mut next_unit: Option<String> = None;
        {
            let status = self.status.clone();
            let opening = self.opening.is_some();
            let canvas = &mut self.canvas;
            let store = &self.store;
            let overlays = &mut self.overlays;
            let (pal, look) = (self.shell.palette().clone(), self.shell.look());
            let (units, dark, fade_tiles) = (self.shell.prefs.units.clone(), self.shell.mode() == crate::app::shell::theme::Mode::Dark, self.shell.prefs.fade_tile_copies);
            let next_unit = &mut next_unit;
            let plugins = &self.plugins;
            let slot_menu_open = self.slots_ui.is_open();
            let mut centre = |ui: &mut egui::Ui, rect: egui::Rect| {
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                child.set_clip_rect(rect);
                canvas.show(&mut child, &mut store.borrow_mut(), state.as_ref());
                *next_unit = overlays.show(ui.ctx(), rect, canvas, &mut store.borrow_mut(), &pal, look, &units, dark, fade_tiles).next_unit;
                crate::app::tiles::slots_ui::paint_hover(ui.ctx(), canvas, &store.borrow(), rect, &pal, slot_menu_open);
                if !store.borrow().ui().playing {
                    let current = store.borrow().ui().tool.clone();
                    let hot = plugins.tools.borrow().hot(&current);
                    crate::app::plugins::overlay::paint_all(&ui.painter().with_clip_rect(rect), canvas, rect, &plugins.shared.overlays.borrow(), &current, hot.as_deref());
                }
                if let Some(text) = &status {
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(18.0), text_col);
                } else if store.borrow().ui().file_path.is_none() && !opening && store.borrow().doc().get("id").and_then(serde_json::Value::as_str) == Some("d_blank") {
                    ui.painter().text(rect.center_bottom() - egui::vec2(0.0, 28.0), egui::Align2::CENTER_CENTER, "Open a drawing with Ctrl+O, or drop one here", egui::FontId::proportional(15.0), faint);
                }
            };
            let mut env = Env { shell: &mut self.shell, store: &self.store };
            let avail = ui.available_rect_before_wrap();
            let _ = avail;
            let t0 = std::time::Instant::now();
            let _p = crate::app::prof::span("dock.show");
            self.dock.show(ui, &mut env, &mut centre);
            self.dock_ms = t0.elapsed().as_secs_f64() * 1000.0;
        }
        if let Some(u) = next_unit {
            self.shell.prefs.units = u;
            self.shell.prefs_changed();
        }
        // A sound that came in makes the timeline as tall as its rows need.
        let room = self.timeline.borrow().sounds.as_ref().and_then(|r| r.borrow_mut().take_room());
        if let Some(extra) = room {
            crate::app::sound::room::grow(&self.dock.model, extra, ctx.content_rect().height());
        }
        // Clean timeline is a setting: the panel's button and Preferences both change it, and it is kept (a picture run with --clean is not).
        if !self.args.clean {
            let mut tlp = self.timeline.borrow_mut();
            if tlp.clean != tlp.clean_synced {
                self.shell.prefs.clean_timeline = tlp.clean;
                self.shell.prefs_changed();
            } else if self.shell.prefs.clean_timeline != tlp.clean {
                tlp.clean = self.shell.prefs.clean_timeline;
            }
            tlp.clean_synced = tlp.clean;
        }
        for id in self.hub.take_commands() {
            self.shell.request(&id);
        }
        for id in self.hub.take_shows() {
            self.dock.model.borrow_mut().show_panel(&id);
        }
        if let (Some(info), Some(rect)) = (self.canvas.turn_chip(), self.dock.st.canvas) {
            let (pal, look) = (self.shell.palette().clone(), self.shell.look());
            if crate::app::canvas::chip::show(&ctx, rect, &info, &pal, look, self.shell.icons_mut()) {
                self.canvas.run(crate::app::canvas::commands::Act::ResetTurn);
                ctx.request_repaint();
            }
        }
        // A symbol carried over from the Library: its picture, the outline on the canvas, and the drop.
        crate::app::library::drag::frame(&ctx, self.dock.st.canvas, &self.canvas, self.shell.palette(), &self.draw.cmds);
        // Over the canvas only when nothing floats on top there (a window, a pop-up, the help).
        let over = self.dock.st.canvas.zip(ctx.pointer_latest_pos()).is_some_and(|(r, p)| r.contains(p) && ctx.layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background));
        self.shell.env.pointer_over_canvas = over;
        self.shell.env.tool_takes_enter = self.draw.takes_enter(&self.store.borrow());
        // The Pen and tablet page reads the pen's samples and settings, and says what the person changed.
        if self.shell.prefs_win.open {
            self.shell.pen_link.settings = self.pen.settings.clone();
            self.shell.pen_link.samples = self.pen.frame().raw.clone();
        }
        // Check my pen changes the buttons in the same settings, and keeps them.
        if self.pass6.pen_check.is_open() {
            self.pass6.pen_check.sync_settings(&self.pen.settings);
        }
        self.shell.overlays(&ctx);
        if let Some(changed) = self.shell.pen_link.changed.take() {
            self.tool_state.borrow_mut().set_pen_settings(changed);
        }
        self.wheel_prefs();
        let _w = crate::app::prof::span("windows");
        let acts = self.files.show(&ctx, &mut self.shell);
        self.do_acts(acts);
        self.export.show(&ctx, &mut self.shell);
        self.font_export.show(&ctx, &mut self.shell);
        let acts = self.imports.show(&ctx, &mut self.shell, &mut self.files);
        self.do_acts(acts);
        self.brush_import.show(&ctx, &mut self.shell);
        self.tiles_frame(&ctx);
        self.quests_frame(&ctx);
        self.onboarding_frame(&ctx);
        if self.open_swap.take() {
            self.swap.start(&self.store.borrow(), &self.shell.prefs_win.choices);
        }
        let (pal, look) = (self.shell.palette().clone(), self.shell.look());
        self.swap.show(&ctx, &self.store, &self.shell.prefs_win.choices, &self.shell.asks, &pal, look);
        for id in self.hub.take_layer_windows() {
            self.layer_win.open(&id, &self.store.borrow());
        }
        self.layer_win.show(&ctx, &self.store, &mut self.shell);
        self.page_settings.show(&ctx, &mut self.shell, &self.edit_state);
        self.snap_options.show(&ctx, &mut self.shell);
        self.more.frame(&ctx, &mut self.shell, &self.dock.info);
        self.pass6.note_exports(self.export.done);
        let acts6 = self.pass6.frame(&ctx, &mut self.shell, &mut self.files, self.canvas.settings.through_camera);
        if let Some(changed) = self.pass6.pen_check.changed.take() {
            self.tool_state.borrow_mut().set_pen_settings(changed);
        }
        self.do_acts(acts6);
        self.more.nudge.frame(&ctx, &self.store, self.shell.prefs.show_quill, &self.shell.prefs_win.choices, &self.shell.asks);
        self.saved_window.show(&ctx, &mut self.shell, &self.edit_state, self.draw.px.has_selection());
        if self.edge_card.wants_source() {
            let mut store = self.store.borrow_mut();
            let (camera, zoom) = (crate::app::canvas::compose::through_camera(&self.canvas.settings, store.ui().playing), self.canvas.zoom());
            let cx = crate::app::draw::Cx { store: &mut store, choices: &self.shell.prefs_win.choices, pen: &self.pen.settings, zoom, camera };
            let src = self.draw.edge_source(&cx);
            drop(store);
            self.edge_card.give_source(src);
        }
        self.edge_card.show(&ctx, &mut self.shell, &self.edit_state);
        self.slots_ui.show(&ctx, &mut self.shell, &mut self.store.borrow_mut());
        if let Some(mut m) = self.sel_menu.take() {
            if m.show(&ctx, &mut self.shell) {
                self.sel_menu = Some(m);
            }
        }
        // What the text options changed on words being typed, and the font under the pointer in the open font list.
        if self.draw.text_look_after_options(crate::app::controls::font_picker::is_open(&ctx)) {
            ctx.request_repaint();
        }
        self.ways.show(&ctx, &mut self.shell);
        self.offset_card.show(&ctx, &mut self.shell, &self.edit_state);
        self.stroke_line_card.show(&ctx, &mut self.shell, &self.edit_state);
        // One of the two cards' picture of the result is on the stage while it is open.
        if self.offset_card.dirty.take() | self.stroke_line_card.dirty.take() {
            self.draw.offset_preview = if self.stroke_line_card.is_open() { self.stroke_line_card.preview.clone() } else { self.offset_card.preview.clone() };
            self.draw.live_changed = true;
        }
        self.recolour.show(&ctx, &mut self.shell, self.draw.px.selection());
        self.convert.show(&ctx, &mut self.shell, self.draw.px.selection());
        if self.convert.take_release() {
            let mut store = self.store.borrow_mut();
            let (camera, zoom) = (crate::app::canvas::compose::through_camera(&self.canvas.settings, store.ui().playing), self.canvas.zoom());
            let mut cx = crate::app::draw::Cx { store: &mut store, choices: &self.shell.prefs_win.choices, pen: &self.pen.settings, zoom, camera };
            self.draw.set_pixel_selection(None, &mut cx);
        }
        if self.tip_editor.wants_source() {
            let mut store = self.store.borrow_mut();
            let (camera, zoom) = (crate::app::canvas::compose::through_camera(&self.canvas.settings, store.ui().playing), self.canvas.zoom());
            let cx = crate::app::draw::Cx { store: &mut store, choices: &self.shell.prefs_win.choices, pen: &self.pen.settings, zoom, camera };
            let src = self.draw.rotate_source(&cx);
            drop(store);
            self.tip_editor.give_source(src);
        }
        self.tip_editor.show(&ctx, &mut self.shell);
        if self.tone_card.wants_source() {
            let mut store = self.store.borrow_mut();
            let (camera, zoom) = (crate::app::canvas::compose::through_camera(&self.canvas.settings, store.ui().playing), self.canvas.zoom());
            let cx = crate::app::draw::Cx { store: &mut store, choices: &self.shell.prefs_win.choices, pen: &self.pen.settings, zoom, camera };
            let src = self.draw.rotate_source(&cx);
            drop(store);
            self.tone_card.give_source(src, &mut self.shell);
        }
        self.tone_card.show(&ctx, &mut self.shell, &self.edit_state);
        if self.rotate_card.wants_source() {
            let mut store = self.store.borrow_mut();
            let (camera, zoom) = (crate::app::canvas::compose::through_camera(&self.canvas.settings, store.ui().playing), self.canvas.zoom());
            let cx = crate::app::draw::Cx { store: &mut store, choices: &self.shell.prefs_win.choices, pen: &self.pen.settings, zoom, camera };
            let src = self.draw.rotate_source(&cx);
            drop(store);
            self.rotate_card.give_source(src, &mut self.shell);
        }
        self.rotate_card.show(&ctx, &mut self.shell, &self.edit_state);
        self.brushes.follow();
        crate::app::brushes::commands::sync_pick_commands(&self.brushes, &self.shell.registry, &mut self.shell.commands, &self.store);
        crate::app::brushes::card::show(&self.brushes, &ctx, &mut self.shell);
        crate::app::brushes::paste_card::show(&self.brushes, &ctx, &mut self.shell);
        self.lipsync.show(&ctx, &mut self.shell);
        self.stream.show(&ctx, &self.shell);
        {
            let store = self.store.clone();
            let shape = move || store.try_borrow().ok().map(|s| crate::app::release::report::doc_shape(s.doc()));
            let found = self.files.found.as_ref().map(|f| (f.name.clone(), f.saved_at));
            let calm = matches!(self.files.modal, crate::app::files::ctl::Modal::None);
            let now = ctx.input(|i| i.time);
            self.release.frame(&ctx, &mut self.shell, &crate::app::release::Inputs { now, found, shape: &shape, calm });
        }
        let acts = self.sharing.show(&ctx, &mut self.shell, &mut self.files, &self.canvas, self.dock.st.canvas);
        self.do_acts(acts);
        self.plugins.show(&ctx, &mut self.shell);
        drop(_w);
        // The help reads over every window that raises itself.
        self.shell.help.raise(&ctx);
        // The one tip that is wanted, drawn last so it sits over everything.
        crate::app::shell::tip::draw(&ctx, self.shell.palette(), self.shell.look());
        if let Some(cpu) = frame.info().cpu_usage {
            self.files.note_frame(cpu as f64 * 1000.0);
            self.export.note_frame(cpu as f64 * 1000.0);
        }
        // After the canvas has taken the new document (opening one gives it a straight view of its own).
        self.apply_args(&ctx);
        if std::mem::take(&mut self.canvas.wants_open) {
            self.open_dialog(&ctx);
        }
        self.shoot(&ctx);
        self.scrub_shots(&ctx);
        self.pen_script_frame(&ctx);
        self.perf_run(&ctx, frame);
        self.pen_overlay(&ctx);
    }
}

impl App {
    /// The tile workspace, once a frame: a new drawing starts it afresh, tile mode and the tile state agree, what it has to say is said, the
    /// panels it asked for come up, and a tile that is open says so over the canvas.
    fn tiles_frame(&mut self, ctx: &egui::Context) {
        let loads = self.store.try_borrow().map(|s| s.loads).unwrap_or(self.tile_loads);
        let mut t = self.tiles.tiles.borrow_mut();
        if loads != self.tile_loads {
            self.tile_loads = loads;
            t.fresh();
        }
        // Tile mode is the view's (Shift+T), and a tile opened for drawing turns it on: whichever moved since they last agreed wins.
        let mut o = self.overlays.opts.get();
        if t.ui.tile_mode != self.tile_sync {
            self.tile_sync = t.ui.tile_mode;
            o.tile_mode = t.ui.tile_mode;
            self.overlays.opts.set(o);
        } else if o.tile_mode != self.tile_sync {
            self.tile_sync = o.tile_mode;
            t.ui.tile_mode = o.tile_mode;
        }
        let says: Vec<String> = t.says.drain(..).collect();
        let panels: Vec<String> = t.panels.drain(..).collect();
        drop(t);
        for m in says {
            self.shell.asks.toast(&m, crate::app::ask::ToastOpts::default());
        }
        for p in panels {
            self.dock.model.borrow_mut().show_panel(&p);
        }
        crate::app::tiles::banner::show(ctx, &self.store, &self.dock.st.canvas, &mut self.shell);
    }
}

impl App {
    /// Looking through the camera, every tool works on the picked layer's art, which the page shows moved by the camera (at that layer's own
    /// speed, or the plain camera for the stage tools). The canvas holds that matrix so the pen's points and the tools' marks go through it.
    fn sync_lens(&mut self) {
        let store = self.store.borrow();
        self.canvas.stage = self.draw.works_on_page(&store);
        self.canvas.sync_lens(&store);
    }

    /// The pen's frame: take every sample since the last frame and run them through the pen path. The tools will read what comes out
    /// (`self.pen.frame().outs`); until they are here it is only checked by eye, with `--pen-debug`.
    fn pen_frame(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        self.sync_lens();
        self.pen.begin_frame(ctx, frame);
        crate::app::files::picker::note_window(frame);
        self.sync_tool_options();
        // Enter on a question, a dialog or the palette is theirs: it doesn't also finish the lasso or the pen line under them.
        self.draw.enter = !self.shell.overlay_up() && ctx.input(|i| i.key_pressed(egui::Key::Enter));
        self.draw.enter_down = ctx.input(|i| i.key_down(egui::Key::Enter));
        // Read before the tool finishes its lasso: that same Enter must not also play the animation.
        self.canvas.enter_held = self.draw.holds_enter();
        self.canvas.typing_at_start = ctx.egui_wants_keyboard_input();
        self.canvas.pen_near = self.pen.pen_near();
        if crate::app::controls::colour_field::quick_wanted() {
            let st = self.store.borrow();
            let doc = crate::app::wheel::colours::document_colours(st.doc(), crate::app::draw::on_pixel_layer(&st));
            let b = fl_doc::colour::colour_b(st.ui()).map(|b| b.to_string());
            let list = crate::app::controls::colour_field::quick_list(&st.ui().color, b.as_deref(), self.recent.borrow().list(), &doc, 30);
            crate::app::controls::colour_field::set_quick_colours(list);
        }
        self.shell.key_layer = self.store.try_borrow().ok().and_then(|st| {
            let (li, _) = crate::app::draw::edit::active_layer(st.doc(), st.ui().active_layer_id.as_deref());
            li.and_then(|i| st.doc()["layers"].get(i)).and_then(|l| l.get("kind")).and_then(|k| k.as_str()).map(String::from)
        });
        self.shell.env.tool_holds_enter = self.canvas.enter_held;
        // The canvas as the last frame left it (a pan a frame ago does not matter to a pen).
        let Some(rect) = self.dock.st.canvas else { return };
        let (modifiers, tool) = (ctx.input(|i| i.modifiers), self.store.borrow().ui().tool.clone());
        let drawing = crate::app::draw::Tool::of(&tool).is_some() || crate::app::rig::handles_tool(&tool) || tool == "artboard" || tool == "repeat" || crate::app::plugins::tools::is_plugin_tool(&tool);
        // The Hand tool and Space move the page; the other tools are not here yet, and the page moves for them as well.
        self.canvas.hand_tool = !drawing;
        // A tool the pen path has no settings for is read as the brush, so `--pen-debug` shows what a brush stroke would be told.
        let tool = if drawing || fl_pen::settings::PEN_TOOLS.contains(&tool.as_str()) { tool } else { "brush".to_string() };
        self.pen.gate = Some(crate::app::pen::Gate { rect, ctx: ctx.clone() });
        self.wheel_frame(ctx, rect);
        self.colour_wheel_frame(ctx, rect);
        self.wheel_drop_frame(ctx, rect);
        self.pen.suppress |= self.colour_wheel.busy();
        let canvas = &self.canvas;
        let hand = canvas.space_held() || !drawing;
        let pen_effect = crate::app::stream::pen::active();
        let alt_press = {
            let store = self.store.borrow();
            crate::app::canvas::wheel::alt_use(&tool, crate::app::draw::on_pixel_layer(&store).then_some("pixel"))
        };
        // With a selection tool in hand and something picked, the right button opens the selection's menu instead of painting with colour B.
        let picked = self.draw.anything_picked(&self.store.borrow());
        let select_tool = self.registry.get_tool(&tool).is_some_and(|t| t.group.as_deref() == Some("select"));
        // In tile mode a double-click on one of the copies round the drawing is for choosing what that copy shows.
        let on_slot = |p: egui::Pos2| (rect.contains(p) && ctx.layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background)).then(|| canvas.tile_slot_at(&self.store.borrow(), p, rect)).flatten().map(|n| (n, p));
        let (now_s, primary_at, double_at) = ctx.input(|i| (i.time, i.pointer.button_pressed(egui::PointerButton::Primary).then(|| i.pointer.interact_pos()).flatten(), i.pointer.button_double_clicked(egui::PointerButton::Primary).then(|| i.pointer.interact_pos()).flatten()));
        if let Some((n, _)) = primary_at.and_then(on_slot) {
            let steps = self.store.borrow().history_list().0.len();
            self.slots_ui.pressed(now_s, n, steps);
        }
        let slot_double = double_at.and_then(on_slot);
        let cx = crate::app::pen::ProcessCtx { tool: &tool, zoom: canvas.zoom(), effect: pen_effect.as_ref(), hover_drag: false, paint_wells: (self.draw.px.opts.paint_wells || crate::app::draw::right_erases(&tool)) && !(picked && select_tool), hand, alt_press, modifiers };
        self.pen.process(&cx, &|p| canvas.window_to_art(p, rect));
        // A right-click the tools had no use for, with something picked: the menu for what is picked, where it was clicked. A selection tool
        // takes it anywhere; with another tool in hand it has to land on the picked things. In the pixel workspace a right-click paints with
        // colour B for every tool that is not a selection tool, and keeps doing so.
        if let Some((n, at)) = slot_double {
            self.slots_ui.double_clicked(now_s, n, at);
        } else if self.pen.frame().outs.iter().any(|o| matches!(o, fl_pen::stream::Out::Ignored("button"))) && ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Secondary)) {
            if let Some(at) = ctx.input(|i| i.pointer.interact_pos()) {
                let art = self.canvas.window_to_art(at, rect);
                let kind = {
                    let store = self.store.borrow();
                    let bone = crate::app::rig::handles_tool(&tool) && crate::app::rig::actions::picked_bone(&store, &self.rig_acts.tools.borrow()).is_some();
                    if bone { Some(crate::app::draw::sel_menu::Kind::Bone) } else { self.draw.menu_kind_at(&store, select_tool, (art.0, art.1)) }
                };
                if let Some(kind) = kind {
                    self.sel_menu = Some(crate::app::draw::sel_menu::SelMenu::open(at, kind));
                }
            }
        }
        self.draw_frame(ctx, frame);
        // A right-click with the pencil or the brush that was not a drag: the menu for what is picked under it, else the page's own.
        if std::mem::take(&mut self.draw.right_menu) {
            if let Some(at) = ctx.input(|i| i.pointer.interact_pos().or(i.pointer.latest_pos())) {
                let art = self.canvas.window_to_art(at, rect);
                let kind = self.draw.menu_kind_at(&self.store.borrow(), false, (art.0, art.1)).unwrap_or(crate::app::draw::sel_menu::Kind::Canvas);
                self.sel_menu = Some(crate::app::draw::sel_menu::SelMenu::open(at, kind));
            }
        }
        // Check my pen takes the raw readings too.
        let raw = self.pen.frame().raw.clone();
        self.pass6.pen_check.feed(&raw, ctx.input(|i| i.time));
        // The Artboard tool takes the same samples (with the store free: it changes the boards through the shared store).
        let outs = self.pen.frame().outs.clone();
        self.boards.apply(&outs, self.canvas.zoom());
        // The Repeat tool takes the same samples: it moves a repeat's handle through the shared store.
        self.repeat_tool.apply(&outs, &self.store, &self.draw.cmds, &self.draw.snap, &crate::app::draw::kinds::kinds(), self.canvas.zoom());
        // A plugin's own tool takes the same samples.
        self.plugins.apply_outs(&outs, self.canvas.zoom(), &self.draw.snap);
    }

    /// The tool wheel, once a frame, after the pen's samples are in and before the strokes are made: it reads the key and the pen's button,
    /// runs the ring, draws it, and does what a pick means. While it is up (and a moment after) the pen's presses are not the page's.
    fn wheel_frame(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        use crate::app::wheel::{paint, places};
        let now = ctx.input(|i| i.time);
        let kind = places::Kind::of_layer(crate::app::draw::on_pixel_layer(&self.store.borrow()));
        // Shift and the backtick key are the colour wheel's: once the tool wheel is up it stays up, and it does not open while the colour wheel is.
        let (up, other_up) = (self.wheel.ring.active(), self.colour_wheel.ring.active());
        let (keys, escape, egui_pointer) = ctx.input(|i| (crate::app::wheel::Keys { backtick: i.key_down(egui::Key::Backtick), shift: i.modifiers.shift, other_mod: i.modifiers.ctrl || i.modifiers.alt || i.modifiers.mac_cmd, typing: false }, i.key_pressed(egui::Key::Escape), i.pointer.latest_pos()));
        let keys = crate::app::wheel::Keys { typing: crate::app::shell::text_box_has_keyboard(ctx), ..keys };
        let key = crate::app::wheel::tool_key(keys, up, other_up);
        let barrel_bit = self.wheel_barrel_bit(fl_pen::buttons::BarrelAction::ToolWheel);
        let open_ok = self.wheel_open_ok();
        let in_hand = self.store.borrow().ui().tool.clone();
        let frame = crate::app::wheel::Frame { samples: &self.pen.frame().raw, egui_pointer, key, escape, barrel_bit, view: rect, open_ok: &open_ok, kind, tool: &in_hand, now };
        let picked = self.wheel.update(&frame);
        self.pen.suppress = self.wheel.busy();
        // Letting go on the tool already in hand (it starts out chosen) changes nothing, so it runs nothing.
        if let Some(id) = picked.filter(|id| id.strip_prefix("tools.") != Some(in_hand.as_str())) {
            self.wheel_pick(&id);
        }
        // Right-click on a place of a ring that is left open empties it.
        if let (true, Some(c), Some(p)) = (self.wheel.ring.active(), self.wheel.ring.centre(), egui_pointer) {
            if ctx.input(|i| i.pointer.secondary_clicked()) {
                if let Some(slot) = crate::app::wheel::edit::slot_under(c, p) {
                    if crate::app::wheel::edit::empty_place(&mut self.wheel.prefs, kind, slot) {
                        places::save(&self.wheel.prefs);
                        self.shell.say("Emptied that place. Drag a tool from the tool bar onto it to fill it again.".into());
                    }
                }
            }
        }
        let pointer = self.wheel.pointer(egui_pointer);
        let slow = paint::slow_motion();
        let scene = paint::Scene::up(&self.wheel.ring, pointer, now).or_else(|| self.wheel.bye.as_ref().filter(|_| !self.shell.prefs.reduce_motion).and_then(|b| paint::Scene::leaving(b, now, slow)));
        self.wheel_paint(ctx, scene, false);
    }

    /// Draws a scene of the tool wheel or the colour wheel (`colour`): the places it shows are what the person has set, read now while it is
    /// up and remembered as drawn while it fans away.
    fn wheel_paint(&mut self, ctx: &egui::Context, scene: Option<crate::app::wheel::paint::Scene>, colour: bool) {
        use crate::app::wheel::paint;
        let Some(scene) = scene else { return };
        let now = ctx.input(|i| i.time);
        let (pal, look, calm) = (self.shell.palette().clone(), self.shell.look(), self.shell.prefs.reduce_motion);
        let skin = paint::Skin { pal: &pal, look, calm, now, slow: paint::slow_motion(), scope: if colour { "colour wheel" } else { "tool wheel" } };
        if scene.gone.is_none() {
            let (chips, in_hand) = if colour { self.colour_look() } else { self.tool_look() };
            paint::paint(ctx, &scene, &chips, in_hand.as_ref(), self.shell.icons_mut(), &skin);
            let w = if colour { &mut self.colour_wheel } else { &mut self.wheel };
            w.last_look = Some((chips, in_hand));
            // While it is up it follows the pen, which egui does not hear about.
            ctx.request_repaint();
        } else {
            // Going: it draws what it showed, and only repaints while it moves.
            let w = if colour { &mut self.colour_wheel } else { &mut self.wheel };
            if let Some((chips, in_hand)) = w.last_look.take() {
                paint::paint(ctx, &scene, &chips, in_hand.as_ref(), self.shell.icons_mut(), &skin);
                let w = if colour { &mut self.colour_wheel } else { &mut self.wheel };
                w.last_look = Some((chips, in_hand));
            }
        }
    }

    /// The pen button (as the bit its samples carry) that is set to `action`, or 0.
    fn wheel_barrel_bit(&self, action: fl_pen::buttons::BarrelAction) -> u32 {
        let pen = &self.pen.settings.pen;
        let (first, second) = if pen.swap_buttons { (crate::app::pen::sample::bits::BARREL2, crate::app::pen::sample::bits::BARREL1) } else { (crate::app::pen::sample::bits::BARREL1, crate::app::pen::sample::bits::BARREL2) };
        if pen.barrel1 == action { first } else if pen.barrel2 == action { second } else { 0 }
    }

    /// Where a wheel may open: on the canvas, not under a panel, a menu or a window.
    fn wheel_open_ok(&self) -> impl Fn(egui::Pos2) -> bool + use<> {
        let gate = self.pen.gate.as_ref().map(|g| (g.rect, g.ctx.clone()));
        move |p: egui::Pos2| gate.as_ref().is_none_or(|(r, c)| r.contains(p) && c.layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background))
    }

    /// The tool wheel's places for the layer in hand, and the tool in hand for its middle.
    fn tool_look(&self) -> (Vec<Option<crate::app::wheel::paint::Chip>>, Option<crate::app::wheel::paint::Chip>) {
        let kind = crate::app::wheel::places::Kind::of_layer(crate::app::draw::on_pixel_layer(&self.store.borrow()));
        let tool = self.store.borrow().ui().tool.clone();
        let chips = (0..crate::app::wheel::ring::SLOTS).map(|s| self.wheel.prefs.id(kind, s).and_then(|id| self.wheel_chip(id, &tool, kind))).collect();
        (chips, self.wheel_chip(&format!("tools.{tool}"), &tool, kind))
    }

    /// The colours on the colour wheel (pinned ones where they were put, then the recent and the drawing's own), as places, and colour A
    /// with colour B beside it for the middle. Also leaves the list of colours in `colour_ring`, which a pick takes from.
    fn colour_look(&mut self) -> (Vec<Option<crate::app::wheel::paint::Chip>>, Option<crate::app::wheel::paint::Chip>) {
        use crate::app::wheel::{colours, paint};
        self.colour_ring_refresh();
        let (a, b) = {
            let st = self.store.borrow();
            (st.ui().color.clone(), st.ui().fill_color.clone())
        };
        let chip = |hex: &str, on: bool, partner: Option<egui::Color32>, mark: Option<char>| {
            let tip = if mark == Some('B') { "Colour B. Pick it to make it colour A" } else { "Make it colour A" };
            colours::colour32(hex).map(|col| paint::Chip { label: colours::label(hex), tip: tip.into(), icon: String::new(), hue: paint::Hue::Rose, on, tool: true, swatch: Some(col), partner, mark })
        };
        let chips = self.colour_ring.iter().enumerate().map(|(i, c)| c.as_deref().and_then(|c| chip(c, colours::same(c, &a), None, self.colour_pins.locked(i)))).collect();
        let partner = b.as_deref().and_then(colours::colour32);
        (chips, chip(&a, true, partner, None))
    }

    /// Works out which colours are on the colour wheel: the pinned ones, then the recent and the drawing's own.
    fn colour_ring_refresh(&mut self) {
        let (doc, a, b) = {
            let st = self.store.borrow();
            (crate::app::wheel::colours::document_colours(st.doc(), crate::app::draw::on_pixel_layer(&st)), st.ui().color.clone(), fl_doc::colour::colour_b(st.ui()))
        };
        self.colour_ring = crate::app::wheel::colours::layout(&self.colour_pins, self.recent.borrow().list(), &doc, &a, b.as_deref());
    }

    /// The colour wheel, once a frame, like the tool wheel: Shift and the backtick key or a pen button, a flick, and a let-go that makes
    /// the colour colour A.
    fn colour_wheel_frame(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        use crate::app::wheel::{colours, edit, paint};
        let now = ctx.input(|i| i.time);
        let (up, other_up) = (self.colour_wheel.ring.active(), self.wheel.ring.active());
        let (keys, escape, egui_pointer) = ctx.input(|i| (crate::app::wheel::Keys { backtick: i.key_down(egui::Key::Backtick), shift: i.modifiers.shift, other_mod: i.modifiers.ctrl || i.modifiers.alt || i.modifiers.mac_cmd, typing: false }, i.key_pressed(egui::Key::Escape), i.pointer.latest_pos()));
        let keys = crate::app::wheel::Keys { typing: crate::app::shell::text_box_has_keyboard(ctx), ..keys };
        let key = crate::app::wheel::colour_key(keys, up, other_up);
        let barrel_bit = self.wheel_barrel_bit(fl_pen::buttons::BarrelAction::ColourWheel);
        let open_ok = self.wheel_open_ok();
        // The colour in hand starts out chosen, so a let-go that never moved keeps it.
        if !self.colour_wheel.ring.active() {
            self.colour_ring_refresh();
        }
        let a = self.store.borrow().ui().color.clone();
        let in_hand = colours::place_of(&self.colour_ring, &a);
        let frame = crate::app::wheel::Frame { samples: &self.pen.frame().raw, egui_pointer, key, escape, barrel_bit, view: rect, open_ok: &open_ok, kind: crate::app::wheel::places::Kind::Vector, tool: "", now };
        let done = self.colour_wheel.update_slot(&frame, in_hand);
        if let crate::app::wheel::ring::Done::Picked(slot) = done {
            if let Some(hex) = colours::pick(&self.colour_ring, slot, &a) {
                self.colour_pick(&hex);
            }
        }
        // Right-click on a place of a ring that is left open takes the pin off a colour you put there.
        if let (true, Some(c), Some(p)) = (self.colour_wheel.ring.active(), self.colour_wheel.ring.centre(), egui_pointer) {
            if ctx.input(|i| i.pointer.secondary_clicked()) {
                if let Some(slot) = edit::slot_under(c, p) {
                    if let Some(m) = self.colour_pins.locked(slot) {
                        self.shell.say(format!("That place always shows colour {m}. You can move it in Preferences > Pen and tablet."));
                    } else if self.colour_pins.unpin(slot) {
                        colours::save(&self.colour_pins);
                        self.shell.say("Unpinned. That place fills in by itself again.".into());
                    } else {
                        self.shell.say("That place fills in by itself. Drag a colour onto it to pin one there.".into());
                    }
                }
            }
        }
        let pointer = self.colour_wheel.pointer(egui_pointer);
        let slow = paint::slow_motion();
        let scene = paint::Scene::up(&self.colour_wheel.ring, pointer, now).or_else(|| self.colour_wheel.bye.as_ref().filter(|_| !self.shell.prefs.reduce_motion).and_then(|b| paint::Scene::leaving(b, now, slow)));
        self.wheel_paint(ctx, scene, true);
    }

    /// A colour picked on the colour wheel becomes colour A, as if picked in the Palette panel, and goes on the recent list.
    fn colour_pick(&mut self, hex: &str) {
        {
            let mut st = self.store.borrow_mut();
            let mut cx = crate::app::colours::gradients::Ctx { store: &mut st, choices: &self.shell.prefs_win.choices, wells: &self.grad_wells, pixel_wells: self.wells.get() };
            cx.set_colour_in(crate::app::colours::gradients::Well::Stroke, hex);
        }
        self.grad_wells.borrow_mut().end_gesture();
        self.recent.borrow_mut().note(hex);
    }

    /// Dragging a tool (from the tool bar) or a colour (from the Colours or Palette panel) onto a place of a wheel you have open puts it
    /// there, kept between runs, and the wheel stays open for more. A drag never opens a wheel itself, so moving tools and colours round
    /// their panels never brings one up.
    fn wheel_drop_frame(&mut self, ctx: &egui::Context, _rect: egui::Rect) {
        use crate::app::wheel::{colours, edit, places};
        let (pointer, esc) = ctx.input(|i| (i.pointer.latest_pos(), i.key_pressed(egui::Key::Escape)));
        let carry = edit::carrying(ctx);
        if esc && carry.is_some() {
            edit::cancel(ctx);
        }
        self.wheel.carrying = carry.as_ref().is_some_and(|p| matches!(p, edit::Payload::Tool(_)));
        self.colour_wheel.carrying = carry.as_ref().is_some_and(|p| matches!(p, edit::Payload::Colour(_)));
        let dropped = edit::take_dropped(ctx);
        // A colour carried to the open colour wheel blooms into a blob that previews the place it is over, and springs into the one it
        // is dropped on (or shrinks away).
        let ring_at = self.colour_wheel.ring.centre();
        let drop_slot = |c: Option<egui::Pos2>| c.zip(pointer).and_then(|(c, q)| edit::slot_under(c, q));
        let hex_colour = |p: &edit::Payload| match p {
            edit::Payload::Colour(h) => colours::colour32(h),
            edit::Payload::Tool(_) => None,
        };
        let calm = self.shell.prefs.reduce_motion;
        let now = ctx.input(|i| i.time);
        let frame = crate::app::wheel::bloop::Frame {
            carrying: carry.as_ref().and_then(hex_colour),
            ring: ring_at,
            pointer,
            dropped: dropped.as_ref().and_then(hex_colour).map(|c| (c, drop_slot(ring_at))),
            now,
            calm,
        };
        self.colour_wheel.bloop.step(&frame);
        if let (true, Some(c)) = (self.colour_wheel.bloop.animating(), ring_at.or(self.colour_wheel.bye.map(|b| b.centre))) {
            let b = self.colour_wheel.bloop;
            if let Some(v) = b.view(c, pointer, now, calm) {
                crate::app::wheel::bloop::paint_bloop(ctx, &v, b.colour, self.shell.palette());
                ctx.request_repaint();
            }
        }
        let Some(p) = dropped else { return };
        let colour = matches!(p, edit::Payload::Colour(_));
        let ring = if colour { &self.colour_wheel.ring } else { &self.wheel.ring };
        let Some(slot) = ring.centre().zip(pointer).and_then(|(c, q)| edit::slot_under(c, q)) else { return };
        let kind = places::Kind::of_layer(crate::app::draw::on_pixel_layer(&self.store.borrow()));
        match p {
            edit::Payload::Tool(t) => {
                let allowed = places::candidates(&self.shell.registry.all_tools(), kind);
                if edit::put_tool(&mut self.wheel.prefs, kind, slot, &t, &allowed).is_some() {
                    places::save(&self.wheel.prefs);
                    let label = self.shell.registry.get_tool(&t).map(|t| t.label.clone()).unwrap_or(t);
                    self.shell.say(format!("{label} is on the tool wheel now."));
                } else {
                    self.shell.say("That tool is not one for this kind of layer, so it can't go on this wheel.".into());
                }
                self.wheel.ring.stay_open();
            }
            edit::Payload::Colour(hex) if self.colour_pins.locked(slot).is_some() => {
                // Dropped on colour A's or colour B's place: it becomes that colour.
                if self.colour_pins.locked(slot) == Some('B') {
                    self.store.borrow_mut().set_ui_with(|u| u.fill_color = Some(hex.clone()));
                    self.recent.borrow_mut().note(&hex);
                    self.shell.say(format!("{} is colour B now.", colours::label(&hex)));
                } else {
                    self.colour_pick(&hex);
                    self.shell.say(format!("{} is colour A now.", colours::label(&hex)));
                }
                self.colour_ring_refresh();
                self.colour_wheel.ring.stay_open();
            }
            edit::Payload::Colour(hex) => {
                if self.colour_pins.put(slot, &hex) {
                    colours::save(&self.colour_pins);
                    self.colour_ring_refresh();
                    self.shell.say(format!("{} is pinned to the colour wheel.", colours::label(&hex)));
                }
                self.colour_wheel.ring.stay_open();
            }
        }
        ctx.request_repaint();
    }

    /// What a place says on the ring: its name, what it does, and whether it is what is in hand. `None` for something that is no longer there.
    fn wheel_chip(&self, id: &str, tool: &str, kind: crate::app::wheel::places::Kind) -> Option<crate::app::wheel::paint::Chip> {
        use crate::app::wheel::places;
        let chip = |label: &str, tip: &str, icon: &str, on: bool, tool: bool| Some(crate::app::wheel::paint::Chip { label: places::chip_label(label).into(), tip: tip.into(), icon: icon.into(), hue: places::hue_of(id), on, tool, swatch: None, partner: None, mark: None });
        if let Some(p) = places::extras(kind).into_iter().find(|p| p.id == id) {
            return chip(&p.label, &p.tip, places::icon_of(id), false, false);
        }
        if let Some(t) = id.strip_prefix("tools.") {
            let t = self.shell.registry.get_tool(t)?;
            return chip(&t.label, &format!("Take the {} tool", t.label.to_lowercase()), &t.icon, t.id == tool, true);
        }
        let c = self.shell.registry.get_command(id)?;
        chip(c.label.trim_end_matches("..."), c.description.as_deref().unwrap_or(""), places::icon_of(id), false, false)
    }

    /// What a pick on the wheel does: a tool or a command runs as if chosen from the menu (and says why if it can't), and the two size
    /// places step the size of the tool in hand.
    fn wheel_pick(&mut self, id: &str) {
        use crate::app::wheel::places;
        match id {
            places::BIGGER | places::SMALLER => {
                let dir = if id == places::BIGGER { 1 } else { -1 };
                if crate::app::draw::on_pixel_layer(&self.store.borrow()) {
                    self.shell.request(if dir > 0 { "pixel.sizeUp" } else { "pixel.sizeDown" });
                    return;
                }
                let tool = self.store.borrow().ui().tool.clone();
                let Some(which) = places::vector_size_of(&tool) else {
                    self.shell.say("This tool has no size to change.".into());
                    return;
                };
                let mut st = self.tool_state.borrow_mut();
                let now = match which {
                    "pencil" => st.settings.pencil_size,
                    "eraser" => st.settings.eraser_size,
                    "shape" => st.settings.shape_stroke,
                    // The vector brush's own settings (the ones the bar and the panel show), not the pixel brush's.
                    _ => self.store.borrow().ui().brush.size,
                };
                let Some(n) = places::step_size(now, dir) else {
                    drop(st);
                    self.shell.say(if dir > 0 { "As big as it goes." } else { "As small as it goes." }.into());
                    return;
                };
                match which {
                    "pencil" => st.set_settings(|t| t.pencil_size = n),
                    "eraser" => st.set_settings(|t| t.eraser_size = n),
                    "shape" => st.set_settings(|t| t.shape_stroke = n),
                    _ => {}
                }
                drop(st);
                if which == "brush" {
                    self.store.borrow_mut().set_ui_with(|u| u.brush.size = n);
                }
                self.shell.say(format!("Size {}", if n.fract() == 0.0 { format!("{n:.0}") } else { format!("{n:.1}") }));
            }
            other => self.shell.request(other),
        }
    }

    /// Preferences > Pen and tablet: what each place can be goes in while it is open, and a change comes out and is kept.
    fn wheel_prefs(&mut self) {
        use crate::app::wheel::places;
        if self.shell.prefs_win.open {
            let tools = self.shell.registry.all_tools();
            let w = &mut self.shell.pen_link.wheel;
            w.prefs = self.wheel.prefs.clone();
            w.colour_ab = (self.colour_pins.a_at, self.colour_pins.b_at);
            if w.vector.is_empty() {
                w.vector = places::candidates(&tools, places::Kind::Vector);
                w.pixel = places::candidates(&tools, places::Kind::Pixel);
            }
        }
        if let Some(p) = self.shell.pen_link.wheel.changed.take() {
            self.wheel.prefs = p;
            places::save(&self.wheel.prefs);
        }
        if let Some((b, at)) = self.shell.pen_link.wheel.colour_ab_changed.take() {
            self.colour_pins.set_at(b, at);
            crate::app::wheel::colours::save(&self.colour_pins);
        }
    }

    /// Quill's first-run hello: what it needs to know, drawing it, and what is done when it ends.
    fn onboarding_frame(&mut self, ctx: &egui::Context) {
        use crate::app::onboarding::{flow, ui::{Go, Know, Out}};
        if self.meet.replace(false) {
            self.onboarding.open(false);
        }
        // A name for a drawing a quest put on the page, once it has.
        if let Some((before, name, at)) = self.pending_name.clone() {
            let now_id = self.store.borrow().doc().get("id").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
            if now_id != before {
                self.pending_name = None;
                if self.store.borrow().doc().get("name").and_then(serde_json::Value::as_str) == Some("Untitled") {
                    self.store.borrow_mut().update("Name drawing", |d| { d.set(&[], "name", serde_json::json!(name)); }, Default::default());
                }
            } else if at.elapsed().as_secs() > 15 {
                self.pending_name = None;
            }
        }
        let playing = self.quests.st.borrow().playing().map(|(q, _, _)| q.id.clone());
        self.onboarding.make_way_for_quest(playing.as_deref());
        if !self.onboarding.is_open() {
            return;
        }
        let interests = self.onboarding.interests();
        let (tiles_on, tuck_ids, tuck_names) = {
            let f = self.plugins.features.borrow();
            let table: Vec<flow::TuckFeature> = f.features.list.iter().map(|d| flow::TuckFeature { id: d.id.clone(), on: f.features.is_on(&d.id), requires: d.requires.clone() }).collect();
            let ids = flow::features_to_tuck(&interests, &table);
            let mut names: Vec<String> = Vec::new();
            for id in &ids {
                let name = if flow::STREAM_FEATURES.contains(&id.as_str()) { flow::STREAMING_NAME.to_string() } else { f.features.list.iter().find(|d| d.id == *id).map(|d| d.name.clone()).unwrap_or_else(|| id.clone()) };
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            (f.features.is_on("tiles"), ids, names)
        };
        let completed = self.quests.st.borrow().progress().completed.clone();
        let usable: Vec<String> = interests.iter().filter(|i| *i != "tiles" || tiles_on).cloned().collect();
        let plan = flow::plan_for(&usable, &completed);
        let template_name = crate::app::files::templates::all().iter().find(|t| t.id == plan.template).map(|t| t.name.clone());
        let know = Know { completed: &completed, tuck_ids: tuck_ids.clone(), tuck_names, tiles_on, template_name };
        match self.onboarding.show(ctx, &mut self.shell, &know) {
            Out::Open => {}
            Out::Skipped => {
                self.shell.prefs.onboarded = true;
                self.shell.prefs_changed();
                self.shell.asks.toast(&crate::app::mascot::lines::line("onboarding.skipped", &[]), crate::app::ask::ToastOpts::default());
                if self.onboarding.first_run && self.shell.prefs.show_welcome {
                    self.files.open_welcome();
                }
            }
            Out::Finished { go, state, plan } => {
                self.shell.prefs.onboarded = true;
                self.shell.prefs_changed();
                self.dock.model.borrow_mut().apply_workspace(plan.workspace);
                if let Some(p) = plan.panel {
                    self.dock.model.borrow_mut().show_panel(p);
                }
                let name = if state.name.trim().is_empty() { "Untitled".to_string() } else { state.name.trim().to_string() };
                // Put away the areas none of the picks need, and say how to get them back.
                if state.tuck && !tuck_ids.is_empty() {
                    use crate::app::prefs::plugins_link::FeatureAct;
                    for id in &tuck_ids {
                        self.shell.plugins_link.borrow_mut().feature_acts.push(FeatureAct::Set(id.clone(), false));
                    }
                    let (link, back) = (self.shell.plugins_link.clone(), tuck_ids.clone());
                    let names = crate::app::onboarding::flow::name_list(&self.last_tuck_names(&tuck_ids));
                    self.shell.asks.toast(&crate::app::mascot::lines::line("onboarding.tucked", &[("names", &names)]), crate::app::ask::ToastOpts { duration_ms: Some(12_000), action: Some(crate::app::ask::Action::new("Bring them back", move || {
                        for id in &back {
                            link.borrow_mut().feature_acts.push(FeatureAct::Set(id.clone(), true));
                        }
                    })), ..Default::default() });
                }
                let ready = |this: &mut Self| {
                    this.shell.asks.toast(&crate::app::mascot::lines::line("onboarding.ready", &[("name", &name)]), crate::app::ask::ToastOpts { kind: Some(crate::app::ask::Kind::Success), ..Default::default() });
                };
                match go {
                    Go::Blank if plan.blank == Some("blank-pixel") => self.files.show_named("pixel"),
                    Go::Template | Go::Blank if go == Go::Template || plan.blank.is_some_and(|b| b != "blank-pixel") => {
                        let id = if go == Go::Template { plan.template } else { plan.blank.unwrap_or(plan.template) };
                        if let Some(t) = crate::app::files::templates::all().iter().find(|t| t.id == id) {
                            let (mut doc, blobs) = t.make();
                            doc["name"] = serde_json::json!(name);
                            let mut acts = Vec::new();
                            self.files.guard(crate::app::files::ctl::After::Make { doc, blobs, label: name.to_lowercase() }, &mut self.shell, &mut acts);
                            self.do_acts(acts);
                            ready(self);
                        }
                    }
                    Go::Quest => {
                        let before = self.store.borrow().doc().get("id").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                        self.pending_name = Some((before, name.clone(), std::time::Instant::now()));
                        self.quests.st.borrow_mut().cmds.push(crate::app::quests::runtime::Cmd::Play(plan.quest.clone()));
                    }
                    _ => {
                        if self.store.borrow().doc().get("name").and_then(serde_json::Value::as_str) == Some("Untitled") {
                            self.store.borrow_mut().update("Name drawing", |d| { d.set(&[], "name", serde_json::json!(name)); }, Default::default());
                        }
                        ready(self);
                    }
                }
            }
        }
    }

    fn last_tuck_names(&self, ids: &[String]) -> Vec<String> {
        use crate::app::onboarding::flow;
        let f = self.plugins.features.borrow();
        let mut names: Vec<String> = Vec::new();
        for id in ids {
            let name = if flow::STREAM_FEATURES.contains(&id.as_str()) { flow::STREAMING_NAME.to_string() } else { f.features.list.iter().find(|d| d.id == *id).map(|d| d.name.clone()).unwrap_or_else(|| id.clone()) };
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// The Plugin shape section of Properties comes (some installed plugin may make shapes) or goes.
    fn plugin_shape_section(&mut self, on: bool) {
        use crate::app::plugins::shape_panel::{PluginShapePanel, SECTION};
        if on {
            let mut def = fl_doc::registry::PanelDef::new(SECTION, "Plugin shape", "plugin", "right");
            def.order = Some(37.0);
            def.help = Some("plugin-shapes".into());
            let info = crate::app::dock::info::PanelInfo { short: Some("Plugin shape".into()), blurb: "A shape a plugin made: change its settings, or turn the plugin on.".into(), group: "properties".into(), section: true, idle: Some("Select a shape a plugin made".into()), keywords: ["plugin", "shape", "settings", "star"].iter().map(|s| s.to_string()).collect() };
            self.shell.registry.register_panel(def.clone());
            self.dock.add_panel(&def, info, Box::new(PluginShapePanel::new(Rc::downgrade(&self.plugins), self.store.clone())));
        } else {
            self.shell.registry.unregister_panel(SECTION);
            self.dock.remove_panel(SECTION);
        }
    }

    /// What the artboards and the clip flow do each frame: keep what the view remembers about each board, hand over the canvas's size,
    /// carry out what the panels and commands asked of the window, and move a flow being tried on.
    fn boards_frame(&mut self, ctx: &egui::Context) {
        use crate::app::boards::Ask;
        if let Some(r) = self.dock.st.canvas {
            self.boards.vp.set((r.width() as f64, r.height() as f64));
        }
        self.boards.sync();
        self.font.frame(self.shell.registry.get_command("font.new").is_some(), ctx);
        crate::app::boards::underlay::set_frames(self.boards.view.borrow().frames());
        self.flow.tick(self.canvas.came_round());
        for m in std::mem::take(&mut self.flow.tried.borrow_mut().says) {
            self.shell.asks.toast(&m, crate::app::ask::ToastOpts::default());
        }
        if self.flow.trying().is_some() {
            ctx.request_repaint();
        }
        let asks: Vec<Ask> = std::mem::take(&mut *self.boards.asks.borrow_mut());
        for a in asks {
            match a {
                Ask::FitAll => {
                    if let Some((zoom, pan_x, pan_y)) = self.boards.fit_all_view() {
                        self.boards.set_view(zoom, pan_x, pan_y);
                    } else {
                        self.canvas.run(crate::app::canvas::commands::Act::Fit);
                    }
                }
                Ask::ZoomToOpen => self.canvas.run(crate::app::canvas::commands::Act::Fit),
                Ask::Export(doc) => self.export.open_doc(doc),
                Ask::ExportBoards(ids) => self.export.open_boards(ids),
                Ask::Panel(id) => self.dock.model.borrow_mut().show_panel(id),
                Ask::Say(m) => {
                    self.shell.asks.toast(&m, crate::app::ask::ToastOpts::default());
                }
                Ask::Run(id) => self.shell.request(id),
            }
        }
    }

    /// Copies what the Tool options panel changed into the drawing tools and the pen path, and keeps the colours' shared bits current.
    fn sync_tool_options(&mut self) {
        self.lasso_open.set(self.draw.sel.lasso_open() || self.draw.gest_open());
        self.undo_hooks.after_frame();
        let pair = crate::app::colours::start_pair_of(self.shell.prefs.start_colours.id(), self.shell.palette());
        if *self.start_pair.borrow() != pair {
            *self.start_pair.borrow_mut() = pair;
        }
        // The Pixel workspace's colour boxes.
        self.draw.px.opts.paint_wells = self.dock.model.borrow().state.workspace_id == "pixel";
        self.wells.set(self.draw.px.opts.paint_wells);
        let mut st = self.tool_state.borrow_mut();
        // Tools that have a size share it: a change on one goes to the rest, before the tools are told.
        if let Ok(mut store) = self.store.try_borrow_mut() {
            let on_pixel = crate::app::draw::on_pixel_layer(&store);
            crate::app::tool_options::size_link::sync(&mut self.size_link, &mut store, &mut st, self.shell.prefs.tools_share_size, on_pixel);
        }
        // Keep what the UI remembers for the next launch (a change only).
        {
            let now = fl_doc::ui_memory::remembered_of(self.store.borrow().ui());
            if self.last_remembered.as_ref() != Some(&now) {
                if self.last_remembered.is_some() && st.remembered() != now {
                    st.set_remembered(Some(now.clone()));
                }
                self.last_remembered = Some(now);
            }
        }
        st.sel_count = self.draw.px.selection().map(|m| fl_pixel::mask::mask_count(&m)).unwrap_or(0);
        st.clone_source = self.draw.dab.clone.aim.source.map(|p| (p.x, p.y));
        if std::mem::take(&mut st.clone_forget) {
            self.draw.cmds.borrow_mut().push(crate::app::draw::clip::ToolCmd::Clone(crate::app::draw::dab::retouch::CloneCmd::Forget));
        }
        // A pen was used: the pressure switches show from now on.
        if self.pen.frame().pen_active {
            st.mark_pen_seen();
        }
        // The Edit points and Width options: what they ask for goes to the tools, and what the tools have goes back for them to show.
        for a in st.gest_acts.drain(..) {
            self.draw.cmds.borrow_mut().push(crate::app::draw::clip::ToolCmd::Gest(a));
        }
        if let Ok(s) = self.store.try_borrow() {
            st.gest_info = self.draw.gest_info(&s);
            st.xf_info = self.draw.xf_info(&s);
            *self.edit_state.picked.borrow_mut() = self.draw.picked_box(&s);
            *self.edit_state.who.borrow_mut() = self.edit_state.typing.take().then(|| self.draw.who_now(&s));
        }
        // A dash, arrow head or width chosen: the picked shapes get it on the next frame.
        for r in st.style_reqs.drain(..) {
            self.draw.cmds.borrow_mut().push(crate::app::draw::clip::ToolCmd::Style(r));
        }
        self.draw.settings.mouse_thins = self.shell.prefs.mouse_thins;
        if st.version != self.tool_version {
            self.tool_version = st.version;
            self.draw.settings.pencil_size = st.settings.pencil_size;
            self.draw.settings.eraser_size = st.settings.eraser_size;
            self.draw.settings.pick_active_layer_only = st.settings.pick_active_layer_only;
            self.draw.settings.hold_ms = st.settings.quick_hold_ms;
            self.draw.settings.record_detail = st.settings.record_detail;
            self.draw.settings.record_path = st.settings.record_keep == "path";
            self.draw.settings.record_face = st.settings.record_face;
            self.draw.settings.pencil_clean = st.settings.pencil_clean;
            self.draw.settings.pencil_tip = st.settings.pencil_tip;
            self.draw.shape.plane = fl_geom::perspective_plane::PlaneChoice::from_word(&st.settings.perspective_plane);
            self.draw.shape.stroke = st.settings.shape_stroke;
            self.draw.shape.corner_radius = st.settings.corner_radius;
            self.draw.shape.polygon_sides = st.settings.polygon_sides;
            self.draw.shape.star_points = st.settings.star_points;
            self.draw.shape.star_inner = st.settings.star_inner;
            self.draw.shape.line = fl_geom::line_style::LineStyleChoice {
                line_dash: Some(st.settings.line_dash.clone()),
                line_width: Some(st.settings.line_width.clone()),
                arrow_start: Some(st.settings.arrow_start.clone()),
                arrow_end: Some(st.settings.arrow_end.clone()),
            };
            self.draw.fill = st.fill;
            self.draw.mirror = st.mirror;
            self.draw.cling = st.cling;
            self.draw.media.soft = st.soft.clone();
            self.draw.media.dry = st.dry.clone();
            self.draw.dab.clone.settings = st.clone_stamp.clone();
            self.draw.dab.blur = st.blur.clone();
            self.draw.dab.sharpen = st.sharpen.clone();
            self.draw.px.select = st.select;
            let sym = match st.mirror.mode {
                crate::app::draw::mirror::Mode::Off => fl_pixel::ink::Symmetry::Off,
                crate::app::draw::mirror::Mode::Across => fl_pixel::ink::Symmetry::H,
                crate::app::draw::mirror::Mode::Down => fl_pixel::ink::Symmetry::V,
                crate::app::draw::mirror::Mode::Both => fl_pixel::ink::Symmetry::Both,
            };
            let (wells, factor) = (self.draw.px.opts.paint_wells, self.draw.px.opts.view_factor);
            self.draw.px.opts = crate::app::draw::pixel::settings::PixelOpts { paint_wells: wells, view_factor: factor, tile_mode: self.canvas.ctl.tile, symmetry: sym, ..st.pixel.clone() };
            if self.draw.dab.demo.is_none() {
                self.draw.dab.brush = fl_dab::spec::DabBrush::clean(&st.brush);
            }
            self.pen.settings = st.pen.clone();
        }
    }

    /// Tells the drawing tools what the frame's pen events came to, and the canvas what is being drawn.
    fn draw_frame(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        {
            // What View > Snapping and the grid and guides say, for the tools to read this frame.
            let o = self.overlays.opts.get();
            let sn = &mut self.draw.snap;
            sn.perspective = o.perspective;
            sn.snap = o.snap;
            sn.snap_draw = o.snap_draw;
            sn.snap_all_layers = o.snap_all_layers;
            sn.snap_distance = o.snap_distance;
            sn.snap_draw_distance = o.snap_draw_distance;
            sn.picks = o.snap_picks;
            sn.guides = o.guides;
            sn.grid = if o.grid == crate::app::canvas::overlays::Grid::Square { crate::app::snap::Grid::Square } else { crate::app::snap::Grid::Off };
            sn.grid_size = o.grid_size;
        }
        let zoom = self.canvas.zoom();
        let mut store = self.store.borrow_mut();
        {
            let mut outs = self.pen.frame().outs.clone();
            // Pressing on another artboard opens it, so any of them can be drawn on.
            self.boards.open_board_under_press(&mut store, &mut outs);
            // A vanishing point's handle takes the pen before the tool under it does.
            self.overlays.grab_perspective(&mut outs, &mut store, zoom);
            // What a quest's "Show me how" asked the real tools to do.
            outs.extend(std::mem::take(&mut self.scripted));
            // Shapes dragged with Select onto another drawing's tab: copied there, and here the move is called off.
            if self.draw.moving_selection() {
                let p = ctx.input(|i| i.pointer.hover_pos());
                if let Some(tab) = crate::app::files::ctl::send_impl::over_tab(ctx, p) {
                    for o in outs.iter_mut() {
                        if let fl_pen::stream::Out::Up { tool, restore, .. } = o {
                            *o = fl_pen::stream::Out::Cancel { tool: tool.clone(), restore: restore.clone() };
                            crate::app::files::ctl::send_impl::drop_on_tab(ctx, tab, crate::app::files::ctl::send_impl::Pick::Shapes);
                        }
                    }
                }
            }
            if let Some(mut demo) = self.draw.dab.demo.take() {
                // The scripted pen stands in for the real one.
                let drawn = self.canvas.stats.drawn > 0;
                if drawn {
                    if let Some(z) = demo.zoom() {
                        self.canvas.zoom_to_at_open(&mut store, z);
                    }
                }
                outs = demo.step(ctx, &mut store, &mut self.draw, drawn, frame.info().cpu_usage.map(|c| c as f64 * 1000.0));
                demo.live_ms.push(self.canvas.dab_overlay.sync_ms);
                demo.note_scene(self.canvas.stats.scene_ms);
                self.draw.dab.demo = Some(demo);
            }
            let camera = crate::app::canvas::compose::through_camera(&self.canvas.settings, store.ui().playing);
            let mut cx = crate::app::draw::Cx { store: &mut store, choices: &self.shell.prefs_win.choices, pen: &self.pen.settings, zoom, camera };
            if outs.iter().any(|o| matches!(o, fl_pen::stream::Out::Down { .. })) {
                self.canvas.live_latency = None;
                self.pen.meter.restart_frames();
            }
            let t0 = std::time::Instant::now();
            let _p = crate::app::prof::span("draw.apply");
            self.draw.apply(&outs, &mut cx);
            // The typing of a frame, while text is being typed into (the Text tool reads the keys, as the pen's samples are read above).
            // Not while a font list is open: its search box has the keyboard, and what is typed there is not for the page.
            if self.draw.text.active() && !crate::app::controls::font_picker::is_open(ctx) {
                let events = crate::app::draw::text::keys_for_the_page(ctx, ctx.input(|i| i.events.clone()));
                self.draw.text_events(&events, ctx, &mut cx);
            }
            // What came since the last frame: the answers to a question, and the commands the shell queued.
            self.draw.frame(&mut cx);
            // Where the Notes tool was clicked: the note is started there, asking once whether it belongs to the frame or the page.
            for (x, y) in std::mem::take(&mut self.draw.note_clicks) {
                let matters = fl_doc::jv::f(cx.store.doc(), "length") > 1.0 || fl_doc::jv::list(cx.store.doc(), "layers").len() > 1;
                let (q, ns) = (self.note_pins.clone(), self.more.notes.clone());
                let discard: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(move || {
                    if let Ok(mut n) = ns.try_borrow_mut() {
                        n.open_id = None;
                        n.draft = None;
                    }
                });
                let opts = fl_doc::choices::AskOpts { matters: Some(matters), gently: Some(fl_doc::choices::Gently::Undo(Some(discard))) };
                let _ = self.shell.prefs_win.choices.with_choice("notes.pin", move |pin| q.borrow_mut().push((x, y, pin.to_string())), &opts);
            }
            for (x, y, pin) in std::mem::take(&mut *self.note_pins.borrow_mut()) {
                if let Ok(mut n) = self.more.notes.try_borrow_mut() {
                    crate::app::notes::start_note(cx.store, &mut n, x, y, &pin);
                }
                self.dock.model.borrow_mut().show_panel("notes");
            }
            // Marks the pen finished: asked once where marks belong (the stroke shows while the question is open), then kept.
            for m in std::mem::take(&mut self.draw.marks_done) {
                let matters = fl_doc::jv::f(cx.store.doc(), "length") > 1.0 || fl_doc::jv::list(cx.store.doc(), "layers").len() > 1;
                self.draw.marks.borrow_mut().pending.push(m.clone());
                let (q, store_rc, id, kept) = (self.mark_pins.clone(), self.store.clone(), fl_doc::jv::s_or_empty(&m, "id").to_string(), m.clone());
                let undo: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(move || {
                    if let Ok(mut s) = store_rc.try_borrow_mut() {
                        fl_doc::tl::ops::Ops::new(&mut s, fl_doc::tl::ops::Behave::default()).remove_mark(&id);
                    }
                });
                let opts = fl_doc::choices::AskOpts { matters: Some(matters), gently: Some(fl_doc::choices::Gently::Undo(Some(undo))) };
                let _ = self.shell.prefs_win.choices.with_choice(crate::app::marks::PIN_CHOICE, move |pin| q.borrow_mut().push((kept.clone(), pin.to_string())), &opts);
            }
            for (m, pin) in std::mem::take(&mut *self.mark_pins.borrow_mut()) {
                self.hub.run(cx.store, |ops| ops.keep_mark(&m, &pin));
                let id = fl_doc::jv::s_or_empty(&m, "id").to_string();
                self.draw.marks.borrow_mut().pending.retain(|p| fl_doc::jv::s_or_empty(p, "id") != id);
            }
            // A path drawn for the in-betweens to follow: made the way the command makes it, and the tool is put down when it worked.
            for pts in std::mem::take(&mut self.draw.paths_drawn) {
                let (kinds, morph) = (crate::app::draw::kinds::kinds(), self.shell.prefs_win.choices.current_choice("tween.plainDrawing").as_deref() == Some("morph"));
                match self.hub.run(cx.store, |ops| ops.set_motion_path(&kinds, morph, pts)) {
                    Ok(()) => cx.store.set_ui(fl_doc::store::UiPatch { tool: Some("select".into()), ..Default::default() }),
                    Err(why) => {
                        self.canvas.hint(why.clone());
                        self.hub.warn(&why);
                    }
                }
            }
            // What the Zoom tool asked of the page.
            for act in std::mem::take(&mut self.draw.view_acts) {
                use crate::app::draw::gestures::zoom::ViewAct;
                self.canvas.dare_view(cx.store, |ctl, _| {
                    match act {
                        ViewAct::Step { dir, x, y } => ctl.zoom_at_doc(crate::app::canvas::view::next_zoom_step(ctl.view.zoom, dir), x, y),
                        ViewAct::Box { x, y, w, h } => ctl.zoom_to_doc_rect(&crate::app::canvas::view::Rect { x, y, w, h }),
                    };
                });
            }
            // The bone tools take what the pen did as well; the words they have for the canvas show near the cursor.
            let kinds = &self.rig_acts.kinds;
            for hint in self.rig.apply(&outs, cx.store, kinds, cx.choices, zoom) {
                self.canvas.hint(hint);
            }
            // A held airbrush builds up on a clock of its own.
            if self.draw.media.holding() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
            if let Some(d) = self.draw.dab.demo.as_mut() {
                d.apply_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            if outs.iter().any(|o| matches!(o, fl_pen::stream::Out::Up { .. })) {
                self.settle_ms = t0.elapsed().as_secs_f64() * 1000.0;
                // The colour a line was drawn in counts as used.
                if crate::app::draw::Tool::of(&store.ui().tool).is_some_and(|t| !matches!(t, crate::app::draw::Tool::Eraser | crate::app::draw::Tool::Eyedropper) && !matches!(t, crate::app::draw::Tool::Gesture(k) if k != crate::app::draw::gestures::Kind::Pen)) {
                    self.recent.borrow_mut().note(&store.ui().color);
                }
                // The colour the eyedropper ended on counts as used too.
                if let Some(c) = self.draw.picked.take() {
                    self.recent.borrow_mut().note(&c);
                }
            }
            if outs.iter().any(|o| matches!(o, fl_pen::stream::Out::Up { .. })) {
                self.summary_in = 3;
            }
            // What was copied goes to the computer's clipboard as a picture, for other apps.
            if let Some(img) = self.draw.copied.take() {
                self.shell.copied_picture = Some(img.size);
                ctx.copy_image(img);
            }
            for h in self.draw.hints.drain(..) {
                self.canvas.hint(h);
            }
            let mut offers = std::mem::take(&mut self.draw.offers).into_iter();
            for m in self.draw.says.drain(..) {
                // A message can come with a button that runs a command (the Edit points tool offers to turn a brush line into one it can bend).
                let action = offers.next().map(|(label, id)| {
                    let q = self.draw.asked_for.clone();
                    crate::app::ask::Action::new(&label, move || q.borrow_mut().push(id.clone()))
                });
                self.shell.asks.toast(&m, crate::app::ask::ToastOpts { action, ..Default::default() });
            }
            for id in self.draw.asked_for.borrow_mut().drain(..) {
                self.shell.request(&id);
            }
            // A line tidied into a shape says so, with a button that takes it back (Undo does the same).
            for m in self.draw.tidied.drain(..) {
                let (st, after) = (self.store.clone(), store.history_ids().0);
                let keep = crate::app::ask::Action::new("Keep my line", move || {
                    if let Ok(mut s) = st.try_borrow_mut() {
                        // Only if the tidy is still the last thing done.
                        if s.history_ids().0 == after {
                            s.undo();
                        }
                    }
                });
                self.shell.asks.toast(&m, crate::app::ask::ToastOpts { action: Some(keep), duration_ms: Some(6000), ..Default::default() });
            }
            // The pen is holding still on a line: look again when the wait is over.
            if let Some(wait) = self.draw.hold_wait() {
                ctx.request_repaint_after(wait);
            }
            if let Some((stamp, size)) = self.draw.brush_made.take() {
                let mut b = crate::app::draw::dab::starters::all().default_dab.clone();
                b["tip"] = "picture".into();
                b["picture"] = stamp;
                b["size"] = size.into();
                b["spacing"] = 1.into();
                self.tool_state.borrow_mut().set_brush(b);
            }
            for id in self.draw.requests.drain(..) {
                self.dock.model.borrow_mut().show_panel(&id);
            }
        }
        if !self.shell.env.pointer_over_canvas {
            self.draw.hover_gone();
            self.rig.leave();
        }
        // The layers a drawing was just started on over the last one keep the ghost showing under them.
        let frame = store.ui().frame;
        self.canvas.traced = self.draw.tracing_at(frame);
        // The picture of what is being drawn is only made again when it changed.
        if std::mem::take(&mut self.draw.live_changed) {
            self.live_ver += 1;
            let arrived = self.pen.frame().raw.last().map(|s| s.arrived);
            let _p = crate::app::prof::span("live.make+set");
            let canvas = &self.canvas;
            let t_make = std::time::Instant::now();
            let live = self.draw.live_with(&store, &|b| canvas.can_slide(&store, b));
            let make_ms = t_make.elapsed().as_secs_f64() * 1000.0;
            self.canvas.set_extra_live(self.draw.across_live());
            self.canvas.set_live(live, self.live_ver, &store, arrived);
            self.canvas.stats.live_make_ms = make_ms;
        }
    }

    fn pen_overlay(&mut self, ctx: &egui::Context) {
        self.sync_lens();
        {
            // Quiet-frame work ahead of a move: the page without the picked shapes, drawn now so the first frame of a drag has nothing to make.
            let store = self.store.borrow();
            // (After the tools have got their own things ready, one thing to a frame.)
            if self.draw.prep_wanted {
                ctx.request_repaint();
            } else {
                let ahead = self.draw.move_ahead(&store);
                if self.canvas.page_ahead(&store, ahead) {
                    ctx.request_repaint();
                }
            }
        }
        self.pen.end_frame();
        let print_now = self.summary_in == 1 && self.canvas.stats_visible;
        if self.summary_in > 0 {
            self.summary_in -= 1;
            if self.canvas.stats_visible {
                ctx.request_repaint();
            }
        }
        if print_now {
            let (m, st) = (&self.pen.meter, self.canvas.stats);
            let l = self.canvas.live_latency.unwrap_or_default();
            eprintln!(
                "draw: a stroke done; pen to card {:.1} ms on average, {:.1} worst, over {} live pictures; a live picture takes {:.2} ms to build and {:.2} to draw; {} of {} frames over 20 ms, median {:.1} ms, 95th percentile {:.1} ms, the longest {:.1} ms (the one that settled the stroke into the picture included: {:.1} ms to put it in the document, {:.1}+{:.1} ms to draw the page again; the panels and canvas took {:.1} ms)",
                l.total_ms / (l.frames.max(1) as f64), l.worst_ms, l.frames, st.live_scene_ms, st.live_draw_ms, m.slow_frames, m.frames, m.frame_spread_ms().median, m.frame_spread_ms().p95, m.worst_frame * 1000.0, self.settle_ms, st.scene_ms, st.draw_ms, self.dock_ms
            );
            // Every frame's work since the press, for pooling several drags into one median and 95th percentile (`move-measure.sh`).
            let list: Vec<String> = m.frame_times.iter().map(|t| format!("{:.1}", t * 1000.0)).collect();
            eprintln!("frames: {}", list.join(" "));
            let gaps: Vec<String> = m.gaps.iter().map(|t| format!("{:.1}", t * 1000.0)).collect();
            eprintln!("gaps: {}", gaps.join(" "));
            eprintln!("prof: {}", crate::app::prof::take_line());
        }
        let Some(rect) = self.dock.st.canvas else { return };
        // For a picture of the pointer's marks: `FRAMELING_SHOT_HOVER=x,y` holds the pointer at that spot on the page (document pixels).
        if let Some(at) = std::env::var("FRAMELING_SHOT_HOVER").ok().and_then(|v| v.split_once(',').and_then(|(x, y)| Some((x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?)))) {
            self.draw.hover = Some(at);
        }
        {
            // What the tools draw over the page: the selection's box and handles, the ring, the snap lines.
            let p = self.shell.palette();
            let inks = crate::app::draw::marks::Inks { ink: p.grape, snap: p.rose };
            let canvas = &self.canvas;
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::unique("tools overlay"))).with_clip_rect(rect);
            let store = self.store.borrow();
            let tool = store.ui().tool.clone();
            let _p = crate::app::prof::span("overlay");
            self.draw.dab.clone.restart = !crate::app::draw::dab::retouch::aligned(&self.shell.prefs_win.choices);
            crate::app::draw::marks::paint(&painter, rect, &|d| canvas.art_to_window(d, rect), canvas.zoom(), inks, &mut self.draw, &store, &tool);
            crate::app::draw::text::focus_and_ime(ctx, rect, &|d| canvas.art_to_window(d, rect), &self.draw, &store);
            self.repeat_tool.paint(&painter, &|d| canvas.art_to_window(d, rect), canvas.zoom(), self.shell.palette(), &store, &crate::app::draw::kinds::kinds());
            if self.shell.registry.get_command("font.new").is_some() {
                crate::app::font::guides::paint(&self.font, &painter, &|d| canvas.art_to_window(d, rect), self.shell.palette(), self.shell.look(), &store);
            }
            crate::app::boards::overlay::paint(&self.boards, &painter, &|d| canvas.art_to_window(d, rect), canvas.zoom(), self.shell.palette(), self.shell.look(), &store);
            self.rig.paint(&painter, &|d| canvas.art_to_window(d, rect), canvas.zoom(), self.shell.palette(), &store, &self.shell.prefs_win.choices);
            if let Ok(ns) = self.more.notes.try_borrow() {
                crate::app::notes::paint_pins(&painter, &|d| canvas.art_to_window((d[0], d[1]), rect), self.shell.palette(), &store, &ns);
            }
            {
                // Marks over the picture: none while it plays or while you look through the camera, where an export would be.
                let through = crate::app::canvas::compose::through_camera(&self.canvas.settings, store.ui().playing);
                let quiet = crate::app::marks::quiet(store.ui().playing, through);
                let to = |d: [f64; 2]| canvas.art_to_window((d[0], d[1]), rect);
                if let Ok(pen) = self.draw.marks.try_borrow() {
                    let sh = crate::app::marks::shown(&store, &pen, quiet);
                    crate::app::marks::paint::all(&painter, &sh.kept, &to, canvas.zoom(), false);
                    crate::app::marks::paint::all(&painter, &sh.extra, &to, canvas.zoom(), true);
                }
                if !quiet {
                    match crate::app::marks::typing_box(ctx, &to, canvas.zoom(), &self.draw.marks, self.shell.palette().focus) {
                        Some(crate::app::marks::Typed::Keep) => self.draw.marks_finish_text(),
                        Some(crate::app::marks::Typed::Drop) => self.draw.marks.borrow_mut().cancel_text(),
                        None => {}
                    }
                }
            }
            // The bar after a recorded move: Detail, Keep, Play and Record again.
            if let Some(take) = self.draw.record_take(&store).cloned() {
                let (detail, path) = {
                    let st = self.tool_state.borrow();
                    (st.settings.record_detail, st.settings.record_keep == "path")
                };
                let out = crate::app::draw::gestures::record_tool::bar(ctx, rect, self.shell.palette(), &take, fl_doc::jv::f(store.doc(), "fps"), detail, path);
                if let Some(a) = out.act {
                    self.draw.cmds.borrow_mut().push(crate::app::draw::clip::ToolCmd::Record(a));
                }
                if let Some(d) = out.detail {
                    self.tool_state.borrow_mut().set_settings(|t| t.record_detail = d);
                }
                if let Some(p) = out.path {
                    self.tool_state.borrow_mut().set_settings(|t| t.record_keep = if p { "path".into() } else { "keys".into() });
                }
            }
            if self.draw.gest.record.going() {
                ctx.request_repaint();
            }
            {
                let (tool_id, label) = (store.ui().tool.clone(), self.shell.registry.get_tool(&store.ui().tool).map(|t| t.label.clone()).unwrap_or_else(|| "brush".into()));
                self.more.nudge.paint(&painter, &|d| canvas.art_to_window((d[0], d[1]), rect), canvas.zoom(), &store, self.shell.prefs.show_quill, &self.shell.prefs_win.choices, &label, &tool_id, self.draw.busy());
            }
            let mid = canvas.window_to_art(rect.center(), rect);
            self.more.centre.set(mid);
            if self.shell.env.pointer_over_canvas && crate::app::rig::Rig::cursor(&tool).is_some() {
                ctx.set_cursor_icon(crate::app::rig::Rig::cursor(&tool).unwrap());
            } else if self.shell.env.pointer_over_canvas && tool == "artboard" {
                ctx.set_cursor_icon(self.boards.tool.borrow().cursor());
            } else if self.shell.env.pointer_over_canvas && self.draw.hide_pointer {
                ctx.set_cursor_icon(egui::CursorIcon::None);
            } else if self.shell.env.pointer_over_canvas {
                ctx.set_cursor_icon(match self.draw.cursor {
                    crate::app::draw::select::Cursor::Crosshair => egui::CursorIcon::Crosshair,
                    crate::app::draw::select::Cursor::Move => egui::CursorIcon::Move,
                    crate::app::draw::select::Cursor::ResizeNwse => egui::CursorIcon::ResizeNwSe,
                    crate::app::draw::select::Cursor::ResizeNesw => egui::CursorIcon::ResizeNeSw,
                    crate::app::draw::select::Cursor::ResizeEw => egui::CursorIcon::ResizeHorizontal,
                    crate::app::draw::select::Cursor::ResizeNs => egui::CursorIcon::ResizeVertical,
                    crate::app::draw::select::Cursor::Grab => egui::CursorIcon::Grab,
                    crate::app::draw::select::Cursor::Default => egui::CursorIcon::Default,
                });
            }
        }
        {
            // Each note's marker and the card of the open one, over the picture: any tool can open a note.
            let canvas = &self.canvas;
            let (centre_cell, pal) = (self.more.centre.clone(), self.shell.palette().clone());
            self.note_card.show(ctx, rect, &|d| canvas.art_to_window((d[0], d[1]), rect), &|p| { let a = canvas.window_to_art(p, rect); [a.0, a.1] }, &self.store, &self.hub, &self.more.notes, &move || centre_cell.get(), &pal);
        }
        {
            // Move, size and turn the reference picture: its handles and its bar.
            let canvas = &self.canvas;
            self.pass6.overlays(ctx, &self.shell, rect, &|d| canvas.doc_to_window(d, rect), &|p| canvas.window_to_doc(p, rect), canvas.zoom());
        }
        if !self.pen.debug_on() {
            return;
        }
        let canvas = &self.canvas;
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("pen debug"))).with_clip_rect(rect);
        self.pen.paint_debug(&painter, rect, &|d| canvas.art_to_window((d[0], d[1]), rect));
    }
}

/// Gives the shell the canvas's commands: the palette, the menus and the keys then run them through the shell's one table, and
/// the canvas's own key reading only sees what the shell left. On, ticked and greyed are asked of the shared store.
fn hand_over(reg: &Registry, shell: &mut Shell, store: &Rc<RefCell<Store>>) {
    for (act, id, ..) in crate::app::canvas::commands::TABLE {
        // Opening is the files part's (it reads the Recent list and the open dialog); the canvas only reads the key.
        if *id == "file.open" {
            continue;
        }
        let Some(c) = reg.get_command(id) else { continue };
        let run = c.clone();
        let mut h = Handler::new(move || (run.run)());
        if c.enabled.is_some() {
            let (c, st) = (c.clone(), store.clone());
            h = h.enabled(move || st.try_borrow().map(|s| (c.enabled.as_ref().unwrap())(&s)).unwrap_or(true));
        }
        if c.checked.is_some() {
            let (c, st) = (c.clone(), store.clone());
            h = h.checked(move || st.try_borrow().map(|s| (c.checked.as_ref().unwrap())(&s)).unwrap_or(false));
        }
        if crate::app::canvas::commands::repeats(*act) {
            h = h.repeats();
        }
        shell.commands.register(id, h);
    }
    // Keys 1 to 6 on a pixel layer zoom to a pixel size: the same hand-over.
    for n in 1..=fl_pixel::px::ART_ZOOM_PRESETS.len() {
        let id = format!("pixel.zoom{n}");
        let Some(c) = reg.get_command(&id) else { continue };
        let (run, c2, st) = (c.clone(), c.clone(), store.clone());
        let h = Handler::new(move || (run.run)()).enabled(move || st.try_borrow().map(|s| c2.enabled.as_ref().is_none_or(|f| f(&s))).unwrap_or(true));
        shell.commands.register(&id, h);
    }
}

/// What the greyed rows' sentences look at, read off the drawing as it is now.
fn reason_cx(store: &fl_doc::store::Store) -> crate::app::shell::reasons::ReasonCx {
    use crate::app::shell::reasons::{LayerFacts, ReasonCx};
    let doc = store.doc();
    let active = store.ui().active_layer_id.as_deref();
    let layer = active.and_then(|id| doc.get("layers")?.as_array()?.iter().find(|l| l.get("id").and_then(serde_json::Value::as_str) == Some(id))).map(|l| LayerFacts { kind: l.get("kind").and_then(serde_json::Value::as_str).unwrap_or("vector").to_string(), is_mask: l.get("mask").is_some_and(|m| !m.is_null()) });
    ReasonCx { in_symbol: doc.get("editing").and_then(serde_json::Value::as_array).is_some_and(|a| !a.is_empty()), shared_layers: doc.get("sharedLayers").is_some_and(|v| v.as_bool().unwrap_or(!v.is_null())), selection: store.ui().selection.len(), layer, points_in_progress: false }
}

/// The dropped files that open as drawings (not sounds, brushes or pictures to bring in), in the order they came.
fn drawings_among(dropped: &[PathBuf]) -> Vec<String> {
    dropped
        .iter()
        .filter(|p| !crate::app::sound::Sound::is_sound_file(p) && !crate::app::imports::Imports::handles(p) && !crate::app::brush_import::handles(p))
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

fn structure_key() -> egui::Id {
    egui::Id::NULL.with("frameling structure panels")
}

/// Says that this panel changes layers, frames or artboards straight from a press (`pressed_on_structure`).
pub fn structure_panel(ui: &egui::Ui) {
    let (rect, pass) = (ui.max_rect().intersect(ui.clip_rect()), ui.ctx().cumulative_pass_nr());
    ui.ctx().data_mut(|d| {
        let all = d.get_temp_mut_or_default::<Vec<(egui::Rect, u64)>>(structure_key());
        all.retain(|(_, p)| *p + 1 >= pass);
        all.push((rect, pass));
    });
}

/// Was the mouse pressed this frame on one of those panels, as they stood last frame?
fn pressed_on_structure(ctx: &egui::Context) -> bool {
    let Some(at) = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten()) else { return false };
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Vec<(egui::Rect, u64)>>(structure_key())).is_some_and(|all| all.iter().any(|(r, p)| *p + 1 >= pass && r.contains(at)))
}
