//! A plugin package: a folder or zip with manifest.json and one script. This reads and checks it (`src/plugins/manifest.ts`), and holds
//! what was decided about a plugin (`Decision`) and the powers that need a yes of their own (`powers.ts`).

use std::io::{Read, Write};

use serde_json::{json, Map, Value};

use crate::events::EVENT_NAMES;
use crate::js::{self, string_of, text};
use crate::options::sanitize_options;

/// The newest plugin API this Frameling knows. Version 1 plugins keep working unchanged.
pub const PLUGIN_API_VERSION: u32 = 2;

/// What a plugin may ask for. Commands and short messages need nothing. The last five are version 2 only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Permission {
    DocumentRead,
    DocumentEdit,
    Export,
    Panels,
    Network,
    Tools,
    Canvas,
    Shapes,
    FilesRead,
    App,
}

use Permission::*;

pub const ALL_PERMISSIONS: [Permission; 10] = [DocumentRead, DocumentEdit, Export, Panels, Network, Tools, Canvas, Shapes, FilesRead, App];
/// Only a version 2 manifest may ask for these.
pub const V2_PERMISSIONS: [Permission; 5] = [Tools, Canvas, Shapes, FilesRead, App];
/// The powers a version 2 plugin must be allowed one by one. Each one is off until the person turns it on, and a plugin that was refused
/// keeps running with that part switched off. (The internet is the same kind of switch, for any version.)
pub const ELEVATED: [Permission; 5] = [DocumentEdit, Tools, Canvas, Shapes, App];

