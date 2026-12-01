//! Réglages d'un fond d'écran (éditeur) : lecture, cadrage, couleurs, effets, presets.
//!
//! Le traitement des couleurs existe en deux exemplaires **strictement équivalents** :
//! - sur le GPU, dans `wp-render/src/video.wgsl`, pour le fond d'écran ;
//! - sur le CPU, ici ([`grade`], [`preview`]), pour l'aperçu de l'éditeur et les tests.
//!
//! Ordre des opérations : niveaux R/V/B → luminosité → contraste → saturation → teinte →
//! gamma → courbes RVB → vignettage. Toute modification doit être reportée dans le shader.
//! Il en va de même pour la géométrie du flou ([`blur_offset`]) et du vignettage
//! ([`vignette_weight`]).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::fit::{self, FitMode};

/// Forme du flou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlurKind {
    /// Flou identique partout.
    #[default]
    Uniform,
    /// Net autour du point de netteté, de plus en plus flou vers les bords.
    Radial,
    /// Bande nette (inclinable), flou au-dessus et au-dessous : effet maquette.
    TiltShift,
    /// Traînée vers le point central, comme un zoom pendant la pose.
    Zoom,
    /// Traînée rectiligne dans une direction (flou de mouvement).
    Motion,
}

impl BlurKind {
    pub const ALL: [Self; 5] = [
        Self::Uniform,
        Self::Radial,
        Self::TiltShift,
        Self::Zoom,
        Self::Motion,
    ];

    /// Code transmis au shader.
    pub fn code(self) -> f32 {
        match self {
            Self::Uniform => 0.0,
            Self::Radial => 1.0,
            Self::TiltShift => 2.0,
            Self::Zoom => 3.0,
            Self::Motion => 4.0,
        }
    }

    /// Le point central est utilisé.
    pub fn uses_center(self) -> bool {
        matches!(self, Self::Radial | Self::TiltShift | Self::Zoom)
    }

    /// La taille de la zone nette est utilisée.
    pub fn uses_focus(self) -> bool {
        matches!(self, Self::Radial | Self::TiltShift)
    }

    /// L'angle est utilisé.
    pub fn uses_angle(self) -> bool {
        matches!(self, Self::TiltShift | Self::Motion)
    }
}

/// Forme du vignettage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VignetteKind {
    /// Cercle (corrigé des proportions de l'écran).
    #[default]
    Round,
    /// Ellipse qui suit la forme de l'écran.
    Oval,
    /// Bords droits, assombrissement depuis chaque côté.
    Rectangle,
}

impl VignetteKind {
    pub const ALL: [Self; 3] = [Self::Round, Self::Oval, Self::Rectangle];

    /// Code transmis au shader.
    pub fn code(self) -> f32 {
        match self {
            Self::Round => 0.0,
            Self::Oval => 1.0,
            Self::Rectangle => 2.0,
        }
    }
}

/// Points d'une courbe (entrée 0, ¼, ½, ¾, 1 → sortie) ; neutre : la diagonale.
pub type CurvePoints = [f32; 5];

/// Courbe neutre.
pub const CURVE_IDENTITY: CurvePoints = [0.0, 0.25, 0.5, 0.75, 1.0];

/// Courbes RVB : une générale puis une par composante.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Curves {
    pub master: CurvePoints,
    pub red: CurvePoints,
    pub green: CurvePoints,
    pub blue: CurvePoints,
}

impl Default for Curves {
    fn default() -> Self {
        Self {
            master: CURVE_IDENTITY,
            red: CURVE_IDENTITY,
            green: CURVE_IDENTITY,
            blue: CURVE_IDENTITY,
        }
    }
}

impl Curves {
    pub fn is_identity(&self) -> bool {
        *self == Self::default()
    }

    /// Table de 256 valeurs par composante (générale puis composante), partagée avec le
    /// shader (texture 256×1).
    pub fn lut(&self) -> Lut {
        let master = curve_table(&self.master);
        let channels = [
            curve_table(&self.red),
            curve_table(&self.green),
            curve_table(&self.blue),
        ];
        let mut lut = [[0.0f32; 3]; LUT_SIZE];
        for (i, entry) in lut.iter_mut().enumerate() {
            for c in 0..3 {
                entry[c] = sample_table(&channels[c], master[i]);
            }
        }
        Lut(lut)
    }

    fn sanitized(mut self) -> Self {
        for curve in [
            &mut self.master,
            &mut self.red,
            &mut self.green,
            &mut self.blue,
        ] {
            for v in curve.iter_mut() {
                *v = if v.is_finite() {
                    v.clamp(0.0, 1.0)
                } else {
                    0.5
                };
            }
        }
        self
    }
}

/// Taille des tables de courbes.
pub const LUT_SIZE: usize = 256;

/// Table de courbes précalculée.
#[derive(Debug, Clone, PartialEq)]
pub struct Lut(pub [[f32; 3]; LUT_SIZE]);

impl Lut {
    /// Applique la table à une couleur (interpolation linéaire, comme le sampler GPU).
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        [0, 1, 2].map(|c| {
            #[allow(clippy::cast_precision_loss)]
            let x = rgb[c].clamp(0.0, 1.0) * (LUT_SIZE - 1) as f32;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let i = (x as usize).min(LUT_SIZE - 2);
            #[allow(clippy::cast_precision_loss)]
            let t = x - i as f32;
            self.0[i][c] + (self.0[i + 1][c] - self.0[i][c]) * t
        })
    }
}

