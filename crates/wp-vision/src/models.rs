//! Les réseaux utilisés : fichier, licence, provenance.

/// Un réseau ONNX du dossier des modèles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Model {
    /// Décor : 150 sortes de choses (ciel, mer, arbre, maison, personne, animal…).
    Decor,
    /// Personnage dessiné : cheveux, yeux, visage, peau, vêtements.
    Parts,
    /// Visage dessiné : 28 points.
    DrawnFace,
    /// Vrai visage : 478 points, iris compris.
    Face,
    /// Corps humain : 17 articulations.
    Body,
    /// Corps d'animal : 17 articulations.
    Animal,
}

/// Fiche d'un modèle, affichée dans les paramètres et reprise par la documentation.
#[derive(Debug, Clone, Copy)]
pub struct Card {
    pub name: &'static str,
    pub usage: &'static str,
    pub license: &'static str,
    pub source: &'static str,
}

impl Model {
    pub const ALL: [Self; 6] = [
        Self::Decor,
        Self::Parts,
        Self::DrawnFace,
        Self::Face,
        Self::Body,
        Self::Animal,
    ];

    pub fn file(self) -> &'static str {
        match self {
            Self::Decor => "decor.onnx",
            Self::Parts => "personnage-dessine.onnx",
            Self::DrawnFace => "visage-dessine.onnx",
            Self::Face => "visage.onnx",
            Self::Body => "corps.onnx",
            Self::Animal => "animal.onnx",
        }
    }

    pub fn card(self) -> Card {
        match self {
            Self::Decor => Card {
                name: "EfficientViT-Seg B1 (ADE20K)",
                usage: "ciel, eau, végétation, bâtiments, lampes, personnes et animaux",
                license: "Apache 2.0",
                source: "https://github.com/mit-han-lab/efficientvit",
            },
            Self::Parts => Card {
                name: "Anime-Face-Segmentation (UNet)",
                usage: "cheveux, visage, peau et vêtements d'un personnage",
                license: "MIT, © 2025 siyeong",
                source: "https://github.com/siyeong0/Anime-Face-Segmentation",
            },
            Self::DrawnFace => Card {
                name: "anime-face-detector (HRNetV2)",
                usage: "yeux et contour d'un visage dessiné",
                license: "MIT, © 2021 hysts",
                source: "https://github.com/hysts/anime-face-detector",
            },
            Self::Face => Card {
                name: "MediaPipe Face Landmarker",
                usage: "yeux, paupières et contour d'un vrai visage",
                license: "Apache 2.0",
                source: "https://github.com/google-ai-edge/mediapipe",
            },
            Self::Body => Card {
                name: "RTMPose-s (Body7)",
                usage: "tête, épaules et hanches d'une personne",
                license: "Apache 2.0",
                source: "https://github.com/open-mmlab/mmpose",
            },
            Self::Animal => Card {
                name: "RTMPose-m (AP-10K)",
                usage: "cou, épaules, hanches et queue d'un animal",
                license: "Apache 2.0",
                source: "https://github.com/open-mmlab/mmpose",
            },
        }
    }
}
