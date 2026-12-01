//! The dock's pure model (`src/ui/dockModel.ts`): the layout's shape, tidying a saved layout (migrating old ones), and moving panels
//! between the four zones and floating windows. No registry and no screen in here, so it is held to goldens alone.
//!
//! Every function takes a layout and gives back a new one (`None` where today's code hands back the same layout, so a caller
//! can tell nothing changed). The wire form is the JSON the Electron app saves, with the same field names.

use std::collections::{BTreeMap, HashSet};

use fl_format::load::js;
use serde_json::{Map, Value, json};

// ---------------------------------------------------------------- zones

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Zone {
    Left,
    Right,
    Bottom,
    Top,
}

pub const ZONES: [Zone; 4] = [Zone::Left, Zone::Right, Zone::Bottom, Zone::Top];

impl Zone {
    pub fn name(self) -> &'static str {
        match self {
            Zone::Left => "left",
            Zone::Right => "right",
            Zone::Bottom => "bottom",
            Zone::Top => "top",
        }
    }
    pub fn parse(s: &str) -> Option<Zone> {
        ZONES.iter().copied().find(|z| z.name() == s)
    }
    pub fn idx(self) -> usize {
        self as usize
    }
    /// A top or bottom zone: its size is a height, and its groups sit side by side.
    pub fn horizontal(self) -> bool {
        matches!(self, Zone::Bottom | Zone::Top)
    }
    pub fn default_size(self) -> f64 {
        [260.0, 316.0, 230.0, 160.0][self.idx()]
    }
    pub fn min_size(self) -> f64 {
        [180.0, 200.0, 110.0, 80.0][self.idx()]
    }
    pub fn max_size(self) -> f64 {
        [560.0, 640.0, 640.0, 600.0][self.idx()]
    }
}

/// Where a panel sits on the right rail: Properties first, then these in order with a line between.
pub const RAIL_GROUPS: [&str; 5] = ["properties", "make", "animate", "learn", "more"];
pub fn is_rail_group(s: &str) -> bool {
    RAIL_GROUPS.contains(&s)
}
/// Panels a new layout puts in a different rail group from the usual one.
pub const START_RAIL_AT: [(&str, &str); 1] = [("library", "more")];

pub const FLOAT_MIN: (f64, f64) = (220.0, 140.0);
pub const FLOAT_DEFAULT: (f64, f64) = (380.0, 320.0);
pub const MAX_SAVED: usize = 12;
const MAX_TABS: usize = 200;
const MAX_FLOATS: usize = 12;
const MAX_NAME: usize = 40;
/// The most tab groups one zone can hold.
pub const MAX_GROUPS: usize = 4;
/// The smallest share of a zone a group can be squeezed to.
pub const MIN_SHARE: f64 = 0.12;

pub fn clamp_size(zone: Zone, n: f64) -> f64 {
    zone.min_size().max(zone.max_size().min(js::round(n)))
}

// ---------------------------------------------------------------- ids made from the clock

/// Window and workspace ids: `fl` and `u-` then the time and a counter in base 36, the way today's are. A test pins the clock.
#[derive(Clone, Debug, Default)]
pub struct IdGen {
    fixed: Option<u64>,
    fseq: u64,
    wseq: u64,
}

fn base36(mut n: u64) -> String {
    if n == 0 {
        return "0".into();
    }
    const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(D[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

impl IdGen {
    /// The real clock.
    pub fn live() -> IdGen {
        IdGen::default()
    }
    /// A clock stopped at `ms`, so ids come out the same every run.
    pub fn fixed(ms: u64) -> IdGen {
        IdGen { fixed: Some(ms), ..Default::default() }
    }
    fn now(&self) -> u64 {
        self.fixed.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0))
    }
    pub fn float(&mut self) -> String {
        let s = format!("fl{}{}", base36(self.now()), base36(self.fseq));
        self.fseq += 1;
        s
    }
    pub fn workspace(&mut self) -> String {
        let s = format!("u-{}{}", base36(self.now()), base36(self.wseq));
        self.wseq += 1;
        s
    }
}

// ---------------------------------------------------------------- the types

/// One group of tabs: a zone holds one, or several stacked.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Group {
    pub tabs: Vec<String>,
    pub active: Option<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ZoneState {
    /// The first group's tabs.
    pub tabs: Vec<String>,
    pub active: Option<String>,
    /// Width (left, right) or height (bottom, top) in px when open.
    pub size: f64,
    pub collapsed: bool,
    /// More groups after the first, in order. Missing = the zone is one group.
    pub more: Option<Vec<Group>>,
    /// The share of the zone each group takes (first group, then `more`), adding up to 1. Missing = even.
    pub shares: Option<Vec<f64>>,
}

/// A side, and optionally which group of it and where among its tabs, that a floated panel goes back to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BackPlace {
    pub zone: Zone,
    pub group: Option<usize>,
    pub index: Option<usize>,
}

/// A floating window: a group of tabs over the canvas. Later in `Layout.floats` means nearer the front.
#[derive(Clone, PartialEq, Debug)]
pub struct FloatWin {
    pub id: String,
    pub name: Option<String>,
    pub tabs: Vec<String>,
    pub active: Option<String>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub back: Option<BTreeMap<String, BackPlace>>,
}

/// Where the tool rail is: one of the zones' edges, or floating.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToolsPlace {
    Zone(Zone),
    Float,
}