/// Courbe monotone (Fritsch–Carlson) passant par les 5 points, échantillonnée en
/// [`LUT_SIZE`] valeurs : pas de dépassement, pas d'inversion.
pub fn curve_table(points: &CurvePoints) -> [f32; LUT_SIZE] {
    let xs = [0.0f32, 0.25, 0.5, 0.75, 1.0];
    let ys = points;
    let n = xs.len();
    let mut d = [0.0f32; 4];
    for k in 0..n - 1 {
        d[k] = (ys[k + 1] - ys[k]) / (xs[k + 1] - xs[k]);
    }
    let mut m = [0.0f32; 5];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for k in 1..n - 1 {
        m[k] = if d[k - 1] * d[k] <= 0.0 {
            0.0
        } else {
            (d[k - 1] + d[k]) / 2.0
        };
    }
    for k in 0..n - 1 {
        if d[k] == 0.0 {
            m[k] = 0.0;
            m[k + 1] = 0.0;
        } else {
            let (a, b) = (m[k] / d[k], m[k + 1] / d[k]);
            let h = a.hypot(b);
            if h > 3.0 {
                m[k] = 3.0 * a / h * d[k];
                m[k + 1] = 3.0 * b / h * d[k];
            }
        }
    }
    let mut table = [0.0f32; LUT_SIZE];
    for (i, v) in table.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let x = i as f32 / (LUT_SIZE - 1) as f32;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let k = ((x / 0.25) as usize).min(n - 2);
        let h = xs[k + 1] - xs[k];
        let t = (x - xs[k]) / h;
        let (t2, t3) = (t * t, t * t * t);
        *v = ((2.0 * t3 - 3.0 * t2 + 1.0) * ys[k]
            + (t3 - 2.0 * t2 + t) * h * m[k]
            + (-2.0 * t3 + 3.0 * t2) * ys[k + 1]
            + (t3 - t2) * h * m[k + 1])
            .clamp(0.0, 1.0);
    }
    table
}

fn sample_table(table: &[f32; LUT_SIZE], x: f32) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let x = x.clamp(0.0, 1.0) * (LUT_SIZE - 1) as f32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let i = (x as usize).min(LUT_SIZE - 2);
    #[allow(clippy::cast_precision_loss)]
    let t = x - i as f32;
    table[i] + (table[i + 1] - table[i]) * t
}

/// Réglages d'un fond d'écran. Les valeurs par défaut ne modifient rien.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperSettings {
    // --- Lecture ---
    /// Début de la boucle (s).
    pub trim_start: f64,
    /// Fin de la boucle (s) ; `None` = fin de la vidéo.
    pub trim_end: Option<f64>,
    /// Vitesse de lecture (1 = normale).
    pub speed: f32,
    /// Durée du fondu de boucle (s) : la fin se fond dans la première image.
    pub loop_fade: f32,
    /// Volume propre à cette vidéo (0..1), multiplié par le volume général.
    pub volume: f32,
    /// Couper le son de cette vidéo.
    pub muted: bool,
    // --- Cadrage ---
    pub fit: FitMode,
    /// Zoom centré (1 = aucun).
    pub zoom: f32,
    /// Décalage horizontal et vertical (−1 à 1), dans la marge libérée par le zoom.
    pub pan: [f32; 2],
    /// Rognage de la vidéo avant cadrage : part retirée à gauche, en haut, à droite et en
    /// bas (0 à 0,45 chacune).
    pub crop: [f32; 4],
    // --- Couleurs ---
    /// Ajout de luminosité (−1 à 1).
    pub brightness: f32,
    /// Contraste (1 = neutre).
    pub contrast: f32,
    /// Saturation (0 = noir et blanc, 1 = neutre).
    pub saturation: f32,
    /// Rotation de teinte (degrés).
    pub hue: f32,
    /// Gamma (1 = neutre ; > 1 éclaircit les tons moyens).
    pub gamma: f32,
    /// Niveaux rouge, vert, bleu (1 = neutre).
    pub gains: [f32; 3],
    // --- Effets ---
    /// Flou (rayon en pixels d'écran, 0 = aucun).
    pub blur: f32,
    pub blur_kind: BlurKind,
    /// Point de netteté ou centre du zoom (0..1 sur l'écran).
    pub blur_center: [f32; 2],
    /// Taille de la zone nette (0..1), pour les flous radial et tilt-shift.
    pub blur_focus: f32,
    /// Angle (degrés) de la bande tilt-shift ou de la traînée de mouvement.
    pub blur_angle: f32,
    /// Vignettage (0 = aucun, 1 = bords de la couleur choisie).
    pub vignette: f32,
    pub vignette_kind: VignetteKind,
    /// Distance au centre où le vignettage commence (0..1).
    pub vignette_size: f32,
    /// Largeur du dégradé (0,05..1).
    pub vignette_softness: f32,
    /// Couleur des bords (RVB 0..1 ; noir par défaut).
    pub vignette_color: [f32; 3],
    /// Courbes RVB (après le gamma).
    pub curves: Curves,
}

