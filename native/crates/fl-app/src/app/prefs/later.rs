//! The pages whose parts are not in the native app yet. Each still lists every row it has in Electron, with its words, greyed, and says
//! plainly what it waits for, so nobody wonders whether a setting went missing. Today that is only the Streaming page, and only before
//! the streaming parts are running; every other page is real.

use fl_doc::choices::{ChoiceDef, Choices};

use super::behaviour;
use super::index::{Kind, tables};
use super::page::PageCx;
use super::pages::Page;
use super::widgets::{Btn, Control};

/// What a page waits for, in a few friendly words.
pub fn waits_for(p: Page) -> &'static str {
    match p {
        Page::Pen => "pen input",
        Page::Menus => "menu editing",
        Page::Plugins => "the plugin engine",
        Page::Features => "the features themselves",
        Page::Streaming => "the streaming tools",
        Page::Performance => "the performance tools",
        Page::Diagnostics => "reports and the pen check",
        _ => "its feature",
    }
}

/// The short note on every greyed row.
fn note(p: Page) -> String {
    format!("Arrives with {}.", waits_for(p))
}

/// A page's heading words (`h3`).
fn heading(p: Page) -> &'static str {
    p.name()
}

/// True when it changed a preference (the Streaming page's Stream-safe and OBS rows).
pub fn show(pc: &mut PageCx, page: Page, defs: &[std::rc::Rc<ChoiceDef>], choices: &Choices, prefs: &mut crate::app::shell::prefs::Prefs) -> bool {
    // The Streaming page is real once the streaming parts are running (`app/stream/prefs.rs`).
    if page == Page::Streaming {
        if let Some(s) = crate::app::stream::current() {
            return crate::app::stream::prefs::show(pc, &s, defs, choices, prefs);
        }
    }
    // These rows have nothing to point at yet, so their words stay in view rather than behind a `?`.
    let was = pc.show_words;
    pc.show_words = true;
    pc.title(heading(page));
    pc.intro(&format!("This page comes with {}. Everything it will hold is here, greyed, so you can see what is on the way.", waits_for(page)));
    let n = note(page);
    // Features first (the Features and Streaming pages list them), then the fixed rows.
    for f in tables().features.iter().filter(|f| (f.streaming && page == Page::Streaming) || (!f.streaming && page == Page::Features)) {
        pc.row(&format!("feature.{}", f.id), &f.name, Some(&f.about), Some(Control::Switch { on: !f.streaming }), Some(&n));
    }
    for r in tables().setting_rows.iter().filter(|r| r.page == page && r.kind == Kind::Setting) {
        let ctl = match r.label.as_str() {
            l if l.starts_with("Put ") || l.starts_with("Back to") || l.starts_with("Install") || l.starts_with("Make a") || l.starts_with("Save my") || l.starts_with("Share") || l.starts_with("Try your") || l.starts_with("Check my") || l.starts_with("Telling") || l.starts_with("What the remote") => Some(Control::Buttons(vec![Btn::new("Open").small()])),
            _ => Some(Control::Switch { on: false }),
        };
        pc.row(&r.id, &r.label, r.hint.as_deref(), ctl, Some(&n));
    }
    if page == Page::Streaming {
        let list: Vec<&ChoiceDef> = defs.iter().map(|d| d.as_ref()).filter(|c| behaviour::on_streaming(c)).collect();
        pc.group("Remembered answers");
        pc.show_words = was;
        if let Some((id, v)) = behaviour::rows(pc, &list, choices, false) {
            choices.set_choice(&id, v.as_deref());
        }
    }
    pc.show_words = was;    false
}
