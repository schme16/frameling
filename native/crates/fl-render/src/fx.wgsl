// Effects on the card (`fx/gpu.rs`): every entry point reads one or two pictures and writes one, premultiplied, in half floats.
// `fx/cpu.rs` is the same maths on the CPU and the reference these repeat; the names and the order of the steps match it.

struct P {
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
    i: vec4<i32>,
    // The picture written (x, y) and the picture read (z, w).
    size: vec4<u32>,
    k: array<vec4<f32>, 64>,
}

@group(0) @binding(0) var t0: texture_2d<f32>;
@group(0) @binding(1) var t1: texture_2d<f32>;
@group(0) @binding(2) var out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var<uniform> p: P;

// A pixel, see-through outside the picture.
fn ld0(x: i32, y: i32, d: vec2<i32>) -> vec4<f32> {
    if x < 0 || y < 0 || x >= d.x || y >= d.y {
        return vec4<f32>(0.0);
    }
    return textureLoad(t0, vec2<i32>(x, y), 0);
}

fn ld1(x: i32, y: i32, d: vec2<i32>) -> vec4<f32> {
    if x < 0 || y < 0 || x >= d.x || y >= d.y {
        return vec4<f32>(0.0);
    }
    return textureLoad(t1, vec2<i32>(x, y), 0);
}

fn ldc0(x: i32, y: i32, d: vec2<i32>) -> vec4<f32> {
    return textureLoad(t0, vec2<i32>(clamp(x, 0, d.x - 1), clamp(y, 0, d.y - 1)), 0);
}

// The picture at a point (pixel centres at +0.5), mixed from the four round it.
fn bil0(q: vec2<f32>, d: vec2<i32>, edge: bool) -> vec4<f32> {
    let f = q - vec2<f32>(0.5);
    let b = floor(f);
    let w = f - b;
    let ix = i32(b.x);
    let iy = i32(b.y);
    var acc = vec4<f32>(0.0);
    for (var j = 0; j < 2; j++) {
        let ky = select(1.0 - w.y, w.y, j == 1);
        for (var i = 0; i < 2; i++) {
            let k = select(1.0 - w.x, w.x, i == 1) * ky;
            if edge {
                acc += ldc0(ix + i, iy + j, d) * k;
            } else {
                acc += ld0(ix + i, iy + j, d) * k;
            }
        }
    }
    return acc;
}

fn bil1(q: vec2<f32>, d: vec2<i32>) -> vec4<f32> {
    let f = q - vec2<f32>(0.5);
    let b = floor(f);
    let w = f - b;
    let ix = i32(b.x);
    let iy = i32(b.y);
    var acc = vec4<f32>(0.0);
    for (var j = 0; j < 2; j++) {
        let ky = select(1.0 - w.y, w.y, j == 1);
        for (var i = 0; i < 2; i++) {
            let k = select(1.0 - w.x, w.x, i == 1) * ky;
            acc += ld1(ix + i, iy + j, d) * k;
        }
    }
    return acc;
}

fn put(id: vec3<u32>, v: vec4<f32>) {
    textureStore(out, vec2<i32>(id.xy), v);
}

fn tap(i: i32) -> f32 {
    return p.k[i / 4][i % 4];
}

// ---------------------------------------------------------------- moving between the picture and the working space

@compute @workgroup_size(8, 8)
fn to_work(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let s = textureLoad(t0, vec2<i32>(id.xy), 0);
    put(id, vec4<f32>(s.rgb * s.a, s.a));
}

// ---------------------------------------------------------------- blur

@compute @workgroup_size(8, 8)
fn blur_h(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let d = vec2<i32>(i32(p.size.x), i32(p.size.y));
    let r = p.i.x;
    var acc = vec4<f32>(0.0);
    for (var i = -r; i <= r; i++) {
        acc += ld0(i32(id.x) + i, i32(id.y), d) * tap(i + r);
    }
    put(id, acc);
}

@compute @workgroup_size(8, 8)
fn blur_v(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let d = vec2<i32>(i32(p.size.x), i32(p.size.y));
    let r = p.i.x;
    var acc = vec4<f32>(0.0);
    for (var j = -r; j <= r; j++) {
        acc += ld0(i32(id.x), i32(id.y) + j, d) * tap(j + r);
    }
    put(id, acc);
}

