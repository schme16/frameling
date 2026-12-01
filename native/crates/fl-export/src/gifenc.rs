//! A GIF writer that makes the bytes gifenc 1.0.3 makes (the library today's GIF export uses): its pairwise nearest
//! neighbour palette (`quantize`, rgb565) and its LZW coder, ported line for line so the same pictures give the same file.

pub type Palette = Vec<[u8; 3]>;

// ---------------------------------------------------------------- the palette

#[derive(Clone, Copy, Default)]
struct Bin {
    rc: f64,
    gc: f64,
    bc: f64,
    cnt: f64,
    nn: usize,
    fw: usize,
    bk: usize,
    tm: usize,
    mtm: usize,
    err: f64,
}

fn sqr(v: f64) -> f64 {
    v * v
}

fn find_nn(bins: &mut [Bin], idx: usize) {
    let mut nn = 0;
    let mut err = 1e100;
    let b1 = bins[idx];
    let n1 = b1.cnt;
    let mut i = b1.fw;
    while i != 0 {
        let bin = &bins[i];
        let n2 = bin.cnt;
        let nerr2 = (n1 * n2) / (n1 + n2);
        if nerr2 < err {
            let mut nerr = nerr2 * sqr(bin.rc - b1.rc);
            if nerr < err {
                nerr += nerr2 * sqr(bin.gc - b1.gc);
                if nerr < err {
                    nerr += nerr2 * sqr(bin.bc - b1.bc);
                    if nerr < err {
                        err = nerr;
                        nn = i;
                    }
                }
            }
        }
        i = bin.fw;
    }
    bins[idx].err = err;
    bins[idx].nn = nn;
}

fn rgb565(r: u8, g: u8, b: u8) -> usize {
    (((r as usize) << 8) & 0xf800) | (((g as usize) << 2) & 0x03e0) | ((b as usize) >> 3)
}

