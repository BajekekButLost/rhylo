@group(0) @binding(1) var samp: sampler;
@group(0) @binding(5) var keyed: texture_2d<f32>;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> Out {
    let x = f32((vi << 1u) & 2u);
    let y = f32(vi & 2u);
    var o: Out;
    o.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, y);
    return o;
}

@fragment
fn fs(o: Out) -> @location(0) vec4<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(keyed));
    var c = textureSampleLevel(keyed, samp, o.uv + vec2<f32>(-t.x, -t.y), 0.0);
    c = c + textureSampleLevel(keyed, samp, o.uv + vec2<f32>(t.x, -t.y), 0.0);
    c = c + textureSampleLevel(keyed, samp, o.uv + vec2<f32>(-t.x, t.y), 0.0);
    c = c + textureSampleLevel(keyed, samp, o.uv + vec2<f32>(t.x, t.y), 0.0);
    return c * 0.25;
}
