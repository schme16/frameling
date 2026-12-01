//! The switches on Preferences > Features (`src/features/host.ts`): which optional parts of Frameling are on, what each needs, and the words
//! when one can't be turned off. This is the rules; the app takes a feature's commands, panels and tools out of its registries when it goes off
//! and puts them back when it comes on.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct FeatureDef {
    pub id: String,
    pub name: String,
    pub about: String,
    /// Feature ids this one needs. Turning one of them off needs this one off first; turning this on turns them on.
    pub requires: Vec<String>,
    pub commands: Vec<String>,
    pub panels: Vec<String>,
    pub tools: Vec<String>,
}

impl FeatureDef {
    pub fn from_json(v: &Value) -> FeatureDef {
        let strs = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        FeatureDef { id: v["id"].as_str().unwrap_or("").into(), name: v["name"].as_str().unwrap_or("").into(), about: v["about"].as_str().unwrap_or("").into(), requires: strs("requires"), commands: strs("commands"), panels: strs("panels"), tools: strs("tools") }
    }
}

pub struct Features {
    pub list: Vec<FeatureDef>,
    on: Vec<bool>,
}

impl Features {
    /// Every feature starts on.
    pub fn new(list: Vec<FeatureDef>) -> Features {
        let on = vec![true; list.len()];
        Features { list, on }
    }

    pub fn is_on(&self, id: &str) -> bool {
        self.list.iter().position(|f| f.id == id).is_none_or(|i| self.on[i])
    }

    pub fn state(&self) -> Vec<bool> {
        self.on.clone()
    }

    /// Which feature that is on needs this one (the first, in list order).
    fn needs_it(&self, id: &str) -> Option<&FeatureDef> {
        self.list.iter().enumerate().find(|(i, f)| self.on[*i] && f.requires.iter().any(|r| r == id)).map(|(_, f)| f)
    }

    /// Turns a feature on or off. Gives the ids that changed (what it needed comes on first), or why not, in plain words.
    pub fn set_on(&mut self, id: &str, on: bool) -> Result<Vec<String>, String> {
        let Some(i) = self.list.iter().position(|f| f.id == id) else { return Err("That feature cannot be turned off.".into()) };
        let mut changed = Vec::new();
        if on == self.on[i] {
            return Ok(changed);
        }
        if on {
            for r in self.list[i].requires.clone() {
                if self.list.iter().any(|f| f.id == r) && !self.is_on(&r) {
                    changed.extend(self.set_on(&r, true)?);
                }
            }
            self.on[i] = true;
        } else {
            if let Some(user) = self.needs_it(id) {
                return Err(format!("{} needs {}. Turn off {} first.", user.name, self.list[i].name, user.name));
            }
            self.on[i] = false;
        }
        changed.push(id.to_string());
        Ok(changed)
    }

    /// Everything back on.
    pub fn all_on(&mut self) -> Vec<String> {
        let ids: Vec<String> = self.list.iter().filter(|f| !self.is_on(&f.id)).map(|f| f.id.clone()).collect();
        let mut out = Vec::new();
        for id in ids {
            out.extend(self.set_on(&id, true).unwrap_or_default());
        }
        out
    }

    /// The ids of the features that are off (to remember).
    pub fn off_ids(&self) -> Vec<String> {
        self.list.iter().enumerate().filter(|(i, _)| !self.on[*i]).map(|(_, f)| f.id.clone()).collect()
    }

    pub fn set_off_ids(&mut self, off: &[String]) {
        for (i, f) in self.list.iter().enumerate() {
            self.on[i] = !off.contains(&f.id);
        }
    }
}
