//! What a save keeps from the one before it, so saving a big drawing after a small change doesn't do the whole job again.
//!
//! Two things are kept, both by what they are made from, never by a name or a guess, so a hit is always the answer a fresh
//! save would have given:
//!
//! - **A pixel drawing's picture** (the trimmed rectangle and its PNG), by the pixel block it was made from. A block is never
//!   changed once it is in the document (an edit makes a new one), so the same block with the same size and place is the same
//!   picture. The cache holds a weak link to the block, so it never keeps pixels alive and can't mistake a new block for an old one.
//! - **A stretch of a squeezed entry** (`doc.json` above all), by its bytes. The entry is cut where its own text says to
//!   (a rolling hash over the bytes, so a change moves only the cut next to it), each piece is squeezed on its own, and the
//!   pieces are joined into one deflate stream that every reader opens as it opens any other. A piece that comes round again is
//!   not squeezed again, and the pieces that are new are squeezed on every core at once.
//!
//! Everything kept is for the last few saves only (`GENERATIONS`) and under `BUDGET` bytes, so closing a drawing lets it go.

use flate2::{Compression, Crc};
use rayon::prelude::*;
use std::collections::HashMap;
use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock, Weak, atomic::{AtomicU64, Ordering}};

/// How many saves an unused entry is kept for.
const GENERATIONS: u64 = 8;
/// The most the two caches may hold between them, in bytes.
const BUDGET: usize = 256 << 20;

// ---------------------------------------------------------------- a few cores, not all of them

/// Saving works on a few cores at once (half of them, between two and eight), so a save takes a short burst of a part of the machine
/// and leaves the rest to the window and whatever else is running.
fn pool() -> &'static rayon::ThreadPool {
    static P: OnceLock<rayon::ThreadPool> = OnceLock::new();
    P.get_or_init(|| {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        rayon::ThreadPoolBuilder::new().num_threads((cores / 2).clamp(2, 8)).thread_name(|i| format!("frameling-save-{i}")).build().expect("save threads")
    })
}

/// Asks every saving thread to give back the memory it freed (the allocator keeps each thread's free pages with that thread, so the
/// main thread's own call does not reach them). A big save opens thousands of drawings on these threads, and without this their
/// share of that stays resident until the next save.
pub fn release_on_pool() {
    if let Some(p) = POOL_STARTED.get() {
        let _ = p;
        pool().broadcast(|_| crate::packed::release_memory());
    }
}

static POOL_STARTED: OnceLock<()> = OnceLock::new();

/// Run `f` (and every parallel iterator in it) on the saving threads.
pub fn in_pool<R: Send>(f: impl FnOnce() -> R + Send) -> R {
    let _ = POOL_STARTED.set(());
    pool().install(f)
}

// ---------------------------------------------------------------- the pixel pictures

/// How a drawing's box changed when it was trimmed to its painted part.
#[derive(Clone, Debug, PartialEq)]
pub struct Trimmed {
    pub width: f64,
    pub height: f64,
    pub x: Option<f64>,
    pub y: Option<f64>,
}

/// What came of one pixel drawing: how it was trimmed (None: left whole) and its PNG (None: nothing painted, no picture at all).
#[derive(Debug, PartialEq)]
pub struct PixelPacked {
    pub trimmed: Option<Trimmed>,
    pub png: Option<Vec<u8>>,
}

/// The block's address and the box the drawing had: the same block cut the same way is the same picture.
type PixelKey = (usize, [u64; 4]);

struct PixelEntry {
    block: Weak<Vec<u8>>,
    packed: Arc<PixelPacked>,
    seen: u64,
}

#[derive(Default)]
struct Caches {
    pixels: HashMap<PixelKey, PixelEntry>,
    chunks: HashMap<ChunkKey, ChunkEntry>,
}

/// What the saves of one process remember. Saves share the one from [`SaveCache::global`]; tests make their own.
#[derive(Default)]
pub struct SaveCache(Mutex<Caches>);

