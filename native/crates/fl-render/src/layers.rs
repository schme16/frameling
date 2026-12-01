//! Big pixel layers kept on the card as textures, sent only what changed.
//!
//! A pixel layer of a few million pixels is 33 MB at 4K. Handed to Vello as an ordinary image it is sent whole whenever it is
//! a new picture, and Vello's atlas has to find room for the new one beside the old one. Here the card keeps a texture for
//! the layer: when a stroke is lifted, only the rectangles it changed are written into it (the document says which, see
//! `fl_format::blobs`), and Vello is told to look at the texture again. An Undo or a Redo goes the same way back: the links
//! work in both directions, so what differs between two versions of a layer is just as small either way.
//!
//! The texture belongs to whichever version of the layer it was last made to show. A scene that draws two versions of one
//! layer at once (an onion skin of an earlier version) gets a texture for each.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use fl_format::blobs::{Links, Rect};
use vello::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

use crate::pixels::Bitmap;

/// How many layer textures the card keeps (each is the layer's size).
const KEEP: usize = 4;
/// How many links to follow from the version a texture shows to the one wanted.
const HOPS: usize = 6;

struct Entry {
    tex: wgpu::Texture,
    /// What Vello knows the texture as: a stand-in image of the texture's size that is never read, the texture is.
    image: ImageData,
    /// The bytes the texture shows now.
    content: Weak<Vec<u8>>,
    links: Links,
    used: u64,
}

#[derive(Default)]
pub struct LayerTextures {
    entries: Vec<Entry>,
    frame: u64,
    /// What the last scene sent, for the tests and the examples.
    pub last: Sent,
}

/// What the last scene's layers cost the card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    /// Layers that needed nothing: the texture already showed this version.
    pub kept: usize,
    /// Layers sent only the rectangles that differ.
    pub patched: usize,
    /// Layers sent whole.
    pub whole: usize,
    /// Bytes written to the card.
    pub bytes: usize,
}

fn rect_area(r: &[Rect]) -> u64 {
    r.iter().map(|r| (r[2].saturating_sub(r[0])) as u64 * (r[3].saturating_sub(r[1])) as u64).sum()
}

