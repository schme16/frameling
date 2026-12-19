//! Taking layers, shapes or an artboard from one open drawing to another (a drop on another drawing's tab, or Copy to another
//! drawing). [`take_layers`], [`take_shapes`] and [`take_board`] pack what goes into a [`Bundle`]: the things themselves, every drawing
//! and symbol they use, and the pixels those keep in blobs. [`put`] unpacks it into the other drawing as one undo step, with new ids for
//! everything, so nothing can clash with what is already there.

use std::collections::{BTreeSet, HashMap};

use serde_json::{json, Value};

use crate::doc::{layers, uid};
use crate::jv::{f, has, list, s, s_or_empty};
use crate::store::{Store, UiPatch, UpdateOpts};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Layers, bottom first, as the stack keeps them.
    Layers,
    /// Shapes, back to front.
    Shapes,
    /// One artboard, its content held whole.
    Board,
}

#[derive(Clone, Debug)]
pub struct Bundle {
    pub kind: Kind,
    pub items: Vec<Value>,
    pub drawings: Vec<Value>,
    pub symbols: Vec<Value>,
    pub blobs: Vec<(String, Vec<u8>)>,
    /// The name of the drawing it came from, for the words.
    pub from: String,
    /// A folder that travels with its layers, and the folders inside it, outermost first (the outermost has no parent).
    pub folders: Vec<Value>,
    /// The tiles its tile maps use, from the drawing's tile set, and how big a tile is there.
    pub tiles: Vec<Value>,
    pub tile_size: (f64, f64),
}

/// What to do when the layers that come in run past the end of the animation they land in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    Longer,
    Cut,
}

/// The layers `ids` (a pair brings its other half), with all they use. Refused, with words to say, when one can't travel.
pub fn take_layers(doc: &Value, blobs: &fl_format::load::Blobs, ids: &[String]) -> Result<Bundle, String> {
    if has(doc, "sharedLayers") {
        return Err("This drawing's artboards share one set of layers, so a layer can't be taken out on its own yet.".into());
    }
    let all = layers(doc);
    let mut want: BTreeSet<String> = ids.iter().cloned().collect();
    let halves: Vec<String> = all.iter().filter(|l| want.contains(s_or_empty(l, "id"))).filter_map(|l| s(l, "pair").map(str::to_string)).collect();
    want.extend(halves);
    let going: Vec<Value> = all.iter().filter(|l| want.contains(s_or_empty(l, "id"))).cloned().collect();
    if going.is_empty() {
        return Err("Pick a layer first.".into());
    }
    Ok(bundle(doc, blobs, Kind::Layers, going))
}

/// The folder `id` and everything in it, nested as it is: it arrives as a folder.
pub fn take_folder(doc: &Value, blobs: &fl_format::load::Blobs, id: &str) -> Result<Bundle, String> {
    if has(doc, "sharedLayers") {
        return Err("This drawing's artboards share one set of layers, so a folder can't be taken out on its own yet.".into());
    }
    let folders = doc.get("folders");
    let inside = |fid: Option<&str>| crate::folders::folder_chain(folders, fid).iter().any(|fo| s_or_empty(fo, "id") == id);
    let Some(top) = folders.and_then(|m| m.get(id)).filter(|f| f.is_object()) else { return Err("Pick a folder first.".into()) };
    let going: Vec<Value> = layers(doc).iter().filter(|l| inside(s(l, "folder"))).cloned().collect();
    if going.is_empty() {
        return Err(format!("The folder {} is empty, so there's nothing to copy.", s_or_empty(top, "name")));
    }
    // The folder, then the ones in it, outermost first.
    let mut kept: Vec<Value> = folders.and_then(Value::as_object).map(|m| m.values().filter(|fo| fo.is_object() && inside(s(fo, "id"))).cloned().collect()).unwrap_or_default();
    kept.sort_by_key(|fo| crate::folders::folder_level(doc, s_or_empty(fo, "id")));
    if let Some(o) = kept.first_mut().and_then(Value::as_object_mut) {
        o.shift_remove("parent");
    }
    let mut b = bundle(doc, blobs, Kind::Layers, going);
    b.folders = kept;
    Ok(b)
}

