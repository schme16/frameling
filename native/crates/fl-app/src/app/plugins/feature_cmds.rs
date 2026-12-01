//! The feature commands (`src/ui/commands.ts`, `src/features/streamCommands.ts`): Turn every feature back on, and Tuck away or Bring back the
//! streaming tools as one family. They ask the feature host (`features.rs`) the way the Features page does, so what they do and what that
//! page shows are one thing.

use std::cell::RefCell;
use std::rc::Rc;

use fl_doc::choices::Choices;

use crate::app::ask::{Action, Kind, Queue, ToastOpts};
use crate::app::onboarding::flow::{STREAMING_NAME, STREAM_FEATURES};
use crate::app::prefs::plugins_link::{FeatureAct, PluginsLink};
use crate::app::shell::commands::{CommandTable, Handler};

const OFFER: &str = "streaming.offer";

fn on_count(link: &PluginsLink) -> usize {
    STREAM_FEATURES.iter().filter(|id| link.features.iter().any(|f| f.id == **id && f.on)).count()
}

/// Puts the whole streaming family on or off, off in the opposite order so one that needs another goes first.
fn set_streaming(link: &Rc<RefCell<PluginsLink>>, on: bool) -> usize {
    let mut l = link.borrow_mut();
    let order: Vec<&str> = if on { STREAM_FEATURES.to_vec() } else { STREAM_FEATURES.iter().rev().copied().collect() };
    let mut n = 0;
    for id in order {
        if l.features.iter().any(|f| f.id == id && f.on != on) {
            l.feature_acts.push(FeatureAct::Set(id.to_string(), on));
            n += 1;
        }
    }
    n
}

pub fn register(table: &mut CommandTable, link: &Rc<RefCell<PluginsLink>>, choices: &Choices, asks: &Queue) {
    let (a, b) = (link.clone(), link.clone());
    table.register(
        "view.featuresAllOn",
        Handler::new(move || a.borrow_mut().feature_acts.push(FeatureAct::AllOn)).enabled(move || b.borrow().features.iter().any(|f| !f.on)),
    );
    let (l, l2, ch, q) = (link.clone(), link.clone(), choices.clone(), asks.clone());
    table.register(
        "features.streamingOff",
        Handler::new(move || {
            let n = set_streaming(&l, false);
            if n == 0 {
                return;
            }
            if ch.remembered_choice(OFFER).as_deref() != Some("no") {
                ch.set_choice(OFFER, Some("no"));
            }
            let (back, ch2) = (l.clone(), ch.clone());
            let action = Action::new("Bring them back", move || {
                set_streaming(&back, true);
                if ch2.remembered_choice(OFFER).as_deref() == Some("no") {
                    ch2.set_choice(OFFER, Some("yes"));
                }
            });
            q.toast(
                &format!("Tucked away the {}, so there\u{2019}s less in your way. Any of it comes back in Preferences > Streaming.", STREAMING_NAME.to_lowercase()),
                ToastOpts { kind: None, action: Some(action), duration_ms: Some(12_000), ..Default::default() },
            );
        })
        .enabled(move || on_count(&l2.borrow()) > 0)
        .reason(|| Some("The streaming tools are already tucked away.".to_string())),
    );
    let (l, l2, ch, q) = (link.clone(), link.clone(), choices.clone(), asks.clone());
    table.register(
        "features.streamingOn",
        Handler::new(move || {
            if set_streaming(&l, true) > 0 {
                if ch.remembered_choice(OFFER).as_deref() == Some("no") {
                    ch.set_choice(OFFER, Some("yes"));
                }
                q.toast(&format!("The {} are on. Their commands are in the command palette and the View menu now.", STREAMING_NAME.to_lowercase()), ToastOpts { kind: Some(Kind::Success), ..Default::default() });
            }
        })
        .enabled(move || on_count(&l2.borrow()) < STREAM_FEATURES.len())
        .reason(|| Some("Every streaming tool is already on.".to_string())),
    );
}