@compute @workgroup_size(8, 8)
fn down(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let d = vec2<i32>(i32(p.size.z), i32(p.size.w));
    // p.i.y is the room left all round the smaller picture.
    let x = (i32(id.x) - p.i.y) * 2;
    let y = (i32(id.y) - p.i.y) * 2;
    put(id, (ld0(x, y, d) + ld0(x + 1, y, d) + ld0(x, y + 1, d) + ld0(x + 1, y + 1, d)) * 0.25);
}

@compute @workgroup_size(8, 8)
fn up(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let d = vec2<i32>(i32(p.size.z), i32(p.size.w));
    // p.a.y is the room the smaller picture has all round.
    put(id, bil0((vec2<f32>(id.xy) + vec2<f32>(0.5)) / p.a.x + vec2<f32>(p.a.y), d, true));
}

// ---------------------------------------------------------------- glow and shadow

// The picture under t0 and the blurred one in t1; a = the colour (straight), b.x = strength.
@compute @workgroup_size(8, 8)
fn glow(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let at = vec2<i32>(id.xy);
    let src = textureLoad(t0, at, 0);
    let al = textureLoad(t1, at, 0).a * p.a.a;
    let g = vec4<f32>(p.a.rgb * al, al);
    var acc = vec4<f32>(0.0);
    var left = p.b.x;
    for (var n = 0; n < 4; n++) {
        if left <= 0.0 {
            break;
        }
        let ga = min(left, 1.0);
        acc = g * ga + acc * (1.0 - g.a * ga);
        left -= 1.0;
    }
    put(id, src + acc * (1.0 - src.a));
}

// a = the colour (alpha is the strength), b.xy = how far it moves.
@compute @workgroup_size(8, 8)
fn shadow(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let at = vec2<i32>(id.xy);
    let src = textureLoad(t0, at, 0);
    let d = vec2<i32>(i32(p.size.x), i32(p.size.y));
    let al = bil1(vec2<f32>(id.xy) + vec2<f32>(0.5) - p.b.xy, d).a * p.a.a;
    let sh = vec4<f32>(p.a.rgb * al, al);
    put(id, src + sh * (1.0 - src.a));
}

// ---------------------------------------------------------------- colour adjust, outline, pixelate

fn clamp1(v: vec3<f32>) -> vec3<f32> {
    return clamp(v, vec3<f32>(0.0), vec3<f32>(1.0));
}

// a = hue (degrees), colourfulness, brightness, contrast.
@compute @workgroup_size(8, 8)
fn adjust(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let s = textureLoad(t0, vec2<i32>(id.xy), 0);
    if s.a <= 0.0 {
        put(id, vec4<f32>(0.0));
        return;
    }
    var c = min(s.rgb / s.a, vec3<f32>(1.0));
    if (p.a.x % 360.0) != 0.0 {
        let rad = radians(p.a.x);
        let co = cos(rad);
        let si = sin(rad);
        let r0 = vec3<f32>(0.213 + 0.787 * co - 0.213 * si, 0.715 - 0.715 * co - 0.715 * si, 0.072 - 0.072 * co + 0.928 * si);
        let r1 = vec3<f32>(0.213 - 0.213 * co + 0.143 * si, 0.715 + 0.285 * co + 0.14 * si, 0.072 - 0.072 * co - 0.283 * si);
        let r2 = vec3<f32>(0.213 - 0.213 * co - 0.787 * si, 0.715 - 0.715 * co + 0.715 * si, 0.072 + 0.928 * co + 0.072 * si);
        c = clamp1(vec3<f32>(dot(r0, c), dot(r1, c), dot(r2, c)));
    }
    if p.a.y != 1.0 {
        let t = p.a.y;
        let r0 = vec3<f32>(0.213 + 0.787 * t, 0.715 - 0.715 * t, 0.072 - 0.072 * t);
        let r1 = vec3<f32>(0.213 - 0.213 * t, 0.715 + 0.285 * t, 0.072 - 0.072 * t);
        let r2 = vec3<f32>(0.213 - 0.213 * t, 0.715 - 0.715 * t, 0.072 + 0.928 * t);
        c = clamp1(vec3<f32>(dot(r0, c), dot(r1, c), dot(r2, c)));
    }
    if p.a.z != 1.0 {
        c = clamp1(c * p.a.z);
    }
    if p.a.w != 1.0 {
        c = clamp1(c * p.a.w + vec3<f32>(0.5 - 0.5 * p.a.w));
    }
    put(id, vec4<f32>(c * s.a, s.a));
}

