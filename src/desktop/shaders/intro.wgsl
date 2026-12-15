struct Intro {
    screen: vec4<f32>,
    reveal: vec4<f32>,
    wave: vec4<f32>,
    logo: vec4<f32>,
    look: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Intro;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(5) var keyed: texture_2d<f32>;
@group(0) @binding(6) var small: texture_2d<f32>;

struct Out {
    @builtin(position) pos: vec4<f32>,
}

const TAPS: i32 = 32;
const GOLDEN: f32 = 2.39996323;

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> Out {
    let corner = vec2<f32>(f32(vi & 1u), f32((vi >> 1u) & 1u));
    let margin = u.look.y;
    let lo = u.logo.xy - vec2<f32>(margin);
    let span = u.logo.zw + vec2<f32>(margin * 2.0);
    let p = lo + corner * span;
    var o: Out;
    o.pos = vec4<f32>(p.x / u.screen.x * 2.0 - 1.0, 1.0 - p.y / u.screen.y * 2.0, 0.0, 1.0);
    return o;
}

fn inside(uv: vec2<f32>) -> bool {
    return all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0));
}

fn ign(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn fs(o: Out) -> @location(0) vec4<f32> {
    let uv = (o.pos.xy - u.logo.xy) / u.logo.zw;
    let radius = u.look.y;
    if (radius < 0.5) {
        if (!inside(uv)) {
            return vec4<f32>(0.0);
        }
        return textureSampleLevel(keyed, samp, uv, 0.0) * u.look.x;
    }
    let coarse = radius > 3.0 * u.logo.z / f32(textureDimensions(small).x);
    let sigma = radius * 0.5;
    let spin = ign(o.pos.xy) * 6.2831853;
    var sum = vec4<f32>(0.0);
    var total = 0.0;
    for (var i = 0; i < TAPS; i = i + 1) {
        let r = sqrt((f32(i) + 0.5) / f32(TAPS)) * radius;
        let a = f32(i) * GOLDEN + spin;
        let at = uv + vec2<f32>(cos(a), sin(a)) * r / u.logo.zw;
        let w = exp(-(r * r) / (2.0 * sigma * sigma));
        if (inside(at)) {
            if (coarse) {
                sum = sum + textureSampleLevel(small, samp, at, 0.0) * w;
            } else {
                sum = sum + textureSampleLevel(keyed, samp, at, 0.0) * w;
            }
        }
        total = total + w;
    }
    return sum / total * u.look.x;
}
