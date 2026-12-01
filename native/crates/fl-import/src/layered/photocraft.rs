//! Photocraft files (`photocraft.ts`): not read yet.

use super::model::*;
use crate::common::{Problem, Res};

pub fn looks_like_photocraft(names: &[String]) -> bool {
    names.iter().any(|n| n == "document.json" || n == "project.json" || n.starts_with("layers/"))
}

pub fn read_photocraft(_bytes: &[u8]) -> Res<LayeredFile> {
    Err(Problem::new("Photocraft files are not read in this version yet."))
}
