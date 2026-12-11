struct Post {
    texel: vec2<f32>,
    spread: f32,
    dim: f32,
    clip: vec4<f32>,
    shape: vec4<f32>,
    fade: vec4<f32>,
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

fn feather(d: f32, size: f32, on: f32) -> f32 {
    if (on < 0.5 || size <= 0.0) {
        return 1.0;
    }
    let k = clamp(d / size, 0.0, 1.0);
    return k * k * (3.0 - 2.0 * k);
}

fn mask(p: vec2<f32>) -> f32 {
    if (u.shape.w < 0.5) {
        return 1.0;
    }
    let lo = u.clip.xy;
    let hi = u.clip.zw;
    let r = u.shape.x;
    let center = (lo + hi) * 0.5;
    let half = max((hi - lo) * 0.5, vec2<f32>(0.0));
    let q = abs(p - center) - half + vec2<f32>(r);
    let d = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
    var k = clamp(0.5 - d, 0.0, 1.0);
    let size = u.shape.z;
    k = k * feather(p.y - lo.y, size, u.fade.x);
    k = k * feather(hi.y - p.y, size, u.fade.y);
    k = k * feather(p.x - lo.x, size, u.fade.z);
    k = k * feather(hi.x - p.x, size, u.fade.w);
    return k * u.shape.y;
}

@fragment
fn fs_final(o: Out) -> @location(0) vec4<f32> {
    let c = textureSample(src, samp, o.uv);
    let n = gradient_noise(o.pos.xy) + gradient_noise(o.pos.xy + vec2<f32>(37.0, 17.0)) - 1.0;
    let rgb = clamp(c.rgb * u.dim + vec3<f32>(n * c.a / 255.0), vec3<f32>(0.0), vec3<f32>(c.a));
    return vec4<f32>(rgb, c.a) * mask(o.pos.xy);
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
