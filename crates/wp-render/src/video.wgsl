// Affichage d'une image NV12 : conversion YUV → RVB, cadrage, couleurs, flou, vignettage
// et fondu de boucle, entièrement sur le GPU.
//
// Le traitement des couleurs doit rester identique à `wp_core::effects::grade` (aperçu de
// l'éditeur) : niveaux → luminosité → contraste → saturation → teinte → gamma → vignette.

struct Params {
    scale: vec2f,     // uv_video = offset + uv_écran * scale (cadrage, zoom, décalage)
    offset: vec2f,
    row_r: vec4f,     // coefficients (Y, Cb, Cr) → R
    row_g: vec4f,
    row_b: vec4f,
    misc: vec4f,      // x: décalage Y, y: échelle Y, z: échelle chroma, w: 1 = linéariser (surface sRGB)
    hue_r: vec4f,     // matrice de rotation de teinte, une ligne par composante
    hue_g: vec4f,
    hue_b: vec4f,
    gains: vec4f,     // xyz: niveaux R, V, B ; w: luminosité
    look: vec4f,      // x: contraste, y: saturation, z: 1/gamma, w: vignettage
    fx: vec4f,        // xy: rayon de flou (en uv d'écran), z: proportions de l'écran, w: fondu de boucle
    blur: vec4f,      // x: forme du flou, y: taille de la zone nette, zw: centre
    dir: vec4f,       // xy: cos/sin de l'angle du flou, z: forme du vignettage, w: début du vignettage
    vcol: vec4f,      // xyz: couleur du vignettage, w: largeur du dégradé
};

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var tex_y: texture_2d<f32>;
@group(0) @binding(2) var tex_uv: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var loop_y: texture_2d<f32>;
@group(0) @binding(5) var loop_uv: texture_2d<f32>;
// Courbes RVB : table 256×1 (générale puis composante), active si row_r.w > 0,5.
@group(0) @binding(6) var curves: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: VsOut;
    o.pos = vec4f(uv * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2f(uv.x, 1.0 - uv.y);
    return o;
}

// Points du flou (disque de rayon 1), identiques à `wp_core::effects::BLUR_TAPS`.
const TAPS = array<vec2f, 12>(
    vec2f(1.0, 0.0), vec2f(0.5, 0.866), vec2f(-0.5, 0.866),
    vec2f(-1.0, 0.0), vec2f(-0.5, -0.866), vec2f(0.5, -0.866),
    vec2f(0.5, 0.0), vec2f(0.25, 0.433), vec2f(-0.25, 0.433),
    vec2f(-0.5, 0.0), vec2f(-0.25, -0.433), vec2f(0.25, -0.433),
);

// Décalage du i-ème échantillon du flou ; identique à `wp_core::effects::blur_offset`.
fn blur_offset(i: i32, uv: vec2f) -> vec2f {
    let kind = i32(p.blur.x + 0.5);
    let aspect = p.fx.z;
    let center = p.blur.zw;
    let corner = sqrt(aspect * aspect * 0.25 + 0.25);
    let cs = p.dir.x;
    let sn = p.dir.y;
    var amount = 1.0;
    if (kind == 1) {
        let d = length(vec2f((uv.x - center.x) * aspect, uv.y - center.y)) / corner;
        amount = smoothstep(p.blur.y, p.blur.y + 0.4, d);
    } else if (kind == 2) {
        let d = abs((uv.x - center.x) * aspect * sn + (uv.y - center.y) * cs) / 0.5;
        amount = smoothstep(p.blur.y, p.blur.y + 0.4, d);
    }
    let line = (f32(i) - 5.5) / 5.5;
    if (kind == 3) {
        let t = (line + 1.0) * 0.5 * (p.fx.x * 1920.0) / 40.0 * 0.15;
        return (center - uv) * t;
    }
    if (kind == 4) {
        let t = line * 2.0;
        return vec2f(cs * p.fx.x * t, -sn * p.fx.y * t);
    }
    return TAPS[i] * p.fx.xy * amount;
}

// Poids du vignettage ; identique à `wp_core::effects::vignette_weight`.
fn vignette_weight(uv: vec2f) -> f32 {
    let aspect = p.fx.z;
    let kind = i32(p.dir.z + 0.5);
    let x = uv.x - 0.5;
    let y = uv.y - 0.5;
    var d: f32;
    if (kind == 1) {
        d = min(length(vec2f(x * 2.0, y * 2.0)) / sqrt(2.0), 1.0);
    } else if (kind == 2) {
        d = min(max(abs(x) * 2.0, abs(y) * 2.0), 1.0);
    } else {
        let corner = sqrt(aspect * aspect * 0.25 + 0.25);
        d = min(length(vec2f(x * aspect, y)) / corner, 1.0);
    }
    return p.look.w * smoothstep(p.dir.w, p.dir.w + p.vcol.w, d);
}

fn srgb_to_linear(c: vec3f) -> vec3f {
    let low = c / 12.92;
    let high = pow((c + 0.055) / 1.055, vec3f(2.4));
    return select(high, low, c <= vec3f(0.04045));
}

