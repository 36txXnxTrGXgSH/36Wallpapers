//! Classement des médias de la bibliothèque : type (vidéo, GIF, image), format d'image
//! (21:9, 16:9, 9:16…) et nom usuel des définitions.

use std::path::Path;

/// Extensions vidéo reconnues.
pub const VIDEO_EXTENSIONS: [&str; 7] = ["mp4", "webm", "mkv", "mov", "avi", "m4v", "wmv"];
/// Extensions d'images fixes reconnues.
pub const IMAGE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "webp", "bmp", "tif"];
/// Scènes créées dans l'onglet Créer.
pub const SCENE_EXTENSIONS: [&str; 1] = ["36scene"];
/// GIF animés.
pub const GIF_EXTENSIONS: [&str; 1] = ["gif"];

/// Type de média, déduit de l'extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Video,
    Gif,
    Image,
    /// Scène animée créée dans l'appli.
    Scene,
}

impl MediaKind {
    pub const ALL: [Self; 4] = [Self::Video, Self::Gif, Self::Image, Self::Scene];

    pub fn of(path: &Path) -> Self {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if GIF_EXTENSIONS.contains(&ext.as_str()) {
            Self::Gif
        } else if IMAGE_EXTENSIONS.contains(&ext.as_str()) {
            Self::Image
        } else if SCENE_EXTENSIONS.contains(&ext.as_str()) {
            Self::Scene
        } else {
            Self::Video
        }
    }

    /// Fichier accepté à l'import (vidéo, GIF ou image).
    pub fn is_supported(path: &Path) -> bool {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        VIDEO_EXTENSIONS
            .iter()
            .chain(&IMAGE_EXTENSIONS)
            .chain(&GIF_EXTENSIONS)
            .chain(&SCENE_EXTENSIONS)
            .any(|x| *x == ext)
    }
}

/// Toutes les extensions acceptées à l'import (médias et packs `.36wp`).
pub fn all_extensions() -> Vec<&'static str> {
    VIDEO_EXTENSIONS
        .iter()
        .chain(&GIF_EXTENSIONS)
        .chain(&IMAGE_EXTENSIONS)
        .chain(&SCENE_EXTENSIONS)
        .copied()
        .chain(std::iter::once(crate::pack::EXTENSION))
        .collect()
}

/// Pack portable `.36wp`.
pub fn is_pack(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(crate::pack::EXTENSION))
}

/// Formats d'image usuels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Aspect {
    R32x9,
    R21x9,
    R2x1,
    R16x9,
    R16x10,
    R3x2,
    R4x3,
    R5x4,
    R1x1,
    R4x5,
    R3x4,
    R2x3,
    R9x16,
    R9x19_5,
    R9x20,
    R9x21,
    /// Aucun format usuel à 3 % près.
    Other,
}

impl Aspect {
    /// Formats paysage puis portrait (mobiles), dans l'ordre d'affichage.
    pub const ALL: [Self; 17] = [
        Self::R32x9,
        Self::R21x9,
        Self::R2x1,
        Self::R16x9,
        Self::R16x10,
        Self::R3x2,
        Self::R4x3,
        Self::R5x4,
        Self::R1x1,
        Self::R4x5,
        Self::R3x4,
        Self::R2x3,
        Self::R9x16,
        Self::R9x19_5,
        Self::R9x20,
        Self::R9x21,
        Self::Other,
    ];

    /// Rapport largeur / hauteur nominal (0 pour « autre »).
    pub fn ratio(self) -> f64 {
        match self {
            Self::R32x9 => 32.0 / 9.0,
            // 21:9 est un nom commercial : 2560×1080 (2,37), 3440×1440 (2,39), 2,33…
            Self::R21x9 => 2.37,
            Self::R2x1 => 2.0,
            Self::R16x9 => 16.0 / 9.0,
            Self::R16x10 => 1.6,
            Self::R3x2 => 1.5,
            Self::R4x3 => 4.0 / 3.0,
            Self::R5x4 => 1.25,
            Self::R1x1 => 1.0,
            Self::R4x5 => 0.8,
            Self::R3x4 => 0.75,
            Self::R2x3 => 2.0 / 3.0,
            Self::R9x16 => 9.0 / 16.0,
            Self::R9x19_5 => 9.0 / 19.5,
            Self::R9x20 => 0.45,
            Self::R9x21 => 9.0 / 21.0,
            Self::Other => 0.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::R32x9 => "32:9",
            Self::R21x9 => "21:9",
            Self::R2x1 => "2:1 (18:9)",
            Self::R16x9 => "16:9",
            Self::R16x10 => "16:10",
            Self::R3x2 => "3:2",
            Self::R4x3 => "4:3",
            Self::R5x4 => "5:4",
            Self::R1x1 => "1:1",
            Self::R4x5 => "4:5",
            Self::R3x4 => "3:4",
            Self::R2x3 => "2:3",
            Self::R9x16 => "9:16",
            Self::R9x19_5 => "9:19,5",
            Self::R9x20 => "9:20",
            Self::R9x21 => "9:21",
            Self::Other => "",
        }
    }