/// Shapes (copies of the picked ones), with the symbols and pictures they use.
pub fn take_shapes(doc: &Value, blobs: &fl_format::load::Blobs, shapes: Vec<Value>) -> Result<Bundle, String> {
    if shapes.is_empty() {
        return Err("Select something on the canvas first.".into());
    }
    Ok(bundle(doc, blobs, Kind::Shapes, shapes))
}

/// The artboard `id`, as a copy of everything on it.
pub fn take_board(doc: &Value, blobs: &fl_format::load::Blobs, id: &str) -> Result<Bundle, String> {
    if has(doc, "sharedLayers") {
        return Err("This drawing's artboards share one set of layers, so an artboard can't be taken out on its own yet.".into());
    }
    let boards = crate::boards::artboards_of(doc);
    let Some(b) = boards.iter().find(|a| s_or_empty(a, "id") == id) else { return Err("Pick an artboard first.".into()) };
    if has(b, "variationOf") {
        return Err("A variation shares its drawings with the artboard it came from. Detach it first, then it can go.".into());
    }
    let content = b.get("content").filter(|c| c.is_object()).cloned().unwrap_or_else(|| crate::boards::take_content(doc));
    let mut board = json!({"id": id, "name": s_or_empty(b, "name"), "content": content});
    if let Some(fps) = b.get("content").and_then(|c| c.get("fps")).cloned().or_else(|| doc.get("fps").cloned()) {
        board["content"]["fps"] = fps;
    }
    Ok(bundle(doc, blobs, Kind::Board, vec![board]))
}

fn bundle(doc: &Value, blobs: &fl_format::load::Blobs, kind: Kind, items: Vec<Value>) -> Bundle {
    let mut drawing_ids: Vec<String> = Vec::new();
    let mut symbol_ids: Vec<String> = Vec::new();
    let mut blob_keys: BTreeSet<String> = BTreeSet::new();
    for it in &items {
        walk(it, &mut drawing_ids, &mut symbol_ids, &mut blob_keys);
    }
    // Drawings use symbols, symbols use drawings, tile maps use tiles and tiles have drawings: follow them all until nothing new turns up.
    let (mut drawings, mut symbols, mut tiles): (Vec<Value>, Vec<Value>, Vec<Value>) = (Vec::new(), Vec::new(), Vec::new());
    let mut tile_keys: BTreeSet<u32> = BTreeSet::new();
    let (mut di, mut si) = (0, 0);
    while di < drawing_ids.len() || si < symbol_ids.len() {
        while di < drawing_ids.len() {
            if let Some(d) = fl_format::packed::drawing_cloned(doc, &drawing_ids[di]) {
                walk(&d, &mut drawing_ids, &mut symbol_ids, &mut blob_keys);
                if s(&d, "kind") == Some("tilemap") {
                    for c in crate::tiles::model::cells_of(&d) {
                        let k = crate::tiles::cells::cell_key(c);
                        if k > 0 && tile_keys.insert(k) {
                            if let Some(t) = crate::tiles::model::find_tile(doc, k) {
                                walk(t, &mut drawing_ids, &mut symbol_ids, &mut blob_keys);
                                tiles.push(t.clone());
                            }
                        }
                    }
                }
                drawings.push(d);
            }
            di += 1;
        }
        while si < symbol_ids.len() {
            if let Some(sym) = doc.get("symbols").and_then(|m| m.get(&symbol_ids[si])).cloned() {
                walk(&sym, &mut drawing_ids, &mut symbol_ids, &mut blob_keys);
                symbols.push(sym);
            }
            si += 1;
        }
    }
    // In the tile set's own order.
    tiles.sort_by_key(|t| crate::tiles::model::tile_index(doc, f(t, "key") as u32));
    let blobs = blob_keys.into_iter().filter_map(|k| blobs.get(&k).map(|b| (k, b.clone()))).collect();
    let tile_size = crate::tiles::model::tile_size(doc);
    Bundle { kind, items, drawings, symbols, blobs, from: s_or_empty(doc, "name").to_string(), folders: Vec::new(), tiles, tile_size }
}