impl ToolsPlace {
    pub fn name(self) -> &'static str {
        match self {
            ToolsPlace::Zone(z) => z.name(),
            ToolsPlace::Float => "float",
        }
    }
    pub fn parse(s: &str) -> Option<ToolsPlace> {
        if s == "float" { Some(ToolsPlace::Float) } else { Zone::parse(s).map(ToolsPlace::Zone) }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Tools {
    pub place: ToolsPlace,
    pub x: f64,
    pub y: f64,
    /// Only read from older saves and files: the tool rail's own arrangement, carried as it is.
    pub groups: Option<Value>,
    pub home: Option<Zone>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Layout {
    pub zones: [ZoneState; 4],
    pub floats: Vec<FloatWin>,
    pub tools: Tools,
    /// Panels the person closed.
    pub hidden: Vec<String>,
    /// Every panel this layout has seen, so a panel added by a later version gets placed once.
    pub known: Vec<String>,
    pub names: Option<BTreeMap<String, String>>,
    pub rail_at: Option<BTreeMap<String, String>>,
}

impl std::ops::Index<Zone> for Layout {
    type Output = ZoneState;
    fn index(&self, z: Zone) -> &ZoneState {
        &self.zones[z.idx()]
    }
}
impl std::ops::IndexMut<Zone> for Layout {
    fn index_mut(&mut self, z: Zone) -> &mut ZoneState {
        &mut self.zones[z.idx()]
    }
}

/// A panel's place: a zone (`group` is which of its stacked groups, missing for the first), or a floating window.
#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    Zone { zone: Zone, group: Option<usize> },
    Float(String),
}

/// Where a dragged panel can land.
#[derive(Clone, PartialEq, Debug)]
pub enum DropTarget {
    /// A zone (in group `group`, the first when missing, at a tab position); `split` makes a new group before or after instead of joining.
    Zone { zone: Zone, index: Option<i64>, group: Option<usize>, split: Option<Split> },
    Float { id: String, index: Option<i64> },
    NewFloat { x: f64, y: f64, w: Option<f64>, h: Option<f64> },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Split {
    Before,
    After,
}

impl Split {
    pub fn name(self) -> &'static str {
        if self == Split::Before { "before" } else { "after" }
    }
}

impl DropTarget {
    pub fn zone(zone: Zone) -> DropTarget {
        DropTarget::Zone { zone, index: None, group: None, split: None }
    }
    pub fn zone_at(zone: Zone, index: Option<i64>) -> DropTarget {
        DropTarget::Zone { zone, index, group: None, split: None }
    }
    pub fn new_float(x: f64, y: f64) -> DropTarget {
        DropTarget::NewFloat { x, y, w: None, h: None }
    }

    pub fn from_json(v: &Value) -> Option<DropTarget> {
        let o = v.as_object()?;
        let int = |k: &str| o.get(k).and_then(Value::as_f64).map(|x| x as i64);
        if let Some(z) = o.get("zone").and_then(Value::as_str).and_then(Zone::parse) {
            let split = match o.get("split").and_then(Value::as_str) {
                Some("before") => Some(Split::Before),
                Some("after") => Some(Split::After),
                _ => None,
            };
            return Some(DropTarget::Zone { zone: z, index: int("index"), group: o.get("group").and_then(Value::as_f64).map(|x| x.max(0.0) as usize), split });
        }
        if let Some(f) = o.get("float").and_then(Value::as_str) {
            return Some(DropTarget::Float { id: f.to_string(), index: int("index") });
        }
        let nf = o.get("newFloat")?.as_object()?;
        Some(DropTarget::NewFloat { x: nf.get("x")?.as_f64()?, y: nf.get("y")?.as_f64()?, w: nf.get("w").and_then(Value::as_f64), h: nf.get("h").and_then(Value::as_f64) })
    }

    pub fn to_json(&self) -> Value {
        match self {
            DropTarget::Zone { zone, index, group, split } => {
                let mut m = Map::new();
                m.insert("zone".into(), zone.name().into());
                if let Some(i) = index {
                    m.insert("index".into(), (*i).into());
                }
                if let Some(g) = group {
                    m.insert("group".into(), (*g as u64).into());
                }
                if let Some(s) = split {
                    m.insert("split".into(), s.name().into());
                }
                Value::Object(m)
            }
            DropTarget::Float { id, index } => {
                let mut m = Map::new();
                m.insert("float".into(), id.clone().into());
                if let Some(i) = index {
                    m.insert("index".into(), (*i).into());
                }
                Value::Object(m)
            }
            DropTarget::NewFloat { x, y, w, h } => {
                let mut nf = Map::new();
                nf.insert("x".into(), js::n(*x));
                nf.insert("y".into(), js::n(*y));
                if let Some(w) = w {
                    nf.insert("w".into(), js::n(*w));
                }
                if let Some(h) = h {
                    nf.insert("h".into(), js::n(*h));
                }
                json!({ "newFloat": Value::Object(nf) })
            }
        }
    }
}

// ---------------------------------------------------------------- empty things

pub fn empty_zone(zone: Zone) -> ZoneState {
    ZoneState { tabs: vec![], active: None, size: zone.default_size(), collapsed: false, more: None, shares: None }
}

pub fn empty_layout() -> Layout {
    Layout { zones: ZONES.map(empty_zone), floats: vec![], tools: Tools { place: ToolsPlace::Zone(Zone::Left), x: 90.0, y: 110.0, groups: None, home: None }, hidden: vec![], known: vec![], names: None, rail_at: None }
}

// ---------------------------------------------------------------- reading and writing JSON

fn is_obj(v: Option<&Value>) -> Option<&Map<String, Value>> {
    match v {
        Some(Value::Object(o)) => Some(o),
        _ => None,
    }
}

/// `/^[\w.:/-]{1,80}$/`, not reserved, no `..`
fn is_id_str(s: &str) -> bool {
    let n = s.chars().count();
    (1..=80).contains(&n) && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '/' | '-')) && !matches!(s, "__proto__" | "constructor" | "prototype") && !s.contains("..")
}
fn is_id(v: Option<&Value>) -> Option<&str> {
    match v {
        Some(Value::String(s)) if is_id_str(s) => Some(s.as_str()),
        _ => None,
    }
}

/// `/^[\w-]{1,40}$/`
pub fn is_workspace_id(s: &str) -> bool {
    let n = s.chars().count();
    (1..=40).contains(&n) && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
}

/// A name from outside made safe: no control characters, trimmed, not too long.
pub fn clean_name(v: Option<&Value>, max: usize) -> String {
    let Some(Value::String(s)) = v else { return String::new() };
    clean_name_str(s, max)
}

pub fn clean_name_str(s: &str, max: usize) -> String {
    let spaced: String = s.chars().map(|c| if c <= '\u{1f}' || c == '\u{7f}' { ' ' } else { c }).collect();
    js::slice(js::trim(&js::collapse_ws(&spaced)), max)
}

fn strings(v: &[String]) -> Value {
    Value::Array(v.iter().map(|s| Value::String(s.clone())).collect())
}

fn read_strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

fn opt_str(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(str::to_string)
}

impl BackPlace {
    fn to_json(self) -> Value {
        let mut m = Map::new();
        m.insert("zone".into(), self.zone.name().into());
        if let Some(g) = self.group {
            m.insert("group".into(), (g as u64).into());
        }
        if let Some(i) = self.index {
            m.insert("index".into(), (i as u64).into());
        }
        Value::Object(m)
    }
}

impl ZoneState {
    fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("tabs".into(), strings(&self.tabs));
        m.insert("active".into(), self.active.clone().map(Value::from).unwrap_or(Value::Null));
        m.insert("size".into(), js::n(self.size));
        m.insert("collapsed".into(), self.collapsed.into());
        if let Some(more) = &self.more {
            m.insert("more".into(), Value::Array(more.iter().map(|g| json!({ "tabs": strings(&g.tabs), "active": g.active })).collect()));
        }
        if let Some(sh) = &self.shares {
            m.insert("shares".into(), Value::Array(sh.iter().map(|x| js::n(*x)).collect()));
        }
        Value::Object(m)
    }

    /// What was saved, read without tidying it (it is read back from something this code wrote, or from a golden).
    fn from_json(v: &Value, zone: Zone) -> ZoneState {
        let mut z = empty_zone(zone);
        z.tabs = read_strings(v.get("tabs"));
        z.active = opt_str(v.get("active"));
        z.size = js::num(v.get("size"), zone.default_size());
        z.collapsed = v.get("collapsed").and_then(Value::as_bool).unwrap_or(false);
        if let Some(a) = v.get("more").and_then(Value::as_array) {
            z.more = Some(a.iter().map(|g| Group { tabs: read_strings(g.get("tabs")), active: opt_str(g.get("active")) }).collect());
        }
        if let Some(a) = v.get("shares").and_then(Value::as_array) {
            z.shares = Some(a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect());
        }
        z
    }
}

impl FloatWin {
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), self.id.clone().into());
        if let Some(n) = &self.name {
            m.insert("name".into(), n.clone().into());
        }
        m.insert("tabs".into(), strings(&self.tabs));
        m.insert("active".into(), self.active.clone().map(Value::from).unwrap_or(Value::Null));
        for (k, v) in [("x", self.x), ("y", self.y), ("w", self.w), ("h", self.h)] {
            m.insert(k.into(), js::n(v));
        }
        if let Some(b) = &self.back {
            m.insert("back".into(), Value::Object(b.iter().map(|(k, v)| (k.clone(), v.to_json())).collect()));
        }
        Value::Object(m)
    }

    fn from_json(v: &Value) -> FloatWin {
        let back = is_obj(v.get("back")).map(|o| {
            o.iter()
                .filter_map(|(k, b)| {
                    let zone = b.get("zone").and_then(Value::as_str).and_then(Zone::parse)?;
                    Some((k.clone(), BackPlace { zone, group: b.get("group").and_then(Value::as_f64).map(|x| x as usize), index: b.get("index").and_then(Value::as_f64).map(|x| x as usize) }))
                })
                .collect()
        });
        FloatWin {
            id: opt_str(v.get("id")).unwrap_or_default(),
            name: opt_str(v.get("name")),
            tabs: read_strings(v.get("tabs")),
            active: opt_str(v.get("active")),
            x: js::num(v.get("x"), 0.0),
            y: js::num(v.get("y"), 0.0),
            w: js::num(v.get("w"), FLOAT_DEFAULT.0),
            h: js::num(v.get("h"), FLOAT_DEFAULT.1),
            back,
        }
    }
}

