struct Globals {
    screen: vec2<f32>,
    atlas: vec2<f32>,
}

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var backdrop: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var picture: texture_2d<f32>;
@group(0) @binding(4) var lyrics: texture_2d<f32>;

struct Inst {
    @location(0) rect: vec4<f32>,
    @location(1) shape: vec4<f32>,
    @location(2) fill: vec4<f32>,
    @location(3) stroke: vec4<f32>,
    @location(4) shade: vec4<f32>,
    @location(5) clip: vec4<f32>,
    @location(6) extra: vec4<f32>,
}

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) screen: vec2<f32>,
    @location(1) rect: vec4<f32>,
    @location(2) shape: vec4<f32>,
    @location(3) fill: vec4<f32>,
    @location(4) stroke: vec4<f32>,
    @location(5) shade: vec4<f32>,
    @location(6) clip: vec4<f32>,
    @location(7) extra: vec4<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, i: Inst) -> Out {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let grow = i.shape.z + i.shade.y + abs(i.shade.z) + 2.0;
    let p = i.rect.xy - vec2<f32>(grow) + corner * (i.rect.zw + vec2<f32>(grow * 2.0));
    var o: Out;
    o.pos = vec4<f32>(p.x / g.screen.x * 2.0 - 1.0, 1.0 - p.y / g.screen.y * 2.0, 0.0, 1.0);
    o.screen = p;
    o.rect = i.rect;
    o.shape = i.shape;
    o.fill = i.fill;
    o.stroke = i.stroke;
    o.shade = i.shade;
    o.clip = i.clip;
    o.extra = i.extra;
    return o;
}

fn rounded(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn triangle(p: vec2<f32>, p0: vec2<f32>, p1: vec2<f32>, p2: vec2<f32>) -> f32 {
    let e0 = p1 - p0;
    let e1 = p2 - p1;
    let e2 = p0 - p2;
    let v0 = p - p0;
    let v1 = p - p1;
    let v2 = p - p2;
    let pq0 = v0 - e0 * clamp(dot(v0, e0) / dot(e0, e0), 0.0, 1.0);
    let pq1 = v1 - e1 * clamp(dot(v1, e1) / dot(e1, e1), 0.0, 1.0);
    let pq2 = v2 - e2 * clamp(dot(v2, e2) / dot(e2, e2), 0.0, 1.0);
    let s = sign(e0.x * e2.y - e0.y * e2.x);
    let d = min(min(vec2<f32>(dot(pq0, pq0), s * (v0.x * e0.y - v0.y * e0.x)), vec2<f32>(dot(pq1, pq1), s * (v1.x * e1.y - v1.y * e1.x))), vec2<f32>(dot(pq2, pq2), s * (v2.x * e2.y - v2.y * e2.x)));
    return -sqrt(d.x) * sign(d.y);
}

@fragment
fn fs(o: Out) -> @location(0) vec4<f32> {
    let half = o.rect.zw * 0.5;
    let center = o.rect.xy + half;
    let radius = min(o.shape.x, min(half.x, half.y));
    let rel = o.screen - center;
    let flip = select(1.0, -1.0, o.extra.w > 1.5);
    let tri = triangle(vec2<f32>(rel.x * flip, rel.y), vec2<f32>(-half.x, -half.y), vec2<f32>(half.x, 0.0), vec2<f32>(-half.x, half.y)) - o.shape.x;
    let d = select(rounded(rel, half, radius), tri, o.extra.w > 0.5);
    let local = clamp((o.screen - o.rect.xy) / max(o.rect.zw, vec2<f32>(1.0)), vec2<f32>(0.0), vec2<f32>(1.0));
    let behind = textureSample(backdrop, samp, o.screen / g.screen);
    let pic = textureSample(picture, samp, mix(o.extra.zw, vec2<f32>(1.0) - o.extra.zw, local));
    let lyr = textureSample(lyrics, samp, (o.screen - o.rect.xy) / vec2<f32>(textureDimensions(lyrics)));
    let source = select(pic, lyr, o.extra.x > 1.5);
    let inside = clamp(0.5 - d, 0.0, 1.0);
    let glass = clamp(o.shape.w, 0.0, 1.0);
    let tint = vec4<f32>(o.fill.rgb * o.fill.a, o.fill.a);
    var body = behind * glass * (1.0 - tint.a) + tint;
    body = body + vec4<f32>(vec3<f32>(0.06 * glass * (1.0 - local.y)), 0.0);
    body = mix(body, source * o.extra.y, clamp(o.extra.x, 0.0, 1.0));
    let ring = clamp(0.5 - abs(d + o.shape.y * 0.5) + o.shape.y * 0.5, 0.0, 1.0) * step(0.001, o.shape.y);
    let edge = vec4<f32>(o.stroke.rgb * o.stroke.a, o.stroke.a) * ring;
    let soft = max(o.shape.z, 0.001);
    let ds = rounded(o.screen - center - vec2<f32>(0.0, o.shade.z), half, radius) - o.shade.y;
    let shadow_alpha = o.shade.w * (1.0 - smoothstep(-soft * 0.3, soft, ds)) * (1.0 - inside) * step(0.001, o.shape.z);
    let shadow = vec4<f32>(0.0, 0.0, 0.0, shadow_alpha);
    let clip_in = step(o.clip.x, o.screen.x) * step(o.clip.y, o.screen.y) * step(o.screen.x, o.clip.z) * step(o.screen.y, o.clip.w);
    let filled = body * inside;
    let out = edge + filled * (1.0 - edge.a);
    return (out + shadow * (1.0 - out.a)) * clip_in;
}