    /// Format portrait (écrans de téléphone, stories…).
    pub fn is_portrait(self) -> bool {
        self != Self::Other && self.ratio() < 1.0
    }

    /// Format le plus proche de `width`×`height`, à 3 % près.
    pub fn classify(width: u32, height: u32) -> Self {
        if width == 0 || height == 0 {
            return Self::Other;
        }
        let ratio = f64::from(width) / f64::from(height);
        Self::ALL
            .iter()
            .filter(|a| **a != Self::Other)
            .map(|a| (*a, (ratio / a.ratio()).ln().abs()))
            .filter(|(_, d)| *d < 0.03)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(Self::Other, |(a, _)| a)
    }
}

/// Deux définitions ont les mêmes proportions (à 3 % près) : la vidéo remplit l'écran
/// sans bandes ni recadrage notable.
pub fn same_shape(a: (u32, u32), b: (u32, u32)) -> bool {
    if a.0 == 0 || a.1 == 0 || b.0 == 0 || b.1 == 0 {
        return false;
    }
    let ra = f64::from(a.0) / f64::from(a.1);
    let rb = f64::from(b.0) / f64::from(b.1);
    (ra / rb).ln().abs() < 0.03
}

/// Nom usuel d'une définition (« 4K UHD »), s'il en a un.
pub fn resolution_name(width: u32, height: u32) -> Option<&'static str> {
    Some(match (width, height) {
        (7680, 4320) => "8K",
        (5120, 2880) => "5K",
        (5120, 1440) => "DQHD",
        (3840, 2160) => "4K UHD",
        (4096, 2160) => "DCI 4K",
        (3840, 1600) => "UW4K",
        (3440, 1440) => "UWQHD",
        (2560, 1440) => "QHD",
        (2560, 1600) => "WQXGA",
        (2560, 1080) => "UW-FHD",
        (1920, 1200) => "WUXGA",
        (1920, 1080) => "Full HD",
        (1600, 900) => "HD+",
        (1280, 720) => "HD",
        (1080, 1920) => "Full HD portrait",
        (1080, 2400) | (1080, 2340) => "mobile FHD+",
        (1440, 3200) | (1440, 3120) => "mobile QHD+",
        (720, 1280) => "HD portrait",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_from_extension() {
        assert_eq!(MediaKind::of(Path::new("a.MP4")), MediaKind::Video);
        assert_eq!(MediaKind::of(Path::new("a.gif")), MediaKind::Gif);
        assert_eq!(MediaKind::of(Path::new("a.JPEG")), MediaKind::Image);
        assert_eq!(MediaKind::of(Path::new("a.36scene")), MediaKind::Scene);
        assert!(MediaKind::is_supported(Path::new("x.webp")));
        assert!(!MediaKind::is_supported(Path::new("x.txt")));
    }

    #[test]
    fn aspect_classification() {
        assert_eq!(Aspect::classify(3440, 1440), Aspect::R21x9);
        assert_eq!(Aspect::classify(2560, 1080), Aspect::R21x9);
        assert_eq!(Aspect::classify(1920, 1080), Aspect::R16x9);
        assert_eq!(Aspect::classify(1920, 1088), Aspect::R16x9);
        assert_eq!(Aspect::classify(2944, 1840), Aspect::R16x10);
        assert_eq!(Aspect::classify(1024, 768), Aspect::R4x3);
        assert_eq!(Aspect::classify(1080, 1920), Aspect::R9x16);
        assert_eq!(Aspect::classify(1080, 2340), Aspect::R9x19_5);
        assert_eq!(Aspect::classify(1080, 2400), Aspect::R9x20);
        assert_eq!(Aspect::classify(5120, 1440), Aspect::R32x9);
        assert_eq!(Aspect::classify(1000, 300), Aspect::Other);
        assert!(Aspect::R9x16.is_portrait());
        assert!(!Aspect::R16x9.is_portrait());
    }

    #[test]
    fn shapes_and_names() {
        assert!(same_shape((3840, 2160), (1920, 1080)));
        assert!(!same_shape((3440, 1440), (1920, 1080)));
        assert_eq!(resolution_name(3440, 1440), Some("UWQHD"));
        assert_eq!(resolution_name(1234, 567), None);
    }
}