impl Default for WallpaperSettings {
    fn default() -> Self {
        Self {
            trim_start: 0.0,
            trim_end: None,
            speed: 1.0,
            loop_fade: 0.0,
            volume: 1.0,
            muted: false,
            fit: FitMode::Cover,
            zoom: 1.0,
            pan: [0.0, 0.0],
            crop: [0.0; 4],
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            hue: 0.0,
            gamma: 1.0,
            gains: [1.0, 1.0, 1.0],
            blur: 0.0,
            blur_kind: BlurKind::Uniform,
            blur_center: [0.5, 0.5],
            blur_focus: 0.3,
            blur_angle: 0.0,
            vignette: 0.0,
            vignette_kind: VignetteKind::Round,
            vignette_size: 0.35,
            vignette_softness: 0.6,
            vignette_color: [0.0, 0.0, 0.0],
            curves: Curves::default(),
        }
    }
}

impl WallpaperSettings {
    /// Ramène chaque valeur dans un intervalle sûr (fichiers modifiés à la main).
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        let finite = |v: f32, default: f32| if v.is_finite() { v } else { default };
        self.trim_start = if self.trim_start.is_finite() {
            self.trim_start.max(0.0)
        } else {
            0.0
        };
        self.trim_end = self
            .trim_end
            .filter(|e| e.is_finite() && *e > self.trim_start + 0.1);
        self.speed = finite(self.speed, 1.0).clamp(0.1, 4.0);
        self.loop_fade = finite(self.loop_fade, 0.0).clamp(0.0, 5.0);
        self.volume = finite(self.volume, 1.0).clamp(0.0, 1.0);
        self.zoom = finite(self.zoom, 1.0).clamp(1.0, 4.0);
        self.pan = self.pan.map(|p| finite(p, 0.0).clamp(-1.0, 1.0));
        self.crop = self.crop.map(|c| finite(c, 0.0).clamp(0.0, 0.45));
        self.brightness = finite(self.brightness, 0.0).clamp(-1.0, 1.0);
        self.contrast = finite(self.contrast, 1.0).clamp(0.0, 3.0);
        self.saturation = finite(self.saturation, 1.0).clamp(0.0, 3.0);
        self.hue = finite(self.hue, 0.0).clamp(-180.0, 180.0);
        self.gamma = finite(self.gamma, 1.0).clamp(0.2, 5.0);
        self.gains = self.gains.map(|g| finite(g, 1.0).clamp(0.0, 3.0));
        self.blur = finite(self.blur, 0.0).clamp(0.0, 40.0);
        self.blur_center = self.blur_center.map(|c| finite(c, 0.5).clamp(0.0, 1.0));
        self.blur_focus = finite(self.blur_focus, 0.3).clamp(0.0, 1.0);
        self.blur_angle = finite(self.blur_angle, 0.0).clamp(-90.0, 90.0);
        self.vignette = finite(self.vignette, 0.0).clamp(0.0, 1.0);
        self.vignette_size = finite(self.vignette_size, 0.35).clamp(0.0, 1.0);
        self.vignette_softness = finite(self.vignette_softness, 0.6).clamp(0.05, 1.0);
        self.vignette_color = self.vignette_color.map(|c| finite(c, 0.0).clamp(0.0, 1.0));
        self.curves = self.curves.sanitized();
        self
    }

    /// Reprend l'« aspect » (couleurs et effets) d'un autre réglage — c'est ce que
    /// contient un preset — sans toucher à la lecture ni au cadrage.
    pub fn apply_look(&mut self, look: &Self) {
        self.brightness = look.brightness;
        self.contrast = look.contrast;
        self.saturation = look.saturation;
        self.hue = look.hue;
        self.gamma = look.gamma;
        self.gains = look.gains;
        self.blur = look.blur;
        self.blur_kind = look.blur_kind;
        self.blur_center = look.blur_center;
        self.blur_focus = look.blur_focus;
        self.blur_angle = look.blur_angle;
        self.vignette = look.vignette;
        self.vignette_kind = look.vignette_kind;
        self.vignette_size = look.vignette_size;
        self.vignette_softness = look.vignette_softness;
        self.vignette_color = look.vignette_color;
        self.curves = look.curves;
    }

    /// Vrai si seul l'aspect diffère (le rendu peut alors changer sans recharger la vidéo).
    pub fn same_playback(&self, other: &Self) -> bool {
        self.trim_start == other.trim_start
            && self.trim_end == other.trim_end
            && self.speed == other.speed
            && self.loop_fade == other.loop_fade
    }

    /// Partie gardée de la vidéo après rognage (u0, v0, u1, v1), en coordonnées 0..1.
    pub fn crop_rect(&self) -> [f32; 4] {
        let [l, t, r, b] = self.crop;
        [l, t, 1.0 - r, 1.0 - b]
    }

    /// Cadrage complet d'une vidéo `video` sur un écran `screen` : rognage, puis
    /// remplir / adapter / étirer, zoom et décalage. Les coordonnées obtenues portent sur
    /// la vidéo entière ; hors de [`Self::crop_rect`], l'image est noire.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn uv_transform(&self, video: (u32, u32), screen: (u32, u32)) -> fit::UvTransform {
        let [u0, v0, u1, v1] = self.crop_rect();
        let (kw, kh) = (u1 - u0, v1 - v0);
        let kept = (
            ((video.0 as f32 * kw).round() as u32).max(1),
            ((video.1 as f32 * kh).round() as u32).max(1),
        );
        let t = fit::transform(self.fit, self.zoom, self.pan, kept, screen);
        fit::UvTransform {
            scale: [t.scale[0] * kw, t.scale[1] * kh],
            offset: [u0 + t.offset[0] * kw, v0 + t.offset[1] * kh],
        }
    }

    /// Matrice de rotation de teinte (autour de l'axe des gris), lignes R, V, B.
    pub fn hue_matrix(&self) -> [[f32; 3]; 3] {
        let (s, c) = self.hue.to_radians().sin_cos();
        let k = (1.0 - c) / 3.0;
        let q = s / 3f32.sqrt();
        [
            [c + k, k - q, k + q],
            [k + q, c + k, k - q],
            [k - q, k + q, c + k],
        ]
    }
}

