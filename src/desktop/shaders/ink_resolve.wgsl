struct Canvas {
    size: vec2<f32>,
    atlas: vec2<f32>,
    text: vec4<f32>,
    lit: vec4<f32>,
    glow: vec4<f32>,
}

@group(0) @binding(0) var<uniform> c: Canvas;
@group(0) @binding(1) var sums: texture_2d<f32>;
@group(0) @binding(3) var before: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let x = f32((vi << 1u) & 2u);
    let y = f32(vi & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let at = vec2<i32>(pos.xy);
    let s = textureLoad(sums, at, 0);
    var alpha = 0.0;
    var ink = c.text.rgb;
    if s.r > 0.0005 {
        alpha = clamp(s.g / s.r, 0.0, 1.0) * min(s.r, 1.0);
        ink = mix(ink, c.lit.rgb, clamp(s.b / max(s.g, 0.0001), 0.0, 1.0));
    }
    let glow = 1.0 - exp(-s.a);
    let under = glow * (1.0 - alpha);
    let now = vec4<f32>(ink * alpha + c.glow.rgb * under, alpha + under);
    let keep = c.text.a;
    if keep <= 0.0 {
        return now;
    }
    return mix(now, textureLoad(before, at, 0), keep);
}
