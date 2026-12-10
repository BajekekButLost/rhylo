struct Post {
    texel: vec2<f32>,
    spread: f32,
    dim: f32,
}

@group(0) @binding(0) var<uniform> u: Post;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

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
fn fs_copy(o: Out) -> @location(0) vec4<f32> {
    let c = textureSample(src, samp, o.uv);
    return vec4<f32>(c.rgb * u.dim, c.a);
}

fn gradient_noise(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn fs_final(o: Out) -> @location(0) vec4<f32> {
    let c = textureSample(src, samp, o.uv);
    let n = gradient_noise(o.pos.xy) + gradient_noise(o.pos.xy + vec2<f32>(37.0, 17.0)) - 1.0;
    let rgb = clamp(c.rgb * u.dim + vec3<f32>(n * c.a / 255.0), vec3<f32>(0.0), vec3<f32>(c.a));
    return vec4<f32>(rgb, c.a);
}

@fragment
fn fs_down(o: Out) -> @location(0) vec4<f32> {
    let h = u.texel * (0.5 + u.spread);
    var c = textureSample(src, samp, o.uv) * 4.0;
    c = c + textureSample(src, samp, o.uv + vec2<f32>(-h.x, -h.y));
    c = c + textureSample(src, samp, o.uv + vec2<f32>(h.x, -h.y));
    c = c + textureSample(src, samp, o.uv + vec2<f32>(-h.x, h.y));
    c = c + textureSample(src, samp, o.uv + vec2<f32>(h.x, h.y));
    return c / 8.0;
}

@fragment
fn fs_up(o: Out) -> @location(0) vec4<f32> {
    let h = u.texel * (0.5 + u.spread);
    var c = textureSample(src, samp, o.uv + vec2<f32>(-h.x * 2.0, 0.0));
    c = c + textureSample(src, samp, o.uv + vec2<f32>(h.x * 2.0, 0.0));
    c = c + textureSample(src, samp, o.uv + vec2<f32>(0.0, -h.y * 2.0));
    c = c + textureSample(src, samp, o.uv + vec2<f32>(0.0, h.y * 2.0));
    c = c + textureSample(src, samp, o.uv + vec2<f32>(-h.x, -h.y)) * 2.0;
    c = c + textureSample(src, samp, o.uv + vec2<f32>(h.x, -h.y)) * 2.0;
    c = c + textureSample(src, samp, o.uv + vec2<f32>(-h.x, h.y)) * 2.0;
    c = c + textureSample(src, samp, o.uv + vec2<f32>(h.x, h.y)) * 2.0;
    return c / 12.0;
}
