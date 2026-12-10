struct Globals {
    screen: vec2<f32>,
    atlas: vec2<f32>,
}

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas_tex: texture_2d<f32>;
@group(0) @binding(2) var atlas_samp: sampler;

struct Inst {
    @location(0) rect: vec4<f32>,
    @location(1) uv: vec4<f32>,
    @location(2) lit: vec4<f32>,
    @location(3) dim: vec4<f32>,
    @location(4) params: vec4<f32>,
    @location(5) clip: vec4<f32>,
    @location(6) flags: vec4<f32>,
}

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local: vec2<f32>,
    @location(2) lit: vec4<f32>,
    @location(3) dim: vec4<f32>,
    @location(4) params: vec4<f32>,
    @location(5) clip: vec4<f32>,
    @location(6) flags: vec4<f32>,
    @location(7) screen: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, i: Inst) -> Out {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let p = i.rect.xy + corner * i.rect.zw;
    var o: Out;
    o.pos = vec4<f32>(p.x / g.screen.x * 2.0 - 1.0, 1.0 - p.y / g.screen.y * 2.0, 0.0, 1.0);
    o.uv = mix(i.uv.xy, i.uv.zw, corner) / g.atlas;
    o.local = corner * i.rect.zw;
    o.lit = i.lit;
    o.dim = i.dim;
    o.params = i.params;
    o.clip = i.clip;
    o.flags = i.flags;
    o.screen = p;
    return o;
}

@fragment
fn fs(o: Out) -> @location(0) vec4<f32> {
    let s = textureSample(atlas_tex, atlas_samp, o.uv);
    let inside = step(o.clip.x, o.screen.x) * step(o.clip.y, o.screen.y) * step(o.screen.x, o.clip.z) * step(o.screen.y, o.clip.w);
    let top_fade = select(1.0, smoothstep(o.clip.y, o.clip.y + o.flags.y, o.screen.y), o.flags.y > 0.0);
    let bottom_fade = select(1.0, 1.0 - smoothstep(o.clip.w - o.flags.z, o.clip.w, o.screen.y), o.flags.z > 0.0);
    let fade = top_fade * bottom_fade * inside;
    let feather = select(o.params.y, 0.001, abs(o.params.y) < 0.001);
    let t = clamp((o.params.x - o.local.x) / feather + 0.5, 0.0, 1.0);
    let col = mix(o.dim, o.lit, t);
    let cover = mix(s.a, s.g, clamp(o.params.w, 0.0, 1.0)) * (1.0 - 0.35 * clamp(o.params.w, 0.0, 1.0));
    let body = vec4<f32>(col.rgb * col.a, col.a) * cover;
    let glow_amount = s.r * o.params.z * t * o.lit.a;
    let glow = vec4<f32>(o.lit.rgb * glow_amount, glow_amount * 0.45);
    let mono = body + glow * (1.0 - body.a);
    let colored = s * col.a;
    return select(mono, colored, o.flags.x > 0.5) * fade;
}
