/**
 * The Frameling document format, version 1.
 *
 * This file is the contract every part of the app builds on (canvas, tools, timeline, export, files), and it will
 * become the shared format package Interactives reads. Keep it free of DOM and Electron imports: plain data only.
 *
 * Units: positions are document pixels (the stage is `width` x `height`, origin top-left). Time is whole frames at
 * `fps`; frame 0 is the first frame.
 */

export const FORMAT_VERSION = 3;
/** What a file that uses a key's `offset` is saved as, so an older Frameling refuses it instead of drawing parts in the wrong place. Files that don't use one stay at `FORMAT_VERSION`. */
export const OFFSET_FORMAT_VERSION = 4;
/**
 * What a file whose points are packed is saved as: a stroke's line and a curve are written as flat lists of numbers
 * rather than a little object each (see src/io/packPoints.ts). The same coordinates exactly, a fifth off the file and
 * half the work of opening it; an older Frameling would read the numbers as points, so it is sent to update instead.
 */
export const PACKED_POINTS_FORMAT_VERSION = 5;
/** The newest version this build can open. */
export const NEWEST_FORMAT_VERSION = PACKED_POINTS_FORMAT_VERSION;
export type Id = string;

/** A colour as CSS hex (`#rrggbb` or `#rrggbbaa`). */
export type Color = string;

/**
 * Room for data that belongs to a feature or plugin Frameling does not know about (or has turned off): `ext[featureId]`
 * holds that feature's own plain JSON. The file reader keeps it exactly as written and the writer puts it back, so
 * nothing is lost when the owner is missing. Plain data only (no functions, no class instances); capped in size and depth on load.
 */
export type Ext = Record<string, unknown>;

export interface Doc {
  format: 'frameling';
  version: number;
  id: Id;
  name: string;
  /**
   * True when every shape in this document carries lineage (`origin`) from the start, so keys that look alike but have
   * no shared lineage are unrelated. Set on documents made by this version; missing in older files, where the selection
   * still follows by position (see src/core/followSelection.ts). Kept on saving, never added to an old document.
   */
  lineage?: true;
  /** Stage size in document pixels. */
  width: number;
  height: number;
  /** Frames per second. */
  fps: number;
  /** Dots per inch, for showing sizes in mm, cm, in or pt (missing = 96, one document pixel per CSS pixel). */
  dpi?: number;
  /** Total length in frames (at least 1). Playback and export run from 0 to length - 1 unless a clip says otherwise. */
  length: number;
  /**
   * Whether this drawing is an animation. True shows the timeline, frame rate and the animation tools; false is a still
   * picture, with them tucked away (nothing is deleted: the frames, if there are any, stay in the file and come back
   * with Add animation). Missing = what every file before this field meant: an animation when `length` is above 1. See
   * src/core/animation.ts.
   */
  animated?: boolean;
  /** Stage colour, or null for transparent. */
  background: Color | null;
  /** Layers, bottom first: index 0 is drawn first (furthest back). */
  layers: Layer[];
  /** Every drawing, by id. Cels point at them, and several cels can share one drawing. */
  drawings: Record<Id, Drawing>;
  /** Named frame ranges (idle, run, jump). Sprite sheets, Godot and Interactives use these as animations. */
  clips: Clip[];
  /** Named moments (footstep, hit). Become events in game engines and Interactives. */
  markers: Marker[];
  /** The document's colour swatches. */
  swatches: Swatch[];
  /** Pixel tiles that tilemap layers are painted with. Missing in documents that have never used tiles. */
  tileset?: Tileset;
  /** The pixel art palette: an ordered list of colours in ramps (optional; missing = the starter palette). */
  palette?: DocPalette;
  /** Layer folders, by id (missing = none). Layers name theirs with `folder`. See src/effects. */
  folders?: Record<Id, LayerFolder>;
  /** Reusable drawings with their own timelines, by id (missing = none). See `SymbolDef`. */
  symbols?: Record<Id, SymbolDef>;
  /**
   * Set while a symbol is open for editing in place: the stack of symbols entered, innermost last. While it's set,
   * `layers` and `length` are the open symbol's, and each entry keeps what it replaced. Never saved (see rootDoc).
   */
  editing?: EditFrame[];
  /** How clips lead to each other: which plays first and what follows what (missing = no flow). See `ClipFlow`. */
  flow?: ClipFlow;
  /** Sound clips on the audio track, in the order they were added (missing = none). See `AudioClip`. */
  audio?: AudioClip[];
  /** The pictures that reference layers show behind the drawing, by what they were added as (missing = none). See `ReferencePicture`. */
  pictures?: ReferencePicture[];
  /** Guide lines dragged out of the rulers (missing = none). Never drawn in exports. See `Guide`. */
  guides?: Guide[];
  /** Selections saved under a name, to bring back later (missing = none). Never exported. See `SavedSelection`. */
  selections?: SavedSelection[];
  /** Notes left on the canvas, for you or whoever opens the file next (missing = none). Saved in the file, never exported. See `CanvasNote`. */
  notes?: CanvasNote[];
  /** Marks drawn over the picture (arrows, circles, a scribble, a few words) for you or whoever reviews it (missing = none). Saved in the file, never exported. See `CanvasMark`. */
  marks?: CanvasMark[];
  /** The play range set on the timeline (in and out, inclusive): only these frames play and loop (missing = all). */
  inOut?: { start: number; end: number };
  /** Perspective guides: one or two vanishing points in stage pixels (missing = none). Never drawn in exports. */
  perspective?: { points: { x: number; y: number }[] };
  /**
   * Artboards: several named canvases in one document, each with its own size, background, layers and timeline (a
   * sprite, a shot). The open one's content is the document's own fields (`width` to `perspective`); the others keep theirs
   * in `Artboard.content`. Palette, swatches, symbols and tiles are shared; the frame rate is each artboard's own (`Doc.fps` is the open one's). Missing = the document is one artboard.
   * See src/artboards.
   */
  artboards?: Artboard[];
  /** The id of the open artboard (missing = the first). */
  activeArtboard?: Id;
  /**
   * One layer stack for every artboard (frames on boards): `layers` is that stack, and each artboard keeps only what it
   * has drawn on each layer, in `ArtboardContent.cels`. Missing = every artboard has layers of its own, as in old files.
   * Never on a document with variations. See src/core/sharedLayers.ts.
   */
  sharedLayers?: true;
  /** How a pixel sprite is built (missing = worked out from the document, see src/pixel/way.ts). */
  sprite?: SpriteInfo;
  /** Data kept for features and plugins, by feature id. See `Ext`. */
  ext?: Ext;
  /** How this drawing was last exported, and the named ways it can leave (missing = none yet). See src/export/saved.ts. */
  exports?: DocExports;
  /**
   * The undo and redo steps saved with the drawing, so whoever opens the file can step back through them (missing = none).
   * Only ever in a file: the reader takes the steps out and gives them to the store, so a document in memory never has
   * it and no export writes it. This is just the note in `doc.json`; the steps are in the `history/` entries. See `DocHistory`.
   */
  history?: DocHistory;
}

/**
 * What `doc.json` says about the history in the file. The steps are in `history/steps.json` (the patches, as JSON) and
 * `history/data.bin` (the pixels they hold, as bytes), see src/core/historyFile.ts. A pixel step holds only the
 * rectangle it changed.
 *
 * Unlike `offset`, history does NOT raise the file's version (see `OFFSET_FORMAT_VERSION`). A file is raised so an older
 * build refuses it when reading it wrongly would draw the wrong picture. An older build that skips the history draws the
 * right picture, and a bump would stop it opening every file that has steps, so the file stays at its normal version:
 * an older build opens the drawing and leaves the steps out (and drops them if it saves again).
 */
export interface DocHistory {
  /** How the entries are laid out. A reader that doesn't know the number leaves the history out. */
  v: 1;
  /** Steps that Undo goes back through, oldest first in the file. */
  undo: number;
  /** Steps that Redo goes forward through, the next one first in the file. */
  redo: number;
  /** Older steps that were left out to keep the file small (missing = none). */
  dropped?: number;
}

/** Export choices as plain data (the Export window's settings, with nothing but strings, numbers and yes/no inside). */
export interface SavedSettings {
  [key: string]: string | number | boolean | null | SavedSettings;
}

/** One named way out ("the sprite sheet", "the web video"): a set of export choices kept with the drawing. */
export interface SavedExport {
  id: Id;
  name: string;
  settings: SavedSettings;
}

