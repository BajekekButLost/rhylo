struct Globals {
    screen: vec2<f32>,
    atlas: vec2<f32>,
}

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var backdrop: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
@group(0) @binding(3) var picture: texture_2d<f32>;
@group(0) @binding(4) var lyrics: texture_2d<f32>;
@group(0) @binding(5) var video0: texture_2d<f32>;
@group(0) @binding(6) var video1: texture_2d<f32>;
@group(0) @binding(7) var video2: texture_2d<f32>;
@group(0) @binding(8) var video3: texture_2d<f32>;

struct Inst {
    @location(0) rect: vec4<f32>,
    @location(1) shape: vec4<f32>,
    @location(2) fill: vec4<f32>,
    @location(3) stroke: vec4<f32>,
    @location(4) shade: vec4<f32>,
    @location(5) clip: vec4<f32>,
    @location(6) extra: vec4<f32>,
    @location(7) mat: vec4<f32>,
    @location(8) edge: vec4<f32>,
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
    @location(8) mat: vec4<f32>,
    @location(9) edge: vec4<f32>,
}

const LIGHT: vec2<f32> = vec2<f32>(-0.5, -0.866);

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
    o.mat = i.mat;
    o.edge = i.edge;
    return o;
}

fn sd_arc(p_in: vec2<f32>, sc: vec2<f32>, ra: f32, rb: f32) -> f32 {
    let p = vec2<f32>(abs(p_in.x), p_in.y);
    if sc.y * p.x > sc.x * p.y {
        return length(p - sc * ra) - rb;
    }
    return abs(length(p) - ra) - rb;
}

