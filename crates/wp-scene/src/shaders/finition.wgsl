//# colors
fn colors_color(c: Ctx, uv: vec2f, col: vec3f, light: f32, contrast: f32, saturation: f32, warmth: f32) -> vec3f {
    var o = (col - 0.5) * contrast + 0.5 + (light - 1.0) * 0.5;
    o = mix(vec3f(luma(o)), o, saturation);
    return max(o * (1.0 + vec3f(0.12, 0.01, -0.13) * warmth), vec3f(0.0));
}
//# vignette
fn vignette_color(c: Ctx, uv: vec2f, col: vec3f, strength: f32, size: f32) -> vec3f {
    let d = (c.s - 0.5) * vec2f(mix(1.0, aspect() * 0.62, 0.35), 1.0);
    return col * (1.0 - strength * smoothstep(0.34 * size, 0.92 * size, length(d) * 1.25));
}
//# bloom
fn bloom_color(c: Ctx, uv: vec2f, col: vec3f, strength: f32, threshold: f32) -> vec3f {
    let lod = env.picture.w;
    let b = max(pic_lod(uv, lod + 2.5) - threshold, vec3f(0.0)) * 0.55 + max(pic_lod(uv, lod + 4.3) - threshold, vec3f(0.0)) * 0.75;
    return screen_add(col, b * strength * 1.3);
}
//# grain
fn grain_color(c: Ctx, uv: vec2f, col: vec3f, strength: f32) -> vec3f {
    let cell = c.s * env.screen.xy / 1.5 + floor(c.t * 14.0) * vec2f(37.0, 71.0);
    return col + (hash(cell).x - 0.5) * 0.11 * strength * (1.0 - 0.6 * luma(col));
}
//# daylight
fn daylight_color(c: Ctx, uv: vec2f, col: vec3f, strength: f32) -> vec3f {
    // Suit l'heure du PC : nuit bleutée, lever et coucher dorés, jour neutre.
    let h = env.time.y;
    let sun = smoothstep(5.5, 9.0, h) * smoothstep(21.5, 17.5, h);
    let gold = smoothstep(5.5, 7.2, h) * smoothstep(9.5, 7.6, h) + smoothstep(17.0, 19.3, h) * smoothstep(21.8, 20.0, h);
    let night = mix(vec3f(luma(col)), col, 0.55) * vec3f(0.34, 0.44, 0.72);
    var o = mix(night, col, sun);
    o = mix(o, o * vec3f(1.22, 0.96, 0.72) + vec3f(0.035, 0.012, 0.0), gold);
    return mix(col, o, strength);
}
//# heat
fn heat_warp(c: Ctx, uv: vec2f, m: i32, strength: f32) -> vec2f {
    let z = zone(m, uv);
    if z < 0.004 { return vec2f(0.0); }
    let p = to_p(uv);
    let a = n1(p * vec2f(30.0, 13.0) + vec2f(0.0, c.t * 2.1));
    let b = n1(p * vec2f(47.0, 21.0) + vec2f(9.0, c.t * 3.3));
    return from_p(vec2f(a - 0.5, (b - 0.5) * 0.5) * 0.0075 * strength) * z;
}
//# screen
fn screen_color(c: Ctx, uv: vec2f, col: vec3f, strength: f32) -> vec3f {
    // Vieil écran : lignes, masque de couleur, bande qui descend.
    let y = c.s.y * 270.0;
    let scan = 0.5 + 0.5 * cos(y * TAU);
    let x = c.s.x * env.screen.x / 3.0;
    let mask = 0.86 + 0.28 * vec3f(step(fract(x), 0.333), step(abs(fract(x) - 0.5), 0.167), step(0.667, fract(x)));
    let roll = exp(-pow((fract(c.s.y - c.t * 0.07) - 0.5) * 9.0, 2.0)) * 0.06;
    let o = col * (0.78 + 0.34 * scan) * mask * 1.04 + roll;
    return mix(col, o, min(strength, 1.0));
}