/** What a drawing remembers about exporting. `last` is what Export again repeats; `way` is the saved way it was, if it was one. */
export interface DocExports {
  last?: { settings: SavedSettings; way?: Id };
  ways?: SavedExport[];
}

/**
 * The four ways to build a sprite: one picture, an animation (frames on the timeline), frames on boards (one artboard per
 * frame) or sprites on a sheet (one artboard per sprite).
 */
export type SpriteWay = 'picture' | 'animation' | 'boards' | 'sheet';

/** What a document says about the sprite in it. */
export interface SpriteInfo {
  way: SpriteWay;
}

/** One artboard (see Doc.artboards). */
export interface Artboard {
  id: Id;
  name: string;
  /** Top-left corner on the pasteboard, in document pixels. Content inside is measured from here. */
  x: number;
  y: number;
  /** The file name exports use (missing = the name). */
  exportName?: string;
  /** What it holds while another artboard is open. Missing on the open one. */
  content?: ArtboardContent;
  /**
   * A variation (a linked copy): the id of the artboard it follows. It stores only `overrides`; everything else comes
   * from that artboard. In memory `content` is its resolved copy while another artboard is open; in a file only the
   * overrides are written. Never a variation itself. See src/artboards/variations.ts.
   */
  variationOf?: Id;
  /** What a variation changes from its original (missing or empty = nothing yet). */
  overrides?: VariationOverrides;
  /**
   * A variation with a size of its own: how Frameling framed the original in it (`mode`) and what the framing camera
   * looked like when it did (`sig`). While the camera still matches, resizing the original frames it again by itself;
   * once the person has moved the camera it no longer matches and the framing is left alone. Missing = never framed.
   */
  framing?: { mode: 'bars' | 'fill'; sig: string };
}

/** Changes to a plain object: `set` gives new values for properties, `del` names properties taken away. */
export interface Patch {
  set?: Record<string, unknown>;
  del?: string[];
}

/** Changes to a list of things with ids (layers, keys, shapes). Items not named follow the original. */
export interface ListOverride<T, S = never> {
  /** Items of the original that changed: their own properties (`patch`) and anything inside them (`sub`). */
  items?: Record<Id, { patch?: Patch; sub?: S }>;
  /** Ids of original items this variation leaves out. */
  removed?: Id[];
  /** Items made in the variation, in order. */
  added?: T[];
  /** The whole order, only when it is not "the original's, then the added ones". */
  order?: Id[];
}

/** What a variation changes in one drawing of its original (keyed by the original's drawing id). */
export interface DrawingOverride {
  /** The variation has its own copy (pixels, tiles): stored in `doc.drawings` as `<id>~<artboard id>`. */
  replaced?: true;
  /** Changes to the drawing's own properties (a bones pose, and so on). */
  patch?: Patch;
  /** Changes to its shapes, by shape id (a recolour is a patch of `fill` on each shape). */
  shapes?: ListOverride<Shape>;
  /** Changes to a camera key's view. */
  view?: Patch;
  /** Only while a file is being read: what a redrawn drawing changes from the original's (see `DrawingDiff`). Applied, then dropped. */
  diff?: DrawingDiff;
}

/**
 * A redrawn pixel or tile drawing as a file stores it: only the part that differs from the original's drawing.
 * In memory the variation has the whole drawing (in `doc.drawings`), so tools work on it unchanged.
 */
export interface DiffRect {
  x: number;
  y: number;
  w: number;
  h: number;
  pixels: string | Uint8ClampedArray;
}

export interface DrawingDiff {
  /** Pixels: the changed rectangle. In a file `pixels` names a PNG entry of just that rectangle; once read it holds its RGBA bytes. */
  rect?: DiffRect;
  /** Pixels, when the change is in several places far apart: one small rectangle each (a file with one change uses `rect`). */
  rects?: DiffRect[];
  /** Tiles: the changed slots as pairs of slot number and new value. */
  cells?: number[];
}

/** Everything a variation changes. Anything not named here follows the original. */
export interface VariationOverrides {
  /** Size, stage colour, length, clips, markers, flow, guides, in and out points, perspective. */
  stage?: Patch;
  /** Layers by id; inside each, its keys by id. */
  layers?: ListOverride<Layer, ListOverride<Cel>>;
  /** Drawings of the original that changed, by the original's drawing id. */
  drawings?: Record<Id, DrawingOverride>;
  /** Sound clips by id: volume, mute, start and name changes, clips left out, clips added. */
  audio?: ListOverride<AudioClip>;
  /** The palette colours this variation changed (a colourway for pixel art). Every other colour follows the original. */
  palette?: PaletteOverride;
}

/** One palette colour a variation made its own: `from` is the colour in the original's palette, `to` what this variation has instead. */
export interface PaletteColourChange {
  from: Color;
  to: Color;
}

/**
 * A variation's colourway: only the colours it changed. Colours the original adds, removes or moves flow through; the
 * pixels of the original that have a changed colour are shown in the new one. `legacy` is an older file's whole palette,
 * turned into changes once the original's palette is known (it is never written).
 */
export interface PaletteOverride {
  changes: PaletteColourChange[];
  legacy?: DocPalette;
}

/** The part of a document each artboard has its own copy of. */
export interface ArtboardContent {
  width: number;
  height: number;
  background: Color | null;
  length: number;
  /** Frames per second, this artboard's own (missing = the rate of the artboard open when it was read: files from before each had its own). Not kept with shared layers, where every artboard plays at `Doc.fps`. */
  fps?: number;
  /** The artboard's own layers. Empty when the document shares one stack (`Doc.sharedLayers`): see `cels`. */
  layers: Layer[];
  /** With shared layers: this artboard's cels on each layer of the document's stack, by layer id (missing = nothing drawn). */
  cels?: Record<Id, Cel[]>;
  clips: Clip[];
  markers: Marker[];
  flow?: ClipFlow;
  audio?: AudioClip[];
  guides?: Guide[];
  inOut?: Doc['inOut'];
  perspective?: Doc['perspective'];
}

/** A note's answer to it. */
export interface NoteReply {
  id: Id;
  text: string;
  /** Who wrote it, when that is known. */
  by?: string;
  /** When, as milliseconds since 1970, when that is known. */
  at?: number;
}

/**
 * A note left on the canvas ("the elbow pops here"). It lives in the file and is never drawn into an export (see
 * src/notes). `pin` says where it belongs: the page (always there), one frame, or one layer (while that layer has a
 * drawing on the frame you are on). Missing `pin` = the page.
 */
export interface CanvasNote {
  id: Id;
  /** Where its marker sits, in stage pixels. */
  x: number;
  y: number;
  text: string;
  pin?: 'page' | 'frame' | 'layer';
  /** The frame a frame note belongs to (0 is the first). */
  frame?: number;
  /** The layer a layer note belongs to. */
  layer?: Id;
  /** The artboard it was left on (missing = shows on every artboard, or the document has none). */
  board?: Id;
  /** Who left it, when that is known. */
  by?: string;
  /** When, as milliseconds since 1970, when that is known. */
  at?: number;
  /** Ticked off as done (missing = still open). */
  done?: true;
  /** Answers, oldest first (missing = none). */
  replies?: NoteReply[];
}

/**
 * A mark drawn over the picture: an arrow, a circle, a scribble or a few words (see src/notes/marks.ts). Like a note it
 * lives in the file and is never drawn into an export. `pin` says where it belongs, the same way a note's does: the
 * page, one frame, or one layer. Missing `pin` = the page.
 *
 * `pts` is a flat list of stage pixels, x then y: an arrow is [tailX, tailY, tipX, tipY]; a circle is two opposite
 * corners of its box [x1, y1, x2, y2]; a scribble is the points of the stroke; a text mark is [x, y], the top left of
 * its first line.
 */
export interface CanvasMark {
  id: Id;
  kind: 'arrow' | 'circle' | 'scribble' | 'text';
  pts: number[];
  /** CSS hex colour (missing = the default red). */
  color?: string;
  /** Line thickness in screen pixels, whatever the zoom (missing = 3). */
  w?: number;
  /** The words of a text mark. */
  text?: string;
  pin?: 'page' | 'frame' | 'layer';
  /** The frame a frame mark belongs to (0 is the first). */
  frame?: number;
  /** The layer a layer mark belongs to. */
  layer?: Id;
  /** The artboard it was drawn on (missing = shows on every artboard, or the document has none). */
  board?: Id;
  /** Who drew it, when that is known (a reviewer in a live review). */
  by?: string;
  /** When, as milliseconds since 1970, when that is known. */
  at?: number;
}

