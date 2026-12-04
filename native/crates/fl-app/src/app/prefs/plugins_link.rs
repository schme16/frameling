//! What the Plugins and Features pages show and ask for. The page draws `rows`; what the person did is left in `acts` for the app to do (the page
//! never touches a plugin itself). The app fills the rows each frame (`app/plugins/`).

use fl_plugins::manifest::Permission;

/// One plugin, as the page shows it.
#[derive(Clone, Debug)]
pub struct PluginRow {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub enabled: bool,
    /// `Starting`, `On`, `Problem` or `Off`.
    pub status: &'static str,
    pub problem: Option<String>,
    /// Every power it asked for: the power, whether it is allowed now, and whether it needs a yes of its own (a switch).
    pub powers: Vec<(Permission, bool, bool)>,
    /// The sites it may reach, when it may use the internet.
    pub sites: Vec<String>,
    pub granted_for: Option<String>,
    /// How it is doing (memory and speed), when measuring is on.
    pub diag: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PluginAct {
    Enable(String, bool),
    Power(String, Permission, bool),
    Remove(String),
    Install,
    InstallFolder,
    ShowFolder,
    Help,
}

/// One switchable feature, as the page shows it.
#[derive(Clone, Debug)]
pub struct FeatureRow {
    pub id: String,
    pub name: String,
    pub about: String,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FeatureAct {
    Set(String, bool),
    AllOn,
    Help,
}

/// What the Plugins page's Remote door rows do. The app does them (they are the same as the door's own window does).
#[derive(Clone, Debug, PartialEq)]
pub enum DoorAct {
    Switch(bool),
    CopyAddress,
    /// Show the key for a few seconds, or hide it again.
    ToggleKey,
    CopyKey,
    /// Make a new key (the door's window asks first).
    Roll,
    /// The port box changed.
    Port(String),
    UsePort,
    Help,
}

/// One line of what the door has done.
#[derive(Clone, Debug)]
pub struct DoorLine {
    pub at: String,
    pub what: String,
    pub note: Option<String>,
    /// `done`, `refused` or `failed`.
    pub outcome: &'static str,
}

/// What the Remote door rows show, filled by the app each frame from the door itself.
#[derive(Clone, Debug, Default)]
pub struct DoorLink {
    pub running: bool,
    pub moved: bool,
    pub port: u16,
    pub address: String,
    /// `port-busy` or `failed`, when it could not open.
    pub problem: Option<&'static str>,
    pub port_text: String,
    /// The key, only while it is being shown.
    pub key: Option<String>,
    /// Stream-safe mode is on, so the key stays hidden.
    pub safe: bool,
    pub log: Vec<DoorLine>,
}

#[derive(Default)]
pub struct PluginsLink {
    pub door: DoorLink,
    pub door_acts: Vec<DoorAct>,
    pub rows: Vec<PluginRow>,
    pub acts: Vec<PluginAct>,
    pub features: Vec<FeatureRow>,
    pub feature_acts: Vec<FeatureAct>,
    /// A feature that could not be turned off, and why (shown once).
    pub feature_said: Option<String>,
}
