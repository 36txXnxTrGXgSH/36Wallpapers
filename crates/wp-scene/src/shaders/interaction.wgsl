//# parallax
fn parallax_warp(c: Ctx, uv: vec2f, strength: f32) -> vec2f {
    return (env.mouse.xy - 0.5) * vec2f(0.034, 0.024) * strength;
}
//# relief
fn relief_warp(c: Ctx, uv: vec2f, m: i32, strength: f32, sway: f32) -> vec2f {
    // Le premier plan bouge plus que le fond : effet de relief.
    let gaze = (env.mouse.xy - 0.5) * strength + vec2f(sin(c.t * 0.32), 0.5 * sin(c.t * 0.21)) * 0.5 * sway;
    let ground = 0.25 + 0.55 * smoothstep(0.25, 1.0, uv.y);
    var near = ground;
    if m >= 0 { near = max(ground * 0.5, zone(m, uv)); }
    return -gaze * vec2f(0.030, 0.016) * (near - 0.35);
}
//# camera
fn camera_warp(c: Ctx, uv: vec2f, strength: f32, kind: f32) -> vec2f {
    let t = c.t * 0.10;
    if kind < 0.5 { return (vec2f(0.5) - uv) * (0.5 - 0.5 * cos(t * 1.4)) * 0.075 * strength; }
    if kind < 1.5 { return vec2f(sin(t), 0.0) * 0.032 * strength; }
    return vec2f(sin(t * 2.3) + 0.5 * sin(t * 3.7), cos(t * 1.9)) * 0.011 * strength;
}
//# ripple
fn ripple_warp(c: Ctx, uv: vec2f, strength: f32, size: f32) -> vec2f {
    var d = vec2f(0.0);
    for (var i = 0; i < 4; i++) {
        let k = env.clicks[i];
        if k.z > 2.6 { continue; }
        let v = c.q - k.xy * vec2f(aspect(), 1.0);
        let r = length(v);
        let front = k.z * 0.34 * size;
        let w = (r - front) / (0.045 * size);
        d += v / max(r, 0.002) * sin(w * 3.0) * exp(-w * w) * exp(-k.z * 1.7) * 0.016;
    }
    return from_p(d * strength);
}
//# trail
fn trail_color(c: Ctx, uv: vec2f, col: vec3f, strength: f32, size: f32, tint: vec3f) -> vec3f {
    let v = c.q - env.mouse.xy * vec2f(aspect(), 1.0);
    let r = length(v) / (0.10 * size);
    var light = exp(-r * r * 1.6) * (0.10 + 0.32 * env.mouse.w);
    // Poussière lumineuse qui tourne autour du curseur.
    for (var i = 0; i < 9; i++) {
        let h = hash(vec2f(f32(i) * 3.0, 611.0));
        let a = c.t * (0.6 + h.x) + h.y * TAU;
        let at = vec2f(cos(a), sin(a * 1.2)) * (0.018 + 0.065 * h.z) * size;
        let d = length(v - at) / (0.0036 * size * (0.6 + h.w));
        light += exp(-d * d * 0.5) * (0.30 + 0.70 * env.mouse.w) * (0.6 + 0.4 * sin(c.t * 3.0 + h.x * TAU));
    }
    return screen_add(col, tint * light * strength * env.mouse.z);
}
//# torch
fn torch_color(c: Ctx, uv: vec2f, col: vec3f, strength: f32, size: f32) -> vec3f {
    let r = length(c.q - env.mouse.xy * vec2f(aspect(), 1.0)) / (0.30 * size);
    let lit = exp(-r * r * 1.3);
    let dark = col * (1.0 - 0.86 * strength);
    return mix(dark, col * vec3f(1.08, 1.03, 0.94), max(lit, 1.0 - env.mouse.z));
}
//# keywave
fn keywave_color(c: Ctx, uv: vec2f, col: vec3f, strength: f32, size: f32, tint: vec3f) -> vec3f {
    var light = vec3f(0.0);
    for (var i = 0; i < 4; i++) {
        let age = env.keys[i];
        if age > 1.6 { continue; }
        let at = vec2f((0.2 + 0.2 * f32(i)) * aspect(), 0.86);
        let r = length(c.q - at);
        let front = age * 0.65 * size;
        let ring = exp(-pow((r - front) / (0.020 * size), 2.0)) * exp(-age * 2.6);
        light += mix(tint, tint.zxy, f32(i) / 3.0) * (ring + 0.35 * exp(-r * r * 60.0 / size) * exp(-age * 5.0));
    }
    return screen_add(col, light * strength * 1.2);
}