/** A guide line across the stage: `axis` 'x' is an up-and-down line at x = `at`, 'y' a sideways one at y = `at`. */
export interface Guide {
  id: Id;
  axis: 'x' | 'y';
  /** Stage pixels from the left (x) or top (y) edge. */
  at: number;
}

/**
 * A selection saved under a name. Pixels: the mask over a pixel layer's art grid, as runs of cover (`cover`, see
 * src/select/saved.ts), so a feathered edge comes back feathered. Shapes: the ids of the picked shapes on a vector layer.
 */
export type SavedSelection =
  | { id: Id; name: string; kind: 'pixels'; width: number; height: number; cover: string }
  | { id: Id; name: string; kind: 'shapes'; layerId: Id | null; ids: Id[] };

/** Colour labels a layer can wear on the timeline. */
export const LAYER_LABELS = ['red', 'orange', 'yellow', 'green', 'teal', 'blue', 'purple', 'pink'] as const;
export type LayerLabel = (typeof LAYER_LABELS)[number];

export type LayerKind = 'vector' | 'pixel' | 'tilemap' | 'camera';

export interface BaseLayer {
  id: Id;
  name: string;
  visible: boolean;
  locked: boolean;
  /** 0 to 1. */
  opacity: number;
  /** Data kept for features and plugins, by feature id. See `Ext`. */
  ext?: Ext;
  /** Show this layer's frames around the current one in the onion skin (missing = yes). */
  onion?: boolean;
  /** A reference layer: shown while drawing, left out of every export (ground lines, sketches, guides). Missing = no. */
  reference?: boolean;
  /** A picture this reference layer shows, drawn by the canvas only and never exported (missing = none). See `LayerPicture`. */
  picture?: LayerPicture;
  /** Attached to a bone, so it moves with the skeleton (missing = not attached). See `LayerBind`. */
  bind?: LayerBind;
  /** How the layer mixes with what's under it (missing = 'normal'). */
  blend?: BlendMode;
  /** Effects on the layer as a whole, applied first to last (missing = none). */
  effects?: LayerEffect[];
  /** Clip to the layer below: only shows where the layer (or folder) under it has drawing. Missing = no. */
  clipToBelow?: boolean;
  /** A mask layer: never shown itself; its drawing shows ('show') or hides ('hide') the layers under it in its folder. */
  mask?: 'show' | 'hide';
  /** The folder it sits in (a key of `doc.folders`). A folder's layers sit next to each other. Missing = none. */
  folder?: Id;
  /**
   * How far this layer is from the camera, for parallax (missing = 0, on the stage). 1 is twice as far, so it moves
   * half as much when the camera pans; negative values are closer and move more (above -0.9).
   */
  depth?: number;
  /** A colour label for the timeline, to tell layers apart at a glance (missing = the kind's own colour). */
  label?: LayerLabel;
  /**
   * The other half of a pair: the vector layer and the pixel layer that one drawing is made of (missing = not paired).
   * Both name each other. A pair is shown as one row, and its cels keep the same starts and lengths. A link the other
   * layer does not return, or that joins two layers of one kind, counts as no pair at all. See `core/pairs.ts`.
   */
  pair?: Id;
  /**
   * Cels on this layer, sorted by `start`, never overlapping. A frame with no cel covering it is empty.
   */
  cels: Cel[];
}

export interface VectorLayer extends BaseLayer {
  kind: 'vector';
  /**
   * How new shapes meet old ones (missing = 'object'). 'object': each shape stays separate. 'merge': ungrouped shapes
   * cut and join each other, so the layer behaves like one flat painting.
   */
  drawMode?: 'object' | 'merge';
  /**
   * Makes this a bones layer: it holds a skeleton, and each key's drawing holds a pose (`VectorDrawing.pose`) instead
   * of shapes. Missing = an ordinary layer.
   */
  rig?: Rig;
}

export interface PixelLayer extends BaseLayer {
  kind: 'pixel';
  /** Document pixels per art pixel (a whole number, 1 or more). A 256x256 stage with pixelSize 8 is a 32x32 grid. */
  pixelSize: number;
  /** Palette lock: everything painted on this layer snaps to the nearest palette colour (missing = off). */
  paletteLock?: boolean;
  /** Named rectangles cut out of the sprite (a button, a tile, a frame with a pivot). Missing = none. See `Slice`. */
  slices?: Slice[];
}

/**
 * A named rectangle on a pixel layer, in the layer's art pixels (0, 0 is the top left of the layer). Engines get it as
 * a region (Godot AtlasTexture, Unity sprite rect, Phaser and Pixi frames); with a `center` it is a 9-patch (the border
 * is what stays the same size when the picture is stretched); with a `pivot` it is where the sprite turns and sits.
 */
export interface Slice {
  id: Id;
  name: string;
  x: number;
  y: number;
  w: number;
  h: number;
  /** The stretchy middle of a 9-patch, in the same coordinates (inside the slice). Missing = not a 9-patch. */
  center?: { x: number; y: number; w: number; h: number };
  /** The pivot, a point on the pixel grid in the same coordinates (it may sit outside the rectangle; 0, 0 is the layer's top left corner). Missing = the engine's default. */
  pivot?: { x: number; y: number };
  /** The colour it is drawn in on the canvas (missing = a colour picked from its name). */
  color?: Color;
  /**
   * For a slice that moves or changes between frames (Aseprite keys): the rectangle, middle and pivot from each listed
   * frame on, in timeline frames, sorted. The slice's own x, y, w, h, center and pivot always match the first key, so
   * anything that does not know about keys still sees the first position. Missing = the same on every frame.
   */
  keys?: SliceKey[];
}

/** One frame's look of a slice: its rectangle (and 9-patch middle and pivot) from `frame` until the next key. */
export interface SliceKey {
  frame: number;
  x: number;
  y: number;
  w: number;
  h: number;
  center?: { x: number; y: number; w: number; h: number };
  pivot?: { x: number; y: number };
}

/**
 * A grid of tiles from the document's tileset (a level, a floor, a wall). Its drawings are tilemap drawings, so it
 * animates with keys like any other layer.
 */
export interface TilemapLayer extends BaseLayer {
  kind: 'tilemap';
  /** Document pixels per tile pixel, like a pixel layer's pixelSize. A 16 x 16 tile at pixelSize 2 covers 32 x 32. */
  pixelSize: number;
}

/**
 * The camera: its drawings are camera views, keyed and tweened like any layer. The first visible camera layer on the
 * stage frames every export and playback. It draws nothing itself.
 */
export interface CameraLayer extends BaseLayer {
  kind: 'camera';
}

export type Layer = VectorLayer | PixelLayer | TilemapLayer | CameraLayer;

/**
 * One drawing held on a layer for `length` frames (its exposure: 1 = "on ones", 2 = "on twos").
 */
export interface Cel {
  id: Id;
  start: number;
  length: number;
  drawingId: Id;
  /** In-betweens from this key to the next one on the layer, when the next one starts right where this ends. */
  tween?: Tween;
  /**
   * Held automatically (missing = no): the hold reaches the next key or the end, and gives way when someone draws on
   * a later frame of it, as if those frames were empty. Choosing a length (Hold for, dragging the end) clears it.
   */
  autoHold?: boolean;
  /**
   * A name for this drawing ("eyes sad", "arm up"), so a pose can be found without counting frames (missing = none).
   * Shown on the timeline bar, in the Drawings panel and the jump list. Never written when empty; an older Frameling
   * drops it without a warning and the file plays the same.
   */
  name?: string;
  /**
   * Where the drawing sits on this key, in document pixels from where it was drawn (missing = not moved). Lets a
   * breathe or a head bob move a part by a pixel or two without a new drawing for every position. Drawn by every
   * renderer and export, and in-betweens go from this key's offset to the next key's when the key has a tween. A file
   * that uses it is written as version 4, so an older Frameling refuses it rather than drawing the part in the wrong place.
   */
  offset?: CelOffset;
}

/** How far a key's drawing is moved, in document pixels. Right and down are positive. */
export interface CelOffset {
  x: number;
  y: number;
}

export type Drawing = VectorDrawing | PixelDrawing | TilemapDrawing | CameraDrawing;

/**
 * Where the camera looks: the stage-sized frame centred on (x, y) in stage pixels, `zoom` times closer (2 shows half
 * as much), turned `rotation` degrees clockwise. The plain view is the stage itself: centre, zoom 1, no turn.
 */
