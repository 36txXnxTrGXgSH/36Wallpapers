//! Intégration système de 36Wallpapers.
//!
//! - [`tray`] : icône de la zone de notification et son menu ;
//! - [`autostart`] : lancement à l'ouverture de session (registre, sans droits admin) ;
//! - [`dialog`] : boîtes de dialogue natives (choix de vidéo).
//!
//! Viendront ensuite les raccourcis globaux et les notifications.

pub mod autostart;
pub mod dialog;
pub mod hotkeys;
pub mod notify;
pub mod tray;
