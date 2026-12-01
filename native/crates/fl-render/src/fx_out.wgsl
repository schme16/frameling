// The end of an effect chain on the card: the working picture (premultiplied, half floats) back to straight 8-bit colour, every
// channel brought to a whole level the way `Img::to_straight` does it.

struct P {
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
    i: vec4<i32>,
    size: vec4<u32>,
    k: array<vec4<f32>, 64>,
}

@group(0) @binding(0) var t0: texture_2d<f32>;
@group(0) @binding(1) var t1: texture_2d<f32>;
@group(0) @binding(2) var out: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> p: P;

fn level(x: f32) -> f32 {
    return floor(clamp(x, 0.0, 1.0) * 255.0 + 0.5) / 255.0;
}

@compute @workgroup_size(8, 8)
fn from_work(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.size.x || id.y >= p.size.y {
        return;
    }
    let at = vec2<i32>(id.xy);
    let s = textureLoad(t0, at, 0);
    if s.a <= 0.0 {
        textureStore(out, at, vec4<f32>(0.0));
        return;
    }
    let c = min(s.rgb / s.a, vec3<f32>(1.0));
    textureStore(out, at, vec4<f32>(level(c.r), level(c.g), level(c.b), level(s.a)));
}
