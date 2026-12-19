//! The preferences window and what stands behind it, one file per concern:
//!
//! - `fields.rs`: the small kinds a saved preference can be, and the JavaScript habits reading one needs. The preferences
//!   themselves (every field, its default, how a saved value is repaired) are `shell/prefs.rs`.
//! - `pages.rs`: the thirteen pages, their names and icons.
//! - `index.rs`: every row of every page, for the search box (`prefsIndex.ts`). `search.rs` scores them (`prefsSearch.ts`) and
//!   `light.rs` finds the words on a page to light them (`prefsLight.ts`).
//! - `choices.rs`: the remembered answers (ask once, then remember), kept in their own file beside the preferences.
//! - `window.rs`: the window itself (`PrefsModal.tsx`), with `widgets.rs` (rows, switches, segmented buttons, sliders: `Row`,
//!   `Switch`, `Segmented`, `PrefTitle`), `search_box.rs` (`PrefsSearchBox.tsx`), and a file a page: `general.rs`, `themes.rs`,
//!   `behaviour.rs`, `keyboard.rs`, `later.rs` (the Streaming page when the streaming parts did not start, shown greyed).
//! - `canvas_link.rs`: the canvas's own settings (wheel, Ctrl, zoom speed, Space tap), read from the remembered answers.
//!
//! Each page is checked against what today's TypeScript says (`goldens/prefs`, written by `test/native/prefs.gen.test.ts`).

pub mod behaviour;
pub mod canvas_link;
pub mod choices;
pub mod diagnostics;
pub mod fields;
pub mod general;
pub mod index;
pub mod keyboard;
pub mod later;
pub mod light;
pub mod menus_page;
pub mod page;
pub mod pen_page;
pub mod perf_page;
mod tablet_section;
mod wheel_section;
pub mod pages;
pub mod plugins_link;
pub mod plugins_page;
pub mod palette_link;
pub mod search;
pub mod settings_file;
pub mod snap_page;
pub mod search_box;
pub mod theme_art;
pub mod theme_editor;
pub mod themes;
pub mod widgets;
pub mod wheel_check;
pub mod window;
pub mod workspaces_page;

#[cfg(test)]
mod tests;