fn rounded(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn rounded_normal(p: vec2<f32>, half: vec2<f32>, r: f32) -> vec2<f32> {
    let q = abs(p) - half + vec2<f32>(r);
    let s = select(vec2<f32>(-1.0), vec2<f32>(1.0), p >= vec2<f32>(0.0));
    if max(q.x, q.y) > 0.0 {
        let m = max(q, vec2<f32>(0.0));
        let l = length(m);
        if l > 0.0001 {
            return s * m / l;
        }
    }
    return select(vec2<f32>(0.0, s.y), vec2<f32>(s.x, 0.0), q.x > q.y);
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

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn frosted(o: Out, half: vec2<f32>, n: vec2<f32>, d: f32) -> vec3<f32> {
    let small = min(half.x, half.y);
    let bend = min(small * 0.16, 7.0) * exp(d / max(small * 0.3, 1.0));
    let uv = (o.screen - n * bend) / g.screen;
    var c = textureSample(backdrop, samp, uv).rgb;
    let l = luma(c);
    c = max(mix(vec3<f32>(l), c, 1.28), vec3<f32>(0.0));
    c = mix(c, o.fill.rgb, clamp(o.fill.a, 0.0, 1.0));
    let cap = o.mat.z;
    if cap > 0.0 {
        let k = luma(c);
        let r = k / pow(1.0 + pow(k / cap, 3.0), 1.0 / 3.0);
        let keep = r / max(k, 0.0001);
        c = mix(vec3<f32>(r), c * keep, 0.3 + 0.7 * keep);
    }
    return c;
}

fn yuv_at(tex: texture_2d<f32>, uv_in: vec2<f32>) -> vec4<f32> {
    let t = 1.0 / vec2<f32>(textureDimensions(tex));
    let uv = clamp(uv_in, vec2<f32>(0.0), vec2<f32>(1.0));
    let luma_y = min(uv.y * (2.0 / 3.0), 2.0 / 3.0 - t.y);
    let ly = textureSampleLevel(tex, samp, vec2<f32>(uv.x, luma_y), 0.0).r;
    let cy = clamp(2.0 / 3.0 + uv.y / 3.0, 2.0 / 3.0 + t.y, 1.0 - t.y);
    let cx = clamp(uv.x * 0.5, t.x, 0.5 - t.x);
    let cu = textureSampleLevel(tex, samp, vec2<f32>(cx, cy), 0.0).r;
    let cv = textureSampleLevel(tex, samp, vec2<f32>(cx + 0.5, cy), 0.0).r;
    let y = (ly - 0.0627451) * 1.1643836;
    let u = (cu - 0.5019608) * 1.1383929;
    let v = (cv - 0.5019608) * 1.1383929;
    let rgb = vec3<f32>(y + 1.5748 * v, y - 0.1873 * u - 0.4681 * v, y + 1.8556 * u);
    return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

fn video_at(slot: f32, uv: vec2<f32>) -> vec4<f32> {
    if slot < 0.5 {
        return yuv_at(video0, uv);
    }
    if slot < 1.5 {
        return yuv_at(video1, uv);
    }
    if slot < 2.5 {
        return yuv_at(video2, uv);
    }
    return yuv_at(video3, uv);
}

fn cover_at(slot: f32, uv: vec2<f32>) -> vec4<f32> {
    if slot > 1.5 {
        return video_at(slot - 2.0, uv);
    }
    return textureSampleLevel(picture, samp, vec2<f32>(slot + clamp(uv.x, 0.001, 0.999) * 0.5, clamp(uv.y, 0.001, 0.999)), 0.0);
}

fn fade_in(width: f32, dist: f32) -> f32 {
    if width <= 0.0 {
        return 1.0;
    }
    let t = clamp(dist / width, 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn dither(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

fn edge_glow(o: Out, edge_u: f32, inward: f32, v: f32, dist: f32, size: vec2<f32>) -> vec4<f32> {
    let tall = (size.y * 0.07 + dist * 1.5) / max(size.y, 1.0) * o.shade.w;
    let deep = (0.08 + 0.12 * clamp(dist / max(size.x * 0.25, 1.0), 0.0, 1.0)) * o.shade.z;
    let turn = dither(o.screen) * 6.2831853;
    var acc = vec4<f32>(0.0);
    var total = 0.0;
    for (var i = 0; i < 40; i = i + 1) {
        let r = sqrt((f32(i) + 0.5) / 40.0);
        let a = f32(i) * 2.39996 + turn;
        let p = vec2<f32>(cos(a), sin(a)) * r;
        let weight = 1.0 - r * r * 0.7;
        let at = vec2<f32>(edge_u + inward * (p.x * 0.5 + 0.5) * deep, v + p.y * tall);
        acc = acc + cover_at(o.extra.z, at) * weight;
        total = total + weight;
    }
    return acc / total;
}

fn immersive(o: Out, local: vec2<f32>) -> vec4<f32> {
    let glow_l = o.fill.x;
    let glow_r = o.fill.y;
    let size = vec2<f32>(max(o.rect.z - glow_l - glow_r, 1.0), o.rect.w);
    let raw = local * o.rect.zw - vec2<f32>(glow_l, 0.0);
    let px = clamp(raw, vec2<f32>(0.0), size);
    let far = size - px;
    let inner = px / size;
    let uv = o.shade.xy + inner * o.shade.zw;
    let out_l = -raw.x;
    let out_r = raw.x - size.x;
    let blur = o.edge.w * (1.0 - smoothstep(o.mat.w * 0.5, o.mat.w * 0.88, far.y));
    var c = cover_at(o.extra.z, uv);
    var shine = 1.0;
    if out_l > 0.0 || out_r > 0.0 {
        let left = out_l > 0.0;
        let dist = select(out_r, out_l, left);
        let reach = max(select(o.fill.w, o.fill.z, left), 1.0);
        let t = clamp(dist / reach, 0.0, 1.0);
        let edge_u = select(o.shade.x + o.shade.z, o.shade.x, left);
        c = edge_glow(o, edge_u, select(-1.0, 1.0, left), uv.y, dist, size);
        let faded = select(o.mat.y, o.mat.x, left);
        let ease = 1.0 - smoothstep(0.0, 1.0, t);
        shine = ease * ease * (3.0 - 2.0 * ease) * (1.0 - clamp(faded / (0.5 * size.x), 0.0, 1.0));
    } else if blur > 0.0005 {
        var acc = c;
        for (var i = 0; i < 24; i = i + 1) {
            let a = f32(i) * 2.39996;
            let r = sqrt((f32(i) + 0.5) / 24.0) * blur;
            acc = acc + cover_at(o.extra.z, uv + vec2<f32>(cos(a), sin(a)) * r);
        }
        c = acc / 25.0;
    }
    if out_l <= 0.0 && out_r <= 0.0 {
        let soft_l = min(glow_l * 2.0, size.x * 0.12);
        let soft_r = min(glow_r * 2.0, size.x * 0.12);
        if soft_l > 0.5 && px.x < soft_l {
            let melt = 1.0 - smoothstep(0.0, soft_l, px.x);
            c = mix(c, edge_glow(o, o.shade.x, 1.0, uv.y, 0.0, size), melt);
        } else if soft_r > 0.5 && far.x < soft_r {
            let melt = 1.0 - smoothstep(0.0, soft_r, far.x);
            c = mix(c, edge_glow(o, o.shade.x + o.shade.z, -1.0, uv.y, 0.0, size), melt);
        }
    }
    let across = select(fade_in(o.mat.x, px.x) * fade_in(o.mat.y, far.x), 1.0, out_l > 0.0 || out_r > 0.0);
    let mask = across * fade_in(o.mat.z, px.y) * fade_in(o.mat.w, far.y);
    let reach = 0.3 * min(size.x, size.y);
    var dark = 0.0;
    if o.mat.x <= 0.0 {
        dark = max(dark, (1.0 - fade_in(reach, px.x)) * (1.0 - smoothstep(0.0, 24.0, glow_l)));
    }
    if o.mat.y <= 0.0 {
        dark = max(dark, (1.0 - fade_in(reach, far.x)) * (1.0 - smoothstep(0.0, 24.0, glow_r)));
    }
    if o.mat.z <= 0.0 {
        dark = max(dark, 1.0 - fade_in(reach, px.y));
    }
    if o.mat.w <= 0.0 {
        dark = max(dark, 1.0 - fade_in(reach, far.y));
    }
    let lit = 1.0 - o.edge.z * dark * dark;
    let zone = (1.0 - smoothstep(o.mat.w * 0.55, o.mat.w * 1.2, far.y)) * step(0.001, o.mat.w);
    let l = luma(c.rgb);
    let tamed = l / pow(1.0 + pow(l / 0.34, 3.0), 1.0 / 3.0);
    let calm = mix(1.0, tamed / max(l, 0.0001), zone) * (1.0 - 0.18 * zone);
    return vec4<f32>(c.rgb * lit * calm, 1.0) * mask * shine;
}

@fragment
fn fs(o: Out) -> @location(0) vec4<f32> {
    let half = o.rect.zw * 0.5;
    let center = o.rect.xy + half;
    let radius = min(o.shape.x, min(half.x, half.y));
    let rel = o.screen - center;
    let flip = select(1.0, -1.0, o.extra.w > 1.5);
    let tri = triangle(vec2<f32>(rel.x * flip, rel.y), vec2<f32>(-half.x, -half.y), vec2<f32>(half.x, 0.0), vec2<f32>(-half.x, half.y)) - o.shape.x;
    let turn = vec2<f32>(cos(o.extra.z), sin(o.extra.z));
    let spun = vec2<f32>(turn.x * rel.x + turn.y * rel.y, -turn.y * rel.x + turn.x * rel.y);
    let arc = sd_arc(spun, vec2<f32>(sin(o.shade.x), cos(o.shade.x)), o.shape.x, o.shape.y);
    let is_arc = o.extra.w > 2.5 && o.extra.w < 3.5;
    let is_immersive = o.extra.w > 4.5;
    let d = select(select(rounded(rel, half, radius), tri, o.extra.w > 0.5 && o.extra.w < 2.5), arc, is_arc);
    let n = rounded_normal(rel, half, radius);
    let local = clamp((o.screen - o.rect.xy) / max(o.rect.zw, vec2<f32>(1.0)), vec2<f32>(0.0), vec2<f32>(1.0));
    var pic = textureSample(picture, samp, vec2<f32>(o.extra.z + clamp(local.x, 0.001, 0.999) * 0.5, local.y));
    let lyr = textureSample(lyrics, samp, (o.screen - o.rect.xy) / vec2<f32>(textureDimensions(lyrics)));
    if o.extra.z > 1.5 && !is_immersive {
        pic = video_at(o.extra.z - 2.0, o.fill.xy + local * o.fill.zw);
    }
    var source = select(pic, lyr, o.extra.x > 1.5);
    if is_immersive {
        source = immersive(o, local);
    }
    let inside = clamp(0.5 - d, 0.0, 1.0);
    let glass = clamp(o.shape.w, 0.0, 1.0);
    let depth = max(-d, 0.0);
    let facing = dot(n, LIGHT);
    let lit = 0.16 + 0.84 * pow(0.5 + 0.5 * facing, 2.4) + 0.42 * pow(max(-facing, 0.0), 3.0);
    let light = mix(1.0, lit, clamp(o.mat.x, 0.0, 1.0));
    let frost = frosted(o, half, n, d);
    var body = vec4<f32>(o.fill.rgb * o.fill.a, o.fill.a);
    body = select(body, vec4<f32>(frost * glass, glass), glass > 0.0);
    let sheen = o.mat.y * (1.0 - smoothstep(0.0, 0.62, local.y)) * (0.35 + 0.65 * (1.0 - smoothstep(0.0, 1.0, abs(local.x - 0.35) * 1.6)));
    let glow = o.mat.x * o.stroke.a * light * (0.32 * exp(-depth / max(o.shape.y * 2.0, 1.0)) + 0.14 * exp(-depth / max(o.shape.y * 9.0, 3.0)));
    let shine = clamp(sheen + glow, 0.0, 1.0);
    body = vec4<f32>(vec3<f32>(shine), shine) + body * (1.0 - shine);
    let press = o.mat.w * (1.0 - smoothstep(0.0, max(min(half.x, half.y) * 0.5, 3.0), depth)) * (0.45 + 0.55 * max(-n.y, 0.0));
    body = vec4<f32>(body.rgb * (1.0 - 0.5 * clamp(press, 0.0, 1.0)), body.a);
    body = mix(body, source * o.extra.y, clamp(o.extra.x, 0.0, 1.0));
    let ring = clamp(0.5 - abs(d + o.shape.y * 0.5) + o.shape.y * 0.5, 0.0, 1.0) * step(0.001, o.shape.y);
    let edge_a = o.stroke.a * clamp(light, 0.0, 1.0) * ring;
    let edge = vec4<f32>(o.stroke.rgb * edge_a, edge_a);
    let soft = max(o.shape.z, 0.001);
    let ds = rounded(o.screen - center - vec2<f32>(0.0, o.shade.z), half, radius) - o.shade.y;
    let ambient = pow(1.0 - smoothstep(-soft * 0.35, soft, ds), 2.0);
    let dc = rounded(o.screen - center - vec2<f32>(0.0, o.shade.z * 0.3), half, radius);
    let grounded = select(1.0 - clamp(o.shade.x, 0.0, 1.0), 1.0, is_arc);
    let contact = (1.0 - smoothstep(-1.0, max(soft * 0.16, 1.5), dc)) * grounded;
    let shadow_alpha = o.shade.w * clamp(ambient * 0.8 + contact * 0.45, 0.0, 1.0) * (1.0 - inside) * step(0.001, o.shape.z);
    let shadow = vec4<f32>(0.0, 0.0, 0.0, shadow_alpha);
    var clip_in = step(o.clip.x, o.screen.x) * step(o.clip.y, o.screen.y) * step(o.screen.x, o.clip.z) * step(o.screen.y, o.clip.w);
    if o.edge.x > 0.0 {
        clip_in = clip_in * smoothstep(o.clip.y, o.clip.y + o.edge.x, o.screen.y);
    }
    if o.edge.y > 0.0 {
        clip_in = clip_in * (1.0 - smoothstep(o.clip.w - o.edge.y, o.clip.w, o.screen.y));
    }
    let filled = body * inside;
    let out = edge + filled * (1.0 - edge.a);
    return (out + shadow * (1.0 - out.a)) * clip_in;
}
