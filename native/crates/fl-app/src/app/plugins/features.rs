//! The feature switches (Preferences > Features): which optional parts of Frameling are on, remembered in `features.json`. Turning one off takes its
//! commands, panels and tools out of the registry (so they leave the palette, the menus and the rails) and keeps them to put back when it comes on.
//! The rules are `fl_plugins::features`, held to goldens from today's TypeScript.

use std::collections::HashMap;

use fl_doc::registry::{Command, PanelDef, Tool};
use fl_plugins::features::{FeatureDef, Features};
use serde_json::Value;

use crate::app::prefs::plugins_link::{FeatureAct, FeatureRow, PluginsLink};
use crate::app::shell::Shell;

static GOLDEN: &str = include_str!("../../../../../goldens/plugins/features.json");

pub struct FeatureHost {
    pub features: Features,
    /// What was taken out when a feature went off: kept as data, to put back.
    stash: HashMap<String, (Vec<Value>, Vec<Value>, Vec<Value>)>,
    started: bool,
}

fn file() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("features.json"))
}

impl FeatureHost {
    pub fn new() -> FeatureHost {
        let g: Value = serde_json::from_str(GOLDEN).unwrap_or(Value::Null);
        let list = g["list"].as_array().map(|a| a.iter().map(FeatureDef::from_json).collect()).unwrap_or_default();
        FeatureHost { features: Features::new(list), stash: HashMap::new(), started: false }
    }

    fn save(&self) {
        if let Some(p) = file() {
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(std::path::Path::new(".")));
            let _ = crate::app::shell::prefs::write_atomic(&p, serde_json::to_string(&self.features.off_ids()).unwrap_or_default().as_bytes());
        }
    }

    fn apply(&mut self, shell: &mut Shell, id: &str, on: bool) {
        let Some(def) = self.features.list.iter().find(|f| f.id == id).cloned() else { return };
        if on {
            let Some((cmds, panels, tools)) = self.stash.remove(id) else { return };
            for c in cmds.iter().filter_map(Command::from_json) {
                shell.registry.register_command(c);
            }
            for p in panels.iter().filter_map(PanelDef::from_json) {
                shell.registry.register_panel(p);
            }
            for t in tools.iter().filter_map(Tool::from_json) {
                shell.registry.register_tool(t);
            }
        } else {
            let cmds: Vec<Value> = def.commands.iter().filter_map(|c| shell.registry.get_command(c).map(|x| x.to_json())).collect();
            let panels: Vec<Value> = def.panels.iter().filter_map(|c| shell.registry.get_panel(c).map(|x| x.to_json())).collect();
            let tools: Vec<Value> = def.tools.iter().filter_map(|c| shell.registry.get_tool(c).map(|x| x.to_json())).collect();
            for c in &def.commands {
                shell.registry.unregister_command(c);
            }
            for c in &def.panels {
                shell.registry.unregister_panel(c);
            }
            for c in &def.tools {
                shell.registry.unregister_tool(c);
            }
            self.stash.insert(id.to_string(), (cmds, panels, tools));
        }
    }

    /// Once a frame: reads what the Features page did, and shows it what is on.
    pub fn frame(&mut self, shell: &mut Shell) {
        if !self.started {
            self.started = true;
            let off: Vec<String> = file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            // Requires first: a feature that needs another goes off before it does (the saved list is in the order they were turned off).
            for id in off {
                if let Ok(changed) = self.features.set_on(&id, false) {
                    for c in changed {
                        self.apply(shell, &c, false);
                    }
                }
            }
        }
        let acts: Vec<FeatureAct> = std::mem::take(&mut shell.plugins_link.borrow_mut().feature_acts);
        for a in acts {
            let (res, on) = match a {
                FeatureAct::Set(id, on) => (self.features.set_on(&id, on), on),
                FeatureAct::AllOn => (Ok(self.features.all_on()), true),
                FeatureAct::Help => {
                    shell.request("help.contents");
                    continue;
                }
            };
            match res {
                Ok(changed) => {
                    for c in changed {
                        self.apply(shell, &c, on);
                    }
                    self.save();
                    shell.plugins_link.borrow_mut().feature_said = None;
                }
                Err(why) => shell.plugins_link.borrow_mut().feature_said = Some(why),
            }
        }
        let rows: Vec<FeatureRow> = self.features.list.iter().map(|f| FeatureRow { id: f.id.clone(), name: f.name.clone(), about: f.about.clone(), on: self.features.is_on(&f.id) }).collect();
        let mut link: std::cell::RefMut<PluginsLink> = shell.plugins_link.borrow_mut();
        link.features = rows;
    }
}