// a = the colour (straight), i.x = how many offsets; the offsets are in k, two to a vector.
@compute @workgroup_size(8, 8)
fn outline(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let at = vec2<i32>(id.xy);
    let src = textureLoad(t0, at, 0);
    let d = vec2<i32>(i32(p.size.x), i32(p.size.y));
    let q = vec2<f32>(id.xy) + vec2<f32>(0.5);
    var clear = 1.0;
    for (var n = 0; n < p.i.x; n++) {
        let o = select(p.k[n / 2].xy, p.k[n / 2].zw, (n % 2) == 1);
        clear *= 1.0 - bil0(q - o, d, false).a;
    }
    let al = (1.0 - clear) * p.a.a;
    let tint = vec4<f32>(p.a.rgb * al, al);
    put(id, src + tint * (1.0 - src.a));
}

// What a canvas shrink to one pixel a square finds at the square's middle (how Skia does it): the picture halved k times over (each pixel
// the average of the 2^k by 2^k block it stands for), looked at with a bilinear filter. a.x = the square's size, a.yz = where the first
// one starts, a.w = k, the halving nearest to the shrink.
fn block_average(x: i32, y: i32, lw: i32, lh: i32, k: i32, d: vec2<i32>) -> vec4<f32> {
    let side = 1 << u32(k);
    let xi = clamp(x, 0, lw - 1);
    let yi = clamp(y, 0, lh - 1);
    let x0 = xi * side;
    let y0 = yi * side;
    let x1 = min(x0 + side, d.x);
    let y1 = min(y0 + side, d.y);
    var acc = vec4<f32>(0.0);
    for (var yy = y0; yy < y1; yy++) {
        for (var xx = x0; xx < x1; xx++) {
            acc += textureLoad(t0, vec2<i32>(xx, yy), 0);
        }
    }
    return acc / f32(max((x1 - x0) * (y1 - y0), 1));
}

@compute @workgroup_size(8, 8)
fn cells(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let cell = p.a.x;
    let d = vec2<i32>(i32(p.size.z), i32(p.size.w));
    let cx = p.a.y + (f32(id.x) + 0.5) * cell;
    let cy = p.a.z + (f32(id.y) + 0.5) * cell;
    if cx < 0.0 || cy < 0.0 || cx > f32(d.x) || cy > f32(d.y) {
        put(id, vec4<f32>(0.0));
        return;
    }
    let k = i32(p.a.w);
    let side = f32(1 << u32(k));
    let lw = max(d.x >> u32(k), 1);
    let lh = max(d.y >> u32(k), 1);
    let u = cx / side - 0.5;
    let v = cy / side - 0.5;
    let i0 = i32(floor(u));
    let j0 = i32(floor(v));
    let fx = u - floor(u);
    let fy = v - floor(v);
    let a = block_average(i0, j0, lw, lh, k, d);
    let b = block_average(i0 + 1, j0, lw, lh, k, d);
    let c = block_average(i0, j0 + 1, lw, lh, k, d);
    let e = block_average(i0 + 1, j0 + 1, lw, lh, k, d);
    put(id, (a * (1.0 - fx) + b * fx) * (1.0 - fy) + (c * (1.0 - fx) + e * fx) * fy);
}

// Every pixel takes the square it is in (t0 holds the squares).
@compute @workgroup_size(8, 8)
fn expand(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let cell = p.a.x;
    let d = vec2<i32>(i32(p.size.z), i32(p.size.w));
    let q = vec2<f32>(id.xy) + vec2<f32>(0.5);
    let i = clamp(i32(floor((q.x - p.a.y) / cell)), 0, d.x - 1);
    let j = clamp(i32(floor((q.y - p.a.z) / cell)), 0, d.y - 1);
    put(id, textureLoad(t0, vec2<i32>(i, j), 0));
}

