//! Which reader a layered file needs: Photoshop's, OpenRaster's or Photocraft's (both zips). By what is inside, not what the name says.

use super::model::*;
use super::psd::{is_psd, read_psd};
use crate::common::{Problem, Res};

pub const LAYERED_EXTS: [&str; 4] = ["psd", "ora", "pcraft", "photocraft"];

fn ext_is(path: &str, e: &str) -> bool {
    path.to_lowercase().ends_with(&format!(".{e}"))
}

/// Whether the name is one of the layered files' (`LAYERED_EXT`).
pub fn is_layered_name(path: &str) -> bool {
    LAYERED_EXTS.iter().any(|e| ext_is(path, e))
}

/// `read_layered` for the app: text layers in fonts that are not here take the nearest font, and paragraph text is broken into lines
/// (`readLayered` does the same after reading).
pub fn read_layered_here(bytes: &[u8], path: &str) -> Res<LayeredFile> {
    let mut f = read_layered(bytes, path)?;
    super::psdfonts::settle_here(&mut f);
    Ok(f)
}

pub fn read_layered(bytes: &[u8], path: &str) -> Res<LayeredFile> {
    if bytes.is_empty() {
        return Err(Problem::new("That file is empty: there's nothing in it to read."));
    }
    if is_psd(bytes) {
        return read_psd(bytes);
    }
    if super::ora::is_zip(bytes) {
        // The directory of the zip says which kind it is, without unpacking anything.
        let names: Vec<String> = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map(|z| z.file_names().filter_map(|n| n.ok().map(|c| c.into_owned())).collect()).unwrap_or_default();
        return if super::photocraft::looks_like_photocraft(&names) { super::photocraft::read_photocraft(bytes) } else { super::ora::read_ora(bytes) };
    }
    if ext_is(path, "kra") {
        return Err(Problem::new("That is a Krita file (.kra), which Frameling can't read yet. In Krita choose File > Export, save it as OpenRaster (.ora) or Photoshop (.psd), and bring that in: the layers come across."));
    }
    if ext_is(path, "pcraft") || ext_is(path, "photocraft") {
        return Err(Problem::new("That file is named like a Photocraft file, but a Photocraft file is a zip and this isn't one. It may be damaged, cut short, or a different kind of file saved with that name."));
    }
    if ext_is(path, "vectorcraft") {
        return Err(Problem::new("That is a VectorCraft file (.vectorcraft): bring it in with File > Import > VectorCraft file, which keeps its shapes as shapes."));
    }
    Err(Problem::new("Frameling couldn't tell what that file is. It reads Photoshop (.psd), OpenRaster (.ora) and Photocraft (.pcraft, .photocraft) files, and this is none of them."))
}