impl Permission {
    pub fn as_str(self) -> &'static str {
        match self {
            DocumentRead => "document.read",
            DocumentEdit => "document.edit",
            Export => "export",
            Panels => "panels",
            Network => "network",
            Tools => "tools",
            Canvas => "canvas",
            Shapes => "shapes",
            FilesRead => "files.read",
            App => "app",
        }
    }

    pub fn from_name(s: &str) -> Option<Permission> {
        ALL_PERMISSIONS.iter().copied().find(|p| p.as_str() == s)
    }

    /// The name people see.
    pub fn label(self) -> &'static str {
        match self {
            DocumentRead => "See your drawing",
            DocumentEdit => "Change your drawing",
            Export => "Add a way to export",
            Panels => "Show a panel",
            Network => "Use the internet",
            Tools => "Add its own tools",
            Canvas => "Draw on the canvas",
            Shapes => "Add its own kinds of shape",
            FilesRead => "Read a file you pick",
            App => "Run Frameling commands",
        }
    }

    /// What it means, in a sentence.
    pub fn detail(self) -> &'static str {
        match self {
            DocumentRead => "Read the open drawing: its layers, frames, shapes and pixels.",
            DocumentEdit => "Change the open drawing. Every change is one step you can undo.",
            Export => "Turn your frames into files, when you choose to export with it.",
            Panels => "Add a panel with buttons, sliders and text (no web pages).",
            Network => "Send and receive data over the internet. Only allow this if you trust where it comes from.",
            Tools => "Put new tools in your toolbox. A tool sees where you click and drag on the canvas while it is chosen.",
            Canvas => "Show lines, shapes and text on top of your canvas. They are only a guide on screen and never end up in your files.",
            Shapes => "Add new kinds of shape to your drawing. They are saved as ordinary shapes, so the file still opens without the plugin.",
            FilesRead => "Ask you to pick a file, then read just that file. It can never look at your other files.",
            App => "Press Frameling's own commands for you (flip, group, duplicate and so on) and pick layers, frames and shapes. It can never open or save files, or touch your accounts.",
        }
    }

    /// What it could do in the wrong hands, in words anyone can follow (only for the powers that need a yes of their own, and the internet).
    pub fn risk(self) -> Option<&'static str> {
        match self {
            DocumentEdit => Some("It can change, move or delete anything in your drawing. You can undo each change, but a faulty plugin could spoil a lot of work. Save a copy first."),
            Tools => Some("While one of its tools is picked it sees every click and drag on your canvas. It can change your drawing too, if you allowed that."),
            Canvas => Some("It can put marks on top of your canvas, so a careless or dishonest plugin could cover or mislead what you see. The marks never end up in your files."),
            Shapes => Some("It can add its own shapes to your drawing, as many as it likes. They are ordinary shapes you can undo or delete."),
            App => Some("It can press almost any of Frameling's own commands, as fast as it likes: delete layers, clear frames, change settings. Each run is one step you can undo, but save a copy first. It can never open or save files, or reach your accounts."),
            Network => Some("It can send what it can see to the sites it listed. Only allow this if you trust where it comes from."),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PluginManifest {
    /// Lower case letters, numbers and dashes. Stays the same across versions.
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    /// The script, a path inside the package (default main.js).
    pub main: String,
    pub permissions: Vec<Permission>,
    /// With the network permission: the https sites it talks to (origins, like https://api.example.com).
    pub network: Vec<String>,
    pub api_version: u32,
    /// Version 2: the events it wants to hear about (it hears nothing it did not list).
    pub events: Vec<String>,
    /// Version 2: the options each of its exporters shows in the Export dialog, by exporter id.
    pub exporter_options: Vec<(String, Vec<Value>)>,
}

impl PluginManifest {
    pub fn has(&self, p: Permission) -> bool {
        self.permissions.contains(&p)
    }

    pub fn exporter_options_of(&self, id: &str) -> Option<&Vec<Value>> {
        self.exporter_options.iter().find(|(k, _)| k == id).map(|(_, v)| v)
    }

    /// The manifest as the checks leave it (what the golden compares).
    pub fn to_json(&self) -> Value {
        let mut eo = Map::new();
        for (k, v) in &self.exporter_options {
            eo.insert(k.clone(), Value::Array(v.clone()));
        }
        json!({
            "id": self.id, "name": self.name, "version": self.version, "description": self.description, "author": self.author, "main": self.main,
            "permissions": self.permissions.iter().map(|p| p.as_str()).collect::<Vec<_>>(), "network": self.network, "apiVersion": self.api_version,
            "events": self.events, "exporterOptions": Value::Object(eo),
        })
    }
}

#[derive(Clone, Debug)]
pub struct PluginPackage {
    pub manifest: PluginManifest,
    pub code: String,
    /// Where it was picked from on this computer (the .zip's or folder's path), when known. Not kept in the stored copy.
    pub source: Option<String>,
}

/// A plain-words problem with a package.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginProblem(pub String);

impl std::fmt::Display for PluginProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for PluginProblem {}

fn problem<T>(s: impl Into<String>) -> Result<T, PluginProblem> {
    Err(PluginProblem(s.into()))
}

const MAX_PACKAGE: u64 = 8 * 1024 * 1024;
const MAX_CODE: usize = 2 * 1024 * 1024;

/// An https origin, cleaned (https://a.example.com:8443), or None. Plain http is never allowed. (What `new URL(v).origin` makes of it.)
pub fn clean_origin(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    let s = js::trim(s);
    let (scheme, rest) = s.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let rest = rest.strip_prefix("//")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.contains('@') || authority.contains('\\') {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => (h, Some(p.parse::<u32>().ok()?)),
        Some((_, p)) if p.is_empty() => (authority.trim_end_matches(':'), None),
        Some(_) => return None,
        None => (authority, None),
    };
    let host = host.to_ascii_lowercase();
    if host.is_empty() || host.contains('*') {
        return None;
    }
    if !host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.') {
        return None;
    }
    if let Some(p) = port {
        if p > 65535 {
            return None;
        }
        if p != 443 {
            return Some(format!("https://{host}:{p}"));
        }
    }
    Some(format!("https://{host}"))
}

