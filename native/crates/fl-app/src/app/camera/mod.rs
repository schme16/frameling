//! The Camera section of Properties (`src/camera/CameraPanel.tsx`, `src/camera/ops.ts`): add a camera, look through it, set where it
//! looks on this frame, its in-betweens, and how far each layer is from it (parallax). The camera tool, its options bar and the
//! commands are in `draw/gestures/camera.rs`; this is the panel and the edits it makes (`ops`), each one undo step.

pub mod ops;
pub mod panel;
