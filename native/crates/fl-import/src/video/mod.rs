//! Opening a video as frames to trace over (`src/import/video/`): what a request makes (`plan`), and the pictures themselves, read with
//! the FFmpeg on this computer, the way the export writes them (`ffmpeg`).

pub mod ffmpeg;
pub mod plan;

pub use plan::*;