/// Luminance BT.709 (pour la saturation).
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// Applique le traitement des couleurs à un pixel RVB (valeurs 0..1, encodées gamma).
/// Identique au shader `video.wgsl`.
pub fn grade(rgb: [f32; 3], s: &WallpaperSettings) -> [f32; 3] {
    let lut = (!s.curves.is_identity()).then(|| s.curves.lut());
    grade_with(rgb, s, lut.as_ref())
}

/// [`grade`] avec la table de courbes déjà calculée (une fois par image, pas par pixel).
pub fn grade_with(rgb: [f32; 3], s: &WallpaperSettings, lut: Option<&Lut>) -> [f32; 3] {
    let mut c = [0.0; 3];
    for i in 0..3 {
        c[i] = (rgb[i] * s.gains[i] + s.brightness - 0.5) * s.contrast + 0.5;
    }
    let luma = c[0] * LUMA[0] + c[1] * LUMA[1] + c[2] * LUMA[2];
    for v in &mut c {
        *v = luma + (*v - luma) * s.saturation;
    }
    let m = s.hue_matrix();
    let rotated = [0, 1, 2].map(|row| m[row][0] * c[0] + m[row][1] * c[1] + m[row][2] * c[2]);
    let graded = rotated.map(|v| v.clamp(0.0, 1.0).powf(1.0 / s.gamma));
    match lut {
        Some(lut) => lut.apply(graded),
        None => graded,
    }
}

/// `smoothstep` de WGSL.
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Poids du vignettage en un point (u, v ∈ 0..1) d'un écran de proportions `aspect` :
/// 0 = couleur d'origine, 1 = couleur du vignettage. Identique au shader.
pub fn vignette_weight(u: f32, v: f32, aspect: f32, s: &WallpaperSettings) -> f32 {
    if s.vignette <= 0.0 {
        return 0.0;
    }
    let (x, y) = (u - 0.5, v - 0.5);
    // Distance normalisée : 1 aux coins (ou aux bords pour le rectangle).
    let d = match s.vignette_kind {
        VignetteKind::Round => {
            let corner = (aspect * aspect * 0.25 + 0.25).sqrt();
            ((x * aspect).hypot(y) / corner).min(1.0)
        }
        VignetteKind::Oval => ((x * 2.0).hypot(y * 2.0) / std::f32::consts::SQRT_2).min(1.0),
        VignetteKind::Rectangle => (x.abs() * 2.0).max(y.abs() * 2.0).min(1.0),
    };
    s.vignette * smoothstep(s.vignette_size, s.vignette_size + s.vignette_softness, d)
}

/// Position du `i`-ème échantillon le long d'une traînée (flous zoom et mouvement), −1..1.
fn line_position(i: usize) -> f32 {
    #[allow(clippy::cast_precision_loss)] // i < 12
    let i = i as f32;
    (i - 5.5) / 5.5
}

/// Décalage (en uv d'écran) du `i`-ème échantillon du flou au point (u, v) d'un écran de
/// proportions `aspect`. Identique au shader.
pub fn blur_offset(i: usize, u: f32, v: f32, aspect: f32, s: &WallpaperSettings) -> [f32; 2] {
    // Rayon exprimé pour un écran de 1920 px de large (même rendu à toutes les tailles).
    let r = [s.blur / 1920.0, s.blur / 1920.0 * aspect];
    let (sin, cos) = s.blur_angle.to_radians().sin_cos();
    let [cx, cy] = s.blur_center;
    let corner = (aspect * aspect * 0.25 + 0.25).sqrt();
    // Proportion du flou en ce point (zone nette = 0).
    let amount = match s.blur_kind {
        BlurKind::Radial => {
            let d = ((u - cx) * aspect).hypot(v - cy) / corner;
            smoothstep(s.blur_focus, s.blur_focus + 0.4, d)
        }
        BlurKind::TiltShift => {
            // Distance à la droite passant par le centre, inclinée de `blur_angle`
            // (l'axe v descend : un angle positif monte vers la droite).
            let d = ((u - cx) * aspect * sin + (v - cy) * cos).abs() / 0.5;
            smoothstep(s.blur_focus, s.blur_focus + 0.4, d)
        }
        _ => 1.0,
    };
    match s.blur_kind {
        BlurKind::Uniform | BlurKind::Radial | BlurKind::TiltShift => {
            let (ox, oy) = BLUR_TAPS[i];
            [ox * r[0] * amount, oy * r[1] * amount]
        }
        BlurKind::Zoom => {
            // De 0 à 15 % (rayon 40 px) de la distance au centre, vers le centre.
            let t = (line_position(i) + 1.0) * 0.5 * s.blur / 40.0 * 0.15;
            [(cx - u) * t, (cy - v) * t]
        }
        BlurKind::Motion => {
            // Traînée deux fois plus longue que le rayon, centrée sur le point.
            let t = line_position(i) * 2.0;
            [cos * r[0] * t, -sin * r[1] * t]
        }
    }
}

