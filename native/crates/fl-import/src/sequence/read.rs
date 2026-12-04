//! Reading the pictures of a sequence: out of a zip, then into frames of one size (`src/import/sequence/read.ts`).

use super::plan::*;
use crate::common::{Problem, Res};
use crate::picture::{GIF_MAX_PIXELS, decode_picture};
use crate::sprite::{Align, RawImage, Sprite, SpriteFrame, on_equal_frames};
use std::io::Read;

#[derive(Clone, Debug)]
pub struct NamedBytes {
    pub path: String,
    pub bytes: Vec<u8>,
}

const MAX_PICTURE_BYTES: u64 = 200 * 1024 * 1024;
const MAX_ZIP_BYTES: u64 = 1536 * 1024 * 1024;

/// The pictures of a zip, and the names of everything else in it. Only pictures are unpacked.
pub fn read_zip_pictures(bytes: &[u8]) -> Res<(Vec<NamedBytes>, Vec<String>)> {
    let bad = || Problem::new("Frameling couldn't open that zip. It may be damaged, locked with a password, or not a zip at all.");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| bad())?;
    let (mut others, mut pictures) = (Vec::new(), Vec::new());
    let mut total = 0u64;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|_| bad())?;
        let name = f.name().map(|c| c.into_owned()).unwrap_or_default();
        if name.ends_with('/') || is_junk(&name) {
            continue;
        }
        if !is_sequence_picture(&name) || f.size() > MAX_PICTURE_BYTES {
            others.push(name);
            continue;
        }
        total += f.size();
        if total > MAX_ZIP_BYTES || pictures.len() >= MAX_SEQUENCE + 1 {
            continue;
        }
        let mut data = Vec::new();
        f.read_to_end(&mut data).map_err(|_| bad())?;
        pictures.push(NamedBytes { path: name, bytes: data });
    }
    if total > MAX_ZIP_BYTES {
        return Err(Problem::new("The pictures in that zip add up to more than Frameling can hold at once. Try fewer of them."));
    }
    Ok((pictures, others))
}

#[derive(Clone, Debug)]
pub struct DecodedPicture {
    pub path: String,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

pub struct Decoded {
    pub pictures: Vec<DecodedPicture>,
    pub unreadable: Vec<(String, String)>,
    /// How many were left unread when reading stopped early to keep memory in check.
    pub stopped_early: usize,
}

/// Reads each picture. Pictures that can't be read are listed, not fatal.
pub fn decode_all(files: &[NamedBytes], mut progress: impl FnMut(usize, usize)) -> Decoded {
    let (mut pictures, mut unreadable) = (Vec::new(), Vec::new());
    let (mut so_far, mut stopped_early) = (0usize, 0usize);
    for (i, f) in files.iter().enumerate() {
        progress(i, files.len());
        match decode_picture(&f.bytes) {
            Ok(pic) => {
                if so_far + pic.width * pic.height > GIF_MAX_PIXELS {
                    stopped_early = files.len() - i;
                    break;
                }
                so_far += pic.width * pic.height;
                pictures.push(DecodedPicture { path: f.path.clone(), width: pic.width, height: pic.height, pixels: pic.frames[0].pixels.clone() });
            }
            Err(_) => unreadable.push((f.path.clone(), "damaged or not a picture".to_string())),
        }
    }
    progress(files.len(), files.len());
    Decoded { pictures, unreadable, stopped_early }
}

#[derive(Clone, Copy, Debug)]
pub struct SequenceTiming {
    pub fps: f64,
    /// How many frames each picture is held for.
    pub hold: f64,
    pub reverse: bool,
}

/// The pictures as a sprite of equal frames, each shown for `hold` ticks at `fps`.
pub fn sequence_sprite(pics: &[DecodedPicture], t: SequenceTiming) -> Res<Sprite> {
    if pics.is_empty() {
        return Err(Problem::new("There are no pictures to bring in."));
    }
    let list: Vec<&DecodedPicture> = if t.reverse { pics.iter().rev().collect() } else { pics.iter().collect() };
    let mut sizes: Vec<(usize, usize)> = list.iter().map(|p| (p.width, p.height)).collect();
    sizes.sort();
    sizes.dedup();
    let images = on_equal_frames(list.iter().map(|p| RawImage { width: p.width, height: p.height, pixels: p.pixels.clone() }).collect(), Align::Centre);
    let delay = 1000.0 * t.hold / t.fps;
    let mut notes = Vec::new();
    let frames: Vec<SpriteFrame> = images.into_iter().enumerate().map(|(i, image)| SpriteFrame { image, delay: Some(delay), name: Some(base(&list[i].path).to_string()), row: 0 }).collect();
    if sizes.len() > 1 {
        notes.push("The pictures are not all the same size, so smaller ones sit in the middle of the frame.".to_string());
    }
    let (width, height) = (frames[0].image.width, frames[0].image.height);
    let groups = vec![("Frames".to_string(), (0..frames.len()).collect())];
    Ok(Sprite { width, height, frames, tags: Vec::new(), slices: Vec::new(), groups, notes })
}