static GLOBAL: OnceLock<SaveCache> = OnceLock::new();
static GENERATION: AtomicU64 = AtomicU64::new(1);

impl SaveCache {
    pub fn global() -> &'static SaveCache {
        GLOBAL.get_or_init(Default::default)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Caches> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn pixel_key(block: &Arc<Vec<u8>>, geometry: [f64; 4]) -> PixelKey {
    (Arc::as_ptr(block) as usize, geometry.map(f64::to_bits))
}

impl SaveCache {
    /// The picture kept for `block` cut with this `geometry` (width, height, x, y of the drawing), if there is one.
    pub fn pixel_get(&self, block: &Arc<Vec<u8>>, geometry: [f64; 4], generation: u64) -> Option<Arc<PixelPacked>> {
        let mut c = self.lock();
        let e = c.pixels.get_mut(&pixel_key(block, geometry))?;
        if e.block.strong_count() == 0 || !std::ptr::eq(e.block.as_ptr(), Arc::as_ptr(block)) {
            return None;
        }
        e.seen = generation;
        Some(e.packed.clone())
    }

    /// Keep what was made for `block`.
    pub fn pixel_put(&self, block: &Arc<Vec<u8>>, geometry: [f64; 4], packed: Arc<PixelPacked>, generation: u64) {
        self.lock().pixels.insert(pixel_key(block, geometry), PixelEntry { block: Arc::downgrade(block), packed, seen: generation });
    }

    /// Let go of what the last saves did not use, of pictures whose pixels are gone, and of whatever is over the budget.
    pub fn end_save(&self, generation: u64) {
        let mut c = self.lock();
        let fresh = |seen: u64| seen + GENERATIONS > generation;
        c.pixels.retain(|_, e| fresh(e.seen) && e.block.strong_count() > 0);
        c.chunks.retain(|_, e| fresh(e.seen));
        let size = |c: &Caches| c.pixels.values().map(|e| e.packed.png.as_ref().map_or(0, Vec::len)).sum::<usize>() + c.chunks.values().map(|e| e.data.len()).sum::<usize>();
        if size(&c) <= BUDGET {
            return;
        }
        // Over budget: the least recently used go first.
        let mut ages: Vec<u64> = c.pixels.values().map(|e| e.seen).chain(c.chunks.values().map(|e| e.seen)).collect();
        ages.sort_unstable();
        ages.dedup();
        for cutoff in ages {
            c.pixels.retain(|_, e| e.seen > cutoff);
            c.chunks.retain(|_, e| e.seen > cutoff);
            if size(&c) <= BUDGET {
                break;
            }
        }
    }

    /// How much is held: (pictures, stretches), for the tests and the bench.
    pub fn held(&self) -> (usize, usize) {
        let c = self.lock();
        (c.pixels.len(), c.chunks.len())
    }

    /// How many bytes the kept stretches hold, and how much room they have taken (for the bench).
    pub fn held_bytes(&self) -> (usize, usize) {
        let c = self.lock();
        (c.chunks.values().map(|e| e.data.len()).sum(), c.chunks.values().map(|e| e.data.capacity()).sum())
    }

    /// Forget everything kept (the bench's first-save numbers).
    pub fn forget_all(&self) {
        let mut c = self.lock();
        c.pixels.clear();
        c.chunks.clear();
    }
}

/// The number of this save, for knowing what the cache has not been asked for in a while.
pub fn begin_save() -> u64 {
    GENERATION.fetch_add(1, Ordering::Relaxed)
}

// ---------------------------------------------------------------- squeezed entries in pieces

/// Pieces are cut around this long (a power of two), never under `MIN_PIECE` or over `MAX_PIECE`.
const PIECE_BITS: u32 = 18;
const MIN_PIECE: usize = 64 << 10;
const MAX_PIECE: usize = 1 << 20;
/// An entry shorter than this is squeezed in one go, with nothing kept.
const PIECED_FROM: usize = 1 << 20;
/// What `ZIP_LEVEL` is in `save.rs`.
const LEVEL: u32 = 6;

/// A piece's name: two hashes of its bytes, its length and its CRC. Not a guess: four independent checks must all agree.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ChunkKey {
    h: [u64; 2],
    len: u32,
    crc: u32,
}

