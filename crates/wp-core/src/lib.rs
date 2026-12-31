//! Logique métier de 36Wallpapers, indépendante de Windows, du GPU et de FFmpeg.
//!
//! - [`paths`] : emplacements des fichiers (tout reste dans le dossier de l'appli) ;
//! - [`config`] : configuration TOML versionnée, avec migration et récupération ;
//! - [`library`] : bibliothèque de vidéos (SQLite), recherche, tags, tri ;
//! - [`i18n`] : textes de l'interface en français et en anglais ;
//! - [`frame`] : images NV12 décodées et leur partage décodeur → rendus ;
//! - [`fit`] : adaptation d'une vidéo aux proportions d'un écran (remplir, adapter, étirer, zoom) ;
//! - [`occlusion`] : part du bureau que les fenêtres ne cachent pas ;
//! - [`effects`] : réglages de l'éditeur (lecture, couleurs, effets) et presets.

pub mod backup;
pub mod config;
pub mod effects;
pub mod fit;
pub mod frame;
pub mod highlights;
pub mod i18n;
pub mod library;
pub mod media;
pub mod occlusion;
pub mod pack;
pub mod paths;
pub mod performance;
pub mod stats;
pub mod threads;
