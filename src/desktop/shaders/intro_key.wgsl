@group(0) @binding(1) var samp: sampler;
@group(0) @binding(4) var video: texture_2d<f32>;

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

fn yuv_at(uv: vec2<f32>) -> vec3<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(video));
    let luma_y = min(uv.y * (2.0 / 3.0), 2.0 / 3.0 - t.y);
    let ly = textureSampleLevel(video, samp, vec2<f32>(uv.x, luma_y), 0.0).r;
    let cy = clamp(2.0 / 3.0 + uv.y / 3.0, 2.0 / 3.0 + t.y, 1.0 - t.y);
    let cx = clamp(uv.x * 0.5, t.x, 0.5 - t.x);
    let cu = textureSampleLevel(video, samp, vec2<f32>(cx, cy), 0.0).r;
    let cv = textureSampleLevel(video, samp, vec2<f32>(cx + 0.5, cy), 0.0).r;
    let y = (ly - 0.0627451) * 1.1643836;
    let u = (cu - 0.5019608) * 1.1383929;
    let v = (cv - 0.5019608) * 1.1383929;
    let rgb = vec3<f32>(y + 1.5748 * v, y - 0.1873 * u - 0.4681 * v, y + 1.8556 * u);
    return clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs(o: Out) -> @location(0) vec4<f32> {
    let rgb = yuv_at(o.uv);
    let m = max(rgb.r, max(rgb.g, rgb.b));
    let a = clamp((m - 0.015) / 0.985, 0.0, 1.0);
    return vec4<f32>(rgb * (a / max(m, 0.0001)), a);
}