export interface CameraView {
  x: number;
  y: number;
  zoom: number;
  rotation: number;
  /**
   * Only on the camera of a film joined from shots of different sizes (never saved by the editor): this view was
   * scaled by `k` to fit a shot of `w` x `h` into the picture. `zoom` already includes `k`; layers at another depth
   * zoom the shot's own zoom by their factor and the fit comes after, so they line up with the plain fit.
   */
  fit?: { k: number; w: number; h: number };
}

/** One key of a camera layer. */
export interface CameraDrawing {
  id: Id;
  kind: 'camera';
  /** Data kept for features and plugins, by feature id. See `Ext`. */
  ext?: Ext;
  view: CameraView;
}

export interface VectorDrawing {
  id: Id;
  kind: 'vector';
  /** Data kept for features and plugins, by feature id. See `Ext`. */
  ext?: Ext;
  /** Painted in order: index 0 is at the back. */
  shapes: Shape[];
  /** On a bones layer: how each bone is turned and moved at this key (bones not listed are at rest). */
  pose?: Pose;
  /**
   * Shapes of a type this Frameling does not know (from a newer version or a plugin), kept as read so saving never drops
   * them. `at` is how many known shapes came before it. Never drawn or edited.
   */
  kept?: KeptShape[];
}

/** A shape of an unknown type, held untouched. See `VectorDrawing.kept`. */
export interface KeptShape {
  at: number;
  shape: Record<string, unknown>;
}

/**
 * A pixel drawing: RGBA pixels placed on the layer's art grid (`ceil(doc.width / pixelSize)` by
 * `ceil(doc.height / pixelSize)`). `width` x `height` is the block that is held, at (`x`, `y`) art pixels from the
 * grid's top-left (missing = 0). Older drawings (and tile frames) are the whole grid at (0, 0); newer ones hold only
 * the painted part, and a blank one is 0 x 0. Use `gridPixels` (core/pixelBounds.ts) for the whole grid.
 * In memory `pixels` is the raw RGBA bytes. In a saved file it is stored as a PNG.
 * Edits replace the array (never mutate it in place), so undo and caches can compare by reference.
 */
export interface PixelDrawing {
  id: Id;
  kind: 'pixel';
  /** Data kept for features and plugins, by feature id. See `Ext`. */
  ext?: Ext;
  /** Where the held block starts on the art grid (missing = 0). */
  x?: number;
  y?: number;
  width: number;
  height: number;
  pixels: Uint8ClampedArray;
}

/**
 * Which tile sits in each slot of a tilemap. `cells` is row by row, `columns * rows` long. 0 is an empty slot; any
 * other value is a tile's `key` in the low 28 bits plus the TILE_FLIP_* flags. In a saved file it is a plain number
 * list. Edits replace the array (never mutate it in place), like pixel drawings.
 */
export interface TilemapDrawing {
  id: Id;
  kind: 'tilemap';
  /** Data kept for features and plugins, by feature id. See `Ext`. */
  ext?: Ext;
  columns: number;
  rows: number;
  cells: Uint32Array;
}

/** Mirror left to right. The three flags use the same bits as Tiled's. */
export const TILE_FLIP_X = 0x80000000;
/** Mirror top to bottom. */
export const TILE_FLIP_Y = 0x40000000;
/** Swap x and y (a diagonal mirror). With TILE_FLIP_X it turns a tile a quarter clockwise. */
export const TILE_FLIP_D = 0x20000000;
/** The bits of a cell that hold the tile's key. */
export const TILE_KEY_MASK = 0x0fffffff;

/** The document's tiles. Every tile is the same size. */
export interface Tileset {
  /** Tile size in art pixels. */
  tileWidth: number;
  tileHeight: number;
  /**
   * Where a tile edge sits across and down the stage, in art pixels from its top-left corner (0 up to the tile size
   * minus 1; missing = 0, the tiles start at the corner). Opening an Aseprite drawing whose tile grid does not start at
   * the corner sets it.
   */
  gridX?: number;
  gridY?: number;
  /** In the order the Tileset panel and exports show them. */
  tiles: Tile[];
  /** The key the next new tile gets. Keys are never reused, so maps keep pointing at the right tile. */
  nextKey: number;
  /** The named values every tile can carry (damage, solid), each with one type. Tiles hold the values in `Tile.data`. Missing = none. */
  dataLayers?: TileDataLayer[];
  /** The terrains tiles can belong to (grass, water), for edges that pick themselves as you paint. Missing = none. */
  terrains?: Terrain[];
  /** What the terrains' edges are matched on: sides only, corners only, or both (missing = both, which is Godot's "corners and sides"). */
  terrainMode?: TerrainMode;
  /** The key the next new terrain gets (missing = one more than the highest). Ids are never reused. */
  nextTerrain?: number;
}

/** The type of a custom value on tiles. */
export type TileDataType = 'bool' | 'int' | 'float' | 'string';
export type TileDataValue = boolean | number | string;

export interface TileDataLayer {
  name: string;
  type: TileDataType;
}

export type TerrainMode = 'corners-and-sides' | 'corners' | 'sides';

export interface Terrain {
  /** Stays the same when terrains are deleted, so tiles keep pointing at the right one. */
  id: number;
  name: string;
  /** Hex colour, how the terrain shows in the panel and in Godot's editor. */
  color: string;
}

/** The eight neighbours of a square tile, clockwise from the right side. */
export type PeeringBit = 'right' | 'bottom-right' | 'bottom' | 'bottom-left' | 'left' | 'top-left' | 'top' | 'top-right';

/** A shape a tile blocks things with, in art pixels from the tile's top-left corner. */
export type TileShape = { kind: 'box'; x: number; y: number; w: number; h: number } | { kind: 'polygon'; points: { x: number; y: number }[] };

export interface TileCollision {
  shapes: TileShape[];
  /** Solid only from above: things land on it but jump up through it (a platform). */
  oneWay?: boolean;
}

/** Which terrain a tile belongs to, and which terrain sits against each of its sides and corners. */
export interface TileTerrain {
  /** The terrain the tile is made of. */
  id: number;
  /** For each side or corner that touches a terrain, which one (a side missing touches nothing). */
  bits?: Partial<Record<PeeringBit, number>>;
}

export interface Tile {
  /** What map cells store (1 or more). Stays the same when tiles are reordered. */
  key: number;
  name: string;
  /** One frame for a still tile, more for an animated one (water, torches). Each is a pixel drawing in `drawings`. */
  frames: TileFrame[];
  /** What the tile blocks (missing = nothing, the tile is only a picture). */
  collision?: TileCollision;
  /** Custom values by the name of a `Tileset.dataLayers` entry (missing = none set). */
  data?: Record<string, TileDataValue>;
  /** The terrain it belongs to and what its edges touch (missing = none). */
  terrain?: TileTerrain;
}

export interface TileFrame {
  drawingId: Id;
  /** How many document frames it shows for. */
  duration: number;
}

/**
 * More of a shape, made when it is drawn and never stored as shapes of their own (see src/core/repeats.ts). The shape
 * itself stays the first one; change it and every copy follows. A copy can't be clicked and isn't a snap target. At
 * most 400 shapes in all, so a big count is held down rather than slowing the page.
 */
export type Repeat = GridRepeat | RingRepeat | MirrorRepeat;

/** Rows and columns: `cols` across and `rows` down, `dx` between columns and `dy` between rows (document pixels, either sign). */
export interface GridRepeat {
  kind: 'grid';
  cols: number;
  rows: number;
  dx: number;
  dy: number;
}

/** A ring, or a fan: `count` in all round (`cx`, `cy`), spread through `sweep` degrees (missing = 360, a full ring). */
export interface RingRepeat {
  kind: 'ring';
  count: number;
  cx: number;
  cy: number;
  sweep?: number;
  /** Each copy turns to follow the ring (missing = yes). False keeps every copy the way up the original is. */
  turn?: boolean;
}

/** A mirror image across the line through (`x`, `y`) at `angle` degrees (missing = 90, an up-and-down line), or through the point alone. */
export interface MirrorRepeat {
  kind: 'mirror';
  x: number;
  y: number;
  angle?: number;
  /** Reflect through the point itself, not a line (a half turn). */
  point?: boolean;
}

export type Shape = StrokeShape | FillShape | PathShape | InstanceShape | TextShape | ParticlesShape;

/** A point of a hand-drawn stroke: position, pen pressure (0 to 1, 0.5 when the device has none). */
export interface StrokePoint {
  x: number;
  y: number;
  p: number;
}

