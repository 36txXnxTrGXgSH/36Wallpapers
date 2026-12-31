//# rain
fn rain_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, wind: f32, length_: f32) -> vec3f {
    let z = zone(m, uv);
    if z < 0.004 { return col; }
    var o = col;
    let t = c.t;
    for (var i = 0; i < 4; i++) {
        let k = f32(i);
        let scale = 11.0 + 9.0 * k;
        var g = vec2f(c.q.x + c.q.y * wind * 0.35, c.q.y);
        g = vec2f(g.x * scale * 1.9, g.y * scale / (3.4 * length_));
        let column = hash(vec2f(floor(g.x), k * 31.0 + 7.0));
        g.y -= t * (6.4 + 1.3 * k) * (0.8 + 0.4 * column.x) / (1.0 + 0.3 * k) + column.y * 23.0;
        let r = hash(floor(g) + k * 17.0);
        if r.x > amount * 0.8 { continue; }
        let f = fract(g) - vec2f(0.5 + (r.y - 0.5) * 0.7, 0.5);
        let streak = smoothstep(0.055, 0.0, abs(f.x)) * smoothstep(0.42, 0.0, abs(f.y + 0.05));
        let a = streak * (0.34 - 0.05 * k) * (0.5 + 0.5 * r.z);
        o = mix(o, vec3f(0.80, 0.87, 0.97), a * z);
    }
    // Voile d'eau : l'image perd un peu de contraste au loin.
    return mix(o, vec3f(luma(o)) * vec3f(0.92, 0.97, 1.05), 0.12 * amount * z);
}
//# glass_rain
fn drop_layer(q: vec2f, t: f32, amount: f32) -> vec3f {
    // Gouttes qui glissent dans des colonnes : (décalage x, décalage y, netteté).
    let g = vec2f(q.x * 11.0, q.y * 2.4);
    let col = hash(vec2f(floor(g.x), 3.0));
    let y = g.y + col.x * 9.0 - t * (0.10 + 0.13 * col.y);
    let cell = vec2f(floor(g.x), floor(y));
    let r = hash(cell + 5.0);
    if r.x > amount { return vec3f(0.0); }
    let f = vec2f(fract(g.x) - 0.5, fract(y) - 0.5);
    let wobble = (n1(vec2f(q.y * 9.0, cell.x * 3.0)) - 0.5) * 0.42;
    // Glisse par à-coups : lente, puis rapide.
    let slide = fract(t * (0.13 + 0.1 * r.y) + r.z);
    let head = 0.42 - (0.5 - smoothstep(0.35, 1.0, slide)) * 0.7;
    let d = vec2f(f.x - wobble, (f.y - (head - 0.42)) * 4.2);
    let size = 0.10 + 0.09 * r.w;
    let body = smoothstep(size, size * 0.35, length(d));
    let trail = smoothstep(size * 0.55, 0.0, abs(f.x - wobble)) * step(f.y, head - 0.42) * smoothstep(-0.5, -0.1, f.y) * 0.3;
    return vec3f(d * body, max(body, trail));
}
fn glass_rain_field(q: vec2f, t: f32, amount: f32, size: f32) -> vec3f {
    let s = q / size;
    // Petites gouttes immobiles qui sèchent, puis deux couches qui coulent.
    let g = s * 34.0;
    let r = hash(floor(g) + 71.0);
    let f = fract(g) - 0.5 - (r.xy - 0.5) * 0.6;
    let life = fract(t * 0.045 + r.z);
    let still = smoothstep(0.25 * r.w + 0.06, 0.02, length(f)) * smoothstep(0.0, 0.06, life) * smoothstep(1.0, 0.5, life) * step(r.x, amount);
    let a = drop_layer(s, t, amount);
    let b = drop_layer(s * 1.7 + 4.3, t * 1.2, amount);
    return vec3f(a.xy + b.xy * 0.7 + f * still * 1.2, max(max(a.z, b.z), still));
}
fn glass_rain_warp(c: Ctx, uv: vec2f, m: i32, amount: f32, size: f32, fogged: f32) -> vec2f {
    let z = zone(m, uv);
    if z < 0.004 { return vec2f(0.0); }
    let d = glass_rain_field(c.q, c.t, amount, size);
    return from_p(-d.xy * 0.16) * z;
}
fn glass_rain_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, size: f32, fogged: f32) -> vec3f {
    let z = zone(m, uv);
    if z < 0.004 { return col; }
    let d = glass_rain_field(c.q, c.t, amount, size);
    let blur = pic_lod(uv, env.picture.w + 3.6) * 0.95 + 0.025;
    let clear = smoothstep(0.1, 0.6, d.z);
    let rim = clear * (0.10 * smoothstep(0.02, 0.10, -d.y) - 0.10 * smoothstep(0.02, 0.10, d.y));
    return mix(col, mix(mix(col, blur, fogged), col, clear) + rim, z);
}
//# snow
fn snow_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, size: f32, wind: f32) -> vec3f {
    let z = zone(m, uv);
    if z < 0.004 { return col; }
    var o = col;
    for (var i = 0; i < 6; i++) {
        let k = f32(i);
        let scale = 6.0 + 5.2 * k;
        let f = flyer(c.q, k, scale, vec2f(wind * 0.7, 0.62) * (1.0 + 0.32 * k), 0.16, amount * 0.75, c.t);
        let r = (0.030 + 0.034 * f.id.x) * size * (1.0 + 0.10 * k);
        // Les plus proches sont floues, les autres nettes.
        let soft = mix(0.15, 0.75, smoothstep(1.0, 4.0, k));
        let a = smoothstep(r * 1.6, r * soft, length(f.local)) * f.alive;
        o = mix(o, vec3f(0.96, 0.98, 1.0), a * z * (0.42 + 0.09 * k));
    }
    return o;
}
//# fog
fn fog_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, strength: f32, height: f32, tint: vec3f) -> vec3f {
    let z = zone(m, uv);
    if z < 0.004 { return col; }
    let t = c.t;
    let q = c.q;
    let warp = fbm2(q * vec2f(1.6, 2.6) + vec2f(t * 0.03, 9.0));
    let a = fbm(vec2f(q.x * 1.5 - t * 0.055, q.y * 3.1 + warp * 0.9));
    let b = fbm2(vec2f(q.x * 3.1 - t * 0.095 + 20.0, q.y * 5.3 + warp * 1.3));
    let d = smoothstep(0.30, 0.82, a * 0.68 + b * 0.32 + 0.06);
    let low = smoothstep(1.0 - height, 1.05 - height * 0.35, c.s.y);
    return mix(col, tint, clamp(d * low * strength * 0.85, 0.0, 0.94) * z);
}
//# fireflies
fn fireflies_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, size: f32, tint: vec3f) -> vec3f {
    var light = 0.0;
    // Deux grilles décalées ; chaque luciole erre dans sa case sans jamais en sortir.
    for (var k = 0; k < 2; k++) {
        let cells = 4.2 + 1.7 * f32(k);
        let g = c.q * cells + vec2f(3.37, 5.71) * f32(k);
        let cell = floor(g);
        let r = hash(cell + vec2f(31.0, 57.0) * f32(k) + 201.0);
        if r.w > 0.12 + amount * 0.75 { continue; }
        let v = hash(cell + vec2f(17.0, 83.0) * f32(k) + 97.0);
        let t = c.t * (0.10 + 0.13 * v.x);
        let at = vec2f(
            0.5 + 0.17 * sin(t * 2.1 + r.x * TAU) + 0.07 * sin(t * 5.3 + v.y * TAU),
            0.5 + 0.16 * sin(t * 2.7 + r.y * TAU) + 0.08 * cos(t * 6.1 + v.z * TAU));
        let gap = length(fract(g) - at);
        let d = gap / cells / (0.0062 * size * (0.6 + 0.8 * v.w));
        let blink = 0.08 + 0.92 * pow(0.5 + 0.5 * sin(c.t * (0.6 + 0.9 * v.z) + v.x * TAU), 1.6);
        let spot = (cell + at - vec2f(3.37, 5.71) * f32(k)) / cells;
        let here = zone(m, vec2f(spot.x / aspect(), spot.y) * env.view.xy + env.view.zw);
        light += (exp(-d * d * 0.5) + 0.20 * exp(-d * 0.36)) * blink * here * smoothstep(0.25, 0.12, gap);
    }
    return screen_add(col, tint * light * 1.25);
}
//# dust
fn dust_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, size: f32, tint: vec3f) -> vec3f {
    let z = zone(m, uv);
    if z < 0.004 { return col; }
    var light = 0.0;
    for (var i = 0; i < 4; i++) {
        let k = f32(i);
        let f = flyer(c.q, k + 20.0, 5.0 + 4.0 * k, vec2f(0.10, -0.055) * (1.0 + 0.4 * k), 0.24, amount * 0.7, c.t * 0.9);
        let r = (0.022 + 0.040 * f.id.y) * size * (1.0 + 0.2 * k);
        let twinkle = 0.55 + 0.45 * sin(c.t * (0.5 + f.id.x) + f.id.z * TAU);
        light += (smoothstep(r * 1.6, 0.0, length(f.local)) + 0.25 * smoothstep(r * 5.0, 0.0, length(f.local))) * f.alive * twinkle * (0.85 - 0.12 * k);
    }
    return screen_add(col, tint * light * z);
}
//# petals
fn petals_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, size: f32, wind: f32, tint: vec3f) -> vec3f {
    let z = zone(m, uv);
    var o = col;
    for (var i = 4; i >= 0; i--) {
        let k = f32(i);
        let f = flyer(c.q, k + 30.0, 4.2 + 3.3 * k, vec2f(wind * 0.9, 0.40) * (1.0 + 0.25 * k), 0.24, amount * 0.42, c.t);
        if f.alive < 0.5 { continue; }
        let spin = c.t * (0.5 + f.id.x * 1.4) + f.id.y * TAU;
        var v = rot(f.local, spin) / (0.115 * size * (0.7 + 0.6 * f.id.z));
        let flip = cos(c.t * (1.1 + f.id.w * 1.7) + f.id.x * TAU);
        v.y /= max(abs(flip), 0.18);
        // Pétale : goutte échancrée à la pointe.
        let w = 0.62 * sqrt(clamp(1.0 - v.x * v.x, 0.0, 1.0)) * (0.75 + 0.35 * v.x);
        let notch = smoothstep(0.0, 0.16, length(v - vec2f(1.05, 0.0)) - 0.17);
        let edge = 0.10 + 0.05 * k * 0.4;
        let a = smoothstep(edge, 0.0, abs(v.y) - w) * step(abs(v.x), 1.0) * notch;
        let shade = 0.80 + 0.20 * flip + 0.14 * v.x;
        o = mix(o, tint * shade, a * z * (0.94 - 0.10 * k));
    }
    return o;
}
//# leaves
fn leaves_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, size: f32, wind: f32, tint: vec3f) -> vec3f {
    let z = zone(m, uv);
    var o = col;
    for (var i = 4; i >= 0; i--) {
        let k = f32(i);
        let f = flyer(c.q, k + 40.0, 3.6 + 2.8 * k, vec2f(wind * 1.0, 0.48) * (1.0 + 0.25 * k), 0.26, amount * 0.36, c.t);
        if f.alive < 0.5 { continue; }
        let spin = sin(c.t * (0.6 + f.id.x) + f.id.y * TAU) * 1.5 + f.id.z * TAU;
        var v = rot(f.local, spin) / (0.15 * size * (0.7 + 0.6 * f.id.w));
        let flip = cos(c.t * (0.9 + f.id.y * 1.3) + f.id.z * TAU);
        v.y /= max(abs(flip), 0.2);
        let x = clamp(v.x * 0.5 + 0.5, 0.0, 1.0);
        let w = 0.55 * pow(sin(x * 3.1416), 0.8) * (1.0 + 0.14 * sin(x * 38.0));
        let a = smoothstep(0.10, 0.0, abs(v.y) - w) * step(abs(v.x), 1.0);
        let stem = smoothstep(0.06, 0.0, abs(v.y)) * step(-1.35, v.x) * step(v.x, 0.9);
        let vein = smoothstep(0.05, 0.0, abs(fract((v.x - abs(v.y) * 0.9) * 3.0) - 0.5) - 0.42) * 0.18;
        // Chaque feuille tire vers le jaune ou le rouge.
        let hue = mix(tint, tint.xzy * vec3f(1.05, 0.55, 0.6) + vec3f(0.06, 0.12, 0.0), f.id.x * 0.7);
        let body = hue * (0.72 + 0.28 * flip + vein);
        o = mix(o, mix(body, hue * 0.45, stem * 0.7), max(a, stem * 0.8) * z * (0.96 - 0.10 * k));
    }
    return o;
}
//# feathers
fn feathers_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, size: f32, tint: vec3f) -> vec3f {
    let z = zone(m, uv);
    var o = col;
    for (var i = 3; i >= 0; i--) {
        let k = f32(i);
        let f = flyer(c.q, k + 50.0, 2.6 + 2.2 * k, vec2f(0.06, 0.15) * (1.0 + 0.25 * k), 0.30, amount * 0.34, c.t);
        if f.alive < 0.5 { continue; }
        let swing = sin(c.t * 0.75 + f.id.x * TAU);
        var v = rot(f.local, swing * 0.8 + f.id.y * 3.0) / (0.21 * size * (0.7 + 0.5 * f.id.z));
        v.y += 0.18 * v.x * v.x * sign(f.id.w - 0.5);
        let x = clamp(v.x * 0.5 + 0.5, 0.0, 1.0);
        let w = 0.26 * pow(sin(pow(x, 0.7) * 3.1416), 0.6);
        let barbs = 0.86 + 0.14 * sin((v.x - abs(v.y) * 1.6) * 46.0);
        let a = smoothstep(0.09, 0.0, abs(v.y) - w) * step(abs(v.x), 1.0);
        let quill = smoothstep(0.025, 0.0, abs(v.y)) * step(-1.25, v.x) * step(v.x, 0.92);
        o = mix(o, tint * (0.82 + 0.14 * swing) * barbs, max(a * 0.86, quill) * z);
    }
    return o;
}
//# bubbles
fn bubbles_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, size: f32) -> vec3f {
    let z = zone(m, uv);
    var o = col;
    for (var i = 0; i < 4; i++) {
        let k = f32(i);
        let f = flyer(c.q, k + 60.0, 3.0 + 3.0 * k, vec2f(0.05, -0.30) * (1.0 + 0.25 * k), 0.12, amount * 0.45, c.t);
        if f.alive < 0.5 { continue; }
        let v = f.local / (0.17 * size * (0.45 + 0.75 * f.id.x));
        let r = length(v);
        if r > 1.1 { continue; }
        let rim = smoothstep(0.62, 0.98, r) * smoothstep(1.04, 0.97, r);
        let film = 0.5 + 0.5 * cos(TAU * (r * 1.3 + v.y * 0.4 + f.id.y + c.t * 0.1 + vec3f(0.0, 0.33, 0.67)));
        let spot = smoothstep(0.24, 0.0, length(v - vec2f(-0.38, -0.42))) + 0.4 * smoothstep(0.14, 0.0, length(v - vec2f(0.40, 0.44)));
        o = screen_add(o, (film * rim * 0.55 + vec3f(0.95) * spot * 0.75 + 0.03) * z * step(r, 1.04));
    }
    return o;
}
//# sparks
fn sparks_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, size: f32, tint: vec3f) -> vec3f {
    let z = zone(m, uv);
    var light = vec3f(0.0);
    for (var i = 0; i < 4; i++) {
        let k = f32(i);
        let f = flyer(c.q, k + 70.0, 8.0 + 5.0 * k, vec2f(0.22, -0.85) * (1.0 + 0.2 * k), 0.28, amount * 0.42, c.t);
        let v = f.local * vec2f(1.0, 0.62) / (0.036 * size * (0.5 + f.id.x));
        let life = 0.35 + 0.65 * abs(sin(c.t * (2.0 + 4.0 * f.id.y) + f.id.z * TAU));
        let glow = exp(-dot(v, v)) + 0.10 * exp(-length(v) * 0.7);
        light += mix(tint, vec3f(1.0, 0.93, 0.75), exp(-dot(v, v) * 3.0)) * glow * life * f.alive;
    }
    // Plus denses en bas, elles s'éteignent en montant.
    return screen_add(col, light * z * smoothstep(-0.15, 0.85, c.s.y) * 1.3);
}
//# butterflies
fn butterflies_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, size: f32, tint: vec3f) -> vec3f {
    var o = col;
    let count = i32(1.0 + amount * 9.0);
    for (var i = 0; i < count; i++) {
        let r = hash(vec2f(f32(i) * 5.0 + 3.0, 301.0));
        let e = hash(vec2f(f32(i) * 5.0 + 4.0, 302.0));
        let t = c.t * (0.16 + 0.10 * r.x) + r.y * 40.0;
        let at = vec2f(
            (0.5 + 0.46 * sin(t + r.z * TAU) * cos(t * 0.37 + e.x * TAU)) * aspect(),
            0.52 + 0.34 * sin(t * 1.31 + r.w * TAU) + 0.030 * sin(t * 13.0));
        let ahead = vec2f(cos(t + r.z * TAU), 0.55 * cos(t * 1.31 + r.w * TAU));
        let here = zone(m, vec2f(at.x / aspect(), at.y) * env.view.xy + env.view.zw);
        var v = rot(c.q - at, -atan2(ahead.y, ahead.x) - 1.5708) / (0.026 * size * (0.7 + 0.6 * e.y));
        if dot(v, v) > 2.6 { continue; }
        let flap = 0.22 + 0.78 * abs(sin(c.t * (7.0 + 4.0 * e.z) + e.w * TAU));
        let w = vec2f(abs(v.x) / flap, v.y);
        let upper = length((rot(w - vec2f(0.52, -0.34), 0.62)) / vec2f(0.60, 0.40));
        let lower = length((rot(w - vec2f(0.38, 0.42), -0.55)) / vec2f(0.42, 0.33));
        let d = min(upper, lower);
        let a = smoothstep(1.05, 0.95, d);
        let pattern = mix(tint, tint * 0.22, smoothstep(0.66, 0.92, d)) + vec3f(0.55) * smoothstep(0.13, 0.05, abs(d - 0.45)) * 0.4;
        let body = smoothstep(0.085, 0.05, abs(v.x)) * smoothstep(0.62, 0.5, abs(v.y));
        o = mix(o, pattern * (0.70 + 0.30 * flap), a * here);
        o = mix(o, vec3f(0.07, 0.05, 0.05), body * here);
    }
    return o;
}
//# confetti
fn confetti_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, size: f32) -> vec3f {
    let z = zone(m, uv);
    var o = col;
    for (var i = 4; i >= 0; i--) {
        let k = f32(i);
        let f = flyer(c.q, k + 80.0, 6.0 + 4.0 * k, vec2f(0.10, 0.75) * (1.0 + 0.25 * k), 0.18, amount * 0.5, c.t);
        if f.alive < 0.5 { continue; }
        var v = rot(f.local, c.t * (1.0 + 3.0 * f.id.x) + f.id.y * TAU) / (0.085 * size);
        let flip = cos(c.t * (3.0 + 4.0 * f.id.z) + f.id.w * TAU);
        v.y /= max(abs(flip), 0.12);
        let a = smoothstep(0.08, 0.0, max(abs(v.x) - 0.85, abs(v.y) - 0.45));
        let tint = mix(vec3f(1.0), hue_color(f.id.x), 0.82);
        o = mix(o, tint * (0.66 + 0.34 * flip), a * z);
    }
    return o;
}
//# hearts
fn hearts_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, size: f32, tint: vec3f) -> vec3f {
    let z = zone(m, uv);
    var o = col;
    for (var i = 3; i >= 0; i--) {
        let k = f32(i);
        let f = flyer(c.q, k + 90.0, 3.6 + 3.0 * k, vec2f(0.04, -0.26) * (1.0 + 0.25 * k), 0.18, amount * 0.36, c.t);
        if f.alive < 0.5 { continue; }
        let pulse = 1.0 + 0.10 * sin(c.t * 2.6 + f.id.x * TAU);
        var v = rot(f.local, 0.35 * sin(c.t + f.id.y * TAU)) / (0.13 * size * (0.6 + 0.6 * f.id.z) * pulse);
        v = vec2f(abs(v.x), -v.y + 0.25);
        // Distance au cœur (deux arcs et une pointe).
        let d = select(
            sqrt(min(dot(v - vec2f(0.0, 1.0), v - vec2f(0.0, 1.0)), dot(v - 0.5 * max(v.x + v.y, 0.0), v - 0.5 * max(v.x + v.y, 0.0)))) * sign(v.x - v.y),
            length(v - vec2f(0.25, 0.75)) - 0.3536,
            v.y + v.x > 1.0);
        let a = smoothstep(0.05, -0.05, d);
        o = mix(o, tint * (0.80 + 0.30 * smoothstep(0.0, -0.35, d)), a * z * 0.92);
        o = screen_add(o, tint * exp(-max(d, 0.0) * 7.0) * 0.10 * z);
    }
    return o;
}
//# birds
fn birds_color(c: Ctx, uv: vec2f, col: vec3f, m: i32, amount: f32, size: f32, tint: vec3f) -> vec3f {
    var o = col;
    let count = i32(3.0 + amount * 15.0);
    let span = aspect() + 0.7;
    for (var i = 0; i < count; i++) {
        let r = hash(vec2f(f32(i) * 7.0 + 1.0, 401.0));
        let flock = f32(i % 3);
        let lead = hash(vec2f(flock, 402.0));
        // Trois petits groupes, chacun sur sa trajectoire.
        let travel = c.t * (0.045 + 0.022 * lead.x) + lead.y * span;
        let x = (travel + r.x * 0.26) % span - 0.35;
        let y = 0.12 + 0.28 * lead.z + (r.y - 0.5) * 0.13 + 0.022 * sin(c.t * 0.5 + r.z * TAU);
        let scale = 0.0125 * size * (0.65 + 0.7 * r.w);
        let v = (c.q - vec2f(x, y)) / scale;
        if abs(v.x) > 1.5 || abs(v.y) > 1.3 { continue; }
        let here = zone(m, vec2f(x / aspect(), y) * env.view.xy + env.view.zw);
        // Battements, puis vol plané.
        let beat = sin(c.t * (6.0 + 2.5 * r.x) + r.y * TAU) * smoothstep(0.25, 0.6, n1(vec2f(c.t * 0.35, r.z * 60.0)));
        let ax = abs(v.x);
        let wing = -0.75 * beat * ax + 0.42 * (beat * 0.5 + 0.3) * ax * ax;
        let thick = 0.13 * (1.12 - ax);
        let a = smoothstep(0.10, 0.0, abs(v.y - wing) - thick) * smoothstep(1.06, 0.98, ax);
        let body = smoothstep(0.08, 0.0, length(v * vec2f(0.62, 1.0)) - 0.13);
        o = mix(o, tint, max(a, body) * here * 0.92);
    }
    return o;
}