/// Every drawing, symbol and blob a piece of the document points at.
fn walk(v: &Value, drawings: &mut Vec<String>, symbols: &mut Vec<String>, blobs: &mut BTreeSet<String>) {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                match (k.as_str(), x) {
                    ("drawingId", Value::String(id)) if !drawings.contains(id) => drawings.push(id.clone()),
                    ("symbolId", Value::String(id)) if !symbols.contains(id) => symbols.push(id.clone()),
                    ("$blob", Value::String(key)) => {
                        blobs.insert(key.clone());
                    }
                    _ => walk(x, drawings, symbols, blobs),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| walk(x, drawings, symbols, blobs)),
        _ => {}
    }
}

/// The new names for everything in a bundle.
struct Names {
    drawings: HashMap<String, String>,
    symbols: HashMap<String, String>,
    blobs: HashMap<String, String>,
    folders: HashMap<String, String>,
    /// Layers that arrive loose (not in a folder that travels) go into this folder, so they sit with the layer they land beside.
    into_folder: Option<String>,
}

impl Names {
    fn of(b: &Bundle) -> Names {
        let drawings: HashMap<String, String> = b.drawings.iter().map(|d| (s_or_empty(d, "id").to_string(), uid("d"))).collect();
        let symbols = b.symbols.iter().map(|x| (s_or_empty(x, "id").to_string(), uid("sym"))).collect();
        // A pixel drawing's own pixels are kept under its id, as everywhere else; anything else gets a name of its own.
        let mut blobs: HashMap<String, String> = HashMap::new();
        for d in &b.drawings {
            if let Some(k) = d.get("pixels").and_then(|p| p.get("$blob")).and_then(Value::as_str) {
                if let Some(nd) = drawings.get(s_or_empty(d, "id")) {
                    blobs.insert(k.to_string(), format!("drawing:{nd}"));
                }
            }
        }
        for (k, _) in &b.blobs {
            blobs.entry(k.clone()).or_insert_with(|| format!("blob:{}", uid("b")));
        }
        let folders = b.folders.iter().map(|fo| (s_or_empty(fo, "id").to_string(), uid("f"))).collect();
        Names { drawings, symbols, blobs, folders, into_folder: None }
    }

    fn none() -> Names {
        Names { drawings: HashMap::new(), symbols: HashMap::new(), blobs: HashMap::new(), folders: HashMap::new(), into_folder: None }
    }