struct ChunkEntry {
    /// The piece squeezed and flushed to a byte boundary, with no end mark.
    data: Arc<Vec<u8>>,
    seen: u64,
}

fn gear() -> &'static [u64; 256] {
    static G: OnceLock<[u64; 256]> = OnceLock::new();
    G.get_or_init(|| {
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let mut t = [0u64; 256];
        for v in t.iter_mut() {
            // splitmix64
            x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            *v = z ^ (z >> 31);
        }
        t
    })
}

/// Where each piece ends. A cut falls where a hash of the 64 bytes before it has its top bits clear, so it depends on those bytes
/// and nothing else: change one number and only the cut next to it can move.
pub fn cut_points(data: &[u8]) -> Vec<usize> {
    let g = gear();
    let mut ends = Vec::new();
    let mut start = 0;
    let mask = !0u64 << (64 - PIECE_BITS);
    while data.len() - start > MAX_PIECE {
        let limit = start + MAX_PIECE;
        // The hash of 64 bytes only needs those 64 bytes: begin that far before the first place a cut may fall.
        let mut h = 0u64;
        let mut end = limit;
        let from = start + MIN_PIECE - 64;
        for (i, &b) in data[from..limit].iter().enumerate() {
            h = (h << 1).wrapping_add(g[b as usize]);
            if i >= 63 && h & mask == 0 {
                end = from + i + 1;
                break;
            }
        }
        ends.push(end);
        start = end;
    }
    ends.push(data.len());
    ends
}

