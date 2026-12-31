// Copie d'une image vers une autre taille : réduction simple (niveaux de détail) ou
// agrandissement net (qualité réduite).

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    var out: VertexOut;
    out.position = vec4f(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.uv = corner;
    return out;
}

@fragment
fn fs_copy(in: VertexOut) -> @location(0) vec4f {
    return textureSampleLevel(source, smooth_sampler, in.uv, 0.0);
}

/// Catmull-Rom en neuf lectures : plus net qu'une interpolation simple.
@fragment
fn fs_sharp(in: VertexOut) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(source));
    let p = in.uv * size;
    let center = floor(p - 0.5) + 0.5;
    let f = p - center;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let a = (center - 1.0) / size;
    let b = (center + w2 / w12) / size;
    let c = (center + 2.0) / size;
    var o = vec3f(0.0);
    o += textureSampleLevel(source, smooth_sampler, vec2f(a.x, a.y), 0.0).rgb * w0.x * w0.y;
    o += textureSampleLevel(source, smooth_sampler, vec2f(b.x, a.y), 0.0).rgb * w12.x * w0.y;
    o += textureSampleLevel(source, smooth_sampler, vec2f(c.x, a.y), 0.0).rgb * w3.x * w0.y;
    o += textureSampleLevel(source, smooth_sampler, vec2f(a.x, b.y), 0.0).rgb * w0.x * w12.y;
    o += textureSampleLevel(source, smooth_sampler, vec2f(b.x, b.y), 0.0).rgb * w12.x * w12.y;
    o += textureSampleLevel(source, smooth_sampler, vec2f(c.x, b.y), 0.0).rgb * w3.x * w12.y;
    o += textureSampleLevel(source, smooth_sampler, vec2f(a.x, c.y), 0.0).rgb * w0.x * w3.y;
    o += textureSampleLevel(source, smooth_sampler, vec2f(b.x, c.y), 0.0).rgb * w12.x * w3.y;
    o += textureSampleLevel(source, smooth_sampler, vec2f(c.x, c.y), 0.0).rgb * w3.x * w3.y;
    return vec4f(clamp(o, vec3f(0.0), vec3f(1.0)), 1.0);
}
