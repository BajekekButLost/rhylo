struct Intro {
    screen: vec4<f32>,
    reveal: vec4<f32>,
    wave: vec4<f32>,
    logo: vec4<f32>,
    look: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Intro;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var scene: texture_2d<f32>;
@group(0) @binding(3) var backdrop: texture_2d<f32>;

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

fn gradient_noise(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn fs(o: Out) -> @location(0) vec4<f32> {
    let size = u.screen.xy;
    let rel = o.pos.xy - u.reveal.xy;
    let d = length(rel);
    let dir = rel / max(d, 0.001);
    let edge = max(u.reveal.w, 1.0);
    let s = (d - u.reveal.z) / edge;
    let inside = 1.0 - smoothstep(-0.5, 0.5, s);
    let crest = exp(-s * s * 4.0);
    let push = dir * u.wave.x * crest / size;
    let fg_r = textureSample(scene, samp, o.uv - push * 1.18);
    let fg = textureSample(scene, samp, o.uv - push);
    let fg_b = textureSample(scene, samp, o.uv - push * 0.82);
    var front = vec4<f32>(fg_r.r, fg.g, fg_b.b, fg.a);
    front = vec4<f32>(front.rgb + vec3<f32>(crest * u.wave.y * front.a), front.a);
    var back = textureSample(backdrop, samp, o.uv + push * 0.5);
    back = vec4<f32>(back.rgb * (1.0 - u.screen.w), back.a);
    back = vec4<f32>(back.rgb + vec3<f32>(crest * u.wave.y * 0.5 * back.a), back.a);
    let c = mix(back, front, inside);
    let n = gradient_noise(o.pos.xy) + gradient_noise(o.pos.xy + vec2<f32>(37.0, 17.0)) - 1.0;
    let rgb = clamp(c.rgb * u.screen.z + vec3<f32>(n * c.a / 255.0), vec3<f32>(0.0), vec3<f32>(c.a));
    return vec4<f32>(rgb, c.a);
}