export interface BrushSettings {
  /** Diameter at full pressure, in document pixels. */
  size: number;
  /** How much pressure thins the line, -1 to 1 (0 = constant width). */
  thinning: number;
  /** Softens the outline's edges, 0 to 1. */
  smoothing: number;
  /** Evens out the hand's wobble, 0 to 1. */
  streamline: number;
  /** Taper length at the start and end, in document pixels (0 = none). */
  taperStart: number;
  taperEnd: number;
  /** Round or flat ends when not tapered. */
  capStart: boolean;
  capEnd: boolean;
  /** What the line is made of instead of a smooth solid (chalk, charcoal, watercolour edges, a stamp along the line). Missing = a plain line. See `BrushTip`. */
  tip?: BrushTip;
}

/** The kinds of tip a brush can have besides plain. */
export type TipKind = 'chalk' | 'charcoal' | 'watercolour' | 'stamp' | 'nib' | 'along' | 'edged' | 'bristle';
/** The built-in stamps, and `custom` for one made from a selection. */
export type StampShape = 'dot' | 'leaf' | 'star' | 'diamond' | 'dash' | 'heart' | 'paw' | 'custom';
/** How stamps turn: along the line, always upright, or every which way. */
export type StampAngle = 'follow' | 'upright' | 'random';

/**
 * A brush tip. The line is still kept as its points, so it can be restyled; the tip only changes what is drawn from them
 * (the shapes it is made of are worked out when drawing and exporting, see src/geometry/tip.ts). Every field but `kind`
 * is optional and has a default there.
 */
export interface BrushTip {
  kind: TipKind;
  /** Chalk and charcoal: how much of the line is grain, 0 to 1. Watercolour: how strong the darker edge is, 0 to 1. */
  amount?: number;
  /** Chalk and charcoal: how coarse the grain is, 0.5 to 3 (1 = usual). */
  grain?: number;
  /** Chalk and charcoal on a dry medium: the brush size `grain` is as written at. The grain then grows and shrinks with the brush, so a big stick has a coarse grain and a small one a fine grain. Missing = the grain stays the same at every size (how brushes made before this behave). */
  grainAt?: number;
  /** Chalk and charcoal: the dry medium (see src/dry/maths.ts) whose paper tooth the line catches on. The line then carries a Paper tooth effect, so it is drawn as a picture of pigment on paper, not as tiny shapes. Missing = the grain made of tiny shapes. */
  /** Chalk and charcoal on a dry medium: a paper this brush keeps for itself, whatever the sheet is on. Missing = the sheet's paper, as it is when the line is drawn. */
  paper?: 'smooth' | 'fine' | 'medium' | 'laid' | 'rough';
  dry?: 'vine-charcoal' | 'compressed-charcoal' | 'chalk' | 'soft-pastel' | 'oil-pastel' | 'crayon' | 'sketch-pencil' | 'soft-pencil' | 'colour-pencil';
  /** Chalk and charcoal on a dry medium: how much the stick's own bumps streak the line along the way it is dragged, 0 to 1. Missing = the medium's own (see src/dry/maths.ts). */
  streak?: number;
  /** Stamp: which shape, and how far apart the stamps are (a share of the brush size, 0.2 to 4). */
  shape?: StampShape;
  spacing?: number;
  /** Stamp: how much the size varies from stamp to stamp, 0 to 1. */
  jitter?: number;
  angle?: StampAngle;
  /** Stamp: how far stamps wander off the line, a share of the brush size, 0 to 2. */
  scatter?: number;
  /** A custom stamp: closed outlines as flat lists [x, y, x, y, ...], centred on 0 and 1 unit across. */
  custom?: number[][];
  /** Keeps the random parts (stamp jitter and scatter, bristle wobble and gaps) the same every time the line is drawn. Set when the line is drawn. */
  seed?: number;
  /** Stamp: how far each stamp may spin on top of `angle`, 0 (none) to 1 (any way). */
  turn?: number;
  /** Stamp: true keeps every stamp the same size whatever the pen pressure (missing = pressure sizes them). */
  fixedSize?: boolean;
  /** Stamp: how much the gap between stamps varies, 0 to 1. */
  gapVary?: number;
  /** Nib (a flat or oval pen point): how thin it is next to its length, 0.05 (a blade) to 1 (round), and its angle in degrees. `angle` 'upright' keeps the angle fixed, 'follow' measures it from the way the line runs. */
  roundness?: number;
  nibAngle?: number;
  /** Along the stroke: 'stretch' (missing) stretches the drawing down the whole line, 'repeat' lays copies end to end. */
  fit?: 'stretch' | 'repeat';
  /** Edged: the drawings for the two ends and the inner and outer corners. `custom` is the drawing for the sides. Each is closed outlines like `custom`. */
  pieces?: TipPieces;
  /** Bristle: how many bristles (3 to 60) and how stiff they are, 0 (floppy, wander) to 1 (stay in line). `amount` is how many gaps (dry brush). */
  count?: number;
  stiffness?: number;
  /** Bristle: how fat each bristle is next to the gap it sits in. 0 (missing) is a little wider than the gap, 1 is so fat they close into solid paint, and down to -1 is thin lines with clear gaps between (a rake). */
  body?: number;
  /** Bristle: how much lighter and darker the bristles run from the colour, 0 (all one colour) to 1, in broad streaks along the line. Missing = 0. */
  tone?: number;
  /** Any tip: how matte the paint is, 0 to 1. The line is drawn through a Colour adjust (a little paler and chalkier, as gouache dries) and a faint Film grain (velvety, not glossy), both in the Effects panel, and its colour still covers what is underneath completely. Missing = 0 (no finish). */
  matte?: number;
}

/** The extra drawings of an edged brush (see `BrushTip.pieces`). Any can be missing: the sides are used instead. */
export interface TipPieces {
  start?: number[][];
  end?: number[][];
  inner?: number[][];
  outer?: number[][];
}

/**
 * Which part of an outline shows, for a line that draws itself. All three are percents of the line's length. The line
 * between `start` and `end` shows and the rest doesn't (`start` after `end` counts the same, the smaller first). `offset`
 * slides that window along the line; on a closed outline it wraps round, on an open line it stops at the ends.
 * Missing, or 0, 100 and 0, = the whole line. Keyed by drawing key, in-betweens ease between the keys.
 */
export interface Trim {
  start: number;
  end: number;
  offset: number;
  /** An outline made of several lines: 'together' trims each by the same amount (missing), 'inOrder' treats them as one long line. */
  order?: 'together' | 'inOrder';
}

/** A brush or pencil stroke, kept as its input points so it can be re-rendered or re-styled losslessly. */
export interface StrokeShape {
  id: Id;
  /** The id of the shape this one was copied from when a new key was made, kept through later copies (missing = the first of its line). Lets a selection follow the shape from key to key. */
  origin?: Id;
  /** Shapes sharing a group id select and move together, and never merge (missing = not grouped). */
  group?: Id;
  type: 'stroke';
  /** Data kept for features and plugins, by feature id. See `Ext`. */
  ext?: Ext;
  /** More of this shape, made as it is drawn (missing = just the one). See `Repeat`. */
  repeat?: Repeat;
  /** Effects on this shape alone, applied first to last, inside whatever the layer does to the lot (missing = none). Not animated: each key can hold its own copy. See src/effects/shapeFx.ts. */
  effects?: LayerEffect[];
  points: StrokePoint[];
  brush: BrushSettings;
  /** The widths came from a real pen, so they are never made up from how fast the line was drawn (missing = work it out). */
  realPressure?: boolean;
  color: Color;
  opacity: number;
  /** Shows only part of the line (missing = all of it). See `Trim`. */
  trim?: Trim;
}

/** One closed outline: a list of points, each optionally a cubic bezier from the previous point. */
export interface PathPoint {
  x: number;
  y: number;
  /** Control points of the curve arriving at this point (absent = straight line). */
  c1?: { x: number; y: number };
  c2?: { x: number; y: number };
}

export interface SubPath {
  points: PathPoint[];
  closed: boolean;
}

/**
 * A filled area, as made by the paint bucket. Holes are subpaths inside others; filling uses the even-odd rule.
 */
export interface FillShape {
  id: Id;
  /** The id of the shape this one was copied from when a new key was made, kept through later copies (missing = the first of its line). Lets a selection follow the shape from key to key. */
  origin?: Id;
  /** Shapes sharing a group id select and move together, and never merge (missing = not grouped). */
  group?: Id;
  type: 'fill';
  /** Data kept for features and plugins, by feature id. See `Ext`. */
  ext?: Ext;
  /** More of this shape, made as it is drawn (missing = just the one). See `Repeat`. */
  repeat?: Repeat;
  /** Effects on this shape alone, applied first to last, inside whatever the layer does to the lot (missing = none). Not animated: each key can hold its own copy. See src/effects/shapeFx.ts. */
  effects?: LayerEffect[];
  paths: SubPath[];
  color: Color;
  opacity: number;
  /** Paints with this instead of `color` when set (`color` stays as its first stop, for anything that wants one colour). */
  gradient?: Gradient;
}

