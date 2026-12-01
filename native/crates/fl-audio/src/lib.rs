//! Sound for the native app (`src/audio/`): the clips' maths, reading sound files (symphonia), the waveform peaks, the mixing and the
//! output (cpal, a null clock, or a WAV file), deciding what plays while the animation plays or you scrub, and the document edits
//! (add, move, volume, mute, rename, remove). The pure parts are held to goldens that today's TypeScript writes
//! (`test/native/audio.gen.test.ts`); the rest is tested without speakers.

pub mod bank;
pub mod chime;
pub mod clips;
pub mod decode;
pub mod engine;
pub mod follow;
pub mod mixer;
pub mod ops;
pub mod peaks;
pub mod render;