    fn rewrite(&self, v: &mut Value) {
        match v {
            Value::Object(o) => {
                for (k, x) in o.iter_mut() {
                    let map = match k.as_str() {
                        "drawingId" => Some(&self.drawings),
                        "symbolId" => Some(&self.symbols),
                        "$blob" => Some(&self.blobs),
                        _ => None,
                    };
                    match (map, &x) {
                        (Some(m), Value::String(old)) => {
                            if let Some(n) = m.get(old) {
                                *x = Value::String(n.clone());
                            }
                        }
                        _ => self.rewrite(x),
                    }
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| self.rewrite(x)),
            _ => {}
        }
    }
}

/// New ids for shapes, all the way down into groups.
fn fresh_shape_ids(v: &mut Value) {
    match v {
        Value::Object(o) => {
            if o.contains_key("type") && o.get("id").is_some_and(Value::is_string) {
                o.insert("id".into(), Value::String(uid("s")));
            }
            o.values_mut().for_each(fresh_shape_ids);
        }
        Value::Array(a) => a.iter_mut().for_each(fresh_shape_ids),
        _ => {}
    }
}

/// Layers with new ids, their cels too, pairs kept together; what ties a layer to this drawing's stack (a folder, a bone) is let go.
fn fresh_layers(going: &[Value], names: &Names) -> Vec<Value> {
    let ids: HashMap<String, String> = going.iter().map(|l| (s_or_empty(l, "id").to_string(), uid("l"))).collect();
    going
        .iter()
        .map(|l| {
            let mut c = l.clone();
            names.rewrite(&mut c);
            if let Some(o) = c.as_object_mut() {
                o.insert("id".into(), Value::String(ids[s_or_empty(l, "id")].clone()));
                o.shift_remove("bind");
                match s(l, "folder").and_then(|fo| names.folders.get(fo)).cloned().or_else(|| names.into_folder.clone()) {
                    Some(fo) => {
                        o.insert("folder".into(), Value::String(fo));
                    }
                    None => {
                        o.shift_remove("folder");
                    }
                }
                match s(l, "pair").and_then(|p| ids.get(p)) {
                    Some(np) => {
                        o.insert("pair".into(), Value::String(np.clone()));
                    }
                    None => {
                        o.shift_remove("pair");
                    }
                }
                if let Some(Value::Array(cels)) = o.get_mut("cels") {
                    for cel in cels.iter_mut() {
                        cel["id"] = Value::String(uid("c"));
                    }
                }
            }
            c
        })
        .collect()
}

/// The last frame the layers in a bundle reach.
pub fn reach(b: &Bundle) -> f64 {
    if b.kind != Kind::Layers {
        return 0.0;
    }
    b.items.iter().flat_map(|l| list(l, "cels")).map(|c| f(c, "start") + f(c, "length").max(1.0)).fold(0.0, f64::max)
}

/// Whether the layers run past the end of the animation in `doc` (so there is something to ask).
pub fn runs_long(b: &Bundle, doc: &Value) -> bool {
    reach(b) > f(doc, "length").max(1.0)
}

/// Why it can't go into `doc` at all, if it can't.
pub fn why_not(b: &Bundle, doc: &Value) -> Option<String> {
    if !list(doc, "editing").is_empty() {
        return Some("That drawing has a symbol open for editing. Close it there first.".into());
    }
    if has(doc, "sharedLayers") && b.kind != Kind::Shapes {
        return Some("That drawing's artboards share one set of layers, so layers can't be added to it this way yet.".into());
    }
    if !b.tiles.is_empty() && doc.get("tileset").is_some_and(Value::is_object) {
        let here = crate::tiles::model::tile_size(doc);
        if here != b.tile_size {
            return Some(format!(
                "Its tiles are {} by {} and that drawing's are {} by {}, so they can't share a tile set. Make them match with the tile size button in the Tileset panel, then try again.",
                b.tile_size.0, b.tile_size.1, here.0, here.1
            ));
        }
    }
    None
}

/// The pixels of each frame of a tile, read through its drawings.
fn tile_pixels<'a>(t: &Value, drawing: impl Fn(&str) -> Option<&'a Value>, blobs: impl Fn(&str) -> Option<&'a Vec<u8>>) -> Vec<Option<&'a Vec<u8>>> {
    list(t, "frames").iter().map(|fr| s(fr, "drawingId").and_then(&drawing).and_then(|d| d.get("pixels")).and_then(crate::doc::blob_key).and_then(&blobs)).collect()
}

/// Which tiles coming in are already in the drawing (the same name and the same pixels in every frame): those are used as they are,
/// so copying a second map from one tile set doesn't fill the other with doubles. Old key to the key there.
fn tiles_already_there(b: &Bundle, doc: &Value, blobs: &fl_format::load::Blobs) -> HashMap<u32, u32> {
    let theirs: HashMap<&str, &Value> = b.drawings.iter().map(|d| (s_or_empty(d, "id"), d)).collect();
    let mine_bytes: HashMap<&str, &Vec<u8>> = b.blobs.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let mut out = HashMap::new();
    for t in &b.tiles {
        let coming = tile_pixels(t, |id| theirs.get(id).copied(), |k| mine_bytes.get(k).copied());
        let same = crate::tiles::model::tiles_of(doc).iter().find(|h| {
            s(h, "name") == s(t, "name") && {
                let here = tile_pixels(h, |id| fl_format::packed::drawing_plain(doc, id), |k| blobs.get(k));
                here.len() == coming.len() && here.iter().zip(&coming).all(|(a, c)| a.is_some() && a == c)
            }
        });
        if let Some(h) = same {
            out.insert(f(t, "key") as u32, f(h, "key") as u32);
        }
    }
    out
}

fn cut_to(cels: &mut Vec<Value>, length: f64) {
    cels.retain(|c| f(c, "start") < length);
    for c in cels.iter_mut() {
        let end = f(c, "start") + f(c, "length");
        if end > length {
            c["length"] = json!(length - f(c, "start"));
            if let Some(o) = c.as_object_mut() {
                o.shift_remove("autoHold");
            }
        }
    }
}

/// Puts the bundle into the drawing in `store`, as one undo step. Layers go above the one you're on, shapes onto the drawing you're on
/// (or a new layer when that can't take them), an artboard beside the others. Says what happened, or why not.
pub fn put(store: &mut Store, b: &Bundle, fit: Fit) -> Result<String, String> {
    if let Some(why) = why_not(b, store.doc()) {
        return Err(why);
    }
    let mut names = Names::of(b);
    // Tiles: the ones already there are used as they are, the rest join the tile set with keys of their own there.
    let reused = tiles_already_there(b, store.doc(), &store.blobs);
    let skip: BTreeSet<String> = b.tiles.iter().filter(|t| reused.contains_key(&(f(t, "key") as u32))).flat_map(|t| list(t, "frames").iter().filter_map(|fr| s(fr, "drawingId").map(str::to_string)).collect::<Vec<_>>()).collect();
    let skip_blobs: BTreeSet<String> = b.drawings.iter().filter(|d| skip.contains(s_or_empty(d, "id"))).filter_map(|d| d.get("pixels").and_then(crate::doc::blob_key).map(str::to_string)).collect();
    let mut keys: HashMap<u32, u32> = reused.clone();
    let mut new_tiles: Vec<Value> = Vec::new();
    {
        let doc = store.doc();
        let top = crate::tiles::model::tiles_of(doc).iter().map(|t| f(t, "key")).fold(0.0, f64::max);
        let mut next = doc.get("tileset").map_or(1.0, |t| crate::jv::f_or(t, "nextKey", 1.0)).max(1.0 + top) as u32;
        for t in b.tiles.iter().filter(|t| !reused.contains_key(&(f(t, "key") as u32))) {
            keys.insert(f(t, "key") as u32, next);
            let mut c = t.clone();
            names.rewrite(&mut c);
            c["key"] = json!(next);
            new_tiles.push(c);
            next += 1;
        }
    }
    for (k, bytes) in &b.blobs {
        if !skip_blobs.contains(k) {
            store.blobs.insert(names.blobs[k].clone(), bytes.clone());
        }
    }
    let mut drawings: Vec<Value> = b
        .drawings
        .iter()
        .filter(|d| !skip.contains(s_or_empty(d, "id")))
        .map(|d| {
            let mut d = d.clone();
            names.rewrite(&mut d);
            d["id"] = Value::String(names.drawings[s_or_empty(&d, "id")].clone());
            if s(&d, "kind") == Some("tilemap") {
                let cells: Vec<Value> = crate::tiles::model::cells_of(&d)
                    .into_iter()
                    .map(|c| {
                        let k = crate::tiles::cells::cell_key(c);
                        json!(if k == 0 { 0 } else { crate::tiles::cells::make_cell(keys.get(&k).copied().unwrap_or(0), crate::tiles::cells::cell_flags(c)) })
                    })
                    .collect();
                d["cells"] = Value::Array(cells);
            }
            d
        })
        .collect();
    let symbols: Vec<Value> = b
        .symbols
        .iter()
        .map(|x| {
            let mut c = x.clone();
            names.rewrite(&mut c);
            c["id"] = Value::String(names.symbols[s_or_empty(x, "id")].clone());
            if let Some(Value::Array(ls)) = c.get_mut("layers") {
                let fresh = fresh_layers(ls, &Names::none());
                *ls = fresh;
            }
            c
        })
        .collect();
    let ui = store.ui().clone();
    let doc = store.doc();
    let frame = ui.frame;
    let here = ui.active_layer_id.clone().filter(|a| layers(doc).iter().any(|l| s_or_empty(l, "id") == a));
    // Layers land beside the one you're on, in its folder: a folder coming in nests there, unless that would go too deep, and then it
    // goes just above the whole of the outermost folder around it.
    let here_folder = here.as_deref().and_then(|a| layers(doc).iter().find(|l| s_or_empty(l, "id") == a)).and_then(|l| s(l, "folder")).map(str::to_string);
    let coming_depth = {
        let m = json!({"folders": b.folders.iter().map(|fo| (s_or_empty(fo, "id").to_string(), fo.clone())).collect::<serde_json::Map<String, Value>>()});
        b.folders.iter().map(|fo| crate::folders::folder_level(&m, s_or_empty(fo, "id"))).max().unwrap_or(0)
    };
    let fits = here_folder.as_deref().is_some_and(|fo| crate::folders::folder_level(doc, fo) + coming_depth <= crate::folders::MAX_FOLDER_DEPTH);
    names.into_folder = here_folder.clone().filter(|_| fits);
    let above_run: Option<usize> = match (&here_folder, fits) {
        (Some(fo), false) => {
            let outer = crate::folders::folder_chain(doc.get("folders"), Some(fo)).first().map(|o| s_or_empty(o, "id").to_string()).unwrap_or_default();
            layers(doc).iter().rposition(|l| crate::folders::folder_chain(doc.get("folders"), s(l, "folder")).iter().any(|o| s_or_empty(o, "id") == outer)).map(|i| i + 1)
        }
        _ => None,
    };
    let new_folders: Vec<Value> = b
        .folders
        .iter()
        .map(|fo| {
            let mut c = fo.clone();
            c["id"] = json!(names.folders[s_or_empty(fo, "id")]);
            match s(fo, "parent").and_then(|p| names.folders.get(p)).cloned().or_else(|| names.into_folder.clone()) {
                Some(p) => c["parent"] = json!(p),
                None => {
                    if let Some(o) = c.as_object_mut() {
                        o.shift_remove("parent");
                    }
                }
            }
            c
        })
        .collect();
    let length = f(doc, "length").max(1.0);
    let n = b.items.len();
    let from = if b.from.is_empty() { String::new() } else { format!(" from {}", b.from) };
    enum Plan {
        Layers(Vec<Value>, Option<f64>),
        IntoDrawing(String, Vec<Value>),
        NewLayer(Value, Value),
        Board(Value),
    }
    let (plan, label, words) = match b.kind {
        Kind::Layers => {
            let mut ls = fresh_layers(&b.items, &names);
            let longer = reach(b) > length;
            let grow = match (longer, fit) {
                (true, Fit::Longer) => Some(reach(b).ceil()),
                (true, Fit::Cut) => {
                    for l in ls.iter_mut() {
                        if let Some(Value::Array(cels)) = l.get_mut("cels") {
                            cut_to(cels, length);
                        }
                    }
                    None
                }
                _ => None,
            };
            let what = match b.folders.first() {
                Some(fo) => format!("the folder {}", s_or_empty(fo, "name")),
                None if n == 1 => format!("the layer {}", s_or_empty(&b.items[0], "name")),
                None => format!("{n} layers"),
            };
            let tail = match (longer, fit) {
                (true, Fit::Longer) => format!(" The animation is now {} frames long, to fit.", reach(b).ceil()),
                (true, Fit::Cut) => " It was cut to fit this animation.".to_string(),
                _ => String::new(),
            };
            let label = if !b.folders.is_empty() { "Bring in a folder".to_string() } else if n == 1 { "Bring in a layer".to_string() } else { format!("Bring in {n} layers") };
            (Plan::Layers(std::mem::take(&mut ls), grow), label, format!("Brought in {what}{from}.{tail}"))
        }
        Kind::Shapes => {
            let mut shapes = b.items.clone();
            for sh in shapes.iter_mut() {
                names.rewrite(sh);
                fresh_shape_ids(sh);
            }
            let what = if n == 1 { "a shape".to_string() } else { format!("{n} shapes") };
            // The drawing you're on takes them, when it's a vector drawing of its own on a layer you can change.
            let target = here.as_deref().and_then(|a| layers(doc).iter().find(|l| s_or_empty(l, "id") == a)).filter(|l| s(l, "kind") == Some("vector") && !has(l, "locked")).and_then(|l| {
                let ci = crate::doc::cel_at(l, frame)?;
                let c = &list(l, "cels")[ci];
                (!has(c, "autoHold") || f(c, "start") == frame).then(|| s_or_empty(c, "drawingId").to_string())
            });
            match target {
                Some(dr) => (Plan::IntoDrawing(dr, shapes), format!("Bring in {what}"), format!("Brought in {what}{from}.")),
                None => {
                    let dr = json!({"id": uid("d"), "kind": "vector", "shapes": shapes});
                    let mut layer = crate::doc::new_vector_layer(&if b.from.is_empty() { "Brought in".to_string() } else { format!("From {}", b.from) });
                    layer["cels"] = json!([{"id": uid("c"), "start": frame, "length": (length - frame).max(1.0), "drawingId": s_or_empty(&dr, "id")}]);
                    if let Some(fo) = &names.into_folder {
                        layer["folder"] = json!(fo);
                    }
                    (Plan::NewLayer(layer, dr), format!("Bring in {what}"), format!("Brought in {what}{from}, on a layer of their own."))
                }
            }
        }
        Kind::Board => {
            let src = &b.items[0];
            let mut content = src.get("content").cloned().unwrap_or(Value::Null);
            // An artboard keeps its own stack: its layers stay out of the folders where it lands.
            let into = names.into_folder.take();
            let ls = fresh_layers(list(&content, "layers"), &names);
            names.into_folder = into;
            content["layers"] = Value::Array(ls);
            names.rewrite(&mut content);
            let name = crate::boards::fresh_name(doc, s_or_empty(src, "name"));
            let (x, y) = crate::boards::next_spot(doc, f(&content, "width"));
            let board = json!({"id": uid("ab"), "name": name, "x": x, "y": y, "content": content});
            (Plan::Board(board), "Bring in an artboard".to_string(), format!("Brought in the artboard {name}{from}. It's beside the others: pick it in Artboards."))
        }
    };
    let mut picked: Vec<String> = Vec::new();
    let mut active: Option<String> = None;
    store.update(
        &label,
        |d| {
            if !symbols.is_empty() && !d.doc().get("symbols").is_some_and(Value::is_object) {
                d.root()["symbols"] = json!({});
            }
            for x in &symbols {
                d.put_key(&crate::path!["symbols"], s_or_empty(x, "id"), Some(x.clone()));
            }
            for dr in drawings.drain(..) {
                crate::tl::add_drawing(d, dr);
            }
            if !new_tiles.is_empty() {
                let root = d.root();
                crate::tiles::model::ensure_tileset(root, Some(b.tile_size.0), Some(b.tile_size.1));
                let mut last = 0u32;
                for t in &new_tiles {
                    let mut t = t.clone();
                    t["name"] = json!(crate::tiles::model::unique_tile_name(root, s_or_empty(&t, "name")));
                    last = last.max(f(&t, "key") as u32);
                    if let Some(arr) = root["tileset"].get_mut("tiles").and_then(Value::as_array_mut) {
                        arr.push(t);
                    }
                }
                let next = crate::jv::f_or(&root["tileset"], "nextKey", 1.0).max(last as f64 + 1.0);
                root["tileset"]["nextKey"] = json!(next);
            }
            if !new_folders.is_empty() {
                if !d.doc().get("folders").is_some_and(Value::is_object) {
                    d.root()["folders"] = json!({});
                }
                for fo in &new_folders {
                    d.put_key(&crate::path!["folders"], s_or_empty(fo, "id"), Some(fo.clone()));
                }
            }
            match &plan {
                Plan::Layers(ls, grow) => {
                    let root = d.root();
                    let at = above_run.unwrap_or_else(|| here.as_deref().and_then(|a| layers(root).iter().position(|l| s_or_empty(l, "id") == a)).map_or(layers(root).len(), |i| i + 1));
                    if let Some(arr) = root.get_mut("layers").and_then(Value::as_array_mut) {
                        for (k, l) in ls.iter().enumerate() {
                            arr.insert(at + k, l.clone());
                        }
                    }
                    if let Some(g) = grow {
                        root["length"] = json!(g);
                    }
                    picked = ls.iter().map(|l| s_or_empty(l, "id").to_string()).collect();
                    active = picked.last().cloned();
                }
                Plan::IntoDrawing(dr, shapes) => {
                    if let Some(target) = fl_format::packed::drawing_mut(d.root(), dr) {
                        if let Some(arr) = target.get_mut("shapes").and_then(Value::as_array_mut) {
                            arr.extend(shapes.iter().cloned());
                        }
                    }
                }
                Plan::NewLayer(layer, dr) => {
                    crate::tl::add_drawing(d, dr.clone());
                    let root = d.root();
                    let at = above_run.unwrap_or_else(|| here.as_deref().and_then(|a| layers(root).iter().position(|l| s_or_empty(l, "id") == a)).map_or(layers(root).len(), |i| i + 1));
                    if let Some(arr) = root.get_mut("layers").and_then(Value::as_array_mut) {
                        arr.insert(at, layer.clone());
                    }
                    active = Some(s_or_empty(layer, "id").to_string());
                }
                Plan::Board(board) => {
                    let root = d.root();
                    crate::boards::ensure_artboards(root);
                    if let Some(arr) = root.get_mut("artboards").and_then(Value::as_array_mut) {
                        arr.push(board.clone());
                    }
                }
            }
        },
        UpdateOpts::default(),
    );
    if let Some(a) = active {
        store.set_ui(UiPatch { active_layer_id: Some(Some(a)), layer_picks: Some(if picked.len() > 1 { picked } else { Vec::new() }), selection: Some(Vec::new()), ..Default::default() });
    }
    Ok(words)
}

/// What a new drawing started from a bundle is called: the layer, folder or artboard it starts with, else the drawing it came from.
pub fn start_name(b: &Bundle) -> String {
    let own = match (&b.kind, b.folders.first()) {
        (Kind::Shapes, _) => "",
        (_, Some(fo)) => s_or_empty(fo, "name"),
        _ if b.items.len() == 1 => s_or_empty(&b.items[0], "name"),
        _ => "",
    };
    match (own, b.from.as_str()) {
        ("", "") => "Untitled".into(),
        ("", from) => format!("From {from}"),
        (own, _) => own.to_string(),
    }
}

/// A new drawing that starts with what is in the bundle and nothing else, set up like the one it came from (`doc`): its page size,
/// speed, length, background, swatches and tile grid. An artboard brings its own page instead.
pub fn start_new(b: &Bundle, doc: &Value) -> Result<(Value, fl_format::load::Blobs), String> {
    let mut page = crate::new_doc::new_doc(&crate::new_doc::NewDoc { name: Some(start_name(b)), ..Default::default() });
    for k in ["width", "height", "fps", "length", "background", "animated", "swatches"] {
        if let Some(v) = doc.get(k) {
            page[k] = v.clone();
        }
    }
    if let (false, Some(ts)) = (b.tiles.is_empty(), doc.get("tileset").filter(|t| t.is_object())) {
        page["tileset"] = ts.clone();
        page["tileset"]["tiles"] = json!([]);
    }
    let mut b = b.clone();
    if b.kind == Kind::Board {
        // The artboard is the page: its settings go on it, and its layers come in like any others.
        let mut content = b.items[0].get("content").cloned().unwrap_or(Value::Null);
        b.items = list(&content, "layers").to_vec();
        b.kind = Kind::Layers;
        content["layers"] = json!([]);
        crate::boards::put_content(&mut page, &content);
    }
    page["layers"] = json!([]);
    // What the page itself keeps in blobs (an artboard's sound) stays under the names it has.
    let mut kept = BTreeSet::new();
    walk(&page, &mut Vec::new(), &mut Vec::new(), &mut kept);
    let mut store = Store::new(page);
    for (k, bytes) in b.blobs.iter().filter(|(k, _)| kept.contains(k)) {
        store.blobs.insert(k.clone(), bytes.clone());
    }
    put(&mut store, &b, Fit::Longer)?;
    Ok((store.doc().clone(), store.blobs.clone()))
}

#[cfg(test)]
mod tests;
