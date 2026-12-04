//! The two halves together: the whole app's commands, registered through the registry as real `Command`s, give the
//! same shortcuts and labels in every set as the keys goldens say.

use std::io::Read;
use std::path::PathBuf;

use fl_doc::keys::{Overrides, effective_keys, layered_overrides, shortcut_label};
use fl_doc::owners::Owners;
use fl_doc::registry::{Command, Registry};
use serde_json::Value;

/// The commands as the app embeds them (`native/data/registry/commands.json`).
fn commands_data() -> Value {
    serde_json::from_str(&std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/registry/commands.json")).unwrap()).unwrap()
}

#[allow(dead_code)]
fn load(dir: &str, name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens").join(dir).join(name);
    let mut s = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).read_to_string(&mut s).unwrap();
    serde_json::from_str(&s).unwrap()
}

#[test]
fn registered_commands_keep_their_shortcuts_in_every_set() {
    let reg = Registry::new(Owners::new());
    for v in commands_data().as_array().unwrap() {
        reg.register_command(Command::from_json(v).unwrap());
    }
    let cmds = reg.all_commands();
    let g = load("keys", "commands.json.gz");
    assert_eq!(cmds.len(), g["commands"].as_array().unwrap().len(), "both goldens saw the same commands");
    for set in g["sets"].as_array().unwrap() {
        let set_id = set["set"].as_str().unwrap();
        let plain = layered_overrides(set_id, &cmds, &Overrides::new());
        let first = &set["cases"][0];
        assert!(first["personal"].as_object().is_none_or(|o| o.is_empty()), "the first case has nothing of the person's own");
        for c in &cmds {
            let l = &set["labels"][&c.id];
            assert_eq!(shortcut_label(c, &plain, false), l[0].as_str().unwrap(), "label {set_id} {}", c.id);
            assert_eq!(shortcut_label(c, &plain, true), l[1].as_str().unwrap(), "label mac {set_id} {}", c.id);
            let want: Vec<String> = first["effective"][&c.id].as_array().map(|a| a.iter().map(|s| s.as_str().unwrap().to_string()).collect()).unwrap_or_default();
            assert_eq!(effective_keys(c, &plain), want, "effective {set_id} {}", c.id);
        }
    }
}