impl Layout {
    pub fn to_json(&self) -> Value {
        let mut zones = Map::new();
        for z in ZONES {
            zones.insert(z.name().into(), self[z].to_json());
        }
        let mut tools = Map::new();
        tools.insert("place".into(), self.tools.place.name().into());
        tools.insert("x".into(), js::n(self.tools.x));
        tools.insert("y".into(), js::n(self.tools.y));
        if let Some(g) = &self.tools.groups {
            tools.insert("groups".into(), g.clone());
        }
        if let Some(h) = self.tools.home {
            tools.insert("home".into(), h.name().into());
        }
        let mut m = Map::new();
        m.insert("zones".into(), Value::Object(zones));
        m.insert("floats".into(), Value::Array(self.floats.iter().map(FloatWin::to_json).collect()));
        m.insert("tools".into(), Value::Object(tools));
        m.insert("hidden".into(), strings(&self.hidden));
        m.insert("known".into(), strings(&self.known));
        if let Some(n) = &self.names {
            m.insert("names".into(), Value::Object(n.iter().map(|(k, v)| (k.clone(), v.clone().into())).collect()));
        }
        if let Some(r) = &self.rail_at {
            m.insert("railAt".into(), Value::Object(r.iter().map(|(k, v)| (k.clone(), v.clone().into())).collect()));
        }
        Value::Object(m)
    }

    /// A layout read as it is (no tidying): for what this code saved itself.
    pub fn from_json(v: &Value) -> Layout {
        let mut l = empty_layout();
        for z in ZONES {
            if let Some(zv) = v.get("zones").and_then(|zs| zs.get(z.name())) {
                l[z] = ZoneState::from_json(zv, z);
            }
        }
        l.floats = v.get("floats").and_then(Value::as_array).map(|a| a.iter().map(FloatWin::from_json).collect()).unwrap_or_default();
        if let Some(t) = is_obj(v.get("tools")) {
            l.tools = Tools {
                place: t.get("place").and_then(Value::as_str).and_then(ToolsPlace::parse).unwrap_or(ToolsPlace::Zone(Zone::Left)),
                x: js::num(t.get("x"), 90.0),
                y: js::num(t.get("y"), 110.0),
                groups: t.get("groups").cloned(),
                home: t.get("home").and_then(Value::as_str).and_then(Zone::parse),
            };
        }
        l.hidden = read_strings(v.get("hidden"));
        l.known = read_strings(v.get("known"));
        l.names = is_obj(v.get("names")).map(|o| o.iter().filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_string()))).collect());
        l.rail_at = is_obj(v.get("railAt")).map(|o| o.iter().filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_string()))).collect());
        l
    }
}

// ---------------------------------------------------------------- tidying what was saved

fn clean_back(v: Option<&Value>, tabs: &[String]) -> Option<BTreeMap<String, BackPlace>> {
    let o = is_obj(v)?;
    let mut back = BTreeMap::new();
    for id in tabs {
        let Some(b) = o.get(id).and_then(Value::as_object) else { continue };
        let Some(zone) = b.get("zone").and_then(Value::as_str).and_then(Zone::parse) else { continue };
        let mut place = BackPlace { zone, group: None, index: None };
        if let Some(g) = b.get("group").and_then(Value::as_f64).filter(|g| js::is_int(*g) && *g > 0.0 && *g < MAX_GROUPS as f64) {
            place.group = Some(g as usize);
        }
        if let Some(i) = b.get("index").and_then(Value::as_f64).filter(|i| js::is_int(*i) && *i >= 0.0 && *i < MAX_TABS as f64) {
            place.index = Some(i as usize);
        }
        back.insert(id.clone(), place);
    }
    if back.is_empty() { None } else { Some(back) }
}

/// Anything that might be a layout (an old saved one, a hand-edited file, nothing at all) made into a good one: unknown
/// pieces dropped, each panel in one place only, every zone present, numbers in range.
pub fn normalise_layout(raw: &Value, ids: &mut IdGen) -> Layout {
    let empty = Map::new();
    let r = raw.as_object().unwrap_or(&empty);
    let mut seen: HashSet<String> = HashSet::new();
    let mut take_ids = |v: Option<&Value>| -> Vec<String> {
        let mut out = Vec::new();
        if let Some(Value::Array(a)) = v {
            for x in a {
                if let Some(s) = is_id(Some(x)) {
                    if seen.insert(s.to_string()) {
                        out.push(s.to_string());
                    }
                }
            }
        }
        out.truncate(MAX_TABS);
        out
    };
    let zr = is_obj(r.get("zones")).unwrap_or(&empty);
    let mut l = empty_layout();
    for z in ZONES {
        let s = is_obj(zr.get(z.name())).unwrap_or(&empty);
        let tabs = take_ids(s.get("tabs"));
        let active = match s.get("active") {
            Some(Value::String(a)) if tabs.contains(a) => Some(a.clone()),
            _ => tabs.first().cloned(),
        };
        let mut zs = ZoneState { tabs, active, size: clamp_size(z, js::num(s.get("size"), z.default_size())), collapsed: s.get("collapsed") == Some(&Value::Bool(true)), more: None, shares: None };
        let mut groups = vec![Group { tabs: zs.tabs.clone(), active: zs.active.clone() }];
        if let Some(Value::Array(more)) = s.get("more") {
            for m in more.iter().take(MAX_GROUPS - 1) {
                let g = m.as_object().unwrap_or(&empty);
                let gt = take_ids(g.get("tabs"));
                let active = match g.get("active") {
                    Some(Value::String(a)) if gt.contains(a) => Some(a.clone()),
                    _ => gt.first().cloned(),
                };
                groups.push(Group { tabs: gt, active });
            }
        }
        let raw_shares: Vec<f64> = match s.get("shares") {
            Some(Value::Array(a)) => a.iter().take(groups.len()).map(|v| js::fin(Some(v)).filter(|x| *x > 0.0).unwrap_or(0.0)).collect(),
            _ => vec![],
        };
        let shares = if raw_shares.len() == groups.len() && raw_shares.iter().all(|v| *v > 0.0) { raw_shares } else { even_shares(groups.len()) };
        set_groups(&mut zs, groups, &shares);
        l[z] = zs;
    }
    let mut used: HashSet<String> = HashSet::new();
    if let Some(Value::Array(fs)) = r.get("floats") {
        for f in fs.iter().take(MAX_FLOATS * 4) {
            let Some(fo) = f.as_object() else { continue };
            let tabs = take_ids(fo.get("tabs"));
            if tabs.is_empty() {
                continue;
            }
            // Past the most windows, the panels join the last one rather than vanishing from every place.
            if l.floats.len() >= MAX_FLOATS {
                l.floats.last_mut().unwrap().tabs.extend(tabs);
                continue;
            }
            let mut id = match is_id(fo.get("id")) {
                Some(s) if !used.contains(s) => s.to_string(),
                _ => String::new(),
            };
            if id.is_empty() {
                loop {
                    id = ids.float();
                    if !used.contains(&id) {
                        break;
                    }
                }
            }
            used.insert(id.clone());
            let name = clean_name(fo.get("name"), MAX_NAME);
            let active = match fo.get("active") {
                Some(Value::String(a)) if tabs.contains(a) => Some(a.clone()),
                _ => tabs.first().cloned(),
            };
            let back = clean_back(fo.get("back"), &tabs);
            l.floats.push(FloatWin {
                id,
                name: if name.is_empty() { None } else { Some(name) },
                active,
                x: js::round(js::num(fo.get("x"), 120.0)),
                y: js::round(js::num(fo.get("y"), 120.0)),
                w: FLOAT_MIN.0.max(js::round(js::num(fo.get("w"), FLOAT_DEFAULT.0))),
                h: FLOAT_MIN.1.max(js::round(js::num(fo.get("h"), FLOAT_DEFAULT.1))),
                back,
                tabs,
            });
        }
    }
    l.hidden = take_ids(r.get("hidden"));
    let mut known: Vec<String> = Vec::new();
    if let Some(Value::Array(a)) = r.get("known") {
        for x in a {
            if let Some(s) = is_id(Some(x)) {
                if !known.iter().any(|k| k == s) {
                    known.push(s.to_string());
                }
            }
        }
    }
    known.truncate(500);
    l.known = known;
    let t = is_obj(r.get("tools")).unwrap_or(&empty);
    l.tools = Tools {
        place: t.get("place").and_then(Value::as_str).and_then(ToolsPlace::parse).unwrap_or(ToolsPlace::Zone(Zone::Left)),
        x: js::round(js::num(t.get("x"), 90.0)),
        y: js::round(js::num(t.get("y"), 110.0)),
        // The tool rail's own arrangement is the rail's to tidy: carried as it is when it looks like one.
        groups: t.get("groups").and_then(|g| super::toolrail::arrange::sanitize_groups(g, false)).map(|g| super::toolrail::arrange::groups_to_value(&g)),
        home: t.get("home").and_then(Value::as_str).and_then(Zone::parse),
    };
    if let Some(o) = is_obj(r.get("railAt")) {
        let rail_at: BTreeMap<String, String> = o.iter().take(200).filter_map(|(id, g)| Some((is_id_str(id).then(|| id.clone())?, g.as_str().filter(|g| is_rail_group(g))?.to_string()))).collect();
        if !rail_at.is_empty() {
            l.rail_at = Some(rail_at);
        }
    }
    if let Some(o) = is_obj(r.get("names")) {
        let mut names = BTreeMap::new();
        for (id, n) in o.iter().take(200) {
            let c = clean_name(Some(n), MAX_NAME);
            if is_id_str(id) && !c.is_empty() {
                names.insert(id.clone(), c);
            }
        }
        if !names.is_empty() {
            l.names = Some(names);
        }
    }
    l
}