// ---------------------------------------------------------------- the pixel by pixel ones (kernels.ts)

fn hash3(x: i32, y: i32, z: i32) -> u32 {
    var h = u32(x) * 374761393u + u32(y) * 668265263u + u32(z) * 2246822519u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    return h ^ (h >> 16u);
}

fn hash01(x: i32, y: i32, z: i32) -> f32 {
    return f32(hash3(x, y, z) >> 8u) / 16777216.0;
}

// a = strength, square size, grid x, y; b.x = colourful; i.x = the pattern.
@compute @workgroup_size(8, 8)
fn grain(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let s = textureLoad(t0, vec2<i32>(id.xy), 0);
    if s.a <= 0.0 {
        put(id, vec4<f32>(0.0));
        return;
    }
    let q = vec2<f32>(id.xy) + vec2<f32>(0.5);
    let cx = i32(floor((q.x - p.a.z) / p.a.y));
    let cy = i32(floor((q.y - p.a.w) / p.a.y));
    let base = p.i.x * 4;
    let l = hash01(cx, cy, base) * 2.0 - 1.0;
    var o = vec3<f32>(0.0);
    for (var c = 0; c < 3; c++) {
        let n = l + (hash01(cx, cy, base + 1 + c) * 2.0 - 1.0 - l) * p.b.x;
        o[c] = clamp(s[c] + n * p.a.x * s.a, 0.0, s.a);
    }
    put(id, vec4<f32>(o, s.a));
}

// a = bend, 2 pi / spacing, phase, rippling; b = push x, y and across x, y; c = where the pattern starts.
@compute @workgroup_size(8, 8)
fn wave(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let d = vec2<i32>(i32(p.size.x), i32(p.size.y));
    let q = vec2<f32>(id.xy) + vec2<f32>(0.5);
    let t = ((q.x - p.c.x) * p.b.z + (q.y - p.c.y) * p.b.w) * p.a.y + p.a.z;
    let s = sin(t) * p.a.x;
    let c = cos(t) * p.a.x * p.a.w;
    put(id, bil0(q + p.b.xy * s + p.b.zw * c, d, true));
}

// a.xy = how far red moves (blue goes the other way).
@compute @workgroup_size(8, 8)
fn fringe(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let d = vec2<i32>(i32(p.size.x), i32(p.size.y));
    let q = vec2<f32>(id.xy) + vec2<f32>(0.5);
    let r = bil0(q - p.a.xy, d, true);
    let g = bil0(q, d, true);
    let b = bil0(q + p.a.xy, d, true);
    put(id, vec4<f32>(r.r, g.g, b.b, max(r.a, max(g.a, b.a))));
}

// a = the middle and half the size of the stage, b = the colour and strength, c = where the fade starts and ends.
@compute @workgroup_size(8, 8)
fn vignette(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let s = textureLoad(t0, vec2<i32>(id.xy), 0);
    let q = vec2<f32>(id.xy) + vec2<f32>(0.5);
    let n = (q - p.a.xy) / p.a.zw;
    let k = p.b.w * smoothstep(p.c.x, p.c.y, length(n) * 0.70710678);
    put(id, vec4<f32>(p.b.rgb * k + s.rgb * (1.0 - k), k + s.a * (1.0 - k)));
}

// a = the direction and where along it the line starts and ends; i.y = how many samples.
@compute @workgroup_size(8, 8)
fn motion(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let d = vec2<i32>(i32(p.size.x), i32(p.size.y));
    let q = vec2<f32>(id.xy) + vec2<f32>(0.5);
    let n = max(p.i.y, 1);
    var step = 0.0;
    if n > 1 {
        step = (p.a.w - p.a.z) / f32(n - 1);
    }
    var acc = vec4<f32>(0.0);
    for (var i = 0; i < n; i++) {
        let s = p.a.z + step * f32(i);
        acc += bil0(q + p.a.xy * s, d, true);
    }
    put(id, acc / f32(n));
}