impl LayerTextures {
    /// Gets a texture showing each of the scene's big layers ready, and says which image to draw each with: by the address of the
    /// layer's bytes. A layer with no texture to be had (the scene needs more than are kept) is left out and drawn as an image.
    pub fn prepare<'a>(&mut self, renderer: &mut vello::Renderer, device: &wgpu::Device, queue: &wgpu::Queue, bitmaps: impl Iterator<Item = &'a Arc<Bitmap>>) -> HashMap<usize, ImageData> {
        self.frame += 1;
        self.last = Sent::default();
        let mut out = HashMap::new();
        let mut claimed: HashSet<usize> = HashSet::new();
        let mut seen: HashSet<usize> = HashSet::new();
        for bm in bitmaps {
            let Some(links) = &bm.links else { continue };
            let ptr = Arc::as_ptr(&bm.rgba) as usize;
            if !seen.insert(ptr) {
                continue;
            }
            let (w, h) = (bm.width, bm.height);
            // The texture already showing this version.
            if let Some(i) = (0..self.entries.len()).find(|i| !claimed.contains(i) && self.entries[*i].content.as_ptr() as usize == ptr && self.entries[*i].content.strong_count() > 0) {
                claimed.insert(i);
                self.entries[i].used = self.frame;
                self.entries[i].links = links.clone();
                out.insert(ptr, self.entries[i].image.clone());
                self.last.kept += 1;
                continue;
            }
            // The cheapest texture to bring up to date: one showing a version close to this one.
            let mut best: Option<(usize, Vec<Rect>)> = None;
            for i in 0..self.entries.len() {
                let e = &self.entries[i];
                if claimed.contains(&i) || (e.tex.width(), e.tex.height()) != (w, h) {
                    continue;
                }
                let Some(from) = e.content.upgrade() else { continue };
                let rects = links.between(&from, &bm.rgba, HOPS).or_else(|| e.links.between(&from, &bm.rgba, HOPS)).map(|(r, _)| r);
                if let Some(r) = rects {
                    if best.as_ref().is_none_or(|(_, b)| rect_area(&r) < rect_area(b)) {
                        best = Some((i, r));
                    }
                }
            }
            let total = w as u64 * h as u64;
            if let Some((i, rects)) = best.filter(|(_, r)| rect_area(r) * 2 < total) {
                let mut bytes = 0;
                for r in &rects {
                    bytes += write_rect(queue, &self.entries[i].tex, &bm.rgba, w, *r);
                }
                self.take(i, bm, links, ptr, renderer, &mut claimed);
                out.insert(ptr, self.entries[i].image.clone());
                self.last.patched += 1;
                self.last.bytes += bytes;
                continue;
            }
            // Sent whole: to a texture of this size nobody needs, the least recently used, or a new one.
            let free = (0..self.entries.len()).filter(|i| !claimed.contains(i) && (self.entries[*i].tex.width(), self.entries[*i].tex.height()) == (w, h)).min_by_key(|i| self.entries[*i].used);
            let i = match free {
                Some(i) => i,
                None => {
                    // Room: drop one that is of no use to this scene (another size, or the oldest).
                    if self.entries.len() >= KEEP {
                        let drop = (0..self.entries.len()).filter(|i| !claimed.contains(i)).min_by_key(|i| self.entries[*i].used);
                        match drop {
                            Some(i) => {
                                let e = self.entries.remove(i);
                                renderer.override_image(&e.image, None);
                                claimed = claimed.into_iter().map(|c| if c > i { c - 1 } else { c }).collect();
                            }
                            None => continue,
                        }
                    }
                    self.entries.push(new_entry(device, renderer, w, h));
                    self.entries.len() - 1
                }
            };
            let bytes = write_rect(queue, &self.entries[i].tex, &bm.rgba, w, [0, 0, w, h]);
            self.take(i, bm, links, ptr, renderer, &mut claimed);
            out.insert(ptr, self.entries[i].image.clone());
            self.last.whole += 1;
            self.last.bytes += bytes;
        }
        out
    }

    /// Entry `i` now shows this layer's bytes: Vello is told to read the texture again.
    fn take(&mut self, i: usize, bm: &Arc<Bitmap>, links: &Links, _ptr: usize, renderer: &mut vello::Renderer, claimed: &mut HashSet<usize>) {
        let e = &mut self.entries[i];
        e.content = Arc::downgrade(&bm.rgba);
        e.links = links.clone();
        e.used = self.frame;
        renderer.mark_override_image_dirty(&e.image);
        claimed.insert(i);
    }
}

fn new_entry(device: &wgpu::Device, renderer: &mut vello::Renderer, w: u32, h: u32) -> Entry {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fl-render pixel layer"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    // The picture Vello is given never has its bytes read: the texture stands in for them.
    let stand_in: &'static [u8] = &[];
    let image = ImageData { data: Blob::new(Arc::new(stand_in)), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::Alpha, width: w, height: h };
    renderer.override_image(&image, Some(wgpu::TexelCopyTextureInfoBase { texture: tex.clone(), mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All }));
    Entry { tex, image, content: Weak::new(), links: Links::default(), used: 0 }
}

/// Writes a rectangle of a `w` pixel wide block into the texture. Returns the bytes sent.
fn write_rect(queue: &wgpu::Queue, tex: &wgpu::Texture, bytes: &[u8], w: u32, r: Rect) -> usize {
    let (rw, rh) = (r[2] - r[0], r[3] - r[1]);
    if rw == 0 || rh == 0 {
        return 0;
    }
    let from = (r[1] as usize * w as usize + r[0] as usize) * 4;
    queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d { x: r[0], y: r[1], z: 0 }, aspect: wgpu::TextureAspect::All },
        &bytes[from..],
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None },
        wgpu::Extent3d { width: rw, height: rh, depth_or_array_layers: 1 },
    );
    rw as usize * rh as usize * 4
}