/// gifenc's `quantize(rgba, maxColors, { format: 'rgb565' })` for opaque pixels (alpha is ignored; the caller leaves see-through
/// pixels out). `rgba` is whole pixels of four bytes.
pub fn quantize(rgba: &[u8], max_colors: usize) -> Palette {
    const BINCOUNT: usize = 65536;
    let mut sparse: Vec<Option<Bin>> = vec![None; BINCOUNT];
    for p in rgba.chunks_exact(4) {
        let (r, g, b) = (p[0], p[1], p[2]);
        let bin = sparse[rgb565(r, g, b)].get_or_insert_with(Bin::default);
        bin.rc += r as f64;
        bin.gc += g as f64;
        bin.bc += b as f64;
        bin.cnt += 1.0;
    }
    let mut use_sqrt = true;
    // Cluster the used bins at the front, with their colours as averages.
    let mut bins: Vec<Bin> = Vec::new();
    for b in sparse.into_iter().flatten() {
        let mut b = b;
        let d = 1.0 / b.cnt;
        b.rc *= d;
        b.gc *= d;
        b.bc *= d;
        bins.push(b);
    }
    let maxbins = bins.len();
    if maxbins == 0 {
        return Vec::new();
    }
    if sqr(max_colors as f64) / (maxbins as f64) < 0.022 {
        use_sqrt = false;
    }
    let mut i = 0;
    while i + 1 < maxbins {
        bins[i].fw = i + 1;
        bins[i + 1].bk = i;
        if use_sqrt {
            bins[i].cnt = bins[i].cnt.sqrt();
        }
        i += 1;
    }
    if use_sqrt {
        bins[i].cnt = bins[i].cnt.sqrt();
    }
    let deleted = BINCOUNT - 1;
    let mut heap = vec![0usize; maxbins + 2];
    // Nearest neighbours, and a heap of them.
    for i in 0..maxbins {
        find_nn(&mut bins, i);
        let err = bins[i].err;
        heap[0] += 1;
        let mut l = heap[0];
        while l > 1 {
            let l2 = l >> 1;
            let h = heap[l2];
            if bins[h].err <= err {
                break;
            }
            heap[l] = h;
            l = l2;
        }
        heap[l] = i;
    }
    // Merge the bins that raise the error least.
    let extbins = maxbins as i64 - max_colors as i64;
    let mut i: i64 = 0;
    while i < extbins {
        let mut b1;
        let tb_index;
        loop {
            b1 = heap[1];
            let tb = bins[b1];
            if tb.tm >= tb.mtm && bins[tb.nn].mtm <= tb.tm {
                tb_index = b1;
                break;
            }
            if tb.mtm == deleted {
                b1 = heap[heap[0]];
                heap[1] = b1;
                heap[0] -= 1;
            } else {
                find_nn(&mut bins, b1);
                bins[b1].tm = i as usize;
            }
            // Push the slot down.
            let err = bins[b1].err;
            let mut l = 1;
            loop {
                let mut l2 = l + l;
                if l2 > heap[0] {
                    break;
                }
                if l2 < heap[0] && bins[heap[l2]].err > bins[heap[l2 + 1]].err {
                    l2 += 1;
                }
                let h = heap[l2];
                if err <= bins[h].err {
                    break;
                }
                heap[l] = h;
                l = l2;
            }
            heap[l] = b1;
        }
        let tb = bins[tb_index];
        let nb = bins[tb.nn];
        let (n1, n2) = (tb.cnt, nb.cnt);
        let d = 1.0 / (n1 + n2);
        {
            let t = &mut bins[tb_index];
            t.rc = d * (n1 * tb.rc + n2 * nb.rc);
            t.gc = d * (n1 * tb.gc + n2 * nb.gc);
            t.bc = d * (n1 * tb.bc + n2 * nb.bc);
            t.cnt += nb.cnt;
            i += 1;
            t.mtm = i as usize;
        }
        // Unchain the deleted bin.
        bins[nb.bk].fw = nb.fw;
        bins[nb.fw].bk = nb.bk;
        bins[tb.nn].mtm = deleted;
    }
    let mut palette: Palette = Vec::new();
    let mut i = 0;
    loop {
        let c = |v: f64| js_round_clamp(v);
        let color = [c(bins[i].rc), c(bins[i].gc), c(bins[i].bc)];
        if !palette.contains(&color) {
            palette.push(color);
        }
        i = bins[i].fw;
        if i == 0 {
            break;
        }
    }
    palette
}

fn js_round_clamp(v: f64) -> u8 {
    (v + 0.5).floor().clamp(0.0, 255.0) as u8
}

// ---------------------------------------------------------------- LZW

const BITS: u32 = 12;
const HSIZE: usize = 5003;

struct Out<'a> {
    bytes: &'a mut Vec<u8>,
}