fn hash128(data: &[u8]) -> [u64; 2] {
    let (mut a, mut b) = (0x243f_6a88_85a3_08d3u64 ^ data.len() as u64, 0x1319_8a2e_0370_7344u64);
    let mut words = data.chunks_exact(8);
    for w in &mut words {
        let w = u64::from_le_bytes(w.try_into().unwrap());
        a = (a ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(31);
        b = (b.wrapping_add(w)).wrapping_mul(0xc2b2_ae3d_27d4_eb4f) ^ (b >> 29);
    }
    let mut tail = [0u8; 8];
    let rest = words.remainder();
    tail[..rest.len()].copy_from_slice(rest);
    let w = u64::from_le_bytes(tail);
    a = (a ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(31);
    b = (b.wrapping_add(w)).wrapping_mul(0xc2b2_ae3d_27d4_eb4f) ^ (b >> 29);
    let fin = |mut z: u64| {
        z = (z ^ (z >> 33)).wrapping_mul(0xff51_afd7_ed55_8ccd);
        z = (z ^ (z >> 33)).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        z ^ (z >> 33)
    };
    [fin(a ^ b.rotate_left(17)), fin(b.wrapping_add(a))]
}

fn crc_of(data: &[u8]) -> u32 {
    let mut c = Crc::new();
    c.update(data);
    c.sum()
}

/// `data` squeezed as a stretch of a longer stream: flushed to a byte boundary, not marked as the end.
fn squeeze_piece(data: &[u8]) -> Result<Vec<u8>, std::io::Error> {
    let mut enc = flate2::write::DeflateEncoder::new(Vec::with_capacity(data.len() / 4 + 64), Compression::new(LEVEL));
    enc.write_all(data)?;
    enc.flush()?;
    // Copied to a block of its own size: the one it was made in has room for a much bigger result, and a block of a piece kept for
    // the next save sat in the allocator's pages and held each of them (about 70 MB of them for a big document) for as long as it was kept.
    Ok(enc.get_ref().as_slice().to_vec())
}

/// An empty block that ends the stream: final, fixed codes, nothing in it.
const END_MARK: [u8; 2] = [0x03, 0x00];

/// `data` as a deflate stream, and its CRC. Long entries go in pieces; see the top of this file. The same bytes always give the
/// same stream, kept pieces or not.
pub fn squeeze(cache: &SaveCache, data: &[u8], generation: u64) -> Result<(Vec<u8>, u32), std::io::Error> {
    if data.len() < PIECED_FROM {
        let mut out = squeeze_piece(data)?;
        out.extend_from_slice(&END_MARK);
        return Ok((out, crc_of(data)));
    }
    let mut start = 0;
    let pieces: Vec<&[u8]> = cut_points(data).into_iter().map(|end| { let p = &data[start..end]; start = end; p }).collect();
    // Name every piece (on every core), then ask the cache about them all at once.
    let keys: Vec<ChunkKey> = pieces.par_iter().map(|p| ChunkKey { h: hash128(p), len: p.len() as u32, crc: crc_of(p) }).collect();
    let mut found: Vec<Option<Arc<Vec<u8>>>> = {
        let mut c = cache.lock();
        keys.iter()
            .map(|k| {
                c.chunks.get_mut(k).map(|e| {
                    e.seen = generation;
                    e.data.clone()
                })
            })
            .collect()
    };
    let todo: Vec<usize> = (0..pieces.len()).filter(|&i| found[i].is_none()).collect();
    let made: Vec<Result<Arc<Vec<u8>>, std::io::Error>> = todo.par_iter().map(|&i| squeeze_piece(pieces[i]).map(Arc::new)).collect();
    {
        let mut c = cache.lock();
        for (&i, m) in todo.iter().zip(made) {
            let d = m?;
            c.chunks.insert(keys[i], ChunkEntry { data: d.clone(), seen: generation });
            found[i] = Some(d);
        }
    }
    let mut out = Vec::with_capacity(found.iter().flatten().map(|d| d.len()).sum::<usize>() + 2);
    for d in found.into_iter().flatten() {
        out.extend_from_slice(&d);
    }
    out.extend_from_slice(&END_MARK);
    // The CRC of the whole is the pieces' CRCs joined, but one pass over the bytes is a few milliseconds.
    Ok((out, crc_of(data)))
}

/// How many stretches `squeeze` would cut `data` into.
pub fn piece_count(data: &[u8]) -> usize {
    if data.len() < PIECED_FROM { 1 } else { cut_points(data).len() }
}

// ---------------------------------------------------------------- the zip itself

/// One entry ready to go in the zip: `method` 0 is the bytes as they are, 8 is deflate.
pub struct Part<'a> {
    pub name: &'a str,
    pub method: u16,
    pub crc: u32,
    pub size: u64,
    pub data: std::borrow::Cow<'a, [u8]>,
}

/// A zip file of `parts`, or None when it would need Zip64 (more than 65,534 entries, or a size past 4 GB), which the caller
/// writes the long way. `time` is the DOS time and date every entry carries.
pub fn write_zip(parts: &[Part<'_>], (dos_time, dos_date): (u16, u16)) -> Option<Vec<u8>> {
    const BIG: u64 = 0xF000_0000;
    let total: u64 = parts.iter().map(|p| p.data.len() as u64 + p.name.len() as u64 * 2 + 100).sum();
    if parts.len() > 65_534 || total > BIG || parts.iter().any(|p| p.size > BIG || p.name.len() > 65_535) {
        return None;
    }
    let mut out = Vec::with_capacity(total as usize);
    let mut offsets = Vec::with_capacity(parts.len());
    let put16 = |o: &mut Vec<u8>, v: u16| o.extend_from_slice(&v.to_le_bytes());
    let put32 = |o: &mut Vec<u8>, v: u32| o.extend_from_slice(&v.to_le_bytes());
    for p in parts {
        offsets.push(out.len() as u32);
        put32(&mut out, 0x0403_4b50);
        put16(&mut out, 20);
        put16(&mut out, 0x0800);
        put16(&mut out, p.method);
        put16(&mut out, dos_time);
        put16(&mut out, dos_date);
        put32(&mut out, p.crc);
        put32(&mut out, p.data.len() as u32);
        put32(&mut out, p.size as u32);
        put16(&mut out, p.name.len() as u16);
        put16(&mut out, 0);
        out.extend_from_slice(p.name.as_bytes());
        out.extend_from_slice(&p.data);
    }
    let dir_at = out.len();
    for (p, &at) in parts.iter().zip(&offsets) {
        put32(&mut out, 0x0201_4b50);
        put16(&mut out, 20);
        put16(&mut out, 20);
        put16(&mut out, 0x0800);
        put16(&mut out, p.method);
        put16(&mut out, dos_time);
        put16(&mut out, dos_date);
        put32(&mut out, p.crc);
        put32(&mut out, p.data.len() as u32);
        put32(&mut out, p.size as u32);
        put16(&mut out, p.name.len() as u16);
        put16(&mut out, 0);
        put16(&mut out, 0);
        put16(&mut out, 0);
        put16(&mut out, 0);
        put32(&mut out, 0);
        put32(&mut out, at);
        out.extend_from_slice(p.name.as_bytes());
    }
    let dir_len = out.len() - dir_at;
    put32(&mut out, 0x0605_4b50);
    put16(&mut out, 0);
    put16(&mut out, 0);
    put16(&mut out, parts.len() as u16);
    put16(&mut out, parts.len() as u16);
    put32(&mut out, dir_len as u32);
    put32(&mut out, dir_at as u32);
    put16(&mut out, 0);
    Some(out)
}

/// A kept entry's CRC and size, for a `Part` that is stored as it is.
pub fn stored_part<'a>(name: &'a str, data: &'a [u8]) -> Part<'a> {
    Part { name, method: 0, crc: crc_of(data), size: data.len() as u64, data: data.into() }
}

/// A `Part` squeezed from `bytes`.
pub fn squeezed_part<'a>(cache: &SaveCache, name: &'a str, bytes: &[u8], generation: u64) -> Result<Part<'a>, std::io::Error> {
    let (data, crc) = squeeze(cache, bytes, generation)?;
    Ok(Part { name, method: 8, crc, size: bytes.len() as u64, data: data.into() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    /// Something JSON-shaped and long, so the pieces have real text in them.
    fn text(n: usize, seed: u64) -> Vec<u8> {
        let mut s = String::from("{\"drawings\":{");
        let mut x = seed;
        let mut i = 0;
        while s.len() < n {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            s.push_str(&format!("\"d{i}\":{{\"id\":\"d{i}\",\"shapes\":[{{\"type\":\"stroke\",\"points\":[{},{},{}]}}]}},", x >> 40, (x >> 20) & 0xfffff, x & 0xfffff));
            i += 1;
        }
        s.push_str("\"end\":0}}");
        s.into_bytes()
    }

    fn inflate(stream: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        flate2::read::DeflateDecoder::new(stream).read_to_end(&mut out).unwrap();
        out
    }

    #[test]
    fn a_squeezed_entry_opens_as_what_it_was() {
        let c = SaveCache::default();
        for n in [0, 10, 5_000, PIECED_FROM - 1, PIECED_FROM, 700_000, 3_000_000] {
            let data = text(n, n as u64);
            let (stream, crc) = squeeze(&c, &data, begin_save()).unwrap();
            assert_eq!(inflate(&stream), data, "{n} bytes");
            assert_eq!(crc, crc_of(&data));
        }
    }

    #[test]
    fn the_same_bytes_squeeze_to_the_same_stream_with_or_without_the_cache() {
        let c = SaveCache::default();
        let data = text(2_000_000, 7);
        
        let first = squeeze(&c, &data, begin_save()).unwrap();
        let (_, pieces) = c.held();
        assert!(pieces > 4, "{pieces} pieces");
        let again = squeeze(&c, &data, begin_save()).unwrap();
        assert_eq!(first, again);
    }

    #[test]
    fn a_small_change_squeezes_only_the_piece_it_is_in() {
        let c = SaveCache::default();
        let data = text(3_000_000, 11);
        
        squeeze(&c, &data, begin_save()).unwrap();
        let (_, before) = c.held();
        // One digit changed in the middle, one digit added near the start.
        let mut changed = data.clone();
        let mid = changed.len() / 2;
        changed[mid] = if changed[mid] == b'7' { b'8' } else { b'7' };
        changed.insert(1000, b'1');
        let (stream, _) = squeeze(&c, &changed, begin_save()).unwrap();
        assert_eq!(inflate(&stream), changed);
        let (_, after) = c.held();
        assert!(after - before <= 4, "{} new pieces", after - before);
    }

    #[test]
    fn pieces_keep_their_size_between_the_limits() {
        let data = text(2_000_000, 3);
        let ends = cut_points(&data);
        let mut at = 0;
        for (i, &e) in ends.iter().enumerate() {
            let len = e - at;
            assert!(len <= MAX_PIECE);
            if i + 1 < ends.len() {
                assert!(len >= MIN_PIECE);
            }
            at = e;
        }
        assert_eq!(at, data.len());
    }

    #[test]
    fn a_flat_run_of_bytes_still_cuts_at_the_largest() {
        let c = SaveCache::default();
        let data = vec![b'a'; 3_000_000];
        let ends = cut_points(&data);
        assert!(ends.iter().all(|&e| e <= data.len()));
        assert_eq!(*ends.last().unwrap(), data.len());
        let (stream, _) = squeeze(&c, &data, begin_save()).unwrap();
        assert_eq!(inflate(&stream), data);
    }

    #[test]
    fn the_zip_opens_with_the_zip_crate() {
        let c = SaveCache::default();
        let big = text(2_000_000, 5);
        let parts = vec![
            squeezed_part(&c, "doc.json", &big, begin_save()).unwrap(),
            stored_part("pixels/a.png", &[1, 2, 3, 4, 5]),
            squeezed_part(&c, "small.json", b"{\"a\":1}", begin_save()).unwrap(),
            stored_part("empty", &[]),
            squeezed_part(&c, "nothing.json", b"", begin_save()).unwrap(),
            stored_part("naïve/ü.txt", b"x"),
        ];
        let zip = write_zip(&parts, (0x6000, 0x5a21)).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
        assert_eq!(z.len(), 6);
        let mut read = |name: &str| {
            let mut f = z.by_name(name).unwrap();
            let mut v = Vec::new();
            f.read_to_end(&mut v).unwrap();
            v
        };
        assert_eq!(read("doc.json"), big);
        assert_eq!(read("pixels/a.png"), vec![1, 2, 3, 4, 5]);
        assert_eq!(read("small.json"), b"{\"a\":1}");
        assert_eq!(read("empty"), Vec::<u8>::new());
        assert_eq!(read("nothing.json"), Vec::<u8>::new());
        assert_eq!(read("naïve/ü.txt"), b"x");
    }

    #[test]
    fn the_cache_lets_go_of_what_it_was_not_asked_for() {
        
        let c = SaveCache::default();
        let g = begin_save();
        let block = Arc::new(vec![0u8; 16]);
        c.pixel_put(&block, [1.0, 2.0, 0.0, 0.0], Arc::new(PixelPacked { trimmed: None, png: Some(vec![1, 2, 3]) }), g);
        assert!(c.pixel_get(&block, [1.0, 2.0, 0.0, 0.0], g).is_some());
        assert!(c.pixel_get(&block, [1.0, 3.0, 0.0, 0.0], g).is_none(), "another size is another picture");
        // The same address after the block is gone is not the old block.
        c.end_save(g);
        assert_eq!(c.held().0, 1);
        drop(block);
        c.end_save(g + 1);
        assert_eq!(c.held().0, 0);
    }
}
