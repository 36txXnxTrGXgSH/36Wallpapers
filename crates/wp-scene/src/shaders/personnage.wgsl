//# breath
fn breath_warp(c: Ctx, uv: vec2f, at: vec4f, strength: f32) -> vec2f {
    let d = to_p(uv) - to_p(at.xy);
    let e = d / vec2f(at.z, at.z * at.w);
    let w = smoothstep(1.0, 0.0, length(e));
    // Inspiration un peu plus rapide que l'expiration.
    let phase = c.t * 1.45;
    let air = 0.5 - 0.5 * cos(phase + 0.45 * sin(phase));
    // La poitrine se gonfle et les épaules montent.
    let push = vec2f(0.0, 0.032 * at.z) - d * 0.050;
    return from_p(push * w * w * air * strength);
}
//# head
fn head_warp(c: Ctx, uv: vec2f, at: vec4f, strength: f32, follow: f32) -> vec2f {
    let d = to_p(uv) - to_p(at.xy);
    let r = length(d / vec2f(1.0, max(at.w, 0.3))) / max(at.z, 0.004);
    if r > 1.9 { return vec2f(0.0); }
    let w = smoothstep(1.9, 0.75, r);
    let idle = sin(c.t * 0.62) * 0.55 + sin(c.t * 0.29 + 1.7) * 0.45;
    let to_mouse = (env.mouse.xy - 0.5) * follow * env.mouse.z;
    // Rotation autour de la nuque, plus une légère translation vers le curseur.
    let neck = d - vec2f(0.0, at.z * 1.05 * at.w);
    let a = (idle * 0.016 + to_mouse.x * 0.038) * strength;
    let turned = rot(neck, -a) - neck;
    return from_p((turned - to_mouse * at.z * 0.055 * strength) * w);
}
//# gaze
fn gaze_warp(c: Ctx, uv: vec2f, at: vec4f, strength: f32) -> vec2f {
    let size = vec2f(at.z, at.z * at.w);
    let e = (to_p(uv) - to_p(at.xy)) / size;
    let r = length(e);
    if r > 1.0 { return vec2f(0.0); }
    // Vers le curseur ; sans souris, le regard se promène.
    let away = vec2f(n1(vec2f(floor(c.t * 0.45), 7.0)), n1(vec2f(floor(c.t * 0.45), 19.0))) - 0.5;
    let eye = (at.xy - env.view.zw) / env.view.xy;
    let target_ = mix(away, clamp((env.mouse.xy - eye) * 1.6, vec2f(-0.6), vec2f(0.6)), env.mouse.z);
    return from_p(-target_ * size * vec2f(0.34, 0.24) * strength * smoothstep(1.0, 0.45, r));
}
//# blink
fn blink_color(c: Ctx, uv: vec2f, col: vec3f, at: vec4f, strength: f32, rate: f32) -> vec3f {
    let size = vec2f(at.z, at.z * at.w) * 1.12;
    let e = (to_p(uv) - to_p(at.xy)) / size;
    if abs(e.x) > 1.0 || e.y < -1.6 || e.y > 1.3 { return col; }
    // Un clignement toutes les 2 à 6 s, parfois double. Le même instant pour les deux yeux.
    let clock = c.t * rate / 3.9;
    let h = hash(vec2f(floor(clock), 811.0));
    let f = (fract(clock) - h.x * 0.55) * 3.9 / rate;
    var shut = smoothstep(0.0, 0.07, f) * smoothstep(0.25, 0.13, f);
    if h.y > 0.78 { shut = max(shut, smoothstep(0.34, 0.41, f) * smoothstep(0.58, 0.47, f)); }
    shut *= min(strength, 1.0);
    if shut < 0.01 { return col; }
    let arc = sqrt(max(1.0 - e.x * e.x, 0.0));
    let top = -arc;
    let line = mix(top, 0.86 * arc, shut);
    let inside_ = smoothstep(line + 0.06, line - 0.06, e.y) * smoothstep(top - 0.30, top - 0.02, e.y) * smoothstep(1.0, 0.86, abs(e.x));
    // La paupière est la peau juste au-dessus de l'œil, étirée vers le bas.
    let origin = vec2f(e.x, top - 0.14 - 0.24 * clamp((line - e.y) / max(line - top, 0.05), 0.0, 1.0));
    var lid = pic(at.xy + from_p(origin * size));
    // Longs cils ou fard : trop sombre pour de la peau, on prend celle de la joue.
    let cheek = 0.5 * (pic(at.xy + from_p(vec2f(e.x * 0.5 - 0.15, 1.55) * size)) + pic(at.xy + from_p(vec2f(e.x * 0.5 + 0.15, 1.8) * size)));
    let gray = vec3f(0.299, 0.587, 0.114);
    lid = mix(cheek, lid, smoothstep(0.68, 0.88, dot(lid, gray) / max(dot(cheek, gray), 0.02)));
    lid *= 0.97 - 0.06 * smoothstep(top, line, e.y);
    let lash = exp(-pow((e.y - line) / 0.075, 2.0)) * smoothstep(1.0, 0.8, abs(e.x));
    return mix(mix(col, lid, inside_), lid * 0.20, lash * min(shut * 1.6, 1.0) * 0.8);
}
//# hair
fn hair_warp(c: Ctx, uv: vec2f, m: i32, strength: f32) -> vec2f {
    let z = zone_soft(m, uv, 0.015);
    if z < 0.004 { return vec2f(0.0); }
    let p = to_p(uv);
    let gust = 0.5 + 0.8 * n1(vec2f(c.t * 0.45 - p.x * 1.1, 3.0));
    let lock = n1(vec2f(p.x * 8.0, p.y * 2.2));
    let x = sin(p.y * 13.0 - c.t * 1.65 + lock * 4.0) * 0.0066 + sin(p.y * 23.0 - c.t * 2.7 + lock * 6.0) * 0.0015;
    let d = vec2f(x, 0.22 * x) * gust * strength;
    return from_p(d) * smoothstep(0.15, 1.0, z) * smoothstep(0.15, 0.9, zone_soft(m, uv + from_p(d), 0.012));
}
//# cloth
fn cloth_warp(c: Ctx, uv: vec2f, m: i32, strength: f32) -> vec2f {
    let z = zone_soft(m, uv, 0.015);
    if z < 0.004 { return vec2f(0.0); }
    let p = to_p(uv);
    let gust = 0.4 + 0.9 * n1(vec2f(c.t * 0.32 - p.x * 0.9, 11.0));
    let fold = n1(vec2f(p.x * 5.0, p.y * 3.0));
    let x = sin(p.y * 7.0 + p.x * 5.0 - c.t * 1.15 + fold * 4.0) * 0.0062;
    let y = sin(p.x * 11.0 - c.t * 0.95 + fold * 5.0) * 0.0026;
    let d = vec2f(x, y) * gust * strength;
    return from_p(d) * smoothstep(0.15, 1.0, z) * smoothstep(0.15, 0.9, zone_soft(m, uv + from_p(d), 0.012));
}
//# limb
fn limb_warp(c: Ctx, uv: vec2f, at: vec4f, strength: f32) -> vec2f {
    // Le point est l'articulation : ce qui en est loin bouge le plus (queue, bras, oreille, branche).
    let d = to_p(uv) - to_p(at.xy);
    let r = length(d) / max(at.z, 0.004);
    if r > 1.0 { return vec2f(0.0); }
    let a = sin(c.t * 1.7 + at.x * 20.0 - r * 1.2) * 0.085 * strength;
    return from_p(rot(d, -a) - d) * smoothstep(0.05, 0.45, r) * smoothstep(1.0, 0.72, r);
}
//# hover
fn hover_warp(c: Ctx, uv: vec2f, m: i32, strength: f32) -> vec2f {
    // Le sujet entier flotte doucement (personnage en l'air, île, objet).
    let z = zone_soft(m, uv, 0.015);
    if z < 0.004 { return vec2f(0.0); }
    let d = vec2f(0.0035 * sin(c.t * 0.55), 0.0085 * sin(c.t * 0.8)) * strength;
    return from_p(d) * smoothstep(0.0, 0.85, z);
}
