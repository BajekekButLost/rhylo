struct Scene {
    frame: vec4<f32>,
    look: vec4<f32>,
    mode: vec4<f32>,
    now: array<vec4<f32>, 6>,
    before: array<vec4<f32>, 6>,
}

@group(0) @binding(0) var<uniform> s: Scene;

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

fn hash(p: vec2<f32>) -> f32 {
    let h = dot(p, vec2<f32>(41.37, 289.13));
    return fract(sin(h) * 24634.6345);
}

fn lattice(i: vec2<i32>) -> f32 {
    var h = bitcast<u32>(i.x) * 0x8da6b343u + bitcast<u32>(i.y) * 0xd8163841u;
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    h = h ^ (h >> 15u);
    return f32(h >> 8u) / 16777216.0;
}

fn noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let i = vec2<i32>(cell);
    let f = p - cell;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = lattice(i);
    let b = lattice(i + vec2<i32>(1, 0));
    let c = lattice(i + vec2<i32>(0, 1));
    let d = lattice(i + vec2<i32>(1, 1));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var v = 0.0;
    var amp = 0.6;
    var q = p;
    for (var k = 0; k < 2; k = k + 1) {
        v = v + amp * noise(q);
        q = vec2<f32>(q.x * 1.71 - q.y * 0.53, q.x * 0.53 + q.y * 1.71) + vec2<f32>(3.1, 7.7);
        amp = amp * 0.45;
    }
    return v;
}

fn seed(k: i32, t: f32) -> vec2<f32> {
    let fk = f32(k);
    let a = 0.071 + 0.023 * fk;
    let b = 0.053 + 0.019 * fk;
    let home = vec2<f32>(fract(fk * 0.618 + 0.13), fract(fk * 0.382 + 0.71));
    return home + vec2<f32>(0.34 * sin(t * a + fk * 1.9), 0.3 * cos(t * b + fk * 2.7 + 0.4));
}

fn field(p: vec2<f32>, t: f32, now: bool) -> vec3<f32> {
    var acc = vec3<f32>(0.0);
    var total = 0.0;
    for (var k = 0; k < 6; k = k + 1) {
        var c = s.before[k];
        if (now) {
            c = s.now[k];
        }
        let d = p - seed(k, t);
        let w = (0.35 + c.a) / pow(dot(d, d) + 0.06, 1.6);
        acc = acc + c.rgb * w;
        total = total + w;
    }
    return acc / max(total, 0.0001);
}

fn soft_floor(x: vec3<f32>, knee: f32) -> vec3<f32> {
    return select(x, knee * exp((x - vec3<f32>(knee)) / knee), x < vec3<f32>(knee));
}

fn grade(c: vec3<f32>, vibrance: f32) -> vec3<f32> {
    let l = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    let boosted = mix(vec3<f32>(l), c, 1.0 + vibrance * 0.8);
    let low = soft_floor(boosted, 0.06);
    return vec3<f32>(1.0) - soft_floor(vec3<f32>(1.0) - low, 0.06);
}

@fragment
fn fs(o: Out) -> @location(0) vec4<f32> {
    let aspect = s.frame.x / max(s.frame.y, 1.0);
    let t = s.frame.z;
    let blend = clamp(s.frame.w, 0.0, 1.0);
    let mode = s.mode.x;
    let p = vec2<f32>((o.uv.x - 0.5) * max(aspect, 1.0) + 0.5, (o.uv.y - 0.5) / min(aspect, 1.0) + 0.5);
    let drift = vec2<f32>(fbm(p * 1.1 + vec2<f32>(t * 0.023, -t * 0.017)), fbm(p * 1.1 + vec2<f32>(5.3 - t * 0.019, 1.9 + t * 0.014)));
    let q = p + (drift - vec2<f32>(0.5)) * 0.28;
    let flow = mix(field(q, t, false), field(q, t, true), blend);
    let tilt = smoothstep(0.0, 1.0, o.uv.y * 0.75 + o.uv.x * 0.25);
    let still = mix(mix(s.before[0].rgb, s.before[1].rgb, tilt), mix(s.now[0].rgb, s.now[1].rgb, tilt), blend);
    let solid = mix(s.before[0].rgb, s.now[0].rgb, blend);
    var c = flow;
    if (mode > 0.5) {
        c = still;
    }
    if (mode > 1.5) {
        c = solid;
    }
    c = grade(c, s.look.x);
    let shade = 1.0 - s.look.y;
    let v = o.uv - vec2<f32>(0.5);
    let vignette = 1.0 - smoothstep(0.4, 1.0, length(v * vec2<f32>(1.0, 1.2))) * 0.4;
    c = c * shade * vignette * (1.0 + s.look.w * 0.08);
    let grain = (hash(o.pos.xy + vec2<f32>(fract(t * 13.0) * 97.0)) - 0.5) / 255.0;
    c = c + vec3<f32>(grain);
    let alpha = s.look.z;
    return vec4<f32>(c * alpha, alpha);
}