/// Image RGBA 8 bits (aperçu de l'éditeur).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Aperçu CPU : l'image `source` telle qu'elle apparaîtrait sur un écran `screen`
/// (proportions) réduit à `width` pixels de large, avec cadrage, couleurs et effets.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
pub fn preview(
    source: &RgbaImage,
    screen: (u32, u32),
    width: u32,
    s: &WallpaperSettings,
) -> RgbaImage {
    let width = width.max(2);
    let height = ((u64::from(width) * u64::from(screen.1.max(1)) / u64::from(screen.0.max(1)))
        as u32)
        .max(2);
    let t = s.uv_transform((source.width, source.height), screen);
    let [cu0, cv0, cu1, cv1] = s.crop_rect();
    let aspect = width as f32 / height as f32;
    let sample = |u: f32, v: f32| -> [f32; 3] {
        if !(cu0..=cu1).contains(&u) || !(cv0..=cv1).contains(&v) || source.width == 0 {
            return [0.0; 3];
        }
        let x = ((u * source.width as f32) as u32).min(source.width - 1);
        let y = ((v * source.height as f32) as u32).min(source.height - 1);
        let i = ((y * source.width + x) * 4) as usize;
        [0, 1, 2].map(|c| f32::from(source.pixels[i + c]) / 255.0)
    };
    // Rayon de flou converti de pixels d'écran (≈ 1920 px de large) en pixels d'aperçu.
    let blur = s.blur * width as f32 / 1920.0;
    let tint = s.vignette_color;
    let lut = (!s.curves.is_identity()).then(|| s.curves.lut());
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for py in 0..height {
        for px in 0..width {
            let su = (px as f32 + 0.5) / width as f32;
            let sv = (py as f32 + 0.5) / height as f32;
            let at = |du: f32, dv: f32| {
                sample(
                    t.offset[0] + (su + du) * t.scale[0],
                    t.offset[1] + (sv + dv) * t.scale[1],
                )
            };
            let rgb = if blur > 0.5 {
                // Même motif d'échantillonnage que le shader (disque de 12 points + centre).
                let mut acc = at(0.0, 0.0);
                for i in 0..BLUR_TAPS.len() {
                    let [du, dv] = blur_offset(i, su, sv, aspect, s);
                    let c = at(du, dv);
                    for k in 0..3 {
                        acc[k] += c[k];
                    }
                }
                acc.map(|v| v / (BLUR_TAPS.len() + 1) as f32)
            } else {
                at(0.0, 0.0)
            };
            let graded = grade_with(rgb, s, lut.as_ref());
            let k = vignette_weight(su, sv, aspect, s);
            for (c, tint) in graded.into_iter().zip(tint) {
                let c = c + (tint - c) * k;
                pixels.push((c.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
            pixels.push(255);
        }
    }
    RgbaImage {
        width,
        height,
        pixels,
    }
}

/// Lit un pixel RVB (0..1) en interpolation bilinéaire, comme le sampler du GPU ;
/// noir hors de l'image (bandes du mode « adapter »).
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn sample_bilinear(img: &RgbaImage, u: f32, v: f32) -> [f32; 3] {
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) || img.width == 0 || img.height == 0 {
        return [0.0; 3];
    }
    let x = (u * img.width as f32 - 0.5).clamp(0.0, (img.width - 1) as f32);
    let y = (v * img.height as f32 - 0.5).clamp(0.0, (img.height - 1) as f32);
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(img.width - 1), (y0 + 1).min(img.height - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let px = |x: u32, y: u32, c: usize| {
        f32::from(img.pixels[((y * img.width + x) * 4) as usize + c]) / 255.0
    };
    [0, 1, 2].map(|c| {
        let top = px(x0, y0, c) * (1.0 - fx) + px(x1, y0, c) * fx;
        let bottom = px(x0, y1, c) * (1.0 - fx) + px(x1, y1, c) * fx;
        top * (1.0 - fy) + bottom * fy
    })
}

/// Rendu pleine qualité d'une image (export vidéo) : cadrage, flou, couleurs, vignettage
/// et fondu de boucle, identiques au shader `video.wgsl`. `loop_first` : première image
/// de la boucle et poids du fondu vers elle. Écrit `out.0 × out.1` pixels RGBA dans `dst`,
/// en répartissant les lignes sur tous les cœurs.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
pub fn render(
    source: &RgbaImage,
    loop_first: Option<(&RgbaImage, f32)>,
    out: (u32, u32),
    s: &WallpaperSettings,
    dst: &mut Vec<u8>,
) {
    let (width, height) = (out.0.max(1), out.1.max(1));
    dst.resize((width * height * 4) as usize, 0);
    let t = s.uv_transform((source.width, source.height), (width, height));
    let [cu0, cv0, cu1, cv1] = s.crop_rect();
    let aspect = width as f32 / height as f32;
    let blur = s.blur * width as f32 / 1920.0;
    let tint = s.vignette_color;
    let lut = (!s.curves.is_identity()).then(|| s.curves.lut());
    let video_at = |su: f32, sv: f32| {
        let (u, v) = (t.offset[0] + su * t.scale[0], t.offset[1] + sv * t.scale[1]);
        if !(cu0..=cu1).contains(&u) || !(cv0..=cv1).contains(&v) {
            return [0.0; 3];
        }
        let mut rgb = sample_bilinear(source, u, v);
        if let Some((first, fade)) = loop_first
            && fade > 0.0
        {
            let other = sample_bilinear(first, u, v);
            for k in 0..3 {
                rgb[k] += (other[k] - rgb[k]) * fade;
            }
        }
        rgb
    };
    let row_bytes = (width * 4) as usize;
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let rows_per_chunk = (height as usize).div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (chunk_index, chunk) in dst.chunks_mut(row_bytes * rows_per_chunk).enumerate() {
            let video_at = &video_at;
            let lut = lut.as_ref();
            scope.spawn(move || {
                for (r, row) in chunk.chunks_mut(row_bytes).enumerate() {
                    let py = (chunk_index * rows_per_chunk + r) as f32;
                    let sv = (py + 0.5) / height as f32;
                    for (px, pixel) in row.chunks_mut(4).enumerate() {
                        let su = (px as f32 + 0.5) / width as f32;
                        let rgb = if blur > 0.5 {
                            let mut acc = video_at(su, sv);
                            for i in 0..BLUR_TAPS.len() {
                                let [du, dv] = blur_offset(i, su, sv, aspect, s);
                                let c = video_at(su + du, sv + dv);
                                for k in 0..3 {
                                    acc[k] += c[k];
                                }
                            }
                            acc.map(|v| v / (BLUR_TAPS.len() + 1) as f32)
                        } else {
                            video_at(su, sv)
                        };
                        let graded = grade_with(rgb, s, lut);
                        let w = vignette_weight(su, sv, aspect, s);
                        for k in 0..3 {
                            let c = graded[k] + (tint[k] - graded[k]) * w;
                            pixel[k] = (c.clamp(0.0, 1.0) * 255.0).round() as u8;
                        }
                        pixel[3] = 255;
                    }
                }
            });
        }
    });
}

/// Points d'échantillonnage du flou (disque de rayon 1), partagés avec le shader.
pub const BLUR_TAPS: [(f32, f32); 12] = [
    (1.0, 0.0),
    (0.5, 0.866),
    (-0.5, 0.866),
    (-1.0, 0.0),
    (-0.5, -0.866),
    (0.5, -0.866),
    (0.5, 0.0),
    (0.25, 0.433),
    (-0.25, 0.433),
    (-0.5, 0.0),
    (-0.25, -0.433),
    (0.25, -0.433),
];

// ---------------------------------------------------------------------------------------
// Presets
// ---------------------------------------------------------------------------------------

/// Un preset : un nom et un aspect (couleurs + effets).
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    pub name: String,
    pub look: WallpaperSettings,
    /// Fourni avec l'appli (non supprimable).
    pub builtin: bool,
}

