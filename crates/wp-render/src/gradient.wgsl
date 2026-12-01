// Dégradé animé de l'étape 0 : couleurs qui tournent lentement + taches lumineuses mobiles.
// Chaque écran a une graine différente pour vérifier visuellement qu'ils sont indépendants.

struct Params {
    time: f32,
    seed: f32,
    width: f32,
    height: f32,
};

@group(0) @binding(0) var<uniform> p: Params;

struct VsOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

// Triangle plein écran sans tampon de sommets.
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: VsOut;
    o.pos = vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2f(uv.x, 1.0 - uv.y);
    return o;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4f {
    let aspect = p.width / max(p.height, 1.0);
    let q = vec2f(in.uv.x * aspect, in.uv.y);
    let t = p.time * 0.15 + p.seed * 1.7;

    var c = 0.5 + 0.5 * cos(t + vec3f(0.0, 2.1, 4.2) + q.x * 1.3 + q.y * 0.7);
    for (var k = 0; k < 4; k++) {
        let fk = f32(k);
        let center = vec2f(
            aspect * (0.5 + 0.4 * sin(t * 1.3 + fk * 1.9)),
            0.5 + 0.35 * cos(t * 1.1 + fk * 2.7),
        );
        let d = distance(q, center);
        c += 0.25 * exp(-d * d * 8.0) * (0.5 + 0.5 * cos(fk + vec3f(0.0, 2.0, 4.0) + t));
    }
    return vec4f(c * 0.8, 1.0);
}
