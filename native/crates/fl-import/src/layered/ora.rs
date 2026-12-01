//! OpenRaster files (`ora.ts`): not read yet.

use super::model::*;
use crate::common::{Problem, Res};

pub fn is_zip(b: &[u8]) -> bool {
    b.len() > 30 && b[0] == 0x50 && b[1] == 0x4b && (b[2] == 3 || b[2] == 5) && (b[3] == 4 || b[3] == 6)
}

pub fn read_ora(_bytes: &[u8]) -> Res<LayeredFile> {
    Err(Problem::new("OpenRaster files are not read in this version yet."))
}