/** The ways a gradient can run. */
export type GradientKind = 'linear' | 'radial' | 'angular' | 'diamond';

/** One colour along a gradient, `at` from 0 (start) to 1 (end). */
export interface GradientStop {
  at: number;
  color: Color;
}

/**
 * A colour blend. Linear runs from `from` to `to`; radial is a circle centred on `from` reaching out to `to`; angular
 * (conic) sweeps once round `from`, clockwise, starting in the direction of `to` (stop 0 and stop 1 meet there), so
 * how far `to` is only moves the handle; diamond steps out from `from` in a square turned on its corner, with `to` the
 * corner on the way out (stop 1 sits there, and past it the last colour carries on). All are in document pixels, the
 * same space as the shape's points, so moving the shape moves its gradient too. A file from before angular or diamond
 * existed never has those kinds, and an older Frameling that meets one drops it and shows the shape's plain colour.
 */
export interface Gradient {
  kind: GradientKind;
  stops: GradientStop[];
  from: { x: number; y: number };
  to: { x: number; y: number };
}

/** The head on the end of an open line. */
export type ArrowHead = 'triangle' | 'open' | 'dot' | 'bar';

/** How wide a line is at one place along it: `at` from 0 (start) to 1 (end), `w` times the line's width. */
export interface WidthStop {
  at: number;
  w: number;
}

/** A shape's outline. Everything after `cap` is optional, so older files read unchanged (missing = a plain line). */
export interface PathStroke {
  color: Color;
  width: number;
  join: 'round' | 'miter' | 'bevel';
  cap: 'round' | 'butt' | 'square';
  /** Dashes and gaps, in line widths: [3, 2] is a dash three widths long, then a gap of two (missing or empty = solid). A dash of about 0 with round caps is a dot. */
  dash?: number[];
  /** Where in the pattern the line starts, in line widths (missing = 0). */
  dashOffset?: number;
  /** A head on the start and the end of every open line (missing = none). */
  arrowStart?: ArrowHead;
  arrowEnd?: ArrowHead;
  /** How long the heads are, in line widths (missing = 4). */
  arrowSize?: number;
  /** Width along the line, as stops from the start (0) to the end (1), times `width` (missing = the same all the way). */
  widths?: WidthStop[];
  /** Shows only part of the outline, so a line can draw itself (missing = all of it). See `Trim`. */
  trim?: Trim;
}

/** A geometric shape (rectangle, ellipse, line, polygon, pen path), with an optional fill and stroke. */
export interface PathShape {
  id: Id;
  /** The id of the shape this one was copied from when a new key was made, kept through later copies (missing = the first of its line). Lets a selection follow the shape from key to key. */
  origin?: Id;
  /** Shapes sharing a group id select and move together, and never merge (missing = not grouped). */
  group?: Id;
  type: 'path';
  /** Data kept for features and plugins, by feature id. See `Ext`. */
  ext?: Ext;
  /** More of this shape, made as it is drawn (missing = just the one). See `Repeat`. */
  repeat?: Repeat;
  /** Effects on this shape alone, applied first to last, inside whatever the layer does to the lot (missing = none). Not animated: each key can hold its own copy. See src/effects/shapeFx.ts. */
  effects?: LayerEffect[];
  paths: SubPath[];
  fill: Color | null;
  stroke: PathStroke | null;
  opacity: number;
  /** Gradients for the inside and the outline, used instead of the plain colours when set. */
  fillGradient?: Gradient;
  strokeGradient?: Gradient;
}

export interface Clip {
  id: Id;
  name: string;
  /** First and last frame, inclusive. */
  start: number;
  end: number;
  /** Repeats forever. When false it plays `repeat` times (once when `repeat` is missing) and holds its last frame. */
  loop: boolean;
  /** Which way it plays (missing = forward). See `ClipDirection` and src/core/clipPlay.ts. */
  direction?: ClipDirection;
  /** How many times it plays when `loop` is false: a whole number from 1 (missing = 1). Ignored when `loop` is true. */
  repeat?: number;
}

/**
 * Forward, backward (`reverse`), back and forth (`pingpong`: the end frames show once per turn) and back and forth
 * starting from the end (`pingpong-reverse`).
 */
export type ClipDirection = 'forward' | 'reverse' | 'pingpong' | 'pingpong-reverse';

export interface Marker {
  id: Id;
  name: string;
  frame: number;
}

export interface Swatch {
  id: Id;
  name: string;
  color: Color;
}

/**
 * A pixel art palette. Colours are in order; a ramp is a run of neighbours going from dark to light (or light to
 * dark), which is what shading steps along. `ramps` lists where each ramp starts (index into `colors`); missing or
 * empty means the whole palette is one ramp.
 */
export interface DocPalette {
  name: string;
  colors: Color[];
  ramps?: number[];
  /** A name for each colour, in the same order as `colors` ('' = none). Missing = no names. */
  names?: string[];
  /** A name for a ramp, by the index of its first colour (0 for the first ramp), like the groups of a swatch file. */
  rampNames?: Record<number, string>;
}

// ---------------------------------------------------------------- blend modes, effects and folders

/** Canvas blend modes, plus 'add' (canvas calls it 'lighter'). */
export type BlendMode =
  | 'normal'
  | 'multiply'
  | 'screen'
  | 'overlay'
  | 'darken'
  | 'lighten'
  | 'color-dodge'
  | 'color-burn'
  | 'hard-light'
  | 'soft-light'
  | 'difference'
  | 'exclusion'
  | 'hue'
  | 'saturation'
  | 'color'
  | 'luminosity'
  | 'add'
  /** Adding colours with the plain blend (Aseprite's Addition, Photoshop's Linear Dodge). Done pixel by pixel. */
  | 'linear-dodge'
  /** Taking the colours away from what is under (Aseprite's Subtract). Done pixel by pixel, not by the canvas. */
  | 'subtract'
  /** Dividing what is under by the colours (Aseprite's Divide). Done pixel by pixel. */
  | 'divide';

export type EffectKind = 'blur' | 'glow' | 'shadow' | 'adjust' | 'outline' | 'pixelate' | 'grain' | 'wave' | 'fringe' | 'vignette' | 'motionblur' | 'tooth';

/**
 * One effect in a layer's stack. `values` holds every setting (numbers, and colours as hex). Numbers can be animated
 * with `keys`: between two keys a value changes evenly, before the first and after the last it holds.
 */
export interface LayerEffect {
  id: Id;
  kind: EffectKind;
  /** Missing = on. */
  on?: boolean;
  values: Record<string, number | string>;
  /** Sorted by frame, at most one per frame. Missing or empty = not animated. */
  keys?: EffectKey[];
}

export interface EffectKey {
  frame: number;
  values: Record<string, number>;
}

/**
 * A layer folder (group): its layers fade, blend and take effects together, and masks inside stay inside. Folders
 * can sit in folders (`parent`); a folder's layers, and those of the folders inside it, sit next to each other.
 */
export interface LayerFolder {
  id: Id;
  name: string;
  visible: boolean;
  /** 0 to 1. */
  opacity: number;
  blend?: BlendMode;
  effects?: LayerEffect[];
  /** The folder this one sits in (a key of `doc.folders`), up to 8 levels deep. Missing = on the stage. */
  parent?: Id;
}

// ---------------------------------------------------------------- symbols and tweens

/**
 * A symbol: a reusable drawing with its own timeline. Its layers use the document's drawings, like the stage's do.
 * Content is in symbol space, which is stage space as it was when the symbol was made, so an instance with the
 * plain transform shows it exactly where it was drawn.
 */
export interface SymbolDef {
  id: Id;
  name: string;
  layers: Layer[];
  /** Length of its own timeline, in frames (at least 1). */
  length: number;
  /** The registration point in symbol space: what an instance's x, y place, and what it turns and scales around. */
  origin: { x: number; y: number };
  /** Names for its frames, by frame number (a mouth chart's "A", "E", "M B P"...). Missing or empty = unnamed. */
  frameLabels?: string[];
}

/** Where an instance sits. Angles are degrees. Applied as translate, rotate, skew, scale, around the symbol's origin. */
export interface Transform2D {
  x: number;
  y: number;
  scaleX: number;
  scaleY: number;
  rotation: number;
  /** Horizontal skew, degrees. */
  skew: number;
}

