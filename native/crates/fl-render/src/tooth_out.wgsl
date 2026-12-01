// The picture of chalk lines so far (premultiplied half floats) as straight 8-bit colour, which is what Vello lays on the frame.


@group(0) @binding(0) var accum: texture_2d<f32>;
@group(0) @binding(1) var out: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(8, 8)
fn convert(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(out);
    if (id.x >= dims.x || id.y >= dims.y) {
        return;
    }
    let c = textureLoad(accum, vec2<i32>(id.xy), 0);
    var o = vec4<f32>(0.0);
    if (c.a > 0.0) {
        o = vec4<f32>(clamp(c.rgb / c.a, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(c.a, 0.0, 1.0));
    }
    textureStore(out, vec2<i32>(id.xy), o);
}
