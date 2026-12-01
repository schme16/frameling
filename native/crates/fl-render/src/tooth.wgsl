// Chalk and charcoal lines on the card (`tooth_gpu.rs`): `fl-media`'s `tooth_stroke` step for step, with the dabs and the paper read
// per pixel at the view the frame is drawn at.
//
//   1. fs_dab: every dab is a square over its reach; each pixel keeps the deepest dab's reach into a line's own corner of the atlas
//      (a half-float picture, blend max). That is the `reach` buffer of `tooth_stroke`.
//   2. fs_line: every line's box reads its reach, takes the paper's height at that point of the page (the 256 pixel tile, mixed from
//      the four pixels round it), and lays the pigment over the picture so far, in the order the lines are drawn.
//   (`tooth_out.wgsl` then turns the picture so far, premultiplied, into the straight 8-bit colour Vello lays on the frame.)

struct Dab {
    x: f32, y: f32, r: f32, s: f32,
    hx: f32, hy: f32, line: u32, pad: u32,
};

struct Line {
    // x0, y0, w, h of the line's box on the view.
    box: vec4<i32>,
    // Where its corner is in the atlas, the paper (a layer of the tile array) and the stick's seed.
    atlas: vec4<i32>,
    // Pigment colour (0 to 1) and the line's opacity.
    col: vec4<f32>,
    // hardness, streak, 1 / scale, how much the paper's bumps decide.
    a: vec4<f32>,
    // soft, the most a pixel can cover.
    b: vec4<f32>,
    // The page's coordinate per view pixel: u = u0 + a x + c y, v = v0 + b x + d y (in paper pixels, from the box's corner).
    inv: vec4<f32>,
    uv: vec4<f32>,
};

struct Globals {
    // The atlas and the picture sizes.
    sizes: vec4<f32>,
};

@group(0) @binding(0) var<storage, read> dabs: array<Dab>;
@group(0) @binding(1) var<storage, read> lines: array<Line>;
@group(0) @binding(2) var<uniform> g: Globals;
@group(0) @binding(3) var atlas: texture_2d<f32>;
@group(0) @binding(4) var paper: texture_2d_array<f32>;

const QUAD = array<vec2<f32>, 6>(vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0), vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0));

// ---------------------------------------------------------------- the stick's bumps (`dry::streak_at`)

fn hh(j: i32, k: i32, seed: u32) -> f32 {
    var x: u32 = bitcast<u32>(j + k * 977) * 374761393u + seed * 668265263u;
    x = (x ^ (x >> 13u)) * 1274126177u;
    x = x ^ (x >> 16u);
    return f32(x) / 4294967296.0;
}

fn noise(t: f32, k: i32, seed: u32) -> f32 {
    let i = floor(t);
    let f = t - i;
    let u = f * f * (3.0 - 2.0 * f);
    let ii = i32(i);
    return mix(hh(ii, k, seed), hh(ii + 1, k, seed), u);
}

fn streak_at(across: f32, seed: u32) -> f32 {
    return 0.6 * noise(across / 1.6, 1, seed) + 0.4 * noise(across / 4.5 + 7.3, 2, seed);
}

// ---------------------------------------------------------------- 1: the reach of every dab

struct DabOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) at: u32,
};

