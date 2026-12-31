// Partie commune à toutes les scènes. Repères :
//   s  : position à l'écran, 0..1, y vers le bas ;
//   q  : même chose, rapportée à la hauteur de l'écran (x va de 0 au rapport largeur/hauteur) ;
//   uv : position dans l'image de la scène, 0..1, y vers le bas ;
//   p  : même chose, rapportée à la hauteur de l'image (distances rondes autour d'un point).

struct Env {
    screen: vec4f,   // largeur, hauteur (px), rapport, 1 / hauteur
    picture: vec4f,  // largeur, hauteur (px), rapport, niveau de détail à lire
    time: vec4f,     // temps de la scène (s), heure du jour (0..24), fondu d'ouverture (0..1), libre
    sound: vec4f,    // volume, graves, médiums, aigus (0..1)
    beat: vec4f,     // battement (1 puis retombe), nombre de battements, son présent, âge du dernier (s)
    mouse: vec4f,    // x, y à l'écran (0..1), présente, vitesse
    view: vec4f,     // uv = s * xy + zw
    span: vec4f,     // part de la scène montrée par cet écran : s = coin * xy + zw
    around: vec4f,   // hors de l'image : couleur, et 1 = couleur, 0 = image floue, -1 = bords prolongés
    keys: vec4f,     // âge (s) de la dernière frappe de chaque touche choisie
    clicks: array<vec4f, 4>,  // x, y (0..1), âge (s), libre
    bands: array<vec4f, 16>,  // 64 bandes du spectre, des graves aux aigus (0..1)
    p: array<vec4f, PARAM_SLOTS>,
}

@group(0) @binding(0) var<uniform> env: Env;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(0) @binding(2) var picture: texture_2d<f32>;
@group(0) @binding(3) var masks: texture_2d<f32>;
@group(0) @binding(4) var plate: texture_2d<f32>;
@group(0) @binding(5) var noise: texture_2d<f32>;
@group(0) @binding(6) var wrap_sampler: sampler;

struct Ctx {
    s: vec2f,
    q: vec2f,
    uv: vec2f,
    t: f32,
}

