//! Shewchuk's adaptive orient2d, as the npm package robust-predicates writes it (polygon-clipping uses only the sign).
//! Same operations in the same order, so the answer is the same bit for bit.

const EPSILON: f64 = 1.1102230246251565e-16;
const SPLITTER: f64 = 134217729.0;
const RESULTERRBOUND: f64 = (3.0 + 8.0 * EPSILON) * EPSILON;
const CCWERRBOUND_A: f64 = (3.0 + 16.0 * EPSILON) * EPSILON;
const CCWERRBOUND_B: f64 = (2.0 + 12.0 * EPSILON) * EPSILON;
const CCWERRBOUND_C: f64 = (9.0 + 64.0 * EPSILON) * EPSILON * EPSILON;

/// Reads an element the way JS does: past the end is NaN (undefined), which the callers never act on.
fn at(e: &[f64], i: usize) -> f64 {
    if i < e.len() { e[i] } else { f64::NAN }
}

/// fast_expansion_sum_zeroelim
fn sum(elen: usize, e: &[f64], flen: usize, f: &[f64], h: &mut [f64]) -> usize {
    let mut enow = at(e, 0);
    let mut fnow = at(f, 0);
    let mut eindex = 0usize;
    let mut findex = 0usize;
    let mut q: f64;
    let mut qnew: f64;
    let mut hh: f64;
    let mut bvirt: f64;
    if (fnow > enow) == (fnow > -enow) {
        q = enow;
        eindex += 1;
        enow = at(e, eindex);
    } else {
        q = fnow;
        findex += 1;
        fnow = at(f, findex);
    }
    let mut hindex = 0usize;
    if eindex < elen && findex < flen {
        if (fnow > enow) == (fnow > -enow) {
            qnew = enow + q;
            hh = q - (qnew - enow);
            eindex += 1;
            enow = at(e, eindex);
        } else {
            qnew = fnow + q;
            hh = q - (qnew - fnow);
            findex += 1;
            fnow = at(f, findex);
        }
        q = qnew;
        if hh != 0.0 {
            h[hindex] = hh;
            hindex += 1;
        }
        while eindex < elen && findex < flen {
            if (fnow > enow) == (fnow > -enow) {
                qnew = q + enow;
                bvirt = qnew - q;
                hh = q - (qnew - bvirt) + (enow - bvirt);
                eindex += 1;
                enow = at(e, eindex);
            } else {
                qnew = q + fnow;
                bvirt = qnew - q;
                hh = q - (qnew - bvirt) + (fnow - bvirt);
                findex += 1;
                fnow = at(f, findex);
            }
            q = qnew;
            if hh != 0.0 {
                h[hindex] = hh;
                hindex += 1;
            }
        }
    }
    while eindex < elen {
        qnew = q + enow;
        bvirt = qnew - q;
        hh = q - (qnew - bvirt) + (enow - bvirt);
        eindex += 1;
        enow = at(e, eindex);
        q = qnew;
        if hh != 0.0 {
            h[hindex] = hh;
            hindex += 1;
        }
    }
    while findex < flen {
        qnew = q + fnow;
        bvirt = qnew - q;
        hh = q - (qnew - bvirt) + (fnow - bvirt);
        findex += 1;
        fnow = at(f, findex);
        q = qnew;
        if hh != 0.0 {
            h[hindex] = hh;
            hindex += 1;
        }
    }
    if q != 0.0 || hindex == 0 {
        h[hindex] = q;
        hindex += 1;
    }
    hindex
}

fn estimate(elen: usize, e: &[f64]) -> f64 {
    let mut q = e[0];
    for v in &e[1..elen] {
        q += *v;
    }
    q
}

/// The two-product tail: (hi, lo) split, then the error term of a*b given the rounded product.
fn tail(a: f64, b: f64, prod: f64) -> f64 {
    let c = SPLITTER * a;
    let ahi = c - (c - a);
    let alo = a - ahi;
    let c = SPLITTER * b;
    let bhi = c - (c - b);
    let blo = b - bhi;
    alo * blo - (prod - ahi * bhi - alo * bhi - ahi * blo)
}

/// a1*b1 - a2*b2 as a four-term expansion.
fn prod_diff(a1: f64, b1: f64, a2: f64, b2: f64, out: &mut [f64; 4]) {
    let s1 = a1 * b1;
    let s0 = tail(a1, b1, s1);
    let t1 = a2 * b2;
    let t0 = tail(a2, b2, t1);
    let mut i = s0 - t0;
    let mut bvirt = s0 - i;
    out[0] = s0 - (i + bvirt) + (bvirt - t0);
    let j = s1 + i;
    bvirt = j - s1;
    let z = s1 - (j - bvirt) + (i - bvirt);
    i = z - t1;
    bvirt = z - i;
    out[1] = z - (i + bvirt) + (bvirt - t1);
    let u3 = j + i;
    bvirt = u3 - j;
    out[2] = j - (u3 - bvirt) + (i - bvirt);
    out[3] = u3;
}

fn orient2d_adapt(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64, detsum: f64) -> f64 {
    let acx = ax - cx;
    let bcx = bx - cx;
    let acy = ay - cy;
    let bcy = by - cy;
    let mut b = [0.0f64; 4];
    prod_diff(acx, bcy, acy, bcx, &mut b);
    let mut det = estimate(4, &b);
    let mut errbound = CCWERRBOUND_B * detsum;
    if det >= errbound || -det >= errbound {
        return det;
    }
    let mut bvirt = ax - acx;
    let acxtail = ax - (acx + bvirt) + (bvirt - cx);
    bvirt = bx - bcx;
    let bcxtail = bx - (bcx + bvirt) + (bvirt - cx);
    bvirt = ay - acy;
    let acytail = ay - (acy + bvirt) + (bvirt - cy);
    bvirt = by - bcy;
    let bcytail = by - (bcy + bvirt) + (bvirt - cy);
    if acxtail == 0.0 && acytail == 0.0 && bcxtail == 0.0 && bcytail == 0.0 {
        return det;
    }
    errbound = CCWERRBOUND_C * detsum + RESULTERRBOUND * det.abs();
    det += (acx * bcytail + bcy * acxtail) - (acy * bcxtail + bcx * acytail);
    if det >= errbound || -det >= errbound {
        return det;
    }
    let mut u = [0.0f64; 4];
    let mut c1 = [0.0f64; 8];
    let mut c2 = [0.0f64; 12];
    let mut d = [0.0f64; 16];
    prod_diff(acxtail, bcy, acytail, bcx, &mut u);
    let c1len = sum(4, &b, 4, &u, &mut c1);
    prod_diff(acx, bcytail, acy, bcxtail, &mut u);
    let c2len = sum(c1len, &c1, 4, &u, &mut c2);
    prod_diff(acxtail, bcytail, acytail, bcxtail, &mut u);
    let dlen = sum(c2len, &c2, 4, &u, &mut d);
    d[dlen - 1]
}

/// Positive when c is to the left of a->b, negative to the right, zero when the three are in a line (exactly).
pub fn orient2d(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64) -> f64 {
    let detleft = (ay - cy) * (bx - cx);
    let detright = (ax - cx) * (by - cy);
    let det = detleft - detright;
    let detsum = (detleft + detright).abs();
    if det.abs() >= CCWERRBOUND_A * detsum {
        return det;
    }
    -orient2d_adapt(ax, ay, bx, by, cx, cy, detsum)
}
