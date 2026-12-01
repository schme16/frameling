//! Preferences > Plugins (`src/plugins/PluginsPage.tsx`) and Preferences > Features (`src/features/FeaturesPage.tsx`): what is installed, what each
//! may do, on and off, remove, and install new ones; and the optional parts of Frameling, each with a switch.

use super::page::PageCx;
use super::plugins_link::{FeatureAct, PluginAct, PluginsLink};
use super::widgets::{Btn, Change, Control};

pub fn show(pc: &mut PageCx, link: &mut PluginsLink) {
    pc.title("Plugins");
    pc.intro("Plugins add commands, ways to export, panels and, if you allow it, tools, shapes and guides on your canvas. Each one runs in its own sandbox, away from your files, and can only do what you allowed. Each power has its own switch below.");
    pc.group("What a plugin may do");
    pc.intro("Each plugin gets only the permissions you allow.");
    if pc.button("plugins.install", "Install from file...", Some("Install from file")) {
        link.acts.push(PluginAct::Install);
    }
    if pc.button("plugins.folder", "Install from folder...", Some("Install from folder")) {
        link.acts.push(PluginAct::InstallFolder);
    }
    if pc.button("plugins.show", "Show plugins folder", None) {
        link.acts.push(PluginAct::ShowFolder);
    }
    if pc.button("plugins.help", "How plugins work", None) {
        link.acts.push(PluginAct::Help);
    }
    if link.rows.is_empty() {
        pc.group("No plugins yet");
        pc.intro("No plugins yet. A plugin is a .zip file with a manifest.json and one script inside. Pick \"Install from file...\" to add one.");
    }
    let rows = link.rows.clone();
    for p in &rows {
        pc.group(&format!("{}  {}", p.name, p.version));
        let mut words = String::new();
        if !p.description.is_empty() {
            words.push_str(&p.description);
        }
        if !p.author.is_empty() {
            if !words.is_empty() {
                words.push(' ');
            }
            words.push_str(&format!("By {}.", p.author));
        }
        let label = if p.enabled { format!("{} is {}", p.name, p.status.to_lowercase()) } else { format!("{} is off", p.name) };
        if let Some(Change::Switch(on)) = pc.row(&format!("plugin.{}.on", p.id), &label, Some(&words), Some(Control::Switch { on: p.enabled }), None) {
            link.acts.push(PluginAct::Enable(p.id.clone(), on));
        }
        let plain: Vec<&str> = p.powers.iter().filter(|(perm, _, switch)| !*switch && *perm != fl_plugins::manifest::Permission::Network).map(|(perm, _, _)| perm.label()).collect();
        if plain.is_empty() && p.powers.is_empty() {
            pc.row(&format!("plugin.{}.none", p.id), "Commands only", Some("It asked for nothing beyond adding commands."), None, None);
        } else if !plain.is_empty() {
            let denied: Vec<&str> = p.powers.iter().filter(|(perm, ok, switch)| !*switch && !*ok && *perm != fl_plugins::manifest::Permission::Network).map(|(perm, _, _)| perm.label()).collect();
            let mut said = plain.join(", ");
            if !denied.is_empty() {
                said.push_str(&format!(". Not allowed: {}", denied.join(", ")));
            }
            pc.row(&format!("plugin.{}.may", p.id), "What it may do", Some(&said), None, None);
        }
        for (perm, allowed, switch) in &p.powers {
            if !*switch && *perm != fl_plugins::manifest::Permission::Network {
                continue;
            }
            let hint = if *perm == fl_plugins::manifest::Permission::Network {
                if *allowed { format!("Allowed: {}", p.sites.join(", ")) } else { "Off".to_string() }
            } else if *allowed {
                "Allowed".to_string()
            } else {
                "Off: the parts that need it do not run".to_string()
            };
            if let Some(Change::Switch(on)) = pc.row(&format!("plugin.{}.power.{}", p.id, perm.as_str()), &format!("{}: {}", p.name, perm.label()), Some(&hint), Some(Control::Switch { on: *allowed }), None) {
                link.acts.push(PluginAct::Power(p.id.clone(), *perm, on));
            }
        }
        if let Some(v) = &p.granted_for {
            if p.powers.iter().any(|(_, _, s)| *s) {
                pc.row(&format!("plugin.{}.for", p.id), &format!("Allowed for version {v}"), Some("A newer version that asks for more will ask again."), None, None);
            }
        }
        if let Some(d) = &p.diag {
            pc.row(&format!("plugin.{}.diag", p.id), "How it is doing", Some(d), None, None);
        }
        if let Some(problem) = &p.problem {
            pc.row(&format!("plugin.{}.problem", p.id), "Something went wrong", Some(problem), None, None);
        }
        if let Some(Change::Button(_)) = pc.row(&format!("plugin.{}.remove", p.id), &format!("Remove {}", p.name), Some("What it added goes away. Your drawings stay as they are."), Some(Control::Buttons(vec![Btn::new("Remove").small()])), None) {
            link.acts.push(PluginAct::Remove(p.id.clone()));
        }
    }
    remote_door(pc);
}

/// The rows of the remote door, which the native app has not got yet: they are here, greyed, so nobody wonders where they went.
fn remote_door(pc: &mut PageCx) {
    pc.group("Remote door");
    pc.row("plugins.remote", "Remote door", Some("Let another program on this computer drive Frameling, for testing and automation. Off until you switch it on."), None, Some("Arrives with the remote door."));
    pc.row("plugins.remote-log", "What the remote door has done", Some("The list of what other programs drove, and when."), None, Some("Arrives with the remote door."));
}

pub fn show_features(pc: &mut PageCx, link: &mut PluginsLink) {
    pc.title("Features");
    pc.intro("Turn off the parts of Frameling you do not use, to keep things simple. Your drawings keep all their data either way, and a feature can come back whenever you like.");
    pc.group("Turn parts of Frameling on or off");
    // Before the app has filled them in, the list is the one the TypeScript lists, all on.
    let rows: Vec<super::plugins_link::FeatureRow> = if link.features.is_empty() {
        super::index::tables().features.iter().map(|f| super::plugins_link::FeatureRow { id: f.id.clone(), name: f.name.clone(), about: f.about.clone(), on: true }).collect()
    } else {
        link.features.clone()
    };
    for f in rows.iter().filter(|f| !f.id.starts_with("stream-") && f.id != "quill-reacts" && f.id != "prompt-jar") {
        if let Some(Change::Switch(on)) = pc.row(&format!("feature.{}", f.id), &f.name, Some(&f.about), Some(Control::Switch { on: f.on }), None) {
            link.feature_acts.push(FeatureAct::Set(f.id.clone(), on));
        }
    }
    if let Some(said) = link.feature_said.clone() {
        pc.intro(&said);
    }
    if rows.iter().any(|f| !f.on) {
        if let Some(Change::Button(_)) = pc.row("features.allon", "Turn everything back on", None, Some(Control::Buttons(vec![Btn::new("Turn everything back on")])), None) {
            link.feature_acts.push(FeatureAct::AllOn);
        }
    }
    pc.intro("If you open a drawing that uses a feature that is off, Frameling asks if you want it back. If you say no, nothing is lost.");
    if let Some(Change::Button(_)) = pc.row("features.help", "How features work", None, Some(Control::Buttons(vec![Btn::new("How features work").icon("help").quiet()])), None) {
        link.feature_acts.push(FeatureAct::Help);
    }
}