// ---------------------------------------------------------------- workspaces

#[derive(Clone, PartialEq, Debug)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub builtin: bool,
    pub about: Option<String>,
    pub layout: Layout,
    pub pixel: bool,
    /// Tools the tool strip shows on each kind of layer, as the rail carries them.
    pub tools: Option<Map<String, Value>>,
    /// The tool rail's default arrangement for this workspace, carried as it is.
    pub rail: Option<Value>,
    pub rail_width: Option<f64>,
    pub locks: Option<Value>,
    pub menus: Option<Value>,
}

impl Workspace {
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), self.id.clone().into());
        m.insert("name".into(), self.name.clone().into());
        if self.builtin {
            m.insert("builtin".into(), true.into());
        }
        if let Some(a) = &self.about {
            m.insert("about".into(), a.clone().into());
        }
        m.insert("layout".into(), self.layout.to_json());
        if self.pixel {
            m.insert("pixel".into(), true.into());
        }
        if let Some(t) = &self.tools {
            m.insert("tools".into(), Value::Object(t.clone()));
        }
        if let Some(r) = &self.rail {
            m.insert("rail".into(), r.clone());
        }
        if let Some(w) = self.rail_width {
            m.insert("railWidth".into(), js::n(w));
        }
        if let Some(l) = &self.locks {
            m.insert("locks".into(), l.clone());
        }
        if let Some(l) = &self.menus {
            m.insert("menus".into(), l.clone());
        }
        Value::Object(m)
    }

    pub fn from_json(v: &Value) -> Workspace {
        Workspace {
            id: opt_str(v.get("id")).unwrap_or_default(),
            name: opt_str(v.get("name")).unwrap_or_default(),
            builtin: v.get("builtin") == Some(&Value::Bool(true)),
            about: opt_str(v.get("about")),
            layout: Layout::from_json(v.get("layout").unwrap_or(&Value::Null)),
            pixel: v.get("pixel") == Some(&Value::Bool(true)),
            tools: is_obj(v.get("tools")).cloned(),
            rail: v.get("rail").cloned(),
            rail_width: v.get("railWidth").and_then(Value::as_f64),
            locks: v.get("locks").cloned(),
            menus: v.get("menus").cloned(),
        }
    }
}

/// What a lock holds, tidied (`cleanLocks`): only the booleans for tools and panels. `only_locked` keeps just what is locked.
pub fn clean_locks(raw: Option<&Value>, only_locked: bool) -> Option<Value> {
    let r = is_obj(raw)?;
    let mut out = Map::new();
    for k in ["tools", "panels"] {
        if let Some(Value::Bool(b)) = r.get(k) {
            if !only_locked || *b {
                out.insert(k.into(), (*b).into());
            }
        }
    }
    if out.is_empty() { None } else { Some(Value::Object(out)) }
}

/// A saved or shared workspace made safe, or None when it isn't one.
pub fn sanitize_workspace(raw: &Value, ids: &mut IdGen) -> Option<Workspace> {
    let o = raw.as_object()?;
    let name = clean_name(o.get("name"), MAX_NAME);
    let id = match o.get("id") {
        Some(Value::String(s)) if is_workspace_id(s) => s.clone(),
        _ => String::new(),
    };
    if name.is_empty() || id.is_empty() {
        return None;
    }
    let mut layout = normalise_layout(o.get("layout").unwrap_or(&Value::Null), ids);
    // The arrangement used to live in the layout: an older save or file keeps it as this workspace's default.
    let rail = o.get("rail").and_then(|r| super::toolrail::arrange::sanitize_groups(r, true)).map(|g| super::toolrail::arrange::groups_to_value(&g)).or_else(|| layout.tools.groups.clone());
    layout.tools.groups = None;
    let rail_width = js::fin(o.get("railWidth")).map(js::round).and_then(|n| if n >= 20.0 && n <= RAIL_MAX { Some(n) } else if n > RAIL_MAX { Some(RAIL_MAX) } else { None });
    let locks = clean_locks(clean_locks(o.get("locks"), true).as_ref(), true);
    let menus = match o.get("menus") {
        Some(m @ Value::Object(x)) if !x.is_empty() => Some(m.clone()),
        _ => None,
    };
    let about = clean_name(o.get("about"), 140);
    let mut tools = Map::new();
    if let Some(t) = is_obj(o.get("tools")) {
        for k in ["vector", "pixel", "tilemap", "camera"] {
            if let Some(Value::Array(list)) = t.get(k) {
                let mut seen: Vec<&str> = Vec::new();
                for x in list {
                    if let Some(s) = is_id(Some(x)) {
                        if !seen.contains(&s) {
                            seen.push(s);
                        }
                    }
                }
                seen.truncate(80);
                tools.insert(k.into(), Value::Array(seen.into_iter().map(Value::from).collect()));
            }
        }
    }
    Some(Workspace {
        id,
        name,
        builtin: false,
        about: if about.is_empty() { None } else { Some(about) },
        layout,
        pixel: o.get("pixel") == Some(&Value::Bool(true)),
        tools: if tools.is_empty() { None } else { Some(tools) },
        rail,
        rail_width,
        locks,
        menus,
    })
}

/// The widest the tool rail can be (`RAIL_MAX` in `toolRailWidth.ts`).
pub const RAIL_MAX: f64 = 280.0;