/// Presets fournis avec l'appli.
pub fn builtin_presets() -> Vec<Preset> {
    let base = WallpaperSettings::default;
    let preset = |name: &str, look: WallpaperSettings| Preset {
        name: name.to_owned(),
        look,
        builtin: true,
    };
    vec![
        preset("Neutre", base()),
        preset(
            "Cinéma",
            WallpaperSettings {
                contrast: 1.15,
                saturation: 0.85,
                gamma: 0.95,
                vignette: 0.45,
                ..base()
            },
        ),
        preset(
            "Vif",
            WallpaperSettings {
                contrast: 1.1,
                saturation: 1.35,
                brightness: 0.02,
                ..base()
            },
        ),
        preset(
            "Noir et blanc",
            WallpaperSettings {
                saturation: 0.0,
                contrast: 1.2,
                ..base()
            },
        ),
        preset(
            "Rêve",
            WallpaperSettings {
                blur: 3.0,
                brightness: 0.05,
                saturation: 1.15,
                gamma: 1.1,
                ..base()
            },
        ),
        preset(
            "Nuit (moins de lumière)",
            WallpaperSettings {
                brightness: -0.18,
                saturation: 0.8,
                gains: [0.9, 0.95, 1.1],
                vignette: 0.3,
                ..base()
            },
        ),
        preset(
            "Maquette (tilt-shift)",
            WallpaperSettings {
                blur: 14.0,
                blur_kind: BlurKind::TiltShift,
                blur_center: [0.5, 0.55],
                blur_focus: 0.15,
                saturation: 1.3,
                contrast: 1.1,
                ..base()
            },
        ),
        preset(
            "Projecteur (radial)",
            WallpaperSettings {
                blur: 10.0,
                blur_kind: BlurKind::Radial,
                blur_focus: 0.25,
                vignette: 0.6,
                vignette_kind: VignetteKind::Oval,
                vignette_size: 0.25,
                ..base()
            },
        ),
        preset(
            "Discret (sous les icônes)",
            WallpaperSettings {
                blur: 8.0,
                brightness: -0.1,
                saturation: 0.9,
                ..base()
            },
        ),
    ]
}

