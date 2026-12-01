//! The byte arrays a document keeps outside its Value (pixels, sounds, pictures), by key.
//!
//! A blob is shared, not copied: the store, the undo history, a stroke that starts from it and the renderer all hold the same
//! bytes (`Arc`), so a 33 MB drawing is never copied just to be looked at, started on or put back by Undo. A blob is never
//! changed once it is in: an edit makes a new one.
//!
//! A new blob can say which older one it grew out of and which rectangles of it differ ([`Blobs::insert_derived`]). The card
//! uses that to keep a big pixel layer as a texture and send it only the rectangles that changed, in either direction (a stroke
//! and its Undo).

use std::collections::HashMap;
use std::sync::{Arc, Weak};

/// A block of bytes, shared.
pub type Bytes = Arc<Vec<u8>>;

/// A rectangle of a pixel block: x0, y0, x1, y1, the end exclusive.
pub type Rect = [u32; 4];

/// How many links between blobs are remembered.
const LINKS_MAX: usize = 24;

/// Two blobs of the same size that differ only inside `rects`.
#[derive(Clone, Debug)]
pub struct Link {
    pub a: Weak<Vec<u8>>,
    pub b: Weak<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub rects: Arc<[Rect]>,
}

/// What is known about how blobs differ, kept small: only recent links, and never anything for a blob that is gone.
#[derive(Clone, Debug, Default)]
pub struct Links(pub Arc<Vec<Link>>);

impl Links {
    /// The rectangles that differ between `from` and `to`, following the links (a stroke, then another, or an Undo of both) up to
    /// `hops` of them. None when they are not connected; the block's size is the second value.
    pub fn between(&self, from: &Bytes, to: &Bytes, hops: usize) -> Option<(Vec<Rect>, (u32, u32))> {
        let (pf, pt) = (Arc::as_ptr(from), Arc::as_ptr(to));
        if pf == pt {
            return Some((Vec::new(), (0, 0)));
        }
        // Breadth first from `from`.
        let mut seen = vec![(pf, Vec::<Rect>::new())];
        let mut at = 0;
        let mut depth = vec![0usize];
        while at < seen.len() {
            let (p, rects) = (seen[at].0, seen[at].1.clone());
            let d = depth[at];
            at += 1;
            if d >= hops {
                continue;
            }
            for l in self.0.iter() {
                let (pa, pb) = (Weak::as_ptr(&l.a), Weak::as_ptr(&l.b));
                let next = if pa == p { pb } else if pb == p { pa } else { continue };
                if seen.iter().any(|(q, _)| *q == next) || l.a.strong_count() == 0 || l.b.strong_count() == 0 {
                    continue;
                }
                let mut all = rects.clone();
                all.extend(l.rects.iter().copied());
                if next == pt {
                    return Some((all, (l.width, l.height)));
                }
                seen.push((next, all));
                depth.push(d + 1);
            }
        }
        None
    }
}

/// The bytes of a document, by the key in the `{"$blob": key}` placeholder.
/// Pixel drawings: `drawing:<drawing id>` (RGBA, the painted part only). Sounds and pictures: their zip entry name.
#[derive(Clone, Debug, Default)]
pub struct Blobs {
    map: HashMap<String, Bytes>,
    links: Vec<Link>,
}

impl Blobs {
    pub fn new() -> Blobs {
        Blobs::default()
    }

    pub fn get(&self, key: &str) -> Option<&Vec<u8>> {
        self.map.get(key).map(|b| &**b)
    }