/// The saved workspaces out of storage: bad ones dropped, repeated ids dropped, at most `MAX_SAVED`.
pub fn sanitize_workspaces(raw: &Value, ids: &mut IdGen) -> Vec<Workspace> {
    let mut out: Vec<Workspace> = Vec::new();
    if let Value::Array(a) = raw {
        for w in a {
            let Some(s) = sanitize_workspace(w, ids) else { continue };
            if out.iter().any(|x| x.id == s.id) {
                continue;
            }
            out.push(s);
        }
    }
    out.truncate(MAX_SAVED);
    out
}

// ---------------------------------------------------------------- stacked groups in a zone

pub fn even_shares(n: usize) -> Vec<f64> {
    vec![1.0 / n as f64; n]
}

/// Every group of a zone, first to last.
pub fn groups_of(z: &ZoneState) -> Vec<Group> {
    let mut v = vec![Group { tabs: z.tabs.clone(), active: z.active.clone() }];
    if let Some(m) = &z.more {
        v.extend(m.iter().cloned());
    }
    v
}

/// How many groups a zone has (an empty zone counts as one).
pub fn group_count(z: &ZoneState) -> usize {
    1 + z.more.as_ref().map_or(0, Vec::len)
}

/// Every tab in a zone, group by group.
pub fn zone_tabs(z: &ZoneState) -> Vec<String> {
    groups_of(z).into_iter().flat_map(|g| g.tabs).collect()
}

/// The share of the zone each group takes, adding up to 1.
pub fn shares_of(z: &ZoneState) -> Vec<f64> {
    let n = group_count(z);
    match &z.shares {
        Some(s) if s.len() == n && s.iter().all(|v| *v > 0.0) => s.clone(),
        _ => even_shares(n),
    }
}

/// Writes groups back into a zone. Empty groups go, so the zone never holds one; the rest take the room, in the same
/// proportions. One group left means a plain zone again.
pub fn set_groups(z: &mut ZoneState, groups: Vec<Group>, shares: &[f64]) {
    let count = groups.len();
    let mut keep: Vec<(Group, f64)> = groups.into_iter().enumerate().map(|(i, g)| (g, shares.get(i).copied().unwrap_or(1.0 / count as f64))).filter(|(g, _)| !g.tabs.is_empty()).collect();
    for (g, _) in keep.iter_mut() {
        if g.active.as_ref().is_none_or(|a| !g.tabs.contains(a)) {
            g.active = Some(g.tabs[0].clone());
        }
    }
    if keep.is_empty() {
        z.tabs = vec![];
        z.active = None;
        z.more = None;
        z.shares = None;
        return;
    }
    z.tabs = keep[0].0.tabs.clone();
    z.active = keep[0].0.active.clone();
    if keep.len() == 1 {
        z.more = None;
        z.shares = None;
        return;
    }
    let total: f64 = keep.iter().fold(0.0, |n, x| n + x.1);
    z.more = Some(keep[1..].iter().map(|x| x.0.clone()).collect());
    z.shares = Some(keep.iter().map(|x| x.1 / total).collect());
}

/// The group index a place or target names, kept within the groups the zone has (missing = the first).
fn group_index(z: &ZoneState, group: Option<usize>) -> usize {
    group.unwrap_or(0).min(group_count(z) - 1)
}

pub fn locate(l: &Layout, id: &str) -> Option<Place> {
    for z in ZONES {
        let gs = groups_of(&l[z]);
        if let Some(g) = gs.iter().position(|x| x.tabs.iter().any(|t| t == id)) {
            return Some(Place::Zone { zone: z, group: if g == 0 { None } else { Some(g) } });
        }
    }
    l.floats.iter().find(|f| f.tabs.iter().any(|t| t == id)).map(|f| Place::Float(f.id.clone()))
}

/// The front tab of a group in a zone.
pub fn active_of_group(l: &Layout, zone: Zone, group: Option<usize>) -> Option<String> {
    let z = &l[zone];
    groups_of(z).get(group_index(z, group)).and_then(|g| g.active.clone())
}

/// True when the panel is the front tab of its place and that place is open (a folded zone shows none).
pub fn is_front(l: &Layout, id: &str) -> bool {
    match locate(l, id) {
        None => false,
        Some(Place::Zone { zone, group }) => !l[zone].collapsed && active_of_group(l, zone, group).as_deref() == Some(id),
        Some(Place::Float(f)) => l.floats.iter().find(|x| x.id == f).is_some_and(|f| f.active.as_deref() == Some(id)),
    }
}

/// What fronting a panel would cover: the panel now in front of its place when that is something other than a Properties
/// section. None when nothing is lost.
pub fn covered_by(l: &Layout, id: &str, is_sect: &dyn Fn(&str) -> bool) -> Option<String> {
    let at = locate(l, id)?;
    let front = match at {
        Place::Zone { zone, group } => {
            if l[zone].collapsed {
                None
            } else {
                active_of_group(l, zone, group)
            }
        }
        Place::Float(f) => l.floats.iter().find(|x| x.id == f).and_then(|f| f.active.clone()),
    };
    front.filter(|f| f != id && !is_sect(f))
}

/// Drops the tabs `keep` says no to from every group of a zone, fixing each group's front tab. Empty groups go.
pub fn retain_tabs(z: &mut ZoneState, keep: &dyn Fn(&str) -> bool) {
    let sh = shares_of(z);
    let gs: Vec<Group> = groups_of(z).into_iter().map(|g| Group { tabs: g.tabs.into_iter().filter(|t| keep(t)).collect(), active: g.active }).collect();
    set_groups(z, gs, &sh);
}

pub fn is_placed(l: &Layout, id: &str) -> bool {
    locate(l, id).is_some()
}

/// Every panel that is on screen somewhere (in a zone or a window), hidden ones not counted.
pub fn placed_ids(l: &Layout) -> Vec<String> {
    let mut v: Vec<String> = ZONES.iter().flat_map(|z| zone_tabs(&l[*z])).collect();
    v.extend(l.floats.iter().flat_map(|f| f.tabs.iter().cloned()));
    v
}

/// The tabs of a zone group or window.
pub fn group_tabs(l: &Layout, at: &Place) -> Vec<String> {
    match at {
        Place::Zone { zone, group } => {
            let z = &l[*zone];
            groups_of(z).get(group_index(z, *group)).map(|g| g.tabs.clone()).unwrap_or_default()
        }
        Place::Float(f) => l.floats.iter().find(|x| &x.id == f).map(|f| f.tabs.clone()).unwrap_or_default(),
    }
}

/// What a panel is called: the name the person gave it, else its own title.
pub fn name_of(l: &Layout, id: &str, title: &str) -> String {
    l.names.as_ref().and_then(|n| n.get(id)).cloned().unwrap_or_else(|| title.to_string())
}

/// What a window is called: its own name, else its front panel (and "and n more" when there are several).
pub fn float_title(l: &Layout, f: &FloatWin, title_of: &dyn Fn(&str) -> String) -> String {
    if let Some(n) = &f.name {
        if !n.is_empty() {
            return n.clone();
        }
    }
    let first = f.active.clone().or_else(|| f.tabs.first().cloned()).unwrap_or_default();
    let front = name_of(l, &first, &title_of(&first));
    if f.tabs.len() > 1 { format!("{front} and {} more", f.tabs.len() - 1) } else { front }
}

// ---------------------------------------------------------------- moving

