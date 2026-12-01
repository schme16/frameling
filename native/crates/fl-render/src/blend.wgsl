// Linear dodge, Subtract and Divide on the card: the backdrop and the layer in, the mix out, as passes.rs does it on the CPU
// (the W3C compositing formula on straight alpha, every channel rounded to a whole level the same way).

struct Params {
    mode: u32,
    alpha: f32,
    width: u32,
    height: u32,
}

@group(0) @binding(0) var back: texture_2d<f32>;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var out: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> p: Params;

fn mix_channel(b: f32, s: f32) -> f32 {
    if p.mode == 0u {
        return min(b + s, 1.0);
    }
    if p.mode == 1u {
        return max(b - s, 0.0);
    }
    if b == 0.0 {
        return 0.0;
    }
    if b >= s {
        return 1.0;
    }
    return b / s;
}

// Half up, with the same small nudge as the CPU, so a tie lands on the same side.
fn level(x: f32) -> f32 {
    return floor(clamp(x * 255.0 + 0.5 + 1e-3, 0.0, 255.0)) / 255.0;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.width || id.y >= p.height {
        return;
    }
    let at = vec2<i32>(id.xy);
    let b = textureLoad(back, at, 0);
    let s = textureLoad(src, at, 0);
    let a_s = s.a * p.alpha;
    if a_s <= 0.0 {
        textureStore(out, at, b);
        return;
    }
    let a_b = b.a;
    let a_r = a_s + a_b - a_s * a_b;
    let k = a_s / a_r;
    let mixed = vec3<f32>(mix_channel(b.r, s.r), mix_channel(b.g, s.g), mix_channel(b.b, s.b));
    let v = (1.0 - k) * b.rgb + k * ((1.0 - a_b) * s.rgb + a_b * mixed);
    textureStore(out, at, vec4<f32>(level(v.r), level(v.g), level(v.b), level(a_r)));
}
