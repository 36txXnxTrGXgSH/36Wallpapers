//# spectrum
fn spectrum_color(c: Ctx, uv: vec2f, col: vec3f, strength: f32, height: f32, count: f32, place: f32, low: vec3f, high: vec3f) -> vec3f {
    let n = floor(count);
    let x = c.s.x * n;
    let i = floor(x);
    let level = band((i + 0.5) / n);
    // Place : 0 en bas, 1 en haut, 2 au milieu (symétrique).
    var y = 1.0 - c.s.y;
    if place > 0.5 { y = c.s.y; }
    if place > 1.5 { y = abs(c.s.y - 0.5) * 2.0; }
    let top = 0.006 + level * height * 0.55;
    let across = abs(fract(x) - 0.5);
    let soft = n * 1.2 / env.screen.x;
    let bar = smoothstep(0.36 + soft, 0.36 - soft, across) * smoothstep(top + 0.002, top - 0.002, y);
    let tint = mix(low, high, clamp(y / max(height * 0.55, 0.01), 0.0, 1.0));
    let halo = exp(-max(y - top, 0.0) * 26.0) * smoothstep(0.5, 0.2, across) * level * 0.28;
    return screen_add(mix(col, tint, bar * 0.86 * strength), tint * halo * strength);
}
//# ring
fn ring_color(c: Ctx, uv: vec2f, col: vec3f, at: vec4f, strength: f32, low: vec3f, high: vec3f) -> vec3f {
    let d = to_p(uv) - to_p(at.xy);
    let radius = at.z * (1.0 + 0.10 * env.beat.x);
    let r = length(d);
    if r > radius * 3.2 { return col; }
    // Le spectre fait le tour, en miroir à gauche et à droite.
    let a = abs(atan2(d.x, -d.y)) / 3.14159265;
    let n = 48.0;
    let level = band((floor(a * n) + 0.5) / n);
    let across = abs(fract(a * n) - 0.5) * 6.2831853 * r / (2.0 * n);
    let long = radius * (0.05 + 0.95 * level);
    let w = 0.30 * 6.2831853 * radius / (2.0 * n);
    let bar = smoothstep(w, w * 0.55, across) * smoothstep(radius, radius * 1.015, r) * smoothstep(radius + long, radius + long * 0.96, r);
    let tint = mix(low, high, clamp((r - radius) / max(radius, 0.001), 0.0, 1.0));
    let edge = exp(-abs(r - radius) / (radius * 0.05)) * (0.35 + 0.65 * env.sound.y);
    return screen_add(mix(col, tint, bar * strength * 0.9), tint * edge * 0.55 * strength);
}
//# wave
fn wave_color(c: Ctx, uv: vec2f, col: vec3f, strength: f32, height: f32, position: f32, tint: vec3f) -> vec3f {
    var light = 0.0;
    for (var i = 0; i < 3; i++) {
        let k = f32(i);
        let x = c.s.x + 0.02 * k;
        let env_x = sin(x * 3.1416);
        let level = (band(abs(x - 0.5) * 1.6) + band(abs(x - 0.5) * 1.6 + 0.035) + band(abs(x - 0.5) * 1.6 + 0.07)) / 3.0;
        let y = position + sin(x * (9.0 + 5.0 * k) + c.t * (1.3 + 0.5 * k)) * height * 0.24 * env_x * (0.12 + level * 1.2);
        light += (0.0019 / (abs(c.s.y - y) + 0.0012)) * (0.55 - 0.13 * k) * (0.35 + 0.65 * env_x);
    }
    return screen_add(col, tint * light * strength);
}
//# pulse
fn pulse_warp(c: Ctx, uv: vec2f, strength: f32) -> vec2f {
    return (vec2f(0.5) - uv) * (env.beat.x * 0.020 + env.sound.y * 0.008) * strength;
}
//# glow
fn glow_color(c: Ctx, uv: vec2f, col: vec3f, strength: f32, low: vec3f, high: vec3f) -> vec3f {
    // Les bords s'allument avec les graves, le bas avec les aigus.
    let e = abs(c.s - 0.5) * 2.0;
    let side = pow(e.x, 3.5) * (0.25 * env.sound.y + 0.75 * env.beat.x);
    let floor_ = pow(c.s.y, 5.0) * env.sound.w;
    return screen_add(col, (low * side + high * floor_) * strength * 0.9);
}
//# shockwave
fn shockwave_warp(c: Ctx, uv: vec2f, at: vec4f, strength: f32) -> vec2f {
    let d = to_p(uv) - to_p(at.xy);
    let r = length(d);
    let front = env.beat.w * 0.85;
    let ring = exp(-pow((r - front) / 0.035, 2.0)) * exp(-env.beat.w * 2.6);
    return from_p(-d / max(r, 0.001) * ring * 0.020 * strength);
}