/** How an instance plays its symbol's timeline: round and round, once then hold the last frame, or one frame only. */
export type PlayMode = 'loop' | 'once' | 'single';

/** A placed copy of a symbol. Lives in a vector drawing like any shape, so select, move and arrange work on it. */
export interface InstanceShape {
  id: Id;
  /** The id of the shape this one was copied from when a new key was made, kept through later copies (missing = the first of its line). Lets a selection follow the shape from key to key. */
  origin?: Id;
  group?: Id;
  type: 'instance';
  /** Data kept for features and plugins, by feature id. See `Ext`. */
  ext?: Ext;
  /** More of this shape, made as it is drawn (missing = just the one). See `Repeat`. */
  repeat?: Repeat;
  /** Effects on this shape alone, applied first to last, inside whatever the layer does to the lot (missing = none). Not animated: each key can hold its own copy. See src/effects/shapeFx.ts. */
  effects?: LayerEffect[];
  symbolId: Id;
  transform: Transform2D;
  opacity: number;
  /** Colour wash over the whole instance, amount 0 to 1 (missing = none). */
  tint?: { color: Color; amount: number };
  play: PlayMode;
  /** The symbol frame it starts on (0-based). */
  firstFrame: number;
}

/**
 * An easing: a named preset (the same names Interactives uses) or a custom cubic bezier [x1, y1, x2, y2].
 */
export type Easing = 'linear' | 'easeIn' | 'easeOut' | 'easeInOut' | 'backIn' | 'backOut' | 'elasticOut' | 'bounceOut' | [number, number, number, number];

/**
 * In-betweens on a key. `kind` leaves room for shape tweens later (missing = 'classic': instances move between the
 * transforms, opacity and tint they have on the two keys).
 */
export interface Tween {
  /** 'shape' morphs the outlines, colours and strokes of one key's drawing into the next one's (shape tween). */
  kind?: 'classic' | 'shape';
  ease: Easing;
  /**
   * Which part of the easing curve this span plays, as [from, to] within 0..1 (missing = all of it). A span cut in two
   * keeps the motion exactly as it was: each half plays its own part of the one curve.
   */
  slice?: [number, number];
  /** Extra whole turns on the way (positive clockwise). */
  spin?: number;
  /**
   * A fraction of a turn that keeps a cut motion path facing the way it did before the cut (turn-to-face paths only). It
   * belongs to the path: whoever sets, clears or turns off the path clears it, and the Extra spins field never shows it.
   */
  facing?: number;
  /** Follow this line on the way (stage coordinates of the layer). */
  path?: MotionPath;
  /** Shape tweens only: paired markers saying which point of the start drawing becomes which of the end one. */
  hints?: ShapeHint[];
}

/** A shape hint: the point near `from` on the start key's drawing travels to the point near `to` on the end key's. */
export interface ShapeHint {
  id: Id;
  from: { x: number; y: number };
  to: { x: number; y: number };
}

export interface MotionPath {
  points: PathPoint[];
  /** Turn to face along the line. */
  orient: boolean;
}

/** One level of editing in place (see Doc.editing). */
export interface EditFrame {
  symbolId: Id;
  /** The instance that was double-clicked, if any, to place the dimmed surroundings. */
  instanceId?: Id;
  /** What `layers`, `length` held before entering. */
  layers: Layer[];
  length: number;
  /** Playhead and active layer outside, to put back on the way out. */
  frame: number;
  activeLayerId: Id | null;
  /** Instance space to outer space, as [a, b, c, d, e, f]. */
  matrix: [number, number, number, number, number, number];
}

// ---------------------------------------------------------------- text and particles

/** How a text animator splits the text. */
export type TextUnit = 'letter' | 'word' | 'line';

/** What a text animator does to each piece. */
export type TextAnimKind = 'fade' | 'slide' | 'scale' | 'rotate' | 'typewriter' | 'wave';

/**
 * One text animator. Pieces (letters, words or lines) each take `duration` frames, starting `stagger` frames apart,
 * from `start` frames after the key begins. 'in' animates from the changed look to the plain text, 'out' the other
 * way. A wave never ends: `duration` is one swing and `stagger` how far behind each piece runs.
 */
export interface TextAnimator {
  id: Id;
  kind: TextAnimKind;
  by: TextUnit;
  /** Missing = 'in'. */
  direction?: 'in' | 'out';
  start: number;
  duration: number;
  stagger: number;
  /** Which piece goes first (missing = 'forward'). */
  order?: 'forward' | 'backward' | 'middle' | 'random';
  /** Distance (slide, wave) in document pixels, size (scale, 0 to 4) or angle (rotate, degrees). */
  amount: number;
  /** Slide direction in degrees, 90 = from below (missing = 90). */
  angle?: number;
  ease?: Easing;
  seed?: number;
  /** Missing = on. */
  on?: boolean;
}

/**
 * Words running along a curve instead of a straight line (text on a path). The curve is kept inside the text, in the
 * text's own space, so the words draw, hit, export and save without looking anything up. `source` names the line or
 * shape in the same drawing it follows; a change to that shape updates `curve` in the same undo step (see
 * src/text/onPathSettle.ts). If the source is gone the words keep the curve they last had.
 */
export interface TextOnPath {
  /** The id of the line, curve or shape in this drawing the words follow (missing = none: the words keep their own curve). */
  source?: Id;
  /** The curve, in the text's own space (before its transform). Beziers where a point has `c1` and `c2`. */
  curve: SubPath;
  /** Which side the letters stand on: 'outside' (missing) reads clockwise round a closed curve, on top of an open line; 'inside' reads anticlockwise with the letters' tops toward the middle, under an open line. */
  side?: 'outside' | 'inside';
  /** Turns the words the other way round the curve, which also puts them on the other side (missing = no). */
  flip?: boolean;
  /** Where the line of words begins, as a fraction of the curve's length (missing = 0). With `align` centre it is where the middle of the words sits. */
  start?: number;
  /** Distance of the baseline from the curve, document pixels, away from it on the letters' side (missing = 0). */
  offset?: number;
}

/**
 * Text as one shape: lines of a font at a size, placed and turned by `transform` (the first line's baseline starts at
 * the origin; the anchor moves with `align`). Kept as text, so it stays editable; "Convert to shapes" makes outlines.
 */
export interface TextShape {
  id: Id;
  /** The id of the shape this one was copied from when a new key was made, kept through later copies (missing = the first of its line). Lets a selection follow the shape from key to key. */
  origin?: Id;
  group?: Id;
  type: 'text';
  /** Data kept for features and plugins, by feature id. See `Ext`. */
  ext?: Ext;
  /** More of this shape, made as it is drawn (missing = just the one). See `Repeat`. */
  repeat?: Repeat;
  /** Effects on this shape alone, applied first to last, inside whatever the layer does to the lot (missing = none). Not animated: each key can hold its own copy. See src/effects/shapeFx.ts. */
  effects?: LayerEffect[];
  text: string;
  /** Font family name ('Nunito', 'Inter', or a font on this computer). */
  font: string;
  size: number;
  /** 100 to 900. */
  weight: number;
  italic?: boolean;
  color: Color;
  align: 'left' | 'center' | 'right';
  /** Line spacing as a multiple of the size (missing = 1.2). */
  lineHeight?: number;
  /** Extra space between letters, document pixels (missing = 0). */
  letterSpacing?: number;
  opacity: number;
  transform: Transform2D;
  animators?: TextAnimator[];
  /** Runs the words along a curve (missing = a straight line). Lines of the text are joined into one run. See `TextOnPath`. */
  onPath?: TextOnPath;
}

/** What each particle looks like. 'symbol' draws `ParticlesShape.symbolId`. */
export type ParticleSprite = 'dot' | 'soft' | 'square' | 'star' | 'spark' | 'streak' | 'confetti' | 'flake' | 'symbol';

/**
 * A particle emitter. Particles are worked out from the seed for every frame on their own (no step-by-step
 * simulation), so scrubbing, playing and every export show exactly the same particles. Time starts when its key starts.
 * Speeds are document pixels per second, times are seconds.
 */
