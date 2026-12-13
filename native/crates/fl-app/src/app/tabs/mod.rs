//! Several drawings open at once, as tabs in one window. `model` is the list (pure), `view` the row under the menus. The parked drawings
//! and what opening, switching, closing and quitting do are in `files/ctl_tabs.rs`, next to the saving they are tied to.

pub mod model;
pub mod view;
