//! Tools follow the layer, the app's half (`src/ui/drawAnywhere.ts`): where a stroke goes, read with the remembered answer about making a
//! layer. The rules themselves, held to today's, are `fl_doc::tl::anywhere`.

use std::cell::RefCell;

use fl_doc::choices::Choices;
use fl_doc::store::Store;
use fl_doc::tl::anywhere::{self, Began, Say};
use fl_doc::tl::ops::{Behave, Ops};

/// What the screen knows that the rules ask for.
#[derive(Clone, Debug)]
pub struct Config {
    /// `newPixelSize`: the squares of a pixel layer made for you when none says otherwise.
    pub new_pixel_size: f64,
}

thread_local! {
    static CONFIG: RefCell<Config> = RefCell::new(Config { new_pixel_size: crate::app::prefs::fields::NEW_PIXEL_DEFAULT });
    static TOLD: RefCell<bool> = const { RefCell::new(false) };
}

pub fn set_config(c: Config) {
    CONFIG.with(|x| *x.borrow_mut() = c);
}

pub fn new_pixel_size() -> f64 {
    CONFIG.with(|c| c.borrow().new_pixel_size)
}

/// What a press of the pen on a stroke tool comes to: the layer the stroke goes on is chosen (made first when it is not there). The words
/// to put on screen come back with it.
pub struct Begun {
    pub refused: Option<String>,
    pub says: Vec<Say>,
}

/// `beginStroke`. `tool_layers` are the kinds of layer the tool works on.
pub fn begin_stroke(store: &mut Store, choices: &Choices, tool_id: &str, tool_layers: &[String]) -> Begun {
    let make = choices.current_choice("toggle.makeLayer").unwrap_or_else(|| "make".into());
    let mut ops = Ops::new(store, Behave::from_choices(choices));
    let began = anywhere::begin_stroke(&mut ops, tool_id, tool_layers, &make, new_pixel_size());
    match began {
        Began::Refused(why) => Begun { refused: Some(why), says: Vec::new() },
        Began::Made { name, from, kind, size, .. } => {
            // The first time a stroke makes a layer, say so, naming it. After that it just happens.
            let first = !told_before();
            if first {
                mark_told();
            }
            Begun { refused: None, says: if first { vec![anywhere::told_once(&name, &from, kind, size)] } else { Vec::new() } }
        }
        _ => Begun { refused: None, says: Vec::new() },
    }
}

/// Whether the first-layer toast was said before, in this window or in any earlier one (`toldBefore`, kept like today's
/// `frameling.told.siblingLayer`). Without a settings folder it is only remembered for this run.
fn told_before() -> bool {
    if TOLD.with(|t| *t.borrow()) {
        return true;
    }
    !cfg!(test) && told_path().and_then(|p| std::fs::read_to_string(p).ok()).is_some_and(|t| t.contains("siblingLayer"))
}

fn mark_told() {
    TOLD.with(|t| *t.borrow_mut() = true);
    if !cfg!(test) {
        if let Some(p) = told_path() {
            crate::app::shell::prefs::write_atomic(&p, b"{\"siblingLayer\": true}\n");
        }
    }
}

fn told_path() -> Option<std::path::PathBuf> {
    crate::app::shell::prefs::config_dir().map(|d| d.join("told.json"))
}

/// Forgets that the first-layer toast was said (tests, and the help page's replay).
#[cfg(test)]
pub fn forget_told() {
    TOLD.with(|t| *t.borrow_mut() = false);
}