/// Checks a manifest and fills in what's missing. Fails in plain words.
pub fn parse_manifest(raw: &Value) -> Result<PluginManifest, PluginProblem> {
    let Some(m) = raw.as_object() else { return problem("The plugin's manifest.json isn't readable.") };
    let id = text(m.get("id"), 60).to_lowercase();
    if !valid_plugin_id(&id) {
        return problem("The plugin needs an id made of lower case letters, numbers and dashes (3 to 60 long).");
    }
    // Names that are already on every plain object: a plugin may not use them as an id.
    if id == "constructor" || id == "prototype" {
        return problem("That id is reserved. Pick another id for the plugin.");
    }
    let name = text(m.get("name"), 60);
    if name.is_empty() {
        return problem("The plugin needs a name.");
    }
    let version = text(m.get("version"), 20);
    let version = if version.is_empty() { "0.0.0".to_string() } else { version };
    // A manifest that does not say is version 1: it was written before version 2 existed.
    let api_wanted = match m.get("apiVersion").and_then(Value::as_f64) {
        Some(x) if x.fract() == 0.0 && x >= 1.0 => x,
        _ => 1.0,
    };
    let api_version = api_wanted.min(1e6) as u32;
    if api_wanted > PLUGIN_API_VERSION as f64 {
        return problem(format!("\"{name}\" needs a newer Frameling. Update Frameling and try again."));
    }
    let mut permissions: Vec<Permission> = Vec::new();
    if let Some(Value::Array(perms)) = m.get("permissions") {
        for raw in perms {
            // Version 2 spells "change the drawing" as `document.write`: the same power as `document.edit`.
            let p = match raw {
                Value::String(s) if api_version >= 2 && s == "document.write" => Some("document.edit".to_string()),
                Value::String(s) => Some(s.clone()),
                _ => None,
            };
            let Some(perm) = p.as_deref().and_then(Permission::from_name) else {
                return problem(format!("\"{name}\" asks for a permission Frameling doesn't know (\"{}\").", js::slice(&string_of(raw), 40)));
            };
            if api_version < 2 && V2_PERMISSIONS.contains(&perm) {
                return problem(format!("\"{name}\" asks to {}, which needs \"apiVersion\": 2 in its manifest.", perm.label().to_lowercase()));
            }
            if !permissions.contains(&perm) {
                permissions.push(perm);
            }
        }
    }
    let mut network: Vec<String> = Vec::new();
    if permissions.contains(&Network) {
        if let Some(Value::Array(os)) = m.get("network") {
            for o in os {
                let Some(c) = clean_origin(o) else {
                    return problem(format!("\"{name}\" lists a site that isn't a plain https address (\"{}\").", js::slice(&string_of(o), 60)));
                };
                if !network.contains(&c) {
                    network.push(c);
                }
            }
        }
        if network.is_empty() {
            return problem(format!("\"{name}\" asks for the internet but doesn't say which sites. List them under \"network\"."));
        }
    }
    let main = text(m.get("main"), 120);
    let main = if main.is_empty() { "main.js".to_string() } else { main };
    if !valid_main(&main) || main.contains("..") {
        return problem("The plugin's \"main\" must be a .js file inside the package.");
    }
    let mut events: Vec<String> = Vec::new();
    let empty_list = matches!(m.get("events"), Some(Value::Array(a)) if a.is_empty());
    if m.get("events").is_some() && !empty_list {
        if api_version < 2 {
            return problem(format!("\"{name}\" lists events, which needs \"apiVersion\": 2 in its manifest."));
        }
        if let Some(Value::Array(es)) = m.get("events") {
            for e in es {
                let Some(s) = e.as_str().filter(|s| EVENT_NAMES.contains(s)) else {
                    return problem(format!("\"{name}\" asks to hear about an event Frameling doesn't have (\"{}\").", js::slice(&string_of(e), 40)));
                };
                if !events.iter().any(|x| x == s) {
                    events.push(s.to_string());
                }
            }
        }
    }
    let mut exporter_options: Vec<(String, Vec<Value>)> = Vec::new();
    let empty_obj = matches!(m.get("exporters"), Some(Value::Object(o)) if o.is_empty());
    if m.get("exporters").is_some() && !empty_obj {
        if api_version < 2 {
            return problem(format!("\"{name}\" describes export options, which needs \"apiVersion\": 2 in its manifest."));
        }
        let Some(Value::Object(ex)) = m.get("exporters") else { return problem(format!("\"{name}\" has \"exporters\" that isn't readable.")) };
        for (eid, def) in ex.iter().take(10) {
            if !js::is_id(eid) || !def.is_object() {
                continue;
            }
            let opts = sanitize_options(def.get("options"));
            if !opts.is_empty() {
                exporter_options.push((eid.clone(), opts));
            }
        }
    }
    Ok(PluginManifest { id, name, version, description: text(m.get("description"), 300), author: text(m.get("author"), 80), main, permissions, network, api_version, events, exporter_options })
}

