//! Adaptation d'une vidéo à un écran de proportions différentes.

/// Place d'un écran dans un panorama (fond étendu sur plusieurs écrans), en pixels du
/// bureau virtuel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Taille du rectangle englobant tous les écrans du panorama.
    pub canvas: (u32, u32),
    /// Position de l'écran dans ce rectangle.
    pub offset: (u32, u32),
}

impl Span {
    /// Transformation d'un écran de taille `screen` : celle du panorama entier, restreinte
    /// à la portion qu'occupe l'écran.
    #[allow(clippy::cast_precision_loss)] // dimensions < 2^24
    pub fn apply(self, whole: UvTransform, screen: (u32, u32)) -> UvTransform {
        let cw = self.canvas.0.max(1) as f32;
        let ch = self.canvas.1.max(1) as f32;
        let (sx, sy) = (screen.0 as f32 / cw, screen.1 as f32 / ch);
        let (ox, oy) = (self.offset.0 as f32 / cw, self.offset.1 as f32 / ch);
        UvTransform {
            scale: [whole.scale[0] * sx, whole.scale[1] * sy],
            offset: [
                whole.offset[0] + whole.scale[0] * ox,
                whole.offset[1] + whole.scale[1] * oy,
            ],
        }
    }
}

/// Transformation des coordonnées de texture : `uv_video = offset + uv_écran * scale`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UvTransform {
    pub scale: [f32; 2],
    pub offset: [f32; 2],
}

impl UvTransform {
    /// Pas de transformation (la vidéo occupe tout l'écran, éventuellement déformée).
    pub const IDENTITY: Self = Self {
        scale: [1.0, 1.0],
        offset: [0.0, 0.0],
    };
}

/// Mode « remplir » : la vidéo couvre tout l'écran sans déformation, l'excédent est
/// rogné de façon centrée (ex. vidéo 16:9 sur l'ultrawide 21:9 → haut et bas rognés).
#[allow(clippy::cast_precision_loss)] // dimensions d'écran/vidéo < 2^24
pub fn cover(video: (u32, u32), screen: (u32, u32)) -> UvTransform {
    if video.0 == 0 || video.1 == 0 || screen.0 == 0 || screen.1 == 0 {
        return UvTransform::IDENTITY;
    }
    let video_ratio = video.0 as f32 / video.1 as f32;
    let screen_ratio = screen.0 as f32 / screen.1 as f32;
    if video_ratio > screen_ratio {
        // Vidéo plus large que l'écran : on rogne à gauche et à droite.
        let s = screen_ratio / video_ratio;
        UvTransform {
            scale: [s, 1.0],
            offset: [(1.0 - s) / 2.0, 0.0],
        }
    } else {
        // Vidéo plus haute : on rogne en haut et en bas.
        let s = video_ratio / screen_ratio;
        UvTransform {
            scale: [1.0, s],
            offset: [0.0, (1.0 - s) / 2.0],
        }
    }
}

/// Mode d'adaptation de la vidéo à l'écran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FitMode {
    /// Remplir l'écran sans déformer (l'excédent est rogné).
    #[default]
    Cover,
    /// Vidéo entière visible, bandes noires si les proportions diffèrent.
    Contain,
    /// Remplir l'écran en déformant la vidéo.
    Stretch,
}