export interface ParticlesShape {
  id: Id;
  /** The id of the shape this one was copied from when a new key was made, kept through later copies (missing = the first of its line). Lets a selection follow the shape from key to key. */
  origin?: Id;
  group?: Id;
  type: 'particles';
  /** Data kept for features and plugins, by feature id. See `Ext`. */
  ext?: Ext;
  /** Effects on this shape alone, applied first to last, inside whatever the layer does to the lot (missing = none). Not animated: each key can hold its own copy. See src/effects/shapeFx.ts. */
  effects?: LayerEffect[];
  /** Where the emitter sits and how it is turned and stretched (origin = its centre). */
  transform: Transform2D;
  /** Where particles start: one point, along a line (`width` long) or inside a box (`width` x `height`). */
  emitter: 'point' | 'line' | 'area';
  width: number;
  height: number;
  /** Particles per second. */
  rate: number;
  /** Particles all at once at the start. */
  burst: number;
  /** Stop making new ones after this many seconds (0 = keep going). */
  emitFor: number;
  /** Start as if it had already been running (rain and snow already falling). */
  prewarm?: boolean;
  life: number;
  /** 0 to 1: how much each particle's life, speed, size and spin differ. */
  variance: number;
  speed: number;
  /** Degrees: 0 = right, -90 = up. Turns with the emitter. */
  direction: number;
  /** Degrees either side of `direction`. */
  spread: number;
  /** Pull down (positive) or up, pixels per second per second. */
  gravity: number;
  /** Push right (positive) or left, pixels per second per second. */
  wind: number;
  /** Slows particles down, 0 (none) to 5 (stops fast). */
  drag: number;
  /** A gentle wander, in pixels. */
  wobble?: number;
  sizeStart: number;
  sizeEnd: number;
  colorStart: Color;
  colorEnd: Color;
  /** 'life' (missing): from the start colour to the end one as they age. 'random': each gets its own mix of the two. */
  colorBy?: 'life' | 'random';
  /** 0 to 1. */
  opacityStart: number;
  opacityEnd: number;
  /** Degrees per second. */
  spin: number;
  sprite: ParticleSprite;
  symbolId?: Id;
  seed: number;
  /** At most this many alive at once (missing = 2000). */
  max?: number;
  opacity: number;
  /** The preset it started from, for the panel. */
  preset?: string;
}

// ---------------------------------------------------------------- clip flow (state graph)

/**
 * Which clip plays first and what follows what. States are the document's clips. Game engines and Interactives read
 * this as a state machine; Frameling's own playback ignores it (Try it in the Clip flow panel plays it).
 */
export interface ClipFlow {
  /** The clip that plays first (missing = the first clip). */
  start?: Id;
  transitions: ClipTransition[];
  /** Where each clip's box sits in the flow panel, by clip id (missing = laid out automatically). The "Any clip" box is under `FLOW_ANY`. */
  positions?: Record<Id, { x: number; y: number }>;
  /** Named values the game sets while it plays (speed, grounded, health). Arrows can check them. Missing = none. */
  inputs?: FlowInput[];
  /**
   * Which arrow goes first when an "Any clip" arrow and the clip's own arrow are both ready. True (the default, so a
   * hurt clip cuts in) puts the Any clip arrows first, false the clip's own. Exports write the arrows in this order.
   */
  anyFirst?: boolean;
}

/** The `from` of an arrow that starts from every clip ("Any clip"), so a hurt clip can play from anywhere. */
export const FLOW_ANY = '*';

/** The longest fade between two clips, in seconds. */
export const MAX_FLOW_BLEND = 5;

/** A named value the flow can check: on/off ('toggle') or a number. Names are unique and are how arrows refer to it. */
export interface FlowInput {
  name: string;
  kind: 'toggle' | 'number';
  /** What it starts as (missing = off, or 0). */
  start?: boolean | number;
}

/** One check on an arrow: "speed is above 0.5", "grounded is on". An on/off input uses '==' or '!=' with true or false. */
export interface FlowCondition {
  input: string;
  op: '>' | '>=' | '<' | '<=' | '==' | '!=';
  value: boolean | number;
}

/** Go from one clip to another when it ends, when something triggers it (a key press, "jump", "hit"), or as soon as its checks hold. */
export interface ClipTransition {
  id: Id;
  /** The clip it leaves, or `FLOW_ANY` for every clip. */
  from: Id;
  to: Id;
  /**
   * 'end': when `from` finishes (a looping clip finishes each time round). 'trigger': when `trigger` is fired.
   * 'now': as soon as `conditions` hold (an arrow with no checks never fires).
   */
  when: 'end' | 'trigger' | 'now';
  /** The trigger's name, for 'trigger' transitions. */
  trigger?: string;
  /** Checks that must all hold before the arrow is taken (missing = none). */
  conditions?: FlowCondition[];
  /** Seconds to fade from one clip into the next (missing or 0 = a straight cut). */
  blend?: number;
}

// ---------------------------------------------------------------- bones and rigs

/** A skeleton: bones in the space of the layer list it sits in (the stage's, or a symbol's). */
export interface Rig {
  /** Parents always come before their children. */
  bones: Bone[];
  /** The pose library: named poses to put back on any frame. */
  poses?: SavedPose[];
}

/** One bone, in its rest (setup) position. Angles are degrees, 0 pointing right, positive clockwise on screen. */
export interface Bone {
  id: Id;
  name: string;
  /** The bone it hangs from (missing or null = a root). */
  parent?: Id | null;
  /** Where the bone starts (its joint). */
  x: number;
  y: number;
  angle: number;
  length: number;
  /** Pinned: its tip stays where it is while other bones move (missing = no). */
  pin?: boolean;
}

/** How one bone differs from rest at a key: turned by `r` degrees, its joint moved by `x`, `y` (missing = 0). */
export interface BonePose {
  r: number;
  x?: number;
  y?: number;
  /** Squash and stretch: the bone's length times this, with what hangs from it (missing = 1). Kept within BONE_STRETCH. */
  s?: number;
}

/** How far a bone can squash or stretch, so it never flips inside out. */
export const BONE_STRETCH = { min: 0.25, max: 3 } as const;

export type Pose = Record<Id, BonePose>;

export interface SavedPose {
  id: Id;
  name: string;
  pose: Pose;
}

/**
 * How a layer follows a skeleton. With only `bone`, the whole layer moves with that bone (cut-out style). With
 * `mesh`, it bends: each mesh point follows a blend of bones by weight.
 */
export interface LayerBind {
  /** The bones layer (in the same layer list). */
  rig: Id;
  bone: Id;
  mesh?: SkinMesh;
}

/** A triangle mesh over a layer's art in rest position, with bone weights per point. */
export interface SkinMesh {
  /** Point positions, flat: x0, y0, x1, y1... */
  points: number[];
  /** Point indices, three per triangle. */
  triangles: number[];
  /** Bone ids the weights refer to by index. */
  bones: Id[];
  /** Per point: flat pairs of bone index and weight (weights sum to 1). */
  weights: number[][];
}

// ---------------------------------------------------------------- sound

/** A sound placed on the timeline. */
/** One picture a reference layer can show: the file as it came (JPG or PNG). In a saved file it lives beside doc.json as `pictures/<id>.<ext>`. */
export interface ReferencePicture {
  id: Id;
  /** What it was called, for the layer's name and the lists ("model-sheet.png"). */
  name: string;
  data: Uint8Array;
  /** `image/jpeg` or `image/png`. */
  mime: string;
  /** Its own size in pixels, as it shows (a phone photo turned by its EXIF note is already the right way up). */
  width: number;
  height: number;
}

/** Which picture shows on which frames of a picture layer. A shot with no `length` holds until the next one starts. */
export interface PictureShot {
  /** An id in `Doc.pictures`. */
  picture: Id;
  /** The first frame it shows on. */
  start: number;
  /** How many frames it shows for (missing = until the next shot, or the end). */
  length?: number;
}

/**
 * What a reference layer shows and where it sits. One placement for the layer (a rotoscoped clip stays put from frame to
 * frame); `shots` says which picture is on which frame. Drawn in the layer's place in the stack, under its fade.
 */
export interface LayerPicture {
  /** The middle of the picture, in stage pixels. */
  x: number;
  y: number;
  /** Stage pixels per picture pixel: 1 shows it at its own size. */
  scale: number;
  /** Turned this many degrees clockwise about its middle (missing = 0). */
  turn?: number;
  /** In order of `start`. */
  shots: PictureShot[];
}

export interface AudioClip {
  id: Id;
  name: string;
  /** The frame it starts on (can be negative to start partway in). */
  start: number;
  /** 0 to 1 (missing = 1). */
  volume?: number;
  muted?: boolean;
  /** The file as imported (WAV, MP3, OGG...). In a saved file it lives beside doc.json as `audio/<id>.<ext>`. */
  data: Uint8Array;
  /** Its media type, e.g. `audio/wav`. */
  mime: string;
  /** Length in seconds, once known (for drawing it before it's decoded). */
  duration?: number;
}