/// Takes the panel out of wherever it is (empty windows close). The layout comes back as a copy even when the panel wasn't placed.
fn take(l: &Layout, id: &str) -> (Layout, Option<Place>, i64) {
    let from = locate(l, id);
    let mut next = l.clone();
    let Some(from_at) = from.clone() else { return (next, None, -1) };
    let mut at: i64 = -1;
    let mut pull = |g: &mut Group| {
        let i = g.tabs.iter().position(|t| t == id).unwrap_or(0);
        at = i as i64;
        g.tabs.remove(i);
        // The tab beside it takes over when the front one leaves.
        if g.active.as_deref() == Some(id) {
            g.active = if g.tabs.is_empty() { None } else { Some(g.tabs[i.min(g.tabs.len() - 1)].clone()) };
        }
    };
    match &from_at {
        Place::Zone { zone, group } => {
            let sh = shares_of(&next[*zone]);
            let mut gs = groups_of(&next[*zone]);
            pull(&mut gs[group.unwrap_or(0)]);
            set_groups(&mut next[*zone], gs, &sh);
        }
        Place::Float(fid) => {
            let pos = next.floats.iter().position(|x| &x.id == fid).unwrap();
            let f = &mut next.floats[pos];
            let mut g = Group { tabs: std::mem::take(&mut f.tabs), active: f.active.take() };
            pull(&mut g);
            f.tabs = g.tabs;
            f.active = g.active;
            if let Some(b) = f.back.as_mut() {
                b.remove(id);
                if b.is_empty() {
                    f.back = None;
                }
            }
            if f.tabs.is_empty() {
                next.floats.remove(pos);
            }
        }
    }
    (next, from, at)
}

fn clamp_index(len: usize, index: Option<i64>) -> usize {
    match index {
        None => len,
        Some(i) => i.clamp(0, len as i64) as usize,
    }
}

fn insert_tab(tabs: &mut Vec<String>, active: &mut Option<String>, id: &str, index: Option<i64>) {
    let at = clamp_index(tabs.len(), index);
    tabs.insert(at, id.to_string());
    *active = Some(id.to_string());
}

/// A box for a new window with its top-left at (x, y), kept on screen when the screen size is known.
pub fn new_box(x: f64, y: f64, w: Option<f64>, h: Option<f64>, win: Option<(f64, f64)>) -> (f64, f64, f64, f64) {
    let w = FLOAT_MIN.0.max(js::round(w.unwrap_or(FLOAT_DEFAULT.0)));
    let h = FLOAT_MIN.1.max(js::round(h.unwrap_or(FLOAT_DEFAULT.1)));
    match win {
        Some(win) => clamp_box((x, y, w, h), win),
        None => (js::round(x), js::round(y), w, h),
    }
}

/// A window box kept inside the screen: never wider or taller than it, and at least a strip of the title bar reachable.
pub fn clamp_box(b: (f64, f64, f64, f64), win: (f64, f64)) -> (f64, f64, f64, f64) {
    let (x, y, bw, bh) = b;
    let w = FLOAT_MIN.0.max(js::round(bw).min(win.0));
    let h = FLOAT_MIN.1.max(js::round(bh).min(win.1));
    (0f64.max(js::round(x).min(win.0 - w.min(120.0))), 0f64.max(js::round(y).min(win.1 - 36.0)), w, h)
}

/// Puts panels into a zone's group (or a new group beside it), after they were taken out of wherever they were. `anchor` is a
/// tab that was in the target group before anything moved, so the group is still found when a group before it went away.
fn drop_in_zone(next: &mut Layout, zone: Zone, anchor: Option<&str>, index: Option<i64>, split: Option<Split>, ids: &[String], active: &str) {
    let z = &next[zone];
    let mut gs = groups_of(z);
    let mut sh = shares_of(z);
    let found = anchor.and_then(|a| gs.iter().position(|g| g.tabs.iter().any(|t| t == a)));
    let gi = found.unwrap_or(0);
    match split {
        Some(s) if gs.len() < MAX_GROUPS && !gs[gi].tabs.is_empty() => {
            let at = if s == Split::Before { gi } else { gi + 1 };
            gs.insert(at, Group { tabs: ids.to_vec(), active: Some(active.to_string()) });
            // The new group takes half of the room the one beside it had.
            let half = sh[gi] / 2.0;
            sh[gi] = half;
            sh.insert(at, half);
        }
        _ => {
            let g = &mut gs[gi];
            let at = clamp_index(g.tabs.len(), index);
            for (k, id) in ids.iter().enumerate() {
                g.tabs.insert(at + k, id.clone());
            }
            g.active = Some(active.to_string());
        }
    }
    set_groups(&mut next[zone], gs, &sh);
    next[zone].collapsed = false;
}

/// A tab of the group a drop names, other than the ones in `not`: what finds that group again after panels move.
fn anchor_of(l: &Layout, zone: Zone, group: Option<usize>, not: &[&str]) -> Option<String> {
    let z = &l[zone];
    groups_of(z).get(group_index(z, group)).and_then(|g| g.tabs.iter().find(|t| !not.contains(&t.as_str())).cloned())
}

/// Adds a window. Past the most windows there can be, the panel joins the front-most one instead.
fn with_new_float(mut next: Layout, f: FloatWin) -> Layout {
    if next.floats.len() >= MAX_FLOATS && !next.floats.is_empty() {
        let last = next.floats.last_mut().unwrap();
        let id = f.tabs[0].clone();
        insert_tab(&mut last.tabs, &mut last.active, &id, None);
        return next;
    }
    next.floats.push(f);
    next
}

/// The side, group and place a panel is leaving (or, from one window to another, the one it already remembered).
fn back_of(l: &Layout, id: &str, from: &Option<Place>, at: i64) -> Option<BackPlace> {
    match from {
        Some(Place::Zone { zone, group }) => Some(BackPlace { zone: *zone, group: group.filter(|g| *g > 0), index: Some(at.max(0) as usize) }),
        Some(Place::Float(f)) => l.floats.iter().find(|x| &x.id == f).and_then(|f| f.back.as_ref()).and_then(|b| b.get(id)).copied(),
        None => None,
    }
}

fn set_back(f: &mut FloatWin, id: &str, back: Option<BackPlace>) {
    if let Some(b) = back {
        f.back.get_or_insert_with(BTreeMap::new).insert(id.to_string(), b);
    }
}

fn to_front(next: &mut Layout, float_id: &str) {
    if let Some(p) = next.floats.iter().position(|x| x.id == float_id) {
        let f = next.floats.remove(p);
        next.floats.push(f);
    }
}