/// Transformation complète : mode, puis zoom (≥ 1) centré et décalage `pan` (−1 à 1 sur
/// chaque axe, dans la marge libérée par le zoom ou le rognage).
///
/// Les coordonnées vidéo hors de [0, 1] (mode `Contain`) correspondent aux bandes noires.
/// Pour un écran faisant partie d'un panorama, voir [`Span::apply`].
#[allow(clippy::cast_precision_loss)] // dimensions d'écran/vidéo < 2^24
pub fn transform(
    mode: FitMode,
    zoom: f32,
    pan: [f32; 2],
    video: (u32, u32),
    screen: (u32, u32),
) -> UvTransform {
    let base = match mode {
        FitMode::Cover => cover(video, screen),
        FitMode::Stretch => UvTransform::IDENTITY,
        FitMode::Contain => {
            if video.0 == 0 || video.1 == 0 || screen.0 == 0 || screen.1 == 0 {
                UvTransform::IDENTITY
            } else {
                let video_ratio = video.0 as f32 / video.1 as f32;
                let screen_ratio = screen.0 as f32 / screen.1 as f32;
                if video_ratio > screen_ratio {
                    // Vidéo plus large : bandes en haut et en bas.
                    let s = video_ratio / screen_ratio;
                    UvTransform {
                        scale: [1.0, s],
                        offset: [0.0, (1.0 - s) / 2.0],
                    }
                } else {
                    let s = screen_ratio / video_ratio;
                    UvTransform {
                        scale: [s, 1.0],
                        offset: [(1.0 - s) / 2.0, 0.0],
                    }
                }
            }
        }
    };
    let zoom = zoom.clamp(1.0, 8.0);
    let mut out = base;
    for axis in 0..2 {
        let scale = base.scale[axis] / zoom;
        let center = base.offset[axis] + base.scale[axis] / 2.0;
        // Marge disponible pour le décalage : ce que le zoom a libéré, plus le rognage
        // éventuel du mode Cover (qui ne dépasse jamais les bords de la vidéo).
        let margin = if base.scale[axis] < 1.0 {
            (1.0 - scale) / 2.0
        } else {
            (base.scale[axis] - scale) / 2.0
        };
        let pan = pan[axis].clamp(-1.0, 1.0);
        out.scale[axis] = scale;
        out.offset[axis] = if base.scale[axis] < 1.0 {
            // Cover rogné : on se déplace dans toute la largeur de la vidéo.
            0.5 - scale / 2.0 + pan * margin
        } else {
            center - scale / 2.0 + pan * margin
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4
    }

    #[test]
    fn same_ratio_is_identity() {
        assert_eq!(cover((1920, 1080), (3840, 2160)), UvTransform::IDENTITY);
    }

    #[test]
    fn video_16_9_on_ultrawide_crops_top_and_bottom() {
        let t = cover((1920, 1080), (3440, 1440));
        // 16:9 / 21.5:9 ≈ 0.744 de la hauteur visible, centrée.
        assert!(close(t.scale, [1.0, 0.7442]));
        assert!(close(t.offset, [0.0, 0.1279]));
    }

    #[test]
    fn video_16_9_on_tablet_16_10_crops_sides() {
        let t = cover((1920, 1080), (2944, 1840));
        assert!(close(t.scale, [0.9, 1.0]));
        assert!(close(t.offset, [0.05, 0.0]));
    }

    #[test]
    fn transform_modes() {
        let video = (1920, 1080);
        // Cover sans zoom = cover.
        assert_eq!(
            transform(FitMode::Cover, 1.0, [0.0, 0.0], video, (3440, 1440)),
            cover(video, (3440, 1440))
        );
        // Étirer = identité.
        assert_eq!(
            transform(FitMode::Stretch, 1.0, [0.0, 0.0], video, (3440, 1440)),
            UvTransform::IDENTITY
        );
        // Adapter sur l'ultrawide : bandes à gauche et à droite (u hors de [0, 1]).
        let t = transform(FitMode::Contain, 1.0, [0.0, 0.0], video, (3440, 1440));
        assert!(t.scale[0] > 1.0 && t.offset[0] < 0.0 && (t.scale[1] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn zoom_and_pan_stay_inside_the_video() {
        let video = (1920, 1080);
        for mode in [FitMode::Cover, FitMode::Stretch] {
            for pan in [-1.0, 0.0, 1.0] {
                let t = transform(mode, 2.0, [pan, pan], video, (3440, 1440));
                for axis in 0..2 {
                    assert!(t.offset[axis] >= -1e-6, "{mode:?} {pan} {t:?}");
                    assert!(
                        t.offset[axis] + t.scale[axis] <= 1.0 + 1e-6,
                        "{mode:?} {pan} {t:?}"
                    );
                }
            }
        }
        // Zoom × 2 sur étirer : moitié de la vidéo, centrée.
        let t = transform(FitMode::Stretch, 2.0, [0.0, 0.0], video, (1920, 1080));
        assert_eq!(
            t,
            UvTransform {
                scale: [0.5, 0.5],
                offset: [0.25, 0.25]
            }
        );
    }

    #[test]
    fn degenerate_sizes_are_safe() {
        assert_eq!(cover((0, 0), (1920, 1080)), UvTransform::IDENTITY);
        assert_eq!(cover((1920, 1080), (0, 1080)), UvTransform::IDENTITY);
    }

    #[test]
    fn span_splits_one_picture_across_screens() {
        // Deux écrans 1920×1080 côte à côte, vidéo 3840×1080 : chacun montre sa moitié.
        let whole = transform(FitMode::Cover, 1.0, [0.0, 0.0], (3840, 1080), (3840, 1080));
        let left = Span {
            canvas: (3840, 1080),
            offset: (0, 0),
        }
        .apply(whole, (1920, 1080));
        let right = Span {
            canvas: (3840, 1080),
            offset: (1920, 0),
        }
        .apply(whole, (1920, 1080));
        assert!((left.scale[0] - 0.5).abs() < 1e-6 && left.offset[0].abs() < 1e-6);
        assert!((right.offset[0] - 0.5).abs() < 1e-6);
        assert!((right.scale[1] - 1.0).abs() < 1e-6);
    }
}