/// Erreur d'accès aux presets.
#[derive(Debug, thiserror::Error)]
pub enum PresetError {
    #[error("preset {path} : {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("preset illisible : {0}")]
    Format(#[from] toml::ser::Error),
    #[error("nom de preset invalide")]
    InvalidName,
}

/// Presets de l'utilisateur (`<dir>\<nom>.toml`), triés par nom.
pub fn user_presets(dir: &Path) -> Vec<Preset> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut presets: Vec<Preset> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "toml"))
        .filter_map(|e| {
            let text = std::fs::read_to_string(e.path()).ok()?;
            let look: WallpaperSettings = toml::from_str(&text).ok()?;
            let name = e.path().file_stem()?.to_string_lossy().into_owned();
            Some(Preset {
                name,
                look: look.sanitized(),
                builtin: false,
            })
        })
        .collect();
    presets.sort_by_key(|p| p.name.to_lowercase());
    presets
}

/// Enregistre l'aspect de `settings` comme preset `name` (remplace s'il existe).
pub fn save_preset(
    dir: &Path,
    name: &str,
    settings: &WallpaperSettings,
) -> Result<(), PresetError> {
    let path = preset_path(dir, name)?;
    let mut look = WallpaperSettings::default();
    look.apply_look(settings);
    std::fs::create_dir_all(dir).map_err(|source| PresetError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    std::fs::write(&path, toml::to_string_pretty(&look)?)
        .map_err(|source| PresetError::Io { path, source })
}

/// Supprime le preset `name`.
pub fn delete_preset(dir: &Path, name: &str) -> Result<(), PresetError> {
    let path = preset_path(dir, name)?;
    std::fs::remove_file(&path).map_err(|source| PresetError::Io { path, source })
}

/// Nom de fichier sûr : pas de séparateur ni de caractère interdit par Windows.
fn preset_path(dir: &Path, name: &str) -> Result<PathBuf, PresetError> {
    let name = name.trim();
    let forbidden = |c: char| {
        matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control()
    };
    if name.is_empty() || name.len() > 60 || name.chars().any(forbidden) || name.starts_with('.') {
        return Err(PresetError::InvalidName);
    }
    Ok(dir.join(format!("{name}.toml")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    #[test]
    fn neutral_settings_change_nothing() {
        let s = WallpaperSettings::default();
        for rgb in [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.2, 0.5, 0.8]] {
            assert!(close(grade(rgb, &s), rgb), "{rgb:?}");
        }
        assert!(vignette_weight(0.0, 0.0, 2.4, &WallpaperSettings::default()).abs() < f32::EPSILON);
    }

    #[test]
    fn saturation_zero_gives_grey_and_hue_keeps_grey() {
        let bw = WallpaperSettings {
            saturation: 0.0,
            ..Default::default()
        };
        let out = grade([0.9, 0.2, 0.1], &bw);
        assert!((out[0] - out[1]).abs() < 1e-5 && (out[1] - out[2]).abs() < 1e-5);
        let hue = WallpaperSettings {
            hue: 120.0,
            ..Default::default()
        };
        assert!(close(grade([0.4, 0.4, 0.4], &hue), [0.4, 0.4, 0.4]));
        // 120° : le rouge devient vert.
        let red = grade([1.0, 0.0, 0.0], &hue);
        assert!(red[1] > 0.9 && red[0] < 0.1, "{red:?}");
    }

    #[test]
    fn brightness_contrast_gamma() {
        let s = WallpaperSettings {
            brightness: 0.1,
            ..Default::default()
        };
        assert!(close(grade([0.5, 0.5, 0.5], &s), [0.6, 0.6, 0.6]));
        let s = WallpaperSettings {
            contrast: 2.0,
            ..Default::default()
        };
        assert!(close(grade([0.75, 0.25, 0.5], &s), [1.0, 0.0, 0.5]));
        let s = WallpaperSettings {
            gamma: 2.0,
            ..Default::default()
        };
        assert!(close(grade([0.25, 0.25, 0.25], &s), [0.5, 0.5, 0.5]));
    }

    #[test]
    fn vignette_darkens_corners_not_center() {
        for kind in VignetteKind::ALL {
            let s = WallpaperSettings {
                vignette: 1.0,
                vignette_kind: kind,
                ..WallpaperSettings::default()
            };
            assert!(vignette_weight(0.5, 0.5, 1.78, &s).abs() < 1e-6, "{kind:?}");
            assert!(vignette_weight(0.0, 0.0, 1.78, &s) > 0.95, "{kind:?}");
        }
    }

    #[test]
    fn sanitize_clamps_and_drops_bad_values() {
        let s = WallpaperSettings {
            speed: 50.0,
            zoom: 0.1,
            gamma: f32::NAN,
            trim_start: 5.0,
            trim_end: Some(4.0),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(
            (s.speed, s.zoom, s.gamma, s.trim_end),
            (4.0, 1.0, 1.0, None)
        );
    }

    #[test]
    fn preview_has_screen_proportions_and_applies_look() {
        let source = RgbaImage {
            width: 4,
            height: 2,
            pixels: [200, 50, 50, 255].repeat(8),
        };
        let bw = WallpaperSettings {
            saturation: 0.0,
            ..Default::default()
        };
        let img = preview(&source, (3440, 1440), 344, &bw);
        assert_eq!((img.width, img.height), (344, 144));
        let p = &img.pixels[(72 * 344 + 172) * 4..][..3];
        assert_eq!(p[0], p[1]);
        // « Adapter » sur l'ultrawide : bandes noires sur les côtés.
        let contain = WallpaperSettings {
            fit: FitMode::Contain,
            ..Default::default()
        };
        let img = preview(&source, (3440, 1440), 344, &contain);
        assert_eq!(&img.pixels[(72 * 344) * 4..][..3], &[0, 0, 0]);
    }

    #[test]
    fn presets_roundtrip_and_names_are_checked() {
        let dir = std::env::temp_dir().join(format!("36wp-presets-{}", std::process::id()));
        let mine = WallpaperSettings {
            contrast: 1.3,
            speed: 2.0,
            ..Default::default()
        };
        save_preset(&dir, "Mon look", &mine).unwrap();
        let list = user_presets(&dir);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Mon look");
        assert!((list[0].look.contrast - 1.3).abs() < 1e-6);
        // Un preset ne garde que l'aspect, pas la vitesse.
        assert!((list[0].look.speed - 1.0).abs() < 1e-6);
        assert!(save_preset(&dir, "../évasion", &mine).is_err());
        assert!(save_preset(&dir, "a:b", &mine).is_err());
        delete_preset(&dir, "Mon look").unwrap();
        assert!(user_presets(&dir).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(builtin_presets().iter().all(|p| p.builtin));
    }

    #[test]
    fn full_render_matches_neutral_and_fades() {
        // Dégradé horizontal 4×2 rendu à la même taille, réglages neutres : inchangé.
        let pixels: Vec<u8> = (0..2)
            .flat_map(|_| (0..4u8).flat_map(|x| [x * 60, 100, 200, 255]))
            .collect();
        let src = RgbaImage {
            width: 4,
            height: 2,
            pixels,
        };
        let mut out = Vec::new();
        render(&src, None, (4, 2), &WallpaperSettings::default(), &mut out);
        assert_eq!(out, src.pixels);
        // Fondu complet vers une image noire : tout devient noir.
        let black = RgbaImage {
            width: 4,
            height: 2,
            pixels: [0, 0, 0, 255].repeat(8),
        };
        render(
            &src,
            Some((&black, 1.0)),
            (4, 2),
            &WallpaperSettings::default(),
            &mut out,
        );
        assert!(out.chunks(4).all(|p| p[..3] == [0, 0, 0]));
        // Agrandissement : taille de sortie respectée.
        render(
            &src,
            None,
            (64, 32),
            &WallpaperSettings::default(),
            &mut out,
        );
        assert_eq!(out.len(), 64 * 32 * 4);
    }

    #[test]
    fn curves_identity_monotone_and_lift() {
        let neutral = Curves::default().lut();
        for (i, e) in neutral.0.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let x = i as f32 / (LUT_SIZE - 1) as f32;
            assert!(e.iter().all(|v| (v - x).abs() < 1e-4), "{i}");
        }
        // Tons moyens relevés sur la courbe générale, rouge écrasé.
        let curves = Curves {
            master: [0.0, 0.35, 0.65, 0.85, 1.0],
            red: [0.0, 0.1, 0.3, 0.6, 1.0],
            ..Curves::default()
        };
        let lut = curves.lut();
        for w in lut.0.windows(2) {
            assert!(
                (0..3).all(|c| w[1][c] >= w[0][c] - 1e-6),
                "courbe non monotone"
            );
        }
        let out = lut.apply([0.5, 0.5, 0.5]);
        assert!(out[1] > 0.6 && out[2] > 0.6 && out[0] < out[1], "{out:?}");
        // Le traitement complet l'applique après le gamma.
        let s = WallpaperSettings {
            curves,
            ..WallpaperSettings::default()
        };
        assert!(grade([0.5, 0.5, 0.5], &s)[1] > 0.6);
    }

    #[test]
    fn crop_keeps_inner_region() {
        // Vidéo 1000×1000, 10 % rognés de chaque côté, étirée sur un écran carré :
        // l'écran montre exactement la zone 0,1..0,9.
        let s = WallpaperSettings {
            crop: [0.1, 0.1, 0.1, 0.1],
            fit: crate::fit::FitMode::Stretch,
            ..WallpaperSettings::default()
        };
        let t = s.uv_transform((1000, 1000), (500, 500));
        assert!((t.offset[0] - 0.1).abs() < 1e-6 && (t.scale[0] - 0.8).abs() < 1e-6);
        // Rognage asymétrique en mode remplir : on ne sort jamais de la zone gardée.
        let s = WallpaperSettings {
            crop: [0.3, 0.0, 0.0, 0.2],
            ..WallpaperSettings::default()
        };
        let t = s.uv_transform((1920, 1080), (3440, 1440));
        let [u0, v0, u1, v1] = s.crop_rect();
        assert!(t.offset[0] >= u0 - 1e-5 && t.offset[0] + t.scale[0] <= u1 + 1e-5);
        assert!(t.offset[1] >= v0 - 1e-5 && t.offset[1] + t.scale[1] <= v1 + 1e-5);
        // Valeurs absurdes bornées.
        let s = WallpaperSettings {
            crop: [0.9, -1.0, f32::NAN, 0.2],
            ..WallpaperSettings::default()
        }
        .sanitized();
        assert_eq!(s.crop, [0.45, 0.0, 0.0, 0.2]);
    }
}
