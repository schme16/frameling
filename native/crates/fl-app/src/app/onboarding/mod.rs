//! The first-run hello from Quill (`src/ui/onboarding/`): who he is, what Frameling is for, what you'd like to make, your colours, a few settings,
//! then a name for your first animation and off you go. The rules are in `flow.rs`, held to the goldens; the screen is `ui.rs`.

pub mod flow;
pub mod ui;

#[cfg(test)]
mod tests;