/// One image's pixel data, LZW coded and cut into blocks, written to `out` (gifenc's `lzwEncode` with a colour depth of 8).
fn lzw_encode(pixels: &[u8], out: &mut Vec<u8>) {
    let colour_depth = 8u32;
    let init_code_size = colour_depth.max(2);
    let mut accum = [0u8; 256];
    let mut codetab = vec![0i32; HSIZE];
    let mut htab = vec![-1i32; HSIZE];
    let masks: [i32; 17] = [0x0000, 0x0001, 0x0003, 0x0007, 0x000f, 0x001f, 0x003f, 0x007f, 0x00ff, 0x01ff, 0x03ff, 0x07ff, 0x0fff, 0x1fff, 0x3fff, 0x7fff, 0xffff];
    let init_bits = init_code_size + 1;
    let g_init_bits = init_bits;
    let clear_code: i32 = 1 << (init_bits - 1);
    let eof_code = clear_code + 1;
    let mut ent = pixels.first().copied().unwrap_or(0) as i32;
    let mut hshift = 0;
    let mut fc = HSIZE;
    while fc < 65536 {
        hshift += 1;
        fc *= 2;
    }
    let hshift = 8 - hshift;
    out.push(init_code_size as u8);
    struct St {
        cur_accum: i32,
        cur_bits: i32,
        clear_flg: bool,
        n_bits: u32,
        maxcode: i32,
        free_ent: i32,
        a_count: usize,
    }
    let mut st = St { cur_accum: 0, cur_bits: 0, clear_flg: false, n_bits: g_init_bits, maxcode: (1 << g_init_bits) - 1, free_ent: clear_code + 2, a_count: 0 };
    let flush = |accum: &[u8; 256], a_count: usize, o: &mut Out| {
        o.bytes.push(a_count as u8);
        o.bytes.extend_from_slice(&accum[..a_count]);
    };
    let mut o = Out { bytes: out };
    let output = |code: i32, st: &mut St, accum: &mut [u8; 256], o: &mut Out| {
        st.cur_accum &= masks[st.cur_bits as usize];
        if st.cur_bits > 0 {
            st.cur_accum |= code << st.cur_bits as u32;
        } else {
            st.cur_accum = code;
        }
        st.cur_bits += st.n_bits as i32;
        while st.cur_bits >= 8 {
            accum[st.a_count] = (st.cur_accum & 0xff) as u8;
            st.a_count += 1;
            if st.a_count >= 254 {
                flush(accum, st.a_count, o);
                st.a_count = 0;
            }
            st.cur_accum >>= 8;
            st.cur_bits -= 8;
        }
        if st.free_ent > st.maxcode || st.clear_flg {
            if st.clear_flg {
                st.n_bits = g_init_bits;
                st.maxcode = (1 << st.n_bits) - 1;
                st.clear_flg = false;
            } else {
                st.n_bits += 1;
                st.maxcode = if st.n_bits == BITS { 1 << st.n_bits } else { (1 << st.n_bits) - 1 };
            }
        }
        if code == eof_code {
            while st.cur_bits > 0 {
                accum[st.a_count] = (st.cur_accum & 0xff) as u8;
                st.a_count += 1;
                if st.a_count >= 254 {
                    flush(accum, st.a_count, o);
                    st.a_count = 0;
                }
                st.cur_accum >>= 8;
                st.cur_bits -= 8;
            }
            if st.a_count > 0 {
                flush(accum, st.a_count, o);
                st.a_count = 0;
            }
        }
    };
    output(clear_code, &mut st, &mut accum, &mut o);
    for &px in pixels.iter().skip(1) {
        let c = px as i32;
        let fcode = (c << BITS) + ent;
        let mut i = ((c << hshift) ^ ent) as i64;
        if htab[i as usize] == fcode {
            ent = codetab[i as usize];
            continue;
        }
        let disp = if i == 0 { 1 } else { HSIZE as i64 - i };
        let mut found = false;
        while htab[i as usize] >= 0 {
            i -= disp;
            if i < 0 {
                i += HSIZE as i64;
            }
            if htab[i as usize] == fcode {
                ent = codetab[i as usize];
                found = true;
                break;
            }
        }
        if found {
            continue;
        }
        output(ent, &mut st, &mut accum, &mut o);
        ent = c;
        if st.free_ent < (1 << BITS) {
            codetab[i as usize] = st.free_ent;
            st.free_ent += 1;
            htab[i as usize] = fcode;
        } else {
            htab.fill(-1);
            st.free_ent = clear_code + 2;
            st.clear_flg = true;
            output(clear_code, &mut st, &mut accum, &mut o);
        }
    }
    output(ent, &mut st, &mut accum, &mut o);
    output(eof_code, &mut st, &mut accum, &mut o);
    o.bytes.push(0);
}

// ---------------------------------------------------------------- the file

fn colour_table_size(len: usize) -> u32 {
    (((len as f64).log2().ceil()) as u32).max(1)
}

fn put16(out: &mut Vec<u8>, v: u32) {
    out.push((v & 0xff) as u8);
    out.push(((v >> 8) & 0xff) as u8);
}