@vertex
fn vs_dab(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> DabOut {
    let d = dabs[ii];
    let l = lines[d.line];
    let e = d.r + 1.0;
    let b0 = vec2<f32>(l.box.xy);
    let b1 = b0 + vec2<f32>(l.box.zw);
    // The dab's square, cut to the line's box (which is already cut to the picture).
    let q0 = clamp(vec2<f32>(d.x - e, d.y - e), b0, b1);
    let q1 = clamp(vec2<f32>(d.x + e, d.y + e), b0, b1);
    let p = mix(q0, q1, QUAD[vi]) - b0 + vec2<f32>(l.atlas.xy);
    var o: DabOut;
    o.pos = vec4<f32>(p.x / g.sizes.x * 2.0 - 1.0, 1.0 - p.y / g.sizes.y * 2.0, 0.0, 1.0);
    o.at = ii;
    return o;
}

@fragment
fn fs_dab(i: DabOut) -> @location(0) f32 {
    let d = dabs[i.at];
    let l = lines[d.line];
    // The pixel's middle on the view.
    let vp = i.pos.xy - vec2<f32>(l.atlas.xy) + vec2<f32>(l.box.xy);
    let ox = vp.x - d.x;
    let oy = vp.y - d.y;
    let r = d.r;
    let q = ox * ox + oy * oy;
    if (q > r * r) {
        return 0.0;
    }
    let edge = max((1.0 - l.a.x) * r, 0.75);
    let inner = max(0.0, r - edge);
    var cov = 1.0;
    if (q > inner * inner) {
        let t = (sqrt(q) - inner) / edge;
        if (t >= 1.0) {
            return 0.0;
        }
        cov = 1.0 - t * t * (3.0 - 2.0 * t);
    }
    var bump = 1.0;
    if (l.a.y > 0.0) {
        // How far this pixel is to the side of the line's middle decides how much of the stick's bumps it feels (to an eighth of a pixel).
        let across = (oy * d.hx - ox * d.hy) * l.a.z;
        let qa = floor(across * 8.0 + 0.5) / 8.0;
        bump = 1.0 - l.a.y * streak_at(qa, bitcast<u32>(l.atlas.w));
    }
    return min(1.0, cov * d.s * bump);
}

// ---------------------------------------------------------------- 2: the pigment, line by line

struct LineOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) at: u32,
};

@vertex
fn vs_line(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> LineOut {
    let l = lines[ii];
    let p = vec2<f32>(l.box.xy) + QUAD[vi] * vec2<f32>(l.box.zw);
    var o: LineOut;
    o.pos = vec4<f32>(p.x / g.sizes.z * 2.0 - 1.0, 1.0 - p.y / g.sizes.w * 2.0, 0.0, 1.0);
    o.at = ii;
    return o;
}

fn tile_at(x: i32, y: i32, layer: i32) -> f32 {
    return textureLoad(paper, vec2<i32>(x & 255, y & 255), layer, 0).r;
}

// The paper's height at a point of the page, mixed from the four tile pixels round it (`paper_at_point`).
fn paper_height(u: f32, v: f32, layer: i32) -> f32 {
    let fx = u - 0.5;
    let fy = v - 0.5;
    let ix = floor(fx);
    let iy = floor(fy);
    let wx = fx - ix;
    let wy = fy - iy;
    let x0 = i32(ix);
    let y0 = i32(iy);
    let a = tile_at(x0, y0, layer);
    let b = tile_at(x0 + 1, y0, layer);
    let c = tile_at(x0, y0 + 1, layer);
    let d = tile_at(x0 + 1, y0 + 1, layer);
    return a + (b - a) * wx + (c - a) * wy + (a - b - c + d) * wx * wy;
}

@fragment
fn fs_line(i: LineOut) -> @location(0) vec4<f32> {
    let l = lines[i.at];
    let lp = vec2<i32>(floor(i.pos.xy)) - l.box.xy;
    let reach = textureLoad(atlas, lp + l.atlas.xy, 0).r;
    if (reach <= 0.0) {
        discard;
    }
    let f = vec2<f32>(lp);
    let u = l.uv.x + l.inv.x * f.x + l.inv.z * f.y;
    let v = l.uv.y + l.inv.y * f.x + l.inv.w * f.y;
    let height = paper_height(u, v, l.atlas.z);
    // `pit_depth` and `deposit`, with nothing on the pixel yet.
    let depth = 0.5 + (0.5 - height) * l.a.w;
    let x = (reach - depth) / l.b.x;
    if (x <= -1.0) {
        discard;
    }
    var cover = 1.0;
    if (x < 1.0) {
        let t = 0.5 + 0.5 * x;
        cover = t * t * (3.0 - 2.0 * t);
    }
    // The CPU's picture keeps 8 bits of alpha.
    let a = floor(clamp(l.b.y * cover * l.col.w * 255.0 + 0.5, 0.0, 255.0)) / 255.0;
    if (a <= 0.0) {
        discard;
    }
    return vec4<f32>(l.col.rgb * a, a);
}