struct VertexOut {
    @builtin(position) position: vec4f,
    @location(0) s: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    // Un seul grand triangle qui couvre l'écran.
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    var out: VertexOut;
    out.position = vec4f(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.s = corner * env.span.xy + env.span.zw;
    return out;
}

const TAU = 6.2831853;

fn aspect() -> f32 { return env.screen.z; }
fn luma(c: vec3f) -> f32 { return dot(c, vec3f(0.299, 0.587, 0.114)); }
fn rot(v: vec2f, a: f32) -> vec2f {
    let k = cos(a);
    let n = sin(a);
    return vec2f(v.x * k - v.y * n, v.x * n + v.y * k);
}

// --- hasard et bruit (texture 256×256, quatre tirages indépendants par case) ---
fn hash(cell: vec2f) -> vec4f {
    return textureLoad(noise, vec2i(i32(floor(cell.x)) & 255, i32(floor(cell.y)) & 255), 0);
}
fn n1(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let g = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    return textureSampleLevel(noise, wrap_sampler, (i + g + 0.5) / 256.0, 0.0).x;
}
/// Même bruit, interpolé à la main : assez précis pour en tirer une pente (reliefs, vagues).
fn n1_fine(p: vec2f) -> f32 {
    let i = floor(p);
    let f = p - i;
    let g = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let a = mix(hash(i).x, hash(i + vec2f(1.0, 0.0)).x, g.x);
    let b = mix(hash(i + vec2f(0.0, 1.0)).x, hash(i + 1.0).x, g.x);
    return mix(a, b, g.y);
}
fn fbm(p0: vec2f) -> f32 {
    var p = p0;
    var a = 0.5;
    var r = 0.0;
    for (var i = 0; i < 4; i++) {
        r += a * n1(p);
        p = mat2x2f(0.8, 0.6, -0.6, 0.8) * p * 2.03 + 17.3;
        a *= 0.5;
    }
    return r / 0.9375;
}
fn fbm2(p: vec2f) -> f32 {
    return n1(p) * 0.667 + n1(mat2x2f(0.8, 0.6, -0.6, 0.8) * p * 2.03 + 17.3) * 0.333;
}

// --- image ---
fn inside(uv: vec2f) -> vec2f { return clamp(uv, vec2f(0.001), vec2f(0.999)); }
fn pic(uv: vec2f) -> vec3f { return pic_lod(uv, env.picture.w); }
fn pic_lod(uv: vec2f, lod: f32) -> vec3f {
    if env.around.w < 0.0 {
        return textureSampleLevel(picture, smooth_sampler, inside(uv), lod).rgb;
    }
    // Points d'écran depuis le bord de l'image ; 0 à l'intérieur.
    let out = max(abs(uv - 0.5) - 0.5, vec2f(0.0)) / env.view.xy * env.screen.xy;
    let k = clamp(max(out.x, out.y), 0.0, 1.0);
    if k >= 1.0 { return surround(uv); }
    let own = textureSampleLevel(picture, smooth_sampler, inside(uv), lod).rgb;
    if k <= 0.0 { return own; }
    return mix(own, surround(uv), k);
}
/// Autour de l'image : une couleur, ou l'image agrandie à tout l'écran, floue et assombrie.
fn surround(uv: vec2f) -> vec3f {
    if env.around.w > 0.5 { return env.around.rgb; }
    let s = (uv - env.view.zw) / env.view.xy;
    let shape = env.screen.z / env.picture.z;
    let at = 0.5 + (s - 0.5) * vec2f(min(shape, 1.0), min(1.0 / shape, 1.0));
    // Un niveau de détail d'une quarantaine de points, lissé par quatre lectures.
    let long = max(env.picture.x, env.picture.y);
    let lod = max(log2(long / 40.0), 0.0);
    let texel = exp2(lod) / env.picture.xy * 0.75;
    let c = textureSampleLevel(picture, smooth_sampler, inside(at + texel), lod).rgb
        + textureSampleLevel(picture, smooth_sampler, inside(at - texel), lod).rgb
        + textureSampleLevel(picture, smooth_sampler, inside(at + texel * vec2f(1.0, -1.0)), lod).rgb
        + textureSampleLevel(picture, smooth_sampler, inside(at + texel * vec2f(-1.0, 1.0)), lod).rgb;
    return c * 0.25 * 0.6;
}
/// Prolongement du ciel derrière ce qui le cache (calculé à l'avance).
fn plate_at(uv: vec2f) -> vec3f {
    return textureSampleLevel(plate, smooth_sampler, inside(uv), 0.0).rgb;
}
/// Repère p (distances rondes) d'un point de l'image, et retour.
fn to_p(uv: vec2f) -> vec2f { return vec2f(uv.x * env.picture.z, uv.y); }
fn from_p(d: vec2f) -> vec2f { return vec2f(d.x / env.picture.z, d.y); }

/// Part d'une zone (0..1). Trois zones par bande de la texture, empilées en hauteur.
/// Indice négatif : pas de zone, tout l'écran.
fn zone(index: i32, uv: vec2f) -> f32 {
    if index < 0 { return 1.0; }
    if uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0 { return 0.0; }
    let tile = f32(index / 3);
    let v = (clamp(uv.y, 0.002, 0.998) + tile) / MASK_TILES;
    let m = textureSampleLevel(masks, smooth_sampler, vec2f(uv.x, v), 0.0).rgb;
    return m[index % 3];
}
// Zone aux bords fondus : un mouvement qui s'arrête net découpe l'image en escalier.
fn zone_soft(m: i32, uv: vec2f, r: f32) -> f32 {
    var z = zone(m, uv) * 0.2;
    for (var k = 0; k < 8; k++) {
        let a = f32(k) * 0.7853982;
        let far = select(1.0, 0.5, k % 2 == 1);
        z += zone(m, uv + from_p(vec2f(cos(a), sin(a)) * r * far)) * 0.1;
    }
    return z;
}

/// Spectre lissé : x de 0 (graves) à 1 (aigus).
fn band(x: f32) -> f32 {
    let f = clamp(x, 0.0, 1.0) * 62.99;
    let i = i32(f);
    let a = env.bands[i / 4][i % 4];
    let b = env.bands[(i + 1) / 4][(i + 1) % 4];
    return mix(a, b, smoothstep(0.0, 1.0, fract(f)));
}

fn segment(p: vec2f, a: vec2f, b: vec2f) -> vec2f {
    // Distance au segment, et avancement le long de lui (0..1).
    let ba = b - a;
    let h = clamp(dot(p - a, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return vec2f(length(p - a - ba * h), h);
}
fn screen_add(base: vec3f, light: vec3f) -> vec3f {
    // Addition douce : n'écrase pas les zones déjà claires.
    return 1.0 - (1.0 - clamp(base, vec3f(0.0), vec3f(1.0))) * exp(-max(light, vec3f(0.0)));
}
/// Semis d'étoiles rondes : une case sur quelques-unes en porte une. `amount` de 0 à 1.
fn starfield(p: vec2f, amount: f32, t: f32) -> f32 {
    var light = 0.0;
    for (var k = 0; k < 2; k++) {
        let g = p * (26.0 + 27.0 * f32(k)) + f32(k) * 41.0;
        let r = hash(floor(g) + f32(k) * 71.0);
        if r.w > amount { continue; }
        let d = length(fract(g) - 0.5 - (r.xy - 0.5) * 0.7);
        let size = 0.030 + 0.060 * r.z * r.z;
        let core = smoothstep(size, 0.0, d) + 0.14 * smoothstep(size * 4.0, 0.0, d);
        light += core * (0.35 + 0.65 * r.z) * (0.7 + 0.3 * sin(t * (0.6 + 1.8 * r.x) + r.y * TAU));
    }
    return light;
}
fn hue_color(x: f32) -> vec3f {
    return clamp(abs(fract(x + vec3f(0.0, 0.667, 0.333)) * 6.0 - 3.0) - 1.0, vec3f(0.0), vec3f(1.0));
}

// --- chutes et envols : une grille par couche, au plus une chose par case ---
struct Flyer {
    local: vec2f,  // position par rapport à la chose, en cases
    id: vec4f,     // tirages propres à cette chose
    alive: f32,    // 1 si la case en contient une
}
/// Couche `k` (0 = la plus proche) de choses qui dérivent. `fall` : cases par seconde.
fn flyer(q: vec2f, k: f32, scale: f32, fall: vec2f, sway: f32, amount: f32, t: f32) -> Flyer {
    var g = q * scale + vec2f(k * 7.31, k * 3.17);
    g.x -= fall.x * t;
    // Chaque colonne a sa vitesse et son décalage : pas de rangées visibles.
    let column = hash(vec2f(floor(g.x), k * 13.0 + 5.0));
    g.y -= fall.y * t * (0.75 + 0.5 * column.x) + column.y * 17.0;
    let cell = floor(g);
    let id = hash(cell + vec2f(k * 37.0, k * 11.0));
    var f = fract(g) - 0.5;
    f -= (id.xy - 0.5) * 0.5;
    f.x -= sin(t * (0.6 + id.z) + id.w * TAU) * sway;
    var out: Flyer;
    out.local = f;
    out.id = hash(cell + vec2f(k * 5.0 + 91.0, k * 29.0 + 47.0));
    out.alive = step(id.w, amount);
    return out;
}