/// `^[a-z0-9][a-z0-9-]{1,58}[a-z0-9]$`
pub fn valid_plugin_id(id: &str) -> bool {
    let b = id.as_bytes();
    (3..=60).contains(&b.len())
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && b[0] != b'-'
        && b[b.len() - 1] != b'-'
}

/// `^[A-Za-z0-9_./-]+\.js$`
fn valid_main(s: &str) -> bool {
    s.len() > 3 && s.ends_with(".js") && s[..s.len() - 3].bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'/' | b'-')) && !s.is_empty()
}

pub type Files = Vec<(String, Vec<u8>)>;

/// Drops one shared top folder (zips made by "compress folder" wrap everything in one).
fn strip_top(files: Files) -> Files {
    let names: Vec<&String> = files.iter().map(|(n, _)| n).filter(|n| !n.ends_with('/')).collect();
    if names.iter().any(|n| n.as_str() == "manifest.json") {
        return files;
    }
    let mut tops: Vec<&str> = names.iter().map(|n| n.split('/').next().unwrap_or("")).collect();
    tops.sort_unstable();
    tops.dedup();
    if tops.len() != 1 {
        return files;
    }
    let top = format!("{}/", tops[0]);
    if !names.iter().all(|n| n.starts_with(&top)) {
        return files;
    }
    files.iter().filter(|(n, _)| !n.ends_with('/')).map(|(n, b)| (n[top.len()..].to_string(), b.clone())).collect()
}

/// Reads a package from its files (a folder's, or a zip's).
pub fn read_plugin_files(input: Files) -> Result<PluginPackage, PluginProblem> {
    let files = strip_top(input);
    let get = |n: &str| files.iter().find(|(k, _)| k == n).map(|(_, b)| b);
    let Some(mbytes) = get("manifest.json") else { return problem("That isn't a Frameling plugin: there's no manifest.json in it.") };
    let raw: Value = match serde_json::from_slice(strip_bom(mbytes)) {
        Ok(v) => v,
        Err(_) => return problem("The plugin's manifest.json isn't readable."),
    };
    let manifest = parse_manifest(&raw)?;
    let Some(script) = get(&manifest.main) else { return problem(format!("\"{}\" is missing its script ({}).", manifest.name, manifest.main)) };
    if script.len() > MAX_CODE {
        return problem(format!("\"{}\" is too big. A plugin script can be up to 2 MB.", manifest.name));
    }
    Ok(PluginPackage { manifest, code: String::from_utf8_lossy(strip_bom(script)).into_owned(), source: None })
}

fn strip_bom(b: &[u8]) -> &[u8] {
    b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b)
}

/// Reads a zipped package.
pub fn read_plugin_zip(bytes: &[u8]) -> Result<PluginPackage, PluginProblem> {
    let not_a_plugin = || PluginProblem("That file isn't a Frameling plugin (it should be a .zip with manifest.json inside).".into());
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| not_a_plugin())?;
    let mut total = 0u64;
    let mut entries: Files = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|_| not_a_plugin())?;
        total += f.size();
        if total > MAX_PACKAGE {
            return problem("That plugin is too big to install.");
        }
        let name = f.name().map(|n| n.into_owned()).unwrap_or_default();
        if name.ends_with('/') || !(name.ends_with(".json") || name.ends_with(".js")) {
            continue;
        }
        let mut data = Vec::new();
        f.by_ref().take(MAX_PACKAGE + 1).read_to_end(&mut data).map_err(|_| not_a_plugin())?;
        entries.push((name, data));
    }
    read_plugin_files(entries)
}