    /// The shared bytes themselves, to hold on to or hand to the card.
    pub fn get_shared(&self, key: &str) -> Option<&Bytes> {
        self.map.get(key)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    pub fn insert(&mut self, key: String, bytes: impl Into<Bytes>) -> Option<Bytes> {
        self.map.insert(key, bytes.into())
    }

    /// A blob that is `from` with the rectangles `rects` changed (same size). `from` is still there afterwards, for Undo.
    pub fn insert_derived(&mut self, key: String, bytes: Bytes, from: &str, width: u32, height: u32, rects: Vec<Rect>) {
        if let Some(old) = self.map.get(from) {
            if old.len() == bytes.len() && !Arc::ptr_eq(old, &bytes) {
                self.links.retain(|l| l.a.strong_count() > 0 && l.b.strong_count() > 0);
                self.links.push(Link { a: Arc::downgrade(old), b: Arc::downgrade(&bytes), width, height, rects: rects.into() });
                if self.links.len() > LINKS_MAX {
                    self.links.remove(0);
                }
            }
        }
        self.map.insert(key, bytes);
    }

    /// The links so far, for whoever draws these blobs.
    pub fn links(&self) -> Links {
        Links(Arc::new(self.links.clone()))
    }

    pub fn remove(&mut self, key: &str) -> Option<Bytes> {
        self.map.remove(key)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.map.keys()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Vec<u8>)> {
        self.map.iter().map(|(k, v)| (k, &**v))
    }

    pub fn values(&self) -> impl Iterator<Item = &Vec<u8>> {
        self.map.values().map(|v| &**v)
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&String) -> bool) {
        self.map.retain(|k, _| keep(k));
    }
}

impl PartialEq for Blobs {
    fn eq(&self, other: &Blobs) -> bool {
        self.map == other.map
    }
}

impl std::ops::Index<&str> for Blobs {
    type Output = Vec<u8>;
    fn index(&self, key: &str) -> &Vec<u8> {
        &self.map[key]
    }
}

impl FromIterator<(String, Vec<u8>)> for Blobs {
    fn from_iter<I: IntoIterator<Item = (String, Vec<u8>)>>(iter: I) -> Self {
        Blobs { map: iter.into_iter().map(|(k, v)| (k, Arc::new(v))).collect(), links: Vec::new() }
    }
}

impl Extend<(String, Vec<u8>)> for Blobs {
    fn extend<I: IntoIterator<Item = (String, Vec<u8>)>>(&mut self, iter: I) {
        self.map.extend(iter.into_iter().map(|(k, v)| (k, Arc::new(v))));
    }
}

impl IntoIterator for Blobs {
    type Item = (String, Bytes);
    type IntoIter = std::collections::hash_map::IntoIter<String, Bytes>;
    fn into_iter(self) -> Self::IntoIter {
        self.map.into_iter()
    }
}

impl Extend<(String, Bytes)> for Blobs {
    fn extend<I: IntoIterator<Item = (String, Bytes)>>(&mut self, iter: I) {
        self.map.extend(iter);
    }
}

impl<const N: usize> From<[(String, Vec<u8>); N]> for Blobs {
    fn from(a: [(String, Vec<u8>); N]) -> Self {
        a.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_finds_the_rectangles_in_both_directions_and_through_a_chain() {
        let mut b = Blobs::new();
        b.insert("a".into(), vec![0u8; 16]);
        let (a, ) = (b.get_shared("a").unwrap().clone(),);
        b.insert_derived("b".into(), Arc::new(vec![1u8; 16]), "a", 2, 2, vec![[0, 0, 1, 1]]);
        let bb = b.get_shared("b").unwrap().clone();
        b.insert_derived("c".into(), Arc::new(vec![2u8; 16]), "b", 2, 2, vec![[1, 1, 2, 2]]);
        let c = b.get_shared("c").unwrap().clone();
        let l = b.links();
        assert_eq!(l.between(&a, &bb, 4).unwrap().0, vec![[0, 0, 1, 1]]);
        assert_eq!(l.between(&bb, &a, 4).unwrap().0, vec![[0, 0, 1, 1]]);
        let (r, size) = l.between(&a, &c, 4).unwrap();
        assert_eq!((r.len(), size), (2, (2, 2)));
        assert!(l.between(&a, &c, 1).is_none());
        // A blob that is gone leaves no way across.
        drop(bb);
        b.remove("b");
        assert!(b.links().between(&a, &c, 4).is_none());
        let other = Arc::new(vec![9u8; 16]);
        assert!(l.between(&a, &other, 4).is_none());
    }
}
