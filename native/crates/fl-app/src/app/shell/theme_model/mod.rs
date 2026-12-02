//! Making your own theme, in logic: the colour sums, the tokens and how the automatic ones are worked out, the contrast checks, "start
//! from a colour", and the theme file. It is `src/ui/themes` less the drawing (`model.ts`, `tokens.ts`, `contrast.ts`, `palette.ts`,
//! `color.ts`), held to the TypeScript's own answers in `goldens/themes` (`test/native/themes.gen.test.ts`). The editor itself is
//! `app/prefs/theme_editor.rs`.

pub mod check;
pub mod colour;
pub mod model;
pub mod starter;
pub mod tokens;

#[cfg(test)]
mod tests;
