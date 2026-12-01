//! The pixel steps of shapes into pixels (`src/convert/rasterize.ts`): hard edges, and each chunky pixel taking the colour most of it has.

/// Hard edges: every pixel is wholly painted or wholly empty (a pixel that is half or more covered is painted). Changes the array in place.
pub fn harden_edges(px: &mut [u8], solid_at: u8) {
    for p in px.chunks_exact_mut(4) {
        if p[3] >= solid_at {
            p[3] = 255;
        } else {
            p.copy_from_slice(&[0, 0, 0, 0]);
        }
    }
}

/// Hard edges for chunky pixels: `src` is the picture drawn `sub` times finer than the grid (sw x sh), and each art pixel takes the colour most of
/// its sub-pixels have, painted when half or more of them are. Averaging would smear a thin outline into the colour beside it; this keeps the
/// outline dark where it fills most of a pixel, as a person would.
pub fn mode_pixels(src: &[u8], sw: usize, sh: usize, sub: usize) -> Vec<u8> {
    let (gw, gh) = (sw / sub, sh / sub);
    let mut out = vec![0u8; gw * gh * 4];
    let mut keys = vec![0i32; sub * sub];
    let mut counts = vec![0i32; sub * sub];
    for y in 0..gh {
        for x in 0..gw {
            let (mut used, mut solid) = (0usize, 0usize);
            for dy in 0..sub {
                for dx in 0..sub {
                    let i = ((y * sub + dy) * sw + x * sub + dx) * 4;
                    if src[i + 3] < 128 {
                        continue;
                    }
                    solid += 1;
                    let k = ((src[i] as i32) << 16) | ((src[i + 1] as i32) << 8) | src[i + 2] as i32;
                    let mut j = 0;
                    while j < used && keys[j] != k {
                        j += 1;
                    }
                    if j == used {
                        keys[used] = k;
                        counts[used] = 0;
                        used += 1;
                    }
                    counts[j] += 1;
                }
            }
            if solid * 2 < sub * sub {
                continue;
            }
            let mut best = 0;
            for j in 1..used {
                if counts[j] > counts[best] {
                    best = j;
                }
            }
            let o = (y * gw + x) * 4;
            out[o] = (keys[best] >> 16) as u8;
            out[o + 1] = ((keys[best] >> 8) & 255) as u8;
            out[o + 2] = (keys[best] & 255) as u8;
            out[o + 3] = 255;
        }
    }
    out
}

/// How much finer than the grid a frame is drawn for hard chunky pixels (1 when it is not).
pub fn sub_for(hard: bool, pixel_size: f64, grid_w: f64, grid_h: f64) -> usize {
    if hard && pixel_size >= 2.0 {
        (pixel_size.min(4.0).min((16_000_000.0 / (grid_w * grid_h)).sqrt().floor())).max(1.0) as usize
    } else {
        1
    }
}
