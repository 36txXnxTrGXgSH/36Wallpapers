//# water
fn water_warp(c: Ctx, uv: vec2f, m: i32, strength: f32, scale: f32) -> vec2f {
    let z = zone(m, uv);
    if z < 0.004 { return vec2f(0.0); }
    let p = to_p(uv);
    let t = c.t;
    // Perspective : vagues plus fines vers l'horizon (haut de l'image).
    let near = mix(0.4, 1.15, smoothstep(0.35, 1.0, uv.y));
    let f = scale / near;
    let w = n1(vec2f(p.x * scale * 3.0, p.y * f * 9.0) + vec2f(t * 0.25, -t * 0.35));
    var d: vec2f;
    d.x = sin(p.y * f * 105.0 + w * 9.0 - t * 1.7) + 0.6 * sin(p.y * f * 61.0 - w * 7.0 + t * 1.1);
    d.y = 0.55 * sin(p.x * scale * 13.0 + p.y * f * 47.0 + w * 6.0 + t * 1.3);
    d *= 0.0030 * near * strength;
    // La rive ne bouge pas : ni départ ni arrivée hors de l'eau.
    return from_p(d) * z * zone(m, uv + from_p(d) * 2.0);
}
fn water_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, strength: f32, scale: f32) -> vec3f {
    let z = zone(m, uv);
    if z < 0.004 { return col; }
    let p = to_p(uv);
    let t = c.t;
    // Rangées de vaguelettes serrées à l'horizon, larges au premier plan.
    let row = log(0.12 + max(uv.y - 0.30, 0.0)) * 62.0 * scale;
    let long = 13.0 * scale;
    let crest = n1(vec2f(p.x * long, row) + vec2f(t * 0.5, -t * 0.8));
    let sparkle = n1(vec2f(p.x * long * 3.7, row * 2.1) + vec2f(-t * 1.1, t * 0.7));
    let glint = smoothstep(0.60, 0.95, crest) * smoothstep(0.48, 0.92, sparkle);
    let light = luma(col);
    return col * (1.0 + (crest - 0.5) * 0.16 * strength * z) + glint * z * strength * (0.08 + light * 0.75) * mix(vec3f(1.0), col / max(light, 0.05), 0.35);
}
//# clouds
fn clouds_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, strength: f32, direction: f32) -> vec3f {
    let z = zone(m, uv);
    if z < 0.004 { return col; }
    // Deux copies du ciel glissent, chacune revient au départ quand l'autre la masque.
    let p = to_p(uv);
    let drift = vec2f(direction, 0.0) * (0.05 + 0.03 * (1.0 - uv.y));
    let curl = (vec2f(fbm2(p * 3.0 + 3.1), fbm2(p * 3.0 + 41.7)) - 0.5) * 0.028;
    let phase = c.t * 0.055;
    let a = fract(phase);
    let b = fract(phase + 0.5);
    let ua = uv - from_p((drift + curl) * (a - 0.5) * strength);
    let ub = uv - from_p((drift + curl) * (b - 0.5) * strength);
    // Hors du ciel (montagne, toit), on lit le prolongement du ciel préparé d'avance.
    let ca = mix(plate_at(ua), pic(ua), smoothstep(0.55, 0.98, zone(m, ua)));
    let cb = mix(plate_at(ub), pic(ub), smoothstep(0.55, 0.98, zone(m, ub)));
    let moved = mix(ca, cb, abs(a * 2.0 - 1.0));
    let shade = 1.0 + (fbm2(p * 2.2 - vec2f(direction * c.t * 0.03, 0.0)) - 0.5) * 0.16 * strength;
    return mix(col, moved * shade, z);
}
//# stars
fn stars_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, strength: f32, amount: f32, tint: vec3f) -> vec3f {
    let z = zone(m, uv);
    if z < 0.004 { return col; }
    var o = col;
    // Étoiles déjà peintes : elles scintillent.
    let here = luma(col);
    let around = luma(pic_lod(uv, env.picture.w + 4.0));
    let bright = smoothstep(0.08, 0.35, here - around) * (1.0 - smoothstep(0.25, 0.55, around));
    let own = hash(to_p(uv) * 70.0);
    o *= 1.0 + bright * strength * 0.6 * sin(c.t * (1.5 + own.x * 3.0) + own.y * TAU) * z;
    // Étoiles ajoutées, plus discrètes là où le ciel est clair.
    for (var k = 0; k < 3; k++) {
        let g = to_p(uv) * (34.0 + 31.0 * f32(k)) + f32(k) * 19.0;
        let r = hash(floor(g) + f32(k) * 53.0);
        if r.w > amount * 0.45 { continue; }
        let d = length(fract(g) - 0.5 - (r.xy - 0.5) * 0.7);
        let size = 0.035 + 0.075 * r.z * r.z;
        let blink = 0.62 + 0.38 * sin(c.t * (0.7 + r.x * 2.6) + r.y * TAU);
        let core = smoothstep(size, 0.0, d) + 0.16 * smoothstep(size * 4.0, 0.0, d);
        o = screen_add(o, tint * core * blink * strength * z * (1.0 - smoothstep(0.25, 0.7, around)));
    }
    return o;
}
//# fire
fn fire_warp(c: Ctx, uv: vec2f, m: i32, strength: f32) -> vec2f {
    let z = zone(m, uv);
    if z < 0.004 { return vec2f(0.0); }
    let p = to_p(uv);
    let t = c.t;
    let a = fbm2(p * vec2f(15.0, 9.0) + vec2f(0.0, t * 2.3));
    let b = fbm2(p * vec2f(31.0, 17.0) + vec2f(7.0, t * 4.1));
    let d = vec2f((a - 0.5) * 0.034 + (b - 0.5) * 0.014, (a - 0.42) * 0.046) * strength;
    return from_p(d) * z;
}
fn fire_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, strength: f32) -> vec3f {
    let t = c.t;
    let p = to_p(uv);
    let z = zone(m, uv);
    let flick = (n1(vec2f(t * 5.1, 3.0)) - 0.5) * 0.6 + (n1(vec2f(t * 11.3, 9.0)) - 0.5) * 0.3;
    var o = col;
    if z > 0.004 {
        let tongue = fbm2(p * vec2f(19.0, 11.0) + vec2f(0.0, t * 3.0));
        o *= 1.0 + z * strength * (flick * 0.55 + (tongue - 0.5) * 0.9 * smoothstep(0.15, 0.6, luma(col)));
    }
    // Lueur qui danse autour du foyer, puis étincelles qui montent.
    let near = max(max(zone(m, uv + vec2f(0.0, 0.10)), zone(m, uv + vec2f(0.05, 0.03))), zone(m, uv - vec2f(0.05, -0.03)));
    o += o * vec3f(1.0, 0.45, 0.12) * near * (0.18 + flick * 0.35) * strength;
    let origin = max(zone(m, uv + vec2f(0.0, 0.14)), max(zone(m, uv + vec2f(0.0, 0.26)), z));
    if origin > 0.01 {
        for (var k = 0; k < 2; k++) {
            let f = flyer(p, f32(k) + 3.0, 15.0 + 9.0 * f32(k), vec2f(0.15, -1.6), 0.22, 0.34 * strength, t);
            let glow = smoothstep(0.055, 0.0, length(f.local * vec2f(1.0, 0.6)));
            o = screen_add(o, vec3f(1.0, 0.55, 0.16) * glow * f.alive * origin * (0.5 + 0.5 * sin(t * 9.0 + f.id.x * TAU)) * 1.7);
        }
    }
    return o;
}
//# candle
fn candle_color(c: Ctx, uv: vec2f, col: vec3f, at: vec4f, strength: f32, tint: vec3f) -> vec3f {
    let d = to_p(uv) - to_p(at.xy);
    let size = max(at.z, 0.004);
    let t = c.t;
    let k = at.x * 41.0 + at.y * 17.0;
    let flick = (n1(vec2f(t * 2.3, k)) - 0.5) * 0.9 + (n1(vec2f(t * 6.1, k + 40.0)) - 0.5) * 0.55 + (n1(vec2f(t * 0.5, k + 80.0)) - 0.5) * 0.6;
    let r = length(d) / size;
    let wide = exp(-r * r * 0.018);
    let close = exp(-r * r * 0.35);
    let e = strength * (1.0 + flick);
    return screen_add(col * (1.0 + wide * strength * flick * 0.55), tint * (close * 0.42 * e + wide * 0.07 * e));
}
//# lamp
fn lamp_color(c: Ctx, uv: vec2f, col: vec3f, at: vec4f, strength: f32, flicker: f32, tint: vec3f) -> vec3f {
    let d = to_p(uv) - to_p(at.xy);
    let r = length(d) / max(at.z, 0.004);
    let slow = 0.5 + 0.5 * sin(c.t * 0.9 + at.x * 30.0);
    // Faux contact : quelques baisses brèves et irrégulières.
    let drop = step(0.86, n1(vec2f(c.t * 7.0, at.y * 50.0))) * flicker;
    let e = strength * (0.85 + 0.15 * slow) * (1.0 - 0.8 * drop);
    let wide = exp(-r * r * 0.022);
    return screen_add(col * (1.0 - wide * drop * 0.35), tint * e * (exp(-r * r * 0.4) * 0.35 + wide * 0.09));
}
//# moon
fn moon_color(c: Ctx, uv: vec2f, col: vec3f, at: vec4f, strength: f32, tint: vec3f) -> vec3f {
    let d = to_p(uv) - to_p(at.xy);
    let r = length(d) / max(at.z, 0.004);
    let breath = 0.85 + 0.15 * sin(c.t * 0.35);
    let veil = 0.7 + 0.6 * fbm2(d * 6.0 + vec2f(c.t * 0.02, 0.0));
    let halo = exp(-max(r - 1.0, 0.0) * 0.55) * 0.34 + exp(-max(r - 1.0, 0.0) * 0.12) * 0.13;
    return screen_add(col, tint * halo * breath * veil * strength);
}
//# lightning
fn lightning_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, strength: f32, rate: f32, tint: vec3f) -> vec3f {
    // Au plus un éclair par seconde et demie : jamais de clignotement rapide (épilepsie).
    let t = c.t * 0.66;
    let k = floor(t);
    let r = hash(vec2f(k, 77.0));
    if r.x > rate { return col; }
    let f = fract(t) - r.y * 0.4;
    if f < 0.0 { return col; }
    let flash = exp(-f * 9.0) * (0.75 + 0.25 * cos(f * 34.0) * exp(-f * 6.0));
    let p = to_p(uv);
    let x0 = (0.15 + 0.7 * r.z) * env.picture.z;
    let z = zone(m, uv);
    let glow = exp(-abs(p.x - x0) * 2.2);
    var o = col * (1.0 + flash * strength * (0.35 + 1.5 * glow * z));
    // Ligne brisée : bruit sur la hauteur, visible seulement au tout début.
    let wander = (fbm(vec2f(p.y * 7.0, k * 3.7)) - 0.5) * 0.34 + (n1(vec2f(p.y * 46.0, k)) - 0.5) * 0.022;
    let bolt = 0.0011 / (abs(p.x - x0 - wander) + 0.0007) * smoothstep(0.75, 0.45, uv.y);
    o = screen_add(o, tint * bolt * z * flash * exp(-f * 7.0) * strength * 0.8);
    return o;
}
//# windows
fn windows_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, strength: f32) -> vec3f {
    let z = zone(m, uv);
    if z < 0.004 { return col; }
    // Chaque petite zone lumineuse a son rythme.
    let cell = floor(to_p(uv) * 26.0);
    let r = hash(cell + 13.0);
    let slow = sin(c.t * (0.5 + r.x * 1.7) + r.y * TAU);
    let off = smoothstep(0.93, 0.97, n1(vec2f(c.t * 0.35, r.z * 90.0)));
    let bright = smoothstep(0.28, 0.65, luma(col));
    return col * (1.0 + z * bright * strength * (slow * 0.22 - off * 0.55));
}
//# smoke
fn smoke_color(c: Ctx, uv: vec2f, col: vec3f, at: vec4f, strength: f32, height: f32, tint: vec3f) -> vec3f {
    let size = max(at.z, 0.006);
    let d = (to_p(uv) - to_p(at.xy)) / size;
    let up = -d.y / (height * 9.0);
    if up < -0.05 || up > 1.0 { return col; }
    let t = c.t * 0.55;
    let bend = (fbm2(vec2f(up * 2.6 - t, at.x * 20.0)) - 0.5) * 6.5 * up * height;
    let width = 0.55 + up * 3.4 * height;
    let x = (d.x - bend) / width;
    let body = exp(-x * x * 1.6);
    let curl = fbm(vec2f(x * 1.5 + 5.0, up * 4.2 * height - t * 1.9));
    let a = body * smoothstep(0.32, 0.78, curl) * smoothstep(-0.02, 0.12, up) * smoothstep(1.0, 0.35, up);
    return mix(col, tint, clamp(a * strength * 0.75, 0.0, 0.92));
}
//# foliage
fn foliage_warp(c: Ctx, uv: vec2f, m: i32, strength: f32) -> vec2f {
    let z = zone(m, uv);
    if z < 0.004 { return vec2f(0.0); }
    let p = to_p(uv);
    let t = c.t;
    // Une rafale traverse l'image ; les feuilles frémissent par-dessus.
    let gust = 0.45 + 0.9 * n1(vec2f(p.x * 1.3 - t * 0.35, 4.0 + t * 0.05));
    let big = sin(t * 1.15 + p.x * 4.0 + p.y * 2.6) * 0.0046;
    let small = (n1(p * 42.0 + vec2f(t * 1.8, -t)) - 0.5) * 0.0042;
    let d = vec2f(big + small, (n1(p * 37.0 + vec2f(-t * 1.4, t)) - 0.5) * 0.0030) * gust * strength;
    return from_p(d) * z * zone(m, uv + from_p(d) * 2.0);
}
//# rays
fn rays_color(c: Ctx, uv: vec2f, col: vec3f, at: vec4f, strength: f32, spread: f32, tint: vec3f) -> vec3f {
    let d = to_p(uv) - to_p(at.xy);
    let r = length(d);
    let a = atan2(d.y, d.x);
    let t = c.t * 0.12;
    let beams = n1(vec2f(a * 5.0 * spread + 50.0, t)) * 0.6 + n1(vec2f(a * 13.0 * spread + 90.0, -t * 1.7)) * 0.4;
    let shaft = smoothstep(0.42, 0.85, beams) * exp(-r * 1.35) * smoothstep(0.0, 0.09, r);
    let motes = 0.8 + 0.4 * n1(to_p(uv) * 9.0 + vec2f(c.t * 0.1, -c.t * 0.06));
    return screen_add(col, tint * shaft * motes * strength * 0.75);
}
//# beacon
fn beacon_color(c: Ctx, uv: vec2f, col: vec3f, at: vec4f, strength: f32, tint: vec3f) -> vec3f {
    let d = to_p(uv) - to_p(at.xy);
    let r = length(d);
    // Le faisceau tourne : vu de côté, il balaie puis s'écrase en passant vers nous.
    let phase = c.t * 0.7;
    let side = cos(phase);
    let facing = pow(abs(sin(phase)), 24.0) * step(0.0, sin(phase));
    let x = d.x * sign(side);
    let width = 0.012 + max(x, 0.0) * 0.115;
    let beam = exp(-pow(d.y / width, 2.0)) * smoothstep(0.0, 0.03, x) * exp(-max(x, 0.0) * 1.5) * abs(side);
    let haze = 0.7 + 0.6 * fbm2(to_p(uv) * 7.0 + vec2f(c.t * 0.07, 0.0));
    let star = exp(-r / max(at.z, 0.006)) * (0.35 + 1.6 * facing);
    return screen_add(col, tint * strength * (beam * haze * 0.55 + star));
}
