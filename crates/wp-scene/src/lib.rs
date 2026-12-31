//! Scènes animées de 36Wallpapers : le cœur de l'onglet *Créer*, sans Windows ni GPU.
//!
//! Une scène est faite de **données** (image, zones, effets, réglages), jamais de code qui
//! aurait accès au PC. Elle tient dans un seul fichier `.36scene` ([`bundle`]).
//!
//! - [`catalog`] : les connecteurs (effets) et leurs réglages ;
//! - [`scene`] : le format et ses garde-fous ;
//! - [`framing`] : place de l'image dans son cadre et sur l'écran ;
//! - [`shader`] : assemble le programme graphique d'une scène ;
//! - [`stage`] : horloges, souris, touches et musique → valeurs envoyées au shader ;
//! - [`sound`] : spectre et battements ;
//! - [`pace`] : qualité automatique ;
//! - [`mask`] / [`picture`] : zones peintes, prolongement du ciel, images ;
//! - [`presets`], [`request`] : ambiances toutes prêtes et demandes écrites ;
//! - [`custom`] : effets sur mesure, contrôlés avant d'être acceptés ;
//! - [`assistant`] : dialogue avec une IA, qui ne peut renvoyer que des données.

pub mod assistant;
pub mod bundle;
pub mod catalog;
pub mod custom;
pub mod framing;
pub mod mask;
pub mod pace;
pub mod picture;
pub mod presets;
pub mod request;
pub mod sample;
pub mod scene;
pub mod shader;
pub mod sound;
pub mod stage;

pub use bundle::{Bundle, BundleError, EXTENSION};
pub use mask::Mask;
pub use picture::Picture;
pub use scene::{Background, Canvas, Layer, Point, Scene, Signal, Value, Zone};

/// Vrai si `path` est une scène (`.36scene`).
pub fn is_scene(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}
