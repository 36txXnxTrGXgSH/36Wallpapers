//# nebula
fn nebula_world(c: Ctx, scale: f32, music: f32, a: vec3f, b: vec3f, d: vec3f) -> vec3f {
    // Encre fluide : un bruit déforme un bruit qui en déforme un autre.
    let t = c.t * 0.035;
    let p = c.q * 1.5 * scale + (env.mouse.xy - 0.5) * 0.12;
    let q = vec2f(fbm(p + vec2f(t, -t * 0.7)), fbm(p + vec2f(5.2 - t * 0.8, 1.3 + t)));
    let r = vec2f(fbm(p + 2.6 * q + vec2f(1.7 + t * 1.3, 9.2)), fbm(p + 2.6 * q + vec2f(8.3, 2.8 - t * 1.1)));
    let f = fbm(p + 2.8 * r);
    var o = mix(a, b, smoothstep(0.25, 0.75, f));
    o = mix(o, d, smoothstep(0.42, 0.86, length(q) * 0.72));
    let ridge = smoothstep(0.08, 0.0, abs(r.x - 0.5));
    let glow = 1.0 + music * (env.sound.y * 0.7 + env.beat.x * 0.35);
    return o * (0.22 + 0.95 * f) * glow + mix(b, d, 0.5) * ridge * 0.10 * glow;
}
//# space
fn space_world(c: Ctx, amount: f32, music: f32, tint: vec3f, cloud: vec3f) -> vec3f {
    let v = (c.s - 0.5) * vec2f(aspect(), 1.0) - (env.mouse.xy - 0.5) * 0.10;
    let r = length(v);
    let gas = fbm(v * 1.7 + vec2f(c.t * 0.010, 7.0)) * fbm2(v * 3.3 + vec2f(3.0, -c.t * 0.014));
    var o = cloud * smoothstep(0.16, 0.62, gas) * 0.42 + vec3f(0.004, 0.006, 0.014);
    // Champ d'étoiles en 3D : des couches qui avancent vers nous et se relaient.
    for (var i = 0; i < 9; i++) {
        let k = f32(i);
        let z = fract(k / 9.0 + c.t * 0.065);
        let depth = 1.0 - z;
        let g = rot(v, k * 1.1) * (2.0 + 26.0 * depth) + k * 23.7;
        let h = hash(floor(g) + k * 7.0);
        if h.w > amount * 0.42 { continue; }
        let e = fract(g) - 0.5 - (h.xy - 0.5) * 0.7;
        // Traînée vers l'extérieur quand la musique frappe.
        let dir = rot(v / max(r, 0.001), k * 1.1);
        let along = dot(e, dir);
        let across = length(e - dir * along);
        let stretch = 1.0 + (2.0 + 6.0 * music * env.beat.x) * z * r;
        let s = length(vec2f(along / stretch, across)) / (0.016 + 0.050 * z * h.z);
        let fade = smoothstep(0.0, 0.25, z) * smoothstep(1.0, 0.86, z);
        o += mix(tint, vec3f(1.0), h.z) * exp(-s * s) * fade * (0.45 + 0.9 * h.x);
        o += tint * exp(-s * 0.55) * 0.05 * fade * h.z;
    }
    return o * (1.0 + music * env.sound.x * 0.35);
}
//# valley
fn valley_height(p: vec2f, height: f32, music: f32) -> f32 {
    let side = smoothstep(1.1, 6.5, abs(p.x));
    let rough = n1_fine(p * 0.31 + 11.0) * 0.95 + n1_fine(p * 0.71 + 3.0) * 0.42 + n1_fine(p * 1.6) * 0.20;
    let beat = 1.0 + music * band(clamp((abs(p.x) - 1.0) / 11.0, 0.0, 1.0)) * 1.1;
    return side * rough * 3.1 * height * beat;
}
/// Même relief, moins précis mais quatre fois moins cher : sert à avancer.
fn valley_rough(p: vec2f, height: f32, music: f32) -> f32 {
    let side = smoothstep(1.1, 6.5, abs(p.x));
    if side <= 0.0 { return 0.0; }
    let rough = n1(p * 0.31 + 11.0) * 0.95 + n1(p * 0.71 + 3.0) * 0.42 + n1(p * 1.6) * 0.20;
    let ground = side * rough * 3.1 * height;
    // En silence, inutile de lire le spectre à chaque pas.
    if music * env.sound.x < 0.002 { return ground; }
    return ground * (1.0 + music * band(clamp((abs(p.x) - 1.0) / 11.0, 0.0, 1.0)) * 1.1);
}
fn valley_world(c: Ctx, height: f32, music: f32, line: vec3f, sky: vec3f, sun: vec3f) -> vec3f {
    let v = (c.s - vec2f(0.5, 0.52)) * vec2f(aspect(), 1.0);
    let turn = (env.mouse.x - 0.5) * 0.16;
    let ray = normalize(vec3f(rot(vec2f(v.x, 1.15), -turn).x, -v.y - 0.045, rot(vec2f(v.x, 1.15), -turn).y));
    let eye = vec3f(0.0, 1.15, c.t * 1.3);
    // Ciel, étoiles et soleil rayé.
    let up = clamp(-v.y * 1.9, 0.0, 1.0);
    var o = mix(sky, sky * 0.10, sqrt(up));
    o += starfield(c.q, 0.18, c.t) * smoothstep(0.1, 0.5, up) * 0.9;
    let q = v - vec2f(-turn * 1.1, -0.115);
    let d = length(q);
    let stripes = smoothstep(0.0, 0.012, abs(fract((q.y + 0.02) * 15.0 - c.t * 0.12) - 0.5) - 0.30 * smoothstep(-0.05, 0.22, q.y));
    let disc = smoothstep(0.205, 0.200, d) * mix(1.0, stripes, step(-0.03, q.y));
    let shade = mix(sun, line, smoothstep(-0.18, 0.20, q.y));
    o = mix(o, shade, disc) + shade * exp(-max(d - 0.2, 0.0) * 6.5) * (0.24 + 0.22 * env.beat.x * music);
    // Relief : on avance le long du rayon à pas croissants, puis on affine.
    var t = 0.25;
    var before = t;
    var hit = false;
    // Au-dessus des plus hauts sommets, un rayon qui monte ne touchera plus rien.
    let summit = 4.9 * height * (1.0 + music * 1.1);
    for (var i = 0; i < 48; i++) {
        let p = eye + ray * t;
        let gap = p.y - valley_rough(p.xz, height, music);
        if gap < 0.0 { hit = true; break; }
        if ray.y > 0.0 && p.y > summit { break; }
        before = t;
        // Plus on est loin du sol, plus le pas est grand.
        t += max(0.10 + t * 0.065, gap * 0.45);
        if t > 60.0 { break; }
    }
    if hit {
        for (var i = 0; i < 5; i++) {
            let m = (before + t) * 0.5;
            let p = eye + ray * m;
            if p.y < valley_height(p.xz, height, music) { t = m; } else { before = m; }
        }
        let p = eye + ray * t;
        let g = abs(fract(p.xz) - 0.5);
        let w = 0.012 + t * 0.0035;
        let grid = max(smoothstep(0.5 - w * 1.6, 0.5, g.x), smoothstep(0.5 - w * 1.6, 0.5, g.y));
        let fog = exp(-t * 0.055);
        let ground = sky * 0.05 + line * grid * (0.85 + 0.6 * music * env.sound.y) + line * 0.035 * p.y;
        o = mix(mix(sky, sun, 0.25) * 0.55, ground, fog);
    }
    return o;
}
//# ocean
fn ocean_height(p: vec2f, t: f32) -> f32 {
    var h = 0.0;
    h += (n1_fine(p * 0.55 + vec2f(t * 0.32, t * 0.21)) - 0.5) * 0.95;
    h += (n1_fine(rot(p, 0.9) * 1.25 - vec2f(t * 0.42, -t * 0.25)) - 0.5) * 0.42;
    h += (n1_fine(rot(p, 2.1) * 2.9 + vec2f(t * 0.7, t * 0.5)) - 0.5) * 0.16;
    return h;
}
fn ocean_world(c: Ctx, waves: f32, music: f32, water: vec3f, sky: vec3f, light: vec3f) -> vec3f {
    let v = (c.s - vec2f(0.5, 0.42)) * vec2f(aspect(), 1.0);
    let turn = (env.mouse.x - 0.5) * 0.20;
    let flat_ = rot(vec2f(v.x, 1.25), -turn);
    let ray = normalize(vec3f(flat_.x, -v.y, flat_.y));
    let moon = normalize(vec3f(0.24, 0.24, 1.25));
    let high = waves * (1.0 + music * env.sound.y * 0.7);
    // Ciel : dégradé, voile de nuages, astre.
    let up = max(ray.y, 0.0);
    let veil = fbm(ray.xz / (ray.y + 0.14) * 0.55 + vec2f(c.t * 0.010, 0.0));
    let m = max(dot(ray, moon), 0.0);
    var above = mix(sky, sky * 0.16, pow(up, 0.55) * 1.2) + light * smoothstep(0.42, 0.9, veil) * 0.10;
    above += light * (smoothstep(0.99905, 0.99935, m) * 0.95 + pow(m, 260.0) * 0.32 + pow(m, 18.0) * 0.10);
    above += starfield(c.q, 0.14, c.t) * smoothstep(0.12, 0.45, up) * (1.0 - smoothstep(0.4, 0.7, veil)) * 0.8;
    if ray.y > -0.003 { return above; }
    // Mer : intersection avec la surface, puis pente pour le reflet.
    let eye = vec3f(0.0, 1.5, c.t * 0.22);
    var t = eye.y / -ray.y;
    for (var i = 0; i < 5; i++) {
        let p = eye + ray * t;
        t += (p.y - ocean_height(p.xz, c.t) * high * 0.6) / max(-ray.y, 0.05) * 0.55;
    }
    let p = eye + ray * t;
    let e = 0.02 + t * 0.004;
    let h0 = ocean_height(p.xz, c.t);
    let slope = vec2f(ocean_height(p.xz + vec2f(e, 0.0), c.t) - h0, ocean_height(p.xz + vec2f(0.0, e), c.t) - h0) / e;
    let n = normalize(vec3f(-slope.x * high, 1.6 + t * 0.03, -slope.y * high));
    let r = reflect(ray, n);
    let fresnel = 0.03 + 0.97 * pow(1.0 - max(dot(-ray, n), 0.0), 5.0);
    let mirror = mix(sky, sky * 0.2, pow(max(r.y, 0.0), 0.5));
    let glint = pow(max(dot(r, moon), 0.0), 110.0) * 1.7 + pow(max(dot(r, moon), 0.0), 14.0) * 0.16;
    var sea = mix(water * (0.42 + 0.75 * max(h0 + 0.25, 0.0)), mirror, fresnel * 0.85) + light * glint;
    return mix(above, sea, exp(-t * 0.012));
}
//# tunnel
fn tunnel_world(c: Ctx, twist: f32, music: f32, a: vec3f, b: vec3f) -> vec3f {
    let bend = vec2f(sin(c.t * 0.21), cos(c.t * 0.17)) * 0.11 - (env.mouse.xy - 0.5) * 0.18;
    let v = (c.s - 0.5) * vec2f(aspect(), 1.0) - bend;
    let r = max(length(v), 0.004);
    let z = 0.42 / r;
    let ang = atan2(v.y, v.x) / TAU;
    let along = z + c.t * 0.75;
    let turn = ang + twist * 0.055 * z + c.t * 0.012;
    // Panneaux : 14 autour, une rangée par unité de profondeur.
    let g = vec2f(turn * 14.0, along * 2.2);
    let row = floor(g.y);
    let wrapped = vec2f(((floor(g.x) % 14.0) + 14.0) % 14.0, row);
    let h = hash(wrapped + 31.0);
    let f = abs(fract(g) - 0.5);
    let soft = clamp(z * 0.035, 0.02, 0.4);
    let seam = smoothstep(0.5 - soft - 0.03, 0.5, max(f.x, f.y));
    let level = band(h.y);
    let on = smoothstep(0.62, 0.95, h.x + 0.55 * music * level) * (0.55 + 0.45 * sin(c.t * (0.6 + h.z) + h.w * TAU));
    let tint = mix(a, b, h.z);
    var o = tint * on * 0.85 * (1.0 - seam) + mix(a, b, 0.5 + 0.5 * sin(along * 0.6)) * seam * 0.75;
    o *= exp(-z * 0.115);
    return o + mix(a, b, 0.6) * exp(-r * 13.0) * (0.55 + 0.65 * music * env.beat.x);
}
//# city
fn city_world(c: Ctx, amount: f32, music: f32, sky: vec3f, glow: vec3f, windows: vec3f) -> vec3f {
    let x = c.q.x + (env.mouse.x - 0.5) * 0.04;
    var o = mix(sky * 0.22, sky, pow(c.s.y, 1.6)) + glow * exp(-abs(c.s.y - 0.80) * 5.5) * 0.42;
    o += starfield(c.q, 0.16, c.t) * smoothstep(0.55, 0.05, c.s.y) * 0.9;
    // Quatre rangées d'immeubles, de la plus lointaine à la plus proche.
    for (var i = 0; i < 4; i++) {
        let k = f32(i);
        let px = (x + (env.mouse.x - 0.5) * 0.030 * k + c.t * 0.0022 * (k + 1.0)) * (9.5 - 1.7 * k) + k * 31.0;
        let id = floor(px);
        let h = hash(vec2f(id, 900.0 + k));
        let f = fract(px);
        let top = 0.70 - 0.055 * k - 0.24 * h.x * h.x - 0.12 * h.y + 0.10 * k;
        let gap = 0.03 + 0.06 * h.z;
        let step_ = select(0.0, 0.035, abs(f - 0.5) > 0.30 && h.w > 0.5);
        let body = step(gap, f) * step(f, 1.0 - gap) * step(top + step_, c.s.y);
        if body < 0.5 { continue; }
        let depth = k / 3.0;
        let wall = mix(mix(sky, glow, 0.30) * 0.50, vec3f(0.010, 0.012, 0.022), 0.45 + 0.55 * depth);
        // Fenêtres : certaines allumées, quelques-unes s'éteignent, le bas suit la musique.
        // Colonnes entières entre les deux bords : aucune fenêtre coupée.
        let across = (f - gap) / (1.0 - 2.0 * gap);
        let w = vec2f(across * (5.0 + floor(5.0 * h.y)), (c.s.y - top - 0.035) * (62.0 - 9.0 * k));
        let cell = floor(w);
        let e = hash(cell + vec2f(id * 7.0, k * 53.0));
        let slow = smoothstep(0.35, 0.6, n1(vec2f(e.y * 200.0, c.t * 0.07 + e.z * 9.0)) + 0.18);
        let beat = music * band(fract(h.z + cell.x * 0.07)) * step(1.0 - c.s.y, 0.20 + 0.25 * h.x);
        let lit = step(0.0, w.y) * step(e.x, amount * 0.46 + beat * 0.5) * slow;
        let pane = smoothstep(0.42, 0.30, abs(fract(w.x) - 0.5)) * smoothstep(0.40, 0.26, abs(fract(w.y) - 0.5));
        let tone = mix(windows, vec3f(0.62, 0.80, 1.0), step(0.86, e.z));
        o = wall + tone * lit * pane * (0.35 + 0.55 * depth) * (0.6 + 0.4 * e.w);
        // Feu rouge au sommet des plus hautes tours.
        let mast = length(vec2f((f - 0.5) / (9.5 - 1.7 * k), c.s.y - top - 0.004));
        o += vec3f(1.0, 0.12, 0.08) * exp(-mast * 420.0) * step(0.72, h.x) * smoothstep(0.2, 1.0, sin(c.t * 1.6 + h.y * TAU));
    }
    return o;
}