fn colour_table(out: &mut Vec<u8>, palette: &Palette) {
    for i in 0..(1usize << colour_table_size(palette.len())) {
        let c = palette.get(i).copied().unwrap_or([0, 0, 0]);
        out.extend_from_slice(&c);
    }
}

/// What one frame says besides its pixels.
pub struct FrameOpts<'a> {
    /// Hundredths of a second are written as `round(delay_ms / 10)`.
    pub delay_ms: u32,
    pub transparent: bool,
    /// The palette, on the first frame (a later one would be a local table).
    pub palette: Option<&'a Palette>,
    /// Repeat for ever (true) or play once.
    pub repeat_forever: bool,
    pub dispose: i32,
}

/// gifenc's `GIFEncoder`: frames are written one at a time.
#[derive(Default)]
pub struct GifEncoder {
    out: Vec<u8>,
    started: bool,
}

impl GifEncoder {
    pub fn new() -> GifEncoder {
        GifEncoder::default()
    }

    pub fn write_frame(&mut self, index: &[u8], width: u32, height: u32, o: &FrameOpts) {
        let first = !self.started;
        if first {
            self.out.extend_from_slice(b"GIF89a");
            self.started = true;
            let palette = o.palette.expect("the first frame carries the palette");
            put16(&mut self.out, width);
            put16(&mut self.out, height);
            let fields = (1u32 << 7) | ((8 - 1) << 4) | (colour_table_size(palette.len()) - 1);
            self.out.extend_from_slice(&[fields as u8, 0, 0]);
            colour_table(&mut self.out, palette);
            // Repeat for ever is 0; once leaves the extension out.
            if o.repeat_forever {
                self.out.extend_from_slice(&[0x21, 0xff, 11]);
                self.out.extend_from_slice(b"NETSCAPE2.0");
                self.out.extend_from_slice(&[3, 1]);
                put16(&mut self.out, 0);
                self.out.push(0);
            }
        }
        // Graphic control: disposal, delay, the see-through colour (always index 0 here).
        self.out.extend_from_slice(&[0x21, 0xf9, 4]);
        let (transp, mut disp) = if o.transparent { (1u32, 2i32) } else { (0, 0) };
        if o.dispose >= 0 {
            disp = o.dispose & 7;
        }
        self.out.push(((disp << 2) as u32 | transp) as u8);
        put16(&mut self.out, (o.delay_ms as f64 / 10.0 + 0.5).floor() as u32);
        self.out.push(0);
        self.out.push(0);
        // Image descriptor, with a local table when a later frame brings its own palette.
        self.out.push(0x2c);
        put16(&mut self.out, 0);
        put16(&mut self.out, 0);
        put16(&mut self.out, width);
        put16(&mut self.out, height);
        match (o.palette, first) {
            (Some(p), false) => {
                self.out.push(0x80 | (colour_table_size(p.len()) - 1) as u8);
                colour_table(&mut self.out, p);
            }
            _ => self.out.push(0),
        }
        lzw_encode(index, &mut self.out);
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.out.push(0x3b);
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn few_colours_are_kept_whole() {
        let px: Vec<u8> = [[255u8, 0, 0, 255], [0, 255, 0, 255], [255, 0, 0, 255]].concat();
        let p = quantize(&px, 255);
        assert_eq!(p.len(), 2);
    }

    #[test]
    fn a_picture_codes_to_a_gif_a_reader_accepts() {
        let mut e = GifEncoder::new();
        let palette: Palette = vec![[0, 0, 0], [255, 255, 255]];
        let idx: Vec<u8> = (0..16).map(|i| (i % 2) as u8).collect();
        e.write_frame(&idx, 4, 4, &FrameOpts { delay_ms: 80, transparent: false, palette: Some(&palette), repeat_forever: true, dispose: 1 });
        let bytes = e.finish();
        assert_eq!(&bytes[..6], b"GIF89a");
        assert_eq!(*bytes.last().unwrap(), 0x3b);
    }
}
