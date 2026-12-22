struct Canvas {
    size: vec2<f32>,
    atlas: vec2<f32>,
    text: vec4<f32>,
    lit: vec4<f32>,
    glow: vec4<f32>,
}

@group(0) @binding(0) var<uniform> c: Canvas;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct Inst {
    @location(0) place: vec4<f32>,
    @location(1) near: vec4<f32>,
    @location(2) far: vec4<f32>,
    @location(3) offset: vec4<f32>,
    @location(4) tone: vec4<f32>,
    @location(5) fill: vec4<f32>,
    @location(6) scale: vec4<f32>,
}

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) place: vec4<f32>,
    @location(1) @interpolate(flat) near: vec4<f32>,
    @location(2) @interpolate(flat) far: vec4<f32>,
    @location(3) @interpolate(flat) offset: vec4<f32>,
    @location(4) @interpolate(flat) tone: vec4<f32>,
    @location(5) @interpolate(flat) fill: vec4<f32>,
    @location(6) @interpolate(flat) scale: vec4<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, i: Inst) -> Out {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let a = i.place.xy + i.offset.xy;
    let b = i.place.xy + i.offset.zw;
    let lo = min(a, b) - vec2<f32>(1.0);
    let hi = max(a + i.near.zw * i.scale.x, b + i.far.zw * i.scale.y) + vec2<f32>(1.0);
    let p = mix(lo, hi, corner);
    var o: Out;
    o.pos = vec4<f32>(p.x / c.size.x * 2.0 - 1.0, 1.0 - p.y / c.size.y * 2.0, 0.0, 1.0);
    o.place = i.place;
    o.near = i.near;
    o.far = i.far;
    o.offset = i.offset;
    o.tone = i.tone;
    o.fill = i.fill;
    o.scale = i.scale;
    return o;
}

fn tile(uv: vec4<f32>, origin: vec2<f32>, scale: f32, p: vec2<f32>) -> f32 {
    let local = clamp((p - origin) / scale, vec2<f32>(-0.5), uv.zw + vec2<f32>(0.5));
    return textureSampleLevel(atlas, samp, (uv.xy + local) / c.atlas, 0.0).r;
}

fn layered(a: f32) -> f32 {
    return -log(1.0 - min(a, 0.99));
}

@fragment
fn fs(o: Out) -> @location(0) vec4<f32> {
    let p = o.pos.xy;
    let mode = o.place.w;
    if mode > 1.5 {
        let radius = o.place.z;
        let soft = o.tone.y;
        let d = length(p - o.place.xy);
        if mode > 2.5 {
            let t = 1.0 - clamp((d - radius) / max(soft, 0.001), 0.0, 1.0);
            return vec4<f32>(0.0, 0.0, 0.0, layered(o.tone.x * t * t));
        }
        let cover = clamp(radius + 0.5 - d, 0.0, 1.0);
        return vec4<f32>(cover, cover * o.tone.x, 0.0, 0.0);
    }
    var cover = tile(o.near, o.place.xy + o.offset.xy, o.scale.x, p);
    if mode > 0.5 {
        return vec4<f32>(0.0, 0.0, 0.0, layered(cover * o.tone.x));
    }
    if o.tone.w > 0.0 {
        cover = mix(cover, tile(o.far, o.place.xy + o.offset.zw, o.scale.y, p), o.tone.w);
    }
    let f = clamp(o.fill.z + o.fill.w * (p.x - 0.5), 0.0, 1.0);
    let bend = 2.0 * (o.tone.x + o.tone.z) - 4.0 * o.tone.y;
    let rise = 4.0 * o.tone.y - 3.0 * o.tone.x - o.tone.z;
    let alpha = clamp(o.tone.x + f * (rise + f * bend), 0.0, 1.0);
    let lit = clamp(mix(o.fill.x, o.fill.y, f), 0.0, 1.0);
    return vec4<f32>(cover, cover * alpha, cover * alpha * lit, 0.0);
}