/// Moves a panel to a target and makes it the front tab there. Windows left empty close; a closed panel opens.
/// `None` means nothing changed (it was dropped on itself).
pub fn move_panel_to(l: &Layout, id: &str, to: &DropTarget, win: Option<(f64, f64)>, ids: &mut IdGen) -> Option<Layout> {
    let from = locate(l, id);
    // A zone drop names a group by position: find it by a tab that stays, since taking the panel out can remove a group.
    let anchor = match to {
        DropTarget::Zone { zone, group, .. } => anchor_of(l, *zone, *group, &[id]),
        _ => None,
    };
    if let DropTarget::Zone { zone, group, .. } = to {
        if anchor.is_none() {
            // The group holds nothing but this panel: dropping it on itself changes nothing (a folded zone opens).
            if let Some(Place::Zone { zone: fz, group: fg }) = &from {
                if fz == zone && fg.unwrap_or(0) == group_index(&l[*zone], *group) {
                    if !l[*zone].collapsed {
                        return None;
                    }
                    let mut open = l.clone();
                    open[*zone].collapsed = false;
                    return Some(open);
                }
            }
        }
    }
    let (mut next, _, at) = take(l, id);
    let mut index = match to {
        DropTarget::Zone { index, .. } | DropTarget::Float { index, .. } => *index,
        _ => None,
    };
    // Dropped in the group it came from: removing it shifted everything after it left by one.
    let same = match (&from, to) {
        (Some(Place::Zone { zone: fz, group: fg }), DropTarget::Zone { zone, group, .. }) => zone == fz && group_index(&l[*zone], *group) == fg.unwrap_or(0),
        (Some(Place::Float(ff)), DropTarget::Float { id: tf, .. }) => tf == ff,
        _ => false,
    };
    if same {
        if let Some(i) = index.as_mut() {
            if *i > at {
                *i -= 1;
            }
        }
    }
    next.hidden.retain(|x| x != id);
    if !next.known.iter().any(|k| k == id) {
        next.known.push(id.to_string());
    }
    match to {
        DropTarget::Zone { zone, split, .. } => {
            drop_in_zone(&mut next, *zone, anchor.as_deref(), index, *split, &[id.to_string()], id);
            Some(next)
        }
        DropTarget::Float { id: fid, .. } => {
            if let Some(p) = next.floats.iter().position(|x| &x.id == fid) {
                let back = back_of(l, id, &from, at);
                {
                    let f = &mut next.floats[p];
                    insert_tab(&mut f.tabs, &mut f.active, id, index);
                    set_back(f, id, back);
                }
                to_front(&mut next, fid);
                return Some(next);
            }
            // The window is gone (it only had this panel in it): give the panel a window of its own where it was.
            let old = l.floats.iter().find(|x| &x.id == fid);
            let back = back_of(l, id, &from, at);
            let (x, y, w, h) = match old {
                Some(o) => new_box(o.x, o.y, Some(o.w), Some(o.h), win),
                None => new_box(120.0, 120.0, None, None, win),
            };
            let mut f = FloatWin { id: fid.clone(), name: None, tabs: vec![id.to_string()], active: Some(id.to_string()), x, y, w, h, back: None };
            set_back(&mut f, id, back);
            Some(with_new_float(next, f))
        }
        DropTarget::NewFloat { x, y, w, h } => {
            let back = back_of(l, id, &from, at);
            let (bx, by, bw, bh) = new_box(*x, *y, *w, *h, win);
            let mut f = FloatWin { id: ids.float(), name: None, tabs: vec![id.to_string()], active: Some(id.to_string()), x: bx, y: by, w: bw, h: bh, back: None };
            set_back(&mut f, id, back);
            Some(with_new_float(next, f))
        }
    }
}

/// Puts a whole window's panels into a zone or another window (the window closes).
pub fn move_group_to(l: &Layout, float_id: &str, to: &DropTarget) -> Option<Layout> {
    let f = l.floats.iter().find(|x| x.id == float_id)?.clone();
    match to {
        DropTarget::NewFloat { .. } => return None,
        DropTarget::Float { id, .. } if id == float_id => return None,
        _ => {}
    }
    let mut next = l.clone();
    next.floats.retain(|x| x.id != float_id);
    match to {
        DropTarget::Zone { zone, index, group, split } => {
            let anchor = anchor_of(l, *zone, *group, &[]);
            let active = f.active.clone().unwrap_or_else(|| f.tabs[0].clone());
            drop_in_zone(&mut next, *zone, anchor.as_deref(), *index, *split, &f.tabs, &active);
            Some(next)
        }
        DropTarget::Float { id, index } => {
            let p = next.floats.iter().position(|x| &x.id == id)?;
            {
                let dest = &mut next.floats[p];
                let at = clamp_index(dest.tabs.len(), *index);
                for (k, t) in f.tabs.iter().enumerate() {
                    dest.tabs.insert(at + k, t.clone());
                }
                if let Some(b) = &f.back {
                    let d = dest.back.get_or_insert_with(BTreeMap::new);
                    for (k, v) in b {
                        d.insert(k.clone(), *v);
                    }
                }
                dest.active = f.active.clone().or_else(|| Some(f.tabs[0].clone()));
            }
            to_front(&mut next, id);
            Some(next)
        }
        DropTarget::NewFloat { .. } => None,
    }
}

/// A window closed by docking: its panels go back to the zones they were made for.
pub fn dock_float(l: &Layout, float_id: &str, home: &dyn Fn(&str) -> Zone) -> Option<Layout> {
    let f = l.floats.iter().find(|x| x.id == float_id)?.clone();
    let mut next = l.clone();
    next.floats.retain(|x| x.id != float_id);
    for id in &f.tabs {
        if let Some(b) = f.back.as_ref().and_then(|b| b.get(id)) {
            // It remembers where this panel came from: back to that side, group and place.
            let z = &next[b.zone];
            let group_active = groups_of(z).get(group_index(z, b.group)).and_then(|g| g.active.clone());
            let anchor = anchor_of(&next, b.zone, b.group, &[]);
            let active = if f.active.as_deref() == Some(id.as_str()) { id.clone() } else { group_active.unwrap_or_else(|| id.clone()) };
            drop_in_zone(&mut next, b.zone, anchor.as_deref(), b.index.map(|i| i as i64), None, std::slice::from_ref(id), &active);
            continue;
        }
        let zone = home(id);
        let z = &mut next[zone];
        z.tabs.push(id.clone());
        if f.active.as_deref() == Some(id.as_str()) || z.active.is_none() {
            z.active = Some(id.clone());
        }
        z.collapsed = false;
    }
    Some(next)
}

pub fn dock_all_floats(l: &Layout, home: &dyn Fn(&str) -> Zone) -> Layout {
    let mut acc = l.clone();
    for f in &l.floats {
        if let Some(n) = dock_float(&acc, &f.id, home) {
            acc = n;
        }
    }
    acc
}

/// A window closed with its panels: they go to the closed list and come back from the panel list.
pub fn close_float(l: &Layout, float_id: &str) -> Option<Layout> {
    let f = l.floats.iter().find(|x| x.id == float_id)?;
    let mut next = l.clone();
    next.floats.retain(|x| x.id != float_id);
    for id in &f.tabs {
        if !next.hidden.contains(id) {
            next.hidden.push(id.clone());
        }
    }
    Some(next)
}

/// Closes a panel (it stays in `known`, so it doesn't come back by itself).
pub fn close_panel(l: &Layout, id: &str) -> Option<Layout> {
    if locate(l, id).is_none() && l.hidden.iter().any(|h| h == id) {
        return None;
    }
    let (mut next, _, _) = take(l, id);
    if !next.hidden.iter().any(|h| h == id) {
        next.hidden.push(id.to_string());
    }
    Some(next)
}

fn set_group_active(z: &mut ZoneState, group: usize, id: &str) {
    if group == 0 {
        z.active = Some(id.to_string());
    } else if let Some(g) = z.more.as_mut().and_then(|m| m.get_mut(group - 1)) {
        g.active = Some(id.to_string());
    }
}

/// Makes a panel the front tab of its place, opens a folded zone, brings a window to the front. Not placed: nothing happens.
pub fn front_panel(l: &Layout, id: &str) -> Option<Layout> {
    let at = locate(l, id)?;
    let mut next = l.clone();
    match at {
        Place::Zone { zone, group } => {
            set_group_active(&mut next[zone], group.unwrap_or(0), id);
            next[zone].collapsed = false;
        }
        Place::Float(fid) => {
            if let Some(f) = next.floats.iter_mut().find(|x| x.id == fid) {
                f.active = Some(id.to_string());
            }
            to_front(&mut next, &fid);
        }
    }
    Some(next)
}

/// Brings a window to the front (cheap: only the order of the windows changes).
pub fn raise_float(l: &Layout, float_id: &str) -> Option<Layout> {
    let i = l.floats.iter().position(|f| f.id == float_id)?;
    if i == l.floats.len() - 1 {
        return None;
    }
    let mut next = l.clone();
    let f = next.floats.remove(i);
    next.floats.push(f);
    Some(next)
}

