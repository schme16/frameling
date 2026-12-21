//! The document itself, artboards and variations (`Doc`, `Artboard`, `VariationOverrides` and what they hold).

use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// `manifest.json`: what the zip says about itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// Always `frameling`.
    pub format: String,
    /// The format version the file was saved as.
    pub version: f64,
    /// The app version that saved it.
    pub app: String,
    /// When, as an ISO date.
    pub created: String,
    /// The drawing's name.
    pub name: String,
    #[serde(flatten)]
    pub rest: Rest,
}

/// The Frameling document, as `doc.json` holds it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Doc {
    /// Always `frameling`.
    pub format: String,
    /// The format version.
    pub version: f64,
    /// Stable across saves.
    pub id: Id,
    /// The drawing's name.
    pub name: String,
    /// True when every shape carries lineage (`origin`) from the start (`lineage?: true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage: Option<bool>,
    /// Stage width in document pixels.
    pub width: f64,
    /// Stage height in document pixels.
    pub height: f64,
    /// Frames per second.
    pub fps: f64,
    /// Dots per inch (missing = 96).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi: Option<f64>,
    /// Total length in frames.
    pub length: f64,
    /// Whether this drawing is an animation (missing = animated when `length` is above 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animated: Option<bool>,
    /// Stage colour, or null for transparent.
    pub background: Option<Color>,
    /// Layers, bottom first.
    pub layers: Vec<Layer>,
    /// Every drawing, by id.
    pub drawings: Record<Drawing>,
    /// Named frame ranges.
    pub clips: Vec<Clip>,
    /// Named moments.
    pub markers: Vec<Marker>,
    /// The document's colour swatches.
    pub swatches: Vec<Swatch>,
    /// The tiles that tilemap layers are painted with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tileset: Option<Tileset>,
    /// The pixel art palette.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<DocPalette>,
    /// Layer folders, by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folders: Option<Record<LayerFolder>>,
    /// Reusable drawings with their own timelines, by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbols: Option<Record<SymbolDef>>,
    /// The stack of symbols open for editing (in memory only, never in a file).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editing: Option<Vec<EditFrame>>,
    /// How clips lead to each other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<ClipFlow>,
    /// Sound clips on the audio track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<Vec<AudioClip>>,
    /// The pictures that reference layers show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pictures: Option<Vec<ReferencePicture>>,
    /// Guide lines dragged out of the rulers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guides: Option<Vec<Guide>>,
    /// Selections saved under a name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selections: Option<Vec<SavedSelection>>,
    /// Notes left on the canvas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<Vec<CanvasNote>>,
    /// Marks drawn over the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marks: Option<Vec<CanvasMark>>,
    /// The play range set on the timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_out: Option<InOut>,
    /// Perspective guides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perspective: Option<Perspective>,
    /// Several named canvases in one document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artboards: Option<Vec<Artboard>>,
    /// The id of the open artboard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_artboard: Option<Id>,
    /// The folders artboards are in, by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board_folders: Option<Record<BoardFolder>>,
    /// One layer stack for every artboard (`sharedLayers?: true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_layers: Option<bool>,
    /// How a pixel sprite is built.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite: Option<SpriteInfo>,
    /// What this drawing does when moved, pasted or sent tiles would land on other tiles. Missing = use the person's preference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile_overwrite: Option<TileOverwrite>,
    /// Tile mode: which tile shows in each of the eight places round the open artboard, by artboard id and then slot number ("1" to "9", 5
    /// is the board itself and never appears). Missing = the board repeated in every slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile_slots: Option<Record<Record<TileSlot>>>,
    /// Data kept for features and plugins, by feature id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<Ext>,
    /// How this drawing was last exported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exports: Option<DocExports>,
    /// The note about the undo and redo steps saved with the drawing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<DocHistory>,
    /// File only: the variation (an artboard id) that was open when the file was saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variation_open: Option<Id>,
    /// Keys from a newer Frameling, kept as read.
    #[serde(flatten)]
    pub rest: Rest,
}

/// What `doc.json` says about the history in the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocHistory {
    /// How the entries are laid out (always 1).
    pub v: f64,
    /// Steps that Undo goes back through.
    pub undo: f64,
    /// Steps that Redo goes forward through.
    pub redo: f64,
    /// Older steps left out to keep the file small.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dropped: Option<f64>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// Export choices as plain data (strings, numbers, yes/no and nested choices).
pub type SavedSettings = Map<String, Value>;

/// One named way out ("the sprite sheet"): a set of export choices kept with the drawing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedExport {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// The export choices.
    pub settings: SavedSettings,
    #[serde(flatten)]
    pub rest: Rest,
}

/// What Export again repeats.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastExport {
    /// The export choices.
    pub settings: SavedSettings,
    /// The saved way it was, if it was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub way: Option<Id>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// What a drawing remembers about exporting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocExports {
    /// The last export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<LastExport>,
    /// The named ways it can leave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ways: Option<Vec<SavedExport>>,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// The four ways to build a sprite.
    pub enum SpriteWay { Picture = "picture", Animation = "animation", Boards = "boards", Sheet = "sheet" }
}

crate::str_enum! {
    /// What a drawing does about tiles in the way.
    pub enum TileOverwrite { Replace = "replace", Keep = "keep", Ask = "ask" }
}

/// What one neighbour slot of tile mode shows: another artboard (by id), turned or not. A slot that says nothing is not written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TileSlot {
    /// The artboard shown here, when it is not the open one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<Id>,
    /// Shown mirrored left to right.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip_x: Option<bool>,
    /// Shown mirrored top to bottom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip_y: Option<bool>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// What a document says about the sprite in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpriteInfo {
    /// How the sprite is built.
    pub way: SpriteWay,
    #[serde(flatten)]
    pub rest: Rest,
}

