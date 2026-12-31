//! Intégration système de 36Wallpapers.
//!
//! - [`tray`] : icône de la zone de notification et son menu ;
//! - [`autostart`] : lancement à l'ouverture de session (registre, sans droits admin) ;
//! - [`listen`] : son du PC analysé pour les scènes qui réagissent à la musique ;
//! - [`dialog`] : boîtes de dialogue natives (choix de vidéo).
//! - [`assistant`] : Ollama ou LM Studio, sur ce PC seulement ;
//! - [`gallery`] : recherche d'images libres, coupée d'origine ;
//! - [`rustyfiles`] : laisser voir le fond animé à travers le bureau de RustyFiles ;
//!
//! Viendront ensuite les raccourcis globaux et les notifications.

pub mod assistant;
pub mod autostart;
pub mod dialog;
pub mod gallery;
pub mod hotkeys;
pub mod listen;
pub mod notify;
pub mod rustyfiles;
pub mod tray;
