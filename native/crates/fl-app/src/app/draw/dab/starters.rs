//! The pixel brushes that come with Frameling (`src/brushes/pixelStarters.ts`): a few plain pixel brushes, shapes, scatter and picture tips,
//! sketching and inking brushes, smooth edges, and the vector brushes' look-alikes. They never change and can't be deleted. Written by
//! `test/native/pixel.gen.test.ts` into `native/goldens/pixel/starters.json`, so this list and today's can never drift apart.

use serde_json::Value;
use std::sync::OnceLock;

static DATA: &str = include_str!("../../../../../../goldens/pixel/starters.json");

/// What a starter holds: a dab brush (the pixel brush's own engine), a soft paint tool, or a dry medium (chalk, charcoal, pencil).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dab,
    Soft,
    Dry,
}

#[derive(Clone, Debug)]
pub struct Starter {
    pub id: String,
    pub name: String,
    pub group: String,
    pub kind: Kind,
    /// The dab brush as saved (`cleanDab`'s output), for a dab starter; the whole spec otherwise.
    pub spec: Value,
}

pub struct Starters {
    /// The groups, in the order the picker lists them.
    pub groups: Vec<String>,
    /// The brush a fresh install starts with (`DEFAULT_DAB`).
    pub default_dab: Value,
    pub list: Vec<Starter>,
}

impl Starters {
    /// The starters of one group: dab brushes, soft paint tools and dry media.
    pub fn in_group<'a>(&'a self, group: &'a str) -> impl Iterator<Item = &'a Starter> {
        self.list.iter().filter(move |s| s.group == group)
    }

    /// The soft or dry starter that matches the tool in hand and its settings (so the picker can show which one is in use).
    pub fn matching_media(&self, tool: &str, soft: &fl_media::settings::SoftSettings, dry: &fl_media::settings::DrySettings) -> Option<&Starter> {
        self.list.iter().find(|s| match s.kind {
            Kind::Dab => false,
            Kind::Soft => {
                let Some(k) = s.spec["tool"].as_str().and_then(fl_media::soft::SoftKind::of) else { return false };
                let o = soft.tool(k);
                tool == k.id() && o.size == s.spec["size"].as_f64().unwrap_or(-1.0) && (o.hardness - s.spec["hardness"].as_f64().unwrap_or(-1.0)).abs() < 1e-9 && (o.flow - s.spec["flow"].as_f64().unwrap_or(-1.0)).abs() < 1e-9
            }
            Kind::Dry => {
                let Some(m) = s.spec["medium"].as_str().and_then(fl_media::dry::medium_of) else { return false };
                let o = dry.tool(m.id);
                tool == "charcoal" && dry.medium == m.id && o.size == s.spec["size"].as_f64().unwrap_or(-1.0) && (o.hardness - s.spec["hardness"].as_f64().unwrap_or(-1.0)).abs() < 1e-9 && (o.press - s.spec["press"].as_f64().unwrap_or(-1.0)).abs() < 1e-9
            }
        })
    }

    /// The starter whose brush is exactly this one (so the picker can show which is in hand).
    pub fn matching(&self, brush: &Value) -> Option<&Starter> {
        self.list.iter().find(|s| s.kind == Kind::Dab && &s.spec == brush)
    }
}

pub fn all() -> &'static Starters {
    static ALL: OnceLock<Starters> = OnceLock::new();
    ALL.get_or_init(|| {
        let v: Value = serde_json::from_str(DATA).expect("the starters read");
        let groups = v["groups"].as_array().into_iter().flatten().filter_map(|g| g.as_str().map(String::from)).collect();
        let list = v["starters"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| {
                let spec = &s["pixel"];
                let kind = match spec["kind"].as_str()? {
                    "dab" => Kind::Dab,
                    "soft" => Kind::Soft,
                    _ => Kind::Dry,
                };
                let spec = if kind == Kind::Dab { spec["dab"].clone() } else { spec.clone() };
                Some(Starter { id: s["id"].as_str()?.into(), name: s["name"].as_str()?.into(), group: s["group"].as_str()?.into(), kind, spec })
            })
            .collect();
        Starters { groups, default_dab: v["defaultDab"].clone(), list }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_dab::spec::DabBrush;

    #[test]
    fn every_starter_reads_and_the_groups_hold_them() {
        let a = all();
        assert!(a.list.iter().filter(|s| s.kind == Kind::Dab).count() >= 59, "the dab starters");
        for s in &a.list {
            assert!(a.groups.contains(&s.group), "{} sits in a group", s.name);
            if s.kind == Kind::Dab {
                // A starter's brush is already clean, so reading it again changes nothing that matters.
                let b = DabBrush::clean(&s.spec);
                assert!(b.size >= 1.0, "{}", s.name);
            }
        }
        assert_eq!(DabBrush::clean(&a.default_dab).size, 6.0);
        assert!(a.matching(&a.list[0].spec).is_some());
    }
}
