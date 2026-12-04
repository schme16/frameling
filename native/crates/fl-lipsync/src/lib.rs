//! Lip sync: listening to a recording and guessing a mouth for each frame (`src/lipsync/`). No audio device and no screen: the
//! measuring (`dsp`), the tiny classifier (`classify`), the typed line (`text`, `words`, `align`), the pooling and smoothing
//! (`analysis`), the mouth chart (`chart`) and writing mouths onto a layer (`apply`), each held to goldens that today's TypeScript
//! writes (`test/native/audio.gen.test.ts`).

pub mod align;
pub mod analysis;
pub mod apply;
pub mod chart;
pub mod classify;
pub mod dsp;
pub mod text;
pub mod words;