/// A window's box changed (moved or resized). Only the parts given change.
pub fn set_float_box(l: &Layout, float_id: &str, x: Option<f64>, y: Option<f64>, w: Option<f64>, h: Option<f64>) -> Layout {
    let mut next = l.clone();
    if let Some(f) = next.floats.iter_mut().find(|f| f.id == float_id) {
        if let Some(x) = x {
            f.x = x;
        }
        if let Some(y) = y {
            f.y = y;
        }
        if let Some(w) = w {
            f.w = w;
        }
        if let Some(h) = h {
            f.h = h;
        }
    }
    next
}

/// Moves the line between group `boundary` and the next so the first takes `first` of the zone (kept so neither gets too small).
pub fn split_groups_at(l: &Layout, zone: Zone, boundary: i64, first: f64) -> Option<Layout> {
    let z = &l[zone];
    let sh = shares_of(z);
    if boundary < 0 || boundary as usize >= sh.len().saturating_sub(1) {
        return None;
    }
    let b = boundary as usize;
    let pair = sh[b] + sh[b + 1];
    // Two groups that already share less than twice the least get half each at worst (never a group with nothing).
    let least = MIN_SHARE.min(pair / 2.0);
    let to = least.max((pair - least).min(first));
    if (to - sh[b]).abs() < 1e-6 && z.shares.is_some() {
        return None;
    }
    let mut next = l.clone();
    let mut out = sh.clone();
    out[b] = to;
    out[b + 1] = pair - to;
    next[zone].shares = Some(out);
    Some(next)
}

/// The first group's share of a zone once the line after it has been moved by `by` (a fraction of the zone).
pub fn nudge_split(l: &Layout, zone: Zone, boundary: i64, by: f64) -> Option<Layout> {
    let cur = if boundary < 0 { None } else { shares_of(&l[zone]).get(boundary as usize).copied() };
    split_groups_at(l, zone, boundary, cur.unwrap_or(0.0) + by)
}

/// The line between two groups goes back to even (the two share what they had between them).
pub fn even_split(l: &Layout, zone: Zone, boundary: i64) -> Option<Layout> {
    let sh = shares_of(&l[zone]);
    let at = |i: i64| if i < 0 { 0.0 } else { sh.get(i as usize).copied().unwrap_or(0.0) };
    split_groups_at(l, zone, boundary, (at(boundary) + at(boundary + 1)) / 2.0)
}

/// Two panels one over the other in a zone: `top` in a group of its own above the group `bottom` is the front tab of.
pub fn stack_panels(l: &Layout, top: &str, bottom: &str, zone: Zone, top_share: f64, ids: &mut IdGen) -> Option<Layout> {
    let was = locate(l, bottom);
    let first = match &was {
        Some(Place::Zone { zone: z, .. }) if *z == zone => front_panel(l, bottom),
        _ => move_panel_to(l, bottom, &DropTarget::zone(zone), None, ids),
    };
    let mut next = first.unwrap_or_else(|| l.clone());
    let Some(Place::Zone { group: at_group, .. }) = locate(&next, bottom) else { return Some(next) };
    next = move_panel_to(&next, top, &DropTarget::Zone { zone, index: None, group: Some(at_group.unwrap_or(0)), split: Some(Split::Before) }, None, ids).unwrap_or(next);
    let z = &next[zone];
    let gs = groups_of(z);
    let Some(gi) = gs.iter().position(|g| g.tabs.iter().any(|t| t == top)) else { return Some(next) };
    if gs[gi].tabs.len() > 1 || gi + 1 >= group_count(z) {
        return Some(next);
    }
    Some(split_groups_at(&next, zone, gi as i64, top_share).unwrap_or(next))
}

/// A group joined into the one before it (its tabs go on the end). Nothing happens for the first group.
pub fn join_group_up(l: &Layout, zone: Zone, group: i64) -> Option<Layout> {
    let z = &l[zone];
    if group < 1 || group as usize >= group_count(z) {
        return None;
    }
    let g = group as usize;
    let mut next = l.clone();
    let mut gs = groups_of(&next[zone]);
    let mut sh = shares_of(&next[zone]);
    let moved = std::mem::take(&mut gs[g].tabs);
    gs[g - 1].tabs.extend(moved);
    sh[g - 1] += sh[g];
    set_groups(&mut next[zone], gs, &sh);
    Some(next)
}

/// Every group of a zone made one (tabs in order).
pub fn join_all_groups(l: &Layout, zone: Zone) -> Option<Layout> {
    if group_count(&l[zone]) < 2 {
        return None;
    }
    let mut next = l.clone();
    let z = &mut next[zone];
    z.tabs = zone_tabs(z);
    z.more = None;
    z.shares = None;
    Some(next)
}

/// A window box changed by a step from the keyboard: bigger or smaller (top left stays put), never below the least or off the screen.
pub fn resize_box(b: (f64, f64, f64, f64), dw: f64, dh: f64, win: Option<(f64, f64)>) -> (f64, f64) {
    let max_w = win.map_or(f64::INFINITY, |w| FLOAT_MIN.0.max(w.0 - b.0.max(0.0)));
    let max_h = win.map_or(f64::INFINITY, |w| FLOAT_MIN.1.max(w.1 - b.1.max(0.0)));
    (js::round(FLOAT_MIN.0.max(max_w.min(b.2 + dw))), js::round(FLOAT_MIN.1.max(max_h.min(b.3 + dh))))
}

/// Names a panel (empty = back to its own title).
pub fn rename_panel_in(l: &Layout, id: &str, name: &str) -> Layout {
    let clean = clean_name_str(name, MAX_NAME);
    let mut next = l.clone();
    let mut names = next.names.take().unwrap_or_default();
    if clean.is_empty() {
        names.remove(id);
    } else {
        names.insert(id.to_string(), clean);
    }
    next.names = if names.is_empty() { None } else { Some(names) };
    next
}

/// Names a window (empty = it goes by its front panel).
pub fn rename_float_in(l: &Layout, float_id: &str, name: &str) -> Layout {
    let clean = clean_name_str(name, MAX_NAME);
    let mut next = l.clone();
    if let Some(f) = next.floats.iter_mut().find(|f| f.id == float_id) {
        f.name = if clean.is_empty() { None } else { Some(clean) };
    }
    next
}

/// The tool rail moved to a zone's edge or floated (at a position, when given).
pub fn place_tools_in(l: &Layout, place: ToolsPlace, at: Option<(f64, f64)>) -> Layout {
    // A side it sits on is the side it comes home to; floating leaves that as it was.
    let home = match place {
        ToolsPlace::Float => l.tools.home.or(match l.tools.place {
            ToolsPlace::Float => None,
            ToolsPlace::Zone(z) => Some(z),
        }),
        ToolsPlace::Zone(z) => Some(z),
    };
    let mut next = l.clone();
    next.tools.place = place;
    if let Some((x, y)) = at {
        next.tools.x = js::round(x);
        next.tools.y = js::round(y);
    }
    if home.is_some() {
        next.tools.home = home;
    }
    next
}

/// The side the tool rail goes back to: where it was last docked (the left when it has never been).
pub fn tools_home(l: &Layout) -> Zone {
    l.tools.home.unwrap_or(match l.tools.place {
        ToolsPlace::Float => Zone::Left,
        ToolsPlace::Zone(z) => z,
    })
}

/// Words for what letting go would do, for the chip that follows the pointer.
pub fn drop_words(t: Option<&DropTarget>, zone_name: &dyn Fn(Zone) -> String, float_name: &dyn Fn(&str) -> String) -> String {
    match t {
        None => String::new(),
        Some(DropTarget::NewFloat { .. }) => "new window".into(),
        Some(DropTarget::Zone { zone, .. }) => zone_name(*zone),
        Some(DropTarget::Float { id, .. }) => format!("into {}", float_name(id)),
    }
}