// HDR10 (R'G'B' BT.2020 PQ) → SDR BT.709 gamma 2,2 ; identique à
// `wp_core::frame::pq_to_sdr`. Actif si hue_b.w > 0,5.
fn pq_to_sdr(c: vec3f) -> vec3f {
    let m1 = 0.15930176;
    let m2 = 78.84375;
    let c1 = 0.8359375;
    let c2 = 18.851563;
    let c3 = 18.6875;
    let p = pow(max(c, vec3f(0.0)), vec3f(1.0 / m2));
    let nits = pow(max(p - vec3f(c1), vec3f(0.0)) / (vec3f(c2) - c3 * p), vec3f(1.0 / m1)) * 10000.0;
    let lin = vec3f(
        dot(vec3f(1.6605, -0.5876, -0.0728), nits),
        dot(vec3f(-0.1246, 1.1329, -0.0083), nits),
        dot(vec3f(-0.0182, -0.1006, 1.1187), nits),
    );
    let x = max(lin, vec3f(0.0)) / 203.0;
    let k = 0.75;
    let soft = vec3f(k) + (1.0 - k) * (vec3f(1.0) - exp(-(x - vec3f(k)) / (1.0 - k)));
    let t = select(soft, x, x <= vec3f(k));
    return pow(clamp(t, vec3f(0.0), vec3f(1.0)), vec3f(1.0 / 2.2));
}

fn yuv_to_rgb(y_raw: f32, uv_raw: vec2f) -> vec3f {
    let y = (y_raw - p.misc.x) * p.misc.y;
    // 128/255 : zéro de la chrominance.
    let c = (uv_raw - vec2f(128.0 / 255.0)) * p.misc.z;
    let yuv = vec3f(y, c.x, c.y);
    let rgb = clamp(vec3f(dot(p.row_r.xyz, yuv), dot(p.row_g.xyz, yuv), dot(p.row_b.xyz, yuv)), vec3f(0.0), vec3f(1.0));
    if (p.hue_b.w > 0.5) {
        return pq_to_sdr(rgb);
    }
    return rgb;
}

// Couleur de la vidéo en un point d'écran (bandes noires hors de l'image en mode « adapter »).
// Le fondu de boucle mélange l'image courante et la première image de la boucle.
fn video_at(screen_uv: vec2f) -> vec3f {
    let uv = p.offset + screen_uv * p.scale;
    // Hors de la zone gardée après rognage (row_g.w, row_b.w, hue_r.w, hue_g.w) : noir.
    if (any(uv < vec2f(p.row_g.w, p.row_b.w)) || any(uv > vec2f(p.hue_r.w, p.hue_g.w))) {
        return vec3f(0.0);
    }
    var rgb = yuv_to_rgb(textureSampleLevel(tex_y, samp, uv, 0.0).r, textureSampleLevel(tex_uv, samp, uv, 0.0).rg);
    if (p.fx.w > 0.0) {
        let first = yuv_to_rgb(textureSampleLevel(loop_y, samp, uv, 0.0).r, textureSampleLevel(loop_uv, samp, uv, 0.0).rg);
        rgb = mix(rgb, first, p.fx.w);
    }
    return rgb;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4f {
    var rgb = video_at(in.uv);
    if (p.fx.x > 0.0) {
        for (var i = 0; i < 12; i++) {
            rgb += video_at(in.uv + blur_offset(i, in.uv));
        }
        rgb /= 13.0;
    }

    // Niveaux, luminosité, contraste.
    var c = (rgb * p.gains.xyz + vec3f(p.gains.w) - vec3f(0.5)) * p.look.x + vec3f(0.5);
    // Saturation autour de la luminance BT.709.
    let luma = dot(c, vec3f(0.2126, 0.7152, 0.0722));
    c = vec3f(luma) + (c - vec3f(luma)) * p.look.y;
    // Teinte.
    c = vec3f(dot(p.hue_r.xyz, c), dot(p.hue_g.xyz, c), dot(p.hue_b.xyz, c));
    // Gamma.
    c = pow(clamp(c, vec3f(0.0), vec3f(1.0)), vec3f(p.look.z));
    // Courbes RVB : lecture au centre des texels (identique à `Lut::apply`).
    if (p.row_r.w > 0.5) {
        let u = c * (255.0 / 256.0) + vec3f(0.5 / 256.0);
        c = vec3f(
            textureSampleLevel(curves, samp, vec2f(u.r, 0.5), 0.0).r,
            textureSampleLevel(curves, samp, vec2f(u.g, 0.5), 0.0).g,
            textureSampleLevel(curves, samp, vec2f(u.b, 0.5), 0.0).b,
        );
    }

    // Vignettage : mélange vers la couleur des bords.
    if (p.look.w > 0.0) {
        c = mix(c, p.vcol.xyz, vignette_weight(in.uv));
    }

    if (p.misc.w > 0.5) {
        c = srgb_to_linear(c);
    }
    return vec4f(c, 1.0);
}
