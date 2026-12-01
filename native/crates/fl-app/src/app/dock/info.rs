//! What each panel is for, in a sentence, and how the right side treats it (`src/ui/panelInfo.ts`): as a section of Properties
//! (settings for what you're doing now) or as its own place on the rail (Library, Quests, Help...). The words are today's own
//! table (`panel-info.json`, written by TypeScript); what a section does with the drawing (`relevant`, `detail`) is left to the
//! panel that has a body, as it is with the registry's panels.

use std::collections::HashMap;

use serde_json::Value;

use super::model::{RAIL_GROUPS, is_rail_group};

pub static TABLE: &str = include_str!("../../../../../goldens/dock/panel-info.json");

pub const GROUP_NAMES: [(&str, &str); 5] = [("properties", "Properties"), ("make", "Make"), ("animate", "Animate"), ("learn", "Learn"), ("more", "More")];

pub fn group_name(g: &str) -> &'static str {
    GROUP_NAMES.iter().find(|(k, _)| *k == g).map(|(_, v)| *v).unwrap_or("More")
}

#[derive(Clone, PartialEq, Debug)]
pub struct PanelInfo {
    /// A short name for the rail (two short words at most). Defaults to the title.
    pub short: Option<String>,
    /// One sentence: what it's for.
    pub blurb: String,
    pub group: String,
    /// Shown as a section of Properties rather than on the rail.
    pub section: bool,
    /// For sections: what makes it apply, when it doesn't ("Select some text").
    pub idle: Option<String>,
    pub keywords: Vec<String>,
}

pub struct Info {
    map: HashMap<String, PanelInfo>,
}

impl Info {
    pub fn load() -> Info {
        let v: Value = serde_json::from_str(TABLE).expect("panel-info.json");
        Info::from_json(&v)
    }

    pub fn from_json(v: &Value) -> Info {
        let mut map = HashMap::new();
        for (id, p) in v.as_object().into_iter().flatten() {
            map.insert(
                id.clone(),
                PanelInfo {
                    short: p.get("short").and_then(Value::as_str).map(str::to_string),
                    blurb: p.get("blurb").and_then(Value::as_str).unwrap_or("").to_string(),
                    group: p.get("group").and_then(Value::as_str).filter(|g| is_rail_group(g)).unwrap_or("more").to_string(),
                    section: p.get("section") == Some(&Value::Bool(true)),
                    idle: p.get("idle").and_then(Value::as_str).map(str::to_string),
                    keywords: p.get("keywords").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
                },
            );
        }
        Info { map }
    }

    /// A feature adds the rail name, blurb and Properties placement of its panels.
    pub fn register(&mut self, id: &str, info: PanelInfo) {
        self.map.insert(id.to_string(), info);
    }

    /// Info for any panel, with a fallback for ones this table doesn't know (plugins).
    pub fn info_for(&self, id: &str, title: &str) -> PanelInfo {
        self.map.get(id).cloned().unwrap_or_else(|| PanelInfo { short: None, blurb: if id.starts_with("plugin") { "Added by a plugin.".into() } else { format!("The {title} panel.") }, group: "more".into(), section: false, idle: None, keywords: vec![] })
    }

    pub fn short_name(&self, id: &str, title: &str) -> String {
        self.info_for(id, title).short.unwrap_or_else(|| title.to_string())
    }

    pub fn is_section(&self, id: &str) -> bool {
        self.map.get(id).is_some_and(|i| i.section)
    }

    pub fn group_of(&self, id: &str) -> String {
        self.map.get(id).map(|i| i.group.clone()).unwrap_or_else(|| "more".into())
    }

    /// The line the Panels list gives a Properties section that only turns up sometimes: "Shows up when you pick a pixel layer".
    pub fn when_shown(&self, id: &str) -> Option<String> {
        let idle = fl_format::load::js::trim(self.map.get(id)?.idle.as_deref()?).to_string();
        let mut cs = idle.chars();
        let first = cs.next()?;
        Some(format!("Shows up when you {}{}", first.to_lowercase(), cs.as_str()))
    }

