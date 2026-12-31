//# aurora
fn aurora_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, strength: f32, height: f32, low: vec3f, high: vec3f) -> vec3f {
    let z = zone(m, uv);
    if z < 0.004 { return col; }
    let t = c.t * 0.05;
    let q = c.q;
    var light = vec3f(0.0);
    for (var i = 0; i < 3; i++) {
        let k = f32(i);
        // Un rideau : une ligne ondulante, des plis, et une lumière qui monte.
        let base = 0.40 * height + 0.15 * k * height + (fbm2(vec2f(q.x * 0.9 + k * 7.0, t * 1.3 + k)) - 0.5) * 0.42;
        let up = base - q.y;
        let folds = fbm(vec2f(q.x * 5.0 + k * 13.0 + 2.2 * fbm2(vec2f(q.x * 1.5, t * 2.0 + k)), t * 2.6));
        let rays = 0.55 + 0.45 * n1(vec2f(q.x * 46.0 + k * 31.0 + folds * 9.0, t * 6.0));
        let body = smoothstep(-0.025, 0.02, up) * exp(-max(up, 0.0) * (5.2 - 0.9 * k) / height);
        let glow = body * rays * smoothstep(0.30, 0.78, folds);
        light += mix(low, high, smoothstep(0.0, 0.30 * height, up)) * glow * (0.95 - 0.2 * k);
    }
    return screen_add(col, light * strength * z);
}
//# rainbow
fn rainbow_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, strength: f32, size: f32, position: f32) -> vec3f {
    let z = zone(m, uv);
    if z < 0.004 { return col; }
    let center = vec2f(position * aspect(), 0.78);
    let r = length((c.q - center) * vec2f(0.92, 1.0));
    let radius = 0.62 * size;
    let x = (radius - r) / (0.085 * size);
    let breath = 0.75 + 0.25 * sin(c.t * 0.25) * fbm2(c.q * 2.0 + c.t * 0.04);
    let arc = smoothstep(0.0, 0.25, x) * smoothstep(1.0, 0.75, x);
    let main = hue_color(x * 0.78) * arc;
    // Second arc, plus pâle, couleurs inversées.
    let x2 = (r - radius * 1.24) / (0.12 * size);
    let second = hue_color(x2 * 0.78) * smoothstep(0.0, 0.3, x2) * smoothstep(1.0, 0.7, x2) * 0.30;
    let fade = smoothstep(0.80, 0.35, c.s.y);
    return screen_add(col, (main + second) * strength * breath * fade * z * 0.42);
}
//# meteors
fn meteors_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, tint: vec3f) -> vec3f {
    let z = zone(m, uv);
    if z < 0.004 { return col; }
    var light = vec3f(0.0);
    for (var i = 0; i < 5; i++) {
        let k = f32(i);
        let period = 3.2 + k * 1.37;
        let clock = c.t / period + k * 0.37;
        let r = hash(vec2f(floor(clock), k * 9.0 + 501.0));
        if r.x > amount { continue; }
        let f = fract(clock) * period;
        let origin = vec2f((0.05 + 1.05 * r.y) * aspect(), -0.05 + 0.40 * r.z);
        let dir = normalize(vec2f(-0.9 - 0.5 * r.w, 0.42 + 0.3 * r.y));
        let head = origin + dir * f * 0.95;
        let tail = head - dir * min(f * 0.8, 0.24);
        let d = segment(c.q, tail, head);
        let life = smoothstep(0.0, 0.08, f) * smoothstep(1.15, 0.55, f);
        let width = 0.0013 + 0.0012 * d.y;
        light += mix(tint, vec3f(1.0), d.y) * exp(-pow(d.x / width, 2.0)) * d.y * d.y * life * 1.6;
        light += tint * exp(-length(c.q - head) * 130.0) * life;
    }
    return screen_add(col, light * z);
}