/// The play range on the timeline, inclusive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InOut {
    /// First frame.
    pub start: f64,
    /// Last frame.
    pub end: f64,
    #[serde(flatten)]
    pub rest: Rest,
}

/// Perspective guides: one or two vanishing points in stage pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Perspective {
    /// The vanishing points.
    pub points: Vec<Vec2>,
    #[serde(flatten)]
    pub rest: Rest,
}

crate::str_enum! {
    /// How a variation's own size was framed.
    pub enum FramingMode { Bars = "bars", Fill = "fill" }
}

/// How Frameling framed the original in a variation with a size of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Framing {
    /// Bars or fill.
    pub mode: FramingMode,
    /// What the framing camera looked like when it did.
    pub sig: String,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One artboard: a named canvas in the document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artboard {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// Left edge on the pasteboard.
    pub x: f64,
    /// Top edge on the pasteboard.
    pub y: f64,
    /// The file name exports use (missing = the name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_name: Option<String>,
    /// The artboard folder it sits directly in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<Id>,
    /// What it holds while another artboard is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<ArtboardContent>,
    /// A variation: the id of the artboard it follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variation_of: Option<Id>,
    /// What a variation changes from its original.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<VariationOverrides>,
    /// How a variation with a size of its own was framed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing: Option<Framing>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A folder in the list of artboards: a way to keep them tidy, with no look of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardFolder {
    /// Its id.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// The folder this one sits in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<Id>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// Changes to a plain object: `set` gives new values, `del` names properties taken away.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Patch {
    /// New values for properties.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<Map<String, Value>>,
    /// Properties taken away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub del: Option<Vec<String>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// What a variation changes in one item of a list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemOverride<S> {
    /// The item's own properties that changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patch: Option<Patch>,
    /// Anything inside it that changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub: Option<S>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// Changes to a list of things with ids (layers, keys, shapes). Items not named follow the original.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListOverride<T, S = Value> {
    /// Items of the original that changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Record<ItemOverride<S>>>,
    /// Ids of original items this variation leaves out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<Vec<Id>>,
    /// Items made in the variation, in order.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<Vec<T>>,
    /// The whole order, only when it is not "the original's, then the added ones".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<Id>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// What a variation changes in one drawing of its original.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawingOverride {
    /// The variation has its own copy (`replaced?: true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced: Option<bool>,
    /// Changes to the drawing's own properties.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<Patch>,
    /// Changes to its shapes, by shape id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shapes: Option<ListOverride<Shape>>,
    /// Changes to a camera key's view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<Patch>,
    /// What a redrawn drawing changes from the original's (in a file only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<DrawingDiff>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One changed rectangle of a redrawn pixel drawing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffRect {
    /// Left, in art pixels.
    pub x: f64,
    /// Top, in art pixels.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
    /// The PNG entry name of just that rectangle.
    pub pixels: String,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A redrawn pixel or tile drawing as a file stores it: only the part that differs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawingDiff {
    /// Pixels: the changed rectangle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<DiffRect>,
    /// Pixels, when the change is in several places far apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rects: Option<Vec<DiffRect>>,
    /// Tiles: the changed slots as pairs of slot number and new value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cells: Option<Vec<f64>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// Everything a variation changes. Anything not named follows the original.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VariationOverrides {
    /// Size, stage colour, length, clips, markers, flow, guides, in and out points, perspective.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<Patch>,
    /// Layers by id; inside each, its keys by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<ListOverride<Layer, ListOverride<Cel>>>,
    /// Drawings of the original that changed, by the original's drawing id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawings: Option<Record<DrawingOverride>>,
    /// Sound clips by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<ListOverride<AudioClip>>,
    /// The palette colours this variation changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<PaletteOverride>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// One palette colour a variation made its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaletteColourChange {
    /// The colour in the original's palette.
    pub from: Color,
    /// What this variation has instead.
    pub to: Color,
    #[serde(flatten)]
    pub rest: Rest,
}

/// A variation's colourway: only the colours it changed.
///
/// `changes` is optional here because an older file holds a whole palette (`name`, `colors`, ...) in its place: those
/// keys are kept in `rest` for the loader to turn into changes (the TS `legacy`, which is never written).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaletteOverride {
    /// The colours changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<Vec<PaletteColourChange>>,
    #[serde(flatten)]
    pub rest: Rest,
}

/// The part of a document each artboard has its own copy of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtboardContent {
    /// Stage width.
    pub width: f64,
    /// Stage height.
    pub height: f64,
    /// Stage colour, or null.
    pub background: Option<Color>,
    /// Length in frames.
    pub length: f64,
    /// Frames per second, this artboard's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<f64>,
    /// The artboard's own layers (empty with shared layers).
    pub layers: Vec<Layer>,
    /// With shared layers: this artboard's cels on each layer, by layer id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cels: Option<Record<Vec<Cel>>>,
    /// Named frame ranges.
    pub clips: Vec<Clip>,
    /// Named moments.
    pub markers: Vec<Marker>,
    /// How clips lead to each other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<ClipFlow>,
    /// Sound clips.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<Vec<AudioClip>>,
    /// Guide lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guides: Option<Vec<Guide>>,
    /// The play range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_out: Option<InOut>,
    /// Perspective guides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perspective: Option<Perspective>,
    #[serde(flatten)]
    pub rest: Rest,
}
