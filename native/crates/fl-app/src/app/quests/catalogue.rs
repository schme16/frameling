//! Every quest, step and word, read from the list today's TypeScript writes (`goldens/quests/catalogue.json`, from `src/quests/library.ts`), so
//! the names, the instructions and the order are today's own.

use super::types::{Badge, Progress, QuestDef, Show, StepDef, Target};
use serde_json::Value;
use std::sync::OnceLock;

static CATALOGUE: &str = include_str!("../../../../../goldens/quests/catalogue.json");

/// A heading the Quests panel sorts quests under.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub title: String,
}

pub struct Catalogue {
    pub groups: Vec<Group>,
    pub quests: Vec<QuestDef>,
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

fn list(v: &Value, k: &str) -> Vec<String> {
    v.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

fn step(v: &Value) -> StepDef {
    StepDef {
        id: s(v, "id").unwrap_or_default(),
        say: s(v, "say").unwrap_or_default(),
        why: s(v, "why"),
        hint: s(v, "hint"),
        hint_after: v.get("hintAfter").and_then(Value::as_f64),
        help: s(v, "help"),
        did: s(v, "did"),
        target: match v.get("target") {
            Some(t) if t.get("sel").is_some() => Target::Sel(list(t, "sel")),
            Some(t) if t.get("fn").is_some() => Target::Rule,
            _ => Target::None,
        },
        show: match v.get("show") {
            Some(t) if t.get("command").is_some() => Show::Command(s(t, "command").unwrap_or_default()),
            Some(t) if t.get("fn").is_some() => Show::Custom,
            _ => Show::None,
        },
        has_done: v.get("hasDone").and_then(Value::as_bool).unwrap_or(false),
        has_enter: v.get("hasEnter").and_then(Value::as_bool).unwrap_or(false),
    }
}

fn quest(v: &Value) -> QuestDef {
    QuestDef {
        id: s(v, "id").unwrap_or_default(),
        title: s(v, "title").unwrap_or_default(),
        summary: s(v, "summary").unwrap_or_default(),
        minutes: v.get("minutes").and_then(Value::as_u64).unwrap_or(1) as u32,
        icon: s(v, "icon").unwrap_or_default(),
        group: s(v, "group").unwrap_or_else(|| "more".into()),
        badge: v.get("badge").map(|b| Badge { id: s(b, "id").unwrap_or_default(), name: s(b, "name").unwrap_or_default(), icon: s(b, "icon").unwrap_or_default(), color: s(b, "color").unwrap_or_default() }),
        requires: list(v, "requires"),
        features: list(v, "features"),
        asks: list(v, "asks"),
        finish: s(v, "finish"),
        steps: v.get("steps").and_then(Value::as_array).map(|a| a.iter().map(step).collect()).unwrap_or_default(),
    }
}

pub fn catalogue() -> &'static Catalogue {
    static C: OnceLock<Catalogue> = OnceLock::new();
    C.get_or_init(|| {
        let v: Value = serde_json::from_str(CATALOGUE).expect("the quest catalogue reads");
        Catalogue {
            groups: v["groups"].as_array().map(|a| a.iter().map(|g| Group { id: s(g, "id").unwrap_or_default(), title: s(g, "title").unwrap_or_default() }).collect()).unwrap_or_default(),
            quests: v["quests"].as_array().map(|a| a.iter().map(quest).collect()).unwrap_or_default(),
        }
    })
}

/// A quest by id.
pub fn quest_by_id(id: &str) -> Option<&'static QuestDef> {
    catalogue().quests.iter().find(|q| q.id == id)
}

/// A quest is open when everything it needs has been finished.
pub fn is_unlocked(q: &QuestDef, p: &Progress) -> bool {
    q.requires.iter().all(|id| p.completed.contains(id))
}

/// One heading of the Quests panel with the quests under it.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupView<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub quests: Vec<&'a QuestDef>,
    pub done: usize,
}

/// Quests sorted under their headings, in heading order, keeping each quest's own order. Empty headings are left out.
pub fn group_quests<'a>(list: &[&'a QuestDef], completed: &[String]) -> Vec<GroupView<'a>> {
    catalogue()
        .groups
        .iter()
        .map(|g| {
            let quests: Vec<&QuestDef> = list.iter().copied().filter(|q| q.group == g.id).collect();
            let done = quests.iter().filter(|q| completed.contains(&q.id)).count();
            GroupView { id: &g.id, title: &g.title, quests, done }
        })
        .filter(|g| !g.quests.is_empty())
        .collect()
}