/// The package as Frameling keeps it: a small zip with the manifest and the script.
pub fn pack_plugin(pkg: &PluginPackage) -> Vec<u8> {
    let m = &pkg.manifest;
    // What it never said stays out of the stored copy, so a version 1 manifest is stored as it was written.
    let mut o = Map::new();
    o.insert("id".into(), json!(m.id));
    o.insert("name".into(), json!(m.name));
    o.insert("version".into(), json!(m.version));
    o.insert("description".into(), json!(m.description));
    o.insert("author".into(), json!(m.author));
    o.insert("main".into(), json!(m.main));
    o.insert("permissions".into(), json!(m.permissions.iter().map(|p| p.as_str()).collect::<Vec<_>>()));
    o.insert("network".into(), json!(m.network));
    o.insert("apiVersion".into(), json!(m.api_version));
    if !m.events.is_empty() {
        o.insert("events".into(), json!(m.events));
    }
    if !m.exporter_options.is_empty() {
        let mut ex = Map::new();
        for (k, v) in &m.exporter_options {
            ex.insert(k.clone(), json!({ "options": v }));
        }
        o.insert("exporters".into(), Value::Object(ex));
    }
    let manifest = serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default();
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let _ = w.start_file("manifest.json", opts);
        let _ = w.write_all(manifest.as_bytes());
        let _ = w.start_file(m.main.clone(), opts);
        let _ = w.write_all(pkg.code.as_bytes());
        let _ = w.finish();
    }
    buf.into_inner()
}

/// What was decided about a plugin: what it may do now, and everything it was asked about (so a denied power is not asked again).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decision {
    pub permissions: Vec<Permission>,
    pub network: Vec<String>,
    /// Everything the manifest listed at the time (None in what was saved before version 2: the allowed ones count).
    pub asked: Option<Vec<Permission>>,
    pub asked_network: Option<Vec<String>>,
}

/// The manifest asks for nothing the person has not already been asked about (an update that needs no new approval).
pub fn same_permissions(m: &PluginManifest, approved: &Decision) -> bool {
    let asked = approved.asked.as_ref().unwrap_or(&approved.permissions);
    let asked_net = approved.asked_network.as_ref().unwrap_or(&approved.network);
    m.permissions.iter().all(|p| asked.contains(p)) && m.network.iter().all(|o| asked_net.contains(o))
}

// ---------------------------------------------------------------- powers.ts

/// The powers in this manifest that need a yes of their own. A version 1 plugin has none (it is told what it asks, as before).
pub fn elevated_in(m: &PluginManifest) -> Vec<Permission> {
    if m.api_version >= 2 { ELEVATED.iter().copied().filter(|p| m.has(*p)).collect() } else { Vec::new() }
}

/// True when the manifest has anything to stop and ask about: a power of its own, or the internet.
pub fn needs_choices(m: &PluginManifest) -> bool {
    !elevated_in(m).is_empty() || m.has(Network)
}

/// What the person decided, as a Decision: the powers that were not elevated are always on, the rest as chosen.
pub fn decide(m: &PluginManifest, chosen: &[Permission], internet: bool) -> Decision {
    let elevated = elevated_in(m);
    let permissions = m.permissions.iter().copied().filter(|p| if *p == Network { internet } else if elevated.contains(p) { chosen.contains(p) } else { true }).collect();
    Decision { permissions, network: if internet { m.network.clone() } else { Vec::new() }, asked: Some(m.permissions.clone()), asked_network: Some(m.network.clone()) }
}

/// The powers it asked for that are not on now (so Preferences can offer to turn them on).
pub fn off(m: &PluginManifest, granted: &[Permission]) -> Vec<Permission> {
    m.permissions.iter().copied().filter(|p| !granted.contains(p)).collect()
}