    /// Search for the panel list: every word must start a word of the title, short name, blurb or keywords.
    pub fn match_panel(&self, id: &str, title: &str, query: &str) -> bool {
        let q: Vec<String> = fl_format::load::js::trim(&query.to_lowercase()).split(is_js_space).filter(|w| !w.is_empty()).map(str::to_string).collect();
        if q.is_empty() {
            return true;
        }
        let info = self.info_for(id, title);
        let mut parts: Vec<String> = vec![title.to_string(), info.short.clone().unwrap_or_default(), info.blurb.clone(), self.when_shown(id).unwrap_or_default()];
        parts.extend(info.keywords.iter().cloned());
        parts.push(group_name(&info.group).to_string());
        let hay = parts.join(" ").to_lowercase();
        let words: Vec<&str> = hay.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit()).filter(|w| !w.is_empty()).collect();
        q.iter().all(|w| words.iter().any(|x| x.starts_with(w.as_str())) || hay.contains(w.as_str()))
    }

    /// A zone's tabs split into Properties sections and rail places. With `merge` off every panel is a rail place.
    pub fn split_zone(&self, tabs: &[String], merge: bool) -> (Vec<String>, Vec<String>) {
        if !merge {
            return (vec![], tabs.to_vec());
        }
        (tabs.iter().filter(|t| self.is_section(t)).cloned().collect(), tabs.iter().filter(|t| !self.is_section(t)).cloned().collect())
    }

    /// Rail places grouped, groups in RAIL_GROUPS order, the zone's own order inside each.
    pub fn rail_groups(&self, ids: &[String], group_of: &dyn Fn(&str) -> String) -> Vec<(String, Vec<String>)> {
        RAIL_GROUPS.iter().map(|g| (g.to_string(), ids.iter().filter(|id| group_of(id) == *g).cloned().collect::<Vec<_>>())).filter(|(_, v)| !v.is_empty()).collect()
    }
}

fn is_js_space(c: char) -> bool {
    fl_format::load::js::is_ws(c)
}

/// The plain name for a stacked group of the right side, by where it sits: Top group, Upper group, Lower group, Bottom group.
pub fn group_word(index: usize, count: usize) -> &'static str {
    if count <= 1 {
        return "Right side";
    }
    if index == 0 {
        return "Top group";
    }
    if index == count - 1 {
        return "Bottom group";
    }
    if count == 3 { "Middle group" } else if index == 1 { "Upper group" } else { "Lower group" }
}

/// One stacked group of the right side, ready to draw.
#[derive(Clone, PartialEq, Debug)]
pub struct RightGroupPlan {
    pub index: usize,
    pub tabs: Vec<String>,
    pub sections: Vec<String>,
    pub places: Vec<(String, Vec<String>)>,
    pub active: Option<String>,
    /// The front panel is one of the Properties sections.
    pub on_props: bool,
}

/// The right side's groups as the rail draws them. Only the first group folds its sections into Properties.
pub fn plan_right(info: &Info, groups: &[(Vec<String>, Option<String>)], merge: bool, rail_at: Option<&std::collections::BTreeMap<String, String>>) -> Vec<RightGroupPlan> {
    let group_of = |id: &str| -> String { rail_at.and_then(|r| r.get(id).cloned()).unwrap_or_else(|| info.group_of(id)) };
    groups
        .iter()
        .enumerate()
        .map(|(index, (tabs, active))| {
            let (sections, rail) = info.split_zone(tabs, merge && index == 0);
            let active = match active {
                Some(a) if tabs.contains(a) => Some(a.clone()),
                _ => tabs.first().cloned(),
            };
            let on_props = !sections.is_empty() && active.as_ref().is_some_and(|a| sections.contains(a));
            RightGroupPlan { index, tabs: tabs.clone(), sections, places: info.rail_groups(&rail, &group_of), active, on_props }
        })
        .collect()
}
